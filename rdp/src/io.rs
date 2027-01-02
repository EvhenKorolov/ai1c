//! Чтение и запись одновременно по одному описателю: именованный канал или канал RDP.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcess, GetCurrentProcessId, OpenProcessToken, WaitForSingleObject};
use windows::core::{HSTRING, PWSTR};

/// Самое большое сообщение. Больше не бывает и у огромных модулей, а чужая длина не займёт всю память.
pub const MAX: usize = 64 << 20;

pub type Res<T> = Result<T, String>;

/// Описатель, по которому читает один поток, а пишут другие.
pub struct Cable {
    h: HANDLE,
    /// Сколько служебных байт стоит в начале каждого прочитанного куска.
    skip: usize,
    closed: AtomicBool,
    writing: Mutex<()>,
}

unsafe impl Send for Cable {}
unsafe impl Sync for Cable {}

impl Cable {
    /// # Safety
    /// Описатель открыт с FILE_FLAG_OVERLAPPED и больше никому не принадлежит.
    pub unsafe fn new(h: HANDLE, skip: usize) -> Self {
        Self { h, skip, closed: AtomicBool::new(false), writing: Mutex::new(()) }
    }

    /// Подключиться к помощнику. Не ждёт: если он не запущен, сразу ошибка.
    pub fn connect(name: &str) -> Res<Self> {
        let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
        let h = unsafe { CreateFileW(&HSTRING::from(name), GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None) }.map_err(|e| e.message())?;
        let me = unsafe { Self::new(h, 0) };
        // Имя мог занять другой пользователь этого компьютера.
        let mut theirs = u32::MAX;
        let ok = unsafe { GetNamedPipeServerSessionId(h, &mut theirs) }.is_ok() && session() == Some(theirs);
        if ok { Ok(me) } else { Err("Канал открыт в чужом сеансе".into()) }
    }

    /// Начать операцию и дождаться её. После close ожидание прекращается.
    fn run(&self, begin: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>) -> Res<usize> {
        if self.closed() {
            return Err("Связь закрыта".into());
        }
        let event = unsafe { CreateEventW(None, true, false, None) }.map_err(|e| e.message())?;
        let mut o = OVERLAPPED { hEvent: event, ..Default::default() };
        let r = (|| {
            if let Err(e) = begin(&mut o) {
                // Клиент подключился раньше, чем его начали ждать: события не будет.
                if e.code() == ERROR_PIPE_CONNECTED.to_hresult() {
                    return Ok(0);
                }
                if e.code() != ERROR_IO_PENDING.to_hresult() {
                    return Err(e.message());
                }
            }
            let mut n = 0;
            loop {
                if unsafe { WaitForSingleObject(event, 200) } == WAIT_OBJECT_0 {
                    break;
                }
                if self.closed.load(SeqCst) {
                    // Буфер нужен Windows до самого конца операции, поэтому дожидаемся отмены.
                    let _ = unsafe { CancelIoEx(self.h, Some(&o)) };
                    let _ = unsafe { GetOverlappedResult(self.h, &o, &mut n, true) };
                    return Err("Связь закрыта".into());
                }
            }
            unsafe { GetOverlappedResult(self.h, &o, &mut n, true) }.map_err(|e| e.message())?;
            Ok(n as usize)
        })();
        let _ = unsafe { CloseHandle(event) };
        r
    }

    /// Прочитать очередной кусок.
    pub fn read(&self) -> Res<Vec<u8>> {
        let mut b = vec![0u8; 64 << 10];
        let n = self.run(|o| unsafe { ReadFile(self.h, Some(&mut b), None, Some(o)) })?;
        if n < self.skip || n == 0 {
            return Err("Связь прервалась".into());
        }
        b.truncate(n);
        b.drain(..self.skip);
        Ok(b)
    }

    /// Записать всё. Сообщения разных потоков не перемешиваются.
    pub fn write(&self, data: &[u8]) -> Res<()> {
        let _g = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        for mut part in data.chunks(32 << 10) {
            while !part.is_empty() {
                let n = self.run(|o| unsafe { WriteFile(self.h, Some(part), None, Some(o)) })?;
                if n == 0 {
                    return Err("Связь прервалась".into());
                }
                part = &part[n..];
            }
        }
        Ok(())
    }

