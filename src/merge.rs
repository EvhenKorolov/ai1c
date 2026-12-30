//! Расширения конфигурации: что они перехватывают, где спорят с конфигурацией и между собой,
//! как будет выглядеть общий код. Исходные файлы не меняются, результат пишется в новую папку.
use crate::{audit, patch, project};
use regex::Regex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hook {
    Before,
    After,
    Around,
    Control,
}

impl Hook {
    fn title(self) -> &'static str {
        match self {
            Hook::Before => "Перед",
            Hook::After => "После",
            Hook::Around => "Вместо",
            Hook::Control => "Изменение и контроль",
        }
    }
    /// Такой перехват ставит на место типового кода свой.
    fn whole(self) -> bool {
        matches!(self, Hook::Around | Hook::Control)
    }
}

static HOOK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)^\s*&\s*(Перед|Before|После|After|Вместо|Around|ИзменениеИКонтроль|ChangeAndValidate)\s*\(\s*"([^"]+)"\s*\)"#).unwrap());
static PROCEED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(ПродолжитьВызов|ProceedWithCall)(\s*\()").unwrap());
static LEAVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(^|[^\p{L}\p{N}_.])(Возврат|Return)($|[^\p{L}\p{N}_])").unwrap());
static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<Name>([^<]*)</Name>").unwrap());

/// Метод с разобранным заголовком. Строки считаются от начала модуля.
#[derive(Clone, Debug)]
struct Part {
    name: String,
    from: usize,
    /// Первая и последняя строки заголовка.
    head: (usize, usize),
    to: usize,
    params: Vec<String>,
    function: bool,
    export: bool,
    hook: Option<(Hook, String)>,
}

fn parts(text: &str) -> Vec<Part> {
    let lines: Vec<&str> = text.lines().collect();
    patch::methods(text).into_iter().filter_map(|m| {
        let a = (m.from..m.to).find(|i| { let t = lines[*i].trim_start(); !t.starts_with("//") && !t.starts_with('&') && !t.is_empty() })?;
        let mut depth = 0i32;
        let mut b = a;
        // Скобки в значениях по умолчанию встречаются только внутри строк.
        'found: for (i, l) in lines.iter().enumerate().take(m.to).skip(a) {
            let mut quoted = false;
            for c in l.chars() {
                match c {
                    '"' => quoted = !quoted,
                    '(' if !quoted => depth += 1,
                    ')' if !quoted => {
                        depth -= 1;
                        if depth == 0 {
                            b = i;
                            break 'found;
                        }
                    }
                    _ => {}
                }
            }
        }
        let head = lines[a..=b].join(" ");
        let inside = head.find('(').zip(head.rfind(')')).filter(|(x, y)| x < y).map_or("", |(x, y)| &head[x + 1..y]);
        let params = split(inside).into_iter().filter_map(|p| p.split('=').next().unwrap_or("").split_whitespace().last().map(str::to_owned)).collect();
        let low = head.to_lowercase();
        let tail = head.rfind(')').map_or("", |i| &head[i..]).to_lowercase();
        let hook = lines[m.from..a].iter().find_map(|l| HOOK.captures(l)).map(|c| {
            let k = match c[1].to_lowercase().as_str() { "перед" | "before" => Hook::Before, "после" | "after" => Hook::After, "вместо" | "around" => Hook::Around, _ => Hook::Control };
            (k, c[2].to_owned())
        });
        Some(Part { name: m.name, from: m.from, head: (a, b), to: m.to, params, function: low.contains("функция ") || low.contains("function "), export: tail.contains("экспорт") || tail.contains("export"), hook })
    }).collect()
}

/// Параметры через запятую, запятые внутри строк не считаются.
fn split(t: &str) -> Vec<String> {
    let (mut out, mut one, mut quoted) = (vec![], String::new(), false);
    for c in t.chars() {
        match c {
            '"' => { quoted = !quoted; one.push(c) }
            ',' if !quoted => out.push(std::mem::take(&mut one)),
            _ => one.push(c),
        }
    }
    if !one.trim().is_empty() || !out.is_empty() {
        out.push(one);
    }
    out
}

/// Правка внутри «ИзменениеИКонтроль»: сколько строк прежнего кода убрать и что вставить.
#[derive(Debug, PartialEq, Clone, Default)]
struct Op {
    at: usize,
    cut: usize,
    add: Vec<String>,
}

/// Прежний типовой код и правки к нему.
fn controlled(body: &[&str]) -> (Vec<String>, Vec<Op>) {
    let (mut old, mut ops, mut mode): (Vec<String>, Vec<Op>, u8) = (vec![], vec![], 0);
    for l in body {
        let t = l.trim().to_lowercase().replace("# ", "#");
        let mark = |w: &[&str]| w.iter().any(|w| t == *w || t.starts_with(&format!("{w} ")) || t.starts_with(&format!("{w}//")));
        if mark(&["#вставка", "#insert"]) || mark(&["#удаление", "#delete"]) {
            mode = if mark(&["#вставка", "#insert"]) { 1 } else { 2 };
            // Соседние удаление и вставка это одна замена.
            if ops.last().is_none_or(|o| o.at + o.cut != old.len()) {
                ops.push(Op { at: old.len(), ..Default::default() });
            }
        } else if mark(&["#конецвставки", "#endinsert", "#конецудаления", "#enddelete"]) {
            mode = 0;
        } else {
            match mode {
                1 => ops.last_mut().unwrap().add.push((*l).to_owned()),
                2 => { ops.last_mut().unwrap().cut += 1; old.push((*l).to_owned()) }
                _ => old.push((*l).to_owned()),
            }
        }
    }
    (old, ops)
}

