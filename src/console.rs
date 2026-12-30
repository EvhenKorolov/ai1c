//! Консоль кода и запросов. В базе работает обработка-посредник: человек сам входит в базу,
//! а помощник передаёт ей задания файлами из своей папки. Пароли к базам помощник не видит.
use crate::onec::{self, Code};
use crate::spec::{Field, Spec};
use crate::{ patch, query, start, tidy, update};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

const MODULE: &str = include_str!("../assets/console/Module.bsl");
const VERSION: &str = "5";
/// Код человека стоит в попытке, чтобы после ошибки показать, до чего дошли переменные.
const TRY: &str = "Попытка ";
const CATCH: &str = ";Исключение ИИ_Итог.Вставить(\"ИИ_Ошибка\", ПодробноеПредставлениеОшибки(ИнформацияОбОшибке())); КонецПопытки;\n";

struct Link {
    dir: PathBuf,
    base: String,
    since: Instant,
    /// Панель уже знает, что база открылась.
    seen: bool,
    /// Когда смотрели, работает ли эта 1С.
    looked: Instant,
    /// 1С запускалась и с какого времени её нет.
    ran: bool,
    gone: Option<Instant>,
}

/// Почему ждать базу больше незачем. `gone`: сколько 1С нет на месте.
fn given_up(ran: bool, gone: Option<Duration>) -> Option<&'static str> {
    // Окно запуска сменяется самой 1С не мгновенно, а первый старт бывает долгим.
    match (ran, gone?.as_secs()) {
        (true, 4..) => Some("1С закрылась, не открыв базу. Проверьте, что база открывается без помощника и её не занял конфигуратор, и попробуйте ещё раз"),
        (false, 40..) => Some("1С не запустилась. Попробуйте открыть базу обычным способом"),
        _ => None,
    }
}

#[derive(Default)]
pub struct Console {
    link: Mutex<Option<Link>>,
    n: AtomicU64,
    busy: AtomicBool,
    stop: AtomicBool,
    /// Номер подключения: отменённое не должно открыть базу позже.
    turn: AtomicU64,
}

fn age(p: &Path) -> Option<Duration> {
    std::fs::metadata(p).ok()?.modified().ok()?.elapsed().ok()
}

