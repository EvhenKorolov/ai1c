//! Журнал регистрации 1С: текстовый (.lgf и .lgp) и прежний в SQLite (.lgd). Файлы только читаются.
use crate::{audit, project, start};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// Сколько записей показываем. Считаем при этом все.
const SHOW: usize = 1000;
const CHUNK: u64 = 8 << 20;
static DONE: AtomicU64 = AtomicU64::new(0);
static ALL: AtomicU64 = AtomicU64::new(0);
static STOP: AtomicBool = AtomicBool::new(false);

pub fn progress() -> Value {
    json!([DONE.load(Relaxed), ALL.load(Relaxed)])
}
pub fn stop() {
    STOP.store(true, Relaxed);
}

/// Что ищем. Время как в самом журнале: ГГГГММДДччммсс.
#[derive(Default)]
pub struct Ask {
    pub from: u64,
    pub to: u64,
    /// Буквы уровней, пусто: все.
    pub levels: String,
    pub text: String,
    pub user: String,
}

#[derive(Default, Clone, Debug)]
struct Note {
    time: u64,
    level: u8,
    status: u8,
    user: String,
    computer: String,
    app: String,
    event: String,
    comment: String,
    object: String,
    data: String,
    session: u64,
}

// ---------- где лежит ----------
fn holds(p: &Path) -> bool {
    p.join("1Cv8.lgf").is_file() || p.join("1Cv8.lgd").is_file()
}

/// Папка журнала для базы из списка или для указанной папки.
pub fn locate(base: &str) -> Result<PathBuf, String> {
    let known = start::bases().into_iter().find(|b| b.name == base).map(|b| b.connect);
    let get = |k: &str| known.as_deref()?.split(';').find_map(|p| p.trim().strip_prefix(k)).map(|v| v.trim_matches('"').to_owned());
    if let (Some(server), Some(name)) = (get("Srvr="), get("Ref=")) {
        return cluster(&name).ok_or(format!("База работает на сервере {server}. Её журнал лежит на том компьютере в папке srvinfo, внутри reg_1541 и папки базы. Укажите папку 1Cv8Log вручную, если она доступна"));
    }
    if get("ws=").is_some() {
        return Err("База открывается через веб-сервер, её журнал с этого компьютера не прочитать".into());
    }
    let dir = PathBuf::from(get("File=").unwrap_or_else(|| base.to_owned()));
    if base.is_empty() || !dir.is_dir() {
        return Err(if base.is_empty() { "Выберите базу".into() } else { format!("Папка базы не найдена: {}", dir.display()) });
    }
    [dir.join("1Cv8Log"), dir.clone()].into_iter().find(|p| holds(p)).ok_or("В этой папке нет журнала регистрации: файлов 1Cv8.lgf или 1Cv8.lgd".into())
}

