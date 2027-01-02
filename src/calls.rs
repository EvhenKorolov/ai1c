//! Изменение параметров метода: новый заголовок, готовая замена для каждого вызова и места, которые проверит человек.
//!
//! Правится только открытый модуль. Чужие модули читаются, замену для них человек переносит сам.
use crate::types::{K, Tok, lex};
use crate::{audit, find, patch, project};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Param {
    pub name: String,
    /// Передаётся по значению.
    pub val: bool,
    /// Значение по умолчанию, None: параметр обязательный.
    pub default: Option<String>,
    /// Каким по счёту был раньше. None: новый.
    pub from: Option<usize>,
    /// Что поставить в готовые вызовы на место нового параметра.
    pub fill: String,
}

#[derive(Debug, Deserialize)]
pub struct Plan {
    pub name: String,
    pub params: Vec<Param>,
}

pub struct Head {
    pub name: String,
    pub export: bool,
    pub params: Vec<Param>,
    /// Лексемы: имя, открывающая и закрывающая скобки, конец метода.
    at: usize,
    open: usize,
    close: usize,
    end: usize,
}

const BEGIN: [&str; 4] = ["процедура", "функция", "procedure", "function"];
const END: [&str; 4] = ["конецпроцедуры", "конецфункции", "endprocedure", "endfunction"];

fn sign(t: &[Tok], i: usize, s: &str) -> bool {
    t.get(i).is_some_and(|x| x.k == K::Sign && x.low == s)
}

fn word(t: &[Tok], i: usize, w: &[&str]) -> bool {
    t.get(i).is_some_and(|x| x.k == K::Word && w.contains(&x.low.as_str()))
}

fn close(t: &[Tok], open: usize) -> Option<usize> {
    let mut d = 0;
    for (i, x) in t.iter().enumerate().skip(open).filter(|(_, x)| x.k == K::Sign) {
        match x.low.as_str() {
            "(" | "[" => d += 1,
            ")" | "]" => d -= 1,
            ";" => return None,
            _ => {}
        }
        if d == 0 {
            return Some(i);
        }
    }
    None
}

/// Тексты между запятыми. Пустые скобки: ни одного.
fn split<'a>(text: &'a str, t: &[Tok], open: usize, close: usize) -> Vec<&'a str> {
    let (mut out, mut d, mut from) = (vec![], 0, t[open].end);
    for x in t[open + 1..close].iter().filter(|x| x.k == K::Sign) {
        match x.low.as_str() {
            "(" | "[" => d += 1,
            ")" | "]" => d -= 1,
            "," if d == 0 => {
                out.push(&text[from..x.at]);
                from = x.end;
            }
            _ => {}
        }
    }
    let last = &text[from..t[close].at];
    if !out.is_empty() || !last.trim().is_empty() {
        out.push(last);
    }
    out
}

fn heads(text: &str, t: &[Tok]) -> Vec<Head> {
    let mut out: Vec<Head> = vec![];
    for i in 0..t.len() {
        if !word(t, i, &BEGIN) || !sign(t, i + 2, "(") {
            continue;
        }
        let Some(c) = close(t, i + 2) else { continue };
        let params = split(text, t, i + 2, c).iter().enumerate().map(|(n, p)| {
            let (left, default) = p.split_once('=').map_or((*p, None), |(a, b)| (a, Some(b.trim().to_owned())));
            let words: Vec<&str> = left.split_whitespace().collect();
            let val = words.len() > 1 && ["знач", "val"].contains(&words[0].to_lowercase().as_str());
            Param { name: words.last().copied().unwrap_or("").to_owned(), val, default, from: Some(n), fill: String::new() }
        }).collect();
        let end = (c..t.len()).find(|k| word(t, *k, &END)).unwrap_or(t.len());
        out.push(Head { name: text[t[i + 1].at..t[i + 1].end].to_owned(), export: word(t, c + 1, &["экспорт", "export"]), params, at: i + 1, open: i + 2, close: c, end });
    }
    out
}

