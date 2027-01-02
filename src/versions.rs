//! История версий кода: что было в редакторе до правки модели, при запуске и при записи в модуль.
//!
//! Лежит только на этом компьютере, по файлу на каждый код. Старое уходит само.
use crate::patch::{self, Hunk};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Сколько версий одного кода хранить и сколько они могут занять.
const MAX: usize = 80;
const SIZE: usize = 12_000_000;
/// Историю кода, который давно не открывали, убираем.
const KEEP: Duration = Duration::from_secs(120 * 24 * 3600);

#[derive(Clone, Serialize, Deserialize)]
struct Version {
    id: u64,
    /// Когда, миллисекунды с 1970 года.
    at: u64,
    why: Vec<String>,
    text: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Shelf {
    name: String,
    list: Vec<Version>,
}

static BUSY: Mutex<()> = Mutex::new(());

pub fn folder() -> PathBuf {
    crate::update::local().join("versions")
}

fn file(at: &Path, name: &str) -> PathBuf {
    let hash = name.to_lowercase().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    at.join(format!("{hash:016x}.json"))
}

/// Файл, который не читается, не повод потерять и новые версии: откладываем его в сторону.
fn read(p: &Path) -> Shelf {
    let Ok(b) = std::fs::read(p) else { return Shelf::default() };
    serde_json::from_slice(&b).unwrap_or_else(|_| {
        let _ = std::fs::rename(p, p.with_extension("bad"));
        Shelf::default()
    })
}

fn write(p: &Path, s: &Shelf) -> Result<(), String> {
    let tmp = p.with_extension("tmp");
    std::fs::create_dir_all(p.parent().unwrap())
        .and_then(|_| std::fs::write(&tmp, serde_json::to_vec(s).unwrap()))
        .and_then(|_| std::fs::rename(&tmp, p))
        .map_err(|e| format!("Версия не сохранена: {e}"))
}

fn tidy(at: &Path) {
    for e in std::fs::read_dir(at).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d > KEEP));
        if old && e.path().extension().is_some_and(|x| x == "json" || x == "bad" || x == "tmp") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Запомнить код. Тот же самый текст второй раз не пишем, только добавляем причину.
pub fn add(at: &Path, name: &str, text: &str, why: &str) -> Result<Value, String> {
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| tidy(at));
    let p = file(at, name);
    let mut s = read(&p);
    s.name = name.to_owned();
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    match s.list.last_mut().filter(|v| v.text == text) {
        Some(v) => {
            v.at = now;
            v.why.retain(|w| w != why);
            v.why.push(why.to_owned());
        }
        None => {
            let id = s.list.last().map_or(1, |v| v.id + 1);
            s.list.push(Version { id, at: now, why: vec![why.to_owned()], text: text.to_owned() });
        }
    }
    let mut size: usize = s.list.iter().map(|v| v.text.len()).sum();
    while s.list.len() > MAX || size > SIZE && s.list.len() > 1 {
        size -= s.list.remove(0).text.len();
    }
    write(&p, &s)?;
    Ok(json!(s.list.last().map(|v| v.id)))
}

/// Лента: новые сверху. У каждой версии видно, сколько строк поменялось с прошлой.
pub fn list(at: &Path, name: &str) -> Value {
    let s = read(&file(at, name));
    let mut was: &str = "";
    let mut out: Vec<Value> = s.list.iter().map(|v| {
        let (plus, minus) = count(&patch::diff(was, &v.text));
        was = &v.text;
        json!({"id": v.id, "at": v.at, "why": v.why, "lines": v.text.lines().count(), "plus": plus, "minus": minus})
    }).collect();
    out.reverse();
    json!(out)
}

pub fn count(h: &[Hunk]) -> (usize, usize) {
    h.iter().fold((0, 0), |(a, b), h| (a + h.new.len(), b + h.old.len()))
}

fn get(at: &Path, name: &str, id: u64) -> Result<String, String> {
    read(&file(at, name)).list.into_iter().find(|v| v.id == id).map(|v| v.text).ok_or_else(|| "Этой версии уже нет в истории".into())
}

/// Версия и то, чем она отличается от кода в редакторе: по методам.
pub fn compare(at: &Path, name: &str, id: u64, now: &str) -> Result<Value, String> {
    let was = get(at, name, id)?;
    Ok(json!({"text": was, "methods": parts(&was, now)}))
}