struct Moved {
    /// Чистый код для конфигурации и код с метками для расширения.
    plain: Vec<String>,
    marked: Vec<String>,
    conflicts: usize,
    changed: bool,
}

/// Перенести правки расширения на нынешний типовой код.
fn moved(old: &[String], ops: &[Op], now: &[&str]) -> Moved {
    let hunks = patch::diff(&old.join("\n"), &now.join("\n"));
    let own = |l: &[&str]| l.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    let (mut plain, mut marked, mut at, mut conflicts) = (vec![], vec![], 0usize, 0);
    for op in ops {
        let end = op.at + op.cut;
        let clash = hunks.iter().find(|h| { let e = h.at + h.old.len(); h.at < end && op.at < e || h.old.is_empty() && h.at == op.at && op.cut == 0 || op.cut == 0 && h.at < op.at && op.at < e });
        let shift = |i: usize, upto: bool| hunks.iter().filter(|h| h.at + h.old.len() <= i && (upto || h.at < i || !h.old.is_empty())).fold(i as isize, |s, h| s + h.new.len() as isize - h.old.len() as isize).max(0) as usize;
        if let Some(h) = clash {
            conflicts += 1;
            let stop = (shift(h.at, false) + h.new.len()).clamp(at, now.len());
            let note: Vec<String> = std::iter::once("// КОНФЛИКТ: конфигурация изменила это место. Код расширения:".to_owned())
                .chain(op.add.iter().map(|l| format!("// {}", l.trim_end())))
                .chain((op.cut > 0).then(|| format!("// Расширение убирало строк: {}", op.cut)))
                .chain(["// КОНЕЦ КОНФЛИКТА".to_owned()]).collect();
            for v in [&mut plain, &mut marked] {
                v.extend(own(&now[at..stop]));
                v.extend(note.iter().cloned());
            }
            at = stop;
            continue;
        }
        let from = shift(op.at, true).clamp(at, now.len());
        let to = (from + op.cut).min(now.len());
        plain.extend(own(&now[at..from]));
        marked.extend(own(&now[at..from]));
        plain.extend(op.add.iter().cloned());
        if op.cut > 0 {
            marked.push("#Удаление".into());
            marked.extend(own(&now[from..to]));
            marked.push("#КонецУдаления".into());
        }
        if !op.add.is_empty() {
            marked.push("#Вставка".into());
            marked.extend(op.add.iter().cloned());
            marked.push("#КонецВставки".into());
        }
        at = to;
    }
    plain.extend(own(&now[at..]));
    marked.extend(own(&now[at..]));
    Moved { plain, marked, conflicts, changed: !hunks.is_empty() }
}

/// Замечание к одному месту. Важность: 1 спор, 2 проверить, 3 к сведению, 0 всё подходит.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub level: u8,
    pub ext: String,
    pub rel: String,
    pub line: usize,
    pub kind: String,
    pub target: String,
    pub text: String,
}

/// Сверить перехваты одного модуля с типовым.
fn check(ext: &str, rel: &str, base: Option<&str>, text: &str) -> Vec<Row> {
    let own = parts(text);
    let theirs = base.map(parts).unwrap_or_default();
    let (lines, now): (Vec<&str>, Vec<&str>) = (text.lines().collect(), base.unwrap_or("").lines().collect());
    let mut out = vec![];
    for m in &own {
        let mut row = |level, kind: &str, target: &str, text: String| out.push(Row { level, ext: ext.into(), rel: rel.into(), line: m.head.0, kind: kind.into(), target: target.into(), text });
        let Some((hook, target)) = &m.hook else {
            if theirs.iter().any(|t| t.name.to_lowercase() == m.name.to_lowercase()) {
                row(1, "Свой метод", &m.name, "Метод с таким именем уже есть в этом модуле конфигурации".into());
            }
            continue;
        };
        let k = hook.title();
        let Some(t) = theirs.iter().find(|t| t.name.to_lowercase() == target.to_lowercase()) else {
            row(1, k, target, if base.is_none() { "Такого модуля в конфигурации нет" } else { "В модуле конфигурации такого метода больше нет" }.into());
            continue;
        };
        if t.function != m.function {
            row(1, k, target, format!("В конфигурации это {}, а в расширении {}", if t.function { "функция" } else { "процедура" }, if m.function { "функция" } else { "процедура" }));
            continue;
        }
        if t.params.len() != m.params.len() {
            row(1, k, target, format!("Параметров в конфигурации {}, в расширении {}", t.params.len(), m.params.len()));
            continue;
        }
        match hook {
            Hook::Before | Hook::After if m.function => row(1, k, target, "Для функций 1С допускает только «Вместо» и «Изменение и контроль»".into()),
            Hook::Before | Hook::After => row(0, k, target, "Подходит".into()),
            Hook::Around if PROCEED.is_match(&lines[m.head.1 + 1..m.to].join("\n")) => row(0, k, target, "Подходит, типовой код выполняется через ПродолжитьВызов".into()),
            Hook::Around => row(2, k, target, "Типовой код не выполняется: после обновления сравните его с заменой вручную".into()),
            Hook::Control => {
                let (old, ops) = controlled(&lines[m.head.1 + 1..m.to.saturating_sub(1).max(m.head.1 + 1)]);
                let r = moved(&old, &ops, &now[t.head.1 + 1..t.to.saturating_sub(1).max(t.head.1 + 1)]);
                if r.conflicts > 0 {
                    row(1, k, target, format!("Конфигурация изменила те же строки, что и расширение. Мест: {}", r.conflicts));
                } else if r.changed {
                    row(2, k, target, "Типовой код изменился. Правки расширения переносятся без споров, но текст в расширении нужно обновить".into());
                } else {
                    row(0, k, target, "Подходит, типовой код не менялся".into());
                }
            }
        }
    }
    out
}