fn at_line(text: &str, t: &[Tok], line: usize) -> Result<Head, String> {
    let low = patch::method_at(text, line).map(|m| m.name.to_lowercase()).ok_or("Поставьте курсор внутрь процедуры или функции")?;
    heads(text, t).into_iter().find(|h| h.name.to_lowercase() == low).ok_or_else(|| "Заголовок метода разобрать не удалось: в нём ошибка".into())
}

/// Что сейчас в заголовке метода под строкой.
pub fn head(text: &str, line: usize) -> Result<Value, String> {
    let h = at_line(text, &lex(text).0, line)?;
    Ok(json!({"name": h.name, "export": h.export, "params": h.params}))
}

fn name_ok(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn check(h: &Head, p: &Plan) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    if !name_ok(&p.name) {
        return Err("Имя метода состоит из букв, цифр и «_» и не начинается с цифры".into());
    }
    for x in &p.params {
        if !name_ok(&x.name) {
            return Err(format!("Имя параметра «{}» не подходит: нужны буквы, цифры и «_»", x.name));
        }
        if !seen.insert(x.name.to_lowercase()) {
            return Err(format!("Параметр «{}» указан дважды", x.name));
        }
        if x.from.is_some_and(|i| i >= h.params.len()) {
            return Err("Метод изменился, откройте окно ещё раз".into());
        }
        if x.default.as_ref().is_some_and(|d| d.trim().is_empty()) {
            return Err(format!("Укажите значение по умолчанию для «{}»", x.name));
        }
    }
    Ok(())
}

/// Новые аргументы вызова. Вторая часть: что стоит проверить человеку.
fn arguments(args: &[&str], old: &[Param], new: &[Param]) -> (Vec<String>, Vec<String>) {
    let (mut out, mut notes) = (vec![], vec![]);
    for p in new {
        let Some(i) = p.from else {
            out.push(if !p.fill.trim().is_empty() { p.fill.trim().to_owned() } else if p.default.is_some() { String::new() } else { notes.push(format!("впишите значение параметра «{}»", p.name)); "Неопределено".into() });
            continue;
        };
        let a = args.get(i).map_or("", |a| a.trim());
        // Параметр пропущен, а умолчание стало другим: вызов должен работать как раньше.
        let was = old[i].default.as_deref();
        out.push(if a.is_empty() && p.default.as_deref().map(str::trim) != was { was.unwrap_or("").to_owned() } else { a.to_owned() });
    }
    for (i, a) in args.iter().enumerate().filter(|(i, _)| !new.iter().any(|p| p.from == Some(*i))) {
        if a.contains('(') {
            notes.push(format!("вместе с параметром «{}» пропадёт вызов {}", old.get(i).map_or("", |p| &p.name), a.trim()));
        }
    }
    if args.len() > old.len() {
        notes.push("параметров в вызове больше, чем в методе".into());
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    (out, notes)
}

fn glue(args: &[String], raw: &str) -> String {
    // Вызов был разбит по строкам: так и оставляем.
    let pad = raw.split_once('\n').map(|(_, r)| r.split(|c: char| !c.is_whitespace()).next().unwrap_or("").to_owned());
    match pad {
        Some(pad) if args.len() > 1 => args.join(&format!(",\n{pad}")),
        _ => args.join(", "),
    }
}

fn title_of(p: &Param) -> String {
    format!("{}{}{}", if p.val { "Знач " } else { "" }, p.name, p.default.as_ref().map_or(String::new(), |d| format!(" = {}", d.trim())))
}

/// Менеджеры объектов во множественном числе: `Документы.Заказ.Метод()`.
fn manager(kind: &str) -> Option<&'static str> {
    crate::meta::MANAGERS.iter().find(|m| m.1.to_lowercase() == kind.to_lowercase()).map(|m| m.0)
}

