//! Консоль кода и запросов. В базе работает обработка-посредник: человек сам входит в базу,
//! а помощник передаёт ей задания файлами из своей папки. Пароли к базам помощник не видит.
use crate::away::{self, Away};
use crate::onec::{self, Code};
use crate::spec::{Field, Spec};
use crate::{measure, patch, plan as dbms, query, start, tidy, update};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant, SystemTime};

const MODULE: &str = include_str!("../assets/console/Module.bsl");
const VERSION: &str = "14";
/// Код человека стоит в попытке, чтобы после ошибки показать, до чего дошли переменные.
const TRY: &str = "Попытка ";
const CATCH: &str = ";Исключение ИИ_Итог.Вставить(\"ИИ_Ошибка\", ПодробноеПредставлениеОшибки(ИнформацияОбОшибке())); КонецПопытки;\n";

/// Файл, в котором посредник из уже открытого окна найдёт папку обмена.
const NOTE: &str = "окно.txt";

struct Link {
    dir: PathBuf,
    /// Платформа, которой открыта база: ею же собираем обработки.
    exe: PathBuf,
    base: String,
    since: Instant,
    /// Панель уже знает, что база открылась.
    seen: bool,
    /// Когда смотрели, работает ли эта 1С.
    looked: Instant,
    /// 1С запускалась и с какого времени её нет.
    ran: bool,
    gone: Option<Instant>,
    /// База открыта для отладки.
    debug: Option<std::sync::Arc<crate::debug::Session>>,
    /// Окно, которое открыли до нас: помощник к нему только подключился.
    window: Option<crate::win::Win>,
    pid: u32,
    /// 1С спросила, можно ли открыть посредника, и мы показали её окно.
    asked: bool,
    /// Номер сеанса 1С.
    session: u32,
    /// Базу пришлось открыть без отладки: сервер 1С не пустил с ней. Здесь имя базы для памяти.
    plain: bool,
    place: String,
    /// База открыта на сервере по RDP.
    away: Option<std::sync::Arc<Away>>,
}

impl Link {
    /// Работает ли 1С, с которой связались.
    fn alive(&self) -> bool {
        if let Some(a) = &self.away {
            return a.alive();
        }
        match self.window {
            Some(_) => crate::win::running(self.pid),
            None => crate::win::started_with(&self.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
        }
    }

    /// Остановится ли код в этом окне. Чужое окно человек разрешает отлаживать сам.
    fn debugged(&self) -> bool {
        self.debug.as_ref().is_some_and(|d| !d.ended() && (self.window.is_none() && !self.away.as_ref().is_some_and(|a| a.attached()) || d.has(self.session)))
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Some(d) = &self.debug {
            d.retire();
        }
    }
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
    /// Сколько раз просили не ждать. Каждый запуск помнит число на своём начале, поэтому чужую остановку не примет за свою.
    stop: AtomicU64,
    /// Номер задания открыть форму, пока его ждут.
    opening: AtomicU64,
    /// 1С уже пишет планы запросов.
    planning: AtomicBool,
    /// Номер подключения: отменённое не должно открыть базу позже.
    turn: AtomicU64,
    /// Когда перестали ждать код, который 1С ещё выполняет.
    late: Mutex<Option<SystemTime>>,
    /// Обработки собираем по одной: вторая просьба о той же возьмёт готовую.
    making: tokio::sync::Mutex<()>,
    /// Серверы отладки по базам. Живут вместе с помощником, чтобы окно 1С не пришлось открывать ещё раз.
    servers: tokio::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<crate::debug::Session>>>,
    /// Номер последней просьбы собрать заранее.
    warm: AtomicU64,
}

/// Пока код выполняется, посредник не отмечается. Старая отметка значит «занята», а не «закрыта».
const QUIET: Duration = Duration::from_secs(12);

fn age(p: &Path) -> Option<Duration> {
    std::fs::metadata(p).ok()?.modified().ok()?.elapsed().ok()
}

/// По чему узнаём сервер отладки: где база, какая и чем открыта.
/// Ключи, с которыми 1С сразу открывает посредника.
fn execute(dir: &Path, exe: &Path) -> String {
    let bridge = dir.with_file_name(format!("ИИшница {VERSION} {}.epf", crate::platform::tag(exe)));
    format!("/Execute \"{}\" /C \"ai1c={}\"", bridge.display(), dir.display())
}

/// Базы, которые сервер 1С с отладкой по HTTP не открывает.
fn tcp_list() -> PathBuf {
    update::local().join("console").join("tcp.txt")
}

fn tcp(key: &str) -> bool {
    std::fs::read_to_string(tcp_list()).is_ok_and(|t| t.lines().any(|l| l == key))
}

fn set_tcp(key: &str, on: bool) {
    if tcp(key) != on {
        let mut all: Vec<String> = std::fs::read_to_string(tcp_list()).unwrap_or_default().lines().filter(|l| *l != key).map(str::to_owned).collect();
        if on {
            all.push(key.to_owned());
        }
        let _ = std::fs::write(tcp_list(), all.join("\n"));
    }
}

/// Почему в этой базе нет отладки.
pub const TCP: &str = "Сервер 1С открывает эту базу только с отладкой по протоколу TCP, а помощник умеет HTTP. Код и запросы работают, точки останова нет. Чтобы включить отладку, администратор запускает службу сервера 1С с ключами -debug -http, а в Конфигураторе выбирают отладку по HTTP. Потом отключите базу в помощнике и запустите отладку снова";

fn place(computer: Option<&str>, key: &str, exe: &Path) -> String {
    format!("{}|{key}|{}", computer.unwrap_or(""), crate::platform::tag(exe))
}

/// Папка журнала файловых баз этого компьютера.
pub fn plans() -> PathBuf {
    update::local().join("console").join("plan")
}

/// Журнал с планами: здесь или на сервере. Папка бывает сетевой, поэтому читаем в стороне от остальной работы.
enum Journal {
    Near(dbms::Log),
    Far(std::sync::Arc<Away>),
}

impl Journal {
    /// Второе значение: идёт ли уже запись.
    async fn open(away: &Option<std::sync::Arc<Away>>, dir: &Path, chosen: bool) -> Result<(Self, bool), String> {
        if let Some(a) = away {
            let v = a.plan("plan.open", json!({"dir": chosen.then_some(dir)})).await?;
            return Ok((Self::Far(a.clone()), v["on"] == true));
        }
        let dir = dir.to_owned();
        Ok((Self::Near(aside(move || dbms::Log::new(&dir)).await), true))
    }
    async fn reached(&mut self, mark: u64) -> Result<bool, String> {
        match self {
            Self::Near(l) => {
                let mut log = std::mem::take(l);
                let (log, yes) = aside(move || { log.read(); let yes = log.reached(mark); (log, yes) }).await;
                *l = log;
                Ok(yes)
            }
            Self::Far(a) => Ok(a.plan("plan.more", json!({"mark": mark})).await? == true),
        }
    }
    async fn collect(&self, mark: u64, count: usize) -> Result<Vec<Value>, String> {
        match self {
            Self::Near(l) => Ok(l.collect(mark, count)),
            Self::Far(a) => Ok(a.plan("plan.take", json!({"mark": mark, "count": count})).await?.as_array().cloned().unwrap_or_default()),
        }
    }
}

async fn aside<T: Send + Default + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap_or_default()
}

impl Console {
    /// Помощник закрывается: гасим отладку на серверах. Здешняя погаснет сама.
    pub fn quit(&self) {
        if let Ok(all) = self.servers.try_lock() {
            all.values().for_each(|d| d.quit());
        }
    }

    /// Сервер, на котором открыта база.
    pub fn far(&self) -> Option<crate::far::Server> {
        self.away().map(|a| a.server.clone())
    }

    /// Сервер отладки для базы: прежний, если он работает, или новый. `key`: строка соединения.
    /// `far`: на каком сервере, если база там.
    pub async fn server(&self, far: Option<crate::far::Server>, exe: &Path, key: &str, alias: &str) -> Result<std::sync::Arc<crate::debug::Session>, String> {
        let mut all = self.servers.lock().await;
        all.retain(|_, d| !d.ended());
        let key = place(far.as_ref().map(|f| &*f.computer), key, exe);
        if let Some(d) = all.get(&key) {
            return Ok(d.clone());
        }
        let d = match far {
            Some(f) => crate::debug::Session::start_far(f, exe, alias).await?,
            None => crate::debug::Session::start(exe, alias).await?,
        };
        all.insert(key, d.clone());
        Ok(d)
    }

    /// Открыть базу в новом окне.
    pub fn open(&self, exe: &Path, base: &str, debug: Option<std::sync::Arc<crate::debug::Session>>) -> Result<(), String> {
        self.link(exe, base, debug, None)
    }

    /// Подключиться к окну 1С, которое уже открыто: посредник откроется в нём.
    pub fn attach(&self, exe: &Path, base: &str, window: crate::win::Win) -> Result<(), String> {
        if !window.alive() {
            return Err("Этого окна 1С уже нет".into());
        }
        self.link(exe, base, None, Some(window))
    }

