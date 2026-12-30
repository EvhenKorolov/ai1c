//! Синтаксис-помощник: типы, методы и функции платформы. Читается из справки установленной
//! у человека 1С (shcntx_ru.hbk), разобранный вид хранится рядом с моделями обновлений.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub types: Vec<String>,
    pub about: String,
    pub optional: bool,
}

/// Метод, свойство или функция глобального контекста.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    pub en: String,
    pub method: bool,
    pub params: Vec<Param>,
    /// Варианты вызова, как в справке.
    pub calls: Vec<String>,
    /// Тип свойства или результата. Пусто: метод ничего не возвращает.
    pub types: Vec<String>,
    pub about: String,
    pub server: bool,
    pub client: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Kind {
    pub name: String,
    pub en: String,
    pub about: String,
    /// Что даёт обход «Для Каждого».
    pub items: Vec<String>,
    pub members: Vec<Member>,
    pub ctors: Vec<Member>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Help {
    pub version: String,
    pub kinds: Vec<Kind>,
    pub globals: Vec<Member>,
    #[serde(skip)]
    by_kind: HashMap<String, usize>,
    #[serde(skip)]
    by_global: HashMap<String, usize>,
}

/// При изменении разбора номер растёт, и старый разобранный файл не берётся.
const FORMAT: u32 = 1;

/// Файлы справки лежат сжатыми подряд: оглавление архива даёт имя, место и размер.
struct Book {
    bytes: Vec<u8>,
    base: usize,
    files: Vec<(String, usize, usize)>,
}

fn u16_at(b: &[u8], i: usize) -> usize {
    b.get(i..i + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]) as usize)
}
fn u32_at(b: &[u8], i: usize) -> usize {
    b.get(i..i + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize)
}
fn seek(b: &[u8], from: usize, mark: &[u8]) -> Option<usize> {
    let first = mark[0];
    let mut i = from;
    while let Some(p) = b.get(i..)?.iter().position(|c| *c == first) {
        i += p;
        if b[i..].starts_with(mark) {
            return Some(i);
        }
        i += 1;
    }
    None
}

impl Book {
    fn open(p: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
        let base = seek(&bytes, 0, b"PK\x03\x04").ok_or("В файле справки нет страниц")?;
        let (mut files, mut i) = (vec![], base);
        while let Some(p) = seek(&bytes, i, b"PK\x01\x02") {
            let (method, size, name) = (u16_at(&bytes, p + 10), u32_at(&bytes, p + 20), u16_at(&bytes, p + 28));
            let Some(n) = bytes.get(p + 46..p + 46 + name) else { break };
            i = p + 46;
            if method == 8 && let Ok(n) = std::str::from_utf8(n) {
                files.push((n.to_owned(), u32_at(&bytes, p + 42), size));
                i += name;
            }
        }
        Ok(Self { bytes, base, files })
    }

    fn page(&self, at: usize, size: usize) -> Option<String> {
        let p = self.base + at;
        if !self.bytes.get(p..)?.starts_with(b"PK\x03\x04") {
            return None;
        }
        let s = p + 30 + u16_at(&self.bytes, p + 26) + u16_at(&self.bytes, p + 28);
        let mut out = vec![];
        flate2::read::DeflateDecoder::new(self.bytes.get(s..s + size)?).take(4_000_000).read_to_end(&mut out).ok()?;
        Some(String::from_utf8_lossy(out.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&out)).into_owned())
    }
}

/// Текст страницы без разметки.
fn plain(html: &str) -> String {
    let (mut out, mut tag) = (String::new(), String::new());
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => (inside, tag) = (true, String::new()),
            '>' if inside => {
                inside = false;
                let t = tag.to_lowercase();
                if t.starts_with("br") || t.starts_with("p") || t.starts_with("/p") || t.starts_with("li") || t.starts_with("/div") {
                    out.push('\n');
                }
            }
            _ if inside => tag.push(c),
            _ => out.push(c),
        }
    }
    let out = out.replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("&quot;", "\"").replace("&amp;", "&");
    out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// «Имя (Name)» на две части. От шаблона «СправочникСсылка.<Имя справочника>» остаётся начало.
fn names(s: &str) -> (String, String) {
    let (ru, en) = s.rsplit_once(" (").map_or((s, ""), |(a, b)| (a, b.trim_end_matches(')')));
    let cut = |t: &str| t.split(['<', ' ']).next().unwrap_or("").trim_end_matches(['.', ':']).to_owned();
    (cut(ru.trim()), cut(en))
}

