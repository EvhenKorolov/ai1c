//! Обновление с GitHub. Программа сама находит новый релиз, скачивает установщик
//! и сверяет его контрольную сумму. Ставится он по кнопке или при закрытии панели.
//! О пользователе в запросах ничего нет, только номер версии программы.
use crate::engine::home;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/EvhenKorolov/ai1c/releases/latest";
/// Файл берём только отсюда, что бы ни стояло в ответе.
const FILES: &str = "https://github.com/EvhenKorolov/ai1c/releases/download/";
pub const PAGE: &str = "https://github.com/EvhenKorolov/ai1c/releases";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Как часто проверять, пока программа открыта.
pub const EVERY: Duration = Duration::from_secs(12 * 3600);
const MAX: u64 = 1_000_000_000;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum State {
    #[default]
    Idle,
    Checking,
    Loading(String, u8),
    Ready(Setup),
    /// Новее ничего нет.
    Latest,
    Failed(String),
}

/// Скачанный и проверенный установщик.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub version: String,
    path: PathBuf,
    sha: String,
}

#[derive(Debug, PartialEq)]
struct Release {
    version: String,
    url: String,
    size: u64,
    sha: String,
}

/// Обновлять можно только то, что поставил установщик.
pub fn installed() -> bool {
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CAN.get_or_init(|| home().join("unins000.exe").is_file() && crate::engine::writable(&home()))
}

/// Установлен для всех пользователей: обновить может только администратор.
pub fn shared() -> bool {
    home().join("unins000.exe").is_file()
}

fn number(v: &str) -> Option<[u32; 3]> {
    let mut n = v.trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let r = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(r)
}

/// Новый релиз из ответа GitHub, если он новее `current`.
fn parse(v: &Value, current: &str) -> Result<Option<Release>, String> {
    let tag = v["tag_name"].as_str().unwrap_or("");
    let (new, old) = (number(tag).ok_or("в релизе непонятный номер версии")?, number(current).ok_or("непонятный номер этой версии")?);
    if new <= old || v["draft"] == true || v["prerelease"] == true {
        return Ok(None);
    }
    let version = new.map(|n| n.to_string()).join(".");
    let name = format!("ai1c-setup-{version}.exe");
    let asset = v["assets"].as_array().into_iter().flatten().find(|a| a["name"] == name.as_str()).ok_or("в релизе нет установщика")?;
    let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with(FILES)).ok_or("неожиданный адрес установщика")?;
    let sha = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("в релизе нет контрольной суммы")?;
    let size = asset["size"].as_u64().filter(|s| *s > 0 && *s < MAX).ok_or("неожиданный размер установщика")?;
    Ok(Some(Release { version, url: url.into(), size, sha: sha.to_lowercase() }))
}

fn hex(d: impl AsRef<[u8]>) -> String {
    d.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn hash(p: &Path) -> std::io::Result<String> {
    let (mut f, mut h, mut b) = (std::fs::File::open(p)?, Sha256::new(), vec![0; 1 << 20]);
    loop {
        match f.read(&mut b)? {
            0 => return Ok(hex(h.finalize())),
            n => h.update(&b[..n]),
        }
    }
}

/// Рабочая папка программы: всё в ней можно удалить без потерь.
pub fn local() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("ai1c")
}

fn folder() -> PathBuf {
    local().join("update")
}

/// Проверить релиз и скачать установщик, если он новее `current`.
pub async fn run(current: &str, dir: Option<PathBuf>, progress: impl Fn(State)) -> State {
    progress(State::Checking);
    match find(current, dir.unwrap_or_else(folder), progress).await {
        Ok(Some(s)) => State::Ready(s),
        Ok(None) => State::Latest,
        Err(e) => State::Failed(e),
    }
}

