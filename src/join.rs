//! Соединение с сервером: открыть клиент RDP. Пароль вводит сам человек, помощник его не видит.
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Command;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::HSTRING;

fn value(key: &str, name: &str) -> Option<String> {
    let mut b = [0u16; 600];
    let mut n = size_of_val(&b) as u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n)) }.ok().ok()?;
    Some(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
}

fn multi() -> Option<PathBuf> {
    let set = value(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MultiRDP", "InstallLocation").map(|d| PathBuf::from(d.trim_matches('"')));
    let usual = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("MultiRDP"));
    set.into_iter().chain(usual).map(|d| d.join("MultiRDP.exe")).find(|p| p.is_file())
}

/// Адрес, который можно передать клиенту: без пробелов, кавычек и ключей.
fn address(h: &str) -> bool {
    !h.is_empty() && h.len() < 256 && !h.starts_with(['-', '/']) && h.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']'))
}

/// Последние серверы из клиента RDP Windows, свежие первыми.
fn recent() -> Vec<String> {
    (0..10).filter_map(|i| value(r"Software\Microsoft\Terminal Server Client\Default", &format!("MRU{i}"))).filter(|h| address(h)).take(6).collect()
}

/// Чем можно подключиться.
pub fn ways() -> Value {
    json!({"multi": multi().is_some(), "recent": recent()})
}

/// Открыть клиент. Без адреса откроется его обычное окно.
pub fn open(how: &str, host: &str) -> Result<(), String> {
    let mut c = if how == "multi" {
        // Уже запущенный MultiRDP сам выйдет вперёд.
        Command::new(multi().ok_or("MultiRDP на этом компьютере не найден")?)
    } else {
        Command::new(PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\mstsc.exe"))
    };
    if !host.is_empty() {
        if how == "multi" || !address(host) {
            return Err("Неверный адрес сервера".into());
        }
        c.arg(format!("/v:{host}"));
    }
    c.spawn().map(drop).map_err(|e| format!("Клиент RDP не запустился: {e}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn takes_only_addresses() {
        for ok in ["srv", "10.0.0.1:3390", "srv-1.site.local", "[::1]:3389"] {
            assert!(super::address(ok), "{ok}");
        }
        for bad in ["", "/shadow:1", "-x", "a b", "a\"b", "a /admin"] {
            assert!(!super::address(bad), "{bad}");
        }
        assert!(super::open("mstsc", "a /admin").is_err());
    }
}
