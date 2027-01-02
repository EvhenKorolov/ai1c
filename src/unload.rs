//! Выгрузка конфигурации на сервере: платформа раскладывает её в папку агента, а помощник забирает
//! описания и модули по частям. Повторная выгрузка передаёт только то, что изменилось.
//! Вместо этого человек может указать папку, куда выгрузил конфигурацию сам.
use crate::{bases, dbgs, keep, onec, win};
use base64::Engine;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

type Res<T> = Result<T, String>;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;
/// Больше этого описания не бывают полезны: там картинки и макеты.
const BIG: u64 = 20 << 20;
/// Сколько текста класть в один ответ.
const PART: usize = 4 << 20;
/// Строк списка в одном ответе.
const ROWS: usize = 15_000;
/// Помощник пропал: список держать незачем.
const IDLE: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug, PartialEq)]
struct File {
    rel: String,
    size: u64,
    when: u128,
    hash: u64,
}

struct Job {
    dir: PathBuf,
    /// Прежние номера файлов: неизменённый заново не читаем.
    memo: PathBuf,
    at: Mutex<Instant>,
    began: Instant,
    stop: AtomicBool,
    done: AtomicUsize,
    /// Чем занят: dump, list, ready или bad.
    stage: Mutex<(&'static str, String)>,
    files: Mutex<Arc<Vec<File>>>,
}

static JOBS: LazyLock<Mutex<HashMap<String, Arc<Job>>>> = LazyLock::new(Default::default);

/// Просьбы о выгрузке. `home`: папка агента, `allowed`: выбрал ли человек эту папку сам.
pub fn answer(op: &str, q: &Value, home: &Path, allowed: impl Fn(&Path) -> bool) -> Option<Res<Value>> {
    let text = |k: &str| q[k].as_str().unwrap_or("");
    if op == "cfg.start" {
        return Some(begin(text("base"), text("folder"), home, allowed));
    }
    let job = JOBS.lock().unwrap().get(text("id")).cloned();
    let Some(j) = job else { return Some(Ok(json!({"fail": "Агент на сервере перезапустили. Начните выгрузку ещё раз"}))) };
    *j.at.lock().unwrap() = Instant::now();
    Some(Ok(match op {
        "cfg.state" => {
            let (stage, why) = j.stage.lock().unwrap().clone();
            if stage == "bad" { json!({"fail": why}) } else { json!({"stage": stage, "done": j.done.load(SeqCst), "total": j.files.lock().unwrap().len(), "secs": j.began.elapsed().as_secs()}) }
        }
        "cfg.list" => {
            let files = j.files.lock().unwrap().clone();
            let from = (q["from"].as_u64().unwrap_or(0) as usize).min(files.len());
            let part = &files[from..files.len().min(from + ROWS)];
            let rows: String = part.iter().map(|f| format!("{}\t{}\t{:016x}\n", f.rel, f.size, f.hash)).collect();
            json!({"data": pack(rows.as_bytes()), "next": from + part.len(), "total": files.len()})
        }
        "cfg.files" => match give(&j, q["names"].as_array().map_or(&[], |v| v)) {
            Ok(v) => v,
            Err(e) => json!({"fail": e}),
        },
        "cfg.stop" => {
            j.stop.store(true, SeqCst);
            JOBS.lock().unwrap().remove(text("id"));
            Value::Null
        }
        _ => return None,
    }))
}

/// Агент закрывают: выгрузка, которая идёт, останавливается.
pub fn quit() {
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).values().for_each(|j| j.stop.store(true, SeqCst));
}

fn pack(b: &[u8]) -> String {
    let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
    B64.encode(e.write_all(b).and_then(|()| e.finish()).expect("сжатие в память"))
}

fn begin(base: &str, folder: &str, home: &Path, allowed: impl Fn(&Path) -> bool) -> Res<Value> {
    let all = home.join("config");
    let run = if folder.is_empty() {
        let host = win::find_configurators().into_iter().next().and_then(win::exe);
        Some((bases::platform(base, host).ok_or("На сервере не найдена платформа 1С:Предприятие")?, base.to_owned()))
    } else {
        None
    };
    let (dir, key) = match &run {
        Some(_) => {
            let key = format!("{:016x}", keep::hash(bases::key(base).as_bytes()));
            (all.join(&key), key)
        }
        None => {
            let d = PathBuf::from(folder);
            if !allowed(&d) {
                return Err("Выберите эту папку на сервере ещё раз".into());
            }
            if !d.join("Configuration.xml").is_file() {
                return Err("В этой папке нет Configuration.xml. Выберите папку, в которую Конфигуратор выгрузил конфигурацию".into());
            }
            (d, format!("{:016x}", keep::hash(folder.to_lowercase().as_bytes())))
        }
    };
    std::fs::create_dir_all(&all).map_err(|e| format!("Папка агента недоступна: {e}"))?;
    let job = Arc::new(Job { memo: all.join(format!("{key}.txt")), dir: dir.clone(), at: Mutex::new(Instant::now()), began: Instant::now(), stop: AtomicBool::new(false), done: AtomicUsize::new(0), stage: Mutex::new((if run.is_some() { "dump" } else { "list" }, String::new())), files: Default::default() });
    let id = onec::uuid();
    {
        let mut jobs = JOBS.lock().unwrap();
        // Две выгрузки в одну папку испортили бы друг друга.
        if jobs.values().any(|j| j.dir == dir && !j.stop.load(SeqCst) && matches!(j.stage.lock().unwrap().0, "dump" | "list")) {
            return Err("Эта конфигурация уже выгружается".into());
        }
        jobs.retain(|_, j| j.dir != dir);
        jobs.insert(id.clone(), job.clone());
    }
    let mine = id.clone();
    std::thread::spawn(move || {
        let r = run.map_or(Ok(()), |(exe, base)| dump(&job, &exe, &base)).and_then(|()| {
            job.stage.lock().unwrap().0 = "list";
            let files = list(&job)?;
            *job.files.lock().unwrap() = Arc::new(files);
            Ok(())
        });
        *job.stage.lock().unwrap() = match r {
            Ok(()) => ("ready", String::new()),
            Err(e) => ("bad", e),
        };
        while !job.stop.load(SeqCst) && job.at.lock().unwrap().elapsed() < IDLE {
            std::thread::sleep(Duration::from_secs(5));
        }
        JOBS.lock().unwrap().remove(&mine);
    });
    Ok(json!({"id": id, "version": env!("CARGO_PKG_VERSION")}))
}

