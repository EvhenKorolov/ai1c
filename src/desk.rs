//! Что агент умеет на сервере кроме кода в Конфигураторе: базы 1С и внешние файлы.
//!
//! В базе работает та же обработка-посредник, что и на компьютере человека. Она меняется файлами
//! с папкой на сервере, а агент передаёт эти файлы помощнику и обратно. Внешние обработки агент
//! читает только те, которые человек сам выбрал в окне Windows на сервере.
use crate::{bases, dbgs, keep, onec, plan, platform, unload, win};
use base64::Engine;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

type Res<T> = Result<T, String>;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;
/// Больше этого файл в канал не поместится.
const BIG: u64 = 40 << 20;

fn home() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("ai1c").join("server")
}

fn work() -> PathBuf {
    home().join("build")
}

/// Имя файла или папки без пути.
fn plain(n: &str) -> Res<&str> {
    let good = !n.is_empty() && n.len() < 200 && !n.starts_with('.') && !n.contains(['/', '\\', ':', '"', '*', '?', '<', '>', '|']) && !n.chars().any(char::is_control);
    good.then_some(n).ok_or_else(|| "Неверное имя файла".into())
}

/// Папка обмена с одной базой.
fn room(q: &Value) -> Res<PathBuf> {
    Ok(home().join("console").join(plain(q["id"].as_str().unwrap_or(""))?))
}

/// Программа платформы 1С, которую агент сам назвал помощнику.
fn exe(q: &Value) -> Res<PathBuf> {
    let p = PathBuf::from(q["exe"].as_str().unwrap_or(""));
    let ours = p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("1cv8.exe")) && platform::find(Some(p.clone())) == Some(p.clone());
    if ours { Ok(p) } else { Err(platform::NONE.into()) }
}