    /// Собрать посредника, если его ещё нет, и открыть его: в новом окне базы или в готовом.
    fn link(&self, exe: &Path, base: &str, debug: Option<std::sync::Arc<crate::debug::Session>>, window: Option<crate::win::Win>) -> Result<(), String> {
        self.close();
        let turn = self.turn.load(SeqCst);
        let home = update::local().join("console");
        // Папки прошлых запусков, которые не успели убраться.
        for e in std::fs::read_dir(&home).into_iter().flatten().flatten() {
            if e.path().is_dir() && age(&e.path()).is_some_and(|a| a > Duration::from_secs(86_400)) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        let platform = crate::platform::tag(exe);
        let bridge = home.join(format!("ИИшница {VERSION} {platform}.epf"));
        if !bridge.is_file() {
            build_bridge(exe, &bridge, &home.join(NOTE))?;
        }
        let dir = home.join(onec::uuid());
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        put(&dir, "0")?;
        if self.turn.load(SeqCst) != turn {
            let _ = std::fs::remove_dir_all(&dir);
            return Err("Подключение отменено".into());
        }
        let note = home.join(NOTE);
        let _ = std::fs::remove_file(&note);
        let key = place(None, &start::key(base), exe);
        let link = Link { dir: dir.clone(), exe: exe.to_owned(), base: base.to_owned(), since: Instant::now(), seen: false, looked: Instant::now(), ran: window.is_some(), gone: Some(Instant::now()).filter(|_| window.is_none()), debug: debug.clone(), window, pid: window.map_or(0, |w| w.thread_pid().1), asked: false, session: 0, plain: debug.is_none() && tcp(&key), place: key, away: None };
        if let Some(w) = window {
            std::fs::write(&note, format!("\u{feff}{}", dir.display())).map_err(|e| e.to_string())?;
            if let Err(e) = crate::win::drop_file(w, &bridge) {
                let _ = std::fs::remove_file(&note);
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
            *self.link.lock().unwrap() = Some(link);
            return Ok(());
        }
        start::launch(exe, "ENTERPRISE", base, &format!("{}{}", execute(&dir, exe), debug.as_ref().map_or(String::new(), |d| format!(" {}", d.keys()))))?;
        *self.link.lock().unwrap() = Some(link);
        Ok(())
    }

    /// Открыть базу на сервере. `window`: окно и процесс 1С, где она уже открыта, `base`: её имя для человека.
    /// `debug`: без отладки открывать незачем. Вызывать вне потоков tokio.
    pub fn open_far(&self, server: crate::far::Server, base: &str, window: Option<(i64, u64)>, debug: bool) -> Result<(), String> {
        self.close();
        let turn = self.turn.load(SeqCst);
        let ready = away::prepare(server, base, window, VERSION, BRIDGE, |version, note| bridge_files(version, note))?;
        let key = place(Some(&ready.server.computer), &ready.key, &ready.exe);
        let plain = !debug && tcp(&key);
        // Как и здесь: новое окно сразу готово к отладке, а если она не запустилась, база всё равно откроется.
        let session = match window {
            Some(_) => None,
            None if plain => None,
            None => match tokio::runtime::Handle::current().block_on(self.server(Some(ready.server.clone()), &ready.exe, &ready.key, &ready.alias)) {
                Err(e) if debug => return Err(e),
                d => d.ok(),
            },
        };
        let dir = update::local().join("console").join(onec::uuid());
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        if self.turn.load(SeqCst) != turn {
            let _ = std::fs::remove_dir_all(&dir);
            return Err("Подключение отменено".into());
        }
        let exe = ready.exe.clone();
        let away = match Away::start(ready, base, &dir, session.as_ref().and_then(|s| s.far_id())) {
            Ok(a) => a,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        };
        if self.turn.load(SeqCst) != turn {
            away.end(self.n.fetch_add(1, SeqCst) + 1);
            let _ = std::fs::remove_dir_all(&dir);
            return Err("Подключение отменено".into());
        }
        *self.link.lock().unwrap() = Some(Link { dir, exe, base: base.to_owned(), since: Instant::now(), seen: false, looked: Instant::now(), ran: window.is_some(), gone: Some(Instant::now()).filter(|_| window.is_none()), debug: session, window: None, pid: 0, asked: false, session: 0, plain, place: key, away: Some(away) });
        Ok(())
    }

    /// Эту базу прошлый раз пустили только без отладки.
    pub fn tcp(&self, exe: &Path, base: &str) -> bool {
        tcp(&place(None, &start::key(base), exe))
    }

    /// База открыта без отладки, потому что с ней сервер 1С не пускает.
    pub fn plain(&self) -> bool {
        self.link.lock().unwrap().as_ref().is_some_and(|l| l.plain)
    }

    fn away(&self) -> Option<std::sync::Arc<Away>> {
        self.link.lock().unwrap().as_ref()?.away.clone()
    }

    /// Имя сервера, если база открыта на нём.
    pub fn server_name(&self) -> Option<String> {
        self.away().map(|a| a.computer().to_owned())
    }

    /// Ещё одно окно той же базы под отладкой, например под другим пользователем.
    pub fn another(&self) -> Result<(), String> {
        let (exe, base, d, away) = {
            let l = self.link.lock().unwrap();
            let l = l.as_ref().ok_or("База не подключена")?;
            (l.exe.clone(), l.base.clone(), l.debug.clone().ok_or("База открыта без отладки")?, l.away.clone())
        };
        if let Some(a) = away {
            return a.another(&exe, &base, d.far_id());
        }
        start::launch(&exe, "ENTERPRISE", &base, &d.keys())
    }

    /// Сеанс отладки, если база открыта для неё.
    pub fn debug(&self) -> Option<std::sync::Arc<crate::debug::Session>> {
        self.link.lock().unwrap().as_ref()?.debug.clone().filter(|d| !d.ended())
    }

    /// Чем открыта база и её строка соединения, которую назвала 1С.
    pub fn opened(&self) -> Option<(PathBuf, String)> {
        let l = self.link.lock().unwrap();
        let l = l.as_ref()?;
        let about: Value = serde_json::from_str(&onec::decode(&std::fs::read(l.dir.join("alive.json")).ok()?)).ok()?;
        Some((l.exe.clone(), about["base"].as_str()?.to_owned()))
    }

    /// Отлаживать подключённую базу через этот сервер.
    pub fn debug_with(&self, d: std::sync::Arc<crate::debug::Session>) {
        if let Some(l) = self.link.lock().unwrap().as_mut() {
            l.debug = Some(d);
        }
    }

    /// Если это окно уже отлаживали, отладка в нём включена и сейчас.
    fn known(&self, l: &mut Link, about: &Value) {
        let Ok(all) = self.servers.try_lock() else { return };
        let key = place(l.away.as_ref().map(|a| a.computer()), &start::key_of(about["base"].as_str().unwrap_or("")), &l.exe);
        l.debug = all.get(&key).filter(|d| !d.ended() && d.has(l.session)).cloned();
    }

    fn dir(&self) -> Option<PathBuf> {
        self.link.lock().unwrap().as_ref().map(|l| l.dir.clone())
    }

    /// none, wait (человек входит в базу), on. Закрытую базу отключаем сами.
    pub fn state(&self) -> Value {
        let mut link = self.link.lock().unwrap();
        let Some(l) = link.as_mut() else { return json!({"state": "none"}) };
        let beat = l.dir.join("beat.txt");
        let quiet = age(&beat).is_some_and(|a| a > QUIET);
        let mut dead = false;
        if quiet && l.looked.elapsed() > Duration::from_secs(1) {
            l.looked = Instant::now();
            dead = !l.alive();
        }
        if dead || l.dir.join("closed.txt").exists() {
            let _ = std::fs::remove_dir_all(&l.dir);
            let base = link.take().unwrap().base.clone();
            self.planning.store(false, SeqCst);
            *self.late.lock().unwrap() = None;
            dbms::disable(&plans());
            return json!({"state": "none", "lost": base});
        }
        // Новая отметка появляется, только когда прошлый код закончился.
        let mut late = self.late.lock().unwrap();
        if let Some(t) = *late
            && std::fs::metadata(&beat).and_then(|m| m.modified()).is_ok_and(|m| m > t)
        {
            *late = None;
            // Ответ, которого уже не ждут, с данными базы не оставляем. Ответ на новый запуск не трогаем.
            let wanted = if self.busy.load(SeqCst) { format!("out-{}.json", self.n.load(SeqCst)) } else { String::new() };
            for f in std::fs::read_dir(&l.dir).into_iter().flatten().flatten().filter(|f| { let n = f.file_name(); let n = n.to_string_lossy(); n.starts_with("out-") && n != wanted }) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        let working = late.is_some() || quiet && !self.busy.load(SeqCst);
        drop(late);
        let about: Option<Value> = std::fs::read(l.dir.join("alive.json")).ok().and_then(|b| serde_json::from_str(&onec::decode(&b)).ok());
        if about.is_none() && l.looked.elapsed() > Duration::from_secs(1) {
            l.looked = Instant::now();
            if l.alive() {
                (l.ran, l.gone) = (true, None);
            } else {
                l.gone.get_or_insert_with(Instant::now);
            }
            if let Some(why) = given_up(l.ran, l.gone.map(|g| g.elapsed())) {
                let _ = std::fs::remove_dir_all(&l.dir);
                let base = link.take().unwrap().base.clone();
                return json!({"state": "none", "failed": base, "why": why});
            }
        }
        // Сервер 1С настроен на другой протокол отладки: открываем базу без неё.
        if about.is_none() && l.debug.is_some() && l.window.is_none() {
            let plain = match &l.away {
                Some(a) => a.plain(),
                None => crate::win::drop_held(&l.dir.file_name().unwrap_or_default().to_string_lossy()) && start::launch(&l.exe, "ENTERPRISE", &l.base, &execute(&l.dir, &l.exe)).is_ok(),
            };
            if plain {
                (l.debug, l.plain, l.gone) = (None, true, Some(Instant::now()));
            }
        }
        let asking = about.is_none() && (l.window.is_some_and(crate::win::asking) || l.away.as_ref().is_some_and(|a| a.asking()));
        if asking && !std::mem::replace(&mut l.asked, true) {
            match (&l.away, l.window) {
                (Some(a), _) => a.bring(),
                (None, w) => crate::win::bring(w.unwrap()),
            }
        }
        let (server, attached) = (l.away.as_ref().map(|a| a.computer().to_owned()), l.window.is_some() || l.away.as_ref().is_some_and(|a| a.attached()));
        match about {
            Some(a) => {
                if l.session == 0 {
                    l.session = a["session"].as_u64().unwrap_or(0) as u32;
                    if let Some(w) = l.window {
                        let _ = std::fs::remove_file(l.dir.with_file_name(NOTE));
                        l.base = a["base"].as_str().and_then(start::name_of).unwrap_or_else(|| w.title());
                    }
                }
                if l.session != 0 && !l.seen && l.window.is_none() && !l.away.as_ref().is_some_and(|a| a.attached()) {
                    set_tcp(&l.place, l.plain);
                }
                if l.debug.is_none() && !l.plain {
                    self.known(l, &a);
                }
                json!({"state": "on", "known": l.away.as_ref().map_or_else(|| start::listed(&l.base), |a| a.listed), "server": server, "cut": l.away.as_ref().is_some_and(|a| a.cut()), "debug": l.debugged(), "attached": attached, "asked": l.asked, "base": l.base, "about": a, "working": working, "fresh": !std::mem::replace(&mut l.seen, true)})
            }
            None => json!({"state": "wait", "server": server, "debug": l.debug.is_some(), "attached": attached, "asking": asking, "base": l.base, "seconds": l.since.elapsed().as_secs()}),
        }
    }

    /// Отключиться. Сама 1С остаётся открытой, закрывается только форма посредника.
    pub fn close(&self) {
        self.stop.fetch_add(1, SeqCst);
        self.turn.fetch_add(1, SeqCst);
        self.planning.store(false, SeqCst);
        *self.late.lock().unwrap() = None;
        dbms::disable(&plans());
        let link = self.link.lock().unwrap().take();
        if let Some(mut l) = link {
            // Отладку гасит тот, кто отключает базу, и до этого места.
            l.debug = None;
            let n = self.n.fetch_add(1, SeqCst) + 1;
            match &l.away {
                Some(a) => a.end(n),
                None => drop(put(&l.dir, &format!("{n}\r\nquit"))),
            }
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                let _ = std::fs::remove_dir_all(&l.dir);
            });
        }
    }

    pub fn stop_waiting(&self) {
        self.stop.fetch_add(1, SeqCst);
    }

    /// На чём остановилось открытие формы: queue (1С ещё не взяла задание), make (создаёт форму), show (показывает).
    pub fn step(&self) -> &'static str {
        let n = self.opening.load(SeqCst);
        let said = self.dir().filter(|_| n > 0).and_then(|d| std::fs::read(d.join("step.txt")).ok()).map(|b| onec::decode(&b)).unwrap_or_default();
        match said.trim_start_matches('\u{feff}').trim().split_once(' ') {
            Some((of, "make")) if of == n.to_string() => "make",
            Some((of, "show")) if of == n.to_string() => "show",
            _ => "queue",
        }
    }

