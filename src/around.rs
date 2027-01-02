//! Для чего пишут код: внешняя обработка или отчёт, объект конфигурации, их формы.
//!
//! Внешний файл 1С раскладывает на описание, формы и модули в своей пустой базе. Объектов
//! конфигурации там нет, поэтому ссылочные типы 1С подменяет строкой. Настоящие типы берём
//! из самого файла: там лежат их номера, а чьи это номера, видно по выгрузке конфигурации.
use crate::meta::{self, Attr, Object};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

/// Внешняя обработка или отчёт, которые помощник прочитал.
pub struct Outer {
    pub object: Arc<Object>,
    /// Рядом с описанием: Forms, Ext.
    pub dir: PathBuf,
    /// Настоящие типы реквизитов форм: имя формы и текст из файла.
    raw: PathBuf,
    ids: Arc<HashMap<String, Vec<String>>>,
}

/// Реквизит формы.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub attr: Attr,
    /// Реквизит с данными объекта: вид, имя и чем они бывают в языке («Объект», «МенеджерЗаписи»).
    pub of: Option<(String, String, &'static str)>,
    pub columns: Vec<Attr>,
}

#[derive(Clone, Debug, Default)]
pub struct Form {
    pub name: String,
    pub fields: Vec<Field>,
    /// Колонки, которые форма добавила к таблице объекта: «Объект.Товары».
    pub extra: Vec<(String, Vec<Attr>)>,
    /// Элементы: имя, тип, путь к данным.
    pub items: Vec<(String, &'static str, String)>,
    /// Имена методов модуля строчными буквами.
    pub methods: HashSet<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Source {
    file: PathBuf,
    size: u64,
    /// Время изменения файла, секунды.
    when: u64,
    /// Файл лежит на этом сервере, здесь его копия.
    #[serde(default)]
    server: String,
}

impl Source {
    /// Как назвать файл человеку.
    fn label(&self) -> String {
        if self.server.is_empty() { self.file.display().to_string() } else { format!("{}: {}", self.server, self.file.display()) }
    }
}

/// Копия файла с сервера в папке обработки.
const COPY: &str = "copy.bin";

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn folder() -> PathBuf {
    crate::config::Config::path().with_file_name("objects")
}

fn seen(file: &Path) -> Option<Source> {
    let m = file.metadata().ok()?;
    let when = m.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs();
    Some(Source { file: file.to_owned(), size: m.len(), when, server: String::new() })
}

fn source(dir: &Path) -> Option<Source> {
    serde_json::from_slice(&std::fs::read(dir.join("source.json")).ok()?).ok()
}

/// Имя папки приходит со страницы: только своя папка, без пути.
fn place(at: &Path, id: &str) -> Option<PathBuf> {
    (!id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\', ':'])).then(|| at.join(id)).filter(|d| d.is_dir())
}

/// Прочитать .epf или .erf. Возвращает имя, под которым он сохранён.
pub fn add(at: &Path, exe: &Path, work: &Path, file: &Path) -> Result<String, String> {
    let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !matches!(ext.as_str(), "epf" | "erf") {
        return Err("Подходят файлы .epf и .erf".into());
    }
    let was = seen(file).ok_or_else(|| format!("Файл не найден: {}", file.display()))?;
    let bytes = std::fs::read(file).map_err(|e| format!("Файл не прочитан: {e}"))?;
    keep(at, was, &bytes, |tmp| {
        // Файл может быть открыт в конфигураторе, поэтому 1С читает копию.
        let copy = tmp.join(format!("copy.{ext}"));
        std::fs::write(&copy, &bytes).map_err(|e| e.to_string())?;
        crate::onec::dump(exe, work, &copy, &tmp.join("obj.xml"))?;
        std::fs::remove_file(&copy).map_err(|e| e.to_string())
    })
}

/// То же для файла с сервера: описание уже разложила платформа там.
pub fn add_far(at: &Path, server: &str, path: &str, v: &Value) -> Result<String, String> {
    use base64::Engine;
    let bad = "Сервер прислал файл не целиком. Повторите";
    let bytes = base64::engine::general_purpose::STANDARD.decode(v["data"].as_str().ok_or(bad)?).map_err(|_| bad)?;
    let files = v["files"].as_object().ok_or(bad)?;
    let was = Source { file: path.into(), size: v["size"].as_u64().ok_or(bad)?, when: v["when"].as_u64().ok_or(bad)?, server: server.to_owned() };
    keep(at, was, &bytes, |tmp| {
        std::fs::write(tmp.join(COPY), &bytes).map_err(|e| e.to_string())?;
        for (rel, text) in files {
            // Имена с чужого компьютера: из своей папки не выходим.
            if rel.is_empty() || rel.split('/').any(|p| p.is_empty() || p.starts_with('.') || p.contains(['\\', ':'])) || !(rel.ends_with(".xml") || rel.ends_with(".bsl")) {
                continue;
            }
            let to = tmp.join(rel);
            std::fs::create_dir_all(to.parent().unwrap()).and_then(|()| std::fs::write(&to, text.as_str().unwrap_or(""))).map_err(|e| e.to_string())?;
        }
        Ok(())
    })
}

/// Файл на сервере, из которого прочитана обработка: сервер, путь, размер и время.
pub fn far(at: &Path, id: &str) -> Option<(String, String, u64, u64)> {
    let s = source(&place(at, id)?).filter(|s| !s.server.is_empty())?;
    Some((s.server, s.file.to_string_lossy().into_owned(), s.size, s.when))
}

/// Прочитать обработку, которую выбрали на сервере.
pub fn read_far(at: &Path, s: &crate::far::Server, path: &str) -> Result<String, String> {
    let v = s.desk(json!({"op": "file.read", "path": path}), std::time::Duration::from_secs(300))?;
    add_far(at, &s.computer, path, &v)
}

/// Файл на сервере могли сохранить заново: тогда перечитать его. Без связи остаётся прежний состав.
pub fn renew_far(at: &Path, id: &str) -> Result<bool, String> {
    let Some((pc, path, size, when)) = far(at, id) else { return Ok(false) };
    let fresh = crate::far::Server::named(&pc).and_then(|s| Some((s.desk(json!({"op": "file.look", "path": path}), std::time::Duration::from_secs(10)).ok()?, s)));
    match fresh {
        Some((v, s)) if v["calm"] == true && (v["size"] != size || v["when"] != when) => read_far(at, &s, &path).map(|_| true),
        _ => Ok(false),
    }
}

fn keep(at: &Path, was: Source, bytes: &[u8], fill: impl FnOnce(&Path) -> Result<(), String>) -> Result<String, String> {
    let file = &was.file;
    let hash = was.label().to_lowercase().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let id = format!("{}-{:08x}", file.file_stem().unwrap_or_default().to_string_lossy().trim_start_matches('.'), hash as u32);
    let (to, tmp) = (at.join(&id), at.join(format!(".{id}-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&tmp);
    let run = || -> Result<(), String> {
        let say = |e: std::io::Error| e.to_string();
        std::fs::create_dir_all(tmp.join("raw")).map_err(say)?;
        fill(&tmp)?;
        for (name, text) in texts(bytes) {
            if text.contains("\"Pattern\"") {
                std::fs::write(tmp.join("raw").join(name.replace(['/', '\\', ':'], "_")), text).map_err(say)?;
            }
        }
        if !tmp.join("obj.xml").is_file() {
            return Err("1С не прочитала этот файл".into());
        }
        std::fs::write(tmp.join("source.json"), serde_json::to_vec(&was).unwrap()).map_err(say)?;
        // Прежнее описание заменяем только после удачного чтения.
        if to.exists() {
            std::fs::remove_dir_all(&to).map_err(say)?;
        }
        std::fs::rename(&tmp, &to).map_err(say)
    };
    let r = run();
    let _ = std::fs::remove_dir_all(&tmp);
    forget();
    r.map(|_| id)
}

/// Что за объект выбран: для подписи и списка форм в редакторе.
pub fn about(at: &Path, title: &str, id: &str, root: Option<&Path>) -> Value {
    let outer = get(at, id, root);
    // Папку с прочитанной обработкой могли удалить.
    if outer.is_none() && !id.is_empty() {
        return json!({"found": false});
    }
    let s = crate::types::Scope::new("", crate::help::none(), root, title).within(outer);
    let Some(o) = s.subject() else { return json!({"found": false}) };
    let all = || o.dims.iter().chain(&o.res).chain(&o.attrs).chain(o.sections.iter().flat_map(|s| &s.attrs));
    json!({"found": true, "kind": o.kind, "name": o.name, "forms": o.forms, "attrs": o.dims.len() + o.res.len() + o.attrs.len(), "sections": o.sections.iter().map(|s| &s.name).collect::<Vec<_>>(),
        "unknown": all().filter(|a| a.types.is_empty()).count(), "live": meta::live(&o.kind, &o.name).is_some(), "file": place(at, id).and_then(|d| source(&d)).map(|s| s.label())})
}

impl Outer {
    /// Сам файл .epf или .erf, из которого прочитано описание.
    pub fn file(&self) -> Option<PathBuf> {
        // Описание лежит в папке обработки рядом с source.json или на уровень глубже.
        self.dir.ancestors().take(3).find_map(at_hand)
    }

    /// Сервер, на котором лежит файл, и путь там.
    pub fn far(&self) -> Option<(String, String)> {
        self.dir.ancestors().take(3).find_map(source).filter(|s| !s.server.is_empty()).map(|s| (s.server, s.file.to_string_lossy().into_owned()))
    }
}

/// Где взять сам файл: для серверного это копия.
fn at_hand(dir: &Path) -> Option<PathBuf> {
    let s = source(dir)?;
    Some(if s.server.is_empty() { s.file } else { dir.join(COPY) })
}

/// Файл, из которого обработку прочитали.
pub fn file(at: &Path, id: &str) -> Option<PathBuf> {
    at_hand(&place(at, id)?)
}

/// Файл изменился после чтения: вернуть его путь.
pub fn stale(at: &Path, id: &str) -> Option<PathBuf> {
    let s = source(&place(at, id)?).filter(|s| s.server.is_empty())?;
    let now = seen(&s.file)?;
    // Только что изменённый файл 1С может ещё дописывать.
    let calm = s.file.metadata().and_then(|m| m.modified()).ok()?.elapsed().map_or(true, |e| e.as_millis() > 1000);
    (calm && (now.size, now.when) != (s.size, s.when)).then_some(s.file)
}

pub fn remove(at: &Path, id: &str) -> Result<(), String> {
    let r = std::fs::remove_dir_all(place(at, id).ok_or("Такой обработки в списке нет")?).map_err(|e| e.to_string());
    forget();
    r
}

/// Прочитанные обработки, последние сверху.
pub fn list(at: &Path) -> Vec<Value> {
    let mut all: Vec<(SystemTime, Value)> = std::fs::read_dir(at)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            let s = source(&place(at, &id)?)?;
            let o = get(at, &id, None)?;
            Some((e.path().join("source.json").metadata().ok()?.modified().ok()?, json!({"id": id, "name": o.object.name, "kind": o.object.kind, "file": s.label()})))
        })
        .collect();
    all.sort_by_key(|x| std::cmp::Reverse(x.0));
    all.into_iter().map(|x| x.1).collect()
}

type Known = HashMap<(PathBuf, Option<PathBuf>), Arc<Outer>>;
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

pub fn forget() {
    *lock(&KNOWN) = None;
}

/// Состав прочитанной обработки. `root`: выгрузка конфигурации, по ней узнаются ссылочные типы.
pub fn get(at: &Path, id: &str, root: Option<&Path>) -> Option<Arc<Outer>> {
    let dir = place(at, id)?;
    let key = (dir.clone(), root.map(Path::to_owned));
    if let Some(o) = lock(&KNOWN).get_or_insert_default().get(&key) {
        return Some(o.clone());
    }
    let xml = std::fs::read_to_string(dir.join("obj.xml")).ok()?;
    let kind = if xml.contains("<ExternalReport ") { "ВнешнийОтчет" } else { "ВнешняяОбработка" };
    let name = xml.split_once("<Name>")?.1.split_once("</Name>")?.0.to_owned();
    let mut object = meta::parse(root.unwrap_or(Path::new("")), kind, &name, &xml);
    let raw = dir.join("raw");
    let text: String = std::fs::read_dir(&raw).into_iter().flatten().flatten().filter(|e| !e.file_name().to_string_lossy().ends_with(".0")).filter_map(|e| std::fs::read_to_string(e.path()).ok()).collect();
    let forms: String = std::fs::read_dir(&raw).into_iter().flatten().flatten().filter_map(|e| std::fs::read_to_string(e.path()).ok()).collect();
    let ids = root.map(|r| names(r, &forms)).unwrap_or_default();
    // Реквизиты в описании и в файле помечены одним и тем же номером.
    static UID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<Attribute uuid="([^"]+)">\s*(?:<InternalInfo/?>\s*)?<Properties>\s*<Name>([^<]*)</Name>"#).unwrap());
    let mut order = UID.captures_iter(&xml).map(|c| (c[1].to_owned(), c[2].to_owned())).collect::<std::collections::VecDeque<_>>();
    let mut fix = |a: &mut Attr| {
        if let Some(i) = order.iter().position(|x| x.1 == a.name)
            && let Some((uid, _)) = order.remove(i)
            && let Some(p) = text.find(&uid)
            && let Some(q) = text[p..].find("{\"Pattern\"")
        {
            real(a, &text[p + q..], &ids);
        }
    };
    // В описании табличные части могут стоять и до, и после реквизитов: одноимённые различаем по порядку частей.
    let sections_first = xml.find("<TabularSection ").zip(xml.find("<Attribute ")).is_some_and(|(t, a)| t < a);
    if !sections_first {
        object.attrs.iter_mut().for_each(&mut fix);
    }
    object.sections.iter_mut().flat_map(|s| &mut s.attrs).for_each(&mut fix);
    if sections_first {
        object.attrs.iter_mut().for_each(&mut fix);
    }
    let o = Arc::new(Outer { object: Arc::new(object), dir: dir.join("obj"), raw, ids });
    lock(&KNOWN).get_or_insert_default().insert(key, o.clone());
    Some(o)
}

// ---------- настоящие типы ----------
/// Виды типа из записи `{"Pattern",{"S",10,1},{"#",номер}}`.
fn pattern(text: &str) -> Vec<(char, String)> {
    let Some(rest) = text.strip_prefix("{\"Pattern\"") else { return vec![] };
    let (mut out, mut depth) = (vec![], 1);
    for (i, c) in rest.char_indices() {
        match c {
            '{' => {
                depth += 1;
                let mut p = rest[i + 1..].splitn(3, ['"']);
                if let (Some(""), Some(k), Some(tail)) = (p.next(), p.next(), p.next())
                    && let Some(k) = k.chars().next()
                {
                    out.push((k, tail.trim_start_matches(',').split(['}', ',']).next().unwrap_or("").trim().to_lowercase()));
                }
            }
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
    out
}

/// Поправить тип, если 1С подменила ссылку строкой.
fn real(a: &mut Attr, text: &str, ids: &HashMap<String, Vec<String>>) {
    let list = pattern(text);
    if !list.iter().any(|x| x.0 == '#') {
        return;
    }
    let (mut types, mut lost) = (vec![], false);
    for (k, id) in list {
        let found = match k {
            'S' => vec!["Строка".to_owned()],
            'N' => vec!["Число".to_owned()],
            'B' => vec!["Булево".to_owned()],
            'D' => vec!["Дата".to_owned()],
            _ => ids.get(&id).cloned().unwrap_or_default(),
        };
        lost |= found.is_empty();
        types.extend(found.into_iter().filter(|t| !types.contains(t)).collect::<Vec<_>>());
    }
    if lost {
        // Типы платформы 1С называет сама. Простой тип на месте незнакомого номера это подмена, его не берём.
        types.extend(a.types.iter().filter(|t| !matches!(t.as_str(), "Строка" | "Число" | "Булево" | "Дата") && !types.contains(t)).cloned().collect::<Vec<_>>());
    }
    a.types = types;
}

/// Чьи это номера типов: ищем в описаниях объектов выгрузки.
fn names(root: &Path, text: &str) -> Arc<HashMap<String, Vec<String>>> {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r##"\{"#",([0-9a-f-]{36})\}"##).unwrap());
    static MADE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<xr:GeneratedType name="([^"]+)"[^>]*>\s*<xr:TypeId>([0-9a-f-]{36})</xr:TypeId>"#).unwrap());
    let mut need: HashSet<String> = ID.captures_iter(text).map(|c| c[1].to_owned()).collect();
    let mut out = HashMap::new();
    for dir in meta::folders().chain(["DefinedTypes"]) {
        for e in std::fs::read_dir(root.join(dir)).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "xml")) {
            if need.is_empty() {
                return Arc::new(out);
            }
            // Номера стоят в начале описания, целиком большие файлы не читаем.
            let mut head = vec![];
            use std::io::Read;
            if std::fs::File::open(e.path()).and_then(|f| f.take(6000).read_to_end(&mut head)).is_err() {
                continue;
            }
            for c in MADE.captures_iter(&String::from_utf8_lossy(&head)) {
                if need.remove(&c[2]) {
                    out.insert(c[2].to_owned(), meta::type_name(root, &c[1], 0));
                }
            }
        }
    }
    Arc::new(out)
}

