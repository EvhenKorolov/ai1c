//! Запуск: список баз и сама 1С, единственная копия панели, наблюдатель, который открывает
//! помощника вместе с конфигуратором.
use crate::{onec, win};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::core::{HSTRING, PCWSTR, w};

/// Имена общие с установщиком: он останавливает наблюдателя перед заменой файлов.
const PANEL: PCWSTR = w!("Local\\ai1c-panel");
const WATCH: PCWSTR = w!("Local\\ai1c-watch");
const STOP: PCWSTR = w!("Local\\ai1c-watch-stop");
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("ai1c");

#[derive(Clone, Debug, PartialEq)]
pub struct Base {
    pub name: String,
    pub connect: String,
}

/// Базы из списка запуска 1С.
pub fn bases() -> Vec<Base> {
    let Some(dir) = std::env::var_os("APPDATA") else { return vec![] };
    std::fs::read(PathBuf::from(dir).join("1C\\1CEStart\\ibases.v8i")).map(|b| parse(&onec::decode(&b))).unwrap_or_default()
}

fn parse(text: &str) -> Vec<Base> {
    let mut out: Vec<Base> = vec![];
    for l in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(n) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.push(Base { name: n.into(), connect: String::new() });
        } else if let (Some(c), Some(b)) = (l.strip_prefix("Connect="), out.last_mut()) {
            b.connect = c.into();
        }
    }
    // У папок списка строки соединения нет.
    out.retain(|b| !b.connect.is_empty());
    out
}

/// Окно запуска 1С: само выбирает нужную базе версию платформы.
fn starter() -> Option<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os).map(|d| PathBuf::from(d).join("1cv8\\common\\1cestart.exe")).find(|p| p.is_file())
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn target(base: &str) -> String {
    // Папка файловой базы, которой нет в списке.
    if Path::new(base).is_absolute() {
        return format!("/F {}", quoted(base));
    }
    // Одно имя не помогает: 1С вместо базы может показать свой список. Строка соединения открывает базу сразу.
    let connect = bases().into_iter().find(|b| b.name == base).map(|b| format!(" /IBConnectionString {}", quoted(&b.connect)));
    format!("/IBName {}{}", quoted(base), connect.unwrap_or_default())
}

/// Открыть базу. `mode`: DESIGNER или ENTERPRISE, `extra`: остальные ключи.
pub fn launch(mode: &str, base: &str, extra: &str) -> Result<(), String> {
    let exe = starter().or_else(|| onec::platform(None)).ok_or("Платформа 1С:Предприятие не найдена. Установите её и попробуйте снова")?;
    std::process::Command::new(exe).raw_arg(format!("{mode} {} {extra}", target(base))).spawn().map(drop).map_err(|e| format!("1С не запустилась: {e}"))
}

/// Обычное окно запуска 1С со списком баз.
pub fn launcher() -> Result<(), String> {
    let exe = starter().or_else(|| onec::platform(None)).ok_or("Платформа 1С:Предприятие не найдена. Установите её и попробуйте снова")?;
    std::process::Command::new(exe).spawn().map(drop).map_err(|e| format!("1С не запустилась: {e}"))
}

pub fn list() -> Value {
    bases().iter().map(|b| json!([b.name, place(&b.connect)])).collect()
}

/// Где лежит база, словами для списка.
fn place(connect: &str) -> String {
    let get = |k: &str| connect.split(';').find_map(|p| p.trim().strip_prefix(k)).map(|v| v.trim_matches('"').to_owned());
    get("File=").or_else(|| Some(format!("{}, {}", get("Srvr=")?, get("Ref=")?))).or_else(|| get("ws=")).unwrap_or_default()
}

pub struct Lock(HANDLE);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn only(name: PCWSTR) -> Option<Lock> {
    unsafe {
        let h = CreateMutexW(None, false, name).ok()?;
        let taken = GetLastError() == ERROR_ALREADY_EXISTS;
        let lock = Lock(h);
        (!taken).then_some(lock)
    }
}

