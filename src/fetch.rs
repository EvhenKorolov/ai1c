//! Загрузка модели: продолжает прерванную, сверяет контрольную сумму, кладёт готовый файл на место.
use crate::engine;
use crate::hw::{self, Model};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Сколько скачано и сколько всего.
    Loading(u64, u64),
    Checking,
    Done,
    Failed(String),
}

/// Папка для новых моделей: рядом с программой, а без прав на неё своя у каждого пользователя.
pub fn folder() -> PathBuf {
    let near = engine::home().join("models");
    if engine::writable(&near) { near } else { crate::update::local().join("models") }
}

pub async fn run(m: &Model, on: impl Fn(Step)) -> Step {
    let r = get(&format!("{}{}", m.url, m.file), m.size, m.sha, &folder().join(m.file), true, &on).await;
    r.map_or_else(Step::Failed, |_| Step::Done)
}

async fn get(url: &str, size: u64, sha: &str, to: &Path, https: bool, on: &impl Fn(Step)) -> Result<(), String> {
    let io = |e: std::io::Error| format!("Файл модели не записан: {e}");
    let net = |e: reqwest::Error| format!("Загрузка прервалась: {}. Нажмите «Скачать» ещё раз, она продолжится с этого места", e.without_url());
    let dir = to.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(io)?;
    let part = to.with_extension("part");
    let mut have = std::fs::metadata(&part).map_or(0, |m| m.len());
    if have > size {
        let _ = std::fs::remove_file(&part);
        have = 0;
    }
    if hw::disk_free(dir) * 1e9 < (size - have) as f64 + 5e8 {
        return Err(format!("На диске мало места: нужно {}", hw::size(size - have + 500_000_000)));
    }
    if have < size {
        let http = reqwest::Client::builder().user_agent(concat!("ai1c/", env!("CARGO_PKG_VERSION"))).https_only(https).connect_timeout(Duration::from_secs(20)).read_timeout(Duration::from_secs(60)).build().map_err(net)?;
        let mut q = http.get(url);
        if have > 0 {
            q = q.header("Range", format!("bytes={have}-"));
        }
        let mut r = q.send().await.map_err(net)?;
        if !r.status().is_success() {
            return Err(format!("Сайт с моделями ответил {}", r.status()));
        }
        let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&part).map_err(io)?;
        if r.status().as_u16() != 206 {
            // Сервер прислал файл с начала.
            have = 0;
        }
        f.set_len(have).map_err(io)?;
        f.seek(SeekFrom::Start(have)).map_err(io)?;
        let mut shown = std::time::Instant::now();
        on(Step::Loading(have, size));
        while let Some(b) = r.chunk().await.map_err(net)? {
            have += b.len() as u64;
            if have > size {
                break;
            }
            f.write_all(&b).map_err(io)?;
            if shown.elapsed().as_millis() > 400 {
                shown = std::time::Instant::now();
                on(Step::Loading(have, size));
            }
        }
    }
    if have != size {
        return Err("Загрузка прервалась. Нажмите «Скачать» ещё раз, она продолжится с этого места".into());
    }
    on(Step::Checking);
    let (file, want) = (part.clone(), sha.to_owned());
    let ok = tokio::task::spawn_blocking(move || {
        let (mut f, mut h, mut b) = (std::fs::File::open(&file)?, Sha256::new(), vec![0; 1 << 20]);
        loop {
            match f.read(&mut b)? {
                0 => return Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>() == want),
                n => h.update(&b[..n]),
            }
        }
    });
    if !ok.await.map_err(|e| e.to_string())?.map_err(io)? {
        let _ = std::fs::remove_file(&part);
        return Err("Файл скачан с ошибкой и удалён: контрольная сумма не совпала. Попробуйте ещё раз".into());
    }
    std::fs::rename(&part, to).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::sync::Mutex;

    /// Маленький сервер: понимает Range и записывает его.
    fn serve(body: Vec<u8>) -> (String, std::sync::Arc<Mutex<Vec<String>>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/m", l.local_addr().unwrap());
        let log = std::sync::Arc::new(Mutex::new(vec![]));
        let seen = log.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut from = 0;
                for h in BufReader::new(s.try_clone().unwrap()).lines().map_while(Result::ok).take_while(|h| !h.is_empty()) {
                    if let Some(r) = h.to_lowercase().strip_prefix("range: bytes=") {
                        from = r.trim_end_matches('-').parse().unwrap();
                        seen.lock().unwrap().push(r.to_owned());
                    }
                }
                let head = if from > 0 { "206 Partial Content" } else { "200 OK" };
                let _ = write!(s, "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len() - from);
                let _ = s.write_all(&body[from..]);
            }
        });
        (url, log)
    }

    #[tokio::test]
    async fn resumes_and_checks_sum() {
        let dir = std::env::temp_dir().join(format!("ai1c-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let body: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let sha: String = Sha256::digest(&body).iter().map(|b| format!("{b:02x}")).collect();
        let (url, log) = serve(body.clone());
        let to = dir.join("m.gguf");
        std::fs::write(dir.join("m.part"), &body[..1000]).unwrap();
        get(&url, body.len() as u64, &sha, &to, false, &|_| ()).await.unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), body);
        assert_eq!(*log.lock().unwrap(), ["1000-"]);
        // Чужой файл не принимаем и не оставляем.
        let bad = dir.join("b.gguf");
        let e = get(&url, body.len() as u64, &"0".repeat(64), &bad, false, &|_| ()).await.unwrap_err();
        assert!(e.contains("сумма") && !bad.exists() && !dir.join("b.part").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
