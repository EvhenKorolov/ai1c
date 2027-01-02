//! Конфигуратор, с которым работает помощник: на этом компьютере или на сервере по RDP.
//!
//! На сервере просьбы выполняет агент (src/bin/agent.rs), связь идёт внутри RDP (папка rdp).
//! Ответы агента это данные с чужого компьютера: имена окон только показываем, код только кладём в редактор.
use crate::editor::{self, Context};
use crate::patch;
use crate::win::Win;
use ai1c_rdp::{Cable, Frames};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR, w};

type Res<T> = Result<T, String>;

/// Окно Конфигуратора на сервере.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub id: i64,
    pub title: String,
    pub version: String,
}

/// Связь с одним агентом.
pub struct Link {
    /// Метка запуска агента: не меняется, когда RDP переподключается.
    pub run: String,
    pub computer: String,
    /// Агент умеет открывать базы и читать файлы.
    can: bool,
    cable: Cable,
    n: AtomicU64,
    waiting: Mutex<HashMap<u64, Sender<Res<Value>>>>,
    /// Сколько просьб сейчас нажимают клавиши в Конфигураторе.
    typing: AtomicU64,
    windows: Mutex<Vec<Window>>,
}

/// Работа с серверами включена.
static ON: AtomicBool = AtomicBool::new(false);
static LINKS: Mutex<Vec<Arc<Link>>> = Mutex::new(vec![]);
static STATE: OnceLock<Mutex<Option<String>>> = OnceLock::new();

/// Короткая строка от агента: без управляющих знаков и не длиннее разумного.
fn label(v: &Value) -> String {
    v.as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(300).collect()
}

fn windows(v: &Value) -> Vec<Window> {
    v.as_array().into_iter().flatten().take(50).filter_map(|w| Some(Window { id: w["id"].as_i64()?, title: label(&w["title"]), version: label(&w["version"]) })).collect()
}

impl Link {
    fn ask(&self, mut q: Value, limit: Duration) -> Res<Value> {
        let n = self.n.fetch_add(1, SeqCst) + 1;
        q["n"] = n.into();
        let (tx, rx) = channel();
        self.waiting.lock().unwrap().insert(n, tx);
        let r = self.cable.say(&q).and_then(|()| rx.recv_timeout(limit).unwrap_or_else(|_| Err(if self.cable.closed() { self.lost() } else { format!("Сервер {} не ответил вовремя. Проверьте модуль в Конфигураторе и повторите", self.computer) })));
        self.waiting.lock().unwrap().remove(&n);
        r
    }
    fn lost(&self) -> String {
        format!("Связь с сервером {} прервалась", self.computer)
    }
}

/// Разговор с агентом, пока он не отключится.
fn serve(c: Cable, changed: &(impl Fn(Option<String>) + Send + Sync + Clone + 'static)) {
    let mut frames = Frames::default();
    let Ok(hello) = frames.next(&c) else { return };
    let computer = label(&hello["computer"]);
    if hello["hello"] != ai1c_rdp::SPEECH {
        return changed(Some(format!("Агент на сервере {computer} другой версии. Скопируйте туда ai1c-agent.exe из этой версии помощника")));
    }
    let run: String = label(&hello["run"]).chars().filter(char::is_ascii_alphanumeric).collect();
    let link = Arc::new(Link { run, computer, can: hello["can"].as_array().is_some_and(|l| l.iter().any(|x| x == "bases")), cable: c, n: AtomicU64::new(0), waiting: Default::default(), typing: AtomicU64::new(0), windows: Mutex::new(windows(&hello["hosts"])) });
    {
        let mut links = LINKS.lock().unwrap();
        if !ON.load(SeqCst) {
            return;
        }
        // Прежняя связь с этим же агентом могла ещё не узнать об обрыве.
        links.iter().filter(|l| l.run == link.run).for_each(|l| l.cable.close());
        links.retain(|l| l.run != link.run);
        links.push(link.clone());
    }
    changed(None);
    // Список окон обновляем сами: меню должно открываться сразу.
    // Между запросами связь не держим: закрытая должна пропасть сразу.
    let (weak, told) = (Arc::downgrade(&link), changed.clone());
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(3));
            let Some(l) = weak.upgrade().filter(|l| !l.cable.closed()) else { return };
            if l.typing.load(SeqCst) > 0 {
                continue;
            }
            if let Ok(v) = l.ask(json!({"op": "hosts"}), Duration::from_secs(20)) {
                let new = windows(&v);
                let old = std::mem::replace(&mut *l.windows.lock().unwrap(), new.clone());
                if old != new {
                    told(None);
                }
            }
        }
    });
    while let Ok(mut v) = frames.next(&link.cable) {
        let Some(tx) = v["n"].as_u64().and_then(|n| link.waiting.lock().unwrap().remove(&n)) else { continue };
        let _ = tx.send(if v["err"].is_string() { Err(label(&v["err"])) } else { Ok(v["ok"].take()) });
    }
    link.cable.close();
    LINKS.lock().unwrap().retain(|l| !Arc::ptr_eq(l, &link));
    for (_, tx) in link.waiting.lock().unwrap().drain() {
        let _ = tx.send(Err(link.lost()));
    }
    changed(None);
}