/// Записать так, чтобы читающий не увидел половину файла.
fn put(to: &Path, data: &[u8]) -> Res<()> {
    let tmp = to.with_extension("part");
    std::fs::write(&tmp, data).map_err(|e| format!("Файл на сервере не записан: {e}"))?;
    for _ in 0..50 {
        if std::fs::rename(&tmp, to).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err("Файл обмена на сервере занят".into())
}

fn stamp(p: &Path) -> Option<(String, Duration)> {
    let m = p.metadata().ok()?;
    let t = m.modified().ok()?;
    let n = t.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos();
    Some((format!("{n}-{}", m.len()), t.elapsed().unwrap_or_default()))
}

/// Какие файлы посредник пишет для помощника.
fn theirs(n: &str) -> bool {
    matches!(n, "alive.json" | "beat.txt" | "closed.txt" | "step.txt") || n.starts_with("out-") && n.ends_with(".json")
}

/// Папки прошлых запусков с файлами, которые не успели убраться.
pub fn tidy() {
    // Агент могли закрыть, пока запись планов шла.
    plan::disable(&home().join("plan"));
    for e in std::fs::read_dir(home().join("console")).into_iter().flatten().flatten() {
        if e.path().is_dir() && stamp(&e.path().join("beat.txt")).or_else(|| stamp(&e.path())).is_some_and(|s| s.1 > Duration::from_secs(86_400)) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Просьбы, которые идут мимо окна Конфигуратора. Остальные: None.
pub fn answer(q: &Value, front: impl Fn()) -> Option<Res<Value>> {
    let text = |k: &str| q[k].as_str().unwrap_or("").to_owned();
    let op = q["op"].as_str()?;
    if op == "cfg.folder" {
        front();
        return Some(Ok(folder("Папка с выгрузкой конфигурации")));
    }
    if op.starts_with("cfg.") {
        return unload::answer(op, q, &home(), |p| allowed().iter().any(|x| x == p));
    }
    Some(match op {
        "bases" => Ok(json!({"list": bases::list(), "windows": bases::windows()})),
        "con.begin" => begin(&text("base"), q["window"].as_i64()),
        "con.build" => build(q),
        "con.format" => exe(q).and_then(|e| onec::format(&e, &work())).map(Value::from),
        "con.start" => start(q, &text("base"), q["window"].as_i64()),
        "con.put" => file(q).and_then(|(p, b)| put(&p, &b)).map(|()| Value::Null),
        "con.drop" => room(q).map(|d| { let _ = std::fs::remove_file(d.join("job.txt")); Value::Null }),
        "con.poll" => poll(q),
        "con.end" => {
            unplan(&text("id"));
            AGAIN.lock().unwrap().remove(&text("id"));
            end(q)
        }
        "plan.folder" => {
            front();
            Ok(folder("Папка технологического журнала 1С"))
        }
        "plan.open" => plan_open(q),
        "plan.more" | "plan.take" => plan_read(q),
        "con.bring" => room(q).map(|d| {
            match q["window"].as_i64() {
                Some(w) => win::bring(win::Win(w as isize)),
                None => win::bring_started(&d.file_name().unwrap_or_default().to_string_lossy()),
            }
            Value::Null
        }),
        // Ещё одно окно базы, например под другим пользователем.
        "con.another" => exe(q).and_then(|e| bases::launch(&e, "ENTERPRISE", &text("base"), &debug_keys(q)?)).map(|()| Value::Null),
        "dbg.start" => exe(q).and_then(|e| debug(&e)),
        "dbg.http" => relay(q),
        "dbg.end" => {
            let d = DEBUG.lock().unwrap().remove(&text("id"));
            if let Some(d) = d {
                d.end();
            }
            Ok(Value::Null)
        }
        "file.pick" => {
            front();
            Ok(pick(q["folder"] == true))
        }
        "file.look" => look(&text("path")),
        "file.read" => read(&text("path")),
        "file.try" => attempt(&text("path"), q),
        "file.save" => save(&text("path"), q),
        "file.undo" => mine(&text("path")).and_then(|p| keep::undo(&shelves(), &p)).map(|()| Value::Null),
        _ => return None,
    })
}

fn file(q: &Value) -> Res<(PathBuf, Vec<u8>)> {
    let d = room(q)?;
    if !d.is_dir() {
        return Err("База на сервере уже отключена".into());
    }
    Ok((d.join(plain(q["name"].as_str().unwrap_or(""))?), B64.decode(q["data"].as_str().unwrap_or("")).map_err(|_| "Файл пришёл повреждённым")?))
}

/// Чем открывать базу и собран ли для этой платформы посредник.
fn begin(base: &str, window: Option<i64>) -> Res<Value> {
    let exe = match window {
        Some(w) => platform::find(win::exe(win::Win(w as isize))),
        None => bases::platform(base, win::find_configurators().into_iter().next().and_then(win::exe)),
    };
    let exe = exe.ok_or("На сервере не найдена платформа 1С:Предприятие")?;
    Ok(json!({"exe": exe, "tag": platform::tag(&exe), "key": bases::key(base), "alias": bases::alias(base), "listed": bases::listed(base), "note": home().join("окно.txt"), "ready": std::fs::read_dir(home()).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".epf")).collect::<Vec<_>>()}))
}

/// Собрать обработку из описаний, которые составил помощник.
fn build(q: &Value) -> Res<Value> {
    let (exe, name) = (exe(q)?, plain(q["name"].as_str().unwrap_or(""))?);
    let out = plain(q["out"].as_str().unwrap_or(""))?;
    let out = if q["id"].is_string() { room(q)?.join(out) } else { home().join(out) };
    let files: BTreeMap<String, String> = serde_json::from_value(q["files"].clone()).map_err(|e| e.to_string())?;
    if files.keys().any(|k| k.split('/').any(|p| plain(p).is_err())) {
        return Err("Неверное имя файла".into());
    }
    onec::assemble(&exe, &work(), name, &[], &out, |_| files.clone()).map(|()| Value::Null)
}

/// Чем открыть базу ещё раз, но без отладки: платформа, база и посредник по папкам обмена.
/// Сервер 1С, настроенный на отладку по TCP, с нашими ключами в базу не пускает.
static AGAIN: LazyLock<Mutex<HashMap<String, (PathBuf, String, PathBuf)>>> = LazyLock::new(Default::default);

fn execute(bridge: &Path, dir: &Path, keys: &str) -> String {
    format!("/Execute \"{}\" /C \"ai1c={}\" {keys}", bridge.display(), dir.display())
}

/// Открыть посредника: в готовом окне или в новом.
fn start(q: &Value, base: &str, window: Option<i64>) -> Res<Value> {
    let (exe, dir) = (exe(q)?, room(q)?);
    let bridge = home().join(plain(q["bridge"].as_str().unwrap_or(""))?);
    let note = home().join("окно.txt");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&note);
    let run = || {
        put(&dir.join("job.txt"), "\u{feff}0".as_bytes())?;
        match window {
            Some(w) => {
                let w = win::Win(w as isize);
                if !win::clients().contains(&w) {
                    return Err("Этого окна 1С на сервере уже нет".into());
                }
                std::fs::write(&note, format!("\u{feff}{}", dir.display())).map_err(|e| e.to_string())?;
                win::drop_file(w, &bridge)
            }
            None => {
                bases::launch(&exe, "ENTERPRISE", base, &execute(&bridge, &dir, &debug_keys(q)?))?;
                if q["debug"].is_string() {
                    AGAIN.lock().unwrap().insert(q["id"].as_str().unwrap_or("").to_owned(), (exe.clone(), base.to_owned(), bridge.clone()));
                }
                Ok(())
            }
        }
    };
    if let Err(e) = run() {
        let _ = std::fs::remove_file(&note);
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(json!({"dir": dir}))
}

/// Что посредник написал с прошлого раза. Ждём до полутора секунд, чтобы не спрашивать зря.
fn poll(q: &Value) -> Res<Value> {
    let dir = room(q)?;
    let window = q["window"].as_i64().map(|w| win::Win(w as isize));
    let began = Instant::now();
    let (id, mut plain) = (q["id"].as_str().unwrap_or(""), false);
    if dir.join("alive.json").is_file() {
        AGAIN.lock().unwrap().remove(id);
    } else if AGAIN.lock().unwrap().contains_key(id)
        && win::drop_held(id)
        && let Some((exe, base, bridge)) = AGAIN.lock().unwrap().remove(id)
    {
        bases::launch(&exe, "ENTERPRISE", &base, &execute(&bridge, &dir, ""))?;
        plain = true;
    }
    loop {
        if !dir.is_dir() {
            return Ok(json!({"gone": true}));
        }
        let (mut new, mut kept) = (vec![], vec![]);
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some((s, age)) = theirs(&name).then(|| stamp(&e.path())).flatten() else { continue };
            if q["seen"][&name] == s.as_str() {
                // Ответ с данными базы помощник уже получил: на сервере ему лежать незачем.
                let out = name.starts_with("out-");
                if out && !(age > Duration::from_millis(500) && std::fs::remove_file(e.path()).is_ok()) {
                    kept.push(name);
                }
                continue;
            }
            if let Ok(b) = std::fs::read(e.path()).map_err(|_| ()).and_then(|b| if b.len() as u64 > BIG { Err(()) } else { Ok(b) }) {
                new.push(json!([name, s, B64.encode(b)]));
            }
        }
        if dir.join("alive.json").is_file() {
            // Посредник папку уже нашёл. Оставшийся файл увёл бы сюда другое окно.
            let _ = std::fs::remove_file(home().join("окно.txt"));
        }
        if plain || !new.is_empty() || began.elapsed() > Duration::from_millis(1500) {
            let alive = match window {
                Some(_) => win::running(q["pid"].as_u64().unwrap_or(0) as u32),
                None => plain || win::started_with(&dir.file_name().unwrap_or_default().to_string_lossy()),
            };
            let asking = !dir.join("alive.json").is_file() && window.is_some_and(win::asking);
            return Ok(json!({"files": new, "kept": kept, "alive": alive, "asking": asking, "plain": plain}));
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

/// Закрыть форму посредника. Сама 1С остаётся открытой.
fn end(q: &Value) -> Res<Value> {
    let dir = room(q)?;
    if dir.is_dir() {
        let _ = put(&dir.join("job.txt"), format!("\u{feff}{}\r\nquit", q["job"].as_u64().unwrap_or(0)).as_bytes());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            let _ = std::fs::remove_dir_all(dir);
        });
    }
    Ok(Value::Null)
}

// ---------- отладка ----------
struct Debug {
    server: dbgs::Dbgs,
    /// Последняя просьба к нему.
    at: Instant,
    /// Кем представился помощник: этими словами его и отключаем.
    who: String,
    /// Сеансы 1С из событий: какой-то из них может стоять на точке.
    targets: Vec<String>,
}

impl Debug {
    /// Отпустить код, который стоит на точках, и погасить сервер. Без этого 1С так и ждала бы ответа.
    fn end(mut self) {
        if !self.who.is_empty() {
            let _ = http(&self.server.url, "cmd=setBreakpoints", &format!("{}<bpWorkspace/></request>", self.who));
            for t in &self.targets {
                let _ = http(&self.server.url, "cmd=step", &format!("{}<targetID><id xmlns=\"http://v8.1c.ru/8.3/debugger/debugBaseData\">{t}</id></targetID><action>Continue</action><simple>false</simple></request>", self.who));
            }
            let _ = http(&self.server.url, "cmd=detachDebugUI", &format!("{}</request>", self.who));
            // 1С должна успеть узнать об этом от него.
            std::thread::sleep(Duration::from_millis(700));
        }
        self.server.kill();
    }
}

/// Агент закрывают.
pub fn quit() {
    unload::quit();
    plan::disable(&home().join("plan"));
    let all = std::mem::take(&mut *DEBUG.lock().unwrap_or_else(|e| e.into_inner()));
    all.into_values().map(|d| std::thread::spawn(move || d.end())).collect::<Vec<_>>().into_iter().for_each(|t| drop(t.join()));
}

static DEBUG: LazyLock<Mutex<HashMap<String, Debug>>> = LazyLock::new(Default::default);

/// События отладки сервер 1С отдаёт один раз. Последние храним, пока помощник не скажет, что получил их.
static EVENTS: LazyLock<Mutex<HashMap<String, std::sync::Arc<Mutex<(u64, String)>>>>> = LazyLock::new(Default::default);

/// Помощник пропал на такой срок: отладку гасим, иначе код 1С так и стоял бы на точке.
const SILENT: Duration = Duration::from_secs(90);

fn debug(exe: &Path) -> Res<Value> {
    let d = dbgs::launch(exe)?;
    let (id, url) = (onec::uuid(), d.url.clone());
    DEBUG.lock().unwrap().insert(id.clone(), Debug { server: d, at: Instant::now(), who: String::new(), targets: vec![] });
    let mine = id.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let gone = {
                let mut all = DEBUG.lock().unwrap();
                match all.get(&mine) {
                    Some(d) if d.at.elapsed() < SILENT => continue,
                    _ => all.remove(&mine),
                }
            };
            if let Some(d) = gone {
                d.end();
            }
            return drop(EVENTS.lock().unwrap().remove(&mine));
        }
    });
    Ok(json!({"id": id, "url": url}))
}

