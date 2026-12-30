//! Поиск по коду всей выгрузки: без модели, с местом в каждом модуле.
use crate::{audit, project};
use regex::{Regex, RegexBuilder};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

/// Больше строк на странице не прочитать, а посчитаны они все.
const MAX: usize = 1000;
const LIMIT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Default)]
pub struct How {
    pub word: bool,
    pub case: bool,
    pub regex: bool,
    /// Не показывать строки комментариев.
    pub code: bool,
}

impl How {
    pub fn parse(t: &str) -> Self {
        let has = |w: &str| t.split_whitespace().any(|x| x == w);
        How { word: has("word"), case: has("case"), regex: has("regex"), code: has("code") }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hit {
    pub path: String,
    /// Номер строки с нуля.
    pub line: usize,
    pub text: String,
    /// Найденное место внутри `text` в знаках редактора.
    pub at: (usize, usize),
}

pub struct Found {
    pub total: usize,
    pub modules: usize,
    pub partial: bool,
    pub list: Vec<Hit>,
}

fn pattern(text: &str, how: How) -> Result<Regex, String> {
    let mut p = if how.regex { format!("(?:{text})") } else { regex::escape(text) };
    if how.word {
        let edge = |c: Option<char>| how.regex || c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        p = format!("{}{p}{}", if edge(text.chars().next()) { r"\b" } else { "" }, if edge(text.chars().last()) { r"\b" } else { "" });
    }
    RegexBuilder::new(&p).case_insensitive(!how.case).multi_line(true).build().map_err(|_| "Регулярное выражение написано с ошибкой".into())
}

/// Строка вокруг найденного: длинные обрезаем, но место остаётся на виду.
fn cut(line: &str, from: usize, to: usize) -> (String, (usize, usize)) {
    const BEFORE: usize = 80;
    const ALL: usize = 220;
    let lead = line.len() - line.trim_start().len();
    let start = line[..from].char_indices().rev().take(BEFORE).last().map_or(from, |x| x.0).max(lead.min(from));
    let end = line[start..].char_indices().nth(ALL).map_or(line.len(), |x| start + x.0);
    let head = if start > lead { "…" } else { "" };
    let text = format!("{head}{}{}", line[start..end].trim_end(), if end < line.len() { "…" } else { "" });
    let u = |s: &str| s.encode_utf16().count();
    let a = u(head) + u(&line[start..from]);
    (text, (a, a + u(&line[from..to.min(end).max(from)])))
}

/// `only`: слова из названия или пути модуля. Новый поиск останавливает прежний.
pub fn search(root: &Path, text: &str, only: &str, how: How, max: usize) -> Result<Found, String> {
    static ROUND: AtomicUsize = AtomicUsize::new(0);
    let text = text.trim();
    if text.chars().count() < 2 {
        return Err("Введите хотя бы два знака".into());
    }
    let re = pattern(text, how)?;
    let mine = ROUND.fetch_add(1, SeqCst) + 1;
    let root = &project::resolve(root, "")?;
    let only = only.to_lowercase();
    let only: Vec<&str> = only.split_whitespace().collect();
    let all: Vec<String> = walkdir::WalkDir::new(root)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "bsl"))
        .map(|e| e.path().strip_prefix(root).unwrap_or(e.path()).to_string_lossy().replace('\\', "/"))
        .filter(|r| {
            let name = if only.is_empty() { String::new() } else { format!("{} {r}", audit::title(r)).to_lowercase() };
            only.iter().all(|w| name.contains(w))
        })
        .collect();
    let (next, stop) = (AtomicUsize::new(0), Instant::now() + LIMIT);
    let (hits, seen) = (Mutex::new(vec![]), AtomicUsize::new(0));
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2)).min(8);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while Instant::now() < stop && ROUND.load(SeqCst) == mine {
                    let Some(rel) = all.get(next.fetch_add(1, SeqCst)) else { return };
                    seen.fetch_add(1, SeqCst);
                    let Ok(t) = project::read(&root.join(rel)) else { continue };
                    if !re.is_match(&t) {
                        continue;
                    }
                    let found: Vec<Hit> = t.lines().enumerate().filter(|(_, l)| !(how.code && l.trim_start().starts_with("//"))).filter_map(|(i, l)| {
                        let m = re.find(l).filter(|m| !m.is_empty())?;
                        // Упоминание в хвостовом комментарии тоже не код.
                        if how.code && l[..m.start()].rsplit_once("//").is_some_and(|(a, _)| a.matches('"').count() % 2 == 0) {
                            return None;
                        }
                        let (text, at) = cut(l, m.start(), m.end());
                        Some(Hit { path: rel.clone(), line: i, text, at })
                    }).collect();
                    hits.lock().unwrap().extend(found);
                }
            });
        }
    });
    if ROUND.load(SeqCst) != mine {
        return Err("Поиск заменён новым".into());
    }
    let mut list = hits.into_inner().unwrap();
    list.sort();
    let mut names: Vec<&str> = list.iter().map(|h| h.path.as_str()).collect();
    names.dedup();
    let (total, modules) = (list.len(), names.len());
    list.truncate(max);
    Ok(Found { total, modules, partial: seen.load(SeqCst) < all.len(), list })
}

/// Ответ странице.
pub fn page(root: &Path, text: &str, only: &str, how: How) -> Result<Value, String> {
    let f = search(root, text, only, how, MAX)?;
    let list: Vec<Value> = f.list.iter().map(|h| json!([audit::title(&h.path), h.path, h.line, h.text, h.at])).collect();
    Ok(json!({"total": f.total, "modules": f.modules, "partial": f.partial, "list": list}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_long_lines() {
        let line = format!("\t\t{}Цель{}", "а".repeat(200), "б".repeat(400));
        let from = line.find("Цель").unwrap();
        let (t, (a, b)) = cut(&line, from, from + "Цель".len());
        assert!(t.starts_with('…') && t.ends_with('…'));
        assert_eq!(t.chars().skip(a).take(b - a).collect::<String>(), "Цель");
        assert_eq!(cut("\tА = 1;", 1, 3), ("А = 1;".into(), (0, 1)));
    }

    #[test]
    fn searches_dump() {
        let _alone = crate::meta::tests::alone();
        let root = crate::meta::tests::sample("find");
        let dir = root.join("CommonModules/Поиск/Ext");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Module.bsl"), "\u{FEFF}// НайтиМеня в пояснении\nПроцедура НайтиМеня() Экспорт\r\n\tНайтиМеняЕщё(); // НайтиМеня\n\tА = \"http://x\" + НайтиМеня();\nКонецПроцедуры\n").unwrap();
        let go = |t: &str, only: &str, how: &str| search(&root, t, only, How::parse(how), 100).map(|f| f.list.iter().map(|h| h.line).collect::<Vec<_>>());
        assert_eq!(go("найтименя", "", "").unwrap(), [0, 1, 2, 3]);
        assert_eq!(go("НайтиМеня", "", "word code").unwrap(), [1, 3]);
        assert_eq!(go("найтименя", "", "case").unwrap(), Vec::<usize>::new());
        assert_eq!(go(r"^Процедура\s+Найти", "", "regex").unwrap(), [1]);
        assert_eq!(go("НайтиМеня", "модуль поиск", "").unwrap().len(), 4);
        assert!(go("НайтиМеня", "документ", "").unwrap().is_empty());
        assert!(go("(", "", "regex").is_err() && go("а", "", "").is_err());
        let one = search(&root, "НайтиМеня", "", How::default(), 1).unwrap();
        assert_eq!((one.total, one.modules, one.list.len()), (4, 1, 1));
    }
}