/// Тексты внутри файла обработки. Это папка 1С: блоки с заголовком, большинство сжато, папки бывают вложены.
fn texts(b: &[u8]) -> Vec<(String, String)> {
    const NONE: usize = 0x7fff_ffff;
    fn block(b: &[u8], mut at: usize) -> Option<Vec<u8>> {
        let (mut out, mut size, mut steps) = (vec![], None, 0);
        while at != NONE {
            let h = b.get(at..at + 31)?;
            let hex = |i: usize| usize::from_str_radix(std::str::from_utf8(h.get(i..i + 8)?).ok()?, 16).ok();
            let (whole, page, next) = (hex(2)?, hex(11)?, hex(20)?);
            size.get_or_insert(whole);
            out.extend_from_slice(b.get(at + 31..(at + 31 + page).min(b.len()))?);
            (at, steps) = (next, steps + 1);
            if steps > 100_000 || out.len() > 200_000_000 {
                return None;
            }
        }
        out.truncate(size?);
        Some(out)
    }
    fn walk(b: &[u8], depth: u8, out: &mut Vec<(String, String)>) {
        let Some(list) = block(b, 16) else { return };
        for x in list.chunks_exact(12) {
            let n = |i: usize| u32::from_le_bytes(x[i..i + 4].try_into().unwrap()) as usize;
            let (Some(head), Some(data)) = (block(b, n(0)).filter(|h| h.len() > 20), block(b, n(4))) else { continue };
            let name: Vec<u16> = head[20..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            let mut plain = vec![];
            use std::io::Read;
            let data = if flate2::read::DeflateDecoder::new(&data[..]).take(200_000_000).read_to_end(&mut plain).is_ok() { plain } else { data };
            if data.starts_with(&[0xff, 0xff, 0xff, 0x7f]) {
                if depth < 3 {
                    walk(&data, depth + 1, out);
                }
            } else if let Ok(t) = String::from_utf8(data) {
                out.push((String::from_utf16_lossy(&name), t));
            }
        }
    }
    let mut out = vec![];
    if b.starts_with(&[0xff, 0xff, 0xff, 0x7f]) {
        walk(b, 0, &mut out);
    }
    out
}

// ---------- формы ----------
/// Форма объекта. `dir`: папка объекта с Forms. Разобранное помним, пока файл не изменится.
pub fn form(dir: &Path, name: &str, root: Option<&Path>, outer: Option<&Outer>) -> Option<Arc<Form>> {
    type Seen = HashMap<(PathBuf, Option<PathBuf>), (SystemTime, SystemTime, Arc<Form>)>;
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    let file = dir.join("Forms").join(name).join("Ext/Form.xml");
    let module = file.with_file_name("Form").join("Module.bsl");
    let time = |p: &Path| p.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
    let (when, code) = (time(&file), time(&module));
    let key = (file.clone(), root.map(Path::to_owned));
    if let Some((a, b, f)) = lock(&SEEN).get_or_insert_default().get(&key)
        && (*a, *b) == (when, code)
    {
        return Some(f.clone());
    }
    let xml = std::fs::read_to_string(&file).ok()?;
    // Номер формы называет файл с её настоящими типами.
    let raw = outer.and_then(|o| {
        let about = std::fs::read_to_string(dir.join("Forms").join(format!("{name}.xml"))).ok()?;
        let id = about.split_once("<Form uuid=\"")?.1.split_once('"')?.0.to_owned();
        Some((std::fs::read_to_string(o.raw.join(format!("{id}.0"))).ok()?, o.ids.clone()))
    });
    let mut f = parse(root.unwrap_or(Path::new("")), name, &xml, raw.as_ref().map(|r| (r.0.as_str(), &*r.1)));
    f.methods = crate::project::read(&module).map(|t| meta::exports(&t, true).into_iter().map(|e| e.name.to_lowercase()).collect()).unwrap_or_default();
    let f = Arc::new(f);
    let mut seen = lock(&SEEN);
    let seen = seen.get_or_insert_default();
    if seen.len() > 60 {
        seen.clear();
    }
    seen.insert(key, (when, code, f.clone()));
    Some(f)
}

/// Тип реквизита формы: у данных формы свои типы, не такие, как на сервере.
fn form_type(root: &Path, t: &str) -> (Vec<String>, Option<(String, String, &'static str)>) {
    let bare = t.split_once(':').map_or(t, |x| x.1).trim();
    let one = |s: &str| (vec![s.to_owned()], None);
    match bare {
        "ValueTable" => return one("ДанныеФормыКоллекция"),
        "ValueTree" => return one("ДанныеФормыДерево"),
        "ValueListType" => return one("СписокЗначений"),
        "DynamicList" => return one("ДинамическийСписок"),
        "SpreadsheetDocument" => return one("ТабличныйДокумент"),
        "TextDocument" => return one("ТекстовыйДокумент"),
        "FormattedDocument" => return one("ФорматированныйДокумент"),
        "FormattedString" => return one("ФорматированнаяСтрока"),
        "Color" => return one("Цвет"),
        "Font" => return one("Шрифт"),
        "Picture" => return one("Картинка"),
        "StandardPeriod" => return one("СтандартныйПериод"),
        "StandardBeginningDate" => return one("СтандартнаяДатаНачала"),
        "SettingsComposer" => return one("КомпоновщикНастроекКомпоновкиДанных"),
        "ConstantsSet" => return one("ДанныеФормыСтруктура"),
        _ => {}
    }
    if let Some((head, name)) = bare.split_once('.') {
        for (tail, ru, ty) in [("Object", "Объект", "ДанныеФормыСтруктура"), ("RecordManager", "МенеджерЗаписи", "ДанныеФормыСтруктура"), ("RecordSet", "НаборЗаписей", "ДанныеФормыСтруктураСКоллекцией")] {
            if let Some(kind) = head.strip_suffix(tail).and_then(meta::kind_en) {
                return (vec![ty.into()], Some((kind.into(), name.into(), ru)));
            }
        }
    }
    (meta::type_name(root, t, 0), None)
}

fn item_type(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "Table" => "ТаблицаФормы",
        "Button" => "КнопкаФормы",
        "UsualGroup" | "Pages" | "Page" | "ColumnGroup" | "CommandBar" | "AutoCommandBar" | "ButtonGroup" | "Popup" => "ГруппаФормы",
        t if t.ends_with("Field") => "ПолеФормы",
        t if t.ends_with("Decoration") => "ДекорацияФормы",
        _ => return None,
    })
}