/// Адрес сервера отладки, который запустили мы. Других адресов помощник назвать не может.
fn debug_url(id: &str) -> Res<String> {
    let mut all = DEBUG.lock().unwrap();
    let d = all.get_mut(id).ok_or("Отладка на сервере закончилась. Подключите базу заново")?;
    d.at = Instant::now();
    Ok(d.server.url.clone())
}

fn debug_keys(q: &Value) -> Res<String> {
    q["debug"].as_str().map_or(Ok(String::new()), |id| debug_url(id).map(|u| dbgs::keys(&u)))
}

fn relay(q: &Value) -> Res<Value> {
    let (id, query) = (q["id"].as_str().unwrap_or(""), q["query"].as_str().unwrap_or(""));
    if !query.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'=' | b'&' | b'-' | b'_')) {
        return Err("Неверная просьба к серверу отладки".into());
    }
    if q["wait"] != true {
        let (url, body) = (debug_url(id)?, q["body"].as_str().unwrap_or(""));
        if query == "cmd=attachDebugUI"
            && let (Some(n), Some(d)) = (body.find("</idOfDebuggerUI>"), DEBUG.lock().unwrap().get_mut(id))
        {
            d.who = body[..n + "</idOfDebuggerUI>".len()].to_owned();
        }
        let (code, text) = http(&url, query, body)?;
        return Ok(json!({"code": code, "text": text}));
    }
    debug_url(id)?;
    // После обрыва прошлая просьба может ещё ждать: её события достанутся этой.
    let mine = EVENTS.lock().unwrap().entry(id.to_owned()).or_default().clone();
    let mut last = mine.lock().unwrap_or_else(|e| e.into_inner());
    if last.0 > q["seen"].as_u64().unwrap_or(0) {
        return Ok(json!({"code": 200, "text": last.1, "n": last.0}));
    }
    let (began, nap) = (Instant::now(), if q["idle"] == true { 200 } else { 30 });
    loop {
        let (code, text) = http(&debug_url(id)?, query, "")?;
        if code == 200 && text.contains("result") {
            if let Some(d) = DEBUG.lock().unwrap().get_mut(id) {
                for t in targets_of(&text) {
                    d.targets.retain(|x| *x != t);
                    d.targets.push(t);
                }
                let extra = d.targets.len().saturating_sub(40);
                d.targets.drain(..extra);
            }
            *last = (last.0 + 1, text);
            return Ok(json!({"code": code, "text": last.1, "n": last.0}));
        }
        // Пустой ответ значит «событий нет»: ждём их здесь, а не гоняем просьбы через RDP.
        if code != 200 || began.elapsed() > Duration::from_secs(1) {
            return Ok(json!({"code": code, "text": text}));
        }
        std::thread::sleep(Duration::from_millis(nap));
    }
}