/// Перечень типов после «Тип:».
fn types(s: &str) -> Vec<String> {
    let Some(rest) = s.trim_start().strip_prefix("Тип:") else { return vec![] };
    let line = rest.trim_start().lines().next().unwrap_or("");
    let line = line.split(". ").next().unwrap_or(line).trim_end().trim_end_matches('.');
    line.split([',', ';']).map(|t| names(t.trim()).0).filter(|t| !t.is_empty() && t.chars().next().is_some_and(char::is_alphabetic)).collect()
}

/// Описание после перечня типов.
fn after_types(s: &str) -> String {
    let t = s.trim();
    if t.starts_with("Тип:") { t.split_once('\n').map_or("", |x| x.1).to_owned() } else { t.to_owned() }
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_owned() } else { s.chars().take(n).collect::<String>().trim_end().to_owned() + "…" }
}

/// Страница: заголовок и разделы по порядку.
fn sections(html: &str) -> (String, Vec<(String, String)>) {
    let title = html.split_once("<h1").and_then(|x| x.1.split_once('>')).and_then(|x| x.1.split_once("</h1>")).map(|x| plain(x.0)).unwrap_or_default();
    let mut out = vec![];
    for part in html.split("<p class=\"V8SH_chapter\">").skip(1) {
        let (head, body) = part.split_once("</p>").unwrap_or((part, ""));
        out.push((plain(head).trim_end_matches(':').to_owned(), body.to_owned()));
    }
    (title, out)
}

fn member(html: &str, method: bool) -> Option<Member> {
    let (title, parts) = sections(html);
    let heading = html.split_once("<p class=\"V8SH_heading\">").and_then(|x| x.1.split_once("</p>")).map(|x| plain(x.0));
    let (name, en) = names(&heading.unwrap_or_else(|| title.clone()));
    let mut m = Member { name, en, method, ..Default::default() };
    for (head, body) in &parts {
        match head.as_str() {
            "Синтаксис" => m.calls.push(plain(body).replace('\n', " ")),
            // У методов с вариантами вызова берём параметры первого: остальные видны в `calls`.
            "Параметры" if m.params.is_empty() => {
                for p in body.split("<div class=\"V8SH_rubric\">").skip(1) {
                    let (h, b) = p.split_once("</div>").unwrap_or((p, ""));
                    let h = plain(h);
                    let name = h.split('>').next().unwrap_or("").trim_start_matches('<').trim().to_owned();
                    let b = plain(b);
                    m.params.push(Param { name, types: types(&b), about: short(&after_types(&b), 400), optional: h.contains("необязательный") });
                }
            }
            "Возвращаемое значение" => m.types = types(&plain(body)),
            "Описание" => {
                let t = plain(body);
                if !method {
                    m.types = types(&t);
                }
                m.about = short(&after_types(&t), 700);
            }
            "Доступность" => {
                let t = plain(body).to_lowercase();
                m.server = t.contains("сервер");
                m.client = t.contains("тонкий клиент");
            }
            _ => {}
        }
    }
    (!m.name.is_empty()).then_some(m)
}

