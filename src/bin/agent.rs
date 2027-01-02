//! Агент для сервера. Работает в сеансе RDP рядом с Конфигуратором и выполняет просьбы помощника
//! с компьютера человека: показать окна Конфигуратора, прочитать модуль, вставить код, выполнить
//! код в базе, которую человек подключил, прочитать и записать обработку, которую он выбрал,
//! выгрузить конфигурацию базы (desk.rs, unload.rs).
//! Прав администратора не просит, портов не открывает, свои файлы держит в %LOCALAPPDATA%\ai1c\server.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Общие с помощником файлы нужны здесь не целиком.
#![allow(dead_code)]
#[path = "../bases.rs"]
mod bases;
#[path = "../dbgs.rs"]
mod dbgs;
#[path = "../desk.rs"]
mod desk;
#[path = "../editor.rs"]
mod editor;
#[path = "../keep.rs"]
mod keep;
#[path = "../onec.rs"]
mod onec;
#[path = "../plan.rs"]
mod plan;
#[path = "../platform.rs"]
mod platform;
#[path = "../screens.rs"]
mod screens;
#[path = "../skd.rs"]
mod skd;
#[path = "../spec.rs"]
mod spec;
#[path = "../unload.rs"]
mod unload;
#[path = "../win.rs"]
mod win;

use ai1c_rdp::{CHANNEL, Cable, Frames, SPEECH};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use win::Win;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

type Res<T> = Result<T, String>;

const TITLE: &str = "ИИшница 1С: связь с вашим компьютером";
const WAIT: &str = "Жду помощника на вашем компьютере.\n\nТам должны быть запущены ИИшница 1С и включена работа через RDP: Настройки, Запуск. Если её включили только что, переподключитесь к серверу.";
const LINKED: &str = "Связь есть. Выберите этот Конфигуратор в ИИшнице на своём компьютере.\n\nОкно RDP не сворачивайте: код читается и вставляется нажатиями клавиш. Закройте это окно, чтобы прекратить доступ.";
const LOCAL: &str = "Эту программу запускают на сервере, в сеансе удалённого рабочего стола. Сейчас сеанс обычный.";

/// Что показать в окне.
static SAYS: Mutex<String> = Mutex::new(String::new());

fn say(t: impl Into<String>) {
    *SAYS.lock().unwrap_or_else(|e| e.into_inner()) = t.into();
}

/// Открыть канал внутри RDP.
fn channel() -> Res<Cable> {
    // Для проверок без сервера: обычный канал вместо RDP.
    #[cfg(debug_assertions)]
    if let Ok(n) = std::env::var("AI1C_AGENT_PIPE") {
        return Cable::connect(&n);
    }
    unsafe {
        let ch = WTSVirtualChannelOpenEx(WTS_CURRENT_SESSION, CHANNEL, WTS_CHANNEL_OPTION_DYNAMIC).map_err(|e| e.message())?;
        // Одновременно читать и писать можно только через описатель файла этого канала.
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        let mut own = HANDLE::default();
        let r = WTSVirtualChannelQuery(ch, WTSVirtualFileHandle, &mut p, &mut n).and_then(|()| {
            let file = if n as usize == size_of::<HANDLE>() && !p.is_null() { p.cast::<HANDLE>().read_unaligned() } else { HANDLE::default() };
            WTSFreeMemory(p);
            DuplicateHandle(GetCurrentProcess(), file, GetCurrentProcess(), &mut own, 0, false, DUPLICATE_SAME_ACCESS)
        });
        let _ = WTSVirtualChannelClose(ch);
        r.map_err(|e| e.message())?;
        // Каждый кусок приходит с заголовком.
        Ok(Cable::new(own, size_of::<CHANNEL_PDU_HEADER>()))
    }
}

fn hosts() -> Value {
    win::find_configurators().into_iter().map(|w| json!({"id": w.0, "title": w.title(), "version": win::platform_version(w)})).collect()
}

const OLD: &str = "Агент на сервере старее помощника и этого не умеет. Обновите его";

fn tell(c: &Cable, n: &Value, r: Res<Value>) -> Res<()> {
    c.say(&match r {
        Ok(v) => json!({"n": n, "ok": v}),
        Err(e) => json!({"n": n, "err": e}),
    })
}

fn answer(q: &Value) -> Res<Value> {
    let text = |k: &str| q[k].as_str().map(str::to_owned).ok_or_else(|| format!("В просьбе нет {k}"));
    if q["op"] == "hosts" {
        return Ok(hosts());
    }
    let host = Win(q["host"].as_i64().unwrap_or(0) as isize);
    if !host.alive() || !win::is_configurator(host) {
        return Err("Этот Конфигуратор на сервере уже закрыт".into());
    }
    // У свёрнутого и отключённого сеанса активного окна нет, и клавиши нажимать некуда.
    if win::foreground().some().is_none() {
        return Err("Рабочий стол сервера сейчас не активен. Разверните окно RDP и повторите".into());
    }
    match q["op"].as_str().unwrap_or("") {
        "selection" => editor::selection(host).map(|t| json!(t)),
        "context" => editor::context(host).map(|c| json!({"prefix": c.prefix, "suffix": c.suffix})),
        "paste" => editor::paste(host, &text("text")?).map(|()| Value::Null),
        // Новый текст составлен по прежнему. Если модуль с тех пор изменили, вставлять нельзя.
        "put" => {
            let (old, new) = (text("old")?, text("new")?);
            editor::rewrite(host, |now| if now == old { Ok(new.clone()) } else { Err("Модуль на сервере изменился, пока готовилась вставка. Повторите".into()) }).map(|()| Value::Null)
        }
        _ => Err(OLD.into()),
    }
}

