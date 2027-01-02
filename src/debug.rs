//! Отладка кода в базе. Помощник запускает свой сервер отладки 1С (dbgs.exe) и говорит с ним
//! по HTTP так же, как конфигуратор, поэтому отладка в самом конфигураторе от этого не страдает.
//!
//! Простые условия проверяет сама 1С. Счётчики, запись в журнал, шаги до изменения значения
//! и история остановок сделаны здесь, поэтому работают на любой версии платформы.
use crate::dbgs::Dbgs;
use crate::{onec, project};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, watch};

mod deep;

const NS: &str = "http://v8.1c.ru/8.3/debugger/";
const COMMON: &str = "d5963243-262e-4398-b4d7-fb16d06484f6";
const FORM: &str = "32e087ab-1491-49b6-aba7-43571b41ac2b";
const COMMAND: &str = "078a6af8-d22c-4248-9c33-7e90075a3d2c";
const OBJECT: &str = "a637f77f-3840-441d-a1c3-699c8c5cb7e0";
/// Части объекта: слово в стеке 1С, хвост заголовка, файл выгрузки, свойство модуля.
const PARTS: [(&str, &str, &str, &str); 4] = [
    ("МодульОбъекта", "Модуль объекта", "ObjectModule.bsl", OBJECT),
    ("МодульМенеджера", "Модуль менеджера", "ManagerModule.bsl", "d1b64a2c-8078-4982-8190-8f81aefda192"),
    ("МодульНабораЗаписей", "Модуль набора записей", "RecordSetModule.bsl", "9f36fd70-4bf4-47f6-b235-935f73aab43f"),
    ("МодульМенеджераЗначения", "Модуль менеджера значения", "ValueManagerModule.bsl", "3e58c91f-9aaa-4f42-8999-4baf33907b75"),
];
/// Модули самой конфигурации.
const ROOT: [(&str, &str, &str, &str); 4] = [
    ("МодульУправляемогоПриложения", "Модуль управляемого приложения", "ManagedApplicationModule.bsl", "d22e852a-cf8a-4f77-8ccb-3548e7792bea"),
    ("МодульСеанса", "Модуль сеанса", "SessionModule.bsl", "9b7bbbae-9771-46f2-9e4d-2489e0ffc702"),
    ("МодульВнешнегоСоединения", "Модуль внешнего соединения", "ExternalConnectionModule.bsl", "a4a9c1e2-1e54-4c7f-af06-4ca341198fac"),
    ("МодульОбычногоПриложения", "Модуль обычного приложения", "OrdinaryApplicationModule.bsl", "a78d9ce3-4e0c-48d5-9863-ae7342eedf94"),
];
/// Сколько шагов подряд делаем сами, пока ждём изменения значения.
const WALK: u32 = 3000;

// ---------- XML ----------
/// Разобранный ответ сервера: имена без приставок.
#[derive(Debug, Default)]
struct Node {
    name: String,
    text: String,
    kids: Vec<Node>,
}

fn plain(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#xA;", "\n").replace("&#10;", "\n").replace("&#xD;", "").replace("&amp;", "&")
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

impl Node {
    fn parse(xml: &str) -> Node {
        let mut stack = vec![Node::default()];
        let mut rest = xml;
        while let Some(a) = rest.find('<') {
            if let Some(t) = stack.last_mut() {
                t.text.push_str(&plain(&rest[..a]));
            }
            let Some(b) = rest[a..].find('>') else { break };
            let tag = &rest[a + 1..a + b];
            rest = &rest[a + b + 1..];
            if tag.starts_with('?') || tag.starts_with('!') {
                continue;
            }
            if tag.starts_with('/') {
                if stack.len() > 1 {
                    let n = stack.pop().unwrap();
                    stack.last_mut().unwrap().kids.push(n);
                }
                continue;
            }
            let name = tag.trim_end_matches('/').split_whitespace().next().unwrap_or("");
            let n = Node { name: name.rsplit(':').next().unwrap_or("").to_owned(), ..Default::default() };
            if tag.ends_with('/') { stack.last_mut().unwrap().kids.push(n) } else { stack.push(n) }
        }
        while stack.len() > 1 {
            let n = stack.pop().unwrap();
            stack.last_mut().unwrap().kids.push(n);
        }
        stack.pop().unwrap()
    }
    fn get(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == name)
    }
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.kids.iter().filter(move |k| k.name == name)
    }
    fn deep(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find_map(|k| if k.name == name { Some(k) } else { k.deep(name) })
    }
    fn str(&self, name: &str) -> &str {
        self.get(name).map_or("", |n| n.text.trim())
    }
    fn is(&self, name: &str) -> bool {
        self.str(name) == "true"
    }
    /// Тексты сервер передаёт в base64.
    fn base(&self, name: &str) -> String {
        unbase(self.str(name))
    }
}

fn unbase(s: &str) -> String {
    let (mut out, mut acc, mut n) = (vec![], 0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        (acc, n) = (acc << 6 | v as u32, n + 6);
        if n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------- модули ----------
/// Как 1С называет модуль в отладке.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Id {
    url: String,
    extension: String,
    object: String,
    property: String,
}

impl Id {
    fn xml(&self) -> String {
        let kind = if !self.url.is_empty() { "ExtMDModule" } else if !self.extension.is_empty() { "ExtensionModule" } else { "ConfigModule" };
        let f = |n: &str, v: &str| format!("<{n} xmlns=\"{NS}debugBaseData\">{}</{n}>", esc(v));
        format!("<id>{}{}{}{}{}</id>", f("type", kind), f("URL", &self.url), f("extensionName", &self.extension), f("objectID", &self.object), f("propertyID", &self.property))
    }
    /// Тот же модуль: для внешних обработок адрес может смениться, а сам файл нет.
    fn same(&self, o: &Id) -> bool {
        self.object == o.object && self.property == o.property && self.extension == o.extension
    }
}

fn spaced(kind: &str) -> &str {
    match kind {
        "ОбщийМодуль" => "Общий модуль",
        "ВнешняяОбработка" => "Внешняя обработка",
        "ВнешнийОтчет" => "Внешний отчёт",
        k => k,
    }
}

/// «Справочник.Товары.МодульМенеджера.Найти(Имя = 1)» в заголовок модуля, имя метода и его доводы.
fn told(said: &str) -> (String, String, String) {
    let (path, args) = said.split_once('(').map_or((said, ""), |(p, a)| (p, a.strip_suffix(')').unwrap_or(a)));
    let mut p: Vec<&str> = path.split('.').map(str::trim).collect();
    let part = |w: &str| PARTS.iter().chain(&ROOT).find(|x| x.0 == w).map(|x| x.1);
    // Строки вне методов 1С показывает без имени метода.
    let whole = matches!(p.last(), Some(l) if part(l).is_some() || *l == "Модуль" || *l == "Форма" && p.len() > 2 || *l == "МодульКоманды");
    let method = if whole || p.len() < 2 { "" } else { p.pop().unwrap() };
    let title = match p[..] {
        [one] => part(one).unwrap_or(one).to_owned(),
        ["ОбщийМодуль", n, _] => format!("Общий модуль {n}"),
        [k, n, "Форма"] => format!("{} {n}: Модуль формы", spaced(k)),
        [k, n, "МодульКоманды"] => format!("{} {n}: Модуль команды", spaced(k)),
        [k, n, w] => format!("{} {n}: {}", spaced(k), part(w).unwrap_or(w)),
        [k, n, "Форма", f, _] => format!("{} {n}: Форма {f}", spaced(k)),
        [k, n, "Команда", c, _] => format!("{} {n}: Команда {c}", spaced(k)),
        _ => p.join("."),
    };
    (title, method.to_owned(), args.to_owned())
}

/// Где модуль лежит в выгрузке: его текст, описание с номером и свойство.
struct Place {
    module: PathBuf,
    about: PathBuf,
    /// Имя команды внутри описания объекта.
    inner: Option<String>,
    property: &'static str,
}

/// `outer`: папка раскрытой внешней обработки, если открыта она.
fn place(title: &str, root: Option<&Path>, outer: Option<&Path>) -> Option<Place> {
    if let Some(r) = ROOT.iter().find(|r| r.1 == title) {
        let root = root?;
        return Some(Place { module: root.join("Ext").join(r.2), about: root.join("Configuration.xml"), inner: None, property: r.3 });
    }
    if let Some(n) = title.strip_prefix("Общий модуль ") {
        let dir = root?.join("CommonModules");
        return Some(Place { module: dir.join(n).join("Ext/Module.bsl"), about: dir.join(format!("{n}.xml")), inner: None, property: COMMON });
    }
    let (head, tail) = title.split_once(": ")?;
    let (kind, name) = head.rsplit_once(' ')?;
    let dir = if kind.starts_with("Внешн") {
        outer?.to_owned()
    } else {
        root?.join(project::dir_of(&kind.replace('ё', "е"))?).join(name)
    };
    let about = dir.with_file_name(format!("{}.xml", dir.file_name()?.to_string_lossy()));
    if let Some(p) = PARTS.iter().find(|p| p.1.eq_ignore_ascii_case(tail) || p.1.to_lowercase() == tail.to_lowercase()) {
        return Some(Place { module: dir.join("Ext").join(p.2), about, inner: None, property: p.3 });
    }
    if let Some(f) = tail.strip_prefix("Форма ").or_else(|| tail.strip_prefix("форма ")) {
        let forms = dir.join("Forms");
        return Some(Place { module: forms.join(f).join("Ext/Form/Module.bsl"), about: forms.join(format!("{f}.xml")), inner: None, property: FORM });
    }
    if let Some(c) = tail.strip_prefix("Команда ") {
        return Some(Place { module: dir.join("Commands").join(c).join("Ext/CommandModule.bsl"), about, inner: Some(c.to_owned()), property: COMMAND });
    }
    match tail {
        "Модуль формы" => Some(Place { module: dir.join("Ext/Form/Module.bsl"), about, inner: None, property: FORM }),
        "Модуль команды" => Some(Place { module: dir.join("Ext/CommandModule.bsl"), about, inner: None, property: COMMAND }),
        _ => None,
    }
}

/// Номер объекта из его описания.
fn uuid_of(xml: &str, inner: Option<&str>) -> Option<String> {
    static FIRST: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"<(\w+)\s[^>]*?uuid="([0-9a-fA-F-]{36})""#).unwrap());
    static INNER: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"(?s)<Command uuid="([0-9a-fA-F-]{36})">.*?<Name>([^<]+)</Name>"#).unwrap());
    match inner {
        Some(n) => INNER.captures_iter(xml).find(|c| c[2].to_lowercase() == n.to_lowercase()).map(|c| c[1].to_lowercase()),
        None => FIRST.captures(xml).map(|c| c[2].to_lowercase()),
    }
}

fn id_of(title: &str, root: Option<&Path>, outer: Option<&Path>) -> Result<Id, String> {
    if !title.contains("Внешн") && root.is_none() {
        return Err("Чтобы останавливаться в модулях конфигурации, укажите папку с её выгрузкой: Настройки, Конфигурация".into());
    }
    let p = place(title, root, outer).ok_or_else(|| format!("Не удалось понять, где в базе модуль «{title}»"))?;
    let xml = project::read(&p.about).map_err(|_| format!("В выгрузке нет описания модуля «{title}»"))?;
    let object = uuid_of(&xml, p.inner.as_deref()).ok_or_else(|| format!("В выгрузке нет номера модуля «{title}»"))?;
    Ok(Id { object, property: p.property.into(), ..Default::default() })
}

/// Текст модуля по заголовку из стека.
pub fn source(title: &str, root: Option<&Path>, outer: Option<&Path>) -> Result<String, String> {
    let p = place(title, root, outer).filter(|p| p.module.is_file()).ok_or_else(|| {
        if root.is_none() { "Чтобы видеть код модулей, укажите папку с выгрузкой: Настройки, Конфигурация".into() } else { format!("В выгрузке нет текста модуля «{title}»") }
    })?;
    project::read(&p.module).map(|t| t.replace('\r', ""))
}

// ---------- точки ----------
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Point {
    /// Заголовок модуля. Пусто: код, который запускают из редактора.
    pub title: String,
    /// С нуля.
    pub line: u32,
    pub on: bool,
    pub cond: String,
    /// На каком проходе остановиться: 0 на каждом.
    pub hits: u32,
    /// eq ровно на этом, ge начиная с него, mod на каждом таком.
    pub how: String,
    /// Не останавливаться, а записать в журнал. Выражения стоят в {скобках}.
    pub log: String,
    /// Снять после первой остановки: «идти до курсора».
    pub once: bool,
}

/// Пора ли остановиться на этом проходе.
fn due(p: &Point, n: u32) -> bool {
    match (p.hits, p.how.as_str()) {
        (0, _) => true,
        (h, "ge") => n >= h,
        (h, "mod") => n.is_multiple_of(h),
        (h, _) => n == h,
    }
}

/// «Цена {Цена}, скидка {Скидка}» на куски: текст и выражения.
fn pieces(t: &str) -> Vec<Result<String, String>> {
    let mut out = vec![];
    let mut rest = t;
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}') else { break };
        if a > 0 {
            out.push(Ok(rest[..a].to_owned()));
        }
        out.push(Err(rest[a + 1..a + b].trim().to_owned()));
        rest = &rest[a + b + 1..];
    }
    if !rest.is_empty() {
        out.push(Ok(rest.to_owned()));
    }
    out
}

