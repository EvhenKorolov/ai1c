//! Свои шаблоны кода и чтение файлов шаблонов конфигуратора (.st).
//!
//! Поля в тексте записываются так же, как в конфигураторе: `<?"Подсказка">`, место каретки: `<?>`.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    pub name: String,
    /// Что напечатать в редакторе, чтобы его предложили.
    pub word: String,
    pub group: String,
    pub text: String,
}

pub fn file() -> PathBuf {
    crate::config::Config::path().with_file_name("templates.json")
}

pub fn list(at: &Path) -> Result<Vec<Template>, String> {
    match std::fs::read(at) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("Файл шаблонов {} не читается: {e}", at.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(format!("Шаблоны не прочитаны: {e}")),
    }
}

pub fn save(at: &Path, all: &str) -> Result<(), String> {
    let all: Vec<Template> = serde_json::from_str(all).map_err(|e| format!("Шаблоны не разобраны: {e}"))?;
    let tmp = at.with_extension("tmp");
    std::fs::create_dir_all(at.parent().unwrap()).and_then(|_| std::fs::write(&tmp, serde_json::to_vec_pretty(&all).unwrap())).and_then(|_| std::fs::rename(&tmp, at)).map_err(|e| format!("Шаблоны не сохранены: {e}"))
}

enum Node {
    Word(String),
    Text(String),
    List(Vec<Node>),
}

/// Вложенные скобки 1С: `{1,"текст ""в кавычках""",{…}}`.
fn parse(c: &[char], i: &mut usize, deep: usize) -> Option<Node> {
    let skip = |i: &mut usize| while c.get(*i).is_some_and(|x| x.is_whitespace()) { *i += 1 };
    skip(i);
    match c.get(*i)? {
        '{' if deep < 200 => {
            *i += 1;
            let mut out = vec![];
            loop {
                skip(i);
                match c.get(*i)? {
                    '}' => {
                        *i += 1;
                        return Some(Node::List(out));
                    }
                    ',' => *i += 1,
                    _ => out.push(parse(c, i, deep + 1)?),
                }
            }
        }
        '"' => {
            let mut s = String::new();
            *i += 1;
            loop {
                match c.get(*i)? {
                    '"' if c.get(*i + 1) == Some(&'"') => {
                        s.push('"');
                        *i += 2;
                    }
                    '"' => {
                        *i += 1;
                        return Some(Node::Text(s));
                    }
                    x => {
                        s.push(*x);
                        *i += 1;
                    }
                }
            }
        }
        '{' | '}' | ',' => None,
        _ => {
            let from = *i;
            while c.get(*i).is_some_and(|x| !matches!(x, ',' | '{' | '}' | '"')) {
                *i += 1;
            }
            Some(Node::Word(c[from..*i].iter().collect::<String>().trim().to_owned()))
        }
    }
}

/// Группа и шаблон описаны одинаково: имя, признак группы, ещё число, слово для замены, текст.
fn walk(n: &[Node], group: &str, out: &mut Vec<Template>) {
    let mut group = group.to_owned();
    for x in n {
        let Node::List(l) = x else { continue };
        if let [Node::Text(name), Node::Word(folder), Node::Word(_), Node::Text(word), Node::Text(text), ..] = &l[..] {
            if folder == "1" {
                group = name.clone();
            } else if !text.trim().is_empty() {
                out.push(Template { name: name.clone(), word: word.clone(), group: group.clone(), text: text.replace("\r\n", "\n") });
            }
            continue;
        }
        walk(l, &group, out);
    }
}

pub fn read(bytes: &[u8]) -> Result<Vec<Template>, String> {
    let text = match bytes {
        [0xFF, 0xFE, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        b => String::from_utf8(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b).to_vec()).map_err(|_| "Файл не в кодировке UTF-8: пересохраните его в конфигураторе")?,
    };
    let c: Vec<char> = text.chars().collect();
    let mut i = 0;
    let Some(Node::List(l)) = parse(&c, &mut i, 0) else { return Err("Это не файл шаблонов конфигуратора".into()) };
    let mut out = vec![];
    walk(&l, "", &mut out);
    if out.is_empty() { Err("В файле нет ни одного шаблона".into()) } else { Ok(out) }
}

/// Файлы, которые выбрал человек.
pub fn load(files: &[PathBuf]) -> Result<Value, String> {
    let mut out = vec![];
    for f in files {
        let b = std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?;
        out.extend(read(&b).map_err(|e| format!("{}: {e}", f.file_name().unwrap_or_default().to_string_lossy()))?);
    }
    Ok(json!(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_configurator_file() {
        let t = "\u{FEFF}{1,\r\n{2,\r\n{\"Мои\",1,0,\"\",\"\"},\r\n{1,\r\n{\"Запрос\",0,1,\"зпр\",\"Запрос = Новый Запрос(\"\"<?\"\"Текст\"\">\"\");\r\n<?>\"}\r\n},\r\n{0,\r\n{\"Пусто\",0,0,\"\",\"\"}\r\n}\r\n}\r\n}";
        let l = read(t.as_bytes()).unwrap();
        assert_eq!(l, [Template { name: "Запрос".into(), word: "зпр".into(), group: "Мои".into(), text: "Запрос = Новый Запрос(\"<?\"Текст\">\");\n<?>".into() }]);
        for bad in ["", "привет", "{1,", "{\"а", &"{".repeat(5000)] {
            assert!(read(bad.as_bytes()).is_err());
        }
    }

    /// Шаблоны, которые ставит сама платформа.
    #[test]
    #[ignore]
    fn real_file() {
        let l = read(&std::fs::read(r"C:\Program Files\1cv8\8.3.16.1502\bin\gentempl_ru.st").unwrap()).unwrap();
        println!("{} {:#?}", l.len(), &l[..l.len().min(4)]);
        assert!(l.len() > 3);
    }

    #[test]
    fn saves_templates() {
        let p = std::env::temp_dir().join(format!("ai1c-st-{}.json", std::process::id()));
        assert_eq!(list(&p).unwrap(), []);
        save(&p, r#"[{"name":"А","text":"Б = 1;"}]"#).unwrap();
        assert_eq!(list(&p).unwrap()[0].text, "Б = 1;");
        assert!(save(&p, "{").is_err());
        std::fs::remove_file(p).unwrap();
    }
}