/// Сеансы, о которых говорит событие.
fn targets_of(text: &str) -> Vec<String> {
    static ID: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?s)<(?:[\w.-]+:)?targetID\b[^>]*>\s*(?:<[^>]*>[^<]*</[^>]*>\s*)*?<(?:[\w.-]+:)?id\b[^>]*>([0-9a-fA-F-]{36})<").unwrap());
    ID.captures_iter(text).map(|c| c[1].to_owned()).collect()
}

/// Один запрос к серверу отладки на этом же компьютере.
fn http(url: &str, query: &str, body: &str) -> Res<(u16, String)> {
    let host = url.trim_start_matches("http://").trim_end_matches('/');
    let to: SocketAddr = host.parse().map_err(|_| "Неверный адрес сервера отладки")?;
    let run = || -> std::io::Result<Vec<u8>> {
        let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(5))?;
        s.set_read_timeout(Some(Duration::from_secs(50)))?;
        s.write_all(format!("POST /e1crdbg/rdbg?{query} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: 1CV8\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes())?;
        let (mut all, mut part) = (vec![], [0u8; 16384]);
        loop {
            // Сервер может не закрыть соединение сам, поэтому длину проверяем.
            if answer_of(&all).is_some() {
                return Ok(all);
            }
            match s.read(&mut part)? {
                0 => return Ok(all),
                n => all.extend_from_slice(&part[..n]),
            }
        }
    };
    let all = run().map_err(|e| format!("Сервер отладки не отвечает: {e}"))?;
    answer_of(&all).ok_or_else(|| "Сервер отладки ответил не до конца".into())
}

/// Код и текст ответа, если он пришёл целиком.
fn answer_of(all: &[u8]) -> Option<(u16, String)> {
    let cut = all.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&all[..cut]).to_ascii_lowercase();
    let code: u16 = head.split_whitespace().nth(1)?.parse().ok()?;
    let mut body = &all[cut + 4..];
    let field = |n: &str| head.lines().find_map(|l| l.strip_prefix(n)).map(|v| v.trim().to_owned());
    let text = if field("transfer-encoding:").is_some_and(|v| v.contains("chunked")) {
        let mut out = vec![];
        loop {
            let e = body.windows(2).position(|w| w == b"\r\n")?;
            let n = usize::from_str_radix(std::str::from_utf8(&body[..e]).ok()?.split(';').next()?.trim(), 16).ok()?;
            if n == 0 {
                break out;
            }
            out.extend_from_slice(body.get(e + 2..e + 2 + n)?);
            body = body.get(e + 4 + n..)?;
        }
    } else {
        body.get(..field("content-length:").and_then(|v| v.parse().ok()).unwrap_or(0))?.to_vec()
    };
    Some((code, String::from_utf8_lossy(&text).into_owned()))
}

