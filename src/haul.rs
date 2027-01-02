//! Забрать выгрузку конфигурации с сервера. Агент готовит её там (src/unload.rs), а здесь лежит копия
//! описаний и модулей: с ней помощник работает так же, как с обычной папкой выгрузки.
use crate::far::Server;
use crate::keep;
use base64::Engine;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

type Res<T> = Result<T, String>;

#[derive(Clone, Default)]
struct Now {
    /// dump, list, copy, done или bad. Пусто: ничего не идёт.
    stage: &'static str,
    name: String,
    server: String,
    done: usize,
    total: usize,
    why: String,
    cut: bool,
    began: Option<Instant>,
}

static NOW: Mutex<Option<Now>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);
/// Эти файлы пишем последними: по ним помощник замечает, что выгрузка обновилась.
const LAST: [&str; 2] = ["Configuration.xml", "ConfigDumpInfo.xml"];
const STOPPED: &str = "Выгрузка остановлена";

fn now(f: impl FnOnce(&mut Now)) {
    f(NOW.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default());
}

pub fn state() -> Value {
    let n = NOW.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    json!({"stage": n.stage, "name": n.name, "server": n.server, "done": n.done, "total": n.total, "why": n.why, "cut": n.cut, "secs": n.began.map_or(0, |b| b.elapsed().as_secs())})
}

pub fn stop() {
    STOP.store(true, SeqCst);
}

/// Где хранить выгрузку этой базы.
fn home(server: &str, what: &str) -> PathBuf {
    let clean = |s: &str| s.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).take(40).collect::<String>().trim().to_owned();
    let name = what.rsplit(['\\', '/']).find(|p| !p.is_empty()).unwrap_or(what);
    crate::update::local().join("config").join(format!("{} {}-{:08x}", clean(server), clean(name), keep::hash(format!("{server}|{what}").to_lowercase().as_bytes()) as u32))
}

/// Начать выгрузку базы `base` или готовой папки `folder`. `ready` получает папку на этом компьютере.
pub fn start(server: Server, base: String, folder: String, ready: impl FnOnce(PathBuf) + Send + 'static) -> Res<()> {
    let what = if folder.is_empty() { base.clone() } else { folder.clone() };
    {
        let mut n = NOW.lock().unwrap_or_else(|e| e.into_inner());
        if n.as_ref().is_some_and(|n| matches!(n.stage, "dump" | "list" | "copy")) {
            return Err("Одна выгрузка уже идёт. Дождитесь её или остановите".into());
        }
        STOP.store(false, SeqCst);
        *n = Some(Now { stage: if folder.is_empty() { "dump" } else { "list" }, name: what.clone(), server: server.computer.clone(), began: Some(Instant::now()), ..Default::default() });
    }
    std::thread::spawn(move || {
        let to = home(&server.computer, &what);
        match run(&server, &base, &folder, &to) {
            Ok(()) => {
                now(|n| n.stage = "done");
                ready(to);
            }
            Err(e) => now(|n| (n.stage, n.why) = ("bad", e)),
        }
    });
    Ok(())
}