    /// Передать задание и дождаться ответа. Файл ответа с данными базы сразу удаляется.
    pub async fn run(&self, job: &Value, file: Option<&Path>) -> Result<Value, String> {
        self.send(job, file, "run", self.stop.load(SeqCst), None).await
    }

    /// `mark`: значение `stop` на начале запуска, `limit`: сколько ждать ответа.
    async fn send(&self, job: &Value, file: Option<&Path>, how: &str, mark: u64, limit: Option<Duration>) -> Result<Value, String> {
        let dir = self.dir().filter(|_| self.state()["state"] == "on").ok_or("База не подключена")?;
        // Сразу после подключения помощник сам спрашивает базу о мелочах: это доли секунды.
        let asked = Instant::now();
        while self.busy.swap(true, SeqCst) {
            if asked.elapsed() > Duration::from_secs(4) {
                return Err("Прошлый запуск ещё не закончился".into());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let r = self.wait(&dir, job, file, how, mark, limit).await;
        self.busy.store(false, SeqCst);
        r
    }

    async fn wait(&self, dir: &Path, job: &Value, file: Option<&Path>, how: &str, mark: u64, limit: Option<Duration>) -> Result<Value, String> {
        let n = self.n.fetch_add(1, SeqCst) + 1;
        let began = Instant::now();
        if how == "form" {
            self.opening.store(n, SeqCst);
        }
        let files = file.map_or(String::new(), |f| f.display().to_string());
        let away = self.away();
        match away.clone() {
            Some(a) => {
                let (to, how, job) = (dir.to_owned(), how.to_owned(), job.clone());
                tokio::task::spawn_blocking(move || a.job(&to, n, &how, &files, &job)).await.map_err(|e| e.to_string())??;
            }
            None => put(dir, &format!("{n}\r\n{how}\r\n{files}\r\n{job}"))?,
        }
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
            if away.as_ref().is_some_and(|a| a.cut()) && began.elapsed() > Duration::from_secs(30) {
                return Err("Связь с сервером прервалась, ответа нет. Код на сервере мог выполниться".into());
            }
            let over = limit.is_some_and(|l| began.elapsed() > l);
            if over || self.stop.load(SeqCst) != mark {
                // Если 1С задание ещё не взяла, оно уже и не начнётся.
                match &away {
                    Some(a) => a.drop_job(),
                    None => drop(std::fs::remove_file(dir.join("job.txt"))),
                }
                *self.late.lock().unwrap() = Some(SystemTime::now());
                if over {
                    return Err("выполняется дольше минуты, ждать не стал".into());
                }
                return Err("Ожидание остановлено. В самой 1С код может ещё выполняться: новый запуск начнётся после него. Прервать его можно в окне 1С".into());
            }
        }
    }
}

/// Номера обработки и её формы.
fn numbers(files: &std::collections::BTreeMap<String, String>, name: &str) -> String {
    let get = |p: String| files.get(&p).and_then(|x| Some(x.split_once("uuid=\"")?.1.split_once('"')?.0.to_owned())).unwrap_or_default();
    format!("{} {}", get(format!("{name}.xml")), get(format!("{name}/Forms/Форма.xml")))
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

pub fn build_bridge(exe: &Path, out: &Path, note: &Path) -> Result<(), String> {
    onec::assemble(exe, &update::local().join("build"), BRIDGE, &[], out, |version| bridge_files(version, &note.display().to_string()))
}

const BRIDGE: &str = "ПосредникПомощника";

/// Описание посредника. `note`: файл, в котором он найдёт папку обмена.
fn bridge_files(version: &str, note: &str) -> std::collections::BTreeMap<String, String> {
    let state = Field { name: "Состояние".into(), title: "Состояние".into(), kind: "Строка".into(), required: false };
    let mut spec = Spec { name: BRIDGE.into(), title: "ИИшница 1С: консоль".into(), attributes: vec![state], ..Default::default() };
    spec.normalize();
    let mut f = onec::files(&spec, &Code::default(), version);
    for (path, text) in f.iter_mut() {
        if path.ends_with("Ext/Form/Module.bsl") {
            *text = MODULE.replace("%ОКНО%", note);
        } else if path.ends_with("Ext/Form.xml") {
            *text = text.replace("</Events>", "<Event name=\"OnOpen\">ПриОткрытии</Event><Event name=\"OnClose\">ПриЗакрытии</Event></Events>");
        }
    }
    f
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
        if out.len() < 60 && !c[1].starts_with("ИИ_") && !out.iter().any(|o| o.to_lowercase() == c[1].to_lowercase()) {
            out.push(c[1].to_owned());
        }
    }
    // Итог показываем первым.
    out.sort_by_key(|n| !matches!(n.to_lowercase().as_str(), "результат" | "итог"));
    out
}

/// Что запуск меняет в данных или делает за пределами базы: сам код и свои методы, до которых он доходит.
fn writes(text: &str, kind: &Kind) -> Vec<&'static str> {
    let all = patch::methods(text);
    let t: Vec<query::Token> = query::tokens(text).into_iter().filter(|t| t.kind != query::Kind::Comment).collect();
    let mut todo: Vec<(usize, usize)> = match kind {
        Kind::Text => vec![(0, usize::MAX)],
        Kind::Body(i) => vec![(*i, usize::MAX)],
        Kind::Method(m) => vec![(m.from, m.to)],
    };
    let mut done = std::collections::HashSet::new();
    let mut out = vec![];
    while let Some((from, to)) = todo.pop() {
        if !done.insert(from) {
            continue;
        }
        let a = t.partition_point(|x| x.line < from);
        let b = t.partition_point(|x| x.line < to);
        for i in a..b {
            if t[i].kind != query::Kind::Word {
                continue;
            }
            let next = |s: &str| t.get(i + 1).is_some_and(|n| n.text == s);
            let own = i == 0 || t[i - 1].text != ".";
            if own && next("(")
                && let Some(m) = all.iter().find(|m| m.name.to_lowercase() == t[i].low)
            {
                todo.push((m.from, m.to));
                continue;
            }
            let what = match t[i].low.as_str() {
                "записать" | "write" if next("(") => "Записать",
                "удалить" | "delete" if next("(") => "Удалить",
                "установитьпометкуудаления" | "setdeletionmark" if next("(") => "УстановитьПометкуУдаления",
                "удалитьфайлы" | "deletefiles" if next("(") => "УдалитьФайлы",
                "запуститьприложение" | "runapp" | "начатьзапускприложения" if next("(") => "ЗапуститьПриложение",
                "командасистемы" | "system" if own && next("(") => "КомандаСистемы",
                // Что внутри строки с кодом, заранее не видно.
                "выполнить" | "execute" if own && next("(") => "Выполнить",
                "httpсоединение" | "httpconnection" => "HTTPСоединение",
                "интернетпочта" | "internetmail" => "ИнтернетПочта",
                "фоновыезадания" | "backgroundjobs" => "ФоновыеЗадания",
                "установить" | "set" if next("(") && (i.saturating_sub(6)..i).any(|k| matches!(t[k].low.as_str(), "константы" | "constants") && t[k].line == t[i].line) => "Константы",
                _ => continue,
            };
            if !out.contains(&what) {
                out.push(what);
            }
        }
    }
    out
}