// ---------- планы запросов ----------
struct Plans {
    log: plan::Log,
    /// Журнал пишем мы сами, а не сервер 1С.
    own: bool,
    at: Instant,
}

/// Журналы по папкам обмена.
static PLANS: LazyLock<Mutex<HashMap<String, Plans>>> = LazyLock::new(Default::default);

/// Убрать настройку журнала, когда она больше никому не нужна.
fn unplan(id: &str) {
    let mut all = PLANS.lock().unwrap();
    if all.remove(id).is_some_and(|p| p.own) && !all.values().any(|p| p.own) {
        plan::disable(&home().join("plan"));
    }
}

fn plan_open(q: &Value) -> Res<Value> {
    let (dir, id) = (room(q)?, q["id"].as_str().unwrap_or("").to_owned());
    if !dir.is_dir() {
        return Err("База на сервере уже отключена".into());
    }
    let (to, own) = match q["dir"].as_str().map(PathBuf::from) {
        Some(d) if !allowed().contains(&d) => return Err("Выберите папку журнала на сервере ещё раз".into()),
        Some(d) => (d, false),
        None => (home().join("plan"), true),
    };
    let mut all = PLANS.lock().unwrap();
    let on = all.get(&id).is_some_and(|p| p.own == own);
    if own && !on {
        plan::enable(&to)?;
    }
    let log = plan::Log::new(&to);
    all.insert(id.clone(), Plans { log, own, at: Instant::now() });
    drop(all);
    if own && !on {
        // Настройка действует на все окна 1С этого пользователя: забытой она остаться не должна.
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(10));
                match PLANS.lock().unwrap().get(&id) {
                    None => return,
                    Some(p) if dir.is_dir() && p.at.elapsed() < Duration::from_secs(1800) => continue,
                    Some(_) => {}
                }
                return unplan(&id);
            }
        });
    }
    Ok(json!({"on": on || !own}))
}