fn parse(root: &Path, name: &str, xml: &str, raw: Option<(&str, &HashMap<String, Vec<String>>)>) -> Form {
    static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<Attribute name="([^"]+)"|<Column name="([^"]+)"|(</Attribute>|</AdditionalColumns>)|<AdditionalColumns table="([^"]+)"|<v8:Type(?:Set)?>([^<]*)</v8:Type(?:Set)?>|<v8:content>([^<]*)</v8:content>|(<Settings\b[^>]*[^/]>)"#).unwrap());
    static ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<(\w+) name="([^"]+)" id="-?\d+"[^>]*>|<DataPath>([^<]*)</DataPath>"#).unwrap());
    let mut f = Form { name: name.into(), ..Default::default() };
    let from = xml.find("<Attributes>").unwrap_or(xml.len());
    let to = xml[from..].rfind("</Attributes>").map_or(xml.len(), |i| from + i);
    // Куда пишем тип: в реквизит, в его колонку или в добавленную колонку таблицы объекта.
    let (mut column, mut table, mut at) = (false, None::<usize>, from);
    while let Some(c) = PART.captures_at(&xml[..to], at) {
        at = c.get(0).unwrap().end();
        let new = |n: &str| Attr { name: n.to_owned(), ..Default::default() };
        if let Some(n) = c.get(1) {
            (column, table) = (false, None);
            f.fields.push(Field { attr: new(n.as_str()), ..Default::default() });
        } else if let Some(n) = c.get(2) {
            column = true;
            match table {
                Some(i) => f.extra[i].1.push(new(n.as_str())),
                None => {
                    if let Some(x) = f.fields.last_mut() {
                        x.columns.push(new(n.as_str()));
                    }
                }
            }
        } else if c.get(3).is_some() {
            (column, table) = (false, None);
        } else if let Some(t) = c.get(4) {
            f.extra.push((t.as_str().to_owned(), vec![]));
            (column, table) = (false, Some(f.extra.len() - 1));
        } else if c.get(7).is_some() {
            // Настройки списка описывают его элементы, а не сам реквизит.
            at = xml[at..to].find("</Settings>").map_or(to, |i| at + i);
        } else {
            let place = match (table, column) {
                (Some(i), true) => f.extra[i].1.last_mut(),
                (None, true) => f.fields.last_mut().and_then(|x| x.columns.last_mut()),
                (None, false) => f.fields.last_mut().map(|x| &mut x.attr),
                _ => None,
            };
            let Some(a) = place else { continue };
            if let Some(t) = c.get(5) {
                let (types, of) = form_type(root, t.as_str());
                a.types.extend(types.into_iter().filter(|t| !a.types.contains(t)).collect::<Vec<_>>());
                if of.is_some() && !column && let Some(x) = f.fields.last_mut() {
                    x.of = of;
                }
            } else if let Some(t) = c.get(6)
                && a.title.is_empty()
            {
                a.title = t.as_str().to_owned();
            }
        }
    }
    if let Some((text, ids)) = raw {
        // За именем реквизита идут заголовок и тип, у элементов формы на этом месте другое.
        let find = |name: &str, from: usize| {
            let mark = format!("\"{name}\",");
            let mut p = from;
            while let Some(i) = text[p..].find(&mark) {
                p += i + mark.len();
                static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^\s*\{\d+,\s*\d+(?:,\s*\{"[^"]*",\s*"(?:[^"]|"")*"\})*\s*\},\s*"#).unwrap());
                if let Some(m) = TITLE.find(&text[p..])
                    && text[p + m.end()..].starts_with("{\"Pattern\"")
                {
                    return Some(p + m.end());
                }
            }
            None
        };
        for x in &mut f.fields {
            let Some(p) = find(&x.attr.name, 0) else { continue };
            if x.of.is_none() {
                let made = |a: &Attr| a.types.iter().any(|t| t.starts_with("ДанныеФормы"));
                if !made(&x.attr) {
                    real(&mut x.attr, &text[p..], ids);
                    // Объект конфигурации в реквизите формы: его данные, а не сам объект.
                    if let [t] = &x.attr.types[..]
                        && let Some((head, name)) = t.split_once('.')
                        && let Some(kind) = head.strip_suffix("Объект").and_then(meta::kind_of)
                    {
                        x.of = Some((kind.into(), name.into(), "Объект"));
                        x.attr.types = vec!["ДанныеФормыСтруктура".into()];
                    }
                }
            }
            for c in &mut x.columns {
                if let Some(q) = find(&c.name, p) {
                    real(c, &text[q..], ids);
                }
            }
        }
        for c in f.extra.iter_mut().flat_map(|x| &mut x.1) {
            if let Some(q) = find(&c.name, 0) {
                real(c, &text[q..], ids);
            }
        }
    }
    // Путь к данным стоит у элемента раньше, чем начинаются вложенные.
    let mut open = false;
    for c in ITEM.captures_iter(&xml[..from]) {
        if let Some(t) = c.get(1) {
            open = false;
            if let Some(ty) = item_type(t.as_str()) {
                open = true;
                f.items.push((c[2].to_owned(), ty, String::new()));
            }
        } else if let (true, Some(p), Some(i)) = (open, c.get(3), f.items.last_mut()) {
            i.2 = p.as_str().to_owned();
            open = false;
        }
    }
    f
}