pub fn describe(text: &str, at: usize, own: Option<&Own>) -> Result<Value, String> {
    let kind = plan(text, at)?;
    let (name, params) = match &kind {
        Kind::Text => (String::new(), vec![]),
        Kind::Body(_) => ("код модуля".into(), vec![]),
        Kind::Method(m) => (m.name.clone(), tidy::params(&m.head).into_iter().map(|p| json!({"name": p.name, "optional": p.optional, "value": query::value_for(&p.name)})).collect()),
    };
    Ok(json!({"client": client(text, &kind), "name": name, "params": params, "writes": writes(text, &kind), "lack": own.map_or(&[][..], |o| &o.lack), "opens": own.is_some_and(|o| o.opens), "build": kind != Kind::Text}))
}

fn keep(vars: &[(String, String)]) -> String {
    vars.iter().map(|(n, x)| format!("Попытка ИИ_Итог.Вставить(\"{n}\", {x}); Исключение ИИ_Нет = Истина; КонецПопытки;\n")).collect()
}

fn wrapped(text: &str) -> String {
    let vars: Vec<(String, String)> = names(text).into_iter().map(|n| (n.clone(), n)).collect();
    format!("{TRY}{}\n{CATCH}{}", text.replace('\r', ""), keep(&vars))
}

/// Метод с директивой &НаКлиенте.
fn at_client(text: &str, m: &patch::Method) -> bool {
    side(text, m).is_some_and(|s| matches!(s.as_str(), "наклиенте" | "atclient"))
}

/// Директива метода без знака &.
fn side(text: &str, m: &patch::Method) -> Option<String> {
    text.lines().skip(m.from).take(m.to - m.from).find_map(|l| Some(l.trim_start().strip_prefix('&')?.chars().take_while(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()))
}

/// Запуск идёт на клиенте: так помечен сам метод.
fn client(text: &str, kind: &Kind) -> bool {
    matches!(kind, Kind::Method(m) if at_client(text, m))
}

/// Код для запуска: с отметками времени и без методов другой стороны.
fn ready(text: &str, kind: &Kind, client: bool, timed: bool) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let all = patch::methods(text);
    if client {
        // Без директивы метод формы работает на сервере, а человек выбрал клиент.
        for m in all.iter().filter(|m| side(text, m).is_none()) {
            let head = |l: &String| ["процедура", "функция", "procedure", "function"].iter().any(|w| l.trim_start().to_lowercase().starts_with(w));
            if let Some(l) = lines[m.from..m.to].iter_mut().find(|l| head(l)) {
                l.insert_str(0, "&НаКлиенте ");
            }
        }
    } else {
        for m in all.iter().filter(|m| at_client(text, m) && *kind != Kind::Method((*m).clone())) {
            lines[m.from..m.to].iter_mut().for_each(String::clear);
        }
    }
    let text = lines.join("\n");
    if client {
        // Сообщения клиентского кода собираем сами: окно 1С обычно свёрнуто.
        lines = said(&text, &all).lines().map(str::to_owned).collect();
    }
    if !timed {
        return lines.join("\n");
    }
    let mut parts: Vec<measure::Part> = all.iter().filter(|m| at_client(&text, m) == client).map(|m| measure::Part { from: m.from, to: m.to, body: false }).collect();
    if let Kind::Body(i) = kind {
        parts.push(measure::Part { from: *i, to: lines.len(), body: true });
    }
    measure::mark(&lines.join("\n"), &parts)
}

fn said(text: &str, all: &[patch::Method]) -> String {
    let t = query::tokens(text);
    let servers: Vec<(usize, usize)> = all.iter().filter(|m| !at_client(text, m)).map(|m| (m.from, m.to)).collect();
    let mut out = String::new();
    let mut at = 0;
    for (i, k) in t.iter().enumerate() {
        let call = matches!(k.low.as_str(), "сообщить" | "message") && t.get(i + 1).is_some_and(|n| n.text == "(") && (i == 0 || t[i - 1].text != ".");
        if call && !servers.iter().any(|m| (m.0..m.1).contains(&k.line)) {
            out.push_str(&text[at..k.at]);
            out.push_str("ИИ_Сообщить");
            at = k.end();
        }
    }
    out + &text[at..]
}

/// Кадры стека с переменными. Ошибку, которую код поймал сам, забываем, как только пришла другая.
const FRAMES: &str = r#"Процедура ИИ_Сбой(ИИ_М, ИИ_К, ИИ_Ош)
	ИИ_Т = КраткоеПредставлениеОшибки(ИИ_Ош);
	Если ИИ_Кадры = Неопределено Или ИИ_Слово <> ИИ_Т Тогда
		ИИ_Кадры = Новый Массив;
		ИИ_Слово = ИИ_Т;
		ИИ_Полно = ПодробноеПредставлениеОшибки(ИИ_Ош);
	КонецЕсли;
	Если ИИ_Кадры.Количество() < 12 Тогда
		ИИ_Кадры.Добавить(Новый Структура("method, vars", ИИ_М, ИИ_К));
	КонецЕсли;
КонецПроцедуры
Процедура ИИ_Отдать(ИИ_Итог)
	Если ИИ_Кадры <> Неопределено И СтрНайти(ИИ_Итог.ИИ_Ошибка, ИИ_Слово) > 0 Тогда
		ИИ_Итог.ИИ_Ошибка = ИИ_Полно;
		ИИ_Итог.Вставить("ИИ_Кадры", ИИ_Кадры);
	КонецЕсли;
КонецПроцедуры"#;

/// Поставить методы в попытки. Вставки стоят после заголовка и перед концом метода, строки остаются на местах.
fn catching(text: &str) -> String {
    let all = query::tokens(text);
    let lines: Vec<&str> = text.lines().collect();
    let mut put: Vec<(usize, String)> = vec![];
    for m in patch::methods(text) {
        let t: Vec<&query::Token> = all.iter().filter(|t| (m.from..m.to).contains(&t.line) && t.kind != query::Kind::Comment).collect();
        let is = |i: usize, w: &[&str]| t.get(i).is_some_and(|x| x.kind == query::Kind::Word && w.contains(&x.low.as_str()));
        let Some(mut i) = (0..t.len()).find(|i| is(*i, &["процедура", "функция", "procedure", "function"])) else { continue };
        let mut depth = 0;
        while i < t.len() {
            depth += match t[i].text.as_str() { "(" => 1, ")" => -1, _ => 0 };
            i += 1;
            if depth == 0 && t[i - 1].text == ")" {
                break;
            }
        }
        if is(i, &["экспорт", "export"]) {
            i += 1;
        }
        // Объявления переменных стоят только в начале метода.
        while is(i, &["перем", "var"]) {
            while i < t.len() && t[i].text != ";" {
                i += 1;
            }
            i += 1;
        }
        let Some(end) = (i..t.len()).find(|k| is(*k, &["конецпроцедуры", "конецфункции", "endprocedure", "endfunction"])) else { continue };
        // Пустому методу ломаться не на чем, а код в строке заголовка не трогаем.
        if end == i || i == 0 || t[i].line == t[i - 1].line || is(0, &["асинх", "async"]) {
            continue;
        }
        let body = lines[m.from..m.to].join("\n");
        let mut vars: Vec<String> = tidy::params(&m.head).into_iter().map(|p| p.name).collect();
        vars.extend(names(&body));
        vars.extend((i..end).filter(|k| is(*k, &["каждого", "each"])).filter_map(|k| t.get(k + 1).map(|x| x.text.clone())));
        let mut seen = std::collections::HashSet::new();
        let keep: String = vars.iter().filter(|v| !v.starts_with("ИИ_") && seen.insert(v.to_lowercase())).take(40).map(|v| format!("ИИ_К.Вставить(\"{v}\", {v}); ")).collect();
        put.push((t[i - 1].end(), " Попытка".into()));
        put.push((t[end].at, format!(";Исключение ИИ_Ош = ИнформацияОбОшибке(); ИИ_К = Новый Структура; {keep}ИИ_Сбой(\"{}\", ИИ_К, ИИ_Ош); ВызватьИсключение; КонецПопытки; ", m.name)));
    }
    let mut out = text.to_owned();
    for (at, x) in put.into_iter().rev() {
        out.insert_str(at, &x);
    }
    out
}

