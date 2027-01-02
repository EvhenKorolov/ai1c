//! Сервер отладки 1С (dbgs.exe). Общий для помощника и агента: запускают его рядом с самой 1С.
use crate::onec;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::Child;
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject};

/// Задание Windows: при закрытии завершает все свои процессы.
pub struct Job(HANDLE);
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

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

/// Запущенный сервер отладки. Гаснет вместе с нами.
pub struct Dbgs {
    child: Child,
    _job: Option<Job>,
    pub url: String,
}

impl Dbgs {
    pub fn kill(&mut self) {
        let _ = self.child.kill();
    }
}

impl Drop for Dbgs {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Запустить. `exe`: чем откроют базу.
pub fn launch(exe: &Path) -> Result<Dbgs, String> {
        let dbgs = exe.with_file_name("dbgs.exe");
        if !dbgs.is_file() {
            return Err(format!("Рядом с платформой нет сервера отладки {}. Установите его: в установщике 1С это часть «Сервер» или «Толстый клиент»", dbgs.display()));
        }
        let note = std::env::temp_dir().join(format!("ai1c-dbgs-{}.txt", onec::uuid()));
        let mut cmd = std::process::Command::new(&dbgs);
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
        let mut server = cmd
            .args(["--addr=127.0.0.1", "--portRange=15600:15799", &format!("--ownerPID={}", std::process::id()), &format!("--notify={}", note.display())])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("Сервер отладки не запустился: {e}"))?;
        let job = Job::new();
        if let Some(j) = &job {
            j.add(&server);
        }
        let mut url = String::new();
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(100));
            url = std::fs::read(&note).map(|b| wide(&b)).unwrap_or_default();
            if url.contains(':') || server.try_wait().is_ok_and(|s| s.is_some()) {
                break;
            }
        }
        let _ = std::fs::remove_file(&note);
        if !url.contains(':') {
            let _ = server.kill();
            return Err("Сервер отладки 1С запустился, но не ответил".into());
        }
        let url = if url.starts_with("http") { url } else { format!("http://{url}") };
    Ok(Dbgs { child: server, _job: job, url })
}

/// Ключи, с которыми открывают базу для отладки.
pub fn keys(url: &str) -> String {
    format!("/DEBUG -http -attach /DEBUGGERURL {url}")
}

/// Файл сервера отладки записан в UTF-16.
pub fn wide(b: &[u8]) -> String {
    let t = if b.starts_with(&[0xFF, 0xFE]) { String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()) } else { String::from_utf8_lossy(b).into_owned() };
    t.trim_matches(['\u{feff}', '\0', ' ', '\r', '\n']).to_owned()
}
