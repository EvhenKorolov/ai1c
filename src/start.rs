//! Запуск: единственная копия панели, наблюдатель, который открывает
//! помощника вместе с конфигуратором.
pub use crate::bases::*;
use crate::win;
use std::collections::HashSet;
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