/// Модуль расширения, в котором «Изменение и контроль» подогнаны под нынешнюю конфигурацию.
fn refresh(base: &str, text: &str) -> String {
    let now: Vec<&str> = base.lines().collect();
    let theirs = parts(base);
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    for m in parts(text).iter().rev() {
        let Some((Hook::Control, target)) = &m.hook else { continue };
        let Some(t) = theirs.iter().find(|t| t.name.to_lowercase() == target.to_lowercase()) else { continue };
        let (a, b) = (m.head.1 + 1, m.to.saturating_sub(1).max(m.head.1 + 1));
        let body: Vec<&str> = lines[a..b].iter().map(String::as_str).collect();
        let (old, ops) = controlled(&body);
        let r = moved(&old, &ops, &now[t.head.1 + 1..t.to.saturating_sub(1).max(t.head.1 + 1)]);
        if r.changed {
            lines.splice(a..b, r.marked);
        }
    }
    lines.join("\n") + if text.ends_with('\n') { "\n" } else { "" }
}

/// Заменить имя метода в заголовке.
fn renamed(line: &str, from: &str, to: &str) -> String {
    Regex::new(&format!(r"(?i)(^|[^\p{{L}}\p{{N}}_]){}(\s*\()", regex::escape(from))).unwrap().replace(line, format!("${{1}}{to}${{2}}")).into_owned()
}

fn free(name: String, text: &str) -> String {
    let low = text.to_lowercase();
    (1..).map(|i| if i == 1 { name.clone() } else { format!("{name}{i}") }).find(|n| !low.contains(&format!("{}(", n.to_lowercase()))).unwrap()
}

/// Влить модуль расширения в модуль конфигурации обычным кодом, без перехватов.
fn melt(base: &str, ext: &str, text: &str) -> String {
    let src: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = base.lines().map(str::to_owned).collect();
    let mut tail: Vec<String> = vec![];
    let mut own = parts(text);
    let keep = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    // Сначала замены кода, потом добавки до и после него.
    own.sort_by_key(|m| match m.hook { Some((h, _)) if h.whole() => 0, Some(_) => 1, None => 2 });
    for m in &own {
        let now = out.join("\n");
        let body = &src[(m.head.1 + 1).min(m.to)..m.to.saturating_sub(1).max((m.head.1 + 1).min(m.to))];
        let theirs = m.hook.as_ref().and_then(|(h, t)| parts(&now).into_iter().find(|p| p.name.to_lowercase() == t.to_lowercase()).map(|p| (*h, p)));
        let Some((hook, t)) = theirs else {
            // Свой метод расширения либо перехват того, чего уже нет: код не теряем.
            if let Some((h, target)) = &m.hook {
                tail.push(format!("// КОНФЛИКТ: перехват «{}» для {target}, но такого метода в модуле нет", h.title()));
            }
            tail.extend(src[m.from..m.to].iter().filter(|l| !HOOK.is_match(l)).map(|l| (*l).to_owned()));
            tail.push(String::new());
            continue;
        };
        let (a, b) = (t.head.1 + 1, t.to.saturating_sub(1).max(t.head.1 + 1));
        let calls = |name: &str| format!("\t{name}({});", t.params.join(", "));
        // Прежний типовой метод под новым именем, без описания и экспорта.
        let original = |name: &str| {
            let mut v: Vec<String> = out[t.from..t.to].iter().enumerate().filter(|(i, l)| t.from + i >= t.head.0 || !l.trim_start().starts_with("//")).map(|(_, l)| l.clone()).collect();
            if let Some(h) = v.iter_mut().find(|l| !l.trim_start().starts_with('&')) {
                *h = renamed(h, &t.name, name);
            }
            let end = v.iter().position(|l| l.contains(')')).unwrap_or(0);
            v[end] = Regex::new(r"(?i)\)\s*(экспорт|export)\s*$").unwrap().replace(v[end].trim_end(), ")").into_owned();
            v.push(String::new());
            v
        };
        match hook {
            Hook::Control => {
                let (old, ops) = controlled(body);
                let body: Vec<&str> = out[a..b].iter().map(String::as_str).collect();
                let new = moved(&old, &ops, &body).plain;
                out.splice(a..b, new);
            }
            Hook::Around => {
                let mut new = keep(&src[m.head.0..=m.head.1]);
                new[0] = renamed(&new[0], &m.name, &t.name);
                if t.export && !m.export {
                    let l = new.last_mut().unwrap();
                    *l = format!("{} Экспорт", l.trim_end());
                }
                let joined = body.join("\n");
                let mut first = vec![];
                if PROCEED.is_match(&joined) {
                    let name = free(format!("{}_Исходный", t.name), &now);
                    first = original(&name);
                    new.extend(PROCEED.replace_all(&joined, format!("{name}${{2}}")).lines().map(str::to_owned));
                } else {
                    new.extend(keep(body));
                }
                out.splice(t.head.0..b, new);
                out.splice(t.from..t.from, first);
            }
            Hook::Before | Hook::After => {
                let leaves = out[a..b].iter().any(|l| LEAVE.is_match(l.split("//").next().unwrap_or("")));
                if hook == Hook::Before {
                    let at = (a..b).rev().find(|i| { let t = out[*i].trim_start().to_lowercase(); t.starts_with("перем ") || t.starts_with("var ") }).map_or(a, |i| i + 1);
                    out.insert(at, calls(&m.name));
                } else if leaves {
                    // Возврат внутри типового кода пропустил бы добавку: зовём его отдельным методом.
                    let name = free(format!("{}_Исходный", t.name), &now);
                    let first = original(&name);
                    out.splice(a..b, [calls(&name), calls(&m.name)]);
                    out.splice(t.from..t.from, first);
                } else {
                    out.insert(b, calls(&m.name));
                }
                tail.extend(src[m.from..m.to].iter().filter(|l| !HOOK.is_match(l)).map(|l| (*l).to_owned()));
                tail.push(String::new());
            }
        }
    }
    // Переменные модуля должны стоять до методов.
    let vars: Vec<String> = outside(&src, &own).0;
    if !tail.is_empty() {
        let place = parts(&out.join("\n")).last().map_or(out.len(), |p| p.to);
        let title: String = ext.chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
        let mut block = vec![String::new(), format!("#Область {title}"), String::new()];
        block.extend(tail);
        block.push("#КонецОбласти".into());
        out.splice(place..place, block);
    }
    if !vars.is_empty() {
        let at = parts(&out.join("\n")).first().map_or(0, |p| p.from);
        out.splice(at..at, vars.into_iter().chain([String::new()]));
    }
    out.join("\n") + "\n"
}