/// Случайная метка этого запуска: по ней помощник узнаёт агента после обрыва связи.
fn run() -> &'static str {
    use std::hash::{BuildHasher, RandomState};
    static RUN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    RUN.get_or_init(|| format!("{:016x}{:016x}", RandomState::new().hash_one(1), RandomState::new().hash_one(2)))
}

/// Вывести агент вперёд: окно выбора файла должно открыться на виду.
fn front() {
    if let Ok(h) = unsafe { FindWindowW(w!("ai1c-agent"), None) } {
        let _ = unsafe { ShowWindow(h, SW_RESTORE) };
        let _ = editor::activate(Win(h.0 as isize));
    }
}

fn talk(c: &Arc<Cable>) -> Res<()> {
    let name = |k: &str| std::env::var(k).unwrap_or_default();
    c.say(&json!({"hello": SPEECH, "run": run(), "version": env!("CARGO_PKG_VERSION"), "computer": name("COMPUTERNAME"), "user": name("USERNAME"), "hosts": hosts(), "can": ["bases", "files", "debug", "write", "plans", "config"]}))?;
    let mut frames = Frames::default();
    loop {
        let q = frames.next(c)?;
        // Канал открывается и без помощника. Связь есть, когда он о чём-то спросил.
        say(LINKED);
        // База и файлы ждать клавиш Конфигуратора не должны, и наоборот.
        let c = c.clone();
        if q["op"].as_str().is_some_and(|o| o == "bases" || o.starts_with("con.") || o.starts_with("dbg.") || o.starts_with("file.") || o.starts_with("plan.") || o.starts_with("cfg.")) {
            std::thread::spawn(move || {
                let r = desk::answer(&q, front).unwrap_or_else(|| Err(OLD.into()));
                let _ = tell(&c, &q["n"], r);
            });
        } else {
            tell(&c, &q["n"], answer(&q))?;
        }
    }
}

fn serve() {
    loop {
        let remote = cfg!(debug_assertions) && std::env::var_os("AI1C_AGENT_PIPE").is_some() || unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0;
        if !remote {
            say(LOCAL);
        } else {
            match channel() {
                Ok(c) => {
                    let _ = talk(&Arc::new(c));
                    say(WAIT);
                }
                // Причина нужна, если связь так и не появится.
                Err(e) => say(format!("{WAIT}\n\nОтвет Windows: {}", e.trim())),
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

unsafe extern "system" fn event(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    match m {
        WM_TIMER => {
            let t = SAYS.lock().unwrap_or_else(|e| e.into_inner()).replace('\n', "\r\n");
            if let Ok(label) = unsafe { GetDlgItem(Some(h), 1) } {
                let mut now = vec![0u16; t.encode_utf16().count() + 2];
                let n = unsafe { GetWindowTextW(label, &mut now) } as usize;
                // Без изменений не трогаем: иначе текст мигает.
                if String::from_utf16_lossy(&now[..n]) != t {
                    let _ = unsafe { SetWindowTextW(label, &HSTRING::from(t)) };
                }
            }
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC => LRESULT(unsafe { GetSysColorBrush(COLOR_WINDOW) }.0 as isize),
        WM_DESTROY => {
            // Код, который стоит на точке останова, должен пойти дальше.
            desk::quit();
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, m, a, b) },
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Имя без «Global»: у каждого сеанса свой агент.
        let _one = CreateMutexW(None, false, w!("Local\\ai1c-agent"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(old) = FindWindowW(w!("ai1c-agent"), None) {
                let _ = ShowWindow(old, SW_RESTORE);
                let _ = SetForegroundWindow(old);
            }
            return Ok(());
        }
        say(WAIT);
        // Для проверок: работать только с одной, нами же запущенной 1С.
        #[cfg(debug_assertions)]
        if let Some(p) = std::env::var("AI1C_ONLY_PID").ok().and_then(|p| p.parse().ok()) {
            let _ = win::ONLY_PID.set(p);
        }
        std::thread::spawn(desk::tidy);
        std::thread::spawn(serve);
        let me: HINSTANCE = GetModuleHandleW(None)?.into();
        // Значок программы winresource кладёт под номером 1.
        let icon = LoadIconW(Some(me), windows::core::PCWSTR(1 as *const u16)).unwrap_or_default();
        let class = WNDCLASSW { lpfnWndProc: Some(event), hInstance: me, hIcon: icon, hCursor: LoadCursorW(None, IDC_ARROW)?, hbrBackground: GetSysColorBrush(COLOR_WINDOW), lpszClassName: w!("ai1c-agent"), ..Default::default() };
        RegisterClassW(&class);
        let px = |n: i32| n * GetDpiForSystem() as i32 / 96;
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("ai1c-agent"), &HSTRING::from(TITLE), style, CW_USEDEFAULT, CW_USEDEFAULT, px(460), px(250), None, None, Some(me), None)?;
        let label = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), &HSTRING::from(WAIT), WS_CHILD | WS_VISIBLE, px(18), px(16), px(410), px(185), Some(h), Some(HMENU(1 as *mut _)), Some(me), None)?;
        let font = CreateFontW(-px(14), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        SendMessageW(label, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        SetTimer(Some(h), 1, 400, None);
        let _ = ShowWindow(h, SW_SHOWNORMAL);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(())
}