async fn find(current: &str, dir: PathBuf, progress: impl Fn(State)) -> Result<Option<Setup>, String> {
    let net = |e: reqwest::Error| format!("нет связи с GitHub: {}", e.without_url());
    let http = reqwest::Client::builder().user_agent(concat!("ai1c/", env!("CARGO_PKG_VERSION"))).https_only(true).connect_timeout(Duration::from_secs(20)).read_timeout(Duration::from_secs(60)).build().map_err(net)?;
    let r = http.get(LATEST).header("Accept", "application/vnd.github+json").send().await.map_err(net)?;
    if !r.status().is_success() {
        return Err(format!("GitHub ответил {}", r.status()));
    }
    let v: Value = serde_json::from_slice(&r.bytes().await.map_err(net)?).map_err(|e| e.to_string())?;
    let Some(rel) = parse(&v, current)? else {
        // Установщик прошлого обновления больше не нужен.
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(None);
    };
    let path = dir.join(format!("ai1c-setup-{}.exe", rel.version));
    let done = Setup { version: rel.version.clone(), path: path.clone(), sha: rel.sha.clone() };
    if hash(&path).is_ok_and(|h| h == rel.sha) {
        return Ok(Some(done));
    }
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let part = path.with_extension("part");
    let mut f = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut r = http.get(&rel.url).send().await.map_err(net)?;
    if !r.status().is_success() {
        return Err(format!("GitHub ответил {}", r.status()));
    }
    let (mut h, mut got, mut shown) = (Sha256::new(), 0u64, 101);
    while let Some(b) = r.chunk().await.map_err(net)? {
        got += b.len() as u64;
        if got > rel.size {
            break;
        }
        h.update(&b);
        f.write_all(&b).map_err(|e| format!("не записать обновление: {e}"))?;
        let percent = (got * 100 / rel.size) as u8;
        if percent != shown {
            shown = percent;
            progress(State::Loading(rel.version.clone(), percent));
        }
    }
    drop(f);
    if got != rel.size || hex(h.finalize()) != rel.sha {
        let _ = std::fs::remove_file(&part);
        return Err("контрольная сумма скачанного файла не совпала, он удалён".into());
    }
    std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
    Ok(Some(done))
}

impl Setup {
    /// Запустить установку без вопросов. Модели при обновлении не скачиваются.
    pub fn install(&self, restart: bool) -> Result<(), String> {
        // Файл мог измениться, пока ждал: сверяем ещё раз прямо перед запуском.
        if !hash(&self.path).is_ok_and(|h| h == self.sha) {
            let _ = std::fs::remove_file(&self.path);
            return Err("Файл обновления повреждён и удалён, он скачается заново".into());
        }
        let mut c = std::process::Command::new(&self.path);
        c.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE=1"]);
        c.arg(format!("/DIR={}", home().display()));
        if restart {
            c.arg("/RELAUNCH=1");
        }
        c.spawn().map(drop).map_err(|e| format!("Установщик не запустился: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str, name: &str, url: &str, digest: &str) -> Value {
        json!({"tag_name": tag, "assets": [{"name": "readme.txt"}, {"name": name, "browser_download_url": url, "digest": digest, "size": 10}]})
    }
    #[test]
    fn versions() {
        assert!(number("v0.10.0") > number("0.9.9"));
        assert!(number("0.4").is_none() && number("0.4.0-beta").is_none() && number("1.2.3.4").is_none());
    }
    #[test]
    fn accepts_only_own_newer_release() {
        let (sha, url) = (format!("sha256:{}", "aB".repeat(32)), format!("{FILES}v0.5.0/ai1c-setup-0.5.0.exe"));
        let good = release("v0.5.0", "ai1c-setup-0.5.0.exe", &url, &sha);
        let r = parse(&good, "0.4.0").unwrap().unwrap();
        assert_eq!((r.version.as_str(), r.sha.as_str()), ("0.5.0", "ab".repeat(32).as_str()));
        assert_eq!(parse(&good, "0.5.0"), Ok(None));
        assert_eq!(parse(&good, "0.6.0"), Ok(None));
        assert!(parse(&release("v0.5.0", "ai1c-setup-0.5.0.exe", "https://example.com/ai1c-setup-0.5.0.exe", &sha), "0.4.0").is_err());
        assert!(parse(&release("v0.5.0", "ai1c-setup-0.5.0.exe", &url, ""), "0.4.0").is_err());
        assert!(parse(&release("v0.5.0", "other.exe", &url, &sha), "0.4.0").is_err());
    }
    #[test]
    fn refuses_changed_file() {
        let p = std::env::temp_dir().join(format!("ai1c-test-{}.exe", std::process::id()));
        std::fs::write(&p, "подмена").unwrap();
        assert!(Setup { version: "9.9.9".into(), path: p.clone(), sha: "00".repeat(32) }.install(false).is_err());
        assert!(!p.exists());
    }
    /// Настоящий релиз с GitHub, около 175 МБ: AI1C_OUT=папка, запуск с --ignored --nocapture.
    #[tokio::test]
    #[ignore]
    async fn real_update_download() {
        let dir = PathBuf::from(std::env::var("AI1C_OUT").unwrap()).join("update");
        assert_eq!(run("99.0.0", Some(dir.clone()), |_| ()).await, State::Latest);
        let t = std::time::Instant::now();
        let r = run("0.0.1", Some(dir.clone()), |s| if let State::Loading(v, p) = s && p % 25 == 0 { println!("{v} {p}%") }).await;
        println!("{:.1?} {r:?}", t.elapsed());
        assert!(matches!(r, State::Ready(_)));
        // Второй раз файл уже на месте.
        let t = std::time::Instant::now();
        assert!(matches!(run("0.0.1", Some(dir), |_| ()).await, State::Ready(_)));
        println!("повторно {:.1?}", t.elapsed());
    }
}
