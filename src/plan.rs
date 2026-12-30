//! План запроса СУБД. Его знает только сама СУБД, а 1С пишет его в технологический журнал.
//! На время работы кладём настройку журнала в профиль пользователя: в журнал идут только запросы консоли.
use crate::onec;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// По этим словам узнаём свою настройку: чужую не трогаем.
const OURS: &str = "<!-- ИИшница 1С: план запросов консоли, файл удаляется сам -->";
/// Запросы человека посредник выполняет этой строкой, отметки другой.
const RUN: &str = "Результат = Запрос.Выполнить()";

fn place() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // Платформа берёт папку у Windows, а не из переменной среды.
    let home = unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s?
    };
    Some(PathBuf::from(home).join("1C").join("1cv8").join("conf").join("logcfg.xml"))
}

pub fn settings(to: &str) -> String {
    let to = to.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;");
    let events: String = ["DBV8DBEng", "DBMSSQL", "DBPOSTGRS", "DBORACLE", "DB2"].iter().map(|e| format!("    <event><eq property=\"name\" value=\"{e}\"/><like property=\"context\" value=\"%ПосредникПомощника%ВыполнитьПакет(Вход, Ответ)%\"/></event>\n")).collect();
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{OURS}\n<config xmlns=\"http://v8.1c.ru/v8/tech-log\">\n  <log location=\"{to}\" history=\"1\">\n{events}    <property name=\"all\"/>\n  </log>\n  <plansql/>\n</config>\n")
}

/// Папка журнала файловых баз.
pub fn own() -> PathBuf {
    crate::update::local().join("console").join("plan")
}

/// Включить запись. Платформа перечитывает настройку сама, раз в минуту.
pub fn enable(to: &Path) -> Result<(), String> {
    let p = place().ok_or("Не найдена папка профиля")?;
    if let Ok(t) = std::fs::read(&p)
        && !onec::decode(&t).contains(OURS)
    {
        return Err(format!("У вас уже настроен технологический журнал 1С, помощник его не меняет: {}", p.display()));
    }
    let _ = std::fs::create_dir_all(to);
    std::fs::create_dir_all(p.parent().unwrap()).and_then(|_| std::fs::write(&p, settings(&to.display().to_string()))).map_err(|e| format!("Настройка журнала не записана: {e}"))
}

/// Убрать настройку и сами журналы: в них тексты запросов к базе.
pub fn disable() {
    let _ = std::fs::remove_dir_all(own());
    if let Some(p) = place()
        && std::fs::read(&p).is_ok_and(|t| onec::decode(&t).contains(OURS))
    {
        let _ = std::fs::remove_file(&p);
        // Папку убираем, только если она пуста.
        let _ = std::fs::remove_dir(p.parent().unwrap());
    }
}

#[derive(Debug, Default, Clone)]
struct Event {
    us: u64,
    sql: String,
    plan: String,
    context: String,
}

/// Значение свойства. С запятыми и переносами оно в кавычках, кавычки внутри удвоены.
fn value(e: &str, key: &str) -> Option<String> {
    let from = e.find(&format!(",{key}="))? + key.len() + 2;
    let rest = &e[from..];
    let q = rest.chars().next()?;
    if q != '\'' && q != '"' {
        return Some(rest.split([',', '\r', '\n']).next().unwrap_or("").to_owned());
    }
    let (mut out, mut it) = (String::new(), rest[1..].chars().peekable());
    while let Some(c) = it.next() {
        if c == q {
            if it.peek() != Some(&q) {
                break;
            }
            it.next();
        }
        out.push(c);
    }
    Some(out)
}

fn events(text: &str) -> Vec<Event> {
    let head = Regex::new(r"(?m)^\d\d:\d\d\.\d+-(\d+),[A-Z0-9a-z]+,\d+,").unwrap();
    let at: Vec<(usize, u64)> = head.captures_iter(text).map(|c| (c.get(0).unwrap().start(), c[1].parse().unwrap_or(0))).collect();
    at.iter().enumerate().filter_map(|(i, (a, us))| {
        let e = &text[*a..at.get(i + 1).map_or(text.len(), |n| n.0)];
        // Сбор статистики повторяет тот же запрос без плана.
        let sql = value(e, "Sql").filter(|_| !e.contains(",Func="))?;
        Some(Event { us: *us, sql, plan: value(e, "planSQLText").unwrap_or_default(), context: value(e, "Context").unwrap_or_default() })
    }).collect()
}

/// Новые записи журнала с того места, где он был при открытии. Прошлое не перечитываем: на сервере журналы большие.
#[derive(Default)]
pub struct Log {
    dir: PathBuf,
    /// Докуда прочитан файл.
    seen: HashMap<PathBuf, u64>,
    fresh: BTreeMap<PathBuf, Vec<u8>>,
}

impl Log {
    pub async fn open(dir: &Path) -> Self {
        let dir = dir.to_owned();
        aside(move || Self::new(&dir)).await
    }