/// Дошла ли до журнала отметка, или сами планы. Остальные записи журнала с сервера не уходят.
fn plan_read(q: &Value) -> Res<Value> {
    let mut all = PLANS.lock().unwrap();
    let p = all.get_mut(q["id"].as_str().unwrap_or("")).ok_or("Запись планов на сервере остановлена. Выполните запрос ещё раз")?;
    p.at = Instant::now();
    let mark = q["mark"].as_u64().unwrap_or(0);
    if q["op"] == "plan.take" {
        return Ok(p.log.collect(mark, q["count"].as_u64().unwrap_or(0).min(1000) as usize).into());
    }
    p.log.read();
    Ok(p.log.reached(mark).into())
}

// ---------- внешние файлы ----------
fn shelves() -> PathBuf {
    home().join("copies")
}

/// Папка, которую человек выбрал в окне на сервере.
fn folder(title: &str) -> Value {
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("AI1C_PICK_DIR").map(PathBuf::from) {
        allow(&p);
        return json!(p);
    }
    rfd::FileDialog::new().set_title(title).pick_folder().map_or(Value::Null, |p| {
        allow(&p);
        json!(p)
    })
}

static ALLOWED: Mutex<()> = Mutex::new(());

/// Файлы, которые человек выбрал сам. Список живёт и после перезапуска агента.
fn allowed() -> Vec<PathBuf> {
    std::fs::read_to_string(home().join("files.txt")).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect()
}

