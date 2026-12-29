//! Правила команды: файл со стандартами разработки. Модель получает его с каждым вопросом.
use crate::config::Config;
use std::path::PathBuf;

/// Сколько знаков правил получает локальная модель: память у неё маленькая, код в вопросе важнее.
pub const LOCAL: usize = 2500;
const CLAUDE: usize = 60_000;
const OPEN: &str = "<правила_команды>";
const CLOSE: &str = "</правила_команды>";

pub const SAMPLE: &str = "# Правила команды

## Имена
- Новые общие модули, реквизиты и методы начинаются с префикса «ук_».
- Имена переменных полные, без сокращений: КоличествоТоваров, а не КолТов.

## Код
- Запрос в цикле запрещён, обращение через точку от ссылки тоже.
- Сообщения пользователю выводить через ОбщегоНазначения.СообщитьПользователю.
- Модальные вызовы не использовать.

## Комментарии
- У каждой экспортной процедуры и функции есть описание, параметры и возвращаемое значение.
";

/// Файл правил: выбранный, а если его не выбирали, свой рядом с настройками.
pub fn path(c: &Config) -> PathBuf {
    let own = c.rules_file.trim();
    if own.is_empty() { Config::path().with_file_name("rules.md") } else { PathBuf::from(own) }
}

/// Прочитать файл. Он может быть и в кодировке Windows. None: файла нет.
pub fn read(c: &Config) -> Result<Option<String>, String> {
    let p = path(c);
    match std::fs::read(&p) {
        Ok(b) => Ok(Some(crate::onec::decode(&b).replace('\r', ""))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && c.rules_file.trim().is_empty() => Ok(None),
        Err(e) => Err(format!("Правила команды не прочитаны, {}: {e}", p.display())),
    }
}

pub fn write(c: &Config, text: &str) -> Result<(), String> {
    let p = path(c);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, text.replace('\r', "").replace('\n', "\r\n")).map_err(|e| format!("Правила не записаны, {}: {e}", p.display()))
}

/// Правила для модели, пустая строка: их нет. Лишнее обрезаем по целой строке.
pub fn text(c: &Config, local: bool) -> String {
    if !c.rules {
        return String::new();
    }
    let all = read(c).ok().flatten().unwrap_or_default();
    cut(all.trim(), if local { LOCAL } else { CLAUDE }).to_owned()
}

fn cut(t: &str, limit: usize) -> &str {
    match t.char_indices().nth(limit) {
        None => t,
        Some((at, _)) => t[..at].rfind('\n').map_or(&t[..at], |n| &t[..n]).trim_end(),
    }
}

/// Добавка к системной подсказке.
pub fn system(rules: &str) -> String {
    if rules.is_empty() { String::new() } else { format!("\n\nПравила команды, в которой работает разработчик. Соблюдай их в любом коде, если просьба прямо не требует другого:\n{rules}") }
}

/// Правила перед вопросом: только если модель видела другие. Прошлые реплики не меняем.
pub fn before(rules: &str, seen: Option<&str>) -> String {
    let last = seen.and_then(|s| Some(s.rsplit_once(OPEN)?.1.split_once(CLOSE)?.0.trim())).unwrap_or("");
    if last == rules.trim() || last == GONE && rules.trim().is_empty() {
        return String::new();
    }
    let body = if rules.trim().is_empty() { GONE } else { rules.trim() };
    format!("{OPEN}\n{body}\n{CLOSE}\nСоблюдай эти правила в любом коде, если просьба прямо не требует другого.\n\n")
}

const GONE: &str = "Прежние правила больше не действуют.";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sends_rules_once() {
        assert_eq!(before("", None), "");
        let first = before("Префикс ук_", None);
        assert!(first.contains("Префикс ук_"));
        let seen = format!("{first}вопрос");
        assert_eq!(before("Префикс ук_", Some(&seen)), "");
        assert!(before("Префикс нов_", Some(&seen)).contains("нов_"));
        let gone = before("", Some(&seen));
        assert!(gone.contains(GONE));
        assert_eq!(before("", Some(&gone)), "");
    }
    #[test]
    fn reads_and_cuts() {
        assert_eq!(cut("один\nдва\nтри", 7), "один");
        assert_eq!(cut("один", 7), "один");
        let dir = std::env::temp_dir().join(format!("ai1c-rules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Config { rules_file: dir.join("r.md").to_string_lossy().into_owned(), ..Default::default() };
        assert!(read(&c).is_err() && text(&c, true).is_empty());
        write(&c, "А\nБ").unwrap();
        assert_eq!(text(&c, true), "А\nБ");
        // Файл из блокнота Windows в старой кодировке.
        std::fs::write(dir.join("r.md"), [0xCF, 0xF0, 0xE0, 0xE2, 0xE8, 0xEB, 0xE0]).unwrap();
        assert_eq!(text(&c, false), "Правила");
        c.rules = false;
        assert_eq!(text(&c, false), "");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
