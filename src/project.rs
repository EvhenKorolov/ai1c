//! Поиск по выгрузке конфигурации в файлы. Только чтение, строго внутри папки.
use regex::RegexBuilder;
use schemars::JsonSchema;
use serde::Deserialize;
use std::path::{Path, PathBuf};

const MAX_HITS: usize = 60;
const MAX_LINES: usize = 600;
const MAX_LIST: usize = 300;

#[derive(Deserialize, JsonSchema)]
pub struct SearchInput {
    /// Регулярное выражение, регистр не учитывается. Например: Функция\s+ПолучитьКурс
    pub pattern: String,
    /// Часть пути для отбора файлов, например CommonModules или Documents/Заказ. Пусто: все файлы .bsl
    #[serde(default)]
    pub path_contains: String,
    /// Искать также в описаниях метаданных (.xml): реквизиты, табличные части, типы
    #[serde(default)]
    pub include_xml: bool,
}

#[derive(Deserialize, JsonSchema)]
pub struct ReadInput {
    /// Путь относительно папки выгрузки
    pub path: String,
    /// Первая строка, с единицы
    #[serde(default)]
    pub start_line: usize,
    /// Последняя строка включительно. За один вызов возвращается не более 600 строк
    #[serde(default)]
    pub end_line: usize,
}

#[derive(Deserialize, JsonSchema)]
pub struct ListInput {
    /// Папка относительно корня выгрузки. Пусто: корень
    #[serde(default)]
    pub path: String,
}

fn resolve(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let root = root.canonicalize().map_err(|e| format!("Папка выгрузки недоступна: {e}"))?;
    let p = root.join(rel.trim_start_matches(['/', '\\'])).canonicalize().map_err(|e| format!("{rel}: {e}"))?;
    if p.starts_with(&root) { Ok(p) } else { Err("Путь вне папки выгрузки".into()) }
}

fn read(p: &Path) -> Result<String, String> {
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).into_owned())
}

pub fn search(root: &Path, q: &SearchInput) -> Result<String, String> {
    let re = RegexBuilder::new(&q.pattern).case_insensitive(true).build().map_err(|e| e.to_string())?;
    let root = resolve(root, "")?;
    let filter = q.path_contains.replace('\\', "/").to_lowercase();
    let (mut out, mut hits) = (String::new(), 0);
    for e in walkdir::WalkDir::new(&root).sort_by_file_name().into_iter().flatten() {
        let ext = e.path().extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
        if !e.file_type().is_file() || !(ext == "bsl" || q.include_xml && ext == "xml") {
            continue;
        }
        let rel = e.path().strip_prefix(&root).unwrap_or(e.path()).to_string_lossy().replace('\\', "/");
        if !rel.to_lowercase().contains(&filter) {
            continue;
        }
        let Ok(text) = read(e.path()) else { continue };
        for (i, line) in text.lines().enumerate().filter(|(_, l)| re.is_match(l)) {
            if hits == MAX_HITS {
                out.push_str("[Показаны первые 60 совпадений, уточните запрос]\n");
                return Ok(out);
            }
            hits += 1;
            let short: String = line.trim().chars().take(240).collect();
            out.push_str(&format!("{rel}:{}: {short}\n", i + 1));
        }
    }
    Ok(if hits == 0 { "Совпадений нет".into() } else { out })
}

pub fn read_lines(root: &Path, q: &ReadInput) -> Result<String, String> {
    let text = read(&resolve(root, &q.path)?)?;
    let total = text.lines().count();
    let start = q.start_line.max(1);
    let end = if q.end_line == 0 { total } else { q.end_line.min(total) }.min(start + MAX_LINES - 1);
    let mut out = format!("[{}: строки {start}-{end} из {total}]\n", q.path);
    for (i, l) in text.lines().enumerate().skip(start - 1).take((end + 1).saturating_sub(start)) {
        out.push_str(&format!("{}\t{l}\n", i + 1));
    }
    Ok(out)
}

pub fn list(root: &Path, q: &ListInput) -> Result<String, String> {
    let dir = resolve(root, &q.path)?;
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned() + if e.path().is_dir() { "/" } else { "" })
        .collect();
    names.sort();
    let total = names.len();
    names.truncate(MAX_LIST);
    let mut out = names.join("\n");
    if total > MAX_LIST {
        out.push_str(&format!("\n[Показано {MAX_LIST} из {total}]"));
    }
    Ok(out)
}