// ---------- сведения для модели ----------
/// Состав объекта, для которого пишется код, коротко и с типами.
pub fn facts(title: &str, id: &str, root: Option<&Path>, limit: usize) -> String {
    let outer = get(&folder(), id, root);
    let s = crate::types::Scope::new("", crate::help::none(), root, title).within(outer);
    let Some(o) = s.subject() else { return String::new() };
    let show = |a: &Attr| if a.types.is_empty() { a.name.clone() } else { format!("{}: {}", a.name, a.types.join("|")) };
    let line = |list: &[Attr]| list.iter().map(show).collect::<Vec<_>>().join(", ");
    let place = title.rsplit_once(": ").map_or("", |x| x.1);
    let mut out = format!("Код пишется для: {} {}{}.\n", o.kind, o.name, if place.is_empty() { String::new() } else { format!(", {}", place.to_lowercase()) });
    for (name, list) in [("Измерения", &o.dims), ("Ресурсы", &o.res), ("Реквизиты", &o.attrs)] {
        if !list.is_empty() {
            out.push_str(&format!("{name}: {}\n", line(list)));
        }
    }
    for x in &o.sections {
        out.push_str(&format!("Табличная часть {}: {}\n", x.name, line(&x.attrs)));
    }
    if let Some(f) = s.form() {
        let own: Vec<String> = f.fields.iter().filter(|x| x.of.is_none()).map(|x| format!("{}{}", show(&x.attr), if x.columns.is_empty() { String::new() } else { format!(" ({})", line(&x.columns)) })).collect();
        if !own.is_empty() {
            out.push_str(&format!("Реквизиты формы {}: {}\n", f.name, own.join(", ")));
        }
        if let Some(x) = f.fields.iter().find(|x| x.of.is_some()) {
            out.push_str(&format!("В модуле формы к реквизитам и табличным частям объекта обращаются через {}.\n", x.attr.name));
        }
    }
    if out.chars().count() > limit {
        out = out.chars().take(limit).collect::<String>() + "…\n";
    }
    out + "\n"
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Прочитанная обработка в папке `at`.
    pub fn sample(at: &Path, root: &Path) -> String {
        let dir = at.join("Пополнение-1");
        let put = |p: &str, t: &str| {
            let p = dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        let item = |u: &str, n: &str, t: &str| format!("<Attribute uuid=\"{u}\">\n<Properties>\n<Name>{n}</Name><Type><v8:Type>{t}</v8:Type></Type></Properties></Attribute>");
        let (склад, товар) = ("11111111-0000-0000-0000-000000000001", "11111111-0000-0000-0000-000000000002");
        std::fs::write(root.join("Catalogs/Склады.xml"), format!("<Catalog uuid=\"0\"><InternalInfo><xr:GeneratedType name=\"CatalogObject.Склады\" category=\"Object\"><xr:TypeId>{товар}</xr:TypeId></xr:GeneratedType>\n<xr:GeneratedType name=\"CatalogRef.Склады\" category=\"Ref\">\n<xr:TypeId>{склад}</xr:TypeId></xr:GeneratedType></InternalInfo><Properties><Name>Склады</Name></Properties></Catalog>")).unwrap();
        put("source.json", r#"{"file":"C:\\нет\\Пополнение.epf","size":1,"when":1}"#);
        put("obj.xml", &format!("<ExternalDataProcessor uuid=\"0\"><Properties><Name>Пополнение</Name></Properties><ChildObjects>{}{}<TabularSection uuid=\"5\"><Properties><Name>Счета</Name></Properties><ChildObjects>{}{}{}</ChildObjects></TabularSection><Form>Форма</Form></ChildObjects></ExternalDataProcessor>",
            item("a1", "ДатаНачала", "xs:dateTime"), item("a2", "Склад", "xs:string"), item("a3", "НомерСчета", "xs:string"), item("a4", "Сумма", "xs:decimal"), item("a5", "Склад", "xs:string")));
        put("raw/obj", &format!("{{1,0,a3}},\"НомерСчета\",{{1}},{{\"Pattern\",{{\"S\",10,1}}}},{{1,0,a5}},\"Склад\",{{1}},{{\"Pattern\",{{\"#\",{склад}}}}},{{1,0,a1}},\"ДатаНачала\",{{1}},{{\"Pattern\",{{\"D\"}}}},{{1,0,a2}},\"Склад\",{{1}},{{\"Pattern\",{{\"#\",{склад}}},{{\"#\",22222222-0000-0000-0000-000000000009}}}}"));
        put("raw/f1.0", &format!("{{\"Отбор\",{{1,0}},{{1,0}}}},{{9,{{2}},0,\"Отбор\",{{1,1,{{\"ru\",\"Отбор по \"\"складу\"\"\"}}}},{{\"Pattern\",{{\"#\",{склад}}}}}}}"));
        put("obj/Ext/ObjectModule.bsl", "Процедура Загрузить(Адрес) Экспорт\nКонецПроцедуры\n");
        put("obj/Forms/Форма.xml", "<Form uuid=\"f1\"><Properties><Name>Форма</Name></Properties></Form>");
        put("obj/Forms/Форма/Ext/Form/Module.bsl", "&НаКлиенте\nПроцедура Заполнить(Команда)\nКонецПроцедуры\n");
        put("obj/Forms/Форма/Ext/Form.xml", "<Form><ChildItems><UsualGroup name=\"Шапка\" id=\"1\"><ChildItems><InputField name=\"Начало\" id=\"2\"><DataPath>Объект.ДатаНачала</DataPath></InputField></ChildItems></UsualGroup>\
            <Table name=\"СчетаТаблица\" id=\"3\"><DataPath>Объект.Счета</DataPath><AutoCommandBar name=\"Панель\" id=\"4\"/><ChildItems><InputField name=\"СчетаСумма\" id=\"5\"><DataPath>Объект.Счета.Сумма</DataPath></InputField></ChildItems></Table></ChildItems>\
            <Attributes><Attribute name=\"Объект\" id=\"1\"><Type><v8:Type>cfg:ExternalDataProcessorObject.Пополнение</v8:Type></Type><MainAttribute>true</MainAttribute><Columns><AdditionalColumns table=\"Объект.Счета\"><Column name=\"Пометка\" id=\"1\"><Type><v8:Type>xs:boolean</v8:Type></Type></Column></AdditionalColumns></Columns></Attribute>\
            <Attribute name=\"Отбор\" id=\"2\"><Title><v8:item><v8:content>Отбор по складу</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type></Type></Attribute>\
            <Attribute name=\"Список\" id=\"3\"><Type><v8:Type>v8:ValueListType</v8:Type></Type><Settings xsi:type=\"v8:TypeDescription\"><v8:Type>xs:decimal</v8:Type></Settings></Attribute>\
            <Attribute name=\"Ответ\" id=\"4\"><Type><v8:Type>v8:ValueTable</v8:Type></Type><Columns><Column name=\"Код\" id=\"1\"><Type><v8:Type>xs:decimal</v8:Type></Type></Column></Columns></Attribute></Attributes></Form>");
        "Пополнение-1".into()
    }

    /// Настоящий файл: прочитать, пересохранить другим и прочитать заново.
    #[test]
    fn keeps_a_file_from_the_server() {
        use base64::Engine;
        let at = std::env::temp_dir().join(format!("ai1c-far-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        let data = base64::engine::general_purpose::STANDARD.encode("файл");
        let v = json!({"size": 8, "when": 5, "data": data, "files": {"obj.xml": "<a/>", "obj/Ext/ObjectModule.bsl": "// код", "../evil.bsl": "нет", "x.exe": "нет"}});
        let id = add_far(&at, "СЕРВЕР", "D:\\Отчёт.epf", &v).unwrap();
        assert_eq!(far(&at, &id), Some(("СЕРВЕР".into(), "D:\\Отчёт.epf".into(), 8, 5)));
        assert_eq!(std::fs::read(file(&at, &id).unwrap()).unwrap(), "файл".as_bytes());
        assert!(at.join(&id).join("obj/Ext/ObjectModule.bsl").is_file() && !at.join(&id).join("x.exe").exists() && !at.join("evil.bsl").exists());
        // Такой же путь на другом сервере: другая обработка.
        assert_ne!(add_far(&at, "ДРУГОЙ", "D:\\Отчёт.epf", &v).unwrap(), id);
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    #[ignore = "нужны 1С, AI1C_OUT=папка, AI1C_FILE=обработка, AI1C_NEXT=она же после изменения"]
    fn real_outer() {
        let env = |k: &str| PathBuf::from(std::env::var(k).unwrap());
        let (out, exe) = (env("AI1C_OUT"), crate::onec::platform(None).unwrap());
        let (file, at) = (out.join("Проба.epf"), out.join("objects"));
        std::fs::copy(env("AI1C_FILE"), &file).unwrap();
        let show = |id: &str| {
            let o = get(&at, id, None).unwrap();
            println!("{:#?}", o.object);
            for f in &o.object.forms {
                println!("{:#?}", form(&o.dir, f, None, Some(&o)));
            }
        };
        let t = std::time::Instant::now();
        let id = add(&at, &exe, &out.join("work"), &file).unwrap();
        println!("прочитано за {:?}", t.elapsed());
        show(&id);
        assert!(stale(&at, &id).is_none());
        std::fs::write(&file, std::fs::read(env("AI1C_NEXT")).unwrap()).unwrap();
        assert!(stale(&at, &id).is_none());
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let again = stale(&at, &id).unwrap();
        let t = std::time::Instant::now();
        assert_eq!(add(&at, &exe, &out.join("work"), &again).unwrap(), id);
        println!("перечитано за {:?}", t.elapsed());
        assert!(stale(&at, &id).is_none());
        show(&id);
    }

    #[test]
    fn reads_outer_object() {
        let _alone = meta::tests::alone();
        let root = meta::tests::sample("outer");
        let at = root.join("objects");
        let id = sample(&at, &root);
        let o = get(&at, &id, Some(&root)).unwrap();
        let t = |a: &[Attr]| a.iter().map(|a| format!("{}={}", a.name, a.types.join("|"))).collect::<Vec<_>>().join(" ");
        assert_eq!((o.object.kind.as_str(), t(&o.object.attrs)), ("ВнешняяОбработка", "ДатаНачала=Дата Склад=СправочникСсылка.Склады".into()));
        assert_eq!((o.object.sections[0].name.as_str(), t(&o.object.sections[0].attrs)), ("Счета", "НомерСчета=Строка Сумма=Число Склад=СправочникСсылка.Склады".into()));
        let f = form(&o.dir, "Форма", Some(&root), Some(&o)).unwrap();
        assert_eq!(f.fields.iter().map(|x| t(std::slice::from_ref(&x.attr))).collect::<Vec<_>>(), ["Объект=ДанныеФормыСтруктура", "Отбор=СправочникСсылка.Склады", "Список=СписокЗначений", "Ответ=ДанныеФормыКоллекция"]);
        assert_eq!((t(&f.fields[3].columns), f.extra[0].0.as_str(), t(&f.extra[0].1), f.fields[1].attr.title.as_str()), ("Код=Число".into(), "Объект.Счета", "Пометка=Булево".into(), "Отбор по складу"));
        assert_eq!(f.items.iter().map(|i| (i.0.as_str(), i.1, i.2.as_str())).collect::<Vec<_>>(), [("Шапка", "ГруппаФормы", ""), ("Начало", "ПолеФормы", "Объект.ДатаНачала"), ("СчетаТаблица", "ТаблицаФормы", "Объект.Счета"), ("Панель", "ГруппаФормы", ""), ("СчетаСумма", "ПолеФормы", "Объект.Счета.Сумма")]);
        // Без выгрузки ссылка остаётся без типа: строкой её называть нельзя.
        assert_eq!(t(&get(&at, &id, None).unwrap().object.attrs), "ДатаНачала=Дата Склад=");
        assert_eq!((list(&at).len(), list(&at)[0]["name"].clone()), (1, json!("Пополнение")));
        assert!(get(&at, "../Пополнение-1", None).is_none() && remove(&at, "..").is_err() && stale(&at, &id).is_none());
        remove(&at, &id).unwrap();
        assert!(list(&at).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}