/// Модуль временной обработки, а для клиента модуль её формы. Номера строк те же, что в редакторе.
/// `caught`: при ошибке запомнить переменные каждого метода, через который она прошла.
fn module(text: &str, kind: &Kind, args: &[String], client: bool, timed: bool, caught: bool) -> String {
    let side = if client { "&НаКлиенте " } else { "" };
    let whole = ready(text, kind, client, timed);
    let mut lines: Vec<String> = if caught { catching(&whole) } else { whole }.lines().map(|l| if !client && l.trim_start().starts_with('&') { String::new() } else { l.to_owned() }).collect();
    let extra = format!("{}{}{}", if caught { "Если ИИ_Итог.Свойство(\"ИИ_Ошибка\") Тогда ИИ_Отдать(ИИ_Итог); КонецЕсли;\n" } else { "" }, if timed { "Если ИИ_Сч <> Неопределено Тогда ИИ_Итог.Вставить(\"ИИ_Замер\", ИИ_Собрать()); КонецЕсли;\n" } else { "" }, if client { "ИИ_Итог.Вставить(\"ИИ_Сообщения\", ИИ_Слова());\n" } else { "" });
    match kind {
        Kind::Body(i) => {
            let vars: Vec<(String, String)> = names(&lines[*i..].join("\n")).into_iter().map(|n| (n.clone(), n)).collect();
            lines[*i] = format!("{side}Функция ИИ_Тело(ИИ_П) Экспорт ИИ_Итог = Новый Структура; {TRY}{}", lines[*i]);
            lines.push(format!("{CATCH}{}{extra}Возврат ИИ_Итог;\nКонецФункции", keep(&vars)));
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
            // С замером ошибка не должна оборвать запуск: до неё время уже посчитано.
            let call = if timed || client || caught { format!("{TRY}{call}\n{CATCH}") } else { call };
            lines.push(format!("{side}Функция ИИ_Тело(ИИ_П) Экспорт\nИИ_Итог = Новый Структура;\n{set}{call}\n{}{extra}Возврат ИИ_Итог;\nКонецФункции", keep(&back)));
        }
        Kind::Text => {}
    }
    let mut own = String::new();
    if timed {
        own += "ИИ_Сч, ИИ_Вр, ";
        lines.push(measure::helpers(side));
    }
    if caught {
        own += "ИИ_Кадры, ИИ_Слово, ИИ_Полно, ";
        lines.push(FRAMES.into());
    }
    if client {
        own += "ИИ_Речь, ";
        lines.push("&НаКлиенте Процедура ИИ_Сообщить(ИИ_Т, ИИ_С = Неопределено) Если ИИ_Речь = Неопределено Тогда ИИ_Речь = Новый Массив; КонецЕсли; ИИ_Речь.Добавить(Строка(ИИ_Т)); КонецПроцедуры\n&НаКлиенте Функция ИИ_Слова() Возврат ?(ИИ_Речь = Неопределено, Новый Массив, ИИ_Речь); КонецФункции".into());
    }
    // Переменные модуля стоят раньше методов, но не в строке препроцессора.
    if let (Some(v), Some(l)) = (own.strip_suffix(", "), lines.iter_mut().find(|l| !l.trim_start().starts_with('#'))) {
        *l = format!("{side}Перем {v}; {l}");
    }
    lines.join("\n")
}

/// Из ответа 1С оставить слова об ошибке в коде человека и её место.
fn error(text: &str, total: usize, shift: usize) -> Value {
    let here = regex::Regex::new(r"\{(?:ВнешняяОбработка\.Код\w+\.(?:МодульОбъекта|Форма\.Форма\.Форма))?\((\d+)(?:,\s*(\d+))?\)\}").unwrap();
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
        // Строка ниже кода человека: её дописали мы, чтобы его вызвать.
        let ours = !out.is_empty() && here.captures(l).is_some_and(|c| c.get(1).is_some_and(|n| n.as_str().parse::<usize>().is_ok_and(|n| n > total)));
        let own = ours || skip && l.starts_with(char::is_whitespace) || l.contains("ИИ_") || l.starts_with("Ошибка инициализации модуля");
        skip = false;
        let l = mark.replace(l, "").replace("<<?>>", "⟶");
        let l = l.trim().trim_start_matches(TRY).to_owned();
        if !own && !l.is_empty() && !l.eq_ignore_ascii_case("по причине:") && !out.contains(&l) {
            out.push(l);
        }
    }
    json!({"text": out.join("\n"), "line": place.map(|p| p.0 - 1), "col": place.map(|p| p.1.saturating_sub(1 + if p.0 == 1 { shift } else { 0 }))})
}

/// Реквизиты обработки или другого объекта, в модуле которого стоит код. Во временной обработке их
/// нет, поэтому объявляем переменными модуля, а значения берём из настоящего объекта и с формы.
pub struct Own {
    pub names: Vec<String>,
    /// Что показать после запуска вместе с переменными и табличная ли это часть.
    pub show: Vec<(String, bool)>,
    pub code: String,
    /// Вид и имя объекта, значения с формы.
    pub about: Value,
    pub file: Option<PathBuf>,
    /// Нужны запуску, а с формы ещё не прочитаны.
    pub lack: Vec<String>,
    pub opens: bool,
    /// Путь и имя реквизитов, значения которых можно оставить для следующего запуска, и табличная ли это часть.
    pub after: Vec<(String, String, bool)>,
}

impl Own {
    fn put(&self, text: &str) -> String {
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        if let Some(l) = lines.iter_mut().find(|l| !l.trim_start().starts_with('#')) {
            *l = format!("Перем {}; {l}", self.names.iter().map(|n| format!("{n} Экспорт")).collect::<Vec<_>>().join(", "));
        }
        let show: String = self.show.iter().map(|(n, table)| format!("Если Не ИИ_Итог.Свойство(\"{n}\") Тогда {} КонецЕсли;\n", if *table { format!("Попытка ИИ_Итог.Вставить(\"{n}\", {n}.Выгрузить()); Исключение ИИ_Итог.Вставить(\"{n}\", {n}); КонецПопытки;") } else { format!("ИИ_Итог.Вставить(\"{n}\", {n});") })).collect();
        let after: String = self.after.iter().map(|(p, n, table)| format!("Попытка ИИ_З.Вставить(\"{p}\", {n}{}); Исключение ИИ_З = ИИ_З; КонецПопытки;\n", if *table { ".Выгрузить()" } else { "" })).collect();
        format!("{}\n{}\nПроцедура ИИ_После(ИИ_Итог) Экспорт\n{show}КонецПроцедуры\nФункция ИИ_Значения() Экспорт\nИИ_З = Новый Соответствие;\n{after}Возврат ИИ_З;\nКонецФункции", lines.join("\n"), self.code)
    }
}

pub struct Run {
    pub own: Option<Own>,
    pub text: String,
    pub at: usize,
    pub args: Vec<String>,
    pub rollback: bool,
    pub limit: u64,
    /// Измерить время каждой строки.
    pub timed: bool,
    /// Выполнить в клиентском приложении. Без указания решает директива метода.
    pub client: Option<bool>,
    /// Запуск для отладки и его точки останова.
    pub debug: Option<Vec<crate::debug::Point>>,
    /// Вернуть значения реквизитов после запуска.
    pub keep: bool,
    /// Рассказать, что запуск изменил бы в базе. Только вместе с откатом.
    pub watch: bool,
}

impl Console {
    /// Собрать обработку заранее, пока человек ещё пишет: запуск возьмёт готовую.
    pub async fn warm(&self, exe: Option<PathBuf>, r: Run) -> Result<Value, String> {
        let turn = self.warm.fetch_add(1, SeqCst) + 1;
        self.prepare(exe, &r, Some(turn)).await.map(|p| json!(p.1.is_some()))
    }

