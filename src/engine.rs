//! Локальный движок: llama-server из папки engine рядом с программой.
//!
//! Сервер слушает только 127.0.0.1 на случайном порту и требует одноразовый ключ.
//! Процессы привязаны к Job Object: Windows завершит их вместе с помощником,
//! даже если он упадёт.
use crate::config::{Backend, Config};
use crate::server;
use serde_json::Value;
use std::hash::{BuildHasher, Hasher};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Модель и проверка кода уступают процессор окнам: 1С и другие программы не подтормаживают.
pub const BELOW_NORMAL: u32 = 0x4000;

#[derive(Clone, Copy, PartialEq)]
pub enum Role {
    Chat,
    Fim,
}

impl Role {
    fn name(self) -> &'static str {
        if self == Role::Chat { "chat" } else { "completion" }
    }
    pub fn ctx(self) -> usize {
        if self == Role::Chat { 8192 } else { 4096 }
    }
    /// После простоя сервер выгружает модель и освобождает память.
    fn idle(self) -> u32 {
        if self == Role::Chat { 600 } else { 1800 }
    }
}

pub fn home() -> PathBuf {
    #[cfg(test)]
    if let Some(p) = std::env::var_os("AI1C_HOME") {
        return p.into();
    }
    std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_else(|| ".".into())
}

/// Можно ли писать в папку. Общую установку на сервере меняет только администратор.
pub fn writable(dir: &std::path::Path) -> bool {
    let _ = std::fs::create_dir_all(dir);
    let probe = dir.join(format!(".ai1c-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(probe);
    ok
}

/// Папки с моделями: рядом с программой и своя у пользователя.
fn folders() -> [PathBuf; 2] {
    [home().join("models"), crate::update::local().join("models")]
}

fn model_path(name: &str) -> PathBuf {
    let all = folders().map(|d| d.join(name));
    all.iter().find(|p| p.is_file()).unwrap_or(&all[0]).clone()
}

/// Имена файлов моделей.
pub fn models() -> Vec<String> {
    let mut v: Vec<String> = folders()
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten())
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.to_lowercase().ends_with(".gguf"))
        .collect();
    v.sort();
    v.dedup();
    v
}