fn points_xml(list: &[(Id, Vec<(u32, String)>)]) -> String {
    let mut out = String::from("<bpWorkspace>");
    for (id, lines) in list {
        out += &format!("<moduleBPInfo xmlns=\"{NS}debugBreakpoints\">{}", id.xml());
        for (line, cond) in lines {
            let cond = if cond.is_empty() { String::new() } else { format!("<condition>{}</condition>", esc(cond)) };
            out += &format!("<bpInfo><line>{line}</line><isActive>true</isActive>{cond}</bpInfo>");
        }
        out += "</moduleBPInfo>";
    }
    out + "</bpWorkspace>"
}

// ---------- значения ----------
fn value(v: &Node) -> Value {
    let kind = v.str("typeName");
    let said = v.base("pres");
    let raw = match kind {
        "Число" => v.str("valueDecimal").parse::<f64>().map_or(Value::Null, |n| json!(n)),
        "Строка" => json!(v.base("valueString")),
        "Булево" => json!(v.is("valueBoolean")),
        "Дата" => json!({"d": v.str("valueDateTime").replace('T', " ")}),
        "Неопределено" | "Null" | "" => Value::Null,
        // Ссылка и прочее в таблице показываем словами.
        _ => json!(said),
    };
    json!({"type": kind, "text": said, "raw": raw, "more": v.is("isExpandable") || v.is("isIIndexedCollectionRO") || v.is("isSupportIEnumValue"), "rows": if v.is("isIIndexedCollectionRO") { json!("collection") } else if v.is("isSupportIEnumValue") { json!("enum") } else { json!(false) }, "props": v.is("isSupportIContext") && v.is("isExpandable")})
}

fn property(p: &Node) -> Value {
    let info = p.get("propInfo");
    let name = info.map_or("", |i| i.str("propName"));
    let mut v = p.get("valueInfo").map_or_else(|| json!({"type": "", "text": ""}), value);
    v["name"] = name.into();
    if let Some(e) = info.map(|i| i.base("errorStr")).filter(|e| !e.is_empty()) {
        v["text"] = e.into();
        v["bad"] = true.into();
    }
    v
}

/// Результат вычисления: само значение, его поля и строки.
fn result(r: &Node) -> Value {
    let mut v = r.get("resultValueInfo").map_or_else(|| json!({}), value);
    if r.is("errorOccurred") {
        let e = r.base("exceptionStr");
        // «{(1,1)}: Переменная не определена (Имя)»: место в выражении человеку не нужно.
        let short = e.trim().trim_start_matches(|c: char| c != ':').trim_start_matches(':').trim();
        v["error"] = if e.trim_start().starts_with('{') && !short.is_empty() { short.into() } else { e.trim().into() };
        return v;
    }
    let Some(c) = r.get("calculationResult") else { return v };
    let fields: Vec<Value> = c.all("valueOfContextPropInfo").map(property).collect();
    if !fields.is_empty() {
        v["fields"] = fields.into();
    }
    let items: Vec<&Node> = c.all("valueOfCollectionInfo").chain(c.all("valueOfEnumInfo")).collect();
    if c.str("viewInterface") != "context" {
        v["items"] = table(&items);
    }
    v
}

