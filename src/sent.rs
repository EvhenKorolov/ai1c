//! Что ушло модели: журнал запросов и запрет отправлять код отдельных модулей.
//!
//! Тексты запросов живут в памяти, пока открыт помощник. На диск идут только время, получатель и объём.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Instant, SystemTime};

const MAX: usize = 300;
/// Тексты всех запросов вместе. Дальше у старых остаётся только заголовок.
const ROOM: usize = 20_000_000;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Rec {
    id: u64,
    at: u64,
    what: String,
    /// Куда ушло. Пусто: модель на этом компьютере.
    place: String,
    model: String,
    chars: usize,
    /// Строк кода 1С в запросе.
    lines: usize,
    ms: u64,
    state: String,
    objects: Vec<String>,
    #[serde(skip)]
    parts: Vec<(String, String)>,
}

static LIST: LazyLock<Mutex<Vec<Rec>>> = LazyLock::new(|| Mutex::new(past()));
static LABEL: Mutex<String> = Mutex::new(String::new());

fn list() -> MutexGuard<'static, Vec<Rec>> {
    LIST.lock().unwrap_or_else(|e| e.into_inner())
}

fn file() -> PathBuf {
    crate::update::local().join("sent.jsonl")
}

fn past() -> Vec<Rec> {
    if cfg!(test) {
        return vec![];
    }
    let all = std::fs::read_to_string(file()).unwrap_or_default();
    let lines: Vec<&str> = all.lines().collect();
    let tail = &lines[lines.len().saturating_sub(MAX)..];
    // Файл не растёт без конца: при запуске оставляем последние строки.
    if lines.len() > MAX * 4 {
        let _ = std::fs::write(file(), tail.join("\n") + "\n");
    }
    tail.iter().filter_map(|l| serde_json::from_str(l).ok()).enumerate().map(|(i, r): (usize, Rec)| Rec { id: i as u64 + 1, ..r }).collect()
}

/// Чем сейчас занята модель: так запрос назовут в журнале.
pub fn doing(what: &str) {
    *LABEL.lock().unwrap_or_else(|e| e.into_inner()) = what.chars().take(140).collect();
}

/// Запрос в пути. Если его бросили на полдороге, в журнале так и будет написано.
pub struct Pass(u64, Instant, bool);

impl Pass {
    pub fn done<T>(mut self, r: Result<T, String>) -> Result<T, String> {
        self.close(if r.is_ok() { "" } else { "ошибка" });
        r
    }
    fn close(&mut self, state: &str) {
        if std::mem::replace(&mut self.2, true) {
            return;
        }
        let mut l = list();
        let Some(r) = l.iter_mut().rev().find(|r| r.id == self.0) else { return };
        r.ms = self.1.elapsed().as_millis() as u64;
        r.state = state.to_owned();
        if !cfg!(test) {
            let _ = std::fs::create_dir_all(crate::update::local());
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file()) {
                let _ = writeln!(f, "{}", serde_json::to_string(r).unwrap());
            }
        }
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.close("прервано");
    }
}

/// Записать запрос и проверить запреты. `place` пуст для модели на этом компьютере: ей можно всё.
pub fn open(what: &str, place: &str, model: &str, body: &Value) -> Result<Pass, String> {
    let parts = parts(body);
    if !place.is_empty()
        && let Some(name) = parts.iter().find_map(|(_, t)| found(&bars(), t))
    {
        return Err(refusal(&name) + " Если этот код остался в прошлых сообщениях, начните новый чат");
    }
    let all: String = parts.iter().filter(|p| p.0 != "Указания").map(|p| p.1.as_str()).collect::<Vec<_>>().join("\n");
    let label = if what.is_empty() { LABEL.lock().unwrap_or_else(|e| e.into_inner()).clone() } else { what.to_owned() };
    let mut l = list();
    let id = l.last().map_or(1, |r| r.id + 1);
    l.push(Rec {
        id,
        at: SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
        what: if label.is_empty() { "Запрос".into() } else { label },
        place: place.to_owned(),
        model: model.to_owned(),
        chars: parts.iter().map(|p| p.1.chars().count()).sum(),
        lines: all.lines().filter(|l| l.trim_end().ends_with(';')).count(),
        ms: 0,
        state: "идёт".into(),
        objects: crate::tools::mentioned("", &all).into_iter().map(|(k, n)| format!("{k} {n}")).collect(),
        parts,
    });
    let extra = l.len().saturating_sub(MAX);
    l.drain(..extra);
    let mut size = 0;
    for r in l.iter_mut().rev() {
        size += r.chars;
        if size > ROOM {
            r.parts.clear();
        }
    }
    Ok(Pass(id, Instant::now(), false))
}