    /// Сообщение: длина и JSON.
    pub fn say(&self, v: &serde_json::Value) -> Res<()> {
        let body = v.to_string().into_bytes();
        if body.len() > MAX {
            return Err("Слишком большой текст для передачи".into());
        }
        let mut all = (body.len() as u32).to_le_bytes().to_vec();
        all.extend(body);
        self.write(&all)
    }

    pub fn close(&self) {
        self.closed.store(true, SeqCst);
    }
    pub fn closed(&self) -> bool {
        self.closed.load(SeqCst)
    }
}

impl Drop for Cable {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.h) };
    }
}

/// Сообщения из потока байт: куски приходят как попало.
#[derive(Default)]
pub struct Frames(Vec<u8>);

impl Frames {
    pub fn push(&mut self, data: &[u8]) {
        self.0.extend_from_slice(data);
    }
    /// Следующее целое сообщение. Ошибка: это не наш разговор, связь надо закрыть.
    pub fn take(&mut self) -> Res<Option<serde_json::Value>> {
        let Some(head) = self.0.first_chunk::<4>() else { return Ok(None) };
        let n = u32::from_le_bytes(*head) as usize;
        if n > MAX {
            return Err("Непонятное сообщение".into());
        }
        if self.0.len() < 4 + n {
            return Ok(None);
        }
        let v = serde_json::from_slice(&self.0[4..4 + n]).map_err(|_| "Непонятное сообщение".to_owned())?;
        self.0.drain(..4 + n);
        Ok(Some(v))
    }
    /// Прочитать одно сообщение целиком.
    pub fn next(&mut self, c: &Cable) -> Res<serde_json::Value> {
        loop {
            if let Some(v) = self.take()? {
                return Ok(v);
            }
            self.push(&c.read()?);
        }
    }
}

fn session() -> Option<u32> {
    let mut s = 0;
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut s) }.ok()?;
    Some(s)
}

/// Код пользователя Windows.
fn sid() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        // Выравнивание, как у структуры, которую сюда запишут.
        let mut b = [0u64; 32];
        let mut n = 0;
        let r = GetTokenInformation(token, TokenUser, Some(b.as_mut_ptr().cast()), size_of_val(&b) as u32, &mut n);
        let _ = CloseHandle(token);
        r.ok()?;
        let mut s = PWSTR::null();
        ConvertSidToStringSidW((*b.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut s).ok()?;
        let t = s.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(s.0.cast())));
        t
    }
}

/// Имя канала помощника: своё у каждого пользователя и сеанса.
pub fn pipe_name() -> Option<String> {
    // Для проверок без настоящего клиента RDP.
    #[cfg(debug_assertions)]
    if let Ok(n) = std::env::var("AI1C_RDP_PIPE") {
        return Some(n);
    }
    Some(format!(r"\\.\pipe\ai1c-rdp-{}-{}", session()?, sid()?))
}

/// Ждать подключений. Открыть канал может только этот же пользователь и только с этого компьютера.
pub fn listen(name: &str, mut each: impl FnMut(Cable)) -> Res<()> {
    let rules = HSTRING::from(format!("D:P(A;;GA;;;{})", sid().ok_or("Не узнать пользователя Windows")?));
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&rules, SDDL_REVISION_1, &mut sd, None) }.map_err(|e| e.message())?;
    let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
    let r = (|| {
        let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
        loop {
            let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
            let h = unsafe { CreateNamedPipeW(&HSTRING::from(name), PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | first, mode, PIPE_UNLIMITED_INSTANCES, 64 << 10, 64 << 10, 0, Some(&sa)) };
            if h.is_invalid() {
                return Err(windows::core::Error::from_thread().message());
            }
            first = FILE_FLAGS_AND_ATTRIBUTES(0);
            let c = unsafe { Cable::new(h, 0) };
            if c.run(|o| unsafe { ConnectNamedPipe(h, Some(o)) }).is_ok() {
                each(c);
            }
        }
    })();
    let _ = unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    r
}