fn parts(was: &str, now: &str) -> Vec<Value> {
    let (a, b) = (patch::methods(was), patch::methods(now));
    let body = |t: &str, m: &patch::Method| patch::lines_of(t, m.from, m.to);
    let low = |m: &patch::Method| m.name.to_lowercase();
    let mut out = vec![];
    for m in &a {
        match b.iter().find(|x| low(x) == low(m)) {
            Some(x) if body(was, m) == body(now, x) => {}
            x => out.push(json!({"name": m.name, "how": if x.is_some() { "changed" } else { "gone" }})),
        }
    }
    out.extend(b.iter().filter(|m| !a.iter().any(|x| low(x) == low(m))).map(|m| json!({"name": m.name, "how": "new"})));
    out
}

/// Код, где один метод (`what`) или всё возвращено к версии.
pub fn back(was: &str, now: &str, what: &str) -> Result<String, String> {
    if what.is_empty() {
        return Ok(was.to_owned());
    }
    let find = |t: &str| patch::methods(t).into_iter().find(|m| m.name.to_lowercase() == what.to_lowercase());
    let mut lines: Vec<&str> = now.split('\n').collect();
    match (find(was), find(now)) {
        (Some(a), Some(b)) => drop(lines.splice(b.from..b.to.min(lines.len()), was.split('\n').skip(a.from).take(a.to - a.from))),
        // Метод удалили: ставим после того, за которым он шёл.
        (Some(a), None) => {
            let all = patch::methods(was);
            let now = patch::methods(now);
            let after = all.iter().take_while(|m| m.from < a.from).filter_map(|m| now.iter().find(|x| x.name.to_lowercase() == m.name.to_lowercase())).last();
            let at = after.map(|m| m.to).or_else(|| now.first().map(|m| m.from)).unwrap_or(lines.len()).min(lines.len());
            let text: Vec<&str> = was.split('\n').skip(a.from).take(a.to - a.from).collect();
            let text = if after.is_some() { [&[""][..], &text].concat() } else { [&text[..], &[""]].concat() };
            lines.splice(at..at, text);
        }
        (None, Some(b)) => {
            let to = b.to.min(lines.len());
            // Вместе с методом уходит и одна пустая строка вокруг него.
            let to = if lines.get(to).is_some_and(|l| l.trim().is_empty()) { to + 1 } else { to };
            lines.drain(b.from..to);
        }
        _ => return Err(format!("Метода «{what}» нет ни в версии, ни в коде")),
    }
    Ok(lines.join("\n"))
}

/// Правки, которые вернут версию. Их показывают в редакторе как предложение.
pub fn restore(at: &Path, name: &str, id: u64, now: &str, what: &str) -> Result<Value, String> {
    Ok(crate::window::hunks(&patch::diff(now, &back(&get(at, name, id)?, now, what)?)))
}

pub fn clear(at: &Path, name: &str) -> Result<(), String> {
    let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    match std::fs::remove_file(file(at, name)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("История не удалена: {e}")),
        _ => Ok(()),
    }
}

/// Убрать одну правку (`before` → `after`) из кода, который после неё ещё меняли.
pub fn without(before: &str, after: &str, now: &str) -> Result<String, String> {
    let (undo, later) = (patch::diff(after, before), patch::diff(after, now));
    let span = |h: &Hunk| (h.at, h.at + h.old.len());
    for u in &undo {
        for l in &later {
            let (a, b) = (span(u), span(l));
            if a.0 < b.1 && b.0 < a.1 || a.0 == b.0 || a.1 == b.1 && (a.0 == a.1 || b.0 == b.1) {
                return Err("Эти строки потом менялись ещё раз. Отмените сначала более поздние шаги или верните нужную версию через историю".into());
            }
        }
    }
    let mut all: Vec<&Hunk> = undo.iter().chain(&later).collect();
    all.sort_by_key(|h| h.at);
    let (lines, mut out, mut i) = (after.split('\n').collect::<Vec<_>>(), vec![], 0);
    for h in all {
        out.extend(lines[i.min(lines.len())..h.at.min(lines.len())].iter().map(|l| l.to_string()));
        out.extend(h.new.iter().cloned());
        i = h.at + h.old.len();
    }
    out.extend(lines[i.min(lines.len())..].iter().map(|l| l.to_string()));
    Ok(out.join("\n"))
}