impl Console {
    /// Собрать посредника, если его ещё нет, и открыть базу в режиме предприятия.
    pub fn open(&self, exe: &Path, base: &str) -> Result<(), String> {
        self.close();
        let turn = self.turn.load(SeqCst);
        let home = update::local().join("console");
        // Папки прошлых запусков, которые не успели убраться.
        for e in std::fs::read_dir(&home).into_iter().flatten().flatten() {
            if e.path().is_dir() && age(&e.path()).is_some_and(|a| a > Duration::from_secs(86_400)) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        let platform = exe.components().rev().nth(2).map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
        let bridge = home.join(format!("ИИшница {VERSION} {platform}.epf"));
        if !bridge.is_file() {
            build_bridge(exe, &bridge)?;
        }
        let dir = home.join(onec::uuid());
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        put(&dir, "0")?;
        if self.turn.load(SeqCst) != turn {
            let _ = std::fs::remove_dir_all(&dir);
            return Err("Подключение отменено".into());
        }
        start::launch("ENTERPRISE", base, &format!("/Execute \"{}\" /C \"ai1c={}\"", bridge.display(), dir.display()))?;
        *self.link.lock().unwrap() = Some(Link { dir, base: base.to_owned(), since: Instant::now(), seen: false, looked: Instant::now(), ran: false, gone: Some(Instant::now()) });
        Ok(())
    }

    fn dir(&self) -> Option<PathBuf> {
        self.link.lock().unwrap().as_ref().map(|l| l.dir.clone())
    }

    /// none, wait (человек входит в базу), on. Закрытую базу отключаем сами.
    pub fn state(&self) -> Value {
        let mut link = self.link.lock().unwrap();
        let Some(l) = link.as_mut() else { return json!({"state": "none"}) };
        let gone = l.dir.join("closed.txt").exists() || !self.busy.load(SeqCst) && age(&l.dir.join("beat.txt")).is_some_and(|a| a > Duration::from_secs(12));
        if gone {
            let _ = std::fs::remove_dir_all(&l.dir);
            let base = link.take().unwrap().base;
            return json!({"state": "none", "lost": base});
        }
        let about: Option<Value> = std::fs::read(l.dir.join("alive.json")).ok().and_then(|b| serde_json::from_str(&onec::decode(&b)).ok());
        if about.is_none() && l.looked.elapsed() > Duration::from_secs(1) {
            l.looked = Instant::now();
            let mark = l.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if crate::win::started_with(&mark) {
                (l.ran, l.gone) = (true, None);
            } else {
                l.gone.get_or_insert_with(Instant::now);
            }
            if let Some(why) = given_up(l.ran, l.gone.map(|g| g.elapsed())) {
                let _ = std::fs::remove_dir_all(&l.dir);
                let base = link.take().unwrap().base;
                return json!({"state": "none", "failed": base, "why": why});
            }
        }
        match about {
            Some(a) => json!({"state": "on", "base": l.base, "about": a, "fresh": !std::mem::replace(&mut l.seen, true)}),
            None => json!({"state": "wait", "base": l.base, "seconds": l.since.elapsed().as_secs()}),
        }
    }

    /// Отключиться. Сама 1С остаётся открытой, закрывается только форма посредника.
    pub fn close(&self) {
        self.stop.store(true, SeqCst);
        self.turn.fetch_add(1, SeqCst);
        let link = self.link.lock().unwrap().take();
        if let Some(l) = link {
            let _ = put(&l.dir, &format!("{}\r\nquit", self.n.fetch_add(1, SeqCst) + 1));
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                let _ = std::fs::remove_dir_all(l.dir);
            });
        }
    }

    pub fn stop_waiting(&self) {
        self.stop.store(true, SeqCst);
    }

    /// Передать задание и дождаться ответа. Файл ответа с данными базы сразу удаляется.
    pub async fn run(&self, job: &Value, file: Option<&Path>) -> Result<Value, String> {
        let dir = self.dir().filter(|_| self.state()["state"] == "on").ok_or("База не подключена")?;
        if self.busy.swap(true, SeqCst) {
            return Err("Прошлый запуск ещё не закончился".into());
        }
        self.stop.store(false, SeqCst);
        let r = self.wait(&dir, job, file).await;
        self.busy.store(false, SeqCst);
        r
    }

    async fn wait(&self, dir: &Path, job: &Value, file: Option<&Path>) -> Result<Value, String> {
        let n = self.n.fetch_add(1, SeqCst) + 1;
        put(dir, &format!("{n}\r\nrun\r\n{}\r\n{job}", file.map_or(String::new(), |f| f.display().to_string())))?;
        let out = dir.join(format!("out-{n}.json"));
        loop {
            tokio::time::sleep(Duration::from_millis(80)).await;
            if let Ok(b) = std::fs::read(&out)
                && let Ok(v) = serde_json::from_str::<Value>(&onec::decode(&b))
            {
                let _ = std::fs::remove_file(&out);
                return Ok(v);
            }
            if dir.join("closed.txt").exists() || !dir.exists() {
                return Err("Базу закрыли, ответа нет".into());
            }
            if self.stop.load(SeqCst) {
                return Err("Ожидание остановлено. В самой 1С код может ещё выполняться: дождитесь его или закройте сеанс".into());
            }
        }
    }
}

/// Записать задание целиком: посредник не должен увидеть половину файла.
fn put(dir: &Path, text: &str) -> Result<(), String> {
    let tmp = dir.join("job.tmp");
    std::fs::write(&tmp, format!("\u{feff}{text}")).map_err(|e| format!("Задание не записано: {e}"))?;
    for _ in 0..50 {
        if std::fs::rename(&tmp, dir.join("job.txt")).is_ok() {
            return Ok(());
        }
        // Файл в этот миг читает 1С.
        std::thread::sleep(Duration::from_millis(20));
    }
    Err("Задание не передано: файл обмена занят".into())
}

