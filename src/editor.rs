//! Обмен с редактором модулей. У конфигуратора нет API расширений, поэтому
//! текст берётся его же командами: выделить, копировать, вставить.
use crate::win::{self, Win};
use arboard::{Clipboard, SetExtWindows};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub type Res<T> = Result<T, String>;

/// Операции с редактором идут строго по одной: они делят клавиатуру и буфер.
static BUSY: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Context {
    pub prefix: String,
    pub suffix: String,
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let ext = matches!(vk, VK_HOME | VK_END | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN);
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if ext {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() } },
    }
}

/// Нажать сочетание, только если активно именно окно конфигуратора.
fn chord(host: Win, keys: &[VIRTUAL_KEY]) -> Res<()> {
    if win::foreground() != host {
        return Err("Окно конфигуратора потеряло фокус, операция остановлена".into());
    }
    let mut seq: Vec<INPUT> = keys.iter().map(|k| key(*k, false)).collect();
    seq.extend(keys.iter().rev().map(|k| key(*k, true)));
    let sent = unsafe { SendInput(&seq, size_of::<INPUT>() as i32) };
    if sent as usize != seq.len() {
        return Err("Windows не пропустила нажатия клавиш. Если конфигуратор запущен от имени администратора, запустите так же и помощника".into());
    }
    Ok(())
}

fn wait_modifiers_released() -> Res<()> {
    let end = Instant::now() + Duration::from_secs(3);
    while [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0) {
        if Instant::now() > end {
            return Err("Отпустите Ctrl, Alt и Shift и повторите".into());
        }
        sleep(10);
    }
    Ok(())
}

fn activate(host: Win) -> Res<()> {
    if !host.alive() {
        return Err("Конфигуратор не найден".into());
    }
    wait_modifiers_released()?;
    if win::foreground() != host {
        let _ = unsafe { SetForegroundWindow(host.h()) };
        let end = Instant::now() + Duration::from_millis(800);
        while win::foreground() != host {
            if Instant::now() > end {
                return Err("Не удалось переключиться в конфигуратор. Возможно, в нём открыт диалог".into());
            }
            sleep(10);
        }
        sleep(80);
    }
    Ok(())
}

/// Системная каретка активного окна в экранных координатах (низ каретки).
pub fn caret(host: Win) -> Option<(POINT, i32)> {
    let mut gi = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(host.thread_pid().0, &mut gi) }.ok()?;
    if gi.hwndCaret.is_invalid() {
        return None;
    }
    let mut p = POINT { x: gi.rcCaret.left, y: gi.rcCaret.bottom };
    let _ = unsafe { ClientToScreen(gi.hwndCaret, &mut p) };
    Some((p, gi.rcCaret.bottom - gi.rcCaret.top))
}

enum Saved {
    Text(String),
    Image(arboard::ImageData<'static>),
    Nothing,
}

fn clipboard() -> Res<Clipboard> {
    Clipboard::new().map_err(|e| format!("Буфер обмена недоступен: {e}"))
}

fn save_clipboard() -> Saved {
    let Ok(mut c) = Clipboard::new() else { return Saved::Nothing };
    if let Ok(t) = c.get_text() {
        return Saved::Text(t);
    }
    c.get_image().map_or(Saved::Nothing, Saved::Image)
}

fn set_text(text: &str) -> Res<()> {
    let mut last = String::new();
    for _ in 0..10 {
        match clipboard().and_then(|mut c| c.set().exclude_from_history().text(text).map_err(|e| e.to_string())) {
            Ok(()) => return Ok(()),
            Err(e) => last = e,
        }
        sleep(20);
    }
    Err(format!("Буфер обмена занят: {last}"))
}

fn restore_clipboard(s: Saved) {
    match s {
        Saved::Text(t) => {
            let _ = set_text(&t);
        }
        Saved::Image(i) => {
            if let Ok(mut c) = Clipboard::new() {
                let _ = c.set().exclude_from_history().image(i);
            }
        }
        Saved::Nothing => {}
    }
}

/// Ctrl+C и ожидание, пока буфер действительно изменится.
fn copy(host: Win, wait_ms: u64) -> Res<Option<String>> {
    let before = unsafe { GetClipboardSequenceNumber() };
    chord(host, &[VK_CONTROL, VK_C])?;
    let end = Instant::now() + Duration::from_millis(wait_ms);
    while unsafe { GetClipboardSequenceNumber() } == before {
        if Instant::now() > end {
            return Ok(None);
        }
        sleep(8);
    }
    for _ in 0..15 {
        sleep(15);
        if let Ok(t) = clipboard()?.get_text() {
            return Ok(Some(t.replace("\r\n", "\n")));
        }
    }
    Ok(None)
}

pub fn selection(host: Win) -> Res<Option<String>> {
    let _g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    activate(host)?;
    let saved = save_clipboard();
    let r = copy(host, 400);
    restore_clipboard(saved);
    r.map(|t| t.filter(|t| !t.is_empty()))
}

/// Текст модуля до и после каретки. Каретка возвращается на место.
pub fn context(host: Win) -> Res<Context> {
    let _g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    activate(host)?;
    let saved = save_clipboard();
    let r = (|| {
        // Shift+Home/End выделяет от каретки до края модуля. Стрелка затем
        // снимает выделение на том его конце, где каретка стояла.
        chord(host, &[VK_CONTROL, VK_SHIFT, VK_HOME])?;
        sleep(40);
        let prefix = copy(host, 700)?.unwrap_or_default();
        if !prefix.is_empty() {
            chord(host, &[VK_RIGHT])?;
        }
        sleep(40);
        chord(host, &[VK_CONTROL, VK_SHIFT, VK_END])?;
        sleep(40);
        let suffix = copy(host, 700)?.unwrap_or_default();
        if !suffix.is_empty() {
            chord(host, &[VK_LEFT])?;
        }
        Ok(Context { prefix, suffix })
    })();
    restore_clipboard(saved);
    r
}

/// Вставить текст у каретки (или вместо выделения). Отменяется обычным Ctrl+Z.
pub fn paste(host: Win, text: &str) -> Res<()> {
    let _g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    activate(host)?;
    let saved = save_clipboard();
    set_text(&text.replace("\r\n", "\n").replace('\n', "\r\n"))?;
    let r = chord(host, &[VK_CONTROL, VK_V]);
    sleep(250);
    restore_clipboard(saved);
    r
}