/// Журнал базы на сервере 1С этого же компьютера.
fn cluster(name: &str) -> Option<PathBuf> {
    static BASE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"\{([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}),"([^"]+)","#).unwrap());
    let roots = crate::platform::homes().into_iter().map(|d| d.join("srvinfo"));
    roots.flat_map(|r| std::fs::read_dir(r).into_iter().flatten().flatten().map(|e| e.path())).find_map(|reg| {
        let list = project::read(&reg.join("1CV8Clst.lst")).ok()?;
        BASE.captures_iter(&list).filter(|c| c[2].to_lowercase() == name.to_lowercase()).map(|c| reg.join(&c[1]).join("1Cv8Log")).find(|p| holds(p))
    })
}

// ---------- текстовый формат ----------
/// Конец записи, которая начинается с фигурной скобки. Кавычки внутри строк удвоены.
fn close(b: &[u8]) -> Option<usize> {
    let (mut depth, mut quoted) = (0, false);
    for (i, c) in b.iter().enumerate() {
        match c {
            b'"' => quoted = !quoted,
            b'{' if !quoted => depth += 1,
            b'}' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

fn fields(b: &[u8]) -> Vec<&[u8]> {
    let b = b.strip_prefix(b"{").and_then(|b| b.strip_suffix(b"}")).unwrap_or(b);
    let (mut out, mut from, mut depth, mut quoted) = (Vec::with_capacity(20), 0, 0, false);
    for (i, c) in b.iter().enumerate() {
        match c {
            b'"' => quoted = !quoted,
            b'{' if !quoted => depth += 1,
            b'}' if !quoted => depth -= 1,
            b',' if !quoted && depth == 0 => {
                out.push(b[from..i].trim_ascii());
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(b[from..].trim_ascii());
    out
}

fn string(b: &[u8]) -> String {
    let t = String::from_utf8_lossy(b);
    match t.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        Some(t) => t.replace("\"\"", "\"").replace('\r', ""),
        None => t.into_owned(),
    }
}

fn number(b: &[u8]) -> u64 {
    b.iter().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).fold(0, |n, c| n.wrapping_mul(10).wrapping_add((c - b'0') as u64))
}

/// Значения из данных записи: {"S","текст"}, {"P",{6,{"S","а"},…}}.
fn values(b: &[u8], out: &mut Vec<String>) {
    if !b.starts_with(b"{") {
        return;
    }
    let f = fields(b);
    if let ([kind, v], true) = (&f[..], f[0].starts_with(b"\"")) && !v.starts_with(b"{") {
        let v = string(v);
        if *kind != b"\"U\"" && !v.trim().is_empty() {
            out.push(v);
        }
        return;
    }
    f.iter().for_each(|x| values(x, out));
}

#[derive(Default)]
struct Names([HashMap<u64, String>; 6]);

impl Names {
    fn get(&self, kind: usize, code: u64) -> String {
        self.0[kind].get(&code).cloned().unwrap_or_default()
    }
}

fn dictionary(path: &Path) -> Result<Names, String> {
    let b = std::fs::read(path).map_err(denied)?;
    let mut names = Names::default();
    let mut at = 0;
    while let Some(p) = b[at..].iter().position(|c| *c == b'{').map(|p| at + p) {
        let Some(end) = close(&b[p..]) else { break };
        let f = fields(&b[p..p + end]);
        let (kind, last) = (number(f[0]) as usize, f.len() - 1);
        // Пользователь, компьютер, приложение, событие, объект.
        if let (1..=5, true) = (kind, last >= 2) {
            names.0[kind].insert(number(f[last]), string(f[last - 1]));
        }
        at = p + end;
    }
    Ok(names)
}

fn denied(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied { "Нет прав на чтение папки журнала. Запустите помощника от имени пользователя, которому она доступна, или скопируйте журнал в другую папку".into() } else { format!("Журнал не прочитан: {e}") }
}

/// Начало записи: «{», четырнадцать цифр, запятая, состояние транзакции, запятая.
fn starts(b: &[u8]) -> bool {
    b.len() > 18 && b[0] == b'{' && b[1..15].iter().all(u8::is_ascii_digit) && b[15] == b',' && b"NURC".contains(&b[16]) && b[17] == b','
}

fn begin(b: &[u8], from: usize) -> Option<usize> {
    (from..b.len()).find(|i| b[*i] == b'{' && (*i == 0 || b[i - 1] == b'\n') && starts(&b[*i..]))
}

/// Записи одного файла от новых к старым. Файл читается с конца частями: журналы бывают в десятки гигабайт.
fn walk(path: &Path, from: u64, chunk: u64, each: &mut impl FnMut(&[u8])) -> Result<(), String> {
    let mut f = File::open(path).map_err(denied)?;
    let mut end = f.metadata().map_err(denied)?.len();
    let mut rest: Vec<u8> = vec![];
    while end > 0 && !STOP.load(Relaxed) {
        let at = end.saturating_sub(chunk);
        let mut b = vec![0; (end - at) as usize];
        f.seek(SeekFrom::Start(at)).and_then(|_| f.read_exact(&mut b)).map_err(denied)?;
        DONE.fetch_add(end - at, Relaxed);
        end = at;
        b.extend_from_slice(&rest);
        let Some(first) = begin(&b, 0) else {
            rest = b;
            continue;
        };
        let mut list = vec![];
        let mut p = first;
        loop {
            match close(&b[p..]) {
                Some(n) => {
                    list.push((p, p + n));
                    p += n;
                }
                // Последняя запись ещё пишется.
                None => p += 1,
            }
            let Some(next) = begin(&b, p) else { break };
            p = next;
        }
        list.iter().rev().for_each(|(a, z)| each(&b[*a..*z]));
        if number(&b[first..first + 16]) < from {
            break;
        }
        b.truncate(first);
        rest = b;
    }
    Ok(())
}

fn note(b: &[u8], names: &Names) -> Option<Note> {
    let f = fields(b);
    if f.len() < 13 {
        return None;
    }
    let mut data = vec![];
    values(f[11], &mut data);
    let shown = string(f[12]);
    if !shown.is_empty() {
        data.insert(0, shown);
    }
    data.dedup();
    Some(Note { time: number(f[0]), level: *f[8].first()?, status: *f[1].first()?, user: names.get(1, number(f[3])), computer: names.get(2, number(f[4])), app: names.get(3, number(f[5])), event: names.get(4, number(f[7])), comment: string(f[9]), object: names.get(5, number(f[10])), data: data.join(", "), session: f.get(16).map_or(0, |x| number(x)) })
}

fn text_log(dir: &Path, ask: &Ask, each: &mut impl FnMut(Note)) -> Result<(), String> {
    let names = dictionary(&dir.join("1Cv8.lgf"))?;
    let mut files: Vec<(u64, PathBuf, u64)> = std::fs::read_dir(dir).map_err(denied)?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lgp"))).map(|p| (number(p.file_stem().unwrap_or_default().to_string_lossy().as_bytes()), p.metadata().map_or(0, |m| m.len()), p)).map(|(a, n, p)| (a, p, n)).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    // Имя файла: когда он начат. Нужны начатые до конца срока и ещё один, начатый до его начала.
    let first = files.iter().position(|f| f.0 <= ask.from).map_or(files.len(), |i| i + 1);
    files.truncate(first);
    files.retain(|f| f.0 <= ask.to);
    ALL.store(files.iter().map(|f| f.2).sum(), Relaxed);
    for (_, p, _) in files {
        walk(&p, ask.from, CHUNK, &mut |b| {
            let time = number(&b[..16]);
            if (ask.from..=ask.to).contains(&time) && let Some(n) = note(b, &names) {
                each(n);
            }
        })?;
    }
    Ok(())
}

// ---------- прежний формат ----------
/// SQLite есть в самой Windows, отдельная библиотека не нужна.
mod lite {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows::core::{PCSTR, w};

    type P = *mut c_void;
    struct Api {
        open: unsafe extern "system" fn(*const c_char, *mut P, c_int, *const c_char) -> c_int,
        close: unsafe extern "system" fn(P) -> c_int,
        prepare: unsafe extern "system" fn(P, *const c_char, c_int, *mut P, *mut P) -> c_int,
        step: unsafe extern "system" fn(P) -> c_int,
        finalize: unsafe extern "system" fn(P) -> c_int,
        int: unsafe extern "system" fn(P, c_int) -> i64,
        text: unsafe extern "system" fn(P, c_int) -> *const c_char,
        wait: unsafe extern "system" fn(P, c_int) -> c_int,
        error: unsafe extern "system" fn(P) -> *const c_char,
    }
    pub struct Db(Api, P);
    pub struct Row<'a>(&'a Api, P);

    impl Drop for Db {
        fn drop(&mut self) {
            unsafe { (self.0.close)(self.1) };
        }
    }
    impl Row<'_> {
        pub fn int(&self, i: i32) -> i64 {
            unsafe { (self.0.int)(self.1, i) }
        }
        pub fn text(&self, i: i32) -> String {
            let p = unsafe { (self.0.text)(self.1, i) };
            if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
        }
    }
    impl Db {
        pub fn open(path: &std::path::Path, write: bool) -> Result<Self, String> {
            let api = unsafe {
                let lib = LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| "В этой версии Windows нет SQLite, журнал .lgd не прочитать".to_owned())?;
                macro_rules! get {
                    ($n:literal) => {
                        std::mem::transmute(GetProcAddress(lib, PCSTR(concat!($n, "\0").as_ptr())).ok_or("SQLite в этой Windows устарел")?)
                    };
                }
                Api { open: get!("sqlite3_open_v2"), close: get!("sqlite3_close"), prepare: get!("sqlite3_prepare_v2"), step: get!("sqlite3_step"), finalize: get!("sqlite3_finalize"), int: get!("sqlite3_column_int64"), text: get!("sqlite3_column_text"), wait: get!("sqlite3_busy_timeout"), error: get!("sqlite3_errmsg") }
            };
            let name = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
            let mut db = std::ptr::null_mut();
            // Только чтение: 1; для проверок чтение, запись и создание.
            let code = unsafe { (api.open)(name.as_ptr(), &mut db, if write { 6 } else { 1 }, std::ptr::null()) };
            let me = Self(api, db);
            if code != 0 {
                return Err(format!("Журнал не открыт: {}", me.why()));
            }
            unsafe { (me.0.wait)(db, 3000) };
            Ok(me)
        }
        fn why(&self) -> String {
            let p = unsafe { (self.0.error)(self.1) };
            if p.is_null() { "неизвестная ошибка".into() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
        }
        /// Пройти строки ответа. Обработчик возвращает ложь, когда хватит.
        pub fn each(&self, sql: &str, mut f: impl FnMut(Row) -> bool) -> Result<(), String> {
            let sql = CString::new(sql).map_err(|e| e.to_string())?;
            let mut q = std::ptr::null_mut();
            if unsafe { (self.0.prepare)(self.1, sql.as_ptr(), -1, &mut q, std::ptr::null_mut()) } != 0 {
                return Err(format!("Журнал не прочитан: {}", self.why()));
            }
            let end = loop {
                match unsafe { (self.0.step)(q) } {
                    100 => if !f(Row(&self.0, q)) { break Ok(()) },
                    101 => break Ok(()),
                    _ => break Err(format!("Журнал не прочитан: {}", self.why())),
                }
            };
            unsafe { (self.0.finalize)(q) };
            end
        }
    }
}

/// Время .lgd: десятитысячные доли секунды от начала нашей эры.
fn ticks(t: u64) -> i64 {
    let (y, m, d) = ((t / 10_000_000_000) as i64, (t / 100_000_000 % 100) as i64, (t / 1_000_000 % 100) as i64);
    let (y1, m1) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * y1 + y1.div_euclid(4) - y1.div_euclid(100) + y1.div_euclid(400) + (153 * m1 + 2) / 5 + d - 1 - 306;
    let s = t % 1_000_000;
    (days * 86400 + (s / 10000 * 3600 + s / 100 % 100 * 60 + s % 100) as i64) * 10000
}
fn stamp(ticks: i64) -> u64 {
    let (z, s) = (ticks.div_euclid(10000).div_euclid(86400) + 306, ticks.div_euclid(10000).rem_euclid(86400) as u64);
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y * 10000 + m * 100 + d) as u64 * 1_000_000 + s / 3600 * 10000 + s / 60 % 60 * 100 + s % 60
}

/// День по местному времени: 31.12.2026.
pub fn day(t: std::time::SystemTime) -> Option<String> {
    use windows::Win32::{Foundation::FILETIME, Storage::FileSystem::FileTimeToLocalFileTime};
    let utc = (t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() + 11_644_473_600) * 10_000_000;
    let mut own = FILETIME::default();
    unsafe { FileTimeToLocalFileTime(&FILETIME { dwLowDateTime: utc as u32, dwHighDateTime: (utc >> 32) as u32 }, &mut own) }.ok()?;
    let secs = (u64::from(own.dwHighDateTime) << 32 | u64::from(own.dwLowDateTime)) / 10_000_000;
    // Windows считает время с 1601 года.
    let d = stamp(ticks(16010101000000) + secs as i64 * 10000) / 1_000_000;
    Some(format!("{:02}.{:02}.{}", d % 100, d / 100 % 100, d / 10000))
}

fn base_log(file: &Path, ask: &Ask, each: &mut impl FnMut(Note)) -> Result<(), String> {
    let db = lite::Db::open(file, false)?;
    let mut names = Names::default();
    for (kind, table) in ["", "UserCodes", "ComputerCodes", "AppCodes", "EventCodes", "MetadataCodes"].iter().enumerate().skip(1) {
        db.each(&format!("SELECT code, name FROM {table}"), |r| { names.0[kind].insert(r.int(0) as u64, string(r.text(1).as_bytes())); true })?;
    }
    let (from, to) = (ticks(ask.from.max(10101000000)), ticks(ask.to) + 9999);
    db.each(&format!("SELECT count(*) FROM EventLog WHERE date BETWEEN {from} AND {to}"), |r| { ALL.store(r.int(0) as u64, Relaxed); false })?;
    db.each(&format!("SELECT date, severity, userCode, computerCode, appCode, eventCode, comment, metadataCodes, data, dataPresentation, session FROM EventLog WHERE date BETWEEN {from} AND {to} ORDER BY date DESC, rowID DESC"), |r| {
        DONE.fetch_add(1, Relaxed);
        let mut data = vec![];
        values(r.text(8).as_bytes(), &mut data);
        let shown = r.text(9);
        if !shown.is_empty() {
            data.insert(0, shown);
        }
        data.dedup();
        let code = |i| r.int(i) as u64;
        each(Note { time: stamp(r.int(0)), level: match r.int(1) { 2 => b'W', 3 => b'E', 4 => b'N', _ => b'I' }, status: b'N', user: names.get(1, code(2)), computer: names.get(2, code(3)), app: names.get(3, code(4)), event: names.get(4, code(5)), comment: r.text(6).replace('\r', ""), object: names.get(5, number(r.text(7).as_bytes())), data: data.join(", "), session: code(10) });
        !STOP.load(Relaxed)
    })
}

// ---------- слова ----------
/// Имена событий и приложений как в самой 1С.
fn title(event: &str) -> String {
    const EVENTS: [(&str, &str); 46] = [
        ("Session.Start", "Сеанс. Начало"), ("Session.Finish", "Сеанс. Завершение"), ("Session.Authentication", "Сеанс. Аутентификация"), ("Session.AuthenticationError", "Сеанс. Ошибка аутентификации"), ("Session.AuthenticationFirstFactor", "Сеанс. Аутентификация, первый фактор"),
        ("Transaction.Begin", "Транзакция. Начало"), ("Transaction.Commit", "Транзакция. Фиксация"), ("Transaction.Rollback", "Транзакция. Отмена"),
        ("Data.New", "Данные. Добавление"), ("Data.Update", "Данные. Изменение"), ("Data.Delete", "Данные. Удаление"), ("Data.Post", "Данные. Проведение"), ("Data.Unpost", "Данные. Отмена проведения"), ("Data.TotalsPeriodUpdate", "Данные. Изменение периода итогов"), ("Data.TotalsMinPeriodUpdate", "Данные. Изменение минимального периода итогов"),
        ("Data.NewPredefinedData", "Данные. Добавление предопределённых"), ("Data.UpdatePredefinedData", "Данные. Изменение предопределённых"), ("Data.DeletePredefinedData", "Данные. Удаление предопределённых"), ("Data.SetPredefinedDataInitialization", "Данные. Заполнение предопределённых"), ("Data.SetStandardODataInterfaceContent", "Данные. Изменение состава OData"), ("Data.NewVersion", "Данные. Новая версия"), ("Data.DeleteVersions", "Данные. Удаление версий"),
        ("Job.Start", "Фоновое задание. Запуск"), ("Job.Succeed", "Фоновое задание. Успешное завершение"), ("Job.Fail", "Фоновое задание. Ошибка выполнения"), ("Job.Cancel", "Фоновое задание. Отмена"), ("Job.Terminate", "Фоновое задание. Принудительное завершение"),
        ("User.New", "Пользователи. Добавление"), ("User.Update", "Пользователи. Изменение"), ("User.Delete", "Пользователи. Удаление"), ("User.AuthenticationLock", "Пользователи. Блокировка аутентификации"),
        ("Access.Access", "Доступ. Доступ"), ("Access.AccessDenied", "Доступ. Отказ в доступе"),
        ("InfoBase.ConfigUpdate", "База. Изменение конфигурации"), ("InfoBase.DBConfigUpdate", "База. Изменение конфигурации базы данных"), ("InfoBase.DBConfigUpdateStart", "База. Начало обновления конфигурации базы данных"), ("InfoBase.EventLogSettingsUpdate", "База. Изменение настроек журнала"), ("InfoBase.EventLogReduce", "База. Сокращение журнала"), ("InfoBase.InfoBaseAdmParamsUpdate", "База. Изменение параметров"), ("InfoBase.MasterNodeUpdate", "База. Изменение главного узла"), ("InfoBase.RegionalSettingsUpdate", "База. Изменение региональных установок"), ("InfoBase.PredefinedDataUpdate", "База. Обновление предопределённых данных"), ("InfoBase.TARInfo", "База. Проверка и исправление, сообщение"), ("InfoBase.TARMess", "База. Проверка и исправление, предупреждение"), ("InfoBase.TARImportant", "База. Проверка и исправление, ошибка"),
        ("PerformError", "Ошибка выполнения"),
    ];
    let key = event.replace("_$", "").replace("$_", "");
    if !event.starts_with("_$") {
        return event.to_owned();
    }
    EVENTS.iter().find(|e| e.0 == key).map_or(key, |e| e.1.into())
}
fn app(a: &str) -> &str {
    match a {
        "1CV8" => "Толстый клиент",
        "1CV8C" => "Тонкий клиент",
        "WebClient" => "Веб-клиент",
        "Designer" => "Конфигуратор",
        "COMConnection" => "Внешнее соединение",
        "BackgroundJob" => "Фоновое задание",
        "SystemBackgroundJob" => "Системное фоновое задание",
        "WSConnection" => "Веб-сервис",
        "HTTPServiceConnection" => "HTTP-сервис",
        "SrvrConsole" => "Консоль кластера",
        "JobScheduler" => "Планировщик заданий",
        x => x,
    }
}

/// Строка модуля из текста ошибки: {ОбщийМодуль.Курсы.Модуль(5)}.
static PLACE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\{(?:[^{}.()]{0,80}\s)?((?:[\p{L}\p{N}_]+\.)+[\p{L}\p{N}_]+)\((\d+)(?:,\s*\d+)?\)\}?").unwrap());

/// Файл выгрузки и строка по имени модуля из ошибки.
pub fn place(root: &Path, text: &str) -> Result<Value, String> {
    let c = PLACE.captures(text).ok_or("Здесь нет ссылки на строку модуля")?;
    let p: Vec<&str> = c[1].split('.').collect();
    let line = c[2].parse::<usize>().unwrap_or(1).max(1) - 1;
    let file = |m: &str| match m {
        "МодульОбъекта" => "ObjectModule",
        "МодульМенеджера" => "ManagerModule",
        "МодульНабораЗаписей" => "RecordSetModule",
        "МодульМенеджераЗначения" => "ValueManagerModule",
        "МодульКоманды" => "CommandModule",
        _ => "Module",
    };
    let rel = match p[..] {
        [m] | ["Конфигурация", m] => format!("Ext/{}.bsl", match m { "МодульСеанса" => "SessionModule", "МодульВнешнегоСоединения" => "ExternalConnectionModule", "МодульОбычногоПриложения" => "OrdinaryApplicationModule", _ => "ManagedApplicationModule" }),
        [kind, name, ref more @ ..] => {
            let dir = project::kinds().find(|k| k.1.to_lowercase() == kind.to_lowercase()).ok_or(format!("Модуль {} не из конфигурации", &c[1]))?.0;
            match more {
                ["Форма", form, ..] if kind != "ОбщаяФорма" => format!("{dir}/{name}/Forms/{form}/Ext/Form/Module.bsl"),
                ["Команда", cmd, ..] => format!("{dir}/{name}/Commands/{cmd}/Ext/CommandModule.bsl"),
                ["Форма", ..] => format!("{dir}/{name}/Ext/Form/Module.bsl"),
                [m, ..] => format!("{dir}/{name}/Ext/{}.bsl", file(m)),
                [] => format!("{dir}/{name}/Ext/Module.bsl"),
            }
        }
        [] => unreachable!(),
    };
    let mut v = audit::open(root, &rel).map_err(|_| format!("Модуля {} нет в выгрузке", &c[1]))?;
    v["line"] = json!(line + 1);
    Ok(v)
}

/// Одинаковые ошибки: числа, ссылки и имена в кавычках у них разные.
fn alike(n: &Note) -> String {
    static VARY: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}|"[^"]{0,200}"|\d+"#).unwrap());
    let line = n.comment.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    format!("{}{}|{}", n.level as char, n.event, VARY.replace_all(&line.chars().take(300).collect::<String>(), "…"))
}

/// Ответ странице: последние записи, счёт по уровням и самые частые ошибки.
pub fn page(dir: &Path, ask: &Ask) -> Result<Value, String> {
    [&DONE, &ALL].iter().for_each(|x| x.store(0, Relaxed));
    STOP.store(false, Relaxed);
    let (text, user) = (ask.text.trim().to_lowercase(), ask.user.trim().to_lowercase());
    let mut count = [0u64; 4];
    let mut list: Vec<Value> = vec![];
    let mut total = 0u64;
    let mut same: HashMap<String, (u64, Value)> = HashMap::new();
    let mut users: HashMap<String, u64> = HashMap::new();
    let mut take = |n: Note| {
        let event = title(&n.event);
        if !user.is_empty() && n.user.to_lowercase() != user {
            return;
        }
        if !text.is_empty() && ![&event, &n.comment, &n.object, &n.data, &n.user].iter().any(|s| s.to_lowercase().contains(&text)) {
            return;
        }
        count["EWIN".bytes().position(|c| c == n.level).unwrap_or(2)] += 1;
        *users.entry(n.user.clone()).or_default() += 1;
        if !ask.levels.is_empty() && !ask.levels.as_bytes().contains(&n.level) {
            return;
        }
        total += 1;
        let long = |s: &str, max: usize| if s.chars().count() > max { s.chars().take(max).collect::<String>() + "…" } else { s.to_owned() };
        let row = || {
            let places: Vec<String> = PLACE.find_iter(&n.comment).map(|m| m.as_str().to_owned()).take(12).collect();
            json!([n.time.to_string(), (n.level as char).to_string(), event, n.user, app(&n.app), n.computer, long(&n.comment, 6000), n.object, long(&n.data, 1500), n.session, (n.status as char).to_string(), places])
        };
        if matches!(n.level, b'E' | b'W') {
            let key = alike(&n);
            if let Some(x) = same.get_mut(&key) {
                x.0 += 1;
            } else if same.len() < 5000 {
                same.insert(key, (1, row()));
            }
        }
        if list.len() < SHOW {
            list.push(row());
        }
    };
    // Прежний и новый формат могут лежать рядом: рабочий тот, что записан позже.
    let when = |f: &str| dir.join(f).metadata().and_then(|m| m.modified()).ok();
    let old = when("1Cv8.lgd").filter(|_| dir.join("1Cv8.lgd").metadata().is_ok_and(|m| m.len() > 0));
    if old.is_some() && old > when("1Cv8.lgf") { base_log(&dir.join("1Cv8.lgd"), ask, &mut take)? } else { text_log(dir, ask, &mut take)? }
    let mut same: Vec<(u64, Value)> = same.into_values().filter(|x| x.0 > 1).collect();
    same.sort_by_key(|x| std::cmp::Reverse(x.0));
    let mut users: Vec<(String, u64)> = users.into_iter().filter(|u| !u.0.is_empty()).collect();
    users.sort_by_key(|x| std::cmp::Reverse(x.1));
    Ok(json!({"list": list, "count": count, "total": total, "same": same.iter().take(30).collect::<Vec<_>>(), "users": users.iter().take(200).map(|u| &u.0).collect::<Vec<_>>(), "stopped": STOP.load(Relaxed), "folder": dir.to_string_lossy()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    const DICT: &str = "\u{feff}1CV8LOG(ver 2.0)\r\nid\r\n\r\n{1,071523a4-516f-4fce-ba4b-0d11ab7a1893,\"Иванов \"\"И\"\"\",1},\r\n{3,\"1CV8C\",1},\r\n{4,\"_$PerformError$_\",1},\r\n{4,\"Обмен.Загрузка\",2},\r\n{11,\r\n{0},1},\r\n{5,071523a4-516f-4fce-ba4b-0d11ab7a1893,\"Документ.Заказ\",3}";
    fn rec(time: u64, level: char, event: u8, comment: &str) -> String {
        format!("{{{time},N,\r\n{{0,0}},1,1,1,1,{event},{level},\"{}\",3,\r\n{{\"P\",\r\n{{6,\r\n{{\"S\",\"\"}},\r\n{{\"S\",\"да}}нные\"}}\r\n}}\r\n}},\"Заказ 1\",0,0,0,7,0,\r\n{{0}}\r\n}}", comment.replace('"', "\"\""))
    }
    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ai1c-log-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn reads_text() {
        let d = folder("t");
        std::fs::write(d.join("1Cv8.lgf"), DICT).unwrap();
        let day = |n: u64, m: std::ops::Range<u64>| format!("\u{feff}1CV8LOG(ver 2.0)\r\nid\r\n\r\n{}", m.map(|i| rec(20261200000000 + n * 1000000 + i, if i % 3 == 0 { 'E' } else { 'I' }, 1 + (i % 2) as u8, &format!("{{ОбщийМодуль.Курсы.Модуль({i})}}: Поле \"Код{i}\" {{не}} найдено\r\nещё"))).collect::<Vec<_>>().join(",\r\n"));
        std::fs::write(d.join("20261201000000.lgp"), day(1, 0..50)).unwrap();
        // У последнего файла запись не дописана.
        std::fs::write(d.join("20261202000000.lgp"), day(2, 0..30) + ",\r\n{20261202000059,N,\r\n{0,0},1,1").unwrap();
        let all = Ask { to: u64::MAX, ..Default::default() };
        let v = page(&d, &all).unwrap();
        assert_eq!((v["total"].as_u64(), v["count"][0].as_u64()), (Some(80), Some(27)));
        let r = &v["list"][0];
        assert_eq!((r[0].as_str().unwrap(), r[2].as_str().unwrap(), r[3].as_str().unwrap(), r[4].as_str().unwrap(), r[7].as_str().unwrap(), r[8].as_str().unwrap(), r[9].as_u64().unwrap()), ("20261202000029", "Обмен.Загрузка", "Иванов \"И\"", "Тонкий клиент", "Документ.Заказ", "Заказ 1, да}нные", 7));
        assert!(r[6].as_str().unwrap().contains("\"Код29\" {не}") && r[11][0] == "{ОбщийМодуль.Курсы.Модуль(29)}");
        assert_eq!(v["same"].as_array().unwrap().len(), 2);
        let some = page(&d, &Ask { from: 20261201000010, to: 20261201000019, levels: "E".into(), text: "ПЕРВ".into(), ..Default::default() }).unwrap();
        assert_eq!(some["total"], 0);
        let some = page(&d, &Ask { from: 20261201000010, to: 20261201000019, levels: "E".into(), text: "код1".into(), ..Default::default() }).unwrap();
        assert_eq!((some["total"].as_u64(), some["count"][2].as_u64()), (Some(3), Some(7)));
        // Чтение мелкими частями даёт те же записи в том же порядке.
        for chunk in [97, 1000] {
            let mut seen = vec![];
            walk(&d.join("20261201000000.lgp"), 0, chunk, &mut |b| seen.push(number(&b[..16]))).unwrap();
            assert_eq!(seen, (0..50).rev().map(|i| 20261201000000 + i).collect::<Vec<u64>>());
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn reads_sqlite() {
        assert_eq!(ticks(19700101000000), 62135596800 * 10000);
        for t in [20261230145522, 20240229235959, 20000301000000, 20261231000000] {
            assert_eq!(stamp(ticks(t)), t);
        }
        let d = folder("s");
        {
            let db = lite::Db::open(&d.join("1Cv8.lgd"), true).unwrap();
            let mut sql = vec!["CREATE TABLE EventLog (rowID INTEGER PRIMARY KEY, severity INTEGER, date INTEGER, userCode INTEGER, computerCode INTEGER, appCode INTEGER, eventCode INTEGER, comment TEXT, metadataCodes TEXT, data TEXT, dataPresentation TEXT, session INTEGER)".to_owned()];
            sql.extend(["User", "Computer", "App", "Event", "Metadata"].iter().flat_map(|t| [format!("CREATE TABLE {t}Codes (code INTEGER, name TEXT)"), format!("INSERT INTO {t}Codes VALUES (1, 'И{t}')")]));
            sql.extend((0..5).map(|i| format!("INSERT INTO EventLog VALUES ({i}, {}, {}, 1, 1, 1, 1, 'Текст {i}', '1', '{{\"S\",\"знач\"}}', '', 2)", if i == 4 { 3 } else { 1 }, ticks(20261230120000 + i))));
            sql.iter().for_each(|s| db.each(s, |_| true).unwrap());
        }
        let v = page(&d, &Ask { from: 20261230120001, to: 20261230120004, ..Default::default() }).unwrap();
        assert_eq!((v["total"].as_u64(), v["count"][0].as_u64()), (Some(4), Some(1)));
        assert_eq!((v["list"][0][0].as_str(), v["list"][0][3].as_str(), v["list"][0][8].as_str()), (Some("20261230120004"), Some("ИUser"), Some("знач")));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn finds_places() {
        let d = folder("p");
        for f in ["CommonModules/Курсы/Ext/Module.bsl", "Documents/Заказ/Forms/Ф/Ext/Form/Module.bsl", "Documents/Заказ/Ext/ObjectModule.bsl"] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), "// код").unwrap();
        }
        let at = |t: &str| place(&d, t).map(|v| (v["title"].as_str().unwrap().to_owned(), v["line"].as_u64().unwrap()));
        assert_eq!(at("Ошибка {ОбщийМодуль.Курсы.Модуль(5)}: текст").unwrap(), ("Общий модуль Курсы".into(), 5));
        assert_eq!(at("{Документ.Заказ.Форма.Ф.Форма(12, 3)}").unwrap().1, 12);
        assert_eq!(at("{МоёРасширение Документ.Заказ.МодульОбъекта(7)}").unwrap().1, 7);
        assert!(at("{ОбщийМодуль.Нет.Модуль(5)}").unwrap_err().contains("нет в выгрузке"));
        assert!(at("просто текст").is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Настоящий журнал своей пробной базы: AI1C_LOG.
    #[test]
    #[ignore]
    fn real_log() {
        let t = std::time::Instant::now();
        let v = page(&locate(&std::env::var("AI1C_LOG").unwrap()).unwrap(), &Ask { to: u64::MAX, ..Default::default() }).unwrap();
        println!("{} записей, {:?}, {:?}\n{:#}", v["total"], v["count"], t.elapsed(), json!(v["list"].as_array().unwrap().iter().take(12).collect::<Vec<_>>()));
    }
}
