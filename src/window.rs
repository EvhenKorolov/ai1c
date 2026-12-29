//! Окно редактора на Monaco. Страница и Monaco встроены в программу, интернет не нужен.
//! Показывает их WebView2: он входит в Windows 11 и в обновлённую Windows 10.
use crate::patch::Hunk;
use serde::Deserialize;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};
use wry::raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
use wry::{WebContext, WebViewBuilder, http};

const ORIGIN: &str = "http://ai1c.localhost/";

/// Сообщения от страницы.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum From {
    Ready,
    Lint {
        text: String,
        n: u64,
    },
    /// Просьба изменить код. Строки [from, to), нули: весь текст.
    Ask {
        request: String,
        text: String,
        from: usize,
        to: usize,
    },
    Stop,
    Save {
        text: String,
    },
    #[serde(skip)]
    Closed,
    #[serde(skip)]
    Failed(String),
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Value>,
}

impl Handle {
    /// Ложь: окно уже закрыто.
    pub fn send(&self, v: Value) -> bool {
        self.tx.send(v).is_ok()
    }
}

pub fn hunks(h: &[Hunk]) -> Value {
    h.iter().map(|h| json!({"at": h.at, "old": h.old, "new": h.new})).collect()
}

fn file(path: &str) -> Option<(&'static str, &'static [u8])> {
    macro_rules! f {
        ($t:literal, $p:literal) => {
            ($t, include_bytes!(concat!("../assets/", $p)).as_slice())
        };
    }
    Some(match path {
        "/" => f!("text/html; charset=utf-8", "editor/index.html"),
        "/style.css" => f!("text/css; charset=utf-8", "editor/style.css"),
        "/app.js" => f!("text/javascript; charset=utf-8", "editor/app.js"),
        "/bsl.js" => f!("text/javascript; charset=utf-8", "editor/bsl.js"),
        "/vs/loader.js" => f!("text/javascript; charset=utf-8", "monaco/vs/loader.js"),
        "/vs/nls.messages.ru.js" => f!("text/javascript; charset=utf-8", "monaco/vs/nls.messages.ru.js"),
        "/vs/editor/editor.main.js" => f!("text/javascript; charset=utf-8", "monaco/vs/editor/editor.main.js"),
        "/vs/editor/editor.main.css" => f!("text/css; charset=utf-8", "monaco/vs/editor/editor.main.css"),
        "/vs/base/worker/workerMain.js" => f!("text/javascript; charset=utf-8", "monaco/vs/base/worker/workerMain.js"),
        "/vs/base/browser/ui/codicons/codicon/codicon.ttf" => f!("font/ttf", "monaco/vs/base/browser/ui/codicons/codicon/codicon.ttf"),
        _ => return None,
    })
}

struct Host(HWND);
impl HasWindowHandle for Host {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let h = std::num::NonZeroIsize::new(self.0.0 as isize).ok_or(HandleError::Unavailable)?;
        // Окно живёт дольше WebView: оба создаёт и закрывает один поток.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(h))) })
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, wp, lp)
    }
}

/// Открыть окно в своём потоке. `near`: где его показать, `on` получает сообщения страницы.
pub fn open(near: RECT, dark: bool, on: impl Fn(From) + Clone + Send + 'static) -> Handle {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        if let Err(e) = run(near, dark, &rx, on.clone()) {
            on(From::Failed(e));
        }
        drop(rx);
        on(From::Closed);
    });
    Handle { tx }
}

fn run(near: RECT, dark: bool, rx: &Receiver<Value>, on: impl Fn(From) + 'static) -> Result<(), String> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        // Значок программы кладёт в файл winresource под номером 1.
        let icon = LoadIconW(Some(inst), windows::core::PCWSTR(1 as *const u16)).unwrap_or_default();
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: w!("Ai1cEditor"), hIcon: icon, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&class);
        let (w, h) = ((near.right - near.left).clamp(700, 1300), (near.bottom - near.top).clamp(500, 1000));
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("Ai1cEditor"), &HSTRING::from("Редактор AI-помощника 1С"), WS_OVERLAPPEDWINDOW, near.left, near.top, w, h, None, None, Some(inst), None).map_err(|e| e.to_string())?;
        if dark {
            let on = windows::core::BOOL(1);
            let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as *const _, 4);
        }
        let mut context = WebContext::new(Some(crate::update::local().join("webview")));
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_background_color(if dark { (0x1D, 0x1E, 0x20, 255) } else { (0xF6, 0xF6, 0xF4, 255) })
            .with_custom_protocol("ai1c".into(), |_, r| {
                let (status, mime, body): (u16, &str, &[u8]) = file(r.uri().path()).map_or((404, "text/plain", b"".as_slice()), |(t, b)| (200, t, b));
                http::Response::builder().status(status).header("Content-Type", mime).header("Access-Control-Allow-Origin", "http://ai1c.localhost").body(Cow::Borrowed(body)).unwrap()
            })
            .with_ipc_handler(move |r| {
                // Принимаем только свою страницу.
                if r.uri().to_string().starts_with(ORIGIN)
                    && let Ok(m) = serde_json::from_str::<From>(r.body())
                {
                    on(m);
                }
            })
            .with_navigation_handler(|u| u.starts_with(ORIGIN) || u.starts_with("ai1c://"))
            .with_url("ai1c://localhost/")
            .build(&Host(hwnd))
            .map_err(|e| format!("Окно редактора не открылось: {e}. Нужен Microsoft Edge WebView2"));
        let view = match view {
            Ok(v) => v,
            Err(e) => {
                let _ = DestroyWindow(hwnd);
                return Err(e);
            }
        };
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        SetTimer(Some(hwnd), 1, 30, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TIMER && msg.hwnd == hwnd {
                loop {
                    match rx.try_recv() {
                        Ok(v) => {
                            if v["type"] == "open" {
                                if IsIconic(hwnd).as_bool() {
                                    let _ = ShowWindow(hwnd, SW_RESTORE);
                                }
                                let _ = SetForegroundWindow(hwnd);
                            }
                            // JSON это и допустимое выражение JavaScript.
                            let _ = view.evaluate_script(&format!("window.fromHost({v})"));
                        }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            let _ = DestroyWindow(hwnd);
                            break;
                        }
                    }
                }
            }
            if msg.message == WM_SETFOCUS {
                let _ = view.focus();
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_files_and_messages() {
        let page = String::from_utf8_lossy(file("/").unwrap().1).into_owned();
        for m in regex::Regex::new(r#"(?:src|href)="(/[^"]+)""#).unwrap().captures_iter(&page) {
            assert!(file(&m[1]).is_some(), "{}", &m[1]);
        }
        assert!(file("/../Cargo.toml").is_none());
        assert!(matches!(serde_json::from_str(r#"{"type":"lint","text":"а","n":2}"#), Ok(From::Lint { n: 2, .. })));
        assert!(serde_json::from_str::<From>(r#"{"type":"closed"}"#).is_err());
    }
}