/// Ждать агентов. Второй вызов ничего не делает. `changed`: что-то изменилось, иногда со словами для человека.
pub fn listen(changed: impl Fn(Option<String>) + Send + Sync + Clone + 'static) {
    let state = STATE.get_or_init(Default::default);
    static WAITING: AtomicBool = AtomicBool::new(false);
    ON.store(true, SeqCst);
    if WAITING.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let r = ai1c_rdp::pipe_name().ok_or("Не узнать пользователя Windows".to_owned()).and_then(|name| {
            let told = changed.clone();
            ai1c_rdp::listen(&name, move |c| {
                if !ON.load(SeqCst) {
                    return;
                }
                let told = told.clone();
                std::thread::spawn(move || serve(c, &told));
            })
        });
        WAITING.store(false, SeqCst);
        *state.lock().unwrap() = r.err();
    });
}

/// Отключить все серверы и новых не принимать.
pub fn stop() {
    ON.store(false, SeqCst);
    LINKS.lock().unwrap().iter().for_each(|l| l.cable.close());
}

/// Имена серверов на связи и ошибка, если ждать их не получилось.
pub fn state() -> (Vec<String>, Option<String>) {
    (LINKS.lock().unwrap().iter().map(|l| l.computer.clone()).collect(), STATE.get().and_then(|s| s.lock().unwrap().clone()))
}

/// Сервер, с базами и файлами которого работаем. Помним его и без связи: она вернётся.
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    run: String,
    pub computer: String,
}

/// Начало отказа, когда сервера отладки на той стороне больше нет.
pub const NO_DEBUG: &str = "Отладка на сервере закончилась";

/// Связь для строки состояния: имя сервера и понимает ли его агент базы и файлы.
pub fn links() -> Vec<(String, bool)> {
    LINKS.lock().unwrap().iter().map(|l| (l.computer.clone(), l.can)).collect()
}

/// Серверы на связи.
pub fn servers() -> Vec<Server> {
    LINKS.lock().unwrap().iter().map(|l| Server { run: l.run.clone(), computer: l.computer.clone() }).collect()
}

impl Server {
    pub fn find(run: &str) -> Res<Self> {
        servers().into_iter().find(|s| s.run == run).ok_or_else(|| "Этот сервер уже не на связи. Подключитесь к нему снова".into())
    }
    pub fn named(computer: &str) -> Option<Self> {
        servers().into_iter().find(|s| s.computer == computer)
    }
    pub fn run(&self) -> &str {
        &self.run
    }
    /// Просьба о базе или файле. Агента могли перезапустить: папки обмена на сервере остались, подойдёт и новый.
    pub fn desk(&self, q: Value, limit: Duration) -> Res<Value> {
        let link = {
            let all = LINKS.lock().unwrap();
            all.iter().find(|l| l.run == self.run).or_else(|| all.iter().find(|l| l.computer == self.computer)).cloned()
        };
        let link = link.ok_or_else(|| format!("Сервер {} не на связи. Подключитесь к нему снова и запустите там агент", self.computer))?;
        if !link.can {
            return Err(format!("Агент на сервере {} старой версии: базы и файлы он не читает. Закройте его и запустите там ai1c-agent.exe из этой версии помощника", self.computer));
        }
        link.ask(q, limit)
    }
}

/// Окна на всех серверах: метка агента, сервер, окно.
pub fn all() -> Vec<(String, String, Window)> {
    LINKS.lock().unwrap().iter().flat_map(|l| l.windows.lock().unwrap().iter().map(|w| (l.run.clone(), l.computer.clone(), w.clone())).collect::<Vec<_>>()).collect()
}

/// Выбранное окно на сервере. Сервер и имя помним: о пропаже надо сказать.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    pub run: String,
    pub computer: String,
    pub window: Window,
}

impl Chosen {
    pub fn find(run: &str, id: i64) -> Option<Self> {
        all().into_iter().find(|x| x.0 == run && x.2.id == id).map(|(run, computer, window)| Chosen { run, computer, window })
    }
    /// Сервер на связи.
    pub fn on(&self) -> bool {
        LINKS.lock().unwrap().iter().any(|l| l.run == self.run)
    }
    pub fn lost(&self) -> String {
        format!("Связь с сервером {} прервалась. Когда RDP подключится снова, она вернётся сама", self.computer)
    }
    /// То же окно с нынешним заголовком: он меняется вместе с открытым модулем.
    pub fn now(&self) -> Option<Self> {
        Self::find(&self.run, self.window.id)
    }
}

