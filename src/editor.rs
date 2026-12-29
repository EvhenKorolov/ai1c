//! Обмен с редактором модулей. У конфигуратора нет API расширений, поэтому
//! текст берётся его же командами: выделить, копировать, вставить.
use crate::patch;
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
        // Окно уже активно, но фокус в редактор модуля возвращается чуть позже.
        sleep(150);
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
    // Буфер могут держать журнал буфера обмена и другие программы.
    for _ in 0..60 {
        sleep(15);
        if let Ok(t) = clipboard().and_then(|mut c| c.get_text().map_err(|e| e.to_string())) {
            return Ok(Some(t.replace("\r\n", "\n")));
        }
    }
    Err("Не удалось прочитать буфер обмена: его занимает другая программа. Повторите".into())
}

/// С какой стороны выделения стоит каретка.
#[derive(Clone, Copy, PartialEq)]
enum Edge {
    Start,
    End,
    Unknown,
}

/// Скопировать выделение. Без выделения конфигуратор копирует текущую строку целиком. Чтобы не принять её
/// за выделенную, сдвигаем границу на один знак, смотрим, как изменилась копия, и возвращаем обратно.
fn copy_selected(host: Win, wait: u64, edge: Edge) -> Res<Option<String>> {
    let Some(t) = copy(host, wait)? else { return Ok(None) };
    if t.trim_end_matches('\n').contains('\n') {
        return Ok(Some(t));
    }
    let (there, back) = if edge == Edge::End { (VK_LEFT, VK_RIGHT) } else { (VK_RIGHT, VK_LEFT) };
    chord(host, &[VK_SHIFT, there])?;
    sleep(30);
    let moved = copy(host, wait)?.unwrap_or_default();
    chord(host, &[VK_SHIFT, back])?;
    sleep(30);
    Ok(really_selected(&t, &moved, edge).then_some(t))
}

fn really_selected(t: &str, moved: &str, edge: Edge) -> bool {
    let mut c = t.chars();
    if edge == Edge::End {
        c.next_back();
    } else {
        c.next();
    }
    let shorter = c.as_str();
    // Один выделенный знак после сдвига исчезает, и копируется строка, где он стоял.
    let gone = shorter.is_empty() && t != "\n" && moved.contains(t) && moved != t;
    (moved == shorter && !shorter.is_empty()) || gone || (edge == Edge::Unknown && moved.len() > t.len() && moved.starts_with(t))
}

pub fn selection(host: Win) -> Res<Option<String>> {
    let _g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    activate(host)?;
    let saved = save_clipboard();
    let r = copy_selected(host, 400, Edge::Unknown);
    restore_clipboard(saved);
    r.map(|t| t.filter(|t| !t.is_empty()))
}

/// Текст модуля до и после каретки. Каретка возвращается на место.
pub fn context(host: Win) -> Res<Context> {
    context_in(host, 700)
}

/// `wait`: сколько ждать копирования. Каретка на краю модуля ничего не копирует, и ждать приходится всё это время.
fn context_in(host: Win, wait: u64) -> Res<Context> {
    let _g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    activate(host)?;
    let saved = save_clipboard();
    let r = (|| {
        // Shift+Home/End выделяет от каретки до края модуля. Стрелка затем
        // снимает выделение на том его конце, где каретка стояла.
        chord(host, &[VK_CONTROL, VK_SHIFT, VK_HOME])?;
        sleep(40);
        let prefix = copy_selected(host, wait, Edge::Start)?.unwrap_or_default();
        if !prefix.is_empty() {
            chord(host, &[VK_RIGHT])?;
        }
        sleep(40);
        chord(host, &[VK_CONTROL, VK_SHIFT, VK_END])?;
        sleep(40);
        let suffix = copy_selected(host, wait, Edge::End)?.unwrap_or_default();
        if !suffix.is_empty() {
            chord(host, &[VK_LEFT])?;
        }
        Ok(Context { prefix, suffix })
    })();
    restore_clipboard(saved);
    r
}

