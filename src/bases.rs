//! Базы 1С этого компьютера: список запуска, открытые окна и запуск самой 1С.
//! Общий для помощника и агента на сервере.
use crate::{onec, platform};
use serde_json::{Value, json};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Base {
    pub name: String,
    pub connect: String,
    /// Версия платформы, если она указана у базы.
    pub version: String,
}

/// Базы из списка запуска 1С.
pub fn bases() -> Vec<Base> {
    let Some(dir) = std::env::var_os("APPDATA") else { return vec![] };
    std::fs::read(PathBuf::from(dir).join("1C\\1CEStart\\ibases.v8i")).map(|b| parse(&onec::decode(&b))).unwrap_or_default()
}

fn parse(text: &str) -> Vec<Base> {
    let mut out: Vec<Base> = vec![];
    for l in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(n) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.push(Base { name: n.into(), connect: String::new(), version: String::new() });
        } else if let (Some(c), Some(b)) = (l.strip_prefix("Connect="), out.last_mut()) {
            b.connect = c.into();
        } else if let (Some(v), Some(b)) = (l.strip_prefix("Version="), out.last_mut()) {
            b.version = v.into();
        }
    }
    // У папок списка строки соединения нет.
    out.retain(|b| !b.connect.is_empty());
    out
}

/// Платформа, которой открывать эту базу: 1С или BAF.
pub fn platform(base: &str, host: Option<PathBuf>) -> Option<PathBuf> {
    let version = bases().into_iter().find(|b| b.name == base).map(|b| b.version).unwrap_or_default();
    platform::of_base(&version, host)
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn target(base: &str) -> String {
    // Папка файловой базы, которой нет в списке.
    if Path::new(base).is_absolute() {
        return format!("/F {}", quoted(base));
    }
    // Одно имя не помогает: 1С вместо базы может показать свой список. Строка соединения открывает базу сразу.
    let connect = bases().into_iter().find(|b| b.name == base).map(|b| format!(" /IBConnectionString {}", quoted(&b.connect)));
    format!("/IBName {}{}", quoted(base), connect.unwrap_or_default())
}

/// Имя, под которым базу знает сервер отладки: у файловой оно общее, у серверной своё.
pub fn alias(base: &str) -> String {
    let connect = bases().into_iter().find(|b| b.name == base).map(|b| b.connect).unwrap_or_default();
    reference(&connect).unwrap_or_else(|| "DefAlias".into())
}

/// То же по строке соединения.
pub fn alias_of(connect: &str) -> String {
    reference(connect).unwrap_or_else(|| "DefAlias".into())
}

fn reference(connect: &str) -> Option<String> {
    connect.split(';').find_map(|p| {
        let (k, v) = p.split_once('=')?;
        (k.trim().eq_ignore_ascii_case("ref")).then(|| v.trim().trim_matches('"').to_owned())
    })
}

/// Строка соединения без кавычек и регистра, чтобы сравнивать записи из разных мест.
fn plain(s: &str) -> String {
    s.replace('"', "").to_lowercase().trim().trim_end_matches([';', '\\']).to_owned()
}

/// По чему узнать базу: строка соединения из списка или папка.
pub fn key(base: &str) -> String {
    if Path::new(base).is_absolute() {
        return plain(&format!("File={base}"));
    }
    plain(&bases().into_iter().find(|b| b.name == base).map_or_else(|| base.to_owned(), |b| b.connect))
}

/// То же по строке соединения, которую назвала сама 1С.
pub fn key_of(connect: &str) -> String {
    plain(connect)
}

/// Как база называется в списке. Если её там нет, папка файловой базы.
pub fn name_of(connect: &str) -> Option<String> {
    let k = plain(connect);
    bases().into_iter().find(|b| plain(&b.connect) == k).map(|b| b.name).or_else(|| Some(connect.split(';').find_map(|p| p.trim().strip_prefix("File="))?.trim_matches('"').to_owned()))
}

/// Сможем ли мы открыть эту базу сами.
pub fn listed(base: &str) -> bool {
    Path::new(base).is_absolute() || bases().iter().any(|b| b.name == base)
}

/// Открывали ли 1С с этой базой, судя по командной строке. `connect`: её строка соединения.
fn opened_with(line: &str, name: &str, connect: &str) -> bool {
    let l = line.replace('"', "").to_lowercase();
    // За именем базы идёт следующий ключ или конец: «Торговля» не то же, что «Торговля копия».
    let ends = |what: &str| !what.is_empty() && l.match_indices(what).any(|(i, _)| { let r = l[i + what.len()..].trim_start_matches([';', '\\', ' ']); r.is_empty() || r.starts_with(['/', '-']) });
    let c = plain(connect);
    let name = name.to_lowercase();
    ends(c.strip_prefix("file=").unwrap_or(&c)) || !name.is_empty() && (ends(&format!("/ibname{name}")) || ends(&format!("/ibname {name}")))
}

/// Имя базы, открытой в окне 1С, если оно видно по командной строке.
fn base_in(w: crate::win::Win, all: &[Base]) -> Option<String> {
    let line = crate::win::command_line(w.thread_pid().1)?;
    all.iter().find(|b| opened_with(&line, &b.name, &b.connect)).map(|b| b.name.clone())
}

/// Окно, в котором эта база уже открыта.
pub fn window(base: &str) -> Option<crate::win::Win> {
    let connect = if Path::new(base).is_absolute() { format!("File={base}") } else { bases().into_iter().find(|b| b.name == base)?.connect };
    let name = if Path::new(base).is_absolute() { "" } else { base };
    crate::win::clients().into_iter().find(|w| crate::win::command_line(w.thread_pid().1).is_some_and(|l| opened_with(&l, name, &connect)))
}

/// Открытые окна 1С: номер, заголовок, имя базы или null.
pub fn windows() -> Value {
    let all = bases();
    crate::win::clients().into_iter().map(|w| json!([w.0, w.title(), base_in(w, &all), w.thread_pid().1])).collect()
}

/// Открыть базу. `exe`: чем, `mode`: DESIGNER или ENTERPRISE, `extra`: остальные ключи.
pub fn launch(exe: &Path, mode: &str, base: &str, extra: &str) -> Result<(), String> {
    let exe = platform::starter(exe).unwrap_or_else(|| exe.to_owned());
    std::process::Command::new(exe).raw_arg(format!("{mode} {} {extra}", target(base))).spawn().map(drop).map_err(|e| format!("1С не запустилась: {e}"))
}

/// Запустить Конфигуратор с заданием и получить его процесс. `exe`: сама 1cv8.exe, а не программа запуска.
#[allow(dead_code)]
pub fn designer(exe: &Path, base: &str, extra: &str) -> Result<std::process::Child, String> {
    std::process::Command::new(exe).raw_arg(format!("DESIGNER {} {extra}", target(base))).spawn().map_err(|e| format!("1С не запустилась: {e}"))
}

/// Открыть базу в конфигураторе.
pub fn open(base: &str) -> Result<(), String> {
    launch(&self::platform(base, None).ok_or(platform::NONE)?, "DESIGNER", base, "")
}

/// Обычное окно запуска со списком баз.
pub fn launcher() -> Result<(), String> {
    let exe = platform::find(None).ok_or(platform::NONE)?;
    std::process::Command::new(platform::starter(&exe).unwrap_or(exe)).spawn().map(drop).map_err(|e| format!("1С не запустилась: {e}"))
}

pub fn list() -> Value {
    bases().iter().map(|b| json!([b.name, place(&b.connect)])).collect()
}

/// Где лежит база, словами для списка.
fn place(connect: &str) -> String {
    let get = |k: &str| connect.split(';').find_map(|p| p.trim().strip_prefix(k)).map(|v| v.trim_matches('"').to_owned());
    get("File=").or_else(|| Some(format!("{}, {}", get("Srvr=")?, get("Ref=")?))).or_else(|| get("ws=")).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_base_for_debug_server() {
        assert_eq!(reference("Srvr=\"srv:1541\";Ref=\"trade\";").as_deref(), Some("trade"));
        assert_eq!(reference("File=\"C:\\bases\\ref=1\";"), None);
    }

    #[test]
    fn reads_base_list() {
        let t = "\u{feff}[Торговля]\r\nConnect=File=\"C:\\Базы\\УТ\";\r\nID=1\r\nVersion=8.3.19\r\n[Папка]\r\nFolder=/\r\n[ЕРП]\r\nConnect=Srvr=\"app1\";Ref=\"erp\";\r\n";
        let b = parse(t);
        assert_eq!(b.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Торговля", "ЕРП"]);
        assert_eq!((b[0].version.as_str(), b[1].version.as_str()), ("8.3.19", ""));
        assert_eq!((place(&b[0].connect), place(&b[1].connect)), ("C:\\Базы\\УТ".into(), "app1, erp".into()));
        assert_eq!(target("База \"А\""), "/IBName \"База \"\"А\"\"\"");
        assert_eq!(target("C:\\Базы\\УТ"), "/F \"C:\\Базы\\УТ\"");
    }

    #[test]
    fn base_by_command_line() {
        let file = |l: &str| opened_with(l, "Торговля", "File=\"D:\\Базы\\Торг\";");
        assert!(file("1cv8c.exe ENTERPRISE /F \"D:\\базы\\Торг\""));
        assert!(file("1cv8c.exe ENTERPRISE /IBConnectionString \"File=\"\"D:\\Базы\\Торг\\\"\";\" /TComp -SDC"));
        assert!(file("1cv8.exe /IBName \"Торговля\" /DEBUG") && file("1cv8.exe /IBName\"Торговля\""));
        assert!(!file("1cv8c.exe /F \"D:\\Базы\\Торг 2\"") && !file("1cv8c.exe /IBName \"Торговля копия\"") && !file("1cv8c.exe"));
        let server = |l: &str| opened_with(l, "ERP", "Srvr=\"app:1541\";Ref=\"erp\";");
        assert!(server("1cv8c.exe /IBConnectionString\"Srvr=\"\"app:1541\"\";Ref=\"\"erp\"\";\" /L ru"));
        assert!(!server("1cv8c.exe /IBConnectionString\"Srvr=\"\"app:1541\"\";Ref=\"\"erp_test\"\";\""));
        assert_eq!(key("D:\\Базы\\Торг\\"), key_of("File=\"D:\\Базы\\торг\";"));
    }
}