const STOPPED: &str = "Выгрузка остановлена";

fn dump(j: &Job, exe: &Path, base: &str) -> Res<()> {
    let info = j.dir.join("ConfigDumpInfo.xml");
    let fresh = || {
        // Папка наша, в ней только прошлая выгрузка.
        let _ = std::fs::remove_dir_all(&j.dir);
        std::fs::create_dir_all(&j.dir).map_err(|e| format!("Папка для выгрузки не создана: {e}"))?;
        designer(j, exe, base, "")
    };
    if !info.is_file() {
        return fresh();
    }
    match designer(j, exe, base, " -update -force") {
        // Прошлая выгрузка могла быть другой версии: тогда выгружаем целиком.
        Err(e) if e.contains(info.file_name().unwrap().to_str().unwrap()) => fresh(),
        r => r,
    }
}

fn designer(j: &Job, exe: &Path, base: &str, more: &str) -> Res<()> {
    let log = j.memo.with_extension("log");
    let _ = std::fs::remove_file(&log);
    // Окно входа остаётся: пароль человек вводит в самой 1С.
    let mut child = bases::designer(exe, base, &format!("/DisableStartupMessages /DumpConfigToFiles \"{}\"{more} /Out \"{}\"", j.dir.display(), log.display()))?;
    let guard = dbgs::Job::new();
    if let Some(g) = &guard {
        g.add(&child);
    }
    let code = loop {
        if let Some(c) = child.try_wait().map_err(|e| e.to_string())? {
            break c;
        }
        if j.stop.load(SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(STOPPED.into());
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let text = onec::decode(&std::fs::read(&log).unwrap_or_default());
    let _ = std::fs::remove_file(&log);
    if code.success() && j.dir.join("Configuration.xml").is_file() {
        return Ok(());
    }
    let mut lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines.dedup();
    let why = lines.iter().take(6).copied().collect::<Vec<_>>().join(" ");
    let low = why.to_lowercase();
    Err(if low.contains("блокировк") || low.contains("уже открыт") {
        "База открыта в Конфигураторе, а 1С выгружает конфигурацию только при закрытом. Закройте его и повторите или выгрузите её сами в Конфигураторе («Конфигурация», «Выгрузить конфигурацию в файлы») и выберите готовую папку".into()
    } else if why.is_empty() {
        "1С не выгрузила конфигурацию. Возможно, вход в базу отменили".into()
    } else {
        format!("1С не выгрузила конфигурацию: {why}")
    })
}

/// Описания и модули в папке. Остальное помощнику не нужно.
fn list(j: &Job) -> Res<Vec<File>> {
    let old: HashMap<String, File> = std::fs::read_to_string(&j.memo).unwrap_or_default().lines().filter_map(|l| {
        let mut p = l.split('\t');
        let f = File { rel: p.next()?.into(), size: p.next()?.parse().ok()?, when: p.next()?.parse().ok()?, hash: u64::from_str_radix(p.next()?, 16).ok()? };
        Some((f.rel.clone(), f))
    }).collect();
    let mut out = vec![];
    for e in walkdir::WalkDir::new(&j.dir).into_iter().flatten().filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "xml" || x == "bsl")) {
        if j.stop.load(SeqCst) {
            return Err(STOPPED.into());
        }
        let Ok(m) = e.metadata() else { continue };
        if m.len() > BIG {
            continue;
        }
        let rel = e.path().strip_prefix(&j.dir).unwrap().components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
        let when = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        let hash = match old.get(&rel).filter(|o| o.size == m.len() && o.when == when) {
            Some(o) => o.hash,
            None => keep::hash(&std::fs::read(e.path()).map_err(|e| format!("Файл выгрузки не прочитан: {e}"))?),
        };
        out.push(File { rel, size: m.len(), when, hash });
        j.done.fetch_add(1, SeqCst);
    }
    let rows: String = out.iter().map(|f| format!("{}\t{}\t{}\t{:016x}\n", f.rel, f.size, f.when, f.hash)).collect();
    let _ = std::fs::write(&j.memo, rows);
    Ok(out)
}

/// Файлы по номерам из списка, сколько поместится. В ответе сказано, сколько отдано.
fn give(j: &Job, names: &[Value]) -> Res<Value> {
    let files = j.files.lock().unwrap().clone();
    let (mut raw, mut n) = (vec![], 0);
    for i in names {
        let f = i.as_u64().and_then(|i| files.get(i as usize)).ok_or("Такого файла в выгрузке нет")?;
        if n > 0 && raw.len() + f.size as usize > PART {
            break;
        }
        let b = std::fs::read(j.dir.join(&f.rel)).ok().filter(|b| b.len() as u64 == f.size).ok_or("Выгрузка на сервере изменилась, пока передавалась. Повторите")?;
        raw.extend((b.len() as u32).to_le_bytes());
        raw.extend(b);
        n += 1;
    }
    Ok(json!({"data": pack(&raw), "count": n}))
}