/// Конфигуратор, с которым идёт обмен кодом.
pub enum Host {
    Near(Win),
    Far(Arc<Link>, i64),
}

impl Host {
    /// Выбранное на сервере окно. Вместо пропавшего другое не берём: код попал бы в чужую базу.
    pub fn far(c: &Chosen) -> Res<Self> {
        let link = LINKS.lock().unwrap().iter().find(|l| l.run == c.run).cloned();
        link.map(|l| Host::Far(l, c.window.id)).ok_or_else(|| format!("Сервер {} не на связи. Подключитесь к нему снова и запустите там агент или выберите другой Конфигуратор", c.computer))
    }

    fn far_ask(l: &Link, host: i64, op: &str, mut rest: Value) -> Res<Value> {
        rest["op"] = op.into();
        rest["host"] = host.into();
        l.typing.fetch_add(1, SeqCst);
        let r = l.ask(rest, Duration::from_secs(90));
        l.typing.fetch_sub(1, SeqCst);
        r
    }

    pub fn selection(&self) -> Res<Option<String>> {
        match self {
            Host::Near(w) => editor::selection(*w),
            Host::Far(l, h) => Self::far_ask(l, *h, "selection", json!({})).map(|v| v.as_str().map(str::to_owned)),
        }
    }

    /// Текст модуля до и после каретки.
    pub fn context(&self) -> Res<Context> {
        match self {
            Host::Near(w) => editor::context(*w),
            Host::Far(l, h) => {
                let v = Self::far_ask(l, *h, "context", json!({}))?;
                let s = |k: &str| v[k].as_str().map(str::to_owned).ok_or("Сервер прислал не весь модуль. Повторите");
                Ok(Context { prefix: s("prefix")?, suffix: s("suffix")?, about: String::new() })
            }
        }
    }

    /// Вставить текст у каретки.
    pub fn paste(&self, text: &str) -> Res<()> {
        match self {
            Host::Near(w) => editor::paste(*w, text),
            Host::Far(l, h) => Self::far_ask(l, *h, "paste", json!({"text": text})).map(drop),
        }
    }

    /// Изменить модуль: `f` получает его текст и возвращает новый.
    pub fn rewrite(&self, f: impl Fn(&str) -> Res<String>) -> Res<()> {
        match self {
            Host::Near(w) => editor::rewrite(*w, f),
            Host::Far(l, h) => {
                let c = self.context()?;
                let old = c.prefix + &c.suffix;
                let new = f(&old)?;
                if new == old { Ok(()) } else { Self::far_ask(l, *h, "put", json!({"old": old, "new": new})).map(drop) }
            }
        }
    }

    /// Что правим: выделение, метод под кареткой или весь модуль. Второе значение: как назвать.
    pub fn auto(&self) -> Res<Option<(String, String)>> {
        if let Some(t) = self.selection()?.filter(|t| !t.trim().is_empty()) {
            return Ok(Some((t, "выделение".into())));
        }
        let c = self.context()?;
        let line = c.prefix.matches('\n').count();
        let text = c.prefix + &c.suffix;
        if text.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(match patch::method_at(&text, line) {
            Some(m) => (patch::lines_of(&text, m.from, m.to), format!("метод {}", m.name)),
            None => (text, "модуль".into()),
        }))
    }

    pub fn open_file(&self, path: &Path) -> Res<()> {
        match self {
            Host::Near(w) => editor::open_file(*w, path),
            Host::Far(l, _) => Err(format!("Файл лежит на этом компьютере, а выбран Конфигуратор на сервере {}. Скопируйте файл туда сами", l.computer)),
        }
    }
}

// ---------- модуль для клиента RDP ----------

const ADDIN: PCWSTR = w!("Software\\Microsoft\\Terminal Server Client\\Default\\AddIns\\ai1c");

/// Папка с агентом и модулем канала рядом с программой.
pub fn kit() -> Option<PathBuf> {
    let d = std::env::current_exe().ok()?.parent()?.join("rdp");
    (d.join("ai1c_rdp.dll").is_file() && d.join("ai1c-agent.exe").is_file()).then_some(d)
}