    /// Что запускать, готовая обработка для этого и клиент ли это.
    async fn prepare(&self, exe: Option<PathBuf>, r: &Run, turn: Option<u64>) -> Result<(Kind, Option<PathBuf>, bool), String> {
        let mut kind = plan(&r.text, r.at)?;
        let client = r.client.unwrap_or_else(|| client(&r.text, &kind));
        let own = r.own.as_ref().filter(|_| !client);
        if let (true, Kind::Text) = (client || r.timed || r.debug.is_some() || own.is_some(), &kind) {
            // Отметкам, клиенту и отладке нужен настоящий модуль.
            kind = Kind::Body(r.text.lines().position(plain).unwrap_or(0));
        }
        let mut file = None;
        if kind != Kind::Text {
            let opened = self.link.lock().unwrap().as_ref().map(|l| l.exe.clone());
            let exe = opened.or(exe).ok_or(crate::platform::NONE)?;
            // В отладчике значения видно и так, а лишние попытки мешали бы остановке на ошибке.
            let text = module(&r.text, &kind, &r.args, client, r.timed, !client && r.debug.is_none());
            let text = own.map_or(text.clone(), |o| o.put(&text));
            match self.assembled(exe, text, client, turn).await? {
                Some(out) => file = Some(out),
                None => return Ok((kind, None, client)),
            }
        }
        Ok((kind, file, client))
    }

    /// Временная обработка с этим модулем. Пусто, если заготовка уже не нужна.
    async fn assembled(&self, exe: PathBuf, text: String, client: bool, turn: Option<u64>) -> Result<Option<PathBuf>, String> {
        let mark: String = {
            use sha2::{Digest, Sha256};
            Sha256::digest(text.as_bytes()).iter().take(6).map(|b| format!("{b:02x}")).collect()
        };
        let dir = self.dir().ok_or("База не подключена")?;
        let out = dir.join(format!("{mark}.epf"));
        let _one = self.making.lock().await;
        // Пока ждали очереди, текст могли поменять.
        if turn.is_some_and(|t| t != self.warm.load(SeqCst)) {
            return Ok(None);
        }
        if !out.is_file() {
            let (to, away) = (out.clone(), self.away());
            tokio::task::spawn_blocking(move || {
                let spec = Spec { name: format!("Код{mark}"), title: "Код из помощника".into(), ..Default::default() };
                let files = |version: &str| {
                    let mut f = onec::files(&spec, &Code::default(), version);
                    f.insert(if client { format!("{}/Forms/Форма/Ext/Form/Module.bsl", spec.name) } else { format!("{}/Ext/ObjectModule.bsl", spec.name) }, text.clone());
                    // По номерам отладка узнаёт этот код в базе.
                    let _ = std::fs::write(to.with_extension("id"), numbers(&f, &spec.name));
                    if client {
                        // Событиям формы в этом модуле отвечать нечем.
                        let events = regex::Regex::new(r"(?s)<Events>.*?</Events>").unwrap();
                        if let Some(x) = f.get_mut(&format!("{}/Forms/Форма/Ext/Form.xml", spec.name)) {
                            *x = events.replace_all(x, "").into_owned();
                        }
                    }
                    f
                };
                match away {
                    // Собирает платформа сервера: файл новой версии старая не откроет.
                    Some(a) => {
                        a.build(&exe, &spec.name, &files(&a.format(&exe)?), &format!("{mark}.epf"))?;
                        std::fs::write(&to, "").map_err(|e| e.to_string())
                    }
                    None => onec::assemble(&exe, &update::local().join("build"), &spec.name, &[], &to, files),
                }
            })
            .await
            .map_err(|e| e.to_string())??;
        }
        Ok(Some(out))
    }