/// Тексты запроса по порядку: чей и какой.
fn parts(body: &Value) -> Vec<(String, String)> {
    fn words(v: &Value, out: &mut String) {
        match v {
            Value::String(s) => {
                out.push_str(s);
                out.push('\n');
            }
            Value::Array(a) => a.iter().for_each(|x| words(x, out)),
            Value::Object(o) => o.iter().filter(|(k, _)| !matches!(k.as_str(), "type" | "id" | "tool_use_id" | "cache_control" | "signature" | "name")).for_each(|(_, x)| words(x, out)),
            _ => {}
        }
    }
    let text = |v: &Value| {
        let mut s = String::new();
        words(v, &mut s);
        s.trim_end().to_owned()
    };
    let mut out = vec![];
    for (k, name) in [("system", "Указания"), ("prompt", "Код")] {
        if !body[k].is_null() {
            out.push((name.to_owned(), text(&body[k])));
        }
    }
    for m in body["messages"].as_array().into_iter().flatten() {
        let who = match m["role"].as_str() {
            Some("system") => "Указания",
            Some("assistant") => "Прошлый ответ модели",
            _ => "Просьба",
        };
        out.push((who.to_owned(), text(&m["content"])));
    }
    out.retain(|p| !p.1.is_empty());
    out
}

pub fn page() -> Value {
    json!({
        "list": list().iter().rev().map(|r| { let mut v = json!(r); v["full"] = json!(!r.parts.is_empty()); v }).collect::<Vec<_>>(),
        "bars": bars().iter().map(|b| b.name.as_str()).collect::<Vec<_>>(),
    })
}

pub fn text(id: u64) -> Result<Value, String> {
    list().iter().find(|r| r.id == id).filter(|r| !r.parts.is_empty()).map(|r| json!(r.parts)).ok_or_else(|| "Тексты запросов хранятся, пока помощник открыт. Этот отправлен раньше".into())
}

pub fn clear() {
    list().clear();
    if !cfg!(test) {
        let _ = std::fs::remove_file(file());
    }
}

// ---------- запреты ----------
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Bar {
    /// «Общий модуль Курсы» или «Документ Заказ»: вместе со всеми модулями объекта.
    name: String,
    /// Отпечатки строк: по ним код узнаётся, даже если его вставили в чат.
    marks: HashSet<u64>,
}

type Seen = (Option<SystemTime>, Vec<Bar>);
static BARS: Mutex<Option<Seen>> = Mutex::new(None);

fn store() -> PathBuf {
    crate::config::Config::path().with_file_name("withheld.json")
}

fn bars() -> Vec<Bar> {
    let mut b = BARS.lock().unwrap_or_else(|e| e.into_inner());
    if cfg!(test) {
        return b.get_or_insert_default().1.clone();
    }
    // Запрет мог поставить другой запущенный помощник, сервер MCP тоже читает этот файл.
    let when = store().metadata().and_then(|m| m.modified()).ok();
    if b.as_ref().is_none_or(|s| s.0 != when) {
        *b = Some((when, std::fs::read(store()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()));
    }
    b.as_ref().unwrap().1.clone()
}

/// Строки, по которым можно узнать модуль. Короткие и общие для всех не годятся.
fn marks(text: &str) -> impl Iterator<Item = u64> + '_ {
    text.lines().map(|l| l.trim().trim_start_matches(['+', '-']).trim()).filter(|l| l.chars().count() >= 14 && !l.starts_with("//")).map(|l| {
        l.to_lowercase().chars().filter(|c| !c.is_whitespace()).fold(0xcbf29ce484222325u64, |h, c| (h ^ c as u64).wrapping_mul(0x100000001b3))
    })
}

/// Чей код есть в тексте: три узнаваемые строки подряд.
fn found(bars: &[Bar], text: &str) -> Option<String> {
    let mut run = vec![0; bars.len()];
    for m in marks(text) {
        for (i, b) in bars.iter().enumerate() {
            run[i] = if b.marks.contains(&m) { run[i] + 1 } else { 0 };
            if run[i] >= 3 {
                return Some(b.name.clone());
            }
        }
    }
    None
}

fn covers(name: &str, title: &str) -> bool {
    let (n, t) = (name.to_lowercase(), title.to_lowercase());
    t == n || t.strip_prefix(&n).is_some_and(|r| r.starts_with(':'))
}

/// Запрещено ли отправлять код с этим названием.
pub fn barred(title: &str) -> Option<String> {
    bars().into_iter().find(|b| covers(&b.name, title)).map(|b| b.name)
}

pub fn refusal(name: &str) -> String {
    format!("Запрос не отправлен: вы запретили отправлять код «{name}». Запрет снимается в окне «Что ушло модели».")
}

/// Файл выгрузки относится к запрещённому модулю.
pub fn barred_path(rel: &str) -> Option<String> {
    let all = bars();
    if all.is_empty() {
        return None;
    }
    let t = crate::audit::title(&rel.replace('\\', "/"));
    all.into_iter().find(|b| covers(&b.name, &t)).map(|b| b.name)
}