/// Просьба о выгрузке. Обрыв RDP пережидаем: на сервере она идёт дальше.
fn ask(server: &Server, q: Value) -> Res<Value> {
    let began = Instant::now();
    loop {
        if STOP.load(SeqCst) {
            return Err(STOPPED.into());
        }
        match server.desk(q.clone(), Duration::from_secs(60)) {
            Ok(v) => {
                now(|n| n.cut = false);
                return v["fail"].as_str().map_or(Ok(v.clone()), |e| Err(e.to_owned()));
            }
            Err(e) if began.elapsed() > Duration::from_secs(900) => return Err(e),
            Err(_) => now(|n| n.cut = true),
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn unpack(v: &Value) -> Res<Vec<u8>> {
    let bad = || "Сервер прислал выгрузку не целиком. Повторите".to_owned();
    let b = base64::engine::general_purpose::STANDARD.decode(v["data"].as_str().ok_or_else(bad)?).map_err(|_| bad())?;
    let mut out = vec![];
    flate2::read::DeflateDecoder::new(&b[..]).take(200 << 20).read_to_end(&mut out).map_err(|_| bad())?;
    Ok(out)
}

/// Имя с чужого компьютера: только описание или модуль внутри папки выгрузки.
fn good(rel: &str) -> bool {
    (rel.ends_with(".xml") || rel.ends_with(".bsl")) && rel.len() < 1000 && rel.split('/').all(|p| !p.is_empty() && !p.starts_with('.') && !p.ends_with([' ', '.']) && !p.contains(['\\', ':', '"', '*', '?', '<', '>', '|']) && !p.chars().any(char::is_control))
}

fn memo(to: &Path) -> PathBuf {
    to.with_extension("list")
}

/// Что уже лежит здесь: имя и отметка «размер номер».
fn known(to: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(memo(to)).unwrap_or_default().lines().filter_map(|l| l.split_once('\t')).filter(|(r, _)| good(r) && to.join(r).is_file()).map(|(r, m)| (r.to_owned(), m.to_owned())).collect()
}

fn remember(to: &Path, have: &BTreeMap<String, String>) -> Res<()> {
    let rows: String = have.iter().map(|(r, m)| format!("{r}\t{m}\n")).collect();
    std::fs::write(memo(to), rows).map_err(|e| format!("Список выгрузки не записан: {e}"))
}

fn run(server: &Server, base: &str, folder: &str, to: &Path) -> Res<()> {
    // Отказ на старте обычно про саму базу: его показываем сразу.
    let v = server.desk(json!({"op": "cfg.start", "base": base, "folder": folder}), Duration::from_secs(60))?;
    let id = v["id"].as_str().ok_or("Агент на сервере старой версии: выгрузку он не умеет. Скопируйте туда новый ai1c-agent.exe")?.to_owned();
    let r = take(server, &id, to);
    let _ = server.desk(json!({"op": "cfg.stop", "id": id}), Duration::from_secs(10));
    r
}

fn take(server: &Server, id: &str, to: &Path) -> Res<()> {
    loop {
        let v = ask(server, json!({"op": "cfg.state", "id": id}))?;
        if v["stage"] == "ready" {
            break;
        }
        now(|n| (n.stage, n.done) = (if v["stage"] == "dump" { "dump" } else { "list" }, v["done"].as_u64().unwrap_or(0) as usize));
        std::thread::sleep(Duration::from_secs(1));
    }
    let mut there: Vec<(String, String)> = vec![];
    loop {
        let v = ask(server, json!({"op": "cfg.list", "id": id, "from": there.len()}))?;
        let rows = String::from_utf8(unpack(&v)?).map_err(|_| "Список выгрузки повреждён")?;
        there.extend(rows.lines().map(|l| l.split_once('\t').map_or((l.to_owned(), String::new()), |(r, m)| (r.to_owned(), m.to_owned()))));
        if rows.is_empty() || there.len() as u64 >= v["total"].as_u64().unwrap_or(0) {
            break;
        }
    }
    if !there.iter().any(|f| f.0 == "Configuration.xml") {
        return Err("В выгрузке нет Configuration.xml".into());
    }
    std::fs::create_dir_all(to).map_err(|e| format!("Папка выгрузки не создана: {e}"))?;
    let mut have = known(to);
    let mut need: Vec<usize> = (0..there.len()).filter(|i| good(&there[*i].0) && have.get(&there[*i].0) != Some(&there[*i].1)).collect();
    need.sort_by_key(|i| LAST.iter().position(|l| *l == there[*i].0).map_or(0, |p| p + 1));
    now(|n| (n.stage, n.done, n.total) = ("copy", 0, need.len()));
    let got = copy(server, id, to, &there, &need, &mut have);
    // Прерванную передачу потом продолжим с этого места.
    remember(to, &have)?;
    got?;
    let keep: HashSet<&str> = there.iter().map(|f| f.0.as_str()).collect();
    for old in have.keys().filter(|r| !keep.contains(r.as_str())) {
        let _ = std::fs::remove_file(to.join(old));
    }
    have.retain(|r, _| keep.contains(r.as_str()));
    remember(to, &have)
}

fn copy(server: &Server, id: &str, to: &Path, there: &[(String, String)], need: &[usize], have: &mut BTreeMap<String, String>) -> Res<()> {
    let bad = "Сервер прислал выгрузку не целиком. Повторите";
    let mut at = 0;
    while at < need.len() {
        let v = ask(server, json!({"op": "cfg.files", "id": id, "names": &need[at..need.len().min(at + 2000)]}))?;
        let raw = unpack(&v)?;
        let count = v["count"].as_u64().unwrap_or(0) as usize;
        if count == 0 || count > need.len() - at {
            return Err(bad.into());
        }
        let mut b = &raw[..];
        for i in &need[at..at + count] {
            let (size, rest) = b.split_at_checked(4).ok_or(bad)?;
            let (data, rest) = rest.split_at_checked(u32::from_le_bytes(size.try_into().unwrap()) as usize).ok_or(bad)?;
            b = rest;
            let (rel, mark) = &there[*i];
            if *mark != format!("{}\t{:016x}", data.len(), keep::hash(data)) {
                return Err("Выгрузка на сервере изменилась, пока передавалась. Повторите".into());
            }
            let p = to.join(rel);
            have.remove(rel);
            std::fs::create_dir_all(p.parent().unwrap()).and_then(|()| std::fs::write(&p, data)).map_err(|e| format!("Файл выгрузки не записан: {e}"))?;
            have.insert(rel.clone(), mark.clone());
        }
        at += count;
        now(|n| n.done = at);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_inside_its_folder() {
        for bad in ["../a.xml", "a/../b.bsl", "C:/a.xml", "a\\b.xml", "/a.xml", "a//b.xml", "a.exe", ".x/a.xml", "a. /b.xml", "a\n.xml", ""] {
            assert!(!good(bad), "{bad:?}");
        }
        assert!(good("Catalogs/Товары/Ext/ObjectModule.bsl") && good("Configuration.xml"));
        let h = home("СЕРВЕР", "C:\\Базы\\..\\ERP:1");
        assert!(h.file_name().unwrap().to_string_lossy().starts_with("СЕРВЕР ERP_1-"), "{h:?}");
        assert_ne!(home("a", "x"), home("a", "y"));
    }
}