/// Строки вне методов: переменные модуля и прочий код.
fn outside(src: &[&str], own: &[Part]) -> (Vec<String>, usize) {
    let (mut vars, mut rest) = (vec![], 0);
    for (i, l) in src.iter().enumerate().filter(|(i, _)| !own.iter().any(|m| (m.from..m.to).contains(i))) {
        let t = l.trim().to_lowercase();
        if t.starts_with("перем ") || t.starts_with("var ") {
            if i > 0 && src[i - 1].trim_start().starts_with('&') {
                vars.push(src[i - 1].to_owned());
            }
            vars.push((*l).to_owned());
        } else if !(t.is_empty() || t.starts_with("//") || t.starts_with('#') || t.starts_with('&')) {
            rest += 1;
        }
    }
    (vars, rest)
}

// ---------- расширения целиком ----------
pub struct Ext {
    pub name: String,
    pub root: PathBuf,
    pub modules: Vec<String>,
}

pub fn is_extension(root: &Path) -> bool {
    project::read(&root.join("Configuration.xml")).is_ok_and(|t| t.contains("<ConfigurationExtensionPurpose>") || t.contains("<ObjectBelonging>Adopted</ObjectBelonging>"))
}

fn files(root: &Path) -> Vec<String> {
    let mut v: Vec<String> = walkdir::WalkDir::new(root).into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| e.path().strip_prefix(root).unwrap_or(e.path()).to_string_lossy().replace('\\', "/")).collect();
    v.sort();
    v
}

pub fn load(root: &Path) -> Result<Ext, String> {
    let head = project::read(&root.join("Configuration.xml")).map_err(|_| "В этой папке нет Configuration.xml. Выгрузите расширение в файлы: в конфигураторе окно «Расширения конфигурации», меню «Конфигурация», «Выгрузить конфигурацию в файлы»".to_owned())?;
    if !is_extension(root) {
        return Err("Это выгрузка обычной конфигурации, а не расширения".into());
    }
    let name = NAMED.captures(&head).map_or_else(|| "Расширение".into(), |c| c[1].to_owned());
    Ok(Ext { name, root: root.to_owned(), modules: files(root).into_iter().filter(|f| f.ends_with(".bsl")).collect() })
}

fn code(root: &Path, rel: &str) -> Option<String> {
    project::read(&root.join(rel)).ok().map(|t| t.replace('\r', ""))
}

/// Части описания: вид и имя реквизита, формы, табличной части, а заодно и сам кусок.
fn children(xml: &str) -> Vec<(String, String, &str)> {
    let Some((a, b)) = xml.find("<ChildObjects>").map(|a| a + "<ChildObjects>".len()).zip(xml.rfind("</ChildObjects>")).filter(|(a, b)| a < b) else { return vec![] };
    let body = &xml[a..b];
    let mut out = vec![];
    let mut at = 0;
    while let Some(p) = body[at..].find('<').map(|p| at + p) {
        let tag: String = body[p + 1..].chars().take_while(|c| c.is_alphanumeric() || *c == ':' || *c == '_').collect();
        if tag.is_empty() {
            break;
        }
        let open = body[p..].find('>').map_or(body.len(), |e| p + e + 1);
        let mut end = open;
        if !body[p..open].ends_with("/>") {
            // Табличная часть содержит реквизиты, поэтому такие же теги внутри считаем.
            let (first, last) = (format!("<{tag}"), format!("</{tag}>"));
            let mut depth = 1;
            while depth > 0 {
                let Some(c) = body[end..].find(&last).map(|c| end + c) else { return out };
                depth += body[end..c].match_indices(&first).filter(|(i, _)| body[end + i + first.len()..].starts_with([' ', '>'])).count();
                depth -= 1;
                end = c + last.len();
            }
        }
        let piece = &body[p..end];
        let name = NAMED.captures(piece).map_or_else(|| body[open..end].split('<').next().unwrap_or("").trim().to_owned(), |c| c[1].to_owned());
        out.push((tag, name, piece));
        at = end;
    }
    out
}

const ADOPTED: &str = "<ObjectBelonging>Adopted</ObjectBelonging>";