fn parse(p: &Path) -> Result<Help, String> {
    let book = Book::open(p)?;
    let pages: Vec<&(String, usize, usize)> = book.files.iter().filter(|f| f.0.starts_with("objects/") && f.0.ends_with(".html") && !f.0.contains("/events/")).collect();
    // Больше двадцати тысяч страниц: делим между потоками.
    enum Page {
        Kind(Kind),
        Member(Member),
        Ctor(Member),
    }
    let one = |f: &&(String, usize, usize)| -> Option<(String, Page)> {
        let html = book.page(f.1, f.2)?;
        for (dir, method) in [("/methods/", true), ("/properties/", false)] {
            if let Some((owner, _)) = f.0.split_once(dir) {
                return Some((owner.to_owned(), Page::Member(member(&html, method)?)));
            }
        }
        if let Some((owner, _)) = f.0.split_once("/ctors/") {
            let mut m = member(&html, true)?;
            m.name = m.calls.first().map(|c| c.trim_start_matches("Новый").trim().split('(').next().unwrap_or("").trim().to_owned()).unwrap_or_default();
            return Some((owner.to_owned(), Page::Ctor(m)));
        }
        let (title, parts) = sections(&html);
        // «Табличная часть» пишется в два слова, ищем её без пробела.
        let (name, en) = if title.starts_with("Табличная часть") { ("ТабличнаяЧасть".to_owned(), "TabularSection".to_owned()) } else { names(&title) };
        let find = |h: &str| parts.iter().find(|p| p.0 == h).map(|p| p.1.as_str()).unwrap_or("");
        let items = find("Элементы коллекции");
        let items = plain(items.split("<br>").next().unwrap_or("")).lines().flat_map(|l| l.split(',')).map(|t| names(t.trim()).0).filter(|t| !t.is_empty()).take(4).collect();
        Some((f.0.trim_end_matches(".html").to_owned(), Page::Kind(Kind { name, en, about: short(&plain(find("Описание")), 700), items, ..Default::default() })))
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let found: Vec<(String, Page)> = std::thread::scope(|s| {
        let jobs: Vec<_> = pages.chunks(pages.len().div_ceil(threads).max(1)).map(|c| s.spawn(move || c.iter().filter_map(one).collect::<Vec<_>>())).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
    });
    let (mut help, mut at) = (Help::default(), HashMap::new());
    let mut rest = vec![];
    for (path, page) in found {
        match page {
            Page::Kind(k) => {
                at.insert(path, help.kinds.len());
                help.kinds.push(k);
            }
            p => rest.push((path, p)),
        }
    }
    for (path, page) in rest {
        let global = path == "objects/Global context";
        match (page, at.get(&path)) {
            (Page::Member(m), _) if global => help.globals.push(m),
            (Page::Member(m), Some(i)) => help.kinds[*i].members.push(m),
            (Page::Ctor(m), Some(i)) => help.kinds[*i].ctors.push(m),
            _ => {}
        }
    }
    help.kinds.retain(|k| !k.members.is_empty() || !k.ctors.is_empty());
    if help.kinds.len() < 100 || help.globals.len() < 100 {
        return Err("Справка платформы прочитана не полностью".into());
    }
    Ok(help)
}

impl Help {
    fn indexed(mut self) -> Self {
        for (i, k) in self.kinds.iter().enumerate() {
            for n in [&k.name, &k.en] {
                self.by_kind.entry(n.to_lowercase()).or_insert(i);
            }
        }
        for (i, g) in self.globals.iter().enumerate() {
            for n in [&g.name, &g.en] {
                self.by_global.entry(n.to_lowercase()).or_insert(i);
            }
        }
        self
    }

    /// Описание типа. У «СправочникСсылка.Валюты» берётся общее для всех справочников.
    pub fn kind(&self, name: &str) -> Option<&Kind> {
        let low = name.to_lowercase();
        let i = self.by_kind.get(&low).or_else(|| self.by_kind.get(low.split('.').next()?))?;
        self.kinds.get(*i)
    }

    pub fn global(&self, name: &str) -> Option<&Member> {
        self.by_global.get(&name.to_lowercase()).and_then(|i| self.globals.get(*i))
    }

    /// Поиск для синтаксис-помощника: «ТаблицаЗначений.Найти», «Найти/Список» или часть имени.
    pub fn search(&self, q: &str, limit: usize) -> Vec<(String, &Member)> {
        let q = q.trim().to_lowercase();
        let (what, owner) = match (q.split_once('/'), q.split_once('.')) {
            (Some((m, o)), _) | (None, Some((o, m))) => (m.trim().to_owned(), o.trim().to_owned()),
            _ => (q.clone(), String::new()),
        };
        if what.chars().count() < 2 && owner.is_empty() {
            return vec![];
        }
        let mut out: Vec<(u32, String, &Member)> = vec![];
        let rank = |m: &Member| {
            let (a, b) = (m.name.to_lowercase(), m.en.to_lowercase());
            if a == what || b == what { Some(0) } else if a.starts_with(&what) || b.starts_with(&what) { Some(1) } else if a.contains(&what) || b.contains(&what) { Some(2) } else { None }
        };
        if owner.is_empty() {
            out.extend(self.globals.iter().filter_map(|m| Some((rank(m)?, String::new(), m))));
        }
        for k in self.kinds.iter().filter(|k| owner.is_empty() || k.name.to_lowercase().contains(&owner) || k.en.to_lowercase().contains(&owner)) {
            let near = if owner.is_empty() || k.name.to_lowercase() == owner { 0 } else { 3 };
            // Имя самого типа показывает всё, что в нём есть.
            let whole = owner.is_empty() && k.name.to_lowercase() == what;
            out.extend(k.ctors.iter().filter(|_| whole).map(|m| (0, k.name.clone(), m)));
            out.extend(k.members.iter().filter_map(|m| Some((if whole { 1 } else { rank(m)? * 2 + 1 + near }, k.name.clone(), m))));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.len().cmp(&b.1.len())).then(a.2.name.cmp(&b.2.name)));
        out.truncate(limit);
        out.into_iter().map(|x| (x.1, x.2)).collect()
    }
}