pub fn build_bridge(exe: &Path, out: &Path) -> Result<(), String> {
    let state = Field { name: "Состояние".into(), title: "Состояние".into(), kind: "Строка".into(), required: false };
    let mut spec = Spec { name: "ПосредникПомощника".into(), title: "ИИшница 1С: консоль".into(), attributes: vec![state], ..Default::default() };
    spec.normalize();
    onec::assemble(exe, &update::local().join("build"), &spec.name, &[], out, |version| {
        let mut f = onec::files(&spec, &Code::default(), version);
        for (path, text) in f.iter_mut() {
            if path.ends_with("Ext/Form/Module.bsl") {
                *text = MODULE.into();
            } else if path.ends_with("Ext/Form.xml") {
                *text = text.replace("</Events>", "<Event name=\"OnOpen\">ПриОткрытии</Event><Event name=\"OnClose\">ПриЗакрытии</Event></Events>");
            }
        }
        f
    })
}

// ---------- код ----------
#[derive(Debug, PartialEq)]
pub enum Kind {
    /// Просто строки кода.
    Text,
    /// Код после процедур модуля.
    Body(usize),
    /// Процедура или функция под курсором.
    Method(patch::Method),
}

fn plain(l: &str) -> bool {
    let l = l.trim().to_lowercase();
    !(l.is_empty() || l.starts_with("//") || l.starts_with('#') || l.starts_with('&') || l.starts_with("перем ") || l.starts_with("var "))
}

/// Что будет выполнено.
pub fn plan(text: &str, at: usize) -> Result<Kind, String> {
    if !text.lines().any(plain) {
        return Err("Выполнять нечего: напишите код".into());
    }
    let all = patch::methods(text);
    if all.is_empty() {
        return Ok(Kind::Text);
    }
    let inside = all.iter().find(|m| m.from <= at && at < m.to);
    if let Some(m) = inside {
        return Ok(Kind::Method(m.clone()));
    }
    let end = all.iter().map(|m| m.to).max().unwrap_or(0);
    match text.lines().enumerate().find(|(i, l)| *i >= end && plain(l)) {
        Some((i, _)) => Ok(Kind::Body(i)),
        None if all.len() == 1 => Ok(Kind::Method(all[0].clone())),
        None => Err("Поставьте курсор в процедуру или функцию, которую нужно выполнить".into()),
    }
}

/// Переменные, которым код присваивает значения: их покажем после запуска.
fn names(code: &str) -> Vec<String> {
    let re = regex::Regex::new(r"(?im)(?:^|;|\bтогда\b|\bцикл\b|\bиначе\b|\bпопытка\b)[ \t]*(?:для\s+)?([\p{L}_][\p{L}\d_]*)[ \t]*=").unwrap();
    let mut out: Vec<String> = vec![];
    for c in re.captures_iter(code) {
        if out.len() < 60 && !out.iter().any(|o| o.to_lowercase() == c[1].to_lowercase()) {
            out.push(c[1].to_owned());
        }
    }
    // Итог показываем первым.
    out.sort_by_key(|n| !matches!(n.to_lowercase().as_str(), "результат" | "итог"));
    out
}

/// Что в коде меняет данные или действует за пределами базы.
fn writes(code: &str) -> Vec<&'static str> {
    const RISKY: [(&str, &str); 11] = [("записать(", "Записать"), ("удалить(", "Удалить"), ("установитьпометкуудаления(", "УстановитьПометкуУдаления"), ("провести", "проведение документов"), ("удалитьфайлы(", "УдалитьФайлы"), ("httpсоединение", "HTTPСоединение"), ("интернетпочта", "ИнтернетПочта"), ("запуститьприложение(", "ЗапуститьПриложение"), ("командасистемы(", "КомандаСистемы"), ("фоновыезадания", "ФоновыеЗадания"), ("константы.", "Константы")];
    let low = code.to_lowercase();
    RISKY.iter().filter(|r| low.contains(r.0)).map(|r| r.1).collect()
}