/// Объекты и реквизиты: чего уже нет в конфигурации и что в ней появилось под тем же именем.
fn objects(root: &Path, exts: &[Ext]) -> Vec<Row> {
    let mut out = vec![];
    let mut seen: HashMap<String, String> = HashMap::new();
    for e in exts {
        for (dir, kind) in project::kinds() {
            for f in std::fs::read_dir(e.root.join(dir)).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|x| x == "xml")) {
                let (Some(name), Ok(xml)) = (f.file_stem().map(|n| n.to_string_lossy().into_owned()), project::read(&f)) else { continue };
                let rel = format!("{dir}/{name}.xml");
                let base = project::read(&root.join(&rel)).ok();
                let mut row = |level, target: String, text: String| out.push(Row { level, ext: e.name.clone(), rel: rel.clone(), line: 0, kind: "Объект".into(), target, text });
                let object = format!("{kind}.{name}");
                let adopted = xml.split("<ChildObjects>").next().unwrap_or("").contains(ADOPTED);
                match (&base, adopted) {
                    (None, true) => row(1, object.clone(), "Объект заимствован, но в конфигурации его больше нет".into()),
                    (Some(_), false) => row(1, object.clone(), "Объект расширения с таким же именем уже есть в конфигурации".into()),
                    (None, false) => {
                        if let Some(other) = seen.insert(object.to_lowercase(), e.name.clone()) {
                            row(1, object.clone(), format!("Такой же объект добавляет расширение {other}"));
                        } else {
                            row(3, object.clone(), "Новый объект: при вливании в конфигурацию добавьте его в конфигураторе".into());
                        }
                    }
                    _ => {}
                }
                let theirs: BTreeSet<(String, String)> = base.as_deref().map(children).unwrap_or_default().into_iter().map(|c| (c.0, c.1.to_lowercase())).collect();
                for (tag, part, piece) in children(&xml) {
                    if !adopted || base.is_none() || !piece.contains("<Name>") {
                        continue;
                    }
                    let there = theirs.contains(&(tag, part.to_lowercase()));
                    // Признак самого реквизита стоит в его свойствах, до вложенных частей.
                    match (piece.split("<ChildObjects>").next().unwrap_or("").contains(ADOPTED), there) {
                        (true, false) => row(1, format!("{object}.{part}"), "Заимствованного реквизита в конфигурации больше нет".into()),
                        (false, true) => row(1, format!("{object}.{part}"), "Реквизит с таким именем появился в конфигурации".into()),
                        (false, false) => if let Some(other) = seen.insert(format!("{object}.{part}").to_lowercase(), e.name.clone()) { row(1, format!("{object}.{part}"), format!("Такой же реквизит добавляет расширение {other}")) },
                        _ => {}
                    }
                }
            }
        }
    }
    out
}