/// Подключить модуль к клиентам RDP этого пользователя или убрать. Действует с нового подключения.
pub fn set_client(on: bool) -> Res<()> {
    // Пробная копия с отдельным каналом не должна менять то, чем пользуется рабочая.
    #[cfg(debug_assertions)]
    if std::env::var_os("AI1C_RDP_PIPE").is_some() {
        return Ok(());
    }
    if !on {
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, ADDIN) };
        return Ok(());
    }
    let from = kit().ok_or("Рядом с помощником нет папки rdp. Переустановите программу")?.join("ai1c_rdp.dll");
    // Открытый клиент RDP держит файл, и обновление помощника не смогло бы его заменить. Поэтому у версии своя копия.
    let to = crate::update::local().join("rdp").join(format!("ai1c_rdp-{}.dll", env!("CARGO_PKG_VERSION")));
    let fail = |e: std::io::Error| format!("Модуль для RDP не скопирован: {e}");
    let body = std::fs::read(&from).map_err(fail)?;
    if std::fs::read(&to).ok().as_ref() != Some(&body) {
        std::fs::create_dir_all(to.parent().unwrap()).map_err(fail)?;
        std::fs::write(&to, &body).map_err(fail)?;
    }
    let v = HSTRING::from(to.as_os_str());
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, ADDIN, w!("Name"), REG_SZ.0, Some(v.as_ptr() as *const _), (v.len() as u32 + 1) * 2) }.ok().map_err(|e| format!("Модуль для RDP не подключён: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Разговор с агентом: чтение, запись по прежнему тексту, отказ и пропажа сервера.
    #[test]
    fn works_with_remote_module() {
        ON.store(true, SeqCst);
        let name = format!(r"\\.\pipe\ai1c-far-{}", std::process::id());
        let n = name.clone();
        std::thread::spawn(move || ai1c_rdp::listen(&n, |c| drop(std::thread::spawn(move || serve(c, &|_| ())))));
        let t = Instant::now();
        let agent = loop {
            match Cable::connect(&name) {
                Ok(c) => break c,
                Err(e) => assert!(t.elapsed().as_secs() < 5, "{e}"),
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        agent.say(&json!({"hello": ai1c_rdp::SPEECH, "run": "abc1", "computer": "СЕРВЕР\n1", "hosts": [{"id": 7, "title": "Конфигуратор - Торговля", "version": "8.3.16.1502"}]})).unwrap();
        let side = std::thread::spawn(move || {
            let (mut f, mut module, mut puts) = (Frames::default(), "А = 1;\nБ = 2;".to_owned(), 0);
            while puts < 2 {
                let q = f.next(&agent).unwrap();
                let ok = match q["op"].as_str().unwrap() {
                    "context" => json!({"prefix": &module[..5], "suffix": &module[5..]}),
                    "put" => {
                        puts += 1;
                        if puts == 2 {
                            agent.say(&json!({"n": q["n"], "err": "Модуль на сервере изменился"})).unwrap();
                            continue;
                        }
                        assert_eq!(q["old"], json!(module));
                        module = q["new"].as_str().unwrap().into();
                        Value::Null
                    }
                    _ => json!([{"id": 7, "title": "Конфигуратор - Торговля", "version": "8.3.16.1502"}]),
                };
                agent.say(&json!({"n": q["n"], "ok": ok})).unwrap();
            }
            module
        });
        let c = loop {
            if let Some(x) = all().into_iter().find(|x| x.1 == "СЕРВЕР1") {
                break Chosen::find(&x.0, 7).unwrap();
            }
            assert!(t.elapsed().as_secs() < 5);
        };
        let h = Host::far(&c).unwrap();
        assert_eq!(h.context().unwrap().prefix, "А = ");
        h.rewrite(|m| Ok(m.replace('2', "3"))).unwrap();
        // Без изменений на сервер не ходим.
        h.rewrite(|m| Ok(m.to_owned())).unwrap();
        assert_eq!(h.rewrite(|m| Ok(format!("{m}\n"))).unwrap_err(), "Модуль на сервере изменился");
        assert_eq!(side.join().unwrap(), "А = 1;\nБ = 3;");
        let t = Instant::now();
        while Host::far(&c).is_ok() {
            assert!(t.elapsed().as_secs() < 5, "пропажу сервера не заметили");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(c.now().is_none());
        // Выключили работу с серверами: связь закрывается сразу, новая не открывается.
        let agent = Cable::connect(&name).unwrap();
        agent.say(&json!({"hello": ai1c_rdp::SPEECH, "run": "abc2", "computer": "С2", "hosts": []})).unwrap();
        let t = Instant::now();
        while !LINKS.lock().unwrap().iter().any(|l| l.run == "abc2") {
            assert!(t.elapsed().as_secs() < 5);
            std::thread::sleep(Duration::from_millis(20));
        }
        stop();
        let t = Instant::now();
        while agent.read().is_ok() {}
        assert!(t.elapsed().as_secs() < 2, "связь не закрылась");
        assert!(state().0.is_empty());
    }
}
