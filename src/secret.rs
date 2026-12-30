//! Ключ доступа к серверу модели. Шифрует его Windows: прочитать файл может только этот пользователь на этом компьютере.
//! В настройки, журнал и файл переноса ключ не попадает.
use serde_json::{Value, json};
use std::path::PathBuf;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

fn path() -> PathBuf {
    crate::config::Config::path().with_file_name("server.key")
}

fn crypt(data: &[u8], lock: bool) -> Option<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut to = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if lock { CryptProtectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to) } else { CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to) }.ok()?;
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(to.pbData as *mut _)));
        Some(out)
    }
}

fn seal(origin: &str, key: &str) -> Option<String> {
    let hex: String = crypt(key.as_bytes(), true)?.iter().map(|b| format!("{b:02x}")).collect();
    Some(json!({"origin": origin, "key": hex}).to_string())
}

/// Ключ отдаётся только серверу, для которого его ввели.
fn unseal(text: &str, origin: &str) -> Option<String> {
    let v: Value = serde_json::from_str(text).ok()?;
    let hex = v["key"].as_str().filter(|_| !origin.is_empty() && v["origin"] == origin)?;
    let data: Vec<u8> = hex.as_bytes().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect::<Option<_>>()?;
    String::from_utf8(crypt(&data, false)?).ok()
}

pub fn read(origin: &str) -> Option<String> {
    unseal(&std::fs::read_to_string(path()).ok()?, origin)
}

/// Записать ключ, пустой удаляет прежний.
pub fn write(origin: &str, key: &str) -> Result<(), String> {
    let p = path();
    if key.is_empty() {
        return match std::fs::remove_file(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Прежний ключ не удалён: {e}")),
            _ => Ok(()),
        };
    }
    let text = seal(origin, key).ok_or("Windows не смогла зашифровать ключ")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, text).map_err(|e| format!("Ключ не записан: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_key_for_its_server() {
        let text = seal("https://a.example", "тест-ключ").unwrap();
        assert!(!text.contains("тест-ключ"));
        assert_eq!(unseal(&text, "https://a.example").as_deref(), Some("тест-ключ"));
        assert_eq!(unseal(&text, "https://b.example"), None);
        assert_eq!(unseal(&text, ""), None);
    }
}