    /// Выполнить функцию ради состава её результата и самих данных: первых ста строк. Изменения в базе всегда откатываются.
    pub async fn shape(&self, module: String, lines: usize, values: Vec<(String, String)>) -> Result<(String, Value), String> {
        let exe = self.link.lock().unwrap().as_ref().map(|l| l.exe.clone()).ok_or("База не подключена")?;
        let mark = self.stop.load(SeqCst);
        let file = self.assembled(exe, module, false, None).await?;
        if self.stop.load(SeqCst) != mark {
            return Err("Запуск отменён, функция не выполнялась".into());
        }
        let job = json!({"what": "code", "text": "", "args": [], "rollback": true, "limit": 100, "values": values});
        // Время идёт с передачи в базу: сборка сюда не входит.
        let mut v = self.send(&job, file.as_deref(), "run", mark, Some(Duration::from_secs(60))).await?;
        if let Some(e) = v["error"].as_str() {
            return Err(error(e, lines, 0)["text"].as_str().unwrap_or("").to_owned());
        }
        let said = v["messages"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
        Ok((said, v["vars"][0].take()))
    }

    /// Форма обработки или отчёта: открыть её (`open`) либо только прочитать, если она уже открыта.
    /// Пусто, если такой формы на экране нет.
    pub async fn form(&self, open: bool, about: &Value, file: Option<PathBuf>) -> Result<Option<Vec<crate::held::Field>>, String> {
        let mark = self.stop.load(SeqCst);
        // Прошлое ожидание только что остановили: ему нужно мгновение, чтобы закончиться.
        for _ in 0..25 {
            if !self.busy.load(SeqCst) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        let mut job = about.clone();
        job["act"] = if open { "open" } else { "read" }.into();
        // Сам файл может быть занят конфигуратором, поэтому 1С получает копию.
        let copy = match file.filter(|_| open) {
            Some(f) => {
                let to = self.dir().ok_or("База не подключена")?.join("form.epf");
                std::fs::copy(&f, &to).map_err(|e| format!("Файл {} не прочитан: {e}", f.display()))?;
                Some(to)
            }
            None => None,
        };
        // Открывать форму может и человек: он отвечает на вопросы 1С, поэтому срока тут нет, есть кнопка «Отменить».
        let v = self.send(&job, copy.as_deref(), "form", mark, (!open).then_some(Duration::from_secs(15))).await;
        if let Some(c) = copy {
            let _ = std::fs::remove_file(c);
        }
        let mut v = v?;
        if let Some(e) = v["error"].as_str() {
            return Err(error(e, 0, 0)["text"].as_str().unwrap_or("").to_owned());
        }
        if v["form"] == "" {
            return Ok(None);
        }
        serde_json::from_value(v["fields"].take()).map(Some).map_err(|e| e.to_string())
    }

    /// Показать окно подключённой базы: там человек заполняет форму.
    pub fn bring(&self) {
        if let Some(a) = self.away() {
            return a.bring();
        }
        if let Some(w) = self.link.lock().unwrap().as_ref().and_then(|l| l.window) {
            return crate::win::bring(w);
        }
        if let Some(mark) = self.dir().and_then(|d| Some(d.file_name()?.to_string_lossy().into_owned())) {
            crate::win::bring_started(&mark);
        }
    }

    pub async fn code(&self, exe: Option<PathBuf>, r: Run) -> Result<Value, String> {
        // Заготовки, которые ещё ждут очереди, больше не нужны.
        self.warm.fetch_add(1, SeqCst);
        let mark = self.stop.load(SeqCst);
        let (kind, file, client) = self.prepare(exe, &r, None).await?;
        // Остановили, пока обработка собиралась: в базу ничего не передано.
        if self.stop.load(SeqCst) != mark {
            return Err("Запуск отменён, код не выполнялся".into());
        }
        let debug = self.debug();
        let mut file = file;
        if let (Some(d), Some(f)) = (&debug, &file) {
            let object = std::fs::read_to_string(f.with_extension("id")).map_err(|e| format!("Обработка для отладки не готова: {e}"))?;
            let (object, form) = object.split_once(' ').unwrap_or((&object, ""));
            // 1С узнаёт обработку по адресу, с которого подключила её в первый раз.
            let address = match d.address(object) {
                Some(a) => a,
                None => {
                    let v = self.send(&Value::Null, Some(f), "place", mark, Some(QUIET)).await?;
                    v["address"].as_str().ok_or("1С не сказала, куда положила код")?.to_owned()
                }
            };
            d.own(&address, if client { form } else { object }, client, r.text.lines().count() as u32, r.debug.clone().unwrap_or_default()).await?;
            file = Some(address.into());
        }
        let mut job = json!({"what": "code", "text": if kind == Kind::Text { wrapped(&r.text) } else { String::new() }, "args": r.args, "rollback": r.rollback, "limit": r.limit, "watch": r.watch && r.rollback});
        let mut copy = None;
        if let Some(o) = r.own.as_ref().filter(|_| !client) {
            job["object"] = o.about.clone();
            job["object"]["keep"] = r.keep.into();
            // Сам файл может быть занят конфигуратором, поэтому 1С получает копию. Без файла хватит и значений.
            if let (Some(from), Some(f)) = (&o.file, &file) {
                let to = self.dir().ok_or("База не подключена")?.join("object.epf");
                if std::fs::copy(from, &to).is_ok() {
                    file = Some(format!("{}|{}", f.display(), to.display()).into());
                    copy = Some(to);
                }
            }
        }
        let v = self.send(&job, file.as_deref(), if client { "client" } else { "run" }, mark, None).await;
        if let Some(c) = copy {
            let _ = std::fs::remove_file(c);
        }
        if let Some(d) = debug {
            d.done().await;
        }
        let mut v = v?;
        if let Some(e) = v["error"].as_str() {
            v["error"] = error(e, r.text.lines().count(), if kind == Kind::Text { TRY.chars().count() } else { 0 });
            if r.timed || client {
                // Вставки сдвигают место внутри строки.
                v["error"]["col"] = Value::Null;
            }
        }
        Ok(v)
    }

    /// Запрос вместе с планом СУБД. Планы на сервере 1С пишет он сам, тогда `logs`: папка его журнала.
    pub async fn planned(&self, text: &str, params: Value, limit: u64, logs: Option<PathBuf>) -> Result<Value, String> {
        let server = self.state()["about"]["base"].as_str().is_some_and(|b| b.to_lowercase().starts_with("srvr"));
        if server && logs.is_none() {
            return Err("Для серверной базы план пишет сервер 1С. Настройте на нём журнал и укажите его папку".into());
        }
        let stop = self.stop.load(SeqCst);
        let away = self.away();
        let to = logs.clone().unwrap_or_else(plans);
        let (mut log, on) = Journal::open(&away, &to, logs.is_some()).await?;
        // Агент мог сам убрать настройку, если помощник долго молчал.
        if !on || !self.planning.load(SeqCst) {
            if logs.is_none() && away.is_none() {
                dbms::enable(&to)?;
                log = Journal::open(&away, &to, false).await?.0;
            }
            // Настройку журнала платформа перечитывает раз в минуту.
            let t = Instant::now();
            loop {
                let mark = self.n.fetch_add(1, SeqCst) * 1000 + 7_000_000_000;
                self.run(&json!({"what": "query", "parts": [], "params": [], "limit": 1, "rollback": false, "mark": mark}), None).await?;
                tokio::time::sleep(Duration::from_millis(2500)).await;
                if log.reached(mark).await? {
                    break;
                }
                if self.stop.load(SeqCst) != stop {
                    return Err("Ожидание остановлено".into());
                }
                if t.elapsed() > Duration::from_secs(if logs.is_some() { 20 } else { 100 }) {
                    return Err(if logs.is_some() { format!("В папке {} нет запросов консоли. Проверьте настройку журнала на сервере 1С и доступ к папке", to.display()) } else { "1С не начала записывать планы. Закройте базу, подключите её снова и повторите".into() });
                }
            }
            self.planning.store(true, SeqCst);
        }
        let (mut log, _) = Journal::open(&away, &to, logs.is_some()).await?;
        let mut v = self.ask(text, params, limit, true).await?;
        let mark = v["mark"].as_u64().unwrap_or(0);
        let count = split(text).len();
        // После ошибки последняя отметка стоит раньше.
        let done = v["parts"].as_array().map_or(0, |p| p.len()).min(count);
        let t = Instant::now();
        loop {
            if log.reached(mark + done as u64).await? || t.elapsed() > QUIET {
                break;
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        let mut plans = log.collect(mark, done).await?;
        let used = dbms::tables(&plans);
        if !used.is_empty()
            && let Ok(n) = self.run(&json!({"what": "names", "tables": used}), None).await
        {
            dbms::rename(&mut plans, &n["list"]);
        }
        for (p, plan) in v["parts"].as_array_mut().into_iter().flatten().zip(plans) {
            p["plans"] = plan;
        }
        Ok(v)
    }

    pub async fn query(&self, text: &str, params: Value, limit: u64) -> Result<Value, String> {
        self.ask(text, params, limit, false).await
    }

    async fn ask(&self, text: &str, params: Value, limit: u64, want: bool) -> Result<Value, String> {
        let parts = split(text);
        if parts.is_empty() {
            return Err("Запрос пуст".into());
        }
        // Запрос данных не меняет, а выражения параметров на всякий случай откатываем.
        let mark = if want { self.n.fetch_add(1, SeqCst) * 1000 + 7_000_000_000 } else { 0 };
        self.run(&json!({"what": "query", "parts": parts, "params": params, "limit": limit, "rollback": false, "mark": mark}), None).await.map(|mut v| {
            v["mark"] = mark.into();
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

    /// Выполнить свой код в настоящей 1С. AI1C_CODE: файл, части через строку «====», AI1C_BASE: база.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_script() {
        let exe = crate::onec::platform(None).unwrap();
        let c = Console::default();
        c.open(&exe, &std::env::var("AI1C_BASE").unwrap(), None).unwrap();
        let t = Instant::now();
        while c.state()["state"] != "on" {
            assert!(t.elapsed().as_secs() < 60, "{}", c.state());
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        for part in std::fs::read_to_string(std::env::var("AI1C_CODE").unwrap()).unwrap().replace('\r', "").split("\n====\n") {
            let (rollback, text) = (!part.starts_with("// запись"), part.to_owned());
            let at = text.lines().position(|l| l.contains("// здесь")).unwrap_or(text.lines().count() - 1);
            let run = Run { own: None, at, text, args: vec![], rollback, limit: 20, timed: false, client: None, debug: None, keep: false, watch: true };
            println!("{}", serde_json::to_string_pretty(&c.code(None, run).await).unwrap());
        }
        c.close();
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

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
    fn catches_variables() {
        let code = "&НаСервере\nФункция А(Знач Б,\n\tВ = 2) Экспорт // слова\n\tПерем Г;\n\tГ = Б; Для Каждого С Из Г Цикл\n\tКонецЦикла;\n\tВозврат Г\nКонецФункции\nПроцедура Пустая()\nКонецПроцедуры";
        let m = catching(code);
        assert_eq!(m.lines().count(), code.lines().count());
        let l: Vec<&str> = m.lines().collect();
        assert_eq!((l[2], l[3]), ("\tВ = 2) Экспорт // слова", "\tПерем Г; Попытка"));
        assert!(l[7].starts_with(";Исключение ") && l[7].ends_with("ВызватьИсключение; КонецПопытки; КонецФункции"));
        for n in ["Б", "В", "Г", "С"] {
            assert!(l[7].contains(&format!("ИИ_К.Вставить(\"{n}\", {n});")), "{}", l[7]);
        }
        assert_eq!(l[8..], ["Процедура Пустая()", "КонецПроцедуры"]);
        let m = catching("Процедура А() Экспорт // слова\n\tБ = 1;\nКонецПроцедуры");
        assert!(m.starts_with("Процедура А() Экспорт Попытка // слова\n"), "{m}");
    }

    #[test]
    fn picks_what_to_run() {
        assert_eq!(plan("А = 1;", 0), Ok(Kind::Text));
        assert_eq!(plan(CODE, 5), Ok(Kind::Body(5)));
        assert!(matches!(plan(CODE, 2), Ok(Kind::Method(m)) if m.name == "Сумма"));
        assert!(plan("// только слова\n", 0).is_err());
        assert_eq!(names("Если А = 1 Тогда Б = 2; КонецЕсли;\nРезультат = Б;\nДля Сч = 1 По 3 Цикл В = Сч;"), ["Результат", "Б", "Сч", "В"]);
        assert_eq!(writes("Товар.Записать();", &Kind::Text), ["Записать"]);
        // Комментарии, строки и методы, которые не вызываются, не считаются.
        let text = "Процедура А()\n\tБ(); // Записать()\n\tС = \"Удалить()\";\nКонецПроцедуры\nПроцедура Б()\n\tКонстанты.Валюта.Установить(1);\nКонецПроцедуры\nПроцедура В()\n\tО.Записать();\nКонецПроцедуры";
        assert_eq!(writes(text, &plan(text, 1).unwrap()), ["Константы"]);
        assert_eq!(writes(text, &plan(text, 8).unwrap()), ["Записать"]);
        assert!(writes("З = Константы.Валюта.Получить(); Р = Запрос.Выполнить();", &Kind::Text).is_empty());
    }

    #[test]
    fn keeps_line_numbers() {
        let m = module(CODE, &Kind::Body(5), &[], false, false, false);
        let l: Vec<&str> = m.lines().collect();
        assert_eq!((l[0], l[1], l[5]), ("", "Функция Сумма(А, Б = 2)", "Функция ИИ_Тело(ИИ_П) Экспорт ИИ_Итог = Новый Структура; Попытка Итог = Сумма(1);"));
        let Ok(k) = plan(CODE, 1) else { panic!() };
        let m = module(CODE, &k, &["5".into(), String::new()], false, false, false);
        assert!(m.contains("ИИ_Итог.Вставить(\"Результат\", Сумма(ИИ_0));") && !m.contains("ИИ_1") && !m.contains("Итог = Сумма(1)"), "{m}");
    }

    #[test]
    fn prepares_client_and_timed() {
        const FORM: &str = "&НаКлиенте\nПроцедура Нажать(Х)\n\tСообщить(Х);\n\tПроверить();\nКонецПроцедуры\n\n&НаСервере\nПроцедура Проверить()\n\tСообщить(1);\nКонецПроцедуры";
        let k = plan(FORM, 2).unwrap();
        assert!(client(FORM, &k) && !client(FORM, &plan(FORM, 8).unwrap()));
        let m = module(FORM, &k, &["5".into()], true, true, false);
        let l: Vec<&str> = m.lines().collect();
        assert_eq!(l[0], "&НаКлиенте Перем ИИ_Сч, ИИ_Вр, ИИ_Речь; &НаКлиенте");
        assert_eq!((l[2], l[8]), ("\tИИ_Н = 0; ИИ_Т = 0; ИИ_З(ИИ_Н, ИИ_Т, 3); ИИ_Сообщить(Х);", "\tСообщить(1);"));
        assert!(m.contains("&НаКлиенте Функция ИИ_Тело(ИИ_П) Экспорт") && m.contains("ИИ_Собрать()"));
        // Методу без директивы клиент указываем сами.
        let m = module("Функция А()\n\tВозврат 1;\nКонецФункции", &plan("Функция А()\n\tВозврат 1;\nКонецФункции", 1).unwrap(), &[], true, false, false);
        assert!(m.starts_with("&НаКлиенте Перем ИИ_Речь; &НаКлиенте Функция А()"), "{m}");
        // На сервере клиентских методов нет, номера строк те же.
        let m = module(FORM, &plan(FORM, 8).unwrap(), &[], false, false, false);
        assert!(!m.contains("Нажать") && m.lines().nth(7) == Some("Процедура Проверить()"), "{m}");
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
        let e = error("{ВнешняяОбработка.Код0a1b.МодульОбъекта(3)}: Деление на 0\n{ВнешняяОбработка.Код0a1b.МодульОбъекта(3)}:\tВозврат 1/0;\n{ВнешняяОбработка.Код0a1b.МодульОбъекта(12)}:А();", 9, 0);
        assert_eq!(e["text"], "Деление на 0\nВозврат 1/0;");
    }

    /// Настоящая 1С: AI1C_BASE=папка пробной базы, запуск с --ignored --nocapture. Открывает и сама закрывает базу.
    #[tokio::test]
    #[ignore]
    async fn real_console() {
        let exe = onec::platform(None).unwrap();
        let c = Console::default();
        let t = Instant::now();
        c.open(&exe, &std::env::var("AI1C_BASE").unwrap(), None).unwrap();
        while c.state()["state"] != "on" {
            assert!(t.elapsed() < Duration::from_secs(60), "{}", c.state());
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        println!("{:.1?} {}", t.elapsed(), c.state());
        let run = |text: &str, at: usize, args: &[&str], rollback: bool| c.code(Some(exe.clone()), Run { own: None, text: text.into(), at, args: args.iter().map(|a| a.to_string()).collect(), rollback, limit: 100, timed: false, client: None, debug: None, keep: false, watch: false });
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
        let timed = |text: &str, at: usize, args: &[&str], timed: bool, client: Option<bool>| c.code(Some(exe.clone()), Run { own: None, text: text.into(), at, args: args.iter().map(|a| a.to_string()).collect(), rollback: true, limit: 100, timed, client, debug: None, keep: false, watch: false });
        const LOOP: &str = "Функция Долго(Раз)\n\tИтог = 0;\n\tДля Сч = 1 По Раз Цикл\n\t\tИтог = Итог + Сч % 7;\n\tКонецЦикла;\n\tЕсли Итог > 5 Тогда Возврат Итог КонецЕсли;\nКонецФункции\n\nА = Долго(20000);\nБ = А + Долго(10);";
        const FORM: &str = "&НаКлиенте\nФункция Нажать(Х)\n\tСообщить(\"Клиент \" + Х);\n\tВозврат НаСервере(Х) + 1;\nКонецФункции\n\n&НаСервере\nФункция НаСервере(Х)\n\tВозврат Х * 2;\nКонецФункции";
        for (name, r) in [
            ("timed body", timed(LOOP, 9, &[], true, None).await),
            ("timed text", timed("А = 1;\nБ = 2 / 0;", 0, &[], true, None).await),
            ("client method", timed(FORM, 2, &["20"], true, None).await),
            ("client text", timed("А = ПолучитьОкна().Количество();\nСообщить(\"тут\");", 0, &[], false, Some(true)).await),
            ("client by choice", timed("Функция А(Х)\n\tВозврат ПолучитьОкна().Количество() + Х;\nКонецФункции", 1, &["1"], true, Some(true)).await),
            ("client fail", timed("А = 1;\nБ = 1 / 0;", 0, &[], false, Some(true)).await),
            ("client syntax", timed("А = 1;\nБ = Новый ТаблицаЗначений + ;", 0, &[], false, Some(true)).await),
            ("planned", c.planned("ВЫБРАТЬ А.Ссылка ПОМЕСТИТЬ ВТ ИЗ Справочник.Номенклатура КАК А ГДЕ А.Наименование ПОДОБНО \"%а%\";\nВЫБРАТЬ Б.Наименование ИЗ ВТ КАК ВТ ВНУТРЕННЕЕ СОЕДИНЕНИЕ Справочник.Номенклатура КАК Б ПО Б.Ссылка = ВТ.Ссылка", json!([]), 100, None).await),
        ] {
            println!("--- {name} {:.1?}\n{}", t.elapsed(), r.map_or_else(|e| e, |v| v.to_string()));
        }
        let dir = c.dir().unwrap();
        c.close();
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert!(!dir.exists());
    }

    /// Состав справочника из базы: до изменения и после того, как конфигурацию обновили при открытой базе.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "нужны 1С, файловая база в AI1C_BASE и объект в AI1C_OBJECT"]
    async fn real_live() {
        let exe = onec::platform(None).unwrap();
        let c = Console::default();
        let object = std::env::var("AI1C_OBJECT").unwrap();
        let list = [object.split_once('.').map(|(k, n)| (k.to_owned(), n.to_owned())).unwrap()];
        for turn in 0..2 {
            c.open(&exe, &std::env::var("AI1C_BASE").unwrap(), None).unwrap();
            let t = Instant::now();
            while c.state()["state"] != "on" {
                assert!(t.elapsed() < Duration::from_secs(40), "{}", c.state());
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            // Между двумя вопросами конфигурацию меняют снаружи.
            for n in 0..2 {
                let t = Instant::now();
                let v = c.code(None, Run { own: None, text: crate::meta::ask(&list), at: 0, args: vec![], rollback: true, limit: 1, timed: false, client: Some(false), debug: None, keep: false, watch: false }).await.unwrap();
                println!("--- {turn}.{n} {:?}\n{v}", t.elapsed());
                let said = v["messages"].as_array().unwrap().iter().filter_map(|m| m.as_str()).collect::<Vec<_>>().join("\n");
                println!("{:?}", crate::meta::learn(None, &said, false));
                if let (0, 0, Ok(go)) = (turn, n, std::env::var("AI1C_CHANGE")) {
                    let s = std::process::Command::new("pwsh").args(["-NoProfile", "-File", &go]).output().unwrap();
                    println!("{}", String::from_utf8_lossy(&s.stdout));
                }
            }
            c.close();
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    }

    /// «Не ждать» на долгом коде: база остаётся подключённой, следующий запуск дожидается своей очереди.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "нужны 1С и файловая база в AI1C_BASE"]
    async fn real_stop() {
        let exe = onec::platform(None).unwrap();
        let c = std::sync::Arc::new(Console::default());
        c.open(&exe, &std::env::var("AI1C_BASE").unwrap(), None).unwrap();
        let t = Instant::now();
        while c.state()["state"] != "on" {
            assert!(t.elapsed() < Duration::from_secs(60), "{}", c.state());
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let run = |text: &str, timed: bool| Run { own: None, text: text.into(), at: 0, args: vec![], rollback: true, limit: 100, timed, client: None, debug: None, keep: false, watch: false };
        let long = tokio::spawn({
            let (c, r) = (c.clone(), run("К = ТекущаяДата() + 22;\nПока ТекущаяДата() < К Цикл\nКонецЦикла;", false));
            async move { c.code(None, r).await }
        });
        tokio::time::sleep(Duration::from_secs(2)).await;
        c.stop_waiting();
        assert!(long.await.unwrap().is_err());
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(16) {
            let s = c.state();
            assert!(s["state"] == "on" && s["working"] == true, "{:?} {s}", t.elapsed());
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        // Пока 1С занята, следующий запуск уже собирается.
        let next = "Х = 6 * 7;";
        let b = Instant::now();
        assert_eq!(c.warm(Some(exe.clone()), run(next, true)).await, Ok(json!(true)));
        println!("сборка заранее {:.1?}", b.elapsed());
        let v = c.code(Some(exe.clone()), run(next, true)).await.unwrap();
        assert!(v.to_string().contains("42"), "{v}");
        println!("ответ через {:.1?} после остановки", t.elapsed());
        // Остановка во время сборки: до базы дело не доходит.
        let early = tokio::spawn({
            let (c, exe) = (c.clone(), exe.clone());
            let r = run("Х = 6 * 8;", true);
            async move { c.code(Some(exe), r).await }
        });
        tokio::time::sleep(Duration::from_millis(600)).await;
        c.stop_waiting();
        assert!(early.await.unwrap().unwrap_err().contains("не выполнялся"));
        assert_eq!(c.state()["working"], false);
        let b = Instant::now();
        c.code(Some(exe.clone()), run(next, true)).await.unwrap();
        println!("запуск готового {:.1?}", b.elapsed());
        assert_eq!(c.state()["working"], false);
        c.close();
        tokio::time::sleep(Duration::from_secs(4)).await;
    }
}