static HELP: Mutex<Option<Arc<Help>>> = Mutex::new(None);

/// Справка платформы, если уже прочитана.
/// Пустая справка: когда нужен только состав объектов.
pub fn none() -> &'static Help {
    static NONE: std::sync::LazyLock<Help> = std::sync::LazyLock::new(Help::default);
    &NONE
}

pub fn ready() -> Option<Arc<Help>> {
    HELP.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Прочитать справку платформы. Долго только в первый раз для каждой версии.
pub fn load(exe: &Path, cache: &Path) -> Result<Arc<Help>, String> {
    let v = crate::platform::tag(exe);
    if let Some(h) = ready().filter(|h| h.version == v) {
        return Ok(h);
    }
    let file: PathBuf = cache.join(format!("syntax-{v}-{FORMAT}.json"));
    let saved = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Help>(&b).ok());
    let help = match saved {
        Some(h) => h,
        None => {
            let mut h = parse(&exe.with_file_name("shcntx_ru.hbk")).map_err(|e| format!("Синтаксис-помощник платформы {v} не прочитан: {e}"))?;
            h.version = v;
            let _ = std::fs::create_dir_all(cache);
            // Сначала рядом, затем на место: половина файла никому не нужна.
            let part = file.with_extension("part");
            if serde_json::to_vec(&h).is_ok_and(|b| std::fs::write(&part, b).is_ok()) {
                let _ = std::fs::rename(&part, &file);
            }
            h
        }
    };
    let help = Arc::new(help.indexed());
    *HELP.lock().unwrap_or_else(|e| e.into_inner()) = Some(help.clone());
    Ok(help)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Небольшая справка для проверок без платформы.
    pub fn small() -> Arc<Help> {
        let p = |n: &str, t: &str| Param { name: n.into(), types: vec![t.into()], ..Default::default() };
        let m = |n: &str, t: &[&str], ps: Vec<Param>| Member { name: n.into(), method: true, types: t.iter().map(|s| (*s).into()).collect(), params: ps, server: true, client: true, ..Default::default() };
        let v = |n: &str, t: &str| Member { name: n.into(), types: vec![t.into()], server: true, client: true, ..Default::default() };
        let k = |n: &str, items: &[&str], members: Vec<Member>| Kind { name: n.into(), items: items.iter().map(|s| (*s).into()).collect(), members, ..Default::default() };
        let mut sql = v("Справочники", "СправочникиМенеджер");
        sql.client = false;
        let help = Help {
            version: "0".into(),
            globals: vec![m("Сообщить", &[], vec![p("ТекстСообщения", "Строка")]), m("ТекущаяДата", &["Дата"], vec![]), sql],
            kinds: vec![
                k("ТаблицаЗначений", &["СтрокаТаблицыЗначений"], vec![m("Добавить", &["СтрокаТаблицыЗначений"], vec![]), m("Найти", &["СтрокаТаблицыЗначений", "Неопределено"], vec![p("Значение", "Произвольный"), p("Колонки", "Строка")]), v("Колонки", "КоллекцияКолонокТаблицыЗначений"), m("Скопировать", &["ТаблицаЗначений"], vec![])]),
                k("СтрокаТаблицыЗначений", &[], vec![m("Владелец", &["ТаблицаЗначений"], vec![])]),
                k("КоллекцияКолонокТаблицыЗначений", &[], vec![m("Добавить", &[], vec![p("Имя", "Строка")])]),
                k("Структура", &["КлючИЗначение"], vec![m("Вставить", &[], vec![p("Ключ", "Строка"), p("Значение", "Произвольный")]), m("Свойство", &["Булево"], vec![])]),
                k("Массив", &["Произвольный"], vec![m("Добавить", &[], vec![]), m("Количество", &["Число"], vec![])]),
                k("Запрос", &[], vec![v("Текст", "Строка"), m("Выполнить", &["РезультатЗапроса"], vec![]), m("УстановитьПараметр", &[], vec![p("Имя", "Строка"), p("Значение", "Произвольный")])]),
                k("РезультатЗапроса", &[], vec![m("Выбрать", &["ВыборкаИзРезультатаЗапроса"], vec![]), m("Выгрузить", &["ТаблицаЗначений", "ДеревоЗначений"], vec![]), m("Пустой", &["Булево"], vec![])]),
                k("ВыборкаИзРезультатаЗапроса", &[], vec![m("Следующий", &["Булево"], vec![])]),
                k("СправочникиМенеджер", &["СправочникМенеджер"], vec![]),
                k("СправочникМенеджер", &[], vec![m("НайтиПоКоду", &["СправочникСсылка", "Неопределено"], vec![]), m("СоздатьЭлемент", &["СправочникОбъект"], vec![])]),
                k("СправочникСсылка", &[], vec![m("ПолучитьОбъект", &["СправочникОбъект"], vec![]), v("Код", "Строка"), v("Ссылка", "СправочникСсылка")]),
                k("СправочникОбъект", &[], vec![m("Записать", &[], vec![]), v("Ссылка", "СправочникСсылка")]),
                k("ДокументСсылка", &[], vec![v("Дата", "Дата")]),
                k("ДокументТабличнаяЧасть", &[], vec![m("Количество", &["Число"], vec![])]),
            ],
            ..Default::default()
        };
        Arc::new(help.indexed())
    }

    #[test]
    fn reads_page() {
        let html = r#"<h1 class="V8SH_pagetitle">ТаблицаЗначений.Найти (ValueTable.Find)</h1><p class="V8SH_heading">Найти (Find)</p><p class="V8SH_chapter">Синтаксис:</p>Найти(&lt;Значение&gt;, &lt;Колонки&gt;)<p class="V8SH_chapter">Параметры:</p><div class="V8SH_rubric"> <p>&lt;Значение&gt; (обязательный)</div>Тип: Произвольный. <br>Искомое значение.<div class="V8SH_rubric"> <p>&lt;Колонки&gt; (необязательный)</div>Тип: <a href="x">Строка</a>. <br>Список имен.<p class="V8SH_chapter">Возвращаемое значение:</p>Тип: <a>СтрокаТаблицыЗначений</a>, <a>Неопределено</a>. <br>Строка.<p class="V8SH_chapter">Описание:</p><p>Ищет значение.</p><p class="V8SH_chapter">Доступность: </p><p>Сервер, толстый клиент.</p>"#;
        let m = member(html, true).unwrap();
        assert_eq!((m.name.as_str(), m.en.as_str(), m.types.clone()), ("Найти", "Find", vec!["СтрокаТаблицыЗначений".to_owned(), "Неопределено".into()]));
        assert_eq!(m.params.iter().map(|p| (p.name.as_str(), p.optional)).collect::<Vec<_>>(), [("Значение", false), ("Колонки", true)]);
        assert_eq!((m.params[1].types[0].as_str(), m.params[1].about.as_str(), m.about.as_str()), ("Строка", "Список имен.", "Ищет значение."));
        assert!(m.server && !m.client);
        assert_eq!(names("СправочникСсылка.<Имя справочника> (CatalogRef.<Catalog name>)"), ("СправочникСсылка".into(), "CatalogRef".into()));
    }

    /// Справка настоящей платформы: cargo test real_help -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_help() {
        let exe = crate::onec::platform(None).unwrap();
        let dir = std::env::temp_dir().join(format!("ai1c-help-{}", std::process::id()));
        let t = std::time::Instant::now();
        let h = load(&exe, &dir).unwrap();
        println!("{} типов, {} глобальных, {:.1?}", h.kinds.len(), h.globals.len(), t.elapsed());
        *HELP.lock().unwrap() = None;
        let t = std::time::Instant::now();
        load(&exe, &dir).unwrap();
        println!("из файла {:.1?}, {} КБ", t.elapsed(), std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.metadata().unwrap().len()).sum::<u64>() / 1024);
        for n in ["ТаблицаЗначений", "СправочникСсылка.Валюты", "Запрос", "Структура", "СправочникиМенеджер", "ДокументОбъект", "РегистрНакопленияНаборЗаписей", "ВидДвиженияНакопления", "РезультатЗапроса", "HTTPСоединение"] {
            let k = h.kind(n).unwrap_or_else(|| panic!("{n}"));
            println!("{n}: {} | обход {:?} | конструкторов {} | {}", k.name, k.items, k.ctors.len(), k.members.iter().map(|m| format!("{}{}:{}", m.name, if m.method { "()" } else { "" }, m.types.join("/"))).collect::<Vec<_>>().join(", "));
        }
        for n in ["Сообщить", "ТекущаяДата", "Справочники", "СтрНайти", "Окр", "Метаданные"] {
            println!("{:?}", h.global(n).map(|g| (&g.name, &g.types, &g.calls, g.params.len(), g.server, g.client)));
        }
        println!("{:?}", h.kinds.iter().filter(|k| k.name.contains("ТабличнаяЧасть") || k.name.contains("Движени")).map(|k| (&k.name, &k.items)).collect::<Vec<_>>());
        println!("{:?}", h.search("Найти/Список", 5).iter().map(|x| format!("{}.{}", x.0, x.1.name)).collect::<Vec<_>>());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