/// Все отличия `now` от `base` с именами методов: строка списка изменений.
pub fn changes(base: &str, now: &str) -> Value {
    let (a, b) = (patch::methods(base), patch::methods(now));
    let of = |l: &[patch::Method], from: usize, to: usize| l.iter().find(|m| m.from < to.max(from + 1) && from < m.to).map(|m| m.name.clone());
    let mut shift = 0isize;
    let list: Vec<Value> = patch::diff(base, now).iter().map(|Hunk { at, old, new, .. }| {
        let line = (*at as isize + shift).max(0) as usize;
        shift += new.len() as isize - old.len() as isize;
        let method = if new.is_empty() { of(&a, *at, at + old.len()) } else { of(&b, line, line + new.len()) };
        json!({"at": at, "line": line, "method": method.unwrap_or_default(), "old": old, "new": new})
    }).collect();
    json!({"list": list, "methods": parts(base, now)})
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "Процедура А()\n\tХ = 1;\nКонецПроцедуры\n\nПроцедура Б()\n\tУ = 1;\nКонецПроцедуры\n";

    #[test]
    fn keeps_versions() {
        let d = std::env::temp_dir().join(format!("ai1c-versions-{}", std::process::id()));
        add(&d, "Модуль", A, "до правки").unwrap();
        add(&d, "модуль", A, "запуск").unwrap();
        let b = A.replace("Х = 1", "Х = 2");
        add(&d, "Модуль", &b, "записано").unwrap();
        let l = list(&d, "Модуль");
        assert_eq!((l.as_array().unwrap().len(), &l[1]["why"], &l[0]["plus"]), (2, &json!(["до правки", "запуск"]), &json!(1)));
        let v = compare(&d, "Модуль", 1, &b).unwrap();
        assert_eq!(v["methods"], json!([{"name": "А", "how": "changed"}]));
        assert_eq!(restore(&d, "Модуль", 1, &b, "а").unwrap()[0]["new"], json!(["\tХ = 1;"]));
        assert!(compare(&d, "Модуль", 9, "").is_err());
        for i in 0..MAX + 5 {
            add(&d, "Модуль", &format!("Х = {i};"), "правка").unwrap();
        }
        assert_eq!(list(&d, "Модуль").as_array().unwrap().len(), MAX);
        std::fs::write(file(&d, "Битый"), "{").unwrap();
        add(&d, "Битый", "Х = 1;", "правка").unwrap();
        assert!(file(&d, "Битый").with_extension("bad").exists());
        clear(&d, "Модуль").unwrap();
        assert_eq!(list(&d, "Модуль"), json!([]));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn returns_one_method() {
        let only_a = "Процедура А()\n\tХ = 9;\nКонецПроцедуры\n";
        let now = back(A, only_a, "Б").unwrap();
        assert_eq!(now, "Процедура А()\n\tХ = 9;\nКонецПроцедуры\n\nПроцедура Б()\n\tУ = 1;\nКонецПроцедуры\n");
        assert_eq!(back(only_a, &now, "Б").unwrap().trim_end(), only_a.trim_end());
        assert_eq!(back(A, &now, "").unwrap(), A);
        assert!(back(A, A, "Нет").is_err());
    }

    #[test]
    fn undoes_one_step() {
        let one = A.replace("Х = 1;", "Х = 1;\n\tШаг1 = 1;");
        let two = one.replace("У = 1;", "У = 1;\n\tШаг2 = 1;");
        assert_eq!(without(A, &one, &two).unwrap(), A.replace("У = 1;", "У = 1;\n\tШаг2 = 1;"));
        assert_eq!(without(A, &one, &one).unwrap(), A);
        assert!(without(A, &one, &two.replace("Шаг1 = 1", "Шаг1 = 2")).is_err());
        let c = changes(A, &two)["list"].clone();
        assert_eq!((c[0]["method"].as_str(), c[1]["method"].as_str(), c[1]["line"].as_u64()), (Some("А"), Some("Б"), Some(7)));
    }
}
