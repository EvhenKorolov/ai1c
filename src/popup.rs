//! Горячие клавиши и всплывающая подсказка у каретки.
//!
//! Клавиши регистрируются, только пока активен конфигуратор, поэтому в других
//! программах Tab, Esc и сочетания помощника работают как обычно.
use crate::editor;
use crate::win::{self, Dock, Win};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

pub enum Cmd {
    /// Короткое сообщение (ожидание или ошибка).
    Status(String),
    /// Готовое дополнение: Tab вставляет, Esc закрывает.
    Suggest(String),
    /// Продолжение уже показанного дополнения: закрытую подсказку не открывает.
    Grow(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Key {
    Complete,
    Focus,
    Accept(String),
    Cancel,
}

const ID_COMPLETE: i32 = 1;
const ID_FOCUS: i32 = 2;
const ID_TAB: i32 = 3;
const ID_ESC: i32 = 4;

#[derive(Default)]
struct View {
    text: String,
    suggestion: bool,
}
thread_local!(static VIEW: RefCell<View> = RefCell::default());

struct Look {
    font: HFONT,
    pad: i32,
}

fn look(scale: f32) -> Look {
    let h = -(13.0 * scale) as i32;
    let font = unsafe {
        CreateFontW(h, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Consolas"))
    };
    Look { font, pad: (8.0 * scale) as i32 }
}

fn dpi_scale(h: HWND) -> f32 {
    unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(h) }.max(96) as f32 / 96.0
}

fn body(v: &View) -> Vec<u16> {
    let t = if v.suggestion { format!("{}\n\nTab вставить   Esc закрыть", v.text.trim_start_matches('\n')) } else { v.text.clone() };
    t.replace('\t', "    ").encode_utf16().collect()
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                let brush = CreateSolidBrush(COLORREF(0x00E6FDFF)); // светло-жёлтый
                FillRect(dc, &r, brush);
                let _ = DeleteObject(brush.into());
                let l = look(dpi_scale(h));
                let old = SelectObject(dc, l.font.into());
                SetBkMode(dc, TRANSPARENT);
                VIEW.with_borrow(|v| {
                    SetTextColor(dc, COLORREF(if v.suggestion { 0x00803000 } else { 0x00505050 }));
                    let mut tr = RECT { left: l.pad, top: l.pad, right: r.right - l.pad, bottom: r.bottom - l.pad };
                    DrawTextW(dc, &mut body(v), &mut tr, DT_NOPREFIX | DT_LEFT);
                });
                SelectObject(dc, old);
                let _ = DeleteObject(l.font.into());
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

fn place(popup: HWND, host: Win) {
    unsafe {
        let l = look(dpi_scale(host.h()));
        let dc = GetDC(Some(popup));
        let old = SelectObject(dc, l.font.into());
        let mut r = RECT::default();
        VIEW.with_borrow(|v| DrawTextW(dc, &mut body(v), &mut r, DT_CALCRECT | DT_NOPREFIX));
        SelectObject(dc, old);
        ReleaseDC(Some(popup), dc);
        let _ = DeleteObject(l.font.into());
        let hr = host.rect();
        let w = (r.right + 2 * l.pad + 2).min(hr.right - hr.left - 40);
        let h = (r.bottom + 2 * l.pad + 2).min((hr.bottom - hr.top) * 2 / 3);
        let (mut x, mut y) = match editor::caret(host) {
            Some((p, ch)) if p.y + 4 + h > hr.bottom => (p.x, p.y - ch - 4 - h),
            Some((p, _)) => (p.x, p.y + 4),
            None => ((hr.left + hr.right - w) / 2, hr.bottom - h - 60),
        };
        x = x.clamp(hr.left + 8, (hr.right - w - 8).max(hr.left + 8));
        y = y.max(hr.top + 8);
        let _ = SetWindowPos(popup, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(Some(popup), None, true);
    }
}

fn hotkey(id: i32, mods: HOT_KEY_MODIFIERS, vk: VIRTUAL_KEY, on: bool) -> bool {
    unsafe {
        if on { RegisterHotKey(None, id, mods | MOD_NOREPEAT, vk.0 as u32).is_ok() } else { UnregisterHotKey(None, id).is_ok() }
    }
}

/// Поток подсказки. `on_key` вызывается в этом же потоке и не должен блокировать.
pub fn run(dock: Arc<Dock>, rx: Receiver<Cmd>, on_key: impl Fn(Key), on_error: impl Fn(String)) {
    let popup = unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("Ai1cPopup"), ..Default::default() };
        RegisterClassW(&class);
        match CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("Ai1cPopup"), w!(""), WS_POPUP | WS_BORDER, 0, 0, 10, 10, None, None, Some(inst.into()), None) {
            Ok(h) => h,
            Err(e) => return on_error(format!("Не удалось создать окно подсказки: {e}")),
        }
    };
    let (mut main_on, mut tab_on, mut esc_on, mut warned) = (false, false, false, false);
    let mut shown = false;
    let mut anchor = None;
    let mut expires: Option<Instant> = None;
    while !dock.stop.load(std::sync::atomic::Ordering::SeqCst) {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_HOTKEY {
                match msg.wParam.0 as i32 {
                    ID_COMPLETE => on_key(Key::Complete),
                    ID_FOCUS => on_key(Key::Focus),
                    ID_TAB => {
                        shown = false;
                        on_key(Key::Accept(VIEW.with_borrow(|v| v.text.clone())));
                    }
                    ID_ESC => {
                        shown = false;
                        on_key(Key::Cancel);
                    }
                    _ => {}
                }
            }
            unsafe { DispatchMessageW(&msg) };
        }
        let host = dock.host();
        let active = host.is_some_and(|h| win::foreground() == h);
        loop {
            match rx.try_recv() {
                Ok(c) => {
                    let (text, suggestion) = match c {
                        Cmd::Grow(t) => {
                            if let Some(h) = host.filter(|_| shown && active) {
                                VIEW.set(View { text: t, suggestion: true });
                                place(popup, h);
                            }
                            continue;
                        }
                        Cmd::Suggest(t) => (t, true),
                        Cmd::Status(t) => (t, false),
                    };
                    if let Some(h) = host.filter(|_| active) {
                        VIEW.set(View { text, suggestion });
                        place(popup, h);
                        anchor = editor::caret(h).map(|(p, _)| (p.x, p.y));
                        expires = (!suggestion).then(|| Instant::now() + Duration::from_secs(60));
                        shown = true;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        if shown {
            let suggestion = VIEW.with_borrow(|v| v.suggestion);
            // Человек продолжил печатать или ушёл в другое место.
            let moved = suggestion && host.and_then(editor::caret).map(|(p, _)| (p.x, p.y)) != anchor;
            if !active || moved || expires.is_some_and(|e| Instant::now() > e) {
                shown = false;
                on_key(Key::Cancel);
            }
        }
        if !shown && unsafe { IsWindowVisible(popup) }.as_bool() {
            let _ = unsafe { ShowWindow(popup, SW_HIDE) };
        }
        let want_tab = shown && VIEW.with_borrow(|v| v.suggestion);
        if active != main_on {
            let a = hotkey(ID_COMPLETE, MOD_ALT, VK_OEM_5, active);
            let b = hotkey(ID_FOCUS, MOD_ALT, VK_Q, active);
            if active && !(a && b) && !warned {
                warned = true;
                on_error(format!("Сочетание {} занято другой программой", if a { "Alt+Q" } else if b { "Alt+\\" } else { "Alt+\\ и Alt+Q" }));
            }
            main_on = active;
        }
        if want_tab != tab_on {
            hotkey(ID_TAB, HOT_KEY_MODIFIERS(0), VK_TAB, want_tab);
            tab_on = want_tab;
        }
        if shown != esc_on {
            hotkey(ID_ESC, HOT_KEY_MODIFIERS(0), VK_ESCAPE, shown);
            esc_on = shown;
        }
        // Сочетание клавиш будит поток сразу, а без подсказки на экране проверять остальное можно реже.
        unsafe { MsgWaitForMultipleObjectsEx(None, if shown { 15 } else if active { 40 } else { 120 }, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }
}