/// Виды объектов: папка выгрузки, название для модели.
const KINDS: [(&str, &str); 14] = [
    ("Catalogs", "Справочник"),
    ("Documents", "Документ"),
    ("AccumulationRegisters", "РегистрНакопления"),
    ("InformationRegisters", "РегистрСведений"),
    ("AccountingRegisters", "РегистрБухгалтерии"),
    ("CalculationRegisters", "РегистрРасчета"),
    ("Enums", "Перечисление"),
    ("ChartsOfCharacteristicTypes", "ПланВидовХарактеристик"),
    ("ChartsOfAccounts", "ПланСчетов"),
    ("BusinessProcesses", "БизнесПроцесс"),
    ("Tasks", "Задача"),
    ("ExchangePlans", "ПланОбмена"),
    ("Reports", "Отчет"),
    ("DataProcessors", "Обработка"),
];

/// Состав объекта из его описания: измерения, ресурсы, реквизиты, табличные части.
fn describe(kind: &str, name: &str, xml: &str) -> String {
    use std::fmt::Write;
    let re = regex::Regex::new(r"<(Attribute|Dimension|Resource|EnumValue|TabularSection)\b[^>]*[^/]>|</(TabularSection)>|<Name>([^<]*)</Name>").unwrap();
    let mut groups: Vec<(String, Vec<String>)> = vec![];
    let (mut pending, mut section) = (None::<String>, None::<String>);
    for c in re.captures_iter(xml) {
        if let Some(tag) = c.get(1) {
            pending = Some(tag.as_str().to_owned());
        } else if c.get(2).is_some() {
            section = None;
        } else if let (Some(tag), Some(n)) = (pending.take(), c.get(3)) {
            let n = n.as_str().to_owned();
            let title = match tag.as_str() {
                "TabularSection" => {
                    groups.push((format!("табличная часть {n}"), vec![]));
                    section = Some(format!("табличная часть {n}"));
                    continue;
                }
                "Dimension" => "измерения".to_owned(),
                "Resource" => "ресурсы".to_owned(),
                "EnumValue" => "значения".to_owned(),
                _ => section.clone().unwrap_or_else(|| "реквизиты".into()),
            };
            match groups.iter_mut().find(|g| g.0 == title) {
                Some(g) => g.1.push(n),
                None => groups.push((title, vec![n])),
            }
        }
    }
    let mut out = format!("{kind}.{name}");
    for (t, names) in groups {
        let _ = write!(out, "; {t}: {}", names.join(", "));
    }
    out
}

/// Заголовок экспортного метода вместе с комментарием над ним.
fn signature(text: &str, method: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let method = method.to_lowercase();
    let at = lines.iter().position(|l| {
        let l = l.trim_start().to_lowercase();
        ["процедура ", "функция ", "procedure ", "function "]
            .iter()
            .any(|k| l.strip_prefix(k).is_some_and(|r| r.trim_start().strip_prefix(&method).is_some_and(|r| r.trim_start().starts_with('('))))
    })?;
    let mut from = at;
    while from > 0 && at - from < 15 && lines[from - 1].trim_start().starts_with("//") {
        from -= 1;
    }
    let to = (at..lines.len().min(at + 10)).find(|i| lines[*i].contains(')')).unwrap_or(at);
    Some(lines[from..=to].join("\n"))
}