/// Запретить или снова разрешить. `text`: код из редактора, если модуль открыт.
pub fn bar(name: &str, text: &str, root: Option<&Path>, on: bool) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Выберите модуль".into());
    }
    let mut all = bars();
    all.retain(|b| b.name.to_lowercase() != name.to_lowercase());
    if on {
        let mut m: HashSet<u64> = marks(text).collect();
        let (kind, own) = name.rsplit_once(' ').unwrap_or(("", name));
        let kind = if kind == "Общий модуль" { "ОбщийМодуль" } else { kind };
        if let (Some(root), Some(dir)) = (root, crate::project::kinds().find(|k| k.1 == kind).map(|k| k.0)) {
            for e in walkdir::WalkDir::new(root.join(dir).join(own)).into_iter().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "bsl")) {
                m.extend(marks(&crate::project::read(e.path()).unwrap_or_default()));
            }
        }
        all.push(Bar { name: name.to_owned(), marks: m });
    }
    if !cfg!(test) {
        let p = store();
        let tmp = p.with_extension("tmp");
        std::fs::create_dir_all(p.parent().unwrap()).and_then(|_| std::fs::write(&tmp, serde_json::to_vec(&all).unwrap())).and_then(|_| std::fs::rename(&tmp, &p)).map_err(|e| format!("Запрет не сохранён: {e}"))?;
    }
    let when = store().metadata().and_then(|m| m.modified()).ok();
    *BARS.lock().unwrap_or_else(|e| e.into_inner()) = Some((when, all));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_and_bans() {
        let code = "Функция КурсНаДату(Валюта, Дата) Экспорт\n\tЗапрос = Новый Запрос(ТекстКурсов());\n\tЗапрос.УстановитьПараметр(\"Дата\", Дата);\n\tВозврат Запрос.Выполнить().Выгрузить();\nКонецФункции";
        let ask = |t: &str| json!({"system": "Ты пишешь код", "messages": [{"role": "user", "content": [{"type": "text", "text": t}]}]});
        doing("Вопрос");
        let p = open("", "Claude API", "opus", &ask(&format!("Справочники.Валюты\n{code}"))).unwrap();
        p.done(Ok(())).unwrap();
        bar("Общий модуль Курсы", code, None, true).unwrap();
        // Сдвинутый отступами и вставленный в чат код всё равно узнаётся.
        let e = open("", "Claude API", "opus", &ask(&format!("Что тут?\n{}", code.replace('\t', "    ")))).err().unwrap();
        assert!(e.contains("Курсы"), "{e}");
        assert!(open("", "", "7b", &ask(code)).is_ok(), "своей модели можно");
        assert!(open("", "Claude API", "opus", &ask("Запрос = Новый Запрос(ТекстКурсов());")).is_ok(), "одна похожая строка не модуль");
        assert_eq!(barred("Общий модуль Курсы").as_deref(), Some("Общий модуль Курсы"));
        assert!(barred("Общий модуль КурсыВалют").is_none());
        assert!(barred_path("CommonModules/Курсы/Ext/Module.bsl").is_some());
        // Инструменты модели и сервер MCP этот модуль тоже не покажут, как бы ни написали путь.
        let _alone = crate::meta::tests::alone();
        let root = crate::meta::tests::sample("barred");
        std::fs::create_dir_all(root.join("CommonModules/Курсы/Ext")).unwrap();
        std::fs::write(root.join("CommonModules/Курсы/Ext/Module.bsl"), code).unwrap();
        for p in ["CommonModules/Курсы/Ext/Module.bsl", "commonmodules\\курсы/../Курсы/Ext/Module.bsl"] {
            let q = crate::project::ReadInput { path: p.into(), start_line: 0, end_line: 0 };
            assert!(crate::project::read_lines(&root, &q).unwrap_err().contains("запретил"), "{p}");
        }
        let q = crate::project::SearchInput { pattern: "ТекстКурсов".into(), path_contains: String::new(), include_xml: false };
        assert!(!crate::project::search(&root, &q).unwrap().contains("ТекстКурсов"));
        bar("Общий модуль Курсы", "", None, false).unwrap();
        assert!(crate::project::search(&root, &q).unwrap().contains("ТекстКурсов"));
        std::fs::remove_dir_all(root).unwrap();
        assert!(barred("Общий модуль Курсы").is_none());
        let v = page();
        let first = v["list"].as_array().unwrap().iter().find(|r| r["what"] == "Вопрос" && r["place"] == "Claude API" && r["state"] == "").unwrap().clone();
        assert_eq!((&first["objects"][0], &first["lines"]), (&json!("Справочник Валюты"), &json!(3)));
        assert_eq!(text(first["id"].as_u64().unwrap()).unwrap()[0][0], "Указания");
        assert!(v["list"].as_array().unwrap().iter().any(|r| r["state"] == "прервано"));
    }
}