/// Что правим: выделение, метод под кареткой или весь модуль. Второе значение: как назвать.
pub fn auto(host: Win) -> Res<Option<(String, String)>> {
    if let Some(t) = selection(host)?.filter(|t| !t.trim().is_empty()) {
        return Ok(Some((t, "выделение".into())));
    }
    let c = context(host)?;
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

/// Какие строки заменить, чтобы из одного текста получился другой: [с, по) и новые строки.
/// Обе стороны непустые: пустое выделение и пустую вставку редактор понимает по-своему.
fn span(old: &[&str], new: &[&str]) -> Option<(usize, usize, usize)> {
    let mut a = old.iter().zip(new).take_while(|(x, y)| x == y).count();
    if a == old.len() && a == new.len() {
        return None;
    }
    let mut z = old[a..].iter().rev().zip(new[a..].iter().rev()).take_while(|(x, y)| x == y).count();
    if (old.len() - z == a || new.len() - z == a) && (a > 0 || z > 0) {
        if a > 0 { a -= 1 } else { z -= 1 }
    }
    Some((a, old.len() - z, new.len() - z))
}

fn repeat(host: Win, keys: &[VIRTUAL_KEY], n: usize) -> Res<()> {
    for i in 0..n {
        chord(host, keys)?;
        // Очередь ввода не должна переполниться.
        if i % 100 == 99 {
            sleep(30);
        }
    }
    Ok(())
}

/// Изменить модуль: `f` получает его текст и возвращает новый. Заменяются только отличающиеся строки,
/// всё вместе отменяется одним Ctrl+Z. Перед вставкой проверяем, что выделено именно то, что нужно.
pub fn rewrite(host: Win, f: impl Fn(&str) -> Res<String>) -> Res<()> {
    /// Дальше идти стрелками долго, проще заменить модуль целиком.
    const FAR: usize = 1500;
    let read = |wait| {
        let c = context_in(host, wait)?;
        let line = c.prefix.matches('\n').count();
        let old = c.prefix + &c.suffix;
        let new = f(&old);
        #[cfg(debug_assertions)]
        if new.is_err() {
            eprintln!("не нашли место: каретка {line}, прочитано {old:?}");
        }
        Ok((line, new?, old))
    };
    // Конфигуратор мог не успеть скопировать: прежде чем отказать, читаем ещё раз и ждём дольше.
    let (line, new, old) = read(700).or_else(|_: String| read(2000))?;
    let (a, b): (Vec<&str>, Vec<&str>) = (old.split('\n').collect(), new.split('\n').collect());
    let Some((from, to, end)) = span(&a, &b) else { return Ok(()) };
    let _g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    activate(host)?;
    let saved = save_clipboard();
    let r = (|| {
        let mut text = b[from..end].join("\n");
        let mut ready = false;
        if from.abs_diff(line) + (to - from) < FAR {
            chord(host, &[VK_HOME])?;
            repeat(host, &[if from > line { VK_DOWN } else { VK_UP }], from.abs_diff(line))?;
            chord(host, &[VK_HOME])?;
            repeat(host, &[VK_SHIFT, VK_DOWN], to - from - 1)?;
            chord(host, &[VK_SHIFT, VK_END])?;
            sleep(60);
            let want = a[from..to].join("\n");
            ready = copy(host, 700)?.is_some_and(|t| t == want);
        }
        if !ready {
            // Свёрнутые процедуры сбивают счёт строк: берём весь модуль.
            chord(host, &[VK_CONTROL, VK_HOME])?;
            chord(host, &[VK_CONTROL, VK_SHIFT, VK_END])?;
            sleep(80);
            if copy(host, 1500)?.as_deref() != Some(old.as_str()) {
                let _ = chord(host, &[VK_LEFT]);
                return Err("Не удалось точно выделить код в модуле, он не изменён. Скопируйте новый текст вручную".into());
            }
            text = new.clone();
        }
        set_text(&text.replace('\n', "\r\n"))?;
        chord(host, &[VK_CONTROL, VK_V])?;
        sleep(250);
        Ok(())
    })();
    restore_clipboard(saved);
    r
}

/// Открыть файл в конфигураторе: Ctrl+O, путь, Enter.
pub fn open_file(host: Win, path: &std::path::Path) -> Res<()> {
    let _g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    activate(host)?;
    let saved = save_clipboard();
    let r = (|| {
        chord(host, &[VK_CONTROL, VK_O])?;
        let end = Instant::now() + Duration::from_secs(5);
        // Диалог выбора файла принадлежит тому же процессу.
        let dialog = loop {
            let w = win::foreground();
            if w != host && w.thread_pid().1 == host.thread_pid().1 && w.class() == "#32770" {
                break w;
            }
            if Instant::now() > end {
                return Err("Конфигуратор не показал выбор файла. Откройте файл сами через Файл, Открыть".into());
            }
            sleep(30);
        };
        sleep(300);
        set_text(&path.to_string_lossy())?;
        // Курсор уже стоит в поле имени файла.
        chord(dialog, &[VK_CONTROL, VK_A])?;
        chord(dialog, &[VK_CONTROL, VK_V])?;
        sleep(250);
        chord(dialog, &[VK_RETURN])
    })();
    sleep(100);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn line_copied_without_selection() {
        let line = "\tСтрока.Количество = 2;\n";
        // Каретка в строке: после сдвига выделен один знак.
        assert!(!really_selected(line, ".", Edge::Unknown));
        assert!(!really_selected(line, "\t", Edge::Start));
        assert!(!really_selected("КонецЕсли;\n", ";", Edge::End));
        assert!(!really_selected("\n", "\n", Edge::End));
        // Настоящее выделение растёт или сжимается на знак.
        assert!(really_selected(line, &format!("{line}К"), Edge::Unknown));
        assert!(really_selected(line, &line[1..], Edge::Unknown));
        assert!(really_selected(line, &line[1..], Edge::Start));
        assert!(really_selected("КонецЕсли;\n", "КонецЕсли;", Edge::End));
        assert!(really_selected("А", "АБ", Edge::Unknown));
        assert!(really_selected("А", "А = 1;\n", Edge::Start));
    }
    #[test]
    fn replaces_only_changed_lines() {
        let put = |old: &str, new: &str| {
            let (a, b): (Vec<&str>, Vec<&str>) = (old.split('\n').collect(), new.split('\n').collect());
            let (from, to, end) = span(&a, &b).unwrap();
            assert!(from < to && from < end, "{old:?} {new:?}");
            [&a[..from], &b[from..end], &a[to..]].concat().join("\n")
        };
        for (x, y) in [("а\nб\nв", "а\nг\nв"), ("а\nв", "а\nб\nв"), ("а\nб\nв", "а\nв"), ("а\nа\nа", "а\nа"), ("а", "б\nа"), ("б\nа", "а"), ("", "а\nб")] {
            assert_eq!(put(x, y), y);
        }
        assert!(span(&["а"], &["а"]).is_none());
    }
}