/// Сведения об объектах и общих модулях, которые упомянуты в тексте.
/// Локальной модели они подставляются сразу: вызывать поиск сама она умеет плохо.
/// Возвращает список имён для показа и текст не длиннее `limit` символов.
pub fn related(root: &Path, text: &str, limit: usize) -> (String, String) {
    let Ok(root) = resolve(root, "") else { return Default::default() };
    let word = regex::Regex::new(r"[\p{L}_][\p{L}\p{N}_]*").unwrap();
    let words: std::collections::HashSet<String> = word.find_iter(text).map(|m| m.as_str().to_lowercase()).filter(|w| w.chars().count() > 2).collect();
    let (mut names, mut out) = (vec![], String::new());
    let mut add = |label: String, fact: String| {
        if out.chars().count() + fact.chars().count() < limit {
            out.push_str(&fact);
            out.push('\n');
            names.push(label);
        }
    };
    let call = regex::Regex::new(r"([\p{L}_][\p{L}\p{N}_]*)\s*\.\s*([\p{L}_][\p{L}\p{N}_]*)\s*\(").unwrap();
    let mut seen = std::collections::HashSet::new();
    for c in call.captures_iter(text) {
        let (module, method) = (&c[1], &c[2]);
        if !seen.insert(format!("{module}.{method}").to_lowercase()) {
            continue;
        }
        let Ok(p) = resolve(&root, &format!("CommonModules/{module}/Ext/Module.bsl")) else { continue };
        if let Some(s) = read(&p).ok().and_then(|t| signature(&t, method)) {
            add(format!("{module}.{method}"), format!("// Общий модуль {module}\n{s}"));
        }
    }
    for (dir, kind) in KINDS {
        let mut files: Vec<PathBuf> = std::fs::read_dir(root.join(dir)).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.sort();
        for p in files {
            let Some(name) = p.file_stem().and_then(|s| s.to_str()) else { continue };
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("xml"))
                && words.contains(&name.to_lowercase())
                && let Ok(xml) = read(&p)
            {
                add(format!("{kind}.{name}"), describe(kind, name, &xml));
            }
        }
    }
    (names.join(", "), out.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn related_facts() {
        let root = std::env::temp_dir().join(format!("ai1c_rel_{}", std::process::id()));
        let module = root.join("CommonModules/Курсы/Ext");
        std::fs::create_dir_all(&module).unwrap();
        std::fs::create_dir_all(root.join("Documents")).unwrap();
        std::fs::write(module.join("Module.bsl"), "Перем А;\n// Курс на дату.\nФункция Получить(Валюта,\n\tДата) Экспорт\nКонецФункции\n").unwrap();
        std::fs::write(
            root.join("Documents/Заказ.xml"),
            r#"<Document uuid="1"><Properties><Name>Заказ</Name></Properties><ChildObjects>
            <Attribute uuid="2"><Properties><Name>Клиент</Name></Properties></Attribute>
            <TabularSection uuid="3"><Properties><Name>Товары</Name></Properties><ChildObjects>
            <Attribute uuid="4"><Properties><Name>Цена</Name></Properties></Attribute></ChildObjects></TabularSection>
            <Attribute uuid="5"><Properties><Name>Склад</Name></Properties></Attribute></ChildObjects></Document>"#,
        )
        .unwrap();
        let (names, t) = related(&root, "К = Курсы.Получить(В, Д); Документы.заказ.Создать()", 5000);
        assert_eq!(names, "Курсы.Получить, Документ.Заказ");
        assert!(t.contains("// Курс на дату.\nФункция Получить(Валюта,\n\tДата) Экспорт"));
        assert!(t.contains("Документ.Заказ; реквизиты: Клиент, Склад; табличная часть Товары: Цена"), "{t}");
        assert_eq!(related(&root, "Заказ", 10).1, "");
        std::fs::remove_dir_all(&root).unwrap();
    }
    use super::*;
    #[test]
    fn search_read_and_confine() {
        let root = std::env::temp_dir().join(format!("ai1c_test_{}", std::process::id()));
        let dir = root.join("CommonModules/Курсы/Ext");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Module.bsl"), "\u{feff}// шапка\r\nФункция ПолучитьКурс(Валюта) Экспорт\r\nКонецФункции\r\n").unwrap();
        let s = |p: &str| search(&root, &SearchInput { pattern: p.into(), path_contains: "commonmodules\\курсы".into(), include_xml: false }).unwrap();
        assert!(s("функция\\s+получитькурс").contains("Module.bsl:2:"));
        assert_eq!(s("нетТакого"), "Совпадений нет");
        let rd = |p: &str, a, b| read_lines(&root, &ReadInput { path: p.into(), start_line: a, end_line: b });
        let t = rd("CommonModules/Курсы/Ext/Module.bsl", 2, 2).unwrap();
        assert!(t.contains("2\tФункция") && !t.contains("КонецФункции"));
        assert!(rd("CommonModules/Курсы/Ext/Module.bsl", 90, 99).is_ok());
        assert!(rd("../..", 0, 0).is_err());
        assert!(rd("C:/Windows/win.ini", 0, 0).is_err());
        assert!(list(&root, &ListInput { path: "".into() }).unwrap().contains("CommonModules/"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