pub fn describe(text: &str, at: usize) -> Result<Value, String> {
    let kind = plan(text, at)?;
    let (name, params, code) = match &kind {
        Kind::Text => (String::new(), vec![], text.to_owned()),
        Kind::Body(_) => ("код модуля".into(), vec![], text.to_owned()),
        Kind::Method(m) => (m.name.clone(), tidy::params(&m.head).into_iter().map(|p| json!({"name": p.name, "optional": p.optional, "value": query::value_for(&p.name)})).collect(), text.to_owned()),
    };
    Ok(json!({"name": name, "params": params, "writes": writes(&code), "build": kind != Kind::Text}))
}

fn keep(vars: &[(String, String)]) -> String {
    vars.iter().map(|(n, x)| format!("Попытка ИИ_Итог.Вставить(\"{n}\", {x}); Исключение ИИ_Нет = Истина; КонецПопытки;\n")).collect()
}

fn wrapped(text: &str) -> String {
    let vars: Vec<(String, String)> = names(text).into_iter().map(|n| (n.clone(), n)).collect();
    format!("{TRY}{}\n{CATCH}{}", text.replace('\r', ""), keep(&vars))
}

/// Модуль временной обработки. Номера строк те же, что в редакторе.
fn module(text: &str, kind: &Kind, args: &[String]) -> String {
    let mut lines: Vec<String> = text.lines().map(|l| if l.trim_start().starts_with('&') { String::new() } else { l.to_owned() }).collect();
    match kind {
        Kind::Body(i) => {
            let vars: Vec<(String, String)> = names(&lines[*i..].join("\n")).into_iter().map(|n| (n.clone(), n)).collect();
            lines[*i] = format!("Функция ИИ_Тело(ИИ_П) Экспорт ИИ_Итог = Новый Структура; {TRY}{}", lines[*i]);
            lines.push(format!("{CATCH}{}Возврат ИИ_Итог;\nКонецФункции", keep(&vars)));
        }
        Kind::Method(m) => {
            // Команды после методов при этом не нужны, а стоять они могут только в самом конце модуля.
            let end = patch::methods(text).iter().map(|m| m.to).max().unwrap_or(0);
            lines.iter_mut().skip(end).filter(|l| !l.trim_start().starts_with('#')).for_each(String::clear);
            let params = tidy::params(&m.head);
            let given = |i: usize| args.get(i).is_some_and(|a| !a.trim().is_empty());
            let set: String = (0..params.len()).filter(|i| given(*i) || !params[*i].optional).map(|i| format!("ИИ_{i} = ИИ_П[{i}];\n")).collect();
            let list: Vec<String> = params.iter().enumerate().map(|(i, p)| if given(i) || !p.optional { format!("ИИ_{i}") } else { String::new() }).collect();
            let call = format!("{}({})", m.name, list.join(", ").trim_end_matches([',', ' ']));
            let function = regex::Regex::new(r"(?i)^\s*(?:асинх\s+|async\s+)?(функция|function)\b").unwrap().is_match(&m.head);
            let call = if function { format!("ИИ_Итог.Вставить(\"Результат\", {call});") } else { format!("{call};") };
            let back: Vec<(String, String)> = params.iter().enumerate().filter(|(i, p)| given(*i) || !p.optional).map(|(i, p)| (p.name.clone(), format!("ИИ_{i}"))).collect();
            lines.push(format!("Функция ИИ_Тело(ИИ_П) Экспорт\nИИ_Итог = Новый Структура;\n{set}{call}\n{}Возврат ИИ_Итог;\nКонецФункции", keep(&back)));
        }
        Kind::Text => {}
    }
    lines.join("\n")
}