/// Как к методу обращаются снаружи.
enum Owner {
    /// Общий модуль, глобальный ли он.
    Common(String, bool),
    Manager(&'static str, String),
    Other,
}

fn owner(title: &str, root: Option<&Path>) -> Owner {
    if let Some(n) = title.strip_prefix("Общий модуль ") {
        let global = root.and_then(|r| project::read(&r.join("CommonModules").join(format!("{n}.xml"))).ok()).is_some_and(|x| x.contains("<Global>true</Global>"));
        return Owner::Common(n.to_owned(), global);
    }
    let (object, part) = title.split_once(": ").unwrap_or((title, ""));
    match object.split_once(' ').and_then(|(k, n)| Some((manager(k)?, n.to_owned()))) {
        Some((m, n)) if part == "Модуль менеджера" => Owner::Manager(m, n),
        _ => Owner::Other,
    }
}

pub fn look(text: &str, title: &str, line: usize, plan: &str, root: Option<&Path>) -> Result<Value, String> {
    let plan: Plan = serde_json::from_str(plan).map_err(|e| format!("Параметры не разобраны: {e}"))?;
    let t = lex(text).0;
    let h = at_line(text, &t, line)?;
    check(&h, &plan)?;
    let low = h.name.to_lowercase();
    if plan.name.to_lowercase() != low && heads(text, &t).iter().any(|x| x.name.to_lowercase() == plan.name.to_lowercase()) {
        return Err(format!("Метод «{}» в этом модуле уже есть", plan.name));
    }
    let mut notes: Vec<String> = vec![];
    // Замены в своём модуле: от начала до конца и новый текст.
    let mut edits: Vec<(usize, usize, String)> = vec![];
    edits.push((t[h.at].at, t[h.at].end, plan.name.clone()));
    let raw = &text[t[h.open].end..t[h.close].at];
    edits.push((t[h.open].end, t[h.close].at, glue(&plan.params.iter().map(title_of).collect::<Vec<_>>(), raw)));
    let body = h.close + 1..h.end;
    let used = |n: &str| body.clone().filter(|i| t[*i].k == K::Word && t[*i].low == n.to_lowercase() && !sign(&t, i.wrapping_sub(1), ".")).collect::<Vec<_>>();
    for (i, p) in h.params.iter().enumerate() {
        match plan.params.iter().find(|x| x.from == Some(i)) {
            Some(x) if x.name.to_lowercase() != p.name.to_lowercase() => {
                if !used(&x.name).is_empty() && !h.params.iter().any(|o| o.name.to_lowercase() == x.name.to_lowercase()) {
                    return Err(format!("В методе уже есть имя «{}», выберите для параметра другое", x.name));
                }
                edits.extend(used(&p.name).into_iter().map(|k| (t[k].at, t[k].end, x.name.clone())));
            }
            Some(_) => {}
            None => {
                let l: Vec<String> = used(&p.name).iter().take(5).map(|k| (t[*k].line + 1).to_string()).collect();
                if !l.is_empty() {
                    notes.push(format!("Убранный параметр «{}» ещё используется в самом методе, строки: {}", p.name, l.join(", ")));
                }
            }
        }
    }
    let mut own = 0;
    for i in 0..t.len() {
        if t[i].k == K::Text && named(&text[t[i].at..t[i].end], &low, "") {
            notes.push(format!("Строка {}: имя метода стоит в кавычках, проверьте этот вызов сами", t[i].line + 1));
        }
        if i == h.at || t[i].low != low || t[i].k != K::Word || !sign(&t, i + 1, "(") {
            continue;
        }
        // Своё имя после точки чужое, кроме «ЭтотОбъект.» и имени самого модуля.
        if sign(&t, i.wrapping_sub(1), ".") && !(i > 1 && (word(&t, i - 2, &["этотобъект", "этаформа", "thisobject", "thisform"]) || title.strip_prefix("Общий модуль ").is_some_and(|n| t[i - 2].low == n.to_lowercase()))) {
            continue;
        }
        let Some(c) = close(&t, i + 1) else { notes.push(format!("Строка {}: вызов не закончен, исправьте его сами", t[i].line + 1)); continue };
        let (args, n) = arguments(&split(text, &t, i + 1, c), &h.params, &plan.params);
        notes.extend(n.into_iter().map(|n| format!("Строка {}: {n}", t[i].line + 1)));
        own += 1;
        edits.push((t[i].at, t[i].end, plan.name.clone()));
        edits.push((t[i + 1].end, t[c].at, glue(&args, &text[t[i + 1].end..t[c].at])));
    }
    let new = nested(text, &t, edits, &h, &plan);
    let (mut others, mut partial, mut searched) = (vec![], false, false);
    if h.export && let Some(root) = root {
        searched = true;
        (others, partial) = outside(root, title, &h, &plan)?;
    }
    Ok(json!({"hunks": crate::window::hunks(&patch::diff(text, &new)), "own": own, "notes": notes, "others": others, "partial": partial, "searched": searched, "export": h.export}))
}

/// Вызов бывает внутри вызова: внутренний правим первым, затем внешний уже по новому тексту.
fn nested(text: &str, t: &[Tok], mut edits: Vec<(usize, usize, String)>, h: &Head, plan: &Plan) -> String {
    edits.sort_by_key(|e| (e.0, std::cmp::Reverse(e.1)));
    let crossed = edits.windows(2).any(|w| w[1].0 < w[0].1);
    if !crossed {
        let (mut out, mut at) = (String::with_capacity(text.len()), 0);
        for (a, b, s) in &edits {
            out.push_str(&text[at..*a]);
            out.push_str(s);
            at = *b;
        }
        return out + &text[at..];
    }
    fn part(text: &str, t: &[Tok], from: usize, to: usize, flat: &[(usize, usize, String)], h: &Head, plan: &Plan) -> String {
        let (mut out, mut at, mut i) = (String::new(), from, t.partition_point(|x| x.at < from));
        while i < t.len() && t[i].end <= to {
            if let Some(e) = flat.iter().find(|e| e.0 == t[i].at && e.1 == t[i].end) {
                out.push_str(&text[at..t[i].at]);
                out.push_str(&e.2);
                at = t[i].end;
                if i != h.at && t[i].low == h.name.to_lowercase() && sign(t, i + 1, "(") && let Some(c) = close(t, i + 1).filter(|c| t[*c].end <= to) {
                    let raw = split(text, t, i + 1, c);
                    let inner: Vec<String> = raw.iter().map(|a| { let s = a.as_ptr() as usize - text.as_ptr() as usize; part(text, t, s, s + a.len(), flat, h, plan) }).collect();
                    let args = arguments(&inner.iter().map(String::as_str).collect::<Vec<_>>(), &h.params, &plan.params).0;
                    out.push_str(&text[at..t[i + 1].end]);
                    out.push_str(&glue(&args, &text[t[i + 1].end..t[c].at]));
                    at = t[c].at;
                    i = c;
                    continue;
                }
            } else if i == h.open {
                out.push_str(&text[at..t[i].end]);
                out.push_str(&glue(&plan.params.iter().map(title_of).collect::<Vec<_>>(), &text[t[h.open].end..t[h.close].at]));
                at = t[h.close].at;
                i = h.close;
                continue;
            }
            i += 1;
        }
        out + &text[at..to]
    }
    let words: Vec<_> = edits.into_iter().filter(|e| t.iter().any(|x| x.at == e.0 && x.end == e.1 && x.k == K::Word)).collect();
    part(text, t, 0, text.len(), &words, h, plan)
}

/// Имя метода в кавычках: «Метод» или «Модуль.Метод», так его зовут фоновые задания и описания оповещений.
fn named(s: &str, low: &str, module: &str) -> bool {
    let s = s.trim_matches('"').trim().to_lowercase();
    s == *low && module.is_empty() || !module.is_empty() && s == format!("{}.{low}", module.to_lowercase())
}

fn outside(root: &Path, title: &str, h: &Head, plan: &Plan) -> Result<(Vec<Value>, bool), String> {
    const MAX: usize = 4000;
    let low = h.name.to_lowercase();
    let who = owner(title, Some(root));
    let found = find::search(root, &h.name, "", find::How::parse("word code"), MAX)?;
    let partial = found.partial || found.total > found.list.len();
    let files: std::collections::BTreeSet<String> = found.list.into_iter().map(|x| x.path).collect();
    let mut out = vec![];
    for path in &files {
        let name = audit::title(path);
        if name == title {
            continue;
        }
        let Ok(text) = project::read(&root.join(path)) else { continue };
        let t = lex(&text).0;
        let mine = t.iter().enumerate().any(|(i, x)| x.low == low && word(&t, i.wrapping_sub(1), &BEGIN));
        for i in 0..t.len() {
            let mut add = |from: usize, to: usize, after: Option<String>, sure: bool, note: String| out.push(json!({"path": path, "title": name, "line": t[i].line, "before": text[from..to].to_owned(), "after": after, "sure": sure, "note": note}));
            if t[i].k == K::Text {
                if let Owner::Common(m, _) = &who && named(&text[t[i].at..t[i].end], &low, m) {
                    add(t[i].at, t[i].end, None, false, "метод вызывается по имени, параметры передаются отдельно".into());
                }
                continue;
            }
            if t[i].low != low || t[i].k != K::Word || !sign(&t, i + 1, "(") || word(&t, i.wrapping_sub(1), &BEGIN) {
                continue;
            }
            let dot = sign(&t, i.wrapping_sub(1), ".");
            let left = |n: usize| i.checked_sub(n).map_or("", |k| t[k].low.as_str());
            let (from, sure) = match &who {
                Owner::Common(m, global) => {
                    if dot && left(2) == m.to_lowercase() && left(3) != "." { (i - 2, true) } else if !dot && *global && !mine { (i, true) } else { continue }
                }
                Owner::Manager(m, n) => {
                    if dot && left(2) == n.to_lowercase() && left(4) == m.to_lowercase() { (i - 4, true) } else if dot && left(3) != "." && !project_module(root, left(2)) { (i - 2, false) } else { continue }
                }
                // Объект лежит в переменной: чей это метод, по тексту не понять.
                Owner::Other => if dot && !project_module(root, left(2)) { (i - 1, false) } else { continue },
            };
            let Some(c) = close(&t, i + 1) else { add(t[from].at, t[i].end, None, false, "вызов не закончен".into()); continue };
            let (args, notes) = arguments(&split(&text, &t, i + 1, c), &h.params, &plan.params);
            let after = format!("{}{}({})", &text[t[from].at..t[i].at], plan.name, glue(&args, &text[t[i + 1].end..t[c].at]));
            if after == text[t[from].at..t[c].end] {
                continue;
            }
            let note = if sure { String::new() } else { "метод с таким именем есть и у других объектов, проверьте, что вызван ваш".into() };
            add(t[from].at, t[c].end, Some(after), sure && notes.is_empty(), [&notes[..], &[note]].concat().into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join("; "));
        }
    }
    if let Owner::Common(m, _) = &who {
        out.extend(described(root, m, &h.name));
    }
    out.sort_by_key(|v| v["sure"] != true);
    Ok((out, partial))
}

fn project_module(root: &Path, low: &str) -> bool {
    !low.is_empty() && project::ready(root).is_some_and(|i| i.find("ОбщийМодуль", low).is_some())
}

/// Подписки на события и регламентные задания называют метод в своём описании.
fn described(root: &Path, module: &str, name: &str) -> Vec<Value> {
    let want = format!("commonmodule.{}.{}", module.to_lowercase(), name.to_lowercase());
    let mut out = vec![];
    for (dir, kind) in [("EventSubscriptions", "Подписка на событие"), ("ScheduledJobs", "Регламентное задание")] {
        for e in std::fs::read_dir(root.join(dir)).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "xml")) {
            if project::read(&e.path()).is_ok_and(|x| x.to_lowercase().contains(&format!(">{want}<"))) {
                let n = e.path().file_stem().unwrap_or_default().to_string_lossy().into_owned();
                out.push(json!({"path": "", "title": format!("{kind} {n}"), "line": 0, "before": format!("{module}.{name}"), "after": null, "sure": false, "note": "метод указан в описании, его параметры задаёт платформа"}));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const M: &str = "// Курс\nФункция Курс(Валюта, Знач Дата = Неопределено, Точность = 4) Экспорт\n\tВозврат Найти(Валюта, Дата);\nКонецФункции\n\nПроцедура Б()\n\tА = Курс(Курс(Х, , 2), ТекущаяДата());\n\tВ.Курс(1);\n\tФ(\"Курс\");\nКонецПроцедуры\n";

    fn plan(name: &str, l: &[(&str, Option<&str>, Option<usize>, &str)]) -> String {
        json!({"name": name, "params": l.iter().map(|(n, d, f, v)| json!({"name": n, "default": d, "from": f, "fill": v})).collect::<Vec<_>>()}).to_string()
    }

    fn applied(text: &str, v: &Value) -> String {
        let mut l: Vec<String> = text.split('\n').map(str::to_owned).collect();
        for h in v["hunks"].as_array().unwrap().iter().rev() {
            let at = h["at"].as_u64().unwrap() as usize;
            l.splice(at..at + h["old"].as_array().unwrap().len(), h["new"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_owned()));
        }
        l.join("\n")
    }

    #[test]
    fn reads_head() {
        let v = head(M, 2).unwrap();
        assert_eq!((&v["name"], &v["export"], &v["params"][1]), (&json!("Курс"), &json!(true), &json!({"name": "Дата", "val": true, "default": "Неопределено", "from": 1, "fill": ""})));
        assert!(head(M, 4).is_err());
    }

    #[test]
    fn rewrites_own_module() {
        // Точность стала второй, добавлен обязательный параметр, Дата убрана из конца.
        let p = plan("КурсВалюты", &[("Валюта", None, Some(0), ""), ("Организация", None, None, "Орг"), ("Точность", Some("4"), Some(2), "")]);
        let v = look(M, "", 1, &p, None).unwrap();
        let t = applied(M, &v);
        assert!(t.contains("Функция КурсВалюты(Валюта, Организация, Точность = 4) Экспорт"), "{t}");
        assert!(t.contains("\tА = КурсВалюты(КурсВалюты(Х, Орг, 2), Орг);"), "{t}");
        assert!(t.contains("В.Курс(1)"), "{t}");
        let notes = v["notes"].to_string();
        assert!(notes.contains("Дата» ещё используется") && notes.contains("пропадёт вызов ТекущаяДата()") && notes.contains("в кавычках"), "{notes}");
    }

    #[test]
    fn keeps_old_default() {
        let p = plan("Курс", &[("Валюта", None, Some(0), ""), ("День", Some("'00010101'"), Some(1), ""), ("Точность", Some("4"), Some(2), "")]);
        let t = applied(M, &look(M, "", 1, &p, None).unwrap());
        assert!(t.contains("Найти(Валюта, День)") && t.contains("Курс(Курс(Х, Неопределено, 2), ТекущаяДата())"), "{t}");
        assert!(look(M, "", 1, &plan("Курс", &[("Валюта", None, Some(0), ""), ("валюта", None, None, "")]), None).unwrap_err().contains("дважды"));
        assert!(look(M, "", 1, &plan("Б", &[]), None).unwrap_err().contains("уже есть"));
    }

    #[test]
    fn finds_calls_in_dump() {
        let _alone = crate::meta::tests::alone();
        let root = crate::meta::tests::sample("calls");
        let put = |p: &str, t: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        put("CommonModules/Курсы/Ext/Module.bsl", M);
        put("CommonModules/Другой/Ext/Module.bsl", "Процедура П()\n\tХ = Курсы.Курс(\n\t\tВалюта,\n\t\tДата);\n\t// Курсы.Курс(1)\n\tФ(\"Курсы.Курс\");\n\tЧужой.Курс(1);\nКонецПроцедуры\n");
        put("ScheduledJobs/Загрузка.xml", "<MethodName>CommonModule.Курсы.Курс</MethodName>");
        let p = plan("Курс", &[("Организация", None, None, "Орг"), ("Валюта", None, Some(0), ""), ("Дата", Some("Неопределено"), Some(1), ""), ("Точность", Some("4"), Some(2), "")]);
        let v = look(M, "Общий модуль Курсы", 1, &p, Some(&root)).unwrap();
        let l = v["others"].as_array().unwrap();
        assert_eq!(l.len(), 3, "{l:?}");
        assert_eq!((&l[0]["after"], &l[0]["sure"], &l[0]["line"]), (&json!("Курсы.Курс(Орг,\n\t\tВалюта,\n\t\tДата)"), &json!(true), &json!(1)));
        assert!(l[1..].iter().all(|x| x["sure"] == false && x["after"].is_null()));
        std::fs::remove_dir_all(root).unwrap();
    }
}