    fn new(dir: &Path) -> Self {
        let mut me = Self { dir: dir.to_owned(), ..Default::default() };
        // Размер берём у самого файла: в списке папки Windows обновляет его не сразу.
        me.seen = me.files().into_iter().map(|f| { let n = std::fs::File::open(&f).and_then(|f| f.metadata()).map_or(0, |m| m.len()); (f, n) }).collect();
        me
    }

    /// Дочитать новое.
    pub async fn more(mut self) -> Self {
        aside(move || {
            self.read();
            self
        })
        .await
    }

    /// Файлы называются по часу, пишется только последний. Прошлый берём из-за смены часа.
    fn files(&self) -> Vec<PathBuf> {
        let all = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().collect::<Vec<_>>();
        let dirs = std::iter::once(self.dir.clone()).chain(all(&self.dir).into_iter().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()));
        dirs.flat_map(|d| {
            let mut logs: Vec<PathBuf> = all(&d).into_iter().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "log")).collect();
            logs.sort();
            logs.split_off(logs.len().saturating_sub(2))
        })
        .collect()
    }

    fn read(&mut self) {
        use std::io::{Read, Seek, SeekFrom};
        for p in self.files() {
            let from = self.seen.entry(p.clone()).or_default();
            let mut new = vec![];
            if let Ok(mut f) = std::fs::File::open(&p)
                && f.seek(SeekFrom::Start(*from)).is_ok()
                && f.read_to_end(&mut new).is_ok()
                && !new.is_empty()
            {
                *from += new.len() as u64;
                self.fresh.entry(p).or_default().extend(new);
            }
        }
    }

    fn events(&self) -> Vec<Event> {
        self.fresh.values().flat_map(|b| events(String::from_utf8_lossy(b).trim_start_matches('\u{feff}'))).collect()
    }

    /// Дошла ли до журнала отметка с этим числом.
    pub fn reached(&self, mark: u64) -> bool {
        let m = mark.to_string();
        // Разбирать записи стоит, только когда число уже есть в новом.
        self.fresh.values().any(|b| b.windows(m.len()).any(|w| w == m.as_bytes())) && self.events().iter().any(|e| e.sql.contains(&m))
    }

    /// Планы по запросам пакета: перед каждым запросом стоит отметка mark + номер, после последнего ещё одна.
    pub fn collect(&self, mark: u64, count: usize) -> Vec<Value> {
        let all = self.events();
        let at = |n: usize| all.iter().position(|e| e.sql.contains(&(mark + n as u64).to_string()));
        (0..count).map(|i| {
            let (Some(a), Some(b)) = (at(i), at(i + 1)) else { return json!([]) };
            all.get(a + 1..b).unwrap_or_default().iter().filter(|e| e.context.contains(RUN)).map(|e| json!({"sql": e.sql.trim(), "plan": e.plan.trim(), "ms": e.us as f64 / 1000.0, "notes": notes(&e.plan)})).collect()
        }).collect()
    }
}

/// Папка журнала бывает сетевой, поэтому читаем в стороне от остальной работы.
async fn aside<T: Send + Default + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap_or_default()
}

/// Физические имена таблиц в запросах.
pub fn tables(plans: &[Value]) -> Vec<String> {
    let re = Regex::new(r"(?i)\b_[a-z]+\d*[a-z0-9_]*\b").unwrap();
    let mut out: Vec<String> = plans.iter().filter_map(|p| p.as_array()).flatten().filter_map(|p| p["sql"].as_str()).flat_map(|s| re.find_iter(s).map(|m| m.as_str().to_lowercase()).collect::<Vec<_>>()).collect();
    out.sort();
    out.dedup();
    out
}

/// Заменить физические имена на имена из конфигурации.
pub fn rename(plans: &mut [Value], names: &Value) {
    let mut map = HashMap::new();
    for t in names.as_array().into_iter().flatten() {
        for f in t["fields"].as_array().into_iter().flatten() {
            map.entry(f[0].as_str().unwrap_or("").to_lowercase()).or_insert_with(|| f[1].as_str().unwrap_or("").to_owned());
        }
        map.insert(t["table"].as_str().unwrap_or("").to_lowercase(), t["name"].as_str().unwrap_or("").to_owned());
    }
    let re = Regex::new(r"(?i)\b_[a-z0-9_]+\b").unwrap();
    let change = |s: &str| re.replace_all(s, |c: &regex::Captures| map.get(&c[0].to_lowercase()).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| c[0].to_owned())).into_owned();
    for p in plans.iter_mut().filter_map(|p| p.as_array_mut()).flatten() {
        for k in ["sql", "plan"] {
            p[k] = change(p[k].as_str().unwrap_or("")).into();
        }
        p["notes"] = p["notes"].as_array().into_iter().flatten().filter_map(|n| n.as_str()).map(&change).collect();
    }
}