/// Из ответа 1С оставить слова об ошибке в коде человека и её место.
fn error(text: &str, total: usize, shift: usize) -> Value {
    let here = regex::Regex::new(r"\{(?:ВнешняяОбработка\.Код\w+\.МодульОбъекта)?\((\d+)(?:,\s*(\d+))?\)\}").unwrap();
    let place = here.captures_iter(text).filter_map(|c| Some((c[1].parse::<usize>().ok()?, c.get(2).and_then(|x| x.as_str().parse::<usize>().ok()).unwrap_or(1)))).find(|p| p.0 <= total);
    let inner = regex::Regex::new(r"^\{ВнешняяОбработка\.ПосредникПомощника\.").unwrap();
    let mark = regex::Regex::new(r"\{[^{}\n]*\(\d+(?:,\s*\d+)?\)\}:?\s*").unwrap();
    let mut out: Vec<String> = vec![];
    let mut skip = false;
    for l in text.lines() {
        if inner.is_match(l.trim()) && !here.is_match(l) {
            // Строка посредника: под ней его код, а не код человека. Сами слова ошибки оставляем.
            skip = true;
            let said = mark.replace(l.trim(), "").trim().trim_end_matches(':').to_owned();
            if !said.is_empty() && !said.ends_with(';') && !said.starts_with("Ошибка при вызове метода контекста") {
                out.push(said);
            }
            continue;
        }
        let own = skip && l.starts_with(char::is_whitespace) || l.contains("ИИ_") || l.starts_with("Ошибка инициализации модуля");
        skip = false;
        let l = mark.replace(l, "").replace("<<?>>", "⟶");
        let l = l.trim().trim_start_matches(TRY).to_owned();
        if !own && !l.is_empty() && !l.eq_ignore_ascii_case("по причине:") && !out.contains(&l) {
            out.push(l);
        }
    }
    json!({"text": out.join("\n"), "line": place.map(|p| p.0 - 1), "col": place.map(|p| p.1.saturating_sub(1 + if p.0 == 1 { shift } else { 0 }))})
}

pub struct Run {
    pub text: String,
    pub at: usize,
    pub args: Vec<String>,
    pub rollback: bool,
    pub limit: u64,
}

impl Console {
    pub async fn code(&self, exe: Option<PathBuf>, r: Run) -> Result<Value, String> {
        let kind = plan(&r.text, r.at)?;
        let mut file = None;
        if kind != Kind::Text {
            let exe = exe.ok_or("Платформа 1С не найдена")?;
            let text = module(&r.text, &kind, &r.args);
            let mark: String = {
                use sha2::{Digest, Sha256};
                Sha256::digest(text.as_bytes()).iter().take(6).map(|b| format!("{b:02x}")).collect()
            };
            let dir = self.dir().ok_or("База не подключена")?;
            let out = dir.join(format!("{mark}.epf"));
            if !out.is_file() {
                let to = out.clone();
                tokio::task::spawn_blocking(move || {
                    let spec = Spec { name: format!("Код{mark}"), title: "Код из помощника".into(), ..Default::default() };
                    onec::assemble(&exe, &update::local().join("build"), &spec.name, &[], &to, |version| {
                        let mut f = onec::files(&spec, &Code::default(), version);
                        f.insert(format!("{}/Ext/ObjectModule.bsl", spec.name), text.clone());
                        f
                    })
                })
                .await
                .map_err(|e| e.to_string())??;
            }
            file = Some(out);
        }
        let job = json!({"what": "code", "text": if kind == Kind::Text { wrapped(&r.text) } else { String::new() }, "args": r.args, "rollback": r.rollback, "limit": r.limit});
        let mut v = self.run(&job, file.as_deref()).await?;
        if let Some(e) = v["error"].as_str() {
            v["error"] = error(e, r.text.lines().count(), if kind == Kind::Text { TRY.chars().count() } else { 0 });
        }
        Ok(v)
    }

    pub async fn query(&self, text: &str, params: Value, limit: u64) -> Result<Value, String> {
        let parts = split(text);
        if parts.is_empty() {
            return Err("Запрос пуст".into());
        }
        // Запрос данных не меняет, а выражения параметров на всякий случай откатываем.
        self.run(&json!({"what": "query", "parts": parts, "params": params, "limit": limit, "rollback": false}), None).await.map(|mut v| {
            for p in v["parts"].as_array_mut().into_iter().flatten() {
                if let Some(e) = p["error"].as_str() {
                    p["error"] = e.replace("<<?>>", "⟶").into();
                }
            }
            v
        })
    }
}

