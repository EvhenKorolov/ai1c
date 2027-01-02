//! База 1С на сервере, открытая через агент. Посредник работает там, а здесь лежит зеркало его
//! папки обмена, поэтому остальной консоли всё равно, где база.
use crate::far;
use base64::Engine;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Res<T> = Result<T, String>;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

#[derive(Default)]
struct Seen {
    alive: bool,
    asking: bool,
    /// Когда сервер отвечал в последний раз.
    heard: Option<Instant>,
}

pub struct Away {
    pub server: far::Server,
    /// База есть в списке сервера: её можно открыть ещё раз.
    pub listed: bool,
    id: String,
    /// Окно 1С на сервере, если база уже была открыта, и его процесс.
    window: Option<(i64, u64)>,
    /// Папка обмена на сервере.
    dir: String,
    seen: Mutex<Seen>,
    over: AtomicBool,
    /// Базу пришлось открыть без отладки.
    plain: AtomicBool,
    /// Что уже передано: имя и хеш.
    sent: Mutex<HashMap<String, u64>>,
}

fn hash(b: &[u8]) -> u64 {
    use std::hash::Hasher;
    let mut h = std::hash::DefaultHasher::new();
    h.write(b);
    h.finish()
}

/// Платформа сервера и её посредник.
pub struct Ready {
    pub server: far::Server,
    pub exe: PathBuf,
    bridge: String,
    window: Option<(i64, u64)>,
    /// Строка соединения и имя базы для сервера отладки.
    pub key: String,
    pub alias: String,
    listed: bool,
}

/// Узнать, чем открывать базу на сервере, и собрать там посредника. `files`: его описание по версии формата и файлу-записке.
pub fn prepare(server: far::Server, base: &str, window: Option<(i64, u64)>, version: &str, name: &str, files: impl Fn(&str, &str) -> std::collections::BTreeMap<String, String>) -> Res<Ready> {
    let v = server.desk(json!({"op": "con.begin", "base": base, "window": window.map(|w| w.0)}), Duration::from_secs(20))?;
    let exe = PathBuf::from(v["exe"].as_str().ok_or("Сервер не назвал платформу 1С")?);
    let bridge = format!("ИИшница {version} {}.epf", v["tag"].as_str().unwrap_or(""));
    if !v["ready"].as_array().is_some_and(|l| l.iter().any(|n| n == bridge.as_str())) {
        let form = format(&server, &exe)?;
        server.desk(json!({"op": "con.build", "exe": exe, "name": name, "files": files(&form, v["note"].as_str().unwrap_or("")), "out": bridge}), Duration::from_secs(180))?;
    }
    let text = |k: &str| v[k].as_str().unwrap_or("").to_owned();
    Ok(Ready { key: text("key"), alias: text("alias"), listed: v["listed"] == true, server, exe, bridge, window })
}

fn format(server: &far::Server, exe: &Path) -> Res<String> {
    // В первый раз платформа создаёт на сервере пустую базу для сборки.
    server.desk(json!({"op": "con.format", "exe": exe}), Duration::from_secs(180))?.as_str().map(str::to_owned).ok_or_else(|| "Сервер не назвал формат файлов".into())
}

impl Away {
    /// Открыть базу и переносить файлы обмена в папку `mirror`.
    /// `debug`: метка сервера отладки, через который её открыть.
    pub fn start(r: Ready, base: &str, mirror: &Path, debug: Option<&str>) -> Res<Arc<Self>> {
        let id = mirror.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let v = r.server.desk(json!({"op": "con.start", "exe": r.exe, "base": base, "window": r.window.map(|w| w.0), "id": id, "bridge": r.bridge, "debug": debug}), Duration::from_secs(30))?;
        let me = Arc::new(Self { server: r.server, listed: r.listed, id, window: r.window, dir: v["dir"].as_str().unwrap_or("").to_owned(), seen: Mutex::new(Seen { alive: true, heard: Some(Instant::now()), ..Default::default() }), over: AtomicBool::new(false), plain: AtomicBool::new(false), sent: Default::default() });
        let (a, to) = (me.clone(), mirror.to_owned());
        std::thread::spawn(move || a.pump(&to));
        Ok(me)
    }

    /// Ещё одно окно той же базы под отладкой.
    pub fn another(&self, exe: &Path, base: &str, debug: Option<&str>) -> Res<()> {
        self.ask("con.another", json!({"exe": exe, "base": base, "debug": debug})).map(drop)
    }

    /// Планы запросов: журнал платформы агент читает на сервере.
    pub async fn plan(self: &Arc<Self>, op: &'static str, rest: Value) -> Res<Value> {
        let me = self.clone();
        tokio::task::spawn_blocking(move || me.ask(op, rest)).await.map_err(|e| e.to_string())?
    }

    fn ask(&self, op: &str, mut rest: Value) -> Res<Value> {
        rest["op"] = op.into();
        rest["id"] = self.id.clone().into();
        self.server.desk(rest, Duration::from_secs(60))
    }