struct Server {
    child: Child,
    model: String,
    gpu: bool,
    link: Link,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Адрес и ключ работающего сервера.
#[derive(Clone)]
pub struct Link {
    base: String,
    key: String,
    http: reqwest::Client,
    /// Модель чужого сервера. None: это наш движок.
    model: Option<String>,
    /// Сколько токенов помещает модель.
    pub ctx: usize,
}

/// Задание Windows: при закрытии завершает все свои процессы.
pub struct Job(HANDLE);
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

pub struct Engine {
    chat: Mutex<Option<Server>>,
    fim: Mutex<Option<Server>>,
    job: Option<Job>,
}

impl Job {
    pub fn new() -> Option<Self> {
        unsafe {
            let j = CreateJobObjectW(None, None).ok()?;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(j, JobObjectExtendedLimitInformation, &info as *const _ as *const _, size_of_val(&info) as u32).ok()?;
            Some(Job(j))
        }
    }
    pub fn add(&self, child: &Child) {
        let _ = unsafe { AssignProcessToJobObject(self.0, HANDLE(child.as_raw_handle())) };
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

fn key() -> String {
    // RandomState берёт случайные числа у операционной системы.
    (0..2).map(|_| format!("{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish())).collect()
}

fn free_memory() -> u64 {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.map_or(u64::MAX, |_| m.ullAvailPhys)
}

impl Engine {
    pub fn new() -> Self {
        Self { chat: Mutex::new(None), fim: Mutex::new(None), job: Job::new() }
    }

    /// Вернуть работающий сервер с нужной моделью, при необходимости запустить.
    pub async fn link(&self, role: Role, model: &str, gpu: bool, status: impl Fn(String)) -> Result<Link, String> {
        let mut slot = if role == Role::Chat { self.chat.lock().await } else { self.fim.lock().await };
        if let Some(s) = slot.as_mut()
            && s.model == model
            && s.gpu == gpu
            && matches!(s.child.try_wait(), Ok(None))
        {
            return Ok(s.link.clone());
        }
        *slot = None;
        let file = model_path(model);
        let size = std::fs::metadata(&file)
            .map_err(|_| format!("Не найден файл модели:\n{}\nСкачайте модель в настройках, раздел «Модели», или выберите другую.", file.display()))?
            .len();
        let gb = |b: u64| b as f64 / 1e9;
        let free = free_memory();
        status(if free < size + 800_000_000 {
            format!("Загружаю модель. Свободно {:.1} ГБ памяти, а нужно около {:.1}: закройте лишние программы, иначе будет медленно", gb(free), gb(size) + 0.8)
        } else {
            "Загружаю модель".into()
        });
        let server = match self.start(role, model, gpu).await {
            Err(_) if gpu => {
                status("Видеоядро не подошло, загружаю модель на процессор".into());
                let mut s = self.start(role, model, false).await?;
                // Запоминаем исходную настройку, чтобы не пробовать видеоядро каждый раз.
                s.gpu = true;
                s
            }
            r => r?,
        };
        let link = server.link.clone();
        *slot = Some(server);
        Ok(link)
    }

    /// Модель для разговора: на этом компьютере или на сервере из настроек.
    pub async fn talk(&self, c: &Config, status: impl Fn(String)) -> Result<Link, String> {
        if c.backend != Backend::Server {
            return self.link(Role::Chat, &c.local_chat, c.gpu, status).await;
        }
        if c.server_url.is_empty() || c.server_model.is_empty() {
            return Err("Сервер модели не подключён. Укажите его адрес и модель в настройках, раздел «Модели»".into());
        }
        let key = crate::secret::read(&server::origin(&c.server_url)).unwrap_or_default();
        Ok(Link { base: c.server_url.clone(), key, http: server::client(&c.server_url)?, model: Some(c.server_model.clone()), ctx: c.server_ctx as usize })
    }

    async fn start(&self, role: Role, model: &str, gpu: bool) -> Result<Server, String> {
        let dir = home().join("engine");
        let exe = dir.join("llama-server.exe");
        if !exe.is_file() {
            return Err(format!("Не найден локальный движок:\n{}\nСкопируйте папку engine рядом с программой.", exe.display()));
        }
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
        let key = key();
        let log_path = crate::config::Config::path().with_file_name(format!("engine-{}.log", role.name()));
        if let Some(d) = log_path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let log = std::fs::File::create(&log_path).map_err(|e| format!("{}: {e}", log_path.display()))?;
        let mut cmd = Command::new(&exe);
        // Настройки llama.cpp из среды пользователя не должны влиять на наш сервер.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().to_uppercase().starts_with("LLAMA_") {
                cmd.env_remove(name);
            }
        }
        cmd.current_dir(&dir)
            .env("LLAMA_API_KEY", &key)
            .arg("-m")
            .arg(model_path(model))
            .args(["--host", "127.0.0.1", "--port", &port.to_string(), "-c", &role.ctx().to_string()])
            .args(["-np", "1", "-cram", "0", "--fit", "off", "--offline", "--no-ui", "--no-slots", "--cors-origins", "localhost"])
            .args(["--sleep-idle-seconds", &role.idle().to_string()])
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(|e| e.to_string())?)
            .stderr(log)
            .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL);
        if gpu { cmd.args(["-ngl", "99"]) } else { cmd.args(["-dev", "none"]) };
        let child = cmd.spawn().map_err(|e| format!("Движок не запустился: {e}"))?;
        if let Some(j) = &self.job {
            j.add(&child);
        }
        // Прокси из настроек Windows к своему компьютеру не применяем.
        let http = reqwest::Client::builder().no_proxy().build().map_err(|e| e.to_string())?;
        let link = Link { base: format!("http://127.0.0.1:{port}"), key, http, model: None, ctx: role.ctx() };
        let mut server = Server { child, model: model.into(), gpu, link };
        let begin = Instant::now();
        loop {
            if let Ok(Some(code)) = server.child.try_wait() {
                return Err(format!("Движок не смог загрузить модель ({code}). Подробности: {}", log_path.display()));
            }
            let probe = server.link.http.get(format!("{}/health", server.link.base)).timeout(Duration::from_secs(2)).send().await;
            if probe.is_ok_and(|r| r.status().is_success()) {
                return Ok(server);
            }
            if begin.elapsed() > Duration::from_secs(300) {
                return Err("Модель не загрузилась за 5 минут. Закройте лишние программы или выберите модель меньше.".into());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    pub async fn stop(&self) {
        *self.chat.lock().await = None;
        *self.fim.lock().await = None;
    }
}

impl Link {
    /// Запрос к чужому серверу. Чего он не понимает, убираем и спрашиваем снова.
    async fn foreign(&self, model: &str, body: &Value) -> Result<reqwest::Response, String> {
        let mut body = body.clone();
        if let Some(o) = body.as_object_mut() {
            o.remove("repeat_penalty");
            o.remove("cache_prompt");
            o.insert("model".into(), model.into());
        }
        loop {
            let mut q = self.http.post(format!("{}/chat/completions", self.base)).header("Content-Type", "application/json").body(body.to_string());
            if !self.key.is_empty() {
                q = q.bearer_auth(&self.key);
            }
            let r = q.send().await.map_err(|e| server::lost(&self.base, e))?;
            if r.status().is_success() {
                return Ok(r);
            }
            let code = r.status().as_u16();
            let said = r.text().await.unwrap_or_default();
            if !matches!(code, 400 | 422) || !server::relax(&mut body, &said) {
                return Err(server::explain(code, &said, model));
            }
        }
    }

    /// Самый длинный ответ в токенах. Рассуждающим моделям на большом сервере нужно больше.
    pub fn answer(&self) -> usize {
        (self.ctx / 4).clamp(2048, 16_384)
    }

    async fn send(&self, path: &str, body: &Value) -> Result<reqwest::Response, String> {
        if let Some(m) = &self.model {
            return self.foreign(m, body).await;
        }
        let r = self
            .http
            .post(format!("{}{path}", self.base))
            .bearer_auth(&self.key)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| format!("Локальная модель не отвечает: {e}"))?;
        if r.status().is_success() {
            return Ok(r);
        }
        let code = r.status();
        Err(format!("Локальная модель вернула ошибку {code}: {}", r.text().await.unwrap_or_default()))
    }

    pub async fn tokens(&self, text: &str) -> Result<usize, String> {
        if self.model.is_some() {
            // Своего счётчика у чужого сервера нет. В русском тексте на токен приходится больше двух знаков.
            return Ok(text.chars().count() / 2 + 1);
        }
        let r = self.send("/tokenize", &serde_json::json!({ "content": text })).await?;
        let v: Value = serde_json::from_slice(&r.bytes().await.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        v["tokens"].as_array().map(Vec::len).ok_or_else(|| "Неожиданный ответ движка".into())
    }

    /// Потоковый запрос. `on` получает каждое событие и возвращает false, чтобы остановить генерацию.
    pub async fn stream(&self, path: &str, body: &Value, on: impl FnMut(&Value) -> bool) -> Result<(), String> {
        // Прогрев ничего не спрашивает.
        if body["n_predict"] == 0 {
            return self.flow(path, body, on).await;
        }
        let place = if self.model.is_some() && !server::near(&self.base) { server::origin(&self.base) } else { String::new() };
        let pass = crate::sent::open(if path == "/completion" { "Дополнение кода" } else { "" }, &place, self.model.as_deref().unwrap_or(""), body)?;
        pass.done(self.flow(path, body, on).await)
    }

    async fn flow(&self, path: &str, body: &Value, mut on: impl FnMut(&Value) -> bool) -> Result<(), String> {
        let mut r = self.send(path, body).await?;
        let mut buf: Vec<u8> = vec![];
        let mut quiet = self.model.as_ref().map(|_| server::Quiet::default());
        while let Some(chunk) = r.chunk().await.map_err(|e| format!("Ответ прервался: {e}"))? {
            buf.extend_from_slice(&chunk);
            while let Some(i) = buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buf.drain(..=i).collect();
                let line = String::from_utf8_lossy(&line);
                let Some(data) = line.trim().strip_prefix("data:") else { continue };
                let Ok(mut v) = serde_json::from_str::<Value>(data.trim()) else { continue };
                if let Some(q) = &mut quiet {
                    let c = &mut v["choices"][0];
                    let last = !c["finish_reason"].is_null();
                    let t = q.feed(c["delta"]["content"].as_str().unwrap_or(""));
                    c["delta"] = serde_json::json!({ "content": if last { t + &q.rest() } else { t } });
                }
                if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
                    return Err(format!("Локальная модель вернула ошибку: {e}"));
                }
                if !on(&v) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}