/// Строки коллекции таблицей. У строк без колонок показываем само значение.
fn table(items: &[&Node]) -> Value {
    let mut names: Vec<&str> = vec![];
    for i in items.iter().take(50) {
        for p in i.all("valueOfContextPropInfo") {
            let n = p.get("propInfo").map_or("", |i| i.str("propName"));
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    let first = |n: &&str| items.iter().find_map(|i| i.all("valueOfContextPropInfo").find(|p| p.get("propInfo").is_some_and(|x| x.str("propName") == *n))?.get("valueInfo")).map_or("", |v| v.str("typeName")).to_owned();
    let (columns, rows): (Vec<Value>, Vec<Value>) = if names.is_empty() {
        let row = |n: &&Node| n.get("valueInfo").map(value).map_or(json!([Value::Null, ""]), |v| json!([v["raw"], v["type"]]));
        (vec![json!({"name": "Значение", "type": ""}), json!({"name": "Тип", "type": ""})], items.iter().map(row).collect())
    } else {
        let row = |n: &&Node| {
            let cells: HashMap<&str, Value> = n.all("valueOfContextPropInfo").map(|p| (p.get("propInfo").map_or("", |i| i.str("propName")), p.get("valueInfo").map_or(Value::Null, |v| value(v)["raw"].take()))).collect();
            names.iter().map(|k| cells.get(k).cloned().unwrap_or(Value::Null)).collect::<Value>()
        };
        (names.iter().map(|n| json!({"name": n, "type": first(n)})).collect(), items.iter().map(row).collect())
    };
    json!({"columns": columns, "rows": rows, "total": items.len()})
}

// ---------- сеанс ----------
#[derive(Clone, Debug)]
struct Frame {
    id: Id,
    title: String,
    method: String,
    args: String,
    /// С единицы, как у 1С.
    line: u32,
    /// Уровень для вычислений: 0 это место остановки.
    level: usize,
    /// Код, запущенный из редактора.
    own: bool,
    /// Служебный модуль помощника.
    hidden: bool,
}

struct Stop {
    target: String,
    kind: String,
    frames: Vec<Frame>,
    error: String,
    /// Почему стоим, словами.
    why: String,
    /// Дошли до строки, которую просили.
    once: bool,
    n: u64,
}

/// Шаг, который сейчас выполняется.
#[derive(Clone, Debug)]
struct Walk {
    target: String,
    depth: usize,
    /// Ждём, пока выражение изменится: оно, прежнее значение и сколько шагов ещё можно.
    until: Option<(String, String, u32)>,
}

struct Target {
    id: String,
    kind: String,
    user: String,
    /// Номер сеанса в базе: у клиента и его сервера он общий.
    session: u32,
}

/// Код из редактора, который сейчас отлаживают.
#[derive(Clone, Default)]
struct Own {
    ids: Vec<Id>,
    points: Vec<Point>,
    /// Сколько строк в коде человека. Дальше идёт то, что дописал помощник.
    lines: u32,
}

#[derive(Default)]
struct State {
    targets: Vec<Target>,
    stops: Vec<Stop>,
    points: Vec<Point>,
    /// Модули точек: заголовок и номер в базе.
    known: HashMap<String, Result<Id, String>>,
    /// Проходы по точкам: заголовок и строка.
    passes: HashMap<(String, u32), u32>,
    own: Own,
    /// Откуда 1С взяла внешние обработки: номер обработки и адреса.
    urls: HashMap<String, Vec<String>>,
    /// Куда положили обработки с кодом из редактора: номер и адрес.
    placed: HashMap<String, String>,
    /// Отладку отложили: точки остаются, но не срабатывают.
    muted: bool,
    walk: Option<Walk>,
    log: Vec<Value>,
    count: u64,
    root: Option<PathBuf>,
    outer: Option<PathBuf>,
    errors: (bool, String),
    ended: Option<String>,
    /// За какими сеансами следить, если человек решил сам.
    picked: HashMap<u32, bool>,
    /// Сеанс, который открыл помощник.
    mine: Option<u32>,
    /// Идёт замер строк, сколько участников прислали итог и сам итог.
    measuring: bool,
    measured: usize,
    cover: deep::Cover,
    /// Последний код из редактора: номер, свойство, сколько в нём строк.
    last: Option<(String, String, u32)>,
    trace: Option<deep::Trace>,
}

pub struct Session {
    /// Свой сервер отладки. У чужого, к которому подключились по адресу, его нет.
    server: Option<Mutex<Dbgs>>,
    /// Сервер отладки работает на другом компьютере, просьбы к нему идут через RDP.
    far: Option<Far>,
    shared: bool,
    alias: String,
    pub url: String,
    me: String,
    http: reqwest::Client,
    st: Mutex<State>,
    waits: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    rev: watch::Sender<u64>,
    over: AtomicBool,
    /// Последние события, которые агент нам передал.
    seen: std::sync::atomic::AtomicU64,
    rt: tokio::runtime::Handle,
    /// Точки передаём серверу по одному разу, чтобы поздняя просьба не затёрла новую.
    sending: tokio::sync::Mutex<()>,
}

/// Сервер отладки, который держит агент.
struct Far {
    server: crate::far::Server,
    id: String,
}

impl Far {
    fn end(&self) {
        let (s, id) = (self.server.clone(), self.id.clone());
        std::thread::spawn(move || s.desk(json!({"op": "dbg.end", "id": id}), Duration::from_secs(10)));
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(f) = self.far.as_ref().filter(|_| !self.over.load(SeqCst)) {
            f.end();
        }
    }
}

fn kind_of(t: &str) -> &'static str {
    match t {
        "Client" => "Толстый клиент",
        "ManagedClient" => "Тонкий клиент",
        "WEBClient" => "Веб-клиент",
        "Server" | "ServerEmulation" => "Сервер",
        "JOB" | "JobFileMode" => "Фоновое задание",
        "COMConnector" => "Внешнее соединение",
        "WEBService" | "HTTPService" | "OData" => "Веб-сервис",
        _ => "Сеанс",
    }
}

const TARGETS: [&str; 11] = ["Client", "ManagedClient", "WEBClient", "COMConnector", "Server", "ServerEmulation", "WEBService", "HTTPService", "OData", "JOB", "JobFileMode"];

impl Session {
    /// Подключиться к серверу отладки, который уже работает. `alias`: имя базы на сервере 1С.
    pub async fn join(url: &str, alias: &str) -> Result<Arc<Session>, String> {
        let url = url.trim().trim_end_matches('/');
        let url = if url.starts_with("http://") || url.starts_with("https://") { url.to_owned() } else { format!("http://{url}") };
        if !reqwest::Url::parse(&url).is_ok_and(|u| u.host_str().is_some() && u.port_or_known_default().is_some()) {
            return Err("Адрес сервера отладки выглядит так: http://сервер:1550".into());
        }
        let s = Self::attached(None, None, url, alias).await?;
        s.look().await?;
        Ok(s)
    }

    /// Запустить сервер отладки и подключиться к нему. `exe`: чем откроют базу.
    pub async fn start(exe: &Path, alias: &str) -> Result<Arc<Session>, String> {
        let exe = exe.to_owned();
        let d = tokio::task::spawn_blocking(move || crate::dbgs::launch(&exe)).await.map_err(|e| e.to_string())??;
        let url = d.url.clone();
        Self::attached(Some(d), None, url, alias).await
    }

    /// То же на сервере, с которым есть связь по RDP.
    pub async fn start_far(server: crate::far::Server, exe: &Path, alias: &str) -> Result<Arc<Session>, String> {
        let (s, exe) = (server.clone(), exe.to_owned());
        let v = tokio::task::spawn_blocking(move || s.desk(json!({"op": "dbg.start", "exe": exe}), Duration::from_secs(40))).await.map_err(|e| e.to_string())??;
        let (Some(id), Some(url)) = (v["id"].as_str(), v["url"].as_str()) else { return Err("Сервер не запустил отладку".into()) };
        Self::attached(None, Some(Far { server, id: id.to_owned() }), url.to_owned(), alias).await
    }

    async fn attached(server: Option<Dbgs>, far: Option<Far>, url: String, alias: &str) -> Result<Arc<Session>, String> {
        let http = reqwest::Client::builder().no_proxy().user_agent("1CV8").timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
        let s = Arc::new(Session {
            shared: server.is_none() && far.is_none(),
            far,
            server: server.map(Mutex::new),
            alias: alias.to_owned(),
            url,
            me: onec::uuid(),
            http,
            st: Default::default(),
            waits: Default::default(),
            rev: watch::Sender::new(1),
            over: AtomicBool::new(false),
            seen: Default::default(),
            rt: tokio::runtime::Handle::current(),
            sending: Default::default(),
        });
        // Без foregroundAbility 1С не ждёт секунду на каждом шаге, пока отладчик поднимет своё окно.
        let r = s.post("attachDebugUI", "<options><foregroundAbility>false</foregroundAbility></options>").await?;
        match r.deep("result").map(|n| n.text.trim()) {
            Some("registered") => {}
            Some("fullUsed" | "credentialsRequired" | "notRegistered" | "ibInDebug") => return Err("Эту базу на сервере отладки уже отлаживает другая программа, например конфигуратор. Закончите отладку в ней".into()),
            Some(other) => return Err(format!("Сервер отладки не принял помощника: {other}")),
            None => return Err("Сервер отладки не принял помощника".into()),
        }
        let types: String = TARGETS.iter().map(|t| format!("<targetType xmlns=\"{NS}debugAutoAttach\">{t}</targetType>")).collect();
        s.post("setAutoAttachSettings", &format!("<autoAttachSettings>{types}</autoAttachSettings>")).await?;
        let me = Arc::downgrade(&s);
        tokio::spawn(async move {
            let mut failed = 0;
            while let Some(s) = me.upgrade() {
                if s.over.load(SeqCst) {
                    break;
                }
                match s.ask("pingDebugUIParams", &format!("&dbgui={}", s.me), String::new()).await {
                    Ok(n) => {
                        failed = 0;
                        let quiet = n.kids.is_empty();
                        s.events(&n).await;
                        // Агент сам ждёт событий и отвечает, когда они есть.
                        if quiet && s.far.is_none() {
                            // Пока останавливаться негде, спрашиваем реже.
                            tokio::time::sleep(Duration::from_millis(if s.idle() { 400 } else { 40 })).await;
                        }
                    }
                    Err(e) => {
                        failed += 1;
                        // Обрыв RDP пережидаем: 1С на сервере работает, и точки остаются на месте.
                        if failed > if s.far.is_some() && !e.contains(crate::far::NO_DEBUG) { 120 } else { 4 } {
                            s.end(&format!("Связь с сервером отладки прервалась: {e}"));
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                }
            }
        });
        Ok(s)
    }

    /// Метка сервера отладки у агента.
    pub fn far_id(&self) -> Option<&str> {
        self.far.as_ref().map(|f| &*f.id)
    }

    /// Ключи, с которыми открывают базу.
    pub fn keys(&self) -> String {
        crate::dbgs::keys(&self.url)
    }

    /// Ответ сервера отладки: удался ли запрос, его код и текст.
    async fn send(&self, cmd: &str, query: &str, body: String) -> Result<(bool, String, String), String> {
        if let Some(f) = &self.far {
            let (s, quiet) = (f.server.clone(), self.idle());
            let q = json!({"op": "dbg.http", "id": f.id, "query": format!("cmd={cmd}{query}"), "body": body, "wait": cmd.starts_with("ping"), "idle": quiet, "seen": self.seen.load(SeqCst)});
            let v = tokio::task::spawn_blocking(move || s.desk(q, Duration::from_secs(60))).await.map_err(|e| e.to_string())??;
            let code = v["code"].as_u64().unwrap_or(0);
            if let Some(n) = v["n"].as_u64() {
                self.seen.store(n, SeqCst);
            }
            return Ok(((200..300).contains(&code), code.to_string(), v["text"].as_str().unwrap_or("").to_owned()));
        }
        let r = self.http.post(format!("{}/e1crdbg/rdbg?cmd={cmd}{query}", self.url)).header("Content-Type", "application/xml").body(body).send().await.map_err(|e| e.without_url().to_string())?;
        let ok = r.status();
        let t = r.text().await.map_err(|e| e.without_url().to_string())?;
        Ok((ok.is_success(), ok.to_string(), t))
    }

    async fn ask(&self, cmd: &str, query: &str, body: String) -> Result<Node, String> {
        let (ok, code, t) = self.send(cmd, query, body).await?;
        let n = Node::parse(t.trim_start_matches('\u{feff}'));
        if !ok {
            let said = n.deep("descr").map(|d| unbase(d.text.trim())).filter(|d| !d.is_empty()).unwrap_or(code);
            return Err(format!("Сервер отладки ответил ошибкой: {said}"));
        }
        Ok(n)
    }

    async fn post(&self, cmd: &str, body: &str) -> Result<Node, String> {
        self.ask(cmd, "", format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><request xmlns=\"{NS}debugRDBGRequestResponse\"><infoBaseAlias>{}</infoBaseAlias><idOfDebuggerUI>{}</idOfDebuggerUI>{body}</request>", esc(&self.alias), self.me)).await
    }

    fn told(&self) {
        self.rev.send_modify(|r| *r += 1);
    }

    pub fn end(&self, why: &str) {
        let mut s = self.st.lock().unwrap();
        s.stops.clear();
        s.walk = None;
        s.ended.get_or_insert_with(|| why.to_owned());
        drop(s);
        self.over.store(true, SeqCst);
        self.waits.lock().unwrap().clear();
        self.told();
    }

    pub fn ended(&self) -> bool {
        self.over.load(SeqCst)
    }

    /// Помощник закрывается: код, который стоит на сервере, должен пойти дальше.
    pub fn quit(&self) {
        if let Some(f) = self.far.as_ref().filter(|_| !self.over.swap(true, SeqCst)) {
            let _ = f.server.desk(json!({"op": "dbg.end", "id": f.id}), Duration::from_secs(1));
        }
    }

    /// Виден ли серверу отладки этот сеанс 1С.
    pub fn has(&self, session: u32) -> bool {
        session > 0 && self.st.lock().unwrap().targets.iter().any(|t| t.session == session)
    }

    fn idle(&self) -> bool {
        let s = self.st.lock().unwrap();
        s.points.is_empty() && s.own.points.is_empty() && s.own.ids.is_empty() && s.stops.is_empty() && s.walk.is_none() && s.trace.is_none() && !s.errors.0 && !s.measuring
    }

    /// Базу отключили: отпустить код, снять точки и ждать следующего подключения. Чужой сервер отпускаем совсем.
    pub async fn rest(&self) {
        if self.shared {
            return self.close().await;
        }
        if self.st.lock().unwrap().measuring {
            let _ = self.measure(false).await;
        }
        let stops: Vec<String> = {
            let mut s = self.st.lock().unwrap();
            s.own = Own::default();
            s.points.clear();
            (s.walk, s.trace, s.mine, s.muted) = (None, None, None, false);
            s.picked.clear();
            s.log.clear();
            s.passes.clear();
            std::mem::take(&mut s.stops).into_iter().map(|x| x.target).collect()
        };
        let _ = self.errors(false, "").await;
        let _ = self.push().await;
        for t in stops {
            let _ = self.step_raw(&t, "Continue").await;
        }
        self.told();
    }

    /// То же, когда ждать некому.
    pub fn retire(self: &Arc<Self>) {
        let me = self.clone();
        self.rt.spawn(async move { me.rest().await });
    }

    /// Отпустить всё, что стоит, и закончить. База остаётся открытой и работает дальше.
    pub async fn close(&self) {
        let _ = self.post("setBreakpoints", "<bpWorkspace/>").await;
        let stops: Vec<String> = self.st.lock().unwrap().stops.iter().map(|s| s.target.clone()).collect();
        for t in stops {
            let _ = self.step_raw(&t, "Continue").await;
        }
        let _ = self.post("detachDebugUI", "").await;
        self.end("Отладка закончена");
        if let Some(s) = &self.server {
            s.lock().unwrap().kill();
        }
        if let Some(f) = &self.far {
            f.end();
        }
    }

    // ---------- события ----------
    async fn events(self: &Arc<Self>, n: &Node) {
        let Some(root) = n.get("response") else { return };
        let of = |e: &Node| e.get("targetID").map_or("", |t| t.str("id")).to_owned();
        // Об ошибке 1С говорит дважды: стеком и самой ошибкой. Остановка одна.
        let broken: Vec<String> = root.all("result").filter(|e| e.str("cmdID") == "rteProcessing").map(of).collect();
        for e in root.all("result") {
            let target = of(e);
            match e.str("cmdID") {
                "targetStarted" => {
                    if let Some(t) = e.get("targetID") {
                        self.joined(t).await;
                    }
                }
                "targetQuit" => {
                    let mut s = self.st.lock().unwrap();
                    s.targets.retain(|x| x.id != target);
                    s.stops.retain(|x| x.target != target);
                    drop(s);
                    self.told();
                }
                "callStackFormed" if broken.contains(&target) => {}
                "callStackFormed" => {
                    let (me, frames) = (self.clone(), stack(e));
                    // Условия и журнал сами вычисляют выражения, а их ответы приходят сюда же.
                    tokio::spawn(async move { me.stopped(target, frames, String::new()).await });
                }
                "rteProcessing" => {
                    let (me, frames) = (self.clone(), stack(e));
                    let said = e.get("exception").map(|x| fault(x)).unwrap_or_default();
                    tokio::spawn(async move { me.stopped(target, frames, if said.is_empty() { "Ошибка выполнения".into() } else { said }).await });
                }
                "exprEvaluated" => {
                    if let Some(r) = e.get("evalExprResBaseData")
                        && let Some(w) = self.waits.lock().unwrap().remove(r.str("expressionResultID"))
                    {
                        let _ = w.send(result(r));
                    }
                }
                "measureResultProcessing" => self.measured(e),
                _ => {}
            }
        }
    }

    /// 1С остановилась. Решаем, показывать ли это человеку.
    async fn stopped(self: &Arc<Self>, target: String, frames: Vec<Frame>, error: String) {
        let Some(top) = frames.first().cloned() else { return };
        let (tail, muted, pausing) = {
            let s = self.st.lock().unwrap();
            (top.own && top.line > s.own.lines, s.muted, s.walk.as_ref().is_some_and(|w| w.target.is_empty()))
        };
        let session = self.st.lock().unwrap().targets.iter().find(|t| t.id == target).map(|t| t.session);
        // Этот сеанс отлаживать не просили: он не должен ждать ни мгновения.
        if session.is_some_and(|n| !self.chosen(n)) {
            let _ = self.roll(&target, "Continue").await;
            return;
        }
        if !top.hidden && self.st.lock().unwrap().trace.is_some() {
            self.note_down(&target, &frames, &error).await;
            let _ = self.roll(&target, "Continue").await;
            return;
        }
        // В коде посредника и после последней строки человека смотреть нечего.
        if muted || top.hidden || tail && error.is_empty() {
            let _ = self.roll(&target, "Continue").await;
            if pausing && !muted {
                let _ = self.post("setBreakOnNextStatement", "").await;
            }
            return;
        }
        self.learn(&frames).await;
        let depth = frames.len();
        let (point, walk) = {
            let mut s = self.st.lock().unwrap();
            let key = if top.own { String::new() } else { top.title.clone() };
            let list = if top.own { &s.own.points } else { &s.points };
            let p = list.iter().find(|p| p.on && p.title == key && p.line + 1 == top.line).cloned();
            (p, s.walk.take_if(|w| w.target == target || w.target.is_empty()))
        };
        let mut why = if error.is_empty() { "Шаг" } else { "Ошибка" }.to_owned();
        if error.is_empty() {
            let landed = walk.as_ref().is_some_and(|w| depth <= w.depth);
            let mut pass = point.is_none() && walk.is_none();
            if let Some(p) = &point {
                let n = {
                    let mut s = self.st.lock().unwrap();
                    let n = s.passes.entry((p.title.clone(), p.line)).or_default();
                    *n += 1;
                    *n
                };
                let now = due(p, n);
                if now && !p.log.is_empty() {
                    self.note(&target, p, &top).await;
                }
                pass = !now || !p.log.is_empty();
                if !pass {
                    why = if p.once { "Дошли до курсора".into() } else if p.hits > 0 { format!("Точка останова, проход {n}") } else if !p.cond.is_empty() { format!("Точка останова: {}", p.cond) } else { "Точка останова".into() };
                }
            } else if walk.is_none() {
                // Остановка, о которой не просили: точку только что сняли.
                pass = true;
            }
            // Ждём, пока значение изменится.
            if let Some((e, was, left)) = walk.as_ref().and_then(|w| w.until.clone())
                && (pass || point.is_none())
            {
                let now = self.text(&target, 0, &e).await;
                // В чужом методе такой переменной может не быть: там просто идём дальше.
                let same = now.as_ref().is_err() || now.as_ref().is_ok_and(|n| *n == was);
                if same && left > 0 {
                    let w = Walk { target: target.clone(), depth, until: Some((e, was, left - 1)) };
                    self.st.lock().unwrap().walk = Some(w);
                    let _ = self.roll(&target, "Step").await;
                    return;
                }
                why = match now {
                    Ok(n) if !same => format!("{e} изменилось: {was} → {n}"),
                    _ => format!("За {WALK} шагов {e} не изменилось"),
                };
            } else if pass {
                match walk {
                    // Шаг сам закончился на строке с записью в журнал.
                    Some(_) if landed => {}
                    Some(w) => {
                        self.st.lock().unwrap().walk = Some(w);
                        let _ = self.roll(&target, "StepOut").await;
                        return;
                    }
                    None => {
                        let _ = self.roll(&target, "Continue").await;
                        return;
                    }
                }
            }
        }
        let once = {
            let mut s = self.st.lock().unwrap();
            let was = s.points.len() + s.own.points.len();
            s.points.retain(|p| !p.once);
            s.own.points.retain(|p| !p.once);
            s.count += 1;
            let n = s.count;
            let kind = s.targets.iter().find(|t| t.id == target).map(|t| t.kind.clone()).unwrap_or_default();
            s.stops.retain(|x| x.target != target);
            s.stops.push(Stop { target, kind, frames, error, why, once: point.is_some_and(|p| p.once), n });
            was != s.points.len() + s.own.points.len()
        };
        self.told();
        if once {
            let _ = self.push().await;
        }
    }

    /// Из стека видно, откуда 1С взяла внешнюю обработку: её точки встанут и там.
    async fn learn(&self, frames: &[Frame]) {
        let new = |f: &Frame| {
            let mut s = self.st.lock().unwrap();
            let same = s.known.values().flatten().any(|k| k.same(&f.id));
            let list = s.urls.entry(f.id.object.clone()).or_default();
            let fresh = !list.contains(&f.id.url);
            if fresh {
                list.push(f.id.url.clone());
            }
            fresh && same
        };
        if frames.iter().filter(|f| !f.id.url.is_empty() && !f.hidden && new(f)).count() > 0 {
            let _ = self.push().await;
        }
    }

    /// Отложить отладку или вернуть её: точки остаются на своих местах.
    pub async fn mute(&self, on: bool) -> Result<(), String> {
        let stops: Vec<String> = {
            let mut s = self.st.lock().unwrap();
            s.muted = on;
            s.walk = None;
            if on { s.stops.drain(..).map(|x| x.target).collect() } else { vec![] }
        };
        self.push().await?;
        for t in stops {
            self.step_raw(&t, "Continue").await?;
        }
        self.told();
        Ok(())
    }

    async fn note(&self, target: &str, p: &Point, at: &Frame) {
        let mut out = String::new();
        for x in pieces(&p.log) {
            out += &match x {
                Ok(t) => t,
                Err(e) => self.text(target, 0, &e).await.unwrap_or_else(|e| format!("‹{e}›")),
            };
        }
        let mut s = self.st.lock().unwrap();
        s.log.push(json!({"text": out, "title": if at.own { "" } else { &at.title }, "line": at.line - 1}));
        let extra = s.log.len().saturating_sub(2000);
        s.log.drain(..extra);
        drop(s);
        self.told();
    }

    // ---------- команды ----------
    async fn step_raw(&self, target: &str, how: &str) -> Result<(), String> {
        self.post("step", &format!("<targetID><id xmlns=\"{NS}debugBaseData\">{}</id></targetID><action>{how}</action><simple>false</simple>", esc(target))).await.map(drop)
    }

    /// Шаг, который делаем сами. Обрыв RDP пережидаем, иначе код остался бы стоять без нашего ведома.
    async fn roll(&self, target: &str, how: &str) -> Result<(), String> {
        let mut r = self.step_raw(target, how).await;
        for _ in 0..120 {
            match &r {
                Err(e) if self.far.is_some() && !self.ended() && !e.contains(crate::far::NO_DEBUG) && !e.starts_with("Сервер отладки ответил") => {}
                _ => break,
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
            r = self.step_raw(target, how).await;
        }
        r
    }

    /// Идти дальше: go, over, into, out или until (пока `expr` не изменится).
    pub async fn go(&self, how: &str, expr: &str) -> Result<(), String> {
        let (target, depth) = {
            let s = self.st.lock().unwrap();
            let x = s.stops.first().ok_or("Код сейчас не стоит")?;
            (x.target.clone(), x.frames.len())
        };
        let mut until = None;
        if how == "until" {
            until = Some((expr.to_owned(), self.text(&target, 0, expr).await?, WALK));
        }
        let (action, depth) = match how {
            "over" | "until" => ("Step", depth),
            // В метод можно войти, поэтому глубина не ограничена.
            "into" => ("StepIn", usize::MAX),
            "out" => ("StepOut", depth.saturating_sub(1)),
            _ => ("Continue", 0),
        };
        let stop;
        {
            let mut s = self.st.lock().unwrap();
            stop = s.stops.iter().position(|x| x.target == target).map(|i| s.stops.remove(i));
            s.walk = (how != "go").then(|| Walk { target: target.clone(), depth, until });
        }
        self.told();
        let r = self.step_raw(&target, action).await;
        if r.is_err() && !self.ended() {
            // Просьба не дошла: код стоит там же, шаг можно повторить.
            let mut s = self.st.lock().unwrap();
            if let Some(x) = stop.filter(|_| !s.stops.iter().any(|x| x.target == target)) {
                s.stops.insert(0, x);
                s.walk = None;
            }
            drop(s);
            self.told();
        }
        r
    }

    /// Остановиться на ближайшей выполняемой строке.
    pub async fn pause(&self) -> Result<(), String> {
        {
            let mut s = self.st.lock().unwrap();
            if s.targets.is_empty() {
                return Err("В базе сейчас ничего не выполняется".into());
            }
            s.muted = false;
            s.walk = Some(Walk { target: String::new(), depth: usize::MAX, until: None });
        }
        self.post("setBreakOnNextStatement", "").await.map(drop)
    }

    /// Точки человека. Возвращает, какие модули найти не удалось. `file`: из какого файла внешняя обработка.
    pub async fn points(&self, list: Vec<Point>, root: Option<PathBuf>, outer: Option<PathBuf>, file: Option<PathBuf>) -> Result<Value, String> {
        {
            let mut s = self.st.lock().unwrap();
            if s.root != root || s.outer != outer {
                s.known.retain(|_, v| v.is_ok());
            }
            (s.root, s.outer) = (root.clone(), outer.clone());
            for t in list.iter().map(|p| p.title.clone()).filter(|t| !t.is_empty()) {
                s.known.entry(t.clone()).or_insert_with(|| id_of(&t, root.as_deref(), outer.as_deref()));
            }
            if let Some(f) = &file {
                // На клиенте и на сервере 1С называет один и тот же файл по-разному.
                let f = f.display().to_string().replace('\\', "/");
                let objects: Vec<String> = s.known.iter().filter(|k| k.0.starts_with("Внешн")).filter_map(|k| Some(k.1.as_ref().ok()?.object.clone())).collect();
                for o in objects {
                    let l = s.urls.entry(o).or_default();
                    for u in [format!("file://{f}"), format!("sfile://{f}")] {
                        if !l.contains(&u) {
                            l.push(u);
                        }
                    }
                }
            }
            s.passes.retain(|k, _| list.iter().any(|p| p.title == k.0 && p.line == k.1));
            // «До курсора» живёт отдельно от списка человека.
            let once: Vec<Point> = s.points.iter().filter(|p| p.once).cloned().collect();
            s.points = list;
            s.points.extend(once);
        }
        self.push().await?;
        let s = self.st.lock().unwrap();
        Ok(s.known.iter().filter_map(|(t, r)| Some((t.clone(), json!(r.as_ref().err()?)))).collect::<serde_json::Map<_, _>>().into())
    }

    /// Дойти до этой строки.
    pub async fn to(&self, mut p: Point) -> Result<(), String> {
        (p.on, p.once) = (true, true);
        {
            let mut s = self.st.lock().unwrap();
            if p.title.is_empty() {
                s.own.points.push(p);
            } else {
                let (root, outer) = (s.root.clone(), s.outer.clone());
                let id = s.known.entry(p.title.clone()).or_insert_with(|| id_of(&p.title, root.as_deref(), outer.as_deref())).clone();
                id?;
                s.points.push(p);
            }
        }
        self.push().await?;
        if self.st.lock().unwrap().stops.is_empty() { Ok(()) } else { self.go("go", "").await }
    }

    pub fn address(&self, object: &str) -> Option<String> {
        self.st.lock().unwrap().placed.get(object).cloned()
    }

    /// Точки кода, который сейчас запустят из редактора. `places`: где 1С держит его обработку.
    pub async fn own(&self, address: &str, object: &str, client: bool, lines: u32, points: Vec<Point>) -> Result<(), String> {
        {
            let mut s = self.st.lock().unwrap();
            // Обычный запуск отложенную отладку не возвращает.
            if !points.is_empty() {
                s.muted = false;
            }
            s.placed.insert(object.to_owned(), address.to_owned());
            let part = if client { FORM } else { OBJECT };
            s.last = Some((object.to_lowercase(), part.into(), lines));
            s.own = Own { lines, ids: vec![Id { url: address.to_owned(), object: object.to_lowercase(), property: if client { FORM } else { OBJECT }.into(), ..Default::default() }], points };
            s.passes.retain(|k, _| !k.0.is_empty());
        }
        self.push().await
    }

    /// Код из редактора закончился: его точки больше не нужны.
    pub async fn done(&self) {
        {
            let mut s = self.st.lock().unwrap();
            s.own = Own::default();
            // Раз код ответил, он нигде не стоит.
            s.stops.retain(|x| !x.frames.iter().any(|f| f.own));
        }
        self.told();
        let _ = self.push().await;
    }

    async fn push(&self) -> Result<(), String> {
        let _one = self.sending.lock().await;
        let body = {
            let s = self.st.lock().unwrap();
            let mut all: Vec<(Id, Vec<(u32, String)>)> = vec![];
            let mut add = |id: &Id, p: &Point| {
                if !p.on {
                    return;
                }
                let i = all.iter().position(|x| x.0 == *id).unwrap_or_else(|| {
                    all.push((id.clone(), vec![]));
                    all.len() - 1
                });
                // Точка «до курсора» главнее условия на той же строке.
                let cond = if p.once { String::new() } else { p.cond.trim().to_owned() };
                match all[i].1.iter_mut().find(|l| l.0 == p.line + 1) {
                    Some(l) => l.1 = if l.1.is_empty() || cond.is_empty() { String::new() } else { cond },
                    None => all[i].1.push((p.line + 1, cond)),
                }
            };
            let live = !s.muted;
            // Во время записи хода точки человека молчат.
            let (theirs, mine): (Vec<Point>, Vec<Point>) = match &s.trace {
                Some(t) => t.points().partition(|p| !p.title.is_empty()),
                None => (s.points.clone(), s.own.points.clone()),
            };
            for p in theirs.iter().filter(|_| live) {
                let Some(Ok(id)) = s.known.get(&p.title) else { continue };
                if !p.title.starts_with("Внешн") {
                    add(id, p);
                }
                for url in s.urls.get(&id.object).into_iter().flatten() {
                    add(&Id { url: url.clone(), ..id.clone() }, p);
                }
            }
            for id in &s.own.ids {
                for p in mine.iter().filter(|_| live) {
                    add(id, p);
                }
            }
            points_xml(&all)
        };
        self.post("setBreakpoints", &body).await.map(drop)
    }

    /// Останавливаться на ошибках. `text`: только на тех, где есть эти слова.
    pub async fn errors(&self, on: bool, text: &str) -> Result<(), String> {
        let filter = if text.is_empty() { String::new() } else { format!("<strTemplate xmlns=\"{NS}debugRTEFilter\"><include>true</include><str>{}</str></strTemplate>", esc(text)) };
        self.post("setBreakOnRTE", &format!("<state><stopOnErrors xmlns=\"{NS}debugRTEFilter\">{on}</stopOnErrors><analyzeErrorStr xmlns=\"{NS}debugRTEFilter\">{}</analyzeErrorStr>{filter}</state>", !text.is_empty())).await?;
        self.st.lock().unwrap().errors = (on, text.to_owned());
        self.told();
        Ok(())
    }

    fn target(&self) -> Result<String, String> {
        self.st.lock().unwrap().stops.first().map(|s| s.target.clone()).ok_or_else(|| "Код сейчас не стоит на точке останова".into())
    }

    /// Вычислить в месте остановки. `path`: выражение, а за ним поля и номера строк. `view`: context или collection.
    pub async fn eval(&self, level: usize, path: &[Value], view: &str) -> Result<Value, String> {
        let t = self.target()?;
        self.calc(&t, level, path, view).await
    }

    async fn calc(&self, target: &str, level: usize, path: &[Value], view: &str) -> Result<Value, String> {
        let (id, wait) = (onec::uuid(), oneshot::channel());
        self.waits.lock().unwrap().insert(id.clone(), wait.0);
        let items: String = path
            .iter()
            .enumerate()
            .map(|(i, p)| match p {
                Value::Number(n) => format!("<calcItem><itemType>index</itemType><index>{n}</index></calcItem>"),
                p if i == 0 => format!("<calcItem><itemType>expression</itemType><expression>{}</expression></calcItem>", esc(p.as_str().unwrap_or(""))),
                p => format!("<calcItem><itemType>property</itemType><property>{}</property></calcItem>", esc(p.as_str().unwrap_or(""))),
            })
            .collect();
        let locals = path.is_empty();
        let body = format!(
            "<calcWaitingTime>{}</calcWaitingTime><targetID><id xmlns=\"{NS}debugBaseData\">{}</id></targetID><expr><stackLevel xmlns=\"{NS}debugCalculations\">{level}</stackLevel><srcCalcInfo xmlns=\"{NS}debugCalculations\"><expressionID>{}</expressionID><expressionResultID>{id}</expressionResultID>{items}<interfaces>{view}</interfaces></srcCalcInfo><presOptions xmlns=\"{NS}debugCalculations\"><maxTextSize>{}</maxTextSize></presOptions></expr>",
            if locals { 1000 } else { 30 },
            esc(target),
            onec::uuid(),
            if locals { 400 } else { 20_000 },
        );
        let r = self.post(if locals { "evalLocalVariables" } else { "evalExpr" }, &body).await;
        let done = r.as_ref().ok().and_then(|n| n.get("response")).into_iter().flat_map(|n| n.all("result")).find(|r| r.get("evalResultState").is_some() && r.str("evalResultState") != "undefined").map(result);
        if r.is_err() || done.is_some() {
            self.waits.lock().unwrap().remove(&id);
            return r.map(|_| done.unwrap_or_default());
        }
        // Долгое выражение ответит отдельным событием.
        match tokio::time::timeout(Duration::from_secs(30), wait.1).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(_)) => Err("Отладка закончилась раньше, чем выражение вычислилось".into()),
            Err(_) => {
                self.waits.lock().unwrap().remove(&id);
                Err("Выражение вычисляется дольше 30 секунд".into())
            }
        }
    }

    async fn text(&self, target: &str, level: usize, expr: &str) -> Result<String, String> {
        let v = self.calc(target, level, &[expr.into()], "context").await?;
        match v["error"].as_str() {
            Some(e) => Err(e.to_owned()),
            None => Ok(v["text"].as_str().unwrap_or("").to_owned()),
        }
    }

    /// Переменные места остановки. Служебные переменные помощника не показываем.
    pub async fn locals(&self, level: usize) -> Result<Value, String> {
        let mut v = self.eval(level, &[], "context").await?;
        if let Some(l) = v["fields"].as_array_mut() {
            l.retain(|x| !x["name"].as_str().is_some_and(|n| n.starts_with("ИИ_")));
        }
        Ok(if v["fields"].is_array() { v["fields"].take() } else { json!([]) })
    }

    /// Записать в переменную значение выражения.
    pub async fn set(&self, level: usize, path: &[Value], expr: &str) -> Result<Value, String> {
        let t = self.target()?;
        let item = |k: &str, v: &str| format!("<calcItem><itemType>{k}</itemType><{k}>{v}</{k}></calcItem>");
        let items: String = path.iter().enumerate().map(|(i, p)| match p { Value::Number(n) => item("index", &n.to_string()), p => item(if i == 0 { "expression" } else { "property" }, &esc(p.as_str().unwrap_or(""))) }).collect();
        let r = self
            .post(
                "modifyValue",
                &format!(
                    "<targetID><id xmlns=\"{NS}debugBaseData\">{}</id></targetID><modifyDataPath><stackLevel xmlns=\"{NS}debugCalculations\">{level}</stackLevel><srcCalcInfo xmlns=\"{NS}debugCalculations\"><expressionID>{}</expressionID><expressionResultID>{}</expressionResultID>{items}<interfaces>context</interfaces></srcCalcInfo></modifyDataPath><newValueInfo><variant xmlns=\"{NS}debugCalculations\">expr</variant><valueExpression xmlns=\"{NS}debugCalculations\">{}</valueExpression></newValueInfo><timeout>3000</timeout>",
                    esc(&t),
                    onec::uuid(),
                    onec::uuid(),
                    esc(expr)
                ),
            )
            .await?;
        let v = r.deep("newValueState").map(result).ok_or("1С не ответила, изменилось ли значение")?;
        match v["error"].as_str() {
            Some(e) => Err(e.to_owned()),
            None => Ok(v),
        }
    }

    /// Что сейчас с отладкой. Ждёт перемен, но не дольше 20 секунд.
    pub async fn state(&self, seen: u64) -> Value {
        let mut rx = self.rev.subscribe();
        let t = Instant::now();
        while *rx.borrow_and_update() <= seen && t.elapsed() < Duration::from_secs(20) {
            let _ = tokio::time::timeout(Duration::from_secs(20).saturating_sub(t.elapsed()), rx.changed()).await;
        }
        let rev = *self.rev.borrow();
        let s = self.st.lock().unwrap();
        let stop = s.stops.first().map(|x| {
            json!({"n": x.n, "why": x.why, "error": x.error, "kind": x.kind, "once": x.once, "more": s.stops.len() - 1,
                "frames": x.frames.iter().filter(|f| !f.hidden).map(|f| json!({"title": f.title, "own": f.own, "method": f.method, "args": f.args, "line": f.line - 1, "level": f.level})).collect::<Vec<_>>()})
        });
        json!({"rev": rev, "ended": s.ended, "stop": stop, "walking": s.walk.is_some(), "muted": s.muted, "errors": s.errors.0, "filter": s.errors.1, "log": s.log, "passes": s.passes.iter().map(|((t, l), n)| json!([t, l, n])).collect::<Vec<_>>(),
            "targets": s.targets.iter().map(|t| json!([t.kind, t.user, t.session, s.picked.get(&t.session).copied().unwrap_or(!self.shared || s.mine == Some(t.session))])).collect::<Vec<_>>(),
            "stands": s.stops.iter().map(|x| json!({"n": x.n, "kind": x.kind, "title": x.frames[0].title, "own": x.frames[0].own, "method": x.frames[0].method, "line": x.frames[0].line - 1, "session": s.targets.iter().find(|t| t.id == x.target).map(|t| t.session)})).collect::<Vec<_>>(),
            "mine": s.mine, "measuring": s.measuring, "shared": self.shared, "url": self.url, "recording": s.trace.as_ref().is_some()})
    }

    pub fn clear(&self) {
        let mut s = self.st.lock().unwrap();
        s.log.clear();
        s.passes.clear();
        drop(s);
        self.told();
    }

}

/// Слова ошибки: у вложенных причин своя запись, берём самую глубокую и общую.
fn fault(x: &Node) -> String {
    let mut out: Vec<String> = vec![];
    let mut at = Some(x);
    while let Some(n) = at {
        let d = n.str("descr");
        // Старые версии пишут слова как есть, новые в base64.
        let t = if d.contains(' ') || d.is_empty() { d.to_owned() } else { Some(unbase(d)).filter(|t| !t.is_empty() && !t.contains('\u{fffd}')).unwrap_or_else(|| d.to_owned()) };
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
        at = n.get("inner");
    }
    // Место ошибки видно и так: «{ОбщийМодуль.Цены.Модуль(12)}: » убираем.
    out.iter().map(|t| if t.starts_with('{') { t.split_once("}: ").map_or(t.as_str(), |p| p.1) } else { t }).collect::<Vec<_>>().join("\n")
}

/// Стек от места остановки наружу. Сервер отдаёт его наоборот.
fn stack(e: &Node) -> Vec<Frame> {
    e.all("callStack")
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .enumerate()
        .map(|(level, f)| {
            let m = f.get("moduleID");
            let of = |n: &str| m.map_or(String::new(), |m| m.str(n).to_owned());
            let said = f.base("presentation");
            let (title, method, args) = told(&said);
            let own = title.starts_with("Внешняя обработка Код") && title[..title.find(':').unwrap_or(title.len())].rsplit("Код").next().is_some_and(|h| h.len() == 12 && h.bytes().all(|b| b.is_ascii_hexdigit()));
            let service = method.starts_with("ИИ_");
            Frame {
                id: Id { url: of("URL"), extension: of("extensionName"), object: of("objectID").to_lowercase(), property: of("propertyID").to_lowercase() },
                hidden: title.starts_with("Внешняя обработка ПосредникПомощника"),
                method: if own && service { String::new() } else { method },
                args: if own && service { String::new() } else { args },
                title,
                line: f.str("lineNo").parse().unwrap_or(1).max(1),
                level,
                own,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::deep::Plan;
    use super::*;

    #[test]
    fn reads_answers() {
        let n = Node::parse(r#"<?xml version="1.0"?><response xmlns:a="x"><a:result xsi:type="a:T"><a:cmdID>callStackFormed</a:cmdID><targetID><id>7</id></targetID><callStack><moduleID><objectID>AB</objectID><propertyID>c</propertyID></moduleID><lineNo>9</lineNo><presentation>0JzQvtC00YPQu9GM0KHQtdCw0L3RgdCwLtCQKCk=</presentation></callStack><empty/><t>1 &lt; 2 &amp;&amp; 3</t></a:result></response>"#);
        let r = n.deep("result").unwrap();
        assert_eq!((r.str("cmdID"), r.str("t"), r.get("targetID").unwrap().str("id")), ("callStackFormed", "1 < 2 && 3", "7"));
        let f = stack(r);
        assert_eq!((f[0].title.as_str(), f[0].method.as_str(), f[0].line, f[0].id.object.as_str()), ("Модуль сеанса", "А", 9, "ab"));
        assert_eq!(crate::dbgs::wide(b"\xFF\xFE1\x002\x00:\x003\x00\r\x00\n\x00"), "12:3");
    }

    #[test]
    fn names_modules() {
        for (said, title, method, args) in [
            ("ОбщийМодуль.Проба.Модуль.Собрать(Сколько = 5)", "Общий модуль Проба", "Собрать", "Сколько = 5"),
            ("Справочник.Товары.МодульМенеджера.Найти()", "Справочник Товары: Модуль менеджера", "Найти", ""),
            ("Документ.Заказ.Форма.ФормаДокумента.Форма.ПриОткрытии(Отказ = Ложь)", "Документ Заказ: Форма ФормаДокумента", "ПриОткрытии", "Отказ = Ложь"),
            ("Обработка.Обмен.Команда.Начать.МодульКоманды.Пуск()", "Обработка Обмен: Команда Начать", "Пуск", ""),
            ("ОбщаяФорма.Выбор.Форма.Закрыть()", "ОбщаяФорма Выбор: Модуль формы", "Закрыть", ""),
            ("ВнешняяОбработка.Загрузка.МодульОбъекта.Пуск(А = \"(1.2)\")", "Внешняя обработка Загрузка: Модуль объекта", "Пуск", "А = \"(1.2)\""),
            ("МодульУправляемогоПриложения.Проверить()", "Модуль управляемого приложения", "Проверить", ""),
            ("Справочник.Товары.МодульОбъекта", "Справочник Товары: Модуль объекта", "", ""),
        ] {
            assert_eq!(told(said), (title.into(), method.into(), args.into()), "{said}");
        }
    }

    #[test]
    fn finds_module_numbers() {
        let root = crate::meta::tests::sample("debug");
        let u = |n: u8| format!("00000000-0000-0000-0000-0000000000{n:02}");
        let put = |p: &str, t: String| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        put("CommonModules/Цены.xml", format!("<MetaDataObject xmlns=\"x\"><CommonModule uuid=\"{}\"><Name>Цены</Name>", u(1)));
        put("Catalogs/Склады.xml", format!("<Catalog uuid=\"{}\"><Name>Склады</Name><Command uuid=\"{}\"><Properties><Name>Печать</Name></Properties></Command><Command uuid=\"{}\"><Properties><Name>Отчет</Name>", u(2), u(3), u(4)));
        put("Catalogs/Склады/Forms/Форма.xml", format!("<Form uuid=\"{}\">", u(5)));
        put("Configuration.xml", format!("<Configuration uuid=\"{}\">", u(6)));
        put("CommonModules/Цены/Ext/Module.bsl", "\u{feff}А = 1;\r\nБ = 2;".into());
        for (title, n, prop) in [("Общий модуль Цены", 1, COMMON), ("Справочник Склады: Модуль объекта", 2, OBJECT), ("Справочник Склады: Команда Отчет", 4, COMMAND), ("Справочник Склады: Форма Форма", 5, FORM), ("Модуль сеанса", 6, ROOT[1].3)] {
            assert_eq!(id_of(title, Some(&root), None).unwrap(), Id { object: u(n), property: prop.into(), ..Default::default() }, "{title}");
        }
        assert!(id_of("Общий модуль Нет", Some(&root), None).unwrap_err().contains("нет описания"));
        assert!(id_of("Общий модуль Цены", None, None).unwrap_err().contains("Настройки"));
        assert_eq!(source("Общий модуль Цены", Some(&root), None).unwrap(), "А = 1;\nБ = 2;");
    }

    #[test]
    fn counts_passes_and_splits_notes() {
        let p = |hits, how: &str| Point { hits, how: how.into(), ..Default::default() };
        let run = |p: Point| (1..=6).filter(|n| due(&p, *n)).collect::<Vec<_>>();
        assert_eq!((run(p(0, "")), run(p(3, "eq")), run(p(5, "ge")), run(p(2, "mod"))), (vec![1, 2, 3, 4, 5, 6], vec![3], vec![5, 6], vec![2, 4, 6]));
        assert_eq!(pieces("Цена {А + 1} и {Б}!"), [Ok("Цена ".into()), Err("А + 1".to_owned()), Ok(" и ".into()), Err("Б".to_owned()), Ok("!".into())]);
        assert_eq!(pieces("без {скобки"), [Ok("без {скобки".to_owned())]);
    }

    #[test]
    fn writes_points() {
        let x = points_xml(&[(Id { object: "o".into(), property: "p".into(), ..Default::default() }, vec![(3, "А < 5".into()), (7, String::new())])]);
        assert!(x.contains(">ConfigModule</type>") && x.contains("<condition>А &lt; 5</condition>") && x.matches("<bpInfo>").count() == 2, "{x}");
        assert!(Id { url: "e1cib/x".into(), ..Default::default() }.xml().contains("ExtMDModule"));
    }

    #[test]
    fn shows_collections_as_tables() {
        let cell = |n: &str, t: &str, v: &str| format!("<valueOfContextPropInfo><propInfo><propName>{n}</propName></propInfo><valueInfo><typeName>{t}</typeName>{v}</valueInfo></valueOfContextPropInfo>");
        let row = |n: u32| format!("<valueOfCollectionInfo><valueInfo><typeName>СтрокаТаблицыЗначений</typeName></valueInfo>{}{}</valueOfCollectionInfo>", cell("Цена", "Число", &format!("<valueDecimal>{n}</valueDecimal>")), cell("Дата", "Дата", "<valueDateTime>2026-01-02T03:04:05</valueDateTime>"));
        let v = result(Node::parse(&format!("<r><resultValueInfo><typeName>ТаблицаЗначений</typeName><isIIndexedCollectionRO>true</isIIndexedCollectionRO></resultValueInfo><calculationResult><viewInterface>collection</viewInterface>{}{}</calculationResult></r>", row(1), row(2))).get("r").unwrap());
        assert_eq!(v["items"], json!({"columns": [{"name": "Цена", "type": "Число"}, {"name": "Дата", "type": "Дата"}], "rows": [[1.0, {"d": "2026-01-02 03:04:05"}], [2.0, {"d": "2026-01-02 03:04:05"}]], "total": 2}));
        assert_eq!(v["rows"], "collection");
        let v = result(Node::parse("<r><errorOccurred>true</errorOccurred><exceptionStr>eygxLDEpfTog0J3QtdGC</exceptionStr></r>").get("r").unwrap());
        assert_eq!(v["error"], "Нет");
    }

    /// Настоящая 1С. AI1C_1C: путь к 1cv8.exe, AI1C_BASE: база, AI1C_DUMP: её выгрузка.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live() {
        let var = |n: &str| std::env::var(n).unwrap();
        let (exe, root) = (PathBuf::from(var("AI1C_1C")), PathBuf::from(var("AI1C_DUMP")));
        let d = Session::start(&exe, "DefAlias").await.unwrap();
        println!("сервер {}", d.url);
        let con = Arc::new(crate::console::Console::default());
        con.open(&exe, &var("AI1C_BASE"), Some(d.clone())).unwrap();
        for _ in 0..90 {
            if con.state()["state"] == "on" { break; }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        println!("база {}", con.state());
        assert_eq!(con.state()["state"], "on");
        let calc = "Общий модуль РасчетЦен";
        let row = source(calc, Some(&root), None).unwrap().lines().position(|l| l.contains("Возврат Окр")).unwrap() as u32;
        let p = |line, cond: &str, hits, log: &str| Point { line, on: true, cond: cond.into(), hits, how: "eq".into(), log: log.into(), ..Default::default() };
        println!("точки {:?}", d.points(vec![], Some(root.clone()), None, None).await);
        let code = "Т = Новый ТаблицаЗначений;\nТ.Колонки.Добавить(\"Цена\");\nС = Новый Соответствие;\nС.Вставить(\"а\", 1);\nДля К = 1 По 5 Цикл\n\tТ.Добавить().Цена = РасчетЦен.ЦенаСоСкидкой(К * 100, 10);\nКонецЦикла;\nМ = Новый Массив;\nМ.Добавить(Т);\nН = 1 + 1;";
        for client in [false, true] {
            let code = if client { "А = 1;\nБ = Новый Массив;\nБ.Добавить(А);\nСообщить(А);" } else { code }.to_owned();
            let points = if client { vec![p(2, "", 0, "")] } else { vec![p(5, "", 3, ""), p(4, "", 0, "вход {С.Количество()}"), p(9, "", 0, "")] };
            let (c, run) = (con.clone(), crate::console::Run { own: None, text: code, at: 0, args: vec![], rollback: true, limit: 100, timed: false, client: Some(client), debug: Some(points), keep: false, watch: false });
            let work = tokio::spawn(async move { c.code(None, run).await });
            let next = async |was: u64| {
                let mut rev = 0;
                for _ in 0..20 {
                    let v = tokio::time::timeout(Duration::from_secs(12), d.state(rev)).await.unwrap_or_default();
                    rev = v["rev"].as_u64().unwrap_or(rev);
                    if v["stop"]["n"].as_u64().is_some_and(|n| n > was) { println!("стоп {}", v["stop"]); return v["stop"]["n"].as_u64().unwrap(); }
                    if work.is_finished() { return 0; }
                }
                0
            };
            let mut n = next(0).await;
            assert!(n > 0, "не остановилось: {:?}", work.await);
            println!("переменные {}", d.locals(0).await.unwrap());
            if !client {
                println!("таблица {}", d.eval(0, &["Т".into()], "collection").await.unwrap());
                println!("строка {}", d.eval(0, &["Т".into(), 1.into()], "context").await.unwrap());
                println!("соответствие {}", d.eval(0, &["С".into()], "enum").await.unwrap());
                println!("ошибка {}", d.eval(0, &["Нет".into()], "context").await.unwrap());
                println!("запись {:?}", d.set(0, &["К".into()], "4").await);
                let t = Instant::now();
                d.go("into", "").await.unwrap(); n = next(n).await;
                println!("вход {:?}", t.elapsed());
                d.go("out", "").await.unwrap(); n = next(n).await;
                d.go("until", "К").await.unwrap(); n = next(n).await;
                println!("точки {:?}", d.points(vec![Point { title: calc.into(), ..p(row, "Цена > 400", 0, "") }], Some(root.clone()), None, None).await);
                d.go("go", "").await.unwrap(); n = next(n).await;
                d.go("go", "").await.unwrap(); n = next(n).await;
            }
            while n > 0 { d.go("go", "").await.unwrap(); n = next(n).await; }
            println!("итог {}", work.await.unwrap().unwrap());
            println!("журнал {}", d.state(0).await["log"]);
        }
        // Ошибка в коде.
        d.errors(true, "").await.unwrap();
        let (c, run) = (con.clone(), crate::console::Run { own: None, text: "А = 0;\nБ = 1 / А;".into(), at: 0, args: vec![], rollback: true, limit: 10, timed: false, client: Some(false), debug: Some(vec![]), keep: false, watch: false });
        let work = tokio::spawn(async move { c.code(None, run).await });
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let v = d.state(0).await;
            if !v["stop"].is_null() {
                println!("ошибка {}", v["stop"]);
                tokio::time::sleep(Duration::from_secs(1)).await;
                assert!(!work.is_finished(), "код не остановился на ошибке");
                d.go("go", "").await.unwrap();
            }
            if work.is_finished() { break; }
        }
        println!("итог {:?}", work.await.unwrap());
        con.close();
        d.close().await;
    }

    /// Окно 1С, которое открыл человек. AI1C_PID: его программа. Отладку в окне по адресу из журнала включает другой.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_attach() {
        let pid: u32 = std::env::var("AI1C_PID").unwrap().parse().unwrap();
        let w = crate::win::clients().into_iter().find(|w| w.thread_pid().1 == pid).unwrap();
        let exe = crate::platform::find(crate::win::exe(w)).unwrap();
        println!("окна {} найдено {:?}", crate::start::windows(), crate::start::window(&std::env::var("AI1C_BASE").unwrap()));
        let front = crate::win::foreground();
        let con = Arc::new(crate::console::Console::default());
        let on = async || {
            let t = Instant::now();
            con.attach(&exe, "проба", w).unwrap();
            while con.state()["state"] != "on" {
                assert!(t.elapsed() < Duration::from_secs(40), "{}", con.state());
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            println!("подключено за {:?}: {}", t.elapsed(), con.state());
        };
        on().await;
        println!("окно впереди прежнее: {}", front == crate::win::foreground());
        let run = async |client, points: Option<Vec<Point>>| {
            let r = crate::console::Run { own: None, text: "А = 1;\nБ = А + 1;\nВ = Б + 1;".into(), at: 0, args: vec![], rollback: true, limit: 10, timed: false, client: Some(client), debug: points, keep: false, watch: false };
            let c = con.clone();
            tokio::spawn(async move { c.code(None, r).await })
        };
        println!("код {:?}", run(false, None).await.await.unwrap());
        let (exe1, connect) = con.opened().unwrap();
        let d = con.server(None, &exe1, &crate::start::key_of(&connect), "DefAlias").await.unwrap();
        con.debug_with(d.clone());
        assert_eq!(con.state()["debug"], false);
        println!("адрес {}", d.url);
        for turn in 0..2 {
            for _ in 0..60 {
                if con.state()["debug"] == true { break; }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            assert_eq!(con.state()["debug"], true, "отладку не включили");
            d.mine(con.state()["about"]["session"].as_u64().unwrap() as u32);
            for client in [false, true, false] {
                let t = Instant::now();
                let work = run(client, Some(vec![Point { line: 1, on: true, ..Default::default() }])).await;
                let mut stood = false;
                while !work.is_finished() && t.elapsed() < Duration::from_secs(20) {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    if !d.state(0).await["stop"].is_null() {
                        println!("стоит за {:?}: {}", t.elapsed(), d.locals(0).await.unwrap());
                        // Долгая остановка не должна выглядеть закрытой базой.
                        if turn == 0 && !client && !stood { tokio::time::sleep(Duration::from_secs(14)).await; assert_eq!(con.state()["state"], "on"); }
                        stood = true;
                        d.go("go", "").await.unwrap();
                    }
                }
                assert!(stood, "не остановилось, на клиенте: {client}");
                work.await.unwrap().unwrap();
            }
            d.rest().await;
            con.close();
            tokio::time::sleep(Duration::from_secs(4)).await;
            if turn == 0 { on().await; }
        }
        d.close().await;
        // Помощника закрыли и открыли снова: сервер отладки другой, окно то же.
        on().await;
        let d = con.server(None, &exe1, &crate::start::key_of(&connect), "DefAlias").await.unwrap();
        con.debug_with(d.clone());
        let t = Instant::now();
        while con.state()["debug"] != true && t.elapsed() < Duration::from_secs(12) {
            let _ = run(false, None).await.await.unwrap();
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        println!("после перезапуска {} отладка {} за {:?}", d.url, con.state()["debug"], t.elapsed());
        con.close();
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    /// Как 1С называет обработку, открытую из файла. AI1C_EPF: файл.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_file() {
        let var = |n: &str| std::env::var(n).unwrap();
        let (exe, root) = (PathBuf::from(var("AI1C_1C")), PathBuf::from(var("AI1C_DUMP")));
        let d = Session::start(&exe, "DefAlias").await.unwrap();
        let con = Arc::new(crate::console::Console::default());
        con.open(&exe, &var("AI1C_BASE"), Some(d.clone())).unwrap();
        for _ in 0..90 {
            if con.state()["state"] == "on" { break; }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        d.st.lock().unwrap().known.insert("Внешняя обработка КодПроба: Модуль объекта".into(), Ok(Id { object: "f8096168-d968-43bf-8404-8e794315e5d9".into(), property: OBJECT.into(), ..Default::default() }));
        let calc = "Общий модуль РасчетЦен";
        let row = source(calc, Some(&root), None).unwrap().lines().position(|l| l.contains("Если Процент")).unwrap() as u32;
        d.points(vec![Point { title: calc.into(), line: row, on: true, ..Default::default() }, Point { title: "Внешняя обработка КодПроба: Модуль объекта".into(), line: 3, on: true, ..Default::default() }], Some(root), None, Some(var("AI1C_EPF").into())).await.unwrap();
        // В тесте обработка не раскрыта, поэтому её номер подставляем сами.
        let run = crate::console::Run { own: None, text: format!("Проба.ПрямоИзФайла(\"{}\");", var("AI1C_EPF")), at: 0, args: vec![], rollback: true, limit: 10, timed: false, client: Some(false), debug: Some(vec![]), keep: false, watch: false };
        let c = con.clone();
        let work = tokio::spawn(async move { c.code(None, run).await });
        for _ in 0..80 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let list = d.st.lock().unwrap().stops.iter().map(|s| format!("{:?}", s.frames[0])).collect::<Vec<_>>();
            if !list.is_empty() { println!("{list:?}"); d.go("go", "").await.unwrap();
            }
            if work.is_finished() { break; }
        }
        println!("итог {:?}", work.is_finished());
        con.close();
        d.close().await;
    }

    /// Сеансы, выполненные строки, запись хода, запросы и значения кодом в настоящей 1С.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_deep() {
        let var = |n: &str| std::env::var(n).unwrap();
        let (exe, root) = (PathBuf::from(var("AI1C_1C")), PathBuf::from(var("AI1C_DUMP")));
        // Чужой сервер отладки: его держит первый сеанс, второй подключается по адресу.
        let host = Session::start(&exe, "DefAlias").await.unwrap();
        let shared = std::env::var("AI1C_SHARED").is_ok();
        let d = if shared {
            host.post("detachDebugUI", "").await.unwrap();
            host.over.store(true, SeqCst);
            Session::join(&host.url, "DefAlias").await.unwrap()
        } else {
            host.clone()
        };
        let con = Arc::new(crate::console::Console::default());
        con.open(&exe, &var("AI1C_BASE"), Some(d.clone())).unwrap();
        for _ in 0..60 {
            if con.state()["state"] == "on" { break; }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        assert_eq!(con.state()["state"], "on");
        d.mine(con.state()["about"]["session"].as_u64().unwrap() as u32);
        tokio::time::sleep(Duration::from_millis(300)).await;
        println!("сеансы {}", d.state(0).await["targets"]);
        let calc = "Общий модуль РасчетЦен";
        let lines = source(calc, Some(&root), None).unwrap();
        let row = |t: &str| lines.lines().position(|l| l.contains(t)).unwrap() as u32;
        d.points(vec![], Some(root.clone()), None, None).await.unwrap();
        let run = |text: &str, points: Vec<Point>| {
            let (c, run) = (con.clone(), crate::console::Run { own: None, text: text.into(), at: 0, args: vec![], rollback: true, limit: 100, timed: false, client: Some(false), debug: Some(points), keep: false, watch: false });
            tokio::spawn(async move { c.code(None, run).await })
        };
        let stop = async || {
            for _ in 0..60 {
                tokio::time::sleep(Duration::from_millis(80)).await;
                let v = d.state(0).await;
                if !v["stop"].is_null() { return v; }
            }
            panic!("не остановилось")
        };
        let at = |line| vec![Point { line, on: true, ..Default::default() }];
        // Запись хода вместе с замером.
        let w = |line, now: &[&str], set: &[&str]| deep::Watch { line, now: now.iter().map(|s| s.to_string()).collect(), set: set.iter().map(|s| s.to_string()).collect() };
        let code = "Сумма = 0;\nДля К = 1 По 3 Цикл\n\tЦена = РасчетЦен.ЦенаСоСкидкой(К * 100, 10);\n\tСумма = Сумма + Цена;\nКонецЦикла;\nТ = Новый Массив;\nТ.Добавить(Сумма);\nА = 1;";
        let plan = vec![
            Plan { title: String::new(), lines: vec![w(0, &[], &["Сумма"]), w(1, &[], &["К"]), w(2, &[], &["Цена"]), w(3, &[], &["Сумма"]), w(4, &[], &[]), w(5, &[], &["Т"]), w(6, &[], &["Т"]), w(7, &[], &["А"]), w(8, &[], &[])] },
            Plan { title: calc.into(), lines: vec![w(row("Если Процент"), &["Цена", "Процент"], &[]), w(row("Возврат Окр"), &["Окр(Цена * (1 - Процент / 100), 2)"], &[])] },
        ];
        d.trace(plan, Some(root.clone()), None).await.unwrap();
        d.measure(true).await.unwrap();
        let t = Instant::now();
        let r = run(code, vec![]).await.unwrap().unwrap();
        println!("запуск {:?} {}", t.elapsed(), r["error"]);
        let rec = d.traced().await;
        println!("запись {rec}");
        let t = Instant::now();
        d.measure(false).await.unwrap();
        let c = d.covered().await.unwrap();
        println!("строки {:?} {c}", t.elapsed());
        let list = rec["list"].as_array().unwrap();
        let last = |n: &str| list.iter().rev().find_map(|r| r["v"].as_array()?.iter().find(|v| v[0] == n).map(|v| v[2].clone())).unwrap();
        assert_eq!(last("Сумма"), "540");
        assert!(list.iter().any(|r| r["t"] == calc && r["now"] == true && r["v"][0][2] == "270"));
        assert!(c.as_array().unwrap().iter().any(|m| m["title"] == calc) && c[0]["title"] == "" && c[0]["lines"].as_array().unwrap().iter().any(|l| l[0] == 2 && l[1] == 3), "{c}");
        // Фоновое задание. В общем сервере отладки его сеанс сначала не выбран.
        d.points(vec![Point { title: calc.into(), line: row("Возврат Окр"), on: true, ..Default::default() }], Some(root.clone()), None, None).await.unwrap();
        let bg = "П = Новый Массив;\nП.Добавить(200);\nП.Добавить(10);\nЗ = ФоновыеЗадания.Выполнить(\"РасчетЦен.ЦенаСоСкидкой\", П);\nЗ.ОжидатьЗавершения(4);";
        let w = run(bg, vec![]);
        if shared {
            assert!(w.await.unwrap().unwrap()["error"].is_null());
            assert!(d.state(0).await["stop"].is_null());
        } else {
            let v = stop().await;
            println!("фоновое {} {}", v["stop"]["kind"], v["stands"]);
            assert_eq!(v["stop"]["kind"], "Фоновое задание");
            println!("параметр {:?} {:?}", d.code(0, "Цена").await, d.code(0, "Процент").await);
            let n = v["stands"][0]["session"].as_u64().unwrap() as u32;
            d.choose(n, false).await.unwrap();
            assert!(d.state(0).await["stop"].is_null());
            w.await.unwrap().unwrap();
        }
        d.points(vec![], Some(root.clone()), None, None).await.unwrap();
        // Запросы, временные таблицы и значения кодом.
        let code = "М = Новый МенеджерВременныхТаблиц;\nД = Новый Запрос(\"ВЫБРАТЬ 1 КАК А ПОМЕСТИТЬ Т1\");\nД.МенеджерВременныхТаблиц = М;\nД.Выполнить();\nЗ = Новый Запрос(\"ВЫБРАТЬ &П КАК А ПОМЕСТИТЬ ВТ; ВЫБРАТЬ А, \"\"х\"\" КАК Б ИЗ ВТ; УНИЧТОЖИТЬ ВТ\");\nЗ.УстановитьПараметр(\"П\", 5);\nБ = Новый Запрос(\"ВЫБРАТЬ Т1.А ИЗ Т1; ВЫБРАТЬ 3 КАК А ПОМЕСТИТЬ Т2\");\nБ.МенеджерВременныхТаблиц = М;\nТ = Новый ТаблицаЗначений;\nТ.Колонки.Добавить(\"Ц\");\nТ.Добавить().Ц = 3.25;\nС = Новый Структура(\"Дата, Ссылка, Список, Имя\", '20260102', Справочники.Номенклатура.ПустаяСсылка(), Новый Массив, \"а\"\"б\");\nС.Список.Добавить(1);\nВ1 = Новый Соответствие;\nВ1.Вставить(1, 2);\nР = 1;\nФ = Р;";
        let w = run(code, at(16));
        stop().await;
        for n in ["З", "Б", "Д"] {
            let t = Instant::now();
            let q = d.query(0, &[n.into()]).await.unwrap();
            println!("запрос {n} {:?} {q}", t.elapsed());
            assert_eq!(q["left"], "");
            assert!(q["parts"].as_array().unwrap().iter().all(|p| p["error"].is_null()), "{q}");
        }
        println!("таблицы {}", d.tables(0, &["М".into()]).await.unwrap());
        assert_eq!(d.eval(0, &["М.Таблицы.Количество()".into()], "context").await.unwrap()["raw"], 1.0);
        assert_eq!(d.eval(0, &["З.МенеджерВременныхТаблиц".into()], "context").await.unwrap()["type"], "Неопределено");
        let mut made = String::new();
        for n in ["Т", "С", "В1", "Р"] {
            made += &d.code(0, n).await.unwrap().join("\n");
            made += "\n";
        }
        println!("код\n{made}\nменеджер {:?}", d.code(0, "М").await);
        d.go("go", "").await.unwrap();
        w.await.unwrap().unwrap();
        // Записанный код создаёт те же значения.
        let r = run(&(made + "Итог = Строка(Т[0].Ц) + С.Имя + В1[1] + С.Список[0] + С.Дата;"), vec![]).await.unwrap().unwrap();
        println!("обратно {}", r["vars"]);
        assert!(r["error"].is_null() && r["vars"].to_string().contains("3,25а"), "{r}");
        con.close();
        d.close().await;
    }
}