/// Все замечания по выбранным расширениям.
pub fn report(root: &Path, exts: &[Ext]) -> Vec<Row> {
    let mut out = objects(root, exts);
    // Кто уже перехватил этот метод и кто добавил такой же.
    let mut taken: HashMap<(String, String), Vec<(String, Hook)>> = HashMap::new();
    let mut named: HashMap<(String, String), String> = HashMap::new();
    for e in exts {
        for rel in &e.modules {
            let Some(text) = code(&e.root, rel) else { continue };
            let base = code(root, rel);
            // Модуль нового объекта сравнивать не с чем, но перехватов в нём и не бывает.
            out.extend(check(&e.name, rel, base.as_deref(), &text));
            let own = parts(&text);
            if outside(&text.lines().collect::<Vec<_>>(), &own).1 > 0 {
                out.push(Row { level: 2, ext: e.name.clone(), rel: rel.clone(), line: 0, kind: "Модуль".into(), target: "Код вне методов".into(), text: "Код в конце модуля перенесите вручную: порядок его выполнения важен".into() });
            }
            for m in own {
                let mut row = |level, kind: &str, target: &str, text: String| out.push(Row { level, ext: e.name.clone(), rel: rel.clone(), line: m.head.0, kind: kind.into(), target: target.into(), text });
                match &m.hook {
                    Some((h, target)) => {
                        let list = taken.entry((rel.clone(), target.to_lowercase())).or_default();
                        for (other, k) in list.iter().filter(|x| x.0 != e.name) {
                            if h.whole() && k.whole() {
                                row(1, h.title(), target, format!("Расширение {other} тоже заменяет этот метод («{}»)", k.title()));
                            } else if h.whole() || k.whole() {
                                row(2, h.title(), target, format!("Этот метод перехватывает и расширение {other} («{}»): проверьте порядок", k.title()));
                            }
                        }
                        list.push((e.name.clone(), *h));
                    }
                    None => {
                        if let Some(other) = named.insert((rel.clone(), m.name.to_lowercase()), e.name.clone()).filter(|o| *o != e.name) {
                            row(1, "Свой метод", &m.name, format!("Метод с таким именем есть и в расширении {other}"));
                        }
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| (if a.level == 0 { 9 } else { a.level }, &a.rel, a.line).cmp(&(if b.level == 0 { 9 } else { b.level }, &b.rel, b.line)));
    out
}

/// Код модуля после слияния. `how`: plain в конфигурацию, ext обновлённое расширение, one одно расширение из нескольких.
fn module(root: &Path, exts: &[Ext], rel: &str, how: &str) -> Option<(String, String)> {
    let base = code(root, rel);
    let texts: Vec<(&Ext, String)> = exts.iter().filter(|e| e.modules.iter().any(|m| m == rel)).filter_map(|e| Some((e, code(&e.root, rel)?))).collect();
    let first = texts.first()?.1.clone();
    match how {
        "plain" => {
            let start = base.unwrap_or_default();
            let new = texts.iter().fold(start.clone(), |now, (e, t)| if now.trim().is_empty() && parts(t).iter().all(|m| m.hook.is_none()) { t.clone() } else { melt(&now, &e.name, t) });
            Some((start, new))
        }
        "ext" => Some((first.clone(), base.map_or(first.clone(), |b| refresh(&b, &first)))),
        _ => Some((first, texts.into_iter().map(|(e, t)| {
            let t = base.as_deref().map_or(t.clone(), |b| refresh(b, &t));
            format!("// Расширение {}\n{}\n", e.name, t.trim_end())
        }).collect::<Vec<_>>().join("\n"))),
    }
}

fn chosen(list: &str) -> Result<Vec<Ext>, String> {
    let v: Vec<Ext> = list.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| load(Path::new(l)).map_err(|e| format!("{l}: {e}"))).collect::<Result<_, _>>()?;
    if v.is_empty() { Err("Добавьте хотя бы одно расширение".into()) } else { Ok(v) }
}

/// Ответ странице: сами расширения и список мест.
pub fn page(root: &Path, list: &str) -> Result<Value, String> {
    let exts = chosen(list)?;
    let rows = report(root, &exts);
    let count = |l: u8| rows.iter().filter(|r| r.level == l).count();
    Ok(json!({
        "exts": exts.iter().map(|e| json!({"name": e.name, "path": e.root.to_string_lossy(), "modules": e.modules.len()})).collect::<Vec<_>>(),
        "count": [count(0), count(1), count(2), count(3)],
        "list": rows.iter().take(2000).map(|r| json!([r.level, r.ext, audit::title(&r.rel), r.rel, r.line, r.kind, r.target, r.text])).collect::<Vec<_>>(),
        "total": rows.len(),
    }))
}

/// Один модуль до и после слияния, с правками для редактора.
pub fn preview(root: &Path, list: &str, rel: &str, how: &str) -> Result<Value, String> {
    let exts = chosen(list)?;
    let (old, new) = module(root, &exts, rel, how).ok_or("Этот модуль не прочитан")?;
    Ok(json!({"title": format!("Слияние: {}", audit::title(rel)), "text": old, "hunks": crate::window::hunks(&patch::diff(&old, &new))}))
}

/// Выгрузки расширений рядом с выгрузкой конфигурации.
pub fn nearby(root: &Path) -> Vec<String> {
    let places = [root.parent(), Some(root)];
    let mut v: Vec<String> = places.into_iter().flatten().flat_map(|p| std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).take(300)).filter(|p| p != root && p.join("Configuration.xml").is_file() && is_extension(p)).map(|p| p.to_string_lossy().into_owned()).take(12).collect();
    v.sort();
    v
}

/// Дописать в описание части, которых в нём нет.
fn joined(a: &str, b: &str) -> String {
    let have: BTreeSet<(String, String)> = children(a).into_iter().map(|c| (c.0, c.1.to_lowercase())).collect();
    let more: String = children(b).into_iter().filter(|c| !have.contains(&(c.0.clone(), c.1.to_lowercase()))).map(|c| format!("\t{}\n\t\t", c.2)).collect();
    if more.is_empty() {
        a.to_owned()
    } else if let Some(p) = a.rfind("</ChildObjects>") {
        format!("{}{more}{}", &a[..p], &a[p..])
    } else {
        a.replacen("<ChildObjects/>", &format!("<ChildObjects>\n\t\t\t{}\n\t\t</ChildObjects>", more.trim()), 1)
    }
}

/// Записать результат в новую папку внутри `to`. Возвращает её и число изменённых модулей.
pub fn save(root: &Path, list: &str, how: &str, to: &Path) -> Result<(PathBuf, usize), String> {
    let exts = chosen(list)?;
    let title = match how { "plain" => "Модули для конфигурации", "ext" => "Обновлённые расширения", _ => "Общее расширение" };
    let dir = (1..).map(|i| to.join(if i == 1 { title.to_owned() } else { format!("{title} {i}") })).find(|d| !d.exists()).unwrap();
    // Для загрузки в 1С нужны те же BOM и переводы строк, что и в выгрузке.
    let put = |rel: &str, text: &str| -> Result<(), String> {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).and_then(|_| std::fs::write(&p, format!("\u{feff}{}", text.trim_start_matches('\u{feff}').replace('\r', "").replace('\n', "\r\n")))).map_err(|e| format!("Файл не записан: {e}"))
    };
    let copy = |from: &Path, rel: &str| -> Result<(), String> {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).and_then(|_| std::fs::copy(from, &p)).map(drop).map_err(|e| format!("Файл не записан: {e}"))
    };
    let mut done = 0;
    match how {
        "ext" => for e in &exts {
            for f in files(&e.root).iter().filter(|f| *f != "ConfigDumpInfo.xml") {
                let rel = if exts.len() > 1 { format!("{}/{f}", e.name) } else { f.clone() };
                match f.ends_with(".bsl").then(|| module(root, std::slice::from_ref(e), f, "ext")).flatten().filter(|(a, b)| a != b) {
                    Some((_, new)) => { put(&rel, &new)?; done += 1; }
                    None => copy(&e.root.join(f), &rel)?,
                }
            }
        },
        "plain" => {
            let all: BTreeSet<&String> = exts.iter().flat_map(|e| &e.modules).collect();
            for rel in all {
                if let Some((old, new)) = module(root, &exts, rel, how) && old != new {
                    put(rel, &new)?;
                    done += 1;
                }
            }
        }
        _ => {
            let mut from: BTreeMap<String, Vec<&Ext>> = BTreeMap::new();
            exts.iter().for_each(|e| files(&e.root).into_iter().filter(|f| f != "ConfigDumpInfo.xml").for_each(|f| from.entry(f).or_default().push(e)));
            for (f, who) in &from {
                if who.len() < 2 {
                    copy(&who[0].root.join(f), f)?;
                } else if f.ends_with(".bsl") {
                    put(f, &module(root, &exts, f, how).ok_or("Модуль не прочитан")?.1)?;
                    done += 1;
                } else if f.ends_with(".xml") && !f.contains("/Ext/") {
                    let texts: Vec<String> = who.iter().filter_map(|e| project::read(&e.root.join(f)).ok()).collect();
                    put(f, &texts[1..].iter().fold(texts[0].clone(), |a, b| joined(&a, b)))?;
                } else {
                    copy(&who[0].root.join(f), f)?;
                }
            }
        }
    }
    let rows = report(root, &exts);
    let mark = ["Подходит", "Спор", "Проверить", "К сведению"];
    let mut note = format!("Расширения: {}\r\nИсходные файлы не менялись. Перед загрузкой в 1С сделайте копию базы.\r\n\r\n", exts.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", "));
    if how == "one" {
        let twice: Vec<String> = files(&exts[0].root).into_iter().filter(|f| f.contains("/Ext/") && !f.ends_with(".bsl") && exts[1..].iter().any(|e| e.root.join(f).is_file())).collect();
        if !twice.is_empty() {
            note.push_str(&format!("Эти файлы есть в нескольких расширениях, взяты из первого, остальное перенесите вручную:\r\n{}\r\n\r\n", twice.join("\r\n")));
        }
    }
    rows.iter().for_each(|r| note.push_str(&format!("{}: {}, {}, {} {}. {}\r\n", mark[r.level as usize], r.ext, audit::title(&r.rel), r.kind, r.target, r.text)));
    put("Отчёт о слиянии.txt", &note.replace('\r', ""))?;
    Ok((dir, done))
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = "// Описание\n&НаСервере\nПроцедура Записать(Товар, Цена = 1) Экспорт\n\tА = 1;\n\tБ = 2;\n\tЕсли Цена = 0 Тогда\n\t\tВозврат;\n\tКонецЕсли;\n\tВ = 3;\nКонецПроцедуры\n\nФункция Итог(Знач Т) Экспорт\n\tВозврат 1;\nКонецФункции\n\nПроцедура Пусто()\n\tПерем А;\n\tА = 1;\nКонецПроцедуры\n\nНачало = 1;\n";
    const CONTROL: &str = "&ИзменениеИКонтроль(\"Записать\")\nПроцедура Р_Записать(Товар, Цена)\n\tА = 1;\n#Удаление\n\tБ = 2;\n#КонецУдаления\n#Вставка\n\tБ = 20;\n#КонецВставки\n\tЕсли Цена = 0 Тогда\n\t\tВозврат;\n\tКонецЕсли;\n\tВ = 3;\nКонецПроцедуры\n";

    #[test]
    fn controlled_change_follows_base() {
        let one = |b: &str| check("Р", "М", Some(b), CONTROL)[0].level;
        assert_eq!(one(BASE), 0);
        assert_eq!(one(&BASE.replace("\tВ = 3;", "\tВ = 3;\n\tГ = 4;")), 2);
        assert_eq!(one(&BASE.replace("Б = 2", "Б = 5")), 1);
        assert_eq!(one(&BASE.replace("Записать(", "ЗаписатьВсё(")), 1);
        let new = BASE.replace("\tА = 1;\n\tБ", "\tА = 1;\n\tНовое = 1;\n\tБ").replace("\tВ = 3;", "\tВ = 33;");
        let r = refresh(&new, CONTROL);
        assert_eq!(check("Р", "М", Some(&new), &r)[0].level, 0, "{r}");
        assert!(r.contains("\tНовое = 1;\n#Удаление\n\tБ = 2;\n#КонецУдаления\n#Вставка\n\tБ = 20;\n#КонецВставки") && r.contains("В = 33"), "{r}");
        let m = melt(&new, "Р", CONTROL);
        assert!(m.contains("Экспорт\n\tА = 1;\n\tНовое = 1;\n\tБ = 20;\n\tЕсли") && !m.contains("Вставка") && m.contains("В = 33"), "{m}");
        let bad = refresh(&BASE.replace("Б = 2", "Б = 5"), CONTROL);
        assert!(bad.contains("\tБ = 5;\n// КОНФЛИКТ") && bad.contains("// \tБ = 20;"), "{bad}");
    }
    #[test]
    fn both_inserted_here() {
        let base = "Функция Т(Д) Экспорт\n\tА = 1;\n\tНовое = 1;\n\tВозврат А;\nКонецФункции\n";
        let one = "&ИзменениеИКонтроль(\"Т\")\nФункция Р_Т(Д)\n\tА = 1;\n#Вставка\n\tСвоё = 1;\n#КонецВставки\n\tВозврат А;\nКонецФункции\n";
        assert_eq!(check("Р", "М", Some(base), one)[0].level, 1);
        let m = melt(base, "Р", one);
        assert!(m.contains("\tНовое = 1;\n// КОНФЛИКТ") && m.contains("// \tСвоё = 1;"), "{m}");
        let twice = melt(&m, "Ц", "&Вместо(\"Т\")\nФункция Ц_Т(Д)\n\tВозврат ПродолжитьВызов(Д);\nКонецФункции\n");
        assert!(twice.contains("// КОНФЛИКТ") && twice.contains("Т_Исходный(Д)"), "{twice}");
    }
    #[test]
    fn melts_hooks() {
        let ext = "Перем Счёт;\n\n&После(\"Записать\")\nПроцедура Р_После(Т, Ц)\n\tЖурнал();\nКонецПроцедуры\n&Перед(\"Пусто\")\nПроцедура Р_Перед()\n\tХ = 1;\nКонецПроцедуры\n&Вместо(\"Итог\")\nФункция Р_Итог(Знач Т)\n\tВозврат ПродолжитьВызов(Т) + 1;\nКонецФункции\nПроцедура Журнал()\nКонецПроцедуры\n";
        let m = melt(BASE, "Моё расширение", ext);
        assert!(m.contains("Процедура Записать_Исходный(Товар, Цена = 1)\n") && m.contains("Процедура Записать(Товар, Цена = 1) Экспорт\n\tЗаписать_Исходный(Товар, Цена);\n\tР_После(Товар, Цена);\nКонецПроцедуры"), "{m}");
        assert!(m.contains("\tПерем А;\n\tР_Перед();\n\tА = 1;"), "{m}");
        assert!(m.contains("Функция Итог(Знач Т) Экспорт\n\tВозврат Итог_Исходный(Т) + 1;") && m.contains("Функция Итог_Исходный(Знач Т)\n\tВозврат 1;"), "{m}");
        assert!(!m.contains("&Перед") && !m.contains("ПродолжитьВызов") && m.contains("#Область Моёрасширение"));
        // Код модуля остаётся последним, переменные стоят до методов.
        assert!(m.trim_end().ends_with("Начало = 1;") && m.starts_with("Перем Счёт;"), "{m}");
        assert!(check("Р", "М", Some(BASE), ext).iter().all(|r| r.level == 0));
        assert_eq!(check("Р", "М", Some(BASE), "&Перед(\"Итог\")\nФункция Ф(Т)\nКонецФункции\n&Вместо(\"Записать\")\nПроцедура Я(А)\nКонецПроцедуры").iter().map(|r| r.level).collect::<Vec<_>>(), [1, 1]);
        assert_eq!(check("Р", "М", None, "&Перед(\"Итог\")\nПроцедура Ф(Т)\nКонецПроцедуры")[0].level, 1);
    }
    #[test]
    fn joins_descriptions() {
        let a = "<X><ChildObjects>\n<Attribute uuid=\"1\"><Properties><Name>Цена</Name></Properties></Attribute>\n<Form>Общая</Form></ChildObjects></X>";
        let b = "<X><ChildObjects><TabularSection uuid=\"2\"><Properties><Name>Т</Name></Properties><ChildObjects><Attribute uuid=\"3\"><Properties><Name>Цена</Name></Properties></Attribute></ChildObjects></TabularSection><Form>Общая</Form><Form>Новая</Form></ChildObjects></X>";
        let j = joined(a, b);
        assert_eq!(children(&j).iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), ["Цена", "Общая", "Т", "Новая"]);
        assert_eq!(joined(&j, b), j);
    }
    #[test]
    fn saves_apart() {
        let dir = std::env::temp_dir().join(format!("ai1c-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let put = |rel: &str, t: &str| { let p = dir.join(rel); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, t).unwrap() };
        let conf = |n: &str, more: &str| format!("<MetaDataObject><Configuration><Properties>{ADOPTED}<Name>{n}</Name><ConfigurationExtensionPurpose>Customization</ConfigurationExtensionPurpose></Properties><ChildObjects>{more}</ChildObjects></Configuration></MetaDataObject>");
        put("base/Configuration.xml", "<Name>Б</Name>");
        put("base/CommonModules/М/Ext/Module.bsl", BASE);
        put("a/Configuration.xml", &conf("Первое", "<CommonModule>М</CommonModule>"));
        put("a/CommonModules/М/Ext/Module.bsl", CONTROL);
        put("b/Configuration.xml", &conf("Второе", "<CommonModule>М</CommonModule><Role>Р</Role>"));
        put("b/CommonModules/М/Ext/Module.bsl", "&Вместо(\"Записать\")\nПроцедура В_Записать(Т, Ц)\nКонецПроцедуры\n");
        let (root, list) = (dir.join("base"), format!("{}\n{}", dir.join("a").display(), dir.join("b").display()));
        assert!(load(&root).is_err());
        assert_eq!(nearby(&root).len(), 2);
        let r = report(&root, &chosen(&list).unwrap());
        assert!(r[0].level == 1 && r[0].text.contains("Первое"), "{r:?}");
        let (to, n) = save(&root, &list, "one", &dir).unwrap();
        assert_eq!(n, 1);
        let all = project::read(&to.join("Configuration.xml")).unwrap();
        assert!(all.contains("<Role>Р</Role>") && all.matches("<CommonModule>").count() == 1);
        let m = project::read(&to.join("CommonModules/М/Ext/Module.bsl")).unwrap();
        assert!(m.contains("Р_Записать") && m.contains("В_Записать") && m.contains("\r\n"));
        assert_eq!(save(&root, &list, "plain", &dir).unwrap().1, 1);
        assert_eq!(save(&root, &list, "ext", &dir).unwrap().1, 0);
        assert!(save(&root, &list, "plain", &dir).unwrap().0.ends_with("Модули для конфигурации 2"));
        assert_eq!(std::fs::read_to_string(dir.join("base/CommonModules/М/Ext/Module.bsl")).unwrap(), BASE);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