fn exists(name: PCWSTR) -> bool {
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, name) }.map(|h| drop(Lock(h))).is_ok()
}

/// Место единственной панели. None: она уже открыта, и мы показали её.
pub fn panel() -> Option<Lock> {
    // Прошлая копия могла ещё закрываться после обновления.
    for _ in 0..10 {
        if let Some(l) = only(PANEL) {
            return Some(l);
        }
        if let Some(w) = win::panel_window(crate::app::TITLE) {
            win::bring(w);
            return None;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    None
}

/// Ждать конфигуратор и открывать помощника. Работает без окна, пока не попросят остановиться.
pub fn watch() {
    let Some(_me) = only(WATCH) else { return };
    let Ok(stop) = (unsafe { CreateEventW(None, true, false, STOP) }) else { return };
    let mut seen: HashSet<u32> = HashSet::new();
    loop {
        let now: HashSet<u32> = win::find_configurators().iter().map(|w| w.thread_pid().1).collect();
        // Закрытого человеком помощника для того же конфигуратора больше не открываем.
        let fresh = now.iter().any(|p| !seen.contains(p));
        seen = now;
        if fresh
            && !exists(PANEL)
            && crate::config::Config::load().0.auto
            && let Ok(exe) = std::env::current_exe()
        {
            let _ = std::process::Command::new(exe).spawn();
        }
        if unsafe { WaitForSingleObject(stop, 2000) } != WAIT_TIMEOUT {
            let _ = unsafe { CloseHandle(stop) };
            return;
        }
    }
}

fn stop_watch() {
    unsafe {
        if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, STOP) {
            let _ = SetEvent(h);
            let _ = CloseHandle(h);
        }
    }
}

fn start_watch() {
    if !exists(WATCH)
        && let Ok(exe) = std::env::current_exe()
    {
        let _ = std::process::Command::new(exe).arg("--watch").spawn();
    }
}

fn line() -> Option<String> {
    Some(format!("\"{}\" --watch", std::env::current_exe().ok()?.display()))
}

fn has(root: HKEY) -> bool {
    unsafe { RegGetValueW(root, RUN, NAME, RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

/// Стоит ли наблюдатель в автозапуске Windows.
pub fn registered() -> bool {
    has(HKEY_CURRENT_USER) || has(HKEY_LOCAL_MACHINE)
}

/// Включить или выключить запуск вместе с конфигуратором.
pub fn set_auto(on: bool) -> Result<(), String> {
    if !on {
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) };
        stop_watch();
        return Ok(());
    }
    if !registered() {
        let v = HSTRING::from(line().ok_or("Не найден путь к программе")?);
        let size = (v.len() as u32 + 1) * 2;
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(v.as_ptr() as *const _), size) }.ok().map_err(|e| format!("Автозапуск не записан: {e}"))?;
    }
    start_watch();
    Ok(())
}

/// Наблюдатель мог закрыться при обновлении.
pub fn keep(auto: bool) {
    if auto && registered() {
        start_watch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_base_list() {
        let t = "\u{feff}[Торговля]\r\nConnect=File=\"C:\\Базы\\УТ\";\r\nID=1\r\n[Папка]\r\nFolder=/\r\n[ЕРП]\r\nConnect=Srvr=\"app1\";Ref=\"erp\";\r\n";
        let b = parse(t);
        assert_eq!(b.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Торговля", "ЕРП"]);
        assert_eq!((place(&b[0].connect), place(&b[1].connect)), ("C:\\Базы\\УТ".into(), "app1, erp".into()));
        assert_eq!(target("База \"А\""), "/IBName \"База \"\"А\"\"\"");
        assert_eq!(target("C:\\Базы\\УТ"), "/F \"C:\\Базы\\УТ\"");
    }
}