    /// Переносить ответы посредника, пока база подключена. Обрыв RDP пережидаем: база на сервере работает.
    fn pump(&self, to: &Path) {
        let mut stamps: HashMap<String, String> = HashMap::new();
        while !self.over.load(SeqCst) && to.is_dir() {
            let Ok(v) = self.ask("con.poll", json!({"window": self.window.map(|w| w.0), "pid": self.window.map(|w| w.1), "seen": stamps})) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            if v["gone"] == true {
                let _ = std::fs::write(to.join("closed.txt"), "1");
                return;
            }
            if v["plain"] == true {
                self.plain.store(true, SeqCst);
            }
            for f in v["files"].as_array().into_iter().flatten() {
                let (Some(name), Some(stamp), Some(data)) = (f[0].as_str(), f[1].as_str(), f[2].as_str().and_then(|d| B64.decode(d).ok())) else { continue };
                // Имена с чужого компьютера: только те, которые ждём.
                let good = matches!(name, "alive.json" | "beat.txt" | "closed.txt" | "step.txt") || name.strip_prefix("out-").and_then(|n| n.strip_suffix(".json")).is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
                let tmp = to.join("in.part");
                if good && std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, to.join(name))).is_ok() {
                    stamps.insert(name.to_owned(), stamp.to_owned());
                }
            }
            // Отметку ответа помним, пока агент не удалит сам файл.
            stamps.retain(|n, _| !n.starts_with("out-") || v["files"].as_array().into_iter().flatten().any(|f| f[0] == n.as_str()) || v["kept"].as_array().into_iter().flatten().any(|f| f == n.as_str()));
            *self.seen.lock().unwrap() = Seen { alive: v["alive"] == true, asking: v["asking"] == true, heard: Some(Instant::now()) };
        }
    }

    pub fn computer(&self) -> &str {
        &self.server.computer
    }
    pub fn attached(&self) -> bool {
        self.window.is_some()
    }
    /// О закрытой 1С судим, только пока сервер на связи.
    pub fn alive(&self) -> bool {
        self.cut() || self.seen.lock().unwrap().alive
    }
    pub fn plain(&self) -> bool {
        self.plain.load(SeqCst)
    }
    pub fn asking(&self) -> bool {
        self.seen.lock().unwrap().asking
    }
    /// Сервер давно молчит.
    pub fn cut(&self) -> bool {
        self.seen.lock().unwrap().heard.is_none_or(|h| h.elapsed() > Duration::from_secs(8))
    }
    pub fn format(&self, exe: &Path) -> Res<String> {
        format(&self.server, exe)
    }
    pub fn build(&self, exe: &Path, name: &str, files: &std::collections::BTreeMap<String, String>, out: &str) -> Res<()> {
        self.server.desk(json!({"op": "con.build", "id": self.id, "exe": exe, "name": name, "files": files, "out": out}), Duration::from_secs(120)).map(drop)
    }

    /// Передать задание. Файлы, на которые оно ссылается, уходят раньше него и получают пути сервера.
    pub fn job(&self, mirror: &Path, n: u64, how: &str, files: &str, job: &Value) -> Res<()> {
        let mut there = vec![];
        for f in files.split('|') {
            let p = Path::new(f);
            if f.is_empty() || p.parent() != Some(mirror) {
                there.push(f.to_owned());
                continue;
            }
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let data = std::fs::read(p).map_err(|e| format!("Файл не прочитан: {e}"))?;
            // Пустой файл здесь только отмечает, что обработка собрана на сервере.
            if !data.is_empty() && self.sent.lock().unwrap().get(&name) != Some(&hash(&data)) {
                self.put(&name, &data)?;
                self.sent.lock().unwrap().insert(name.clone(), hash(&data));
            }
            there.push(format!("{}\\{name}", self.dir));
        }
        self.put("job.txt", format!("\u{feff}{n}\r\n{how}\r\n{}\r\n{job}", there.join("|")).as_bytes())
    }

    fn put(&self, name: &str, data: &[u8]) -> Res<()> {
        self.ask("con.put", json!({"name": name, "data": B64.encode(data)})).map(drop)
    }

    /// Задание, которое 1С ещё не взяла, уже не начнётся.
    pub fn drop_job(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || me.ask("con.drop", json!({})));
    }
    pub fn bring(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || me.ask("con.bring", json!({"window": me.window.map(|w| w.0)})));
    }
    pub fn end(self: &Arc<Self>, n: u64) {
        let (me, (tx, done)) = (self.clone(), std::sync::mpsc::channel());
        std::thread::spawn(move || {
            let _ = me.ask("con.end", json!({"job": n}));
            me.over.store(true, SeqCst);
            let _ = tx.send(());
        });
        // Помощник может как раз закрываться: просьба должна успеть уйти.
        let _ = done.recv_timeout(Duration::from_secs(1));
    }
}