fn allow(p: &Path) {
    let _g = ALLOWED.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = allowed();
    all.retain(|x| x != p);
    all.insert(0, p.to_owned());
    all.truncate(100);
    let text: String = all.iter().map(|p| format!("{}\n", p.display())).collect();
    let _ = std::fs::create_dir_all(home()).and_then(|_| std::fs::write(home().join("files.txt"), text));
}

fn mine(path: &str) -> Res<PathBuf> {
    let p = PathBuf::from(path);
    let fits = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("epf") || e.eq_ignore_ascii_case("erf"));
    if fits && allowed().contains(&p) { Ok(p) } else { Err("Выберите этот файл на сервере ещё раз".into()) }
}

fn pick(folder: bool) -> Value {
    // Для живых проверок: файл вместо окна выбора.
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("AI1C_PICK").filter(|_| !folder).map(PathBuf::from) {
        allow(&p);
        return json!(p);
    }
    let d = rfd::FileDialog::new();
    if folder {
        return d.set_title("Папка файловой базы 1С").pick_folder().map_or(Value::Null, |p| json!(p));
    }
    let Some(p) = d.set_title("Внешняя обработка или отчёт для ИИшницы").add_filter("Внешние обработки и отчёты", &["epf", "erf"]).pick_file() else { return Value::Null };
    allow(&p);
    json!(p)
}

/// Размер и время файла: по ним видно, что его сохранили заново.
fn look(path: &str) -> Res<Value> {
    let p = mine(path)?;
    let m = p.metadata().map_err(|e| format!("Файл на сервере не найден: {e}"))?;
    let t = m.modified().map_err(|e| e.to_string())?;
    Ok(json!({"size": m.len(), "when": t.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs(), "calm": t.elapsed().map_or(true, |e| e.as_millis() > 1000), "copies": keep::copies(&shelves(), &p).len()}))
}

/// Файл и его описание, разложенное платформой сервера.
fn read(path: &str) -> Res<Value> {
    let p = mine(path)?;
    let mut v = look(path)?;
    if v["size"].as_u64().unwrap_or(0) > BIG {
        return Err("Файл слишком большой, чтобы передать его через RDP".into());
    }
    let bytes = std::fs::read(&p).map_err(|e| format!("Файл на сервере не прочитан: {e}"))?;
    v["files"] = json!(opened(&p, &bytes)?);
    v["data"] = B64.encode(bytes).into();
    Ok(v)
}

/// Новый файл до записи: прочитает ли его 1С и что в нём увидит.
fn attempt(path: &str, q: &Value) -> Res<Value> {
    let p = mine(path)?;
    Ok(json!({"files": opened(&p, &sent(q)?)?}))
}

fn sent(q: &Value) -> Res<Vec<u8>> {
    B64.decode(q["data"].as_str().unwrap_or("")).ok().filter(|b| !b.is_empty()).ok_or_else(|| "Файл пришёл повреждённым".into())
}

/// Записать файл на место прежнего, если его с тех пор не меняли. Прежний остаётся копией.
fn save(path: &str, q: &Value) -> Res<Value> {
    let (p, new) = (mine(path)?, sent(q)?);
    let run = || {
        let was = std::fs::read(&p).map_err(|e| format!("Файл на сервере не прочитан: {e}"))?;
        if q["was"] != format!("{:016x}", keep::hash(&was)).as_str() {
            return Err("Файл на сервере изменился. Посмотрите на изменения и сохраните ещё раз".into());
        }
        keep::store(&shelves(), &p, &was)?;
        keep::place(&p, &was, &new)
    };
    // Отказ отличаем от обрыва связи: после обрыва файл мог и записаться.
    match run() {
        Ok(()) => look(path),
        Err(e) => Ok(json!({"bad": e})),
    }
}