/// Что в плане обычно и есть причина медленного запроса.
fn notes(plan: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut add = |s: String| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    for (re, what) in [
        (r"(?m)^\s*(\S+)\s+\(\w+\)\s+FULL SCAN", "Таблица просматривается целиком"),
        (r"(?:Table Scan|Clustered Index Scan)\(OBJECT:\((?:\[[^\]]*\]\.){0,2}\[([^\]]+)\]", "Таблица просматривается целиком"),
        (r"\bIndex Scan\(OBJECT:\((?:\[[^\]]*\]\.){0,2}\[([^\]]+)\]", "Индекс просматривается целиком"),
        (r"Seq Scan on (?:\w+\.)?(\w+)", "Таблица просматривается целиком"),
        (r"(?:Key|RID) Lookup\(OBJECT:\((?:\[[^\]]*\]\.){0,2}\[([^\]]+)\]", "Индекс не содержит нужных полей, за ними идут в таблицу"),
    ] {
        for c in Regex::new(re).unwrap().captures_iter(plan) {
            // Кластерный просмотр уже назван таблицей.
            let clustered = c.get(0).is_some_and(|m| m.as_str().starts_with("Index Scan") && plan[..m.start()].ends_with("Clustered "));
            if !clustered && !c[1].starts_with('#') && !c[1].to_lowercase().starts_with("tt") {
                add(format!("{what}: {}", &c[1]));
            }
        }
    }
    let num = |k: &str| Regex::new(&format!(r"{k} = (\d+)")).unwrap().captures(plan).and_then(|c| c[1].parse::<u64>().ok());
    if let (Some(a), Some(b)) = (num("RecordsScanned"), num("ResultRecords"))
        && a > 1000
        && a > b.max(1) * 20
    {
        add(format!("Прочитано записей: {a}, в результат попало: {b}. Поможет отбор по индексу"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const LOG: &str = "\u{feff}32:42.7-3,DBV8DBEng,1,process=1cv8c,Sql='SELECT\n7000001',planSQLText='Fields:(\n)',Rows=1,Context='Ф\nОтметка.Выполнить();'\n32:42.8-1,DBV8DBEng,1,Sql=\"SELECT 'а'\",Func=getExecSQLStatistics,Context='Результат = Запрос.Выполнить();'\n32:42.9-2500,DBV8DBEng,1,Sql=\"SELECT T1._Fld7 FROM _Reference5 T1 WHERE T1._Code = 'а,''б'\",NParams=0,planSQLText='Fields:(\n    T1._Fld7\n)\n_REFERENCE5 (T1) FULL SCAN\n\nStatistics: RecordsScanned = 5000, ParseTime = 0, ResultRecords = 2',Rows=2,Context='Ф\n\tРезультат = Запрос.Выполнить();'\n32:43.0-3,DBV8DBEng,1,Sql='SELECT\n7000002',Context='Отметка.Выполнить();'\n";

    #[test]
    fn reads_log() {
        let dir = std::env::temp_dir().join(format!("ai1c-plan-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("1cv8c_1")).unwrap();
        let file = dir.join("1cv8c_1/1.log");
        std::fs::write(&file, LOG.replace("7000002", "7000003")).unwrap();
        let mut log = Log::new(&dir);
        // Запись приходит частями, граница бывает и посреди буквы.
        use std::io::Write;
        let mut f = std::fs::File::options().append(true).open(&file).unwrap();
        let cut = LOG.find('Ф').unwrap() + 1;
        for part in [&LOG.as_bytes()[..cut], &LOG.as_bytes()[cut..]] {
            assert!(!log.reached(7000002));
            f.write_all(part).unwrap();
            log.read();
        }
        assert!(log.reached(7000002) && !log.reached(7000003));
        let mut v = log.collect(7000001, 1);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(v[0].as_array().unwrap().len(), 1, "{v:?}");
        assert_eq!((v[0][0]["ms"].as_f64(), tables(&v)), (Some(2.5), vec!["_code".to_owned(), "_fld7".into(), "_reference5".into()]));
        rename(&mut v, &json!([{"table": "_Reference5", "name": "Справочник.Товары", "fields": [["_Fld7", "Артикул"], ["_Code", "Код"]]}]));
        assert!(v[0][0]["sql"].as_str().unwrap().contains("T1.Артикул FROM Справочник.Товары T1 WHERE T1.Код"));
        assert_eq!(v[0][0]["notes"], json!(["Таблица просматривается целиком: Справочник.Товары", "Прочитано записей: 5000, в результат попало: 2. Поможет отбор по индексу"]));
    }

    #[test]
    fn notes_other_databases() {
        assert_eq!(notes("|--Clustered Index Scan(OBJECT:([b].[dbo].[_Reference5].[PK] AS [T1]))\n |--Index Seek(OBJECT:([b].[dbo].[_Reference6].[i]))"), ["Таблица просматривается целиком: _Reference5"]);
        assert_eq!(notes("Hash Join\n  ->  Seq Scan on _reference5 t1  (cost=0..1)\n  -> Index Scan using x on _reference6"), ["Таблица просматривается целиком: _reference5"]);
        assert!(settings("C:\\a&b").contains("location=\"C:\\a&amp;b\""));
    }
}