/// Запросы пакета по одному, с номером первой строки.
pub fn split(text: &str) -> Vec<Value> {
    let mut cuts: Vec<(usize, usize)> = vec![];
    let mut from = 0;
    for t in query::tokens(text).iter().filter(|t| t.kind != query::Kind::Comment && t.text == ";") {
        cuts.push((from, t.at));
        from = t.at + 1;
    }
    cuts.push((from, text.len()));
    let live = |s: &str| query::tokens(s).iter().any(|t| t.kind != query::Kind::Comment);
    cuts.into_iter()
        .filter(|c| live(&text[c.0..c.1]))
        .map(|(a, b)| {
            let part = &text[a..b];
            let skip = part.len() - part.trim_start().len();
            let temp = query::parse(part).first().map(|q| q.temp.clone()).unwrap_or_default();
            json!({"text": part.trim(), "line": text[..a + skip].matches('\n').count(), "temp": temp})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const CODE: &str = "&НаСервере\nФункция Сумма(А, Б = 2)\n\tВозврат А + Б;\nКонецФункции\n\nИтог = Сумма(1);\nСообщить(Итог);";

    #[test]
    fn stops_waiting_for_closed_base() {
        let s = |n| Some(Duration::from_secs(n));
        // Работает, человек входит в базу: ждём сколько нужно.
        assert_eq!(given_up(true, None), None);
        assert_eq!((given_up(true, s(2)), given_up(false, s(20))), (None, None));
        assert!(given_up(true, s(5)).unwrap().contains("закрылась") && given_up(false, s(41)).unwrap().contains("не запустилась"));
        // Командная строка чужой программы читается: по ней узнаём свою 1С.
        let me = crate::win::command_line(std::process::id()).unwrap();
        assert!(me.contains("ai1c"), "{me}");
        assert!(!crate::win::started_with("нет-такой-пометки"));
    }

    #[test]
    fn picks_what_to_run() {
        assert_eq!(plan("А = 1;", 0), Ok(Kind::Text));
        assert_eq!(plan(CODE, 5), Ok(Kind::Body(5)));
        assert!(matches!(plan(CODE, 2), Ok(Kind::Method(m)) if m.name == "Сумма"));
        assert!(plan("// только слова\n", 0).is_err());
        assert_eq!(names("Если А = 1 Тогда Б = 2; КонецЕсли;\nРезультат = Б;\nДля Сч = 1 По 3 Цикл В = Сч;"), ["Результат", "Б", "Сч", "В"]);
        assert_eq!(writes("Товар.Записать();"), ["Записать"]);
    }

    #[test]
    fn keeps_line_numbers() {
        let m = module(CODE, &Kind::Body(5), &[]);
        let l: Vec<&str> = m.lines().collect();
        assert_eq!((l[0], l[1], l[5]), ("", "Функция Сумма(А, Б = 2)", "Функция ИИ_Тело(ИИ_П) Экспорт ИИ_Итог = Новый Структура; Попытка Итог = Сумма(1);"));
        let Ok(k) = plan(CODE, 1) else { panic!() };
        let m = module(CODE, &k, &["5".into(), String::new()]);
        assert!(m.contains("ИИ_Итог.Вставить(\"Результат\", Сумма(ИИ_0));") && !m.contains("ИИ_1") && !m.contains("Итог = Сумма(1)"), "{m}");
    }

    #[test]
    fn splits_batch() {
        let v = split("ВЫБРАТЬ \";\" КАК А ПОМЕСТИТЬ ВТ // ;\n;\n\n////\nВЫБРАТЬ * ИЗ ВТ\n;\n");
        assert_eq!(v.len(), 2);
        assert_eq!((v[0]["temp"].as_str(), v[0]["line"].as_u64()), (Some("ВТ"), Some(0)));
        assert_eq!(v[1]["temp"], "");
    }

    #[test]
    fn explains_errors() {
        let e = error("{ВнешняяОбработка.ПосредникПомощника.Форма.Форма.Форма(212)}: Ошибка при вызове метода контекста (Выполнить)\n\t\tВыполнить(ИИ_Текст);\nпо причине:\n{(2, 5)}: Переменная не определена (Прайс)\nА = <<?>>Прайс;", 3, 8);
        assert_eq!((e["line"].as_u64(), e["col"].as_u64()), (Some(1), Some(4)));
        assert_eq!(e["text"], "Переменная не определена (Прайс)\nА = ⟶Прайс;");
        let e = error("{(3)}: Деление на 0\nВ = А / Б;\n{ВнешняяОбработка.ПосредникПомощника.Форма.Форма.Форма(240)}:Выполнить(ИИ_Текст);\n{ВнешняяОбработка.ПосредникПомощника.Форма.Форма.Форма(190)}:ВыполнитьКод(Вход, Адрес, Ответ);\n", 3, 8);
        assert_eq!((e["line"].as_u64(), e["text"].as_str()), (Some(2), Some("Деление на 0\nВ = А / Б;")));
        let e = error("{ВнешняяОбработка.Код0a1b.МодульОбъекта(3)}: Деление на 0\n\tВозврат 1/0;", 9, 0);
        assert_eq!((e["line"].as_u64(), e["text"].as_str()), (Some(2), Some("Деление на 0\nВозврат 1/0;")));
    }

    /// Настоящая 1С: AI1C_BASE=папка пробной базы, запуск с --ignored --nocapture. Открывает и сама закрывает базу.
    #[tokio::test]
    #[ignore]
    async fn real_console() {
        let exe = onec::platform(None).unwrap();
        let c = Console::default();
        let t = Instant::now();
        c.open(&exe, &std::env::var("AI1C_BASE").unwrap()).unwrap();
        while c.state()["state"] != "on" {
            assert!(t.elapsed() < Duration::from_secs(60), "{}", c.state());
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        println!("{:.1?} {}", t.elapsed(), c.state());
        let run = |text: &str, at: usize, args: &[&str], rollback: bool| c.code(Some(exe.clone()), Run { text: text.into(), at, args: args.iter().map(|a| a.to_string()).collect(), rollback, limit: 100 });
        for (name, r) in [
            ("text", run("А = 2;\nРезультат = А * 21;\nСообщить(\"Привет\");\nТ = Новый ТаблицаЗначений;\nТ.Колонки.Добавить(\"Имя\");\nТ.Добавить().Имя = \"я\";\nС = Новый Структура(\"К, М\", 1, Новый Массив);\nД = '20260131';", 0, &[], true).await),
            ("fail", run("А = 1;\nБ = 0;\nВ = А / Б;", 0, &[], true).await),
            ("syntax", run("А = 1;\nБ = Прайс + ;", 0, &[], true).await),
            ("body", run(CODE, 6, &[], true).await),
            ("method", run(CODE, 1, &["40", ""], true).await),
            ("method fail", run("Процедура А(Х)\n\tБ = 1 / Х;\nКонецПроцедуры", 1, &["0"], true).await),
            ("commit", run("НачатьТранзакцию();\nЗафиксироватьТранзакцию();\nЗафиксироватьТранзакцию();", 0, &[], true).await),
            ("query", c.query("ВЫБРАТЬ 1 КАК А, \"х\" КАК Б, NULL КАК Ц, &Дата КАК Г ПОМЕСТИТЬ ВТ ОБЪЕДИНИТЬ ВСЕ ВЫБРАТЬ 2, \"у\", 3, &Дата;\nВЫБРАТЬ А, Б, Ц, Г ИЗ ВТ ИТОГИ СУММА(А) ПО ОБЩИЕ, Б;\nУНИЧТОЖИТЬ ВТ", json!([{"name": "Дата", "value": "ТекущаяДатаСеанса()"}]), 100).await),
            ("query fail", c.query("ВЫБРАТЬ 1;\nВЫБРАТЬ Х ИЗ Нет", json!([]), 100).await),
            ("types", c.run(&json!({"what": "types", "text": "ВЫБРАТЬ 1 ГДЕ &П > 1"}), None).await),
        ] {
            println!("--- {name} {:.1?}\n{}", t.elapsed(), r.map_or_else(|e| e, |v| v.to_string()));
        }
        let dir = c.dir().unwrap();
        c.close();
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert!(!dir.exists());
    }
}
