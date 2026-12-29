//! Меню помощника в конфигураторе: Ctrl и правая кнопка мыши.
//!
//! Перехват мыши живёт в отдельном потоке и ставится, только пока конфигуратор активен:
//! остальным программам он не мешает. Нажатие без Ctrl сразу передаётся дальше.
use crate::win::{self, Dock, Win};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

/// Окно конфигуратора, в котором ловим нажатие. Ноль: ничего не ловим.
static HOST: AtomicIsize = AtomicIsize::new(0);
static SWALLOW: AtomicBool = AtomicBool::new(false);
const ASKED: u32 = WM_APP + 1;

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            match wp.0 as u32 {
                WM_RBUTTONDOWN if GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 => {
                    let host = Win(HOST.load(SeqCst));
                    let at = (*(lp.0 as *const MSLLHOOKSTRUCT)).pt;
                    let under = GetAncestor(WindowFromPoint(at), GA_ROOT);
                    if host.0 != 0 && Win::of(under) == host && win::foreground() == host {
                        SWALLOW.store(true, SeqCst);
                        // Меню открываем после выхода из перехвата: здесь ждать нельзя.
                        let _ = PostThreadMessageW(windows::Win32::System::Threading::GetCurrentThreadId(), ASKED, WPARAM(at.x as usize), LPARAM(at.y as isize));
                        return LRESULT(1);
                    }
                }
                WM_RBUTTONUP if SWALLOW.swap(false, SeqCst) => return LRESULT(1),
                _ => {}
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, wp, lp) }
}

fn show(owner: HWND, host: Win, at: POINT, items: &[&str]) -> Option<usize> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        for (i, t) in items.iter().enumerate() {
            let _ = if t.is_empty() { AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null()) } else { AppendMenuW(m, MF_STRING, i + 1, &HSTRING::from(*t)) };
        }
        // Без активного окна-владельца меню не закроется по щелчку мимо него.
        let _ = SetForegroundWindow(owner);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, owner, None);
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        let _ = SetForegroundWindow(host.h());
        (r.0 as usize).checked_sub(1)
    }
}

/// Поток меню. `on`: какая включена настройка, `pick`: номер выбранного пункта.
pub fn run(dock: Arc<Dock>, items: Vec<&'static str>, on: impl Fn() -> bool, pick: impl Fn(usize)) {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: w!("Ai1cMenu"), ..Default::default() };
        RegisterClassW(&class);
        let Ok(owner) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("Ai1cMenu"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None) else { return };
        SetTimer(Some(owner), 1, 150, None);
        let mut set: Option<HHOOK> = None;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() && !dock.stop.load(SeqCst) {
            if msg.message == WM_TIMER {
                let host = dock.host().filter(|h| win::foreground() == *h && on());
                HOST.store(host.map_or(0, |h| h.0), SeqCst);
                match (host.is_some(), set) {
                    (true, None) => set = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), Some(inst), 0).ok(),
                    (false, Some(h)) => {
                        let _ = UnhookWindowsHookEx(h);
                        set = None;
                    }
                    _ => {}
                }
            } else if msg.message == ASKED && msg.hwnd.is_invalid() {
                let host = Win(HOST.load(SeqCst));
                if host.0 != 0
                    && let Some(i) = show(owner, host, POINT { x: msg.wParam.0 as i32, y: msg.lParam.0 as i32 }, &items)
                {
                    pick(i);
                }
            }
            DispatchMessageW(&msg);
        }
        if let Some(h) = set {
            let _ = UnhookWindowsHookEx(h);
        }
    }
}