/// Описание обработки, разложенное платформой.
fn opened(p: &Path, bytes: &[u8]) -> Res<BTreeMap<String, String>> {
    let exe = platform::find(win::find_configurators().into_iter().next().and_then(win::exe)).ok_or("На сервере не найдена платформа 1С:Предприятие")?;
    let tmp = home().join(format!("read-{}", onec::uuid()));
    let run = || -> Res<BTreeMap<String, String>> {
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        // Файл может быть открыт в Конфигураторе, поэтому 1С читает копию.
        let copy = tmp.join(format!("copy.{}", p.extension().unwrap_or_default().to_string_lossy()));
        std::fs::write(&copy, bytes).map_err(|e| e.to_string())?;
        let to = tmp.join("x");
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        onec::dump(&exe, &work(), &copy, &to.join("obj.xml"))?;
        let mut out = BTreeMap::new();
        // Картинки и макеты помощнику не нужны.
        for e in walkdir::WalkDir::new(&to).into_iter().flatten().filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "xml" || x == "bsl")) {
            let rel = e.path().strip_prefix(&to).unwrap().components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
            if let Ok(t) = std::fs::read_to_string(e.path()) {
                out.insert(rel, t);
            }
        }
        Ok(out)
    };
    let files = run();
    let _ = std::fs::remove_dir_all(&tmp);
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_in_its_folder() {
        for bad in ["", "..", ".x", "a/b", "a\\b", "c:x", "a\n", "a|b"] {
            assert!(plain(bad).is_err(), "{bad:?}");
        }
        assert!(plain("out-1.json").is_ok() && plain("ИИшница 14 8.3.16.1502.epf").is_ok());
        for bad in [json!({"id": "..", "name": "job.txt"}), json!({"name": "job.txt"})] {
            assert!(file(&bad).is_err());
        }
        // Чужую программу вместо 1С агент не запустит.
        assert!(exe(&json!({"exe": "C:\\Windows\\System32\\cmd.exe"})).is_err());
        assert!(exe(&json!({"exe": "C:\\нет\\1cv8.exe"})).is_err());
    }

    #[test]
    fn reads_debugger_answers() {
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n<resu\r\n4;x\r\nlt/>\r\n0\r\n\r\n";
        assert_eq!(answer_of(chunked.as_bytes()), Some((200, "<result/>".into())));
        assert!(answer_of(&chunked.as_bytes()[..chunked.len() - 8]).is_none());
        assert_eq!(answer_of(b"HTTP/1.1 400 Bad\r\nContent-Length: 2\r\n\r\nno"), Some((400, "no".into())));
        assert!(answer_of(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nno").is_none());
        let id = "0f8fad5b-d9cb-469f-a165-70867728950e";
        assert_eq!(targets_of(&format!("<r:result xsi:type=\"a\"><r:targetID xmlns:b=\"x\">\n<b:seanceNo>2</b:seanceNo><b:id>{id}</b:id></r:targetID></r:result>")), [id]);
        // Чужой сервер отладки и лишние заголовки через агента не пройдут.
        assert!(relay(&json!({"id": "нет", "query": "cmd=x"})).is_err());
        assert!(relay(&json!({"id": "", "query": "cmd=x HTTP/1.1\r\nA: b"})).unwrap_err().contains("Неверная"));
    }

    #[test]
    fn reads_only_chosen_files() {
        assert!(read("C:\\Windows\\win.ini").is_err());
        assert!(look("C:\\не выбирали\\Отчёт.erf").is_err());
        assert!(answer(&json!({"op": "module"}), || ()).is_none());
    }
}
