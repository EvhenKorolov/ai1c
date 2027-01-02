//! Записать модуль прямо в .epf или .erf.
//!
//! Файл обработки это папка 1С: части с заголовками, большинство сжато. Меняем только часть с модулем,
//! остальные переносим байт в байт, поэтому ссылочные типы, макеты и формы остаются прежними.
use crate::far::Server;
use crate::keep::{copies, place, shelf, store, undo as restore};
use crate::{around, keep, patch};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const NONE: usize = 0x7fff_ffff;
const MARK: [u8; 4] = [0xff, 0xff, 0xff, 0x7f];
const LIMIT: u64 = 200_000_000;
const ODD: &str = "Такой файл помощник записывать не умеет";

#[derive(Clone)]
struct Item {
    /// Время и имя части, как они лежат в файле.
    head: Vec<u8>,
    data: Vec<u8>,
}

struct Folder {
    start: [u8; 16],
    items: Vec<Item>,
}

fn block(b: &[u8], mut at: usize) -> Option<Vec<u8>> {
    let (mut out, mut size, mut steps) = (vec![], None, 0);
    while at != NONE {
        let h = b.get(at..at.checked_add(31)?)?;
        let hex = |i: usize| usize::from_str_radix(std::str::from_utf8(h.get(i..i + 8)?).ok()?, 16).ok();
        let (whole, page, next) = (hex(2)?, hex(11)?, hex(20)?);
        size.get_or_insert(whole);
        out.extend_from_slice(b.get(at + 31..(at + 31 + page).min(b.len()))?);
        (at, steps) = (next, steps + 1);
        if steps > 100_000 || out.len() as u64 > LIMIT {
            return None;
        }
    }
    let size = size?;
    if out.len() < size {
        return None;
    }
    out.truncate(size);
    Some(out)
}

impl Folder {
    fn read(b: &[u8]) -> Option<Self> {
        if !b.starts_with(&MARK) {
            return None;
        }
        let list = block(b, 16)?;
        let mut items = vec![];
        for x in list.chunks_exact(12) {
            let n = |i: usize| u32::from_le_bytes(x[i..i + 4].try_into().unwrap()) as usize;
            // Часть без данных сюда не попадала: потерять её нельзя, лучше отказаться от записи.
            items.push(Item { head: block(b, n(0)).filter(|h| h.len() > 20)?, data: block(b, n(4))? });
        }
        Some(Self { start: b[..16].try_into().ok()?, items })
    }

    fn write(&self) -> Vec<u8> {
        fn put(out: &mut Vec<u8>, data: &[u8], page: usize) -> u32 {
            let (at, page) = (out.len() as u32, page.max(data.len()));
            out.extend(format!("\r\n{:08x} {page:08x} {NONE:08x} \r\n", data.len()).bytes());
            out.extend_from_slice(data);
            out.resize(out.len() + page - data.len(), 0);
            at
        }
        let mut out = self.start.to_vec();
        let list = self.items.len() * 12;
        put(&mut out, &vec![0; list], 512);
        let mut places = vec![];
        for i in &self.items {
            let head = put(&mut out, &i.head, 0);
            let data = put(&mut out, &i.data, 512);
            places.extend([head, data, NONE as u32].into_iter().flat_map(u32::to_le_bytes));
        }
        out[47..47 + list].copy_from_slice(&places);
        out
    }

    fn find(&mut self, name: &str) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.name().eq_ignore_ascii_case(name))
    }
}

impl Item {
    fn name(&self) -> String {
        let n: Vec<u16> = self.head[20..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        String::from_utf16_lossy(&n)
    }
    fn new(like: &Item, name: &str, data: Vec<u8>) -> Self {
        let mut head = like.head[..20].to_vec();
        head.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
        head.extend([0; 4]);
        Self { head, data }
    }
}

fn unpack(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![];
    flate2::read::DeflateDecoder::new(b).take(LIMIT).read_to_end(&mut out).ok()?;
    Some(out)
}

fn pack(b: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
    e.write_all(b).and_then(|_| e.finish()).expect("сжатие в память")
}

fn plain(b: &[u8]) -> Option<String> {
    Some(std::str::from_utf8(b).ok()?.trim_start_matches('\u{feff}').replace('\r', ""))
}

fn stored(t: &str) -> String {
    format!("\u{feff}{}", t.replace('\r', "").replace('\n', "\r\n"))
}

/// Модуль управляемой формы лежит строкой сразу после её описания: `{4,{…},"модуль",…`.
/// Возвращает место строки вместе с кавычками.
fn quoted(t: &str) -> Option<(usize, usize)> {
    let b = t.as_bytes();
    let (mut depth, mut commas, mut i) = (0, 0, 0);
    while i < b.len() {
        match b[i] {
            b'"' => {
                let from = i;
                i += 1;
                while i < b.len() && (b[i] != b'"' || b.get(i + 1) == Some(&b'"')) {
                    i += if b[i] == b'"' { 2 } else { 1 };
                }
                if depth == 1 && commas == 2 {
                    return (i < b.len()).then_some((from, i + 1));
                }
            }
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b',' if depth == 1 => commas += 1,
            _ => {}
        }
        i += 1;
    }
    None
}

/// Какой модуль: объекта или формы, и номер его части в файле.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Object(String),
    Form(String),
}

impl Part {
    fn id(&self) -> String {
        match self {
            Part::Object(u) | Part::Form(u) => format!("{u}.0"),
        }
    }
}

/// Номер самой обработки. В выгрузке XML его нет: там номер описания, а модуль объекта лежит под другим.
fn whole(bytes: &[u8]) -> Option<String> {
    let mut all = Folder::read(bytes)?;
    let mut text = |name: &str| String::from_utf8(unpack(&all.find(name)?.data)?).ok();
    let root = text("root")?;
    let main = text(root.split(',').nth(1)?.trim())?;
    // Первым в описании идёт имя самого объекта, реквизиты и таблицы ниже.
    let id = main.split("{1,0,").skip(1).find_map(|x| x.split_once("},\"").map(|p| p.0).filter(|u| u.len() == 36))?;
    Some(id.to_owned())
}

/// Дописать часть в список версий файла: `{1,количество,"",номер,"имя",номер…}`.
fn listed(all: &mut Folder, name: &str) -> Option<()> {
    let item = all.find("versions")?;
    let text = String::from_utf8(unpack(&item.data)?).ok()?;
    let (start, rest) = text.split_once("{1,")?;
    let (count, rest) = rest.split_once(',')?;
    let body = rest.trim_end().strip_suffix('}')?;
    item.data = pack(format!("{start}{{1,{},{body},\"{name}\",{}}}", count.parse::<usize>().ok()? + 1, crate::onec::uuid()).as_bytes());
    Some(())
}

/// Прочитать модуль, а если дан новый текст, вернуть и файл с ним.
fn module(bytes: &[u8], part: &Part, new: Option<&str>) -> Result<(String, Vec<u8>), String> {
    let mut all = Folder::read(bytes).ok_or(ODD)?;
    let Some(item) = all.find(&part.id()) else {
        // У обработки без модуля объекта такой части нет совсем.
        if let (Part::Object(_), Some(like)) = (part, all.items.first().cloned()) {
            let Some(t) = new else { return Ok((String::new(), vec![])) };
            let inner = Folder { start: all.start, items: vec![Item::new(&like, "info", "\u{feff}{3,1,0,\"\",0}".into()), Item::new(&like, "text", stored(t).into())] };
            let mut start = inner.write();
            start[8..12].copy_from_slice(&1u32.to_le_bytes());
            all.items.push(Item::new(&like, &part.id(), pack(&start)));
            listed(&mut all, &part.id());
            return Ok((String::new(), all.write()));
        }
        return Err("В файле нет этого модуля. Сохраните обработку в конфигураторе и выберите её снова".into());
    };
    let data = unpack(&item.data).ok_or(ODD)?;
    let old;
    if data.starts_with(&MARK) {
        let mut inner = Folder::read(&data).ok_or(ODD)?;
        // «text» у модуля объекта, «module» у обычной формы.
        let name = if matches!(part, Part::Object(_)) { "text" } else { "module" };
        let Some(text) = inner.find(name) else {
            return Err("Текст этого модуля закрыт паролем или поставляется без исходного кода".into());
        };
        old = plain(&text.data).ok_or(ODD)?;
        if let Some(t) = new {
            text.data = stored(t).into();
            item.data = pack(&inner.write());
        }
    } else {
        let text = String::from_utf8(data).map_err(|_| ODD)?;
        let (a, b) = quoted(&text).ok_or(ODD)?;
        old = text[a + 1..b - 1].replace("\"\"", "\"").replace('\r', "");
        if let Some(t) = new {
            let t = t.replace('\r', "").replace('\n', "\r\n").replace('"', "\"\"");
            item.data = pack(format!("{}\"{t}\"{}", &text[..a], &text[b..]).as_bytes());
        }
    }
    Ok((old, if new.is_some() { all.write() } else { vec![] }))
}

/// Файл с новым модулем. Проверяем, что остальные части не изменились.
fn replaced(bytes: &[u8], part: &Part, new: &str) -> Result<Vec<u8>, String> {
    let out = module(bytes, part, Some(new))?.1;
    let bad = || "Файл собрался неверно, на диск ничего не записано".to_owned();
    let (was, now) = (Folder::read(bytes).ok_or_else(bad)?, Folder::read(&out).ok_or_else(bad)?);
    let fresh = now.items.len() != was.items.len();
    let same = was.items.iter().filter(|i| !i.name().eq_ignore_ascii_case(&part.id()) && !(fresh && i.name() == "versions")).all(|i| now.items.iter().any(|x| x.head == i.head && x.data == i.data));
    if !same || module(&out, part, None)?.0 != new.replace('\r', "") {
        return Err(bad());
    }
    Ok(out)
}

// ---------- что получится ----------
fn same(a: &str, b: &str) -> bool {
    a.lines().map(str::trim_end).eq(b.lines().map(str::trim_end))
}

/// Вписать методы редактора в модуль: одноимённые заменить, новые поставить после последнего метода.
fn merged(module: &str, code: &str) -> String {
    let (old, new) = (patch::methods(module), patch::methods(code));
    let mut lines: Vec<String> = module.lines().map(str::to_owned).collect();
    let end = old.iter().map(|m| m.to).max().unwrap_or(lines.len());
    let mut more = vec![];
    for x in new.iter().filter(|x| !old.iter().any(|m| m.name.to_lowercase() == x.name.to_lowercase())) {
        more.push(String::new());
        more.extend(patch::lines_of(code, x.from, x.to).lines().map(str::to_owned));
    }
    lines.splice(end..end, more);
    for m in old.iter().rev() {
        let Some(x) = new.iter().find(|x| x.name.to_lowercase() == m.name.to_lowercase()) else { continue };
        let body = patch::lines_of(code, x.from, x.to);
        let head = |l: &str| ["//", "&"].iter().any(|p| l.trim_start().starts_with(p));
        // Описание и директива остаются, если в редакторе их нет.
        let kept = if body.lines().next().is_some_and(head) { 0 } else { lines[m.from..m.to].iter().take_while(|l| head(l)).count() };
        lines.splice(m.from + kept..m.to, body.lines().map(str::to_owned));
    }
    lines.join("\n").trim_start_matches('\n').to_owned() + "\n"
}

fn old_agent(pc: &str) -> String {
    format!("Агент на сервере {pc} старой версии: записывать файлы он не умеет. Закройте его и запустите там ai1c-agent.exe из этой версии помощника")
}

struct Plan {
    file: PathBuf,
    part: Part,
    title: String,
    bytes: Vec<u8>,
    old: String,
    /// Сюда 1С выгружает этот же модуль.
    seen: PathBuf,
    /// Файл лежит на сервере: сервер, путь к модулю в разобранном описании и сколько там прежних копий.
    far: Option<(Server, String, usize)>,
}

impl Plan {
    fn name(&self) -> String {
        self.file.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
    fn label(&self) -> String {
        match &self.far {
            Some((s, _, _)) => format!("{}: {}", s.computer, self.file.display()),
            None => self.file.display().to_string(),
        }
    }
}

/// Модуль, к которому относится код: по названию контекста, а если оно общее, по самому коду.
fn plan(s: &crate::types::Scope) -> Result<Plan, String> {
    let outer = s.outer.clone().ok_or("Выберите внешнюю обработку или отчёт кнопкой «Контекст»: без этого неизвестно, в какой файл писать")?;
    let file = outer.file().ok_or("Файл этой обработки неизвестен. Выберите его заново кнопкой «Контекст»")?;
    let bytes = std::fs::read(&file).map_err(|e| format!("Файл {} не прочитан: {e}", file.display()))?;
    let uuid = |p: PathBuf| Some(std::fs::read_to_string(p).ok()?.split_once("<Form uuid=\"")?.1.split_once('"')?.0.to_owned());
    let lost = "Состав обработки не прочитан. Выберите файл заново кнопкой «Контекст»";
    let form = match s.part() {
        crate::types::Part::Form => Some(s.form().map(|f| f.name.clone()).ok_or("Непонятно, чей это модуль. Уточните кнопкой «Контекст»: модуль объекта или форма")?),
        _ => None,
    };
    let (part, title, seen) = match form {
        Some(f) => (Part::Form(uuid(outer.dir.join("Forms").join(format!("{f}.xml"))).ok_or(lost)?), format!("Форма {f}"), outer.dir.join("Forms").join(&f).join("Ext/Form/Module.bsl")),
        None => (Part::Object(whole(&bytes).ok_or(ODD)?), "Модуль объекта".to_owned(), outer.dir.join("Ext/ObjectModule.bsl")),
    };
    let old = module(&bytes, &part, None)?.0;
    let Some((pc, path)) = outer.far() else { return Ok(Plan { file, part, title, bytes, old, seen, far: None }) };
    let s = Server::named(&pc).ok_or_else(|| format!("Файл лежит на сервере {pc}, а связи с ним нет. Подключитесь к нему снова и запустите там агент"))?;
    let v = s.desk(json!({"op": "file.look", "path": path}), Duration::from_secs(20))?;
    let n = v["copies"].as_u64().ok_or_else(|| old_agent(&pc))? as usize;
    let rel = seen.strip_prefix(outer.dir.parent().unwrap_or(Path::new(""))).map_err(|_| lost)?.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
    Ok(Plan { file: path.into(), part, title, bytes, old, seen, far: Some((s, rel, n)) })
}

/// Что изменится в файле: человек решает до записи.
pub fn look(s: &crate::types::Scope) -> Result<Value, String> {
    let p = plan(s)?;
    let code = s.text.replace('\r', "");
    if code.trim().is_empty() {
        return Err("В редакторе пусто, записывать нечего".into());
    }
    let (old, new) = (patch::methods(&p.old), patch::methods(&code));
    let has = |l: &[patch::Method], n: &str| l.iter().any(|m| m.name.to_lowercase() == n.to_lowercase());
    let lost: Vec<&str> = old.iter().filter(|m| !has(&new, &m.name)).map(|m| m.name.as_str()).collect();
    let added: Vec<&str> = new.iter().filter(|m| !has(&old, &m.name)).map(|m| m.name.as_str()).collect();
    let body = |t: &str, m: &patch::Method| patch::lines_of(t, m.from, m.to);
    let changed: Vec<&str> = new.iter().filter(|m| old.iter().any(|o| o.name.to_lowercase() == m.name.to_lowercase() && !same(&body(&p.old, o), &body(&code, m)))).map(|m| m.name.as_str()).collect();
    // Строки вне методов при замене одних методов в файл не попадут.
    let inside: HashSet<usize> = new.iter().flat_map(|m| m.from..m.to).collect();
    let loose = code.lines().enumerate().filter(|(i, l)| !inside.contains(i) && !l.trim().is_empty() && !["//", "#"].iter().any(|p| l.trim_start().starts_with(p))).count();
    Ok(json!({
        "file": p.label(), "name": p.name(), "part": p.title,
        "was": p.old.lines().count(), "now": code.lines().count(), "methods": new.len(),
        "lost": lost, "added": added, "changed": changed, "loose": loose,
        "same": same(&p.old, &code), "copies": match &p.far { Some((_, _, n)) => *n, None => copies(&shelves(), &p.file).len() },
    }))
}

/// Модуль из файла, как он сохранён сейчас.
pub fn text(s: &crate::types::Scope) -> Result<Value, String> {
    let p = plan(s)?;
    Ok(json!({"text": p.old, "part": p.title}))
}

// ---------- запись ----------
fn shelves() -> PathBuf {
    crate::update::local().join("copies")
}

/// Записать код в файл. `whole`: модуль целиком, иначе только методы из редактора.
/// `check`: прочитать новый файл самой 1С. Не прочитала: прежний файл возвращается на место.
pub fn save(s: &crate::types::Scope, whole: bool, check: impl Fn(&Path) -> Result<(), String>) -> Result<Value, String> {
    let p = plan(s)?;
    let code = s.text.replace('\r', "");
    if !whole && patch::methods(&code).is_empty() {
        return Err("В редакторе нет процедур и функций: их нечем заменить".into());
    }
    let new = if whole { code } else { merged(&p.old, &code) };
    if new == p.old {
        return Ok(json!({"same": true}));
    }
    let bytes = replaced(&p.bytes, &p.part, &new)?;
    if let Some((s, rel, _)) = &p.far {
        return send(s, &p, rel, &new, &bytes);
    }
    store(&shelves(), &p.file, &p.bytes)?;
    place(&p.file, &p.bytes, &bytes)?;
    // 1С должна увидеть ровно тот модуль, который мы записали, а не только открыть файл.
    let agreed = check(&p.file).and_then(|_| {
        let got = std::fs::read(&p.seen).ok().and_then(|b| plain(&b)).unwrap_or_default();
        if same(got.trim(), new.trim()) { Ok(()) } else { Err("В прочитанном файле оказался другой текст модуля".into()) }
    });
    if let Err(e) = agreed {
        let back = place(&p.file, &bytes, &p.bytes);
        return Err(match back {
            Ok(()) => format!("1С не приняла новый файл, прежний возвращён. {e}"),
            Err(b) => format!("1С не приняла новый файл, а вернуть прежний не вышло: {b}. Копия лежит в {}. {e}", shelf(&shelves(), &p.file).display()),
        });
    }
    Ok(json!({"name": p.name(), "part": p.title}))
}

/// Записать файл на сервере. Новый файл сначала читает 1С сервера, и только потом он встаёт на место прежнего.
fn send(s: &Server, p: &Plan, rel: &str, new: &str, bytes: &[u8]) -> Result<Value, String> {
    use base64::Engine;
    let path = p.file.to_string_lossy();
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    let mut v = s.desk(json!({"op": "file.try", "path": path, "data": data}), Duration::from_secs(300)).map_err(|e| format!("1С на сервере не приняла новый файл, прежний не изменён. {e}"))?;
    let got = v["files"][rel].as_str().unwrap_or("").trim_start_matches('\u{feff}').replace('\r', "");
    if !same(got.trim(), new.trim()) {
        return Err("В прочитанном файле оказался другой текст модуля, прежний файл не изменён".into());
    }
    let now = s.desk(json!({"op": "file.save", "path": path, "was": format!("{:016x}", keep::hash(&p.bytes)), "data": data}), Duration::from_secs(120)).map_err(|e| format!("Ответ о записи не получен, проверьте файл на сервере: {e}")).and_then(|v| v["bad"].as_str().map_or(Ok(v.clone()), |e| Err(e.to_owned())))?;
    (v["size"], v["when"], v["data"]) = (now["size"].clone(), now["when"].clone(), data.into());
    // Файл уже записан: если состав не обновился, его перечитают чуть позже.
    let _ = around::add_far(&around::folder(), &s.computer, &path, &v);
    Ok(json!({"name": p.name(), "part": p.title}))
}

/// Вернуть последнюю копию. Нынешний файл тоже остаётся копией, поэтому возврат можно отменить.
pub fn undo(at: &Path, id: &str, check: impl Fn(&Path) -> Result<(), String>) -> Result<Value, String> {
    if let Some((pc, path, ..)) = around::far(at, id) {
        let s = Server::named(&pc).ok_or_else(|| format!("Файл лежит на сервере {pc}, а связи с ним нет. Подключитесь к нему снова и запустите там агент"))?;
        s.desk(json!({"op": "file.undo", "path": path}), Duration::from_secs(60))?;
        around::read_far(at, &s, &path)?;
        return Ok(json!(Path::new(&path).file_name().map(|n| n.to_string_lossy())));
    }
    let file = around::file(at, id).ok_or("Файл этой обработки неизвестен")?;
    restore(&shelves(), &file)?;
    check(&file)?;
    Ok(json!(file.file_name().map(|n| n.to_string_lossy())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(parts: &[(&str, &[u8])]) -> Vec<u8> {
        let mut start = [0u8; 16];
        start[..4].copy_from_slice(&MARK);
        start[5] = 2;
        let like = Item { head: vec![7; 20], data: vec![] };
        Folder { start, items: parts.iter().map(|(n, d)| Item::new(&like, n, d.to_vec())).collect() }.write()
    }

    #[test]
    fn replaces_only_the_module() {
        let object = file(&[("info", b"{3,1,0,\"\",0}"), ("text", stored("Процедура А()\nКонецПроцедуры\n").as_bytes())]);
        let form = "\u{feff}{4,{9,\"а,\"\"б\"\"}\",{1}},\"Процедура Ф()\r\n\tС = \"\"х\"\";\r\nКонецПроцедуры\",{0,0},\"не модуль\"}";
        let big = vec![b'z'; 5000];
        let was = file(&[("m.0", &pack(&object)), ("f.0", &pack(form.as_bytes())), ("root", &pack(&big))]);
        let (o, f) = (Part::Object("m".into()), Part::Form("f".into()));
        assert_eq!(module(&was, &o, None).unwrap().0, "Процедура А()\nКонецПроцедуры\n");
        assert_eq!(module(&was, &f, None).unwrap().0, "Процедура Ф()\n\tС = \"х\";\nКонецПроцедуры");
        let new = "Процедура Ф()\n\tС = \"новое \"\"слово\"\"\";\nКонецПроцедуры\n".repeat(60);
        for p in [&o, &f] {
            let out = replaced(&was, p, &new).unwrap();
            assert_eq!(module(&out, p, None).unwrap().0, new);
        }
        let out = replaced(&was, &f, &new).unwrap();
        let whole = String::from_utf8(unpack(&Folder::read(&out).unwrap().items[1].data).unwrap()).unwrap();
        assert!(whole.starts_with("\u{feff}{4,{9,\"а,\"\"б\"\"}\",{1}},\"") && whole.ends_with("\",{0,0},\"не модуль\"}"));
        // Модуля объекта не было: часть появляется, остальные на месте.
        let out = replaced(&was, &Part::Object("новый".into()), "А = 1;").unwrap();
        assert_eq!(Folder::read(&out).unwrap().items.len(), 4);
        assert!(module(b"PK", &o, None).is_err());
    }

    #[test]
    fn merges_methods() {
        let was = "Перем П;\n\n// Про А\n&НаСервере\nПроцедура А()\n\tБ = 1;\nКонецПроцедуры\n\nФункция В()\nКонецФункции\n\nП = 1;\n";
        let now = merged(was, "Процедура а()\n\tБ = 2;\nКонецПроцедуры\n// Новая\nПроцедура Г()\nКонецПроцедуры");
        assert_eq!(now, "Перем П;\n\n// Про А\n&НаСервере\nПроцедура а()\n\tБ = 2;\nКонецПроцедуры\n\nФункция В()\nКонецФункции\n\n// Новая\nПроцедура Г()\nКонецПроцедуры\n\nП = 1;\n");
        assert_eq!(merged("", "Процедура А()\nКонецПроцедуры"), "Процедура А()\nКонецПроцедуры\n");
    }

    /// Настоящая 1С: модуль меняется в файле, типы целы, форма открывается заново с введённым, реквизиты живут между запусками.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn real_save() {
        use crate::spec::{Field, Section, Spec};
        use crate::types::Scope;
        let exe = crate::onec::platform(None).unwrap();
        crate::help::load(&exe, &std::env::temp_dir()).unwrap();
        let help = crate::help::ready().unwrap();
        let at = std::env::temp_dir().join(format!("ai1c-epf-{}", std::process::id()));
        let (work, objects, epf) = (at.join("build"), at.join("objects"), at.join("Проба записи.epf"));
        std::fs::create_dir_all(&at).unwrap();
        let f = |n: &str, k: &str| Field { name: n.into(), title: n.into(), kind: k.into(), required: false };
        let mut spec = Spec { name: "ПробаЗаписи".into(), title: "Проба".into(), attributes: vec![f("Дата1", "Дата"), f("Слово", "Строка"), f("Товар", "СправочникСсылка.Номенклатура")], sections: vec![Section { name: "Строки".into(), title: "Строки".into(), columns: vec![f("Кто", "СправочникСсылка.Номенклатура"), f("Сумма", "Число")] }], ..Default::default() };
        spec.normalize();
        crate::onec::assemble(&exe, &work, &spec.name, &spec.refs(), &epf, |v| {
            let mut m = crate::onec::files(&spec, &Default::default(), v);
            // Модуля объекта сначала нет: помощник добавит его сам.
            m.retain(|k, _| !k.ends_with("ObjectModule.bsl"));
            for (_, t) in m.iter_mut().filter(|x| x.0.ends_with("Ext/Form.xml")) {
                *t = t.replace("</Events>", "<Event name=\"OnOpen\">ПриОткрытии</Event></Events>");
            }
            for (_, t) in m.iter_mut().filter(|x| x.0.ends_with("Ext/Form/Module.bsl")) {
                *t += "\n&НаКлиенте\nПроцедура ПриОткрытии(Отказ)\n\tОбъект.Дата1 = '20260301';\n\tС = Объект.Строки.Добавить();\n\tС.Сумма = 5;\nКонецПроцедуры\n";
            }
            m
        })
        .unwrap();
        // Пробная обработка для проверки на экране: AI1C_KEEP=папка, AI1C_OBJECTS=куда положить её состав.
        if let Ok(to) = std::env::var("AI1C_KEEP") {
            std::fs::create_dir_all(&to).unwrap();
            let own = Path::new(&to).join("Проба записи.epf");
            std::fs::copy(&epf, &own).unwrap();
            println!("{}", crate::around::add(Path::new(&std::env::var("AI1C_OBJECTS").unwrap()), &exe, &work, &own).unwrap());
        }
        let id = crate::around::add(&objects, &exe, &work, &epf).unwrap();
        let types = |b: &[u8]| -> Vec<String> { let mut v: Vec<String> = Folder::read(b).unwrap().items.iter().filter_map(|i| String::from_utf8(unpack(&i.data)?).ok()).flat_map(|t| t.split("\"Pattern\"").skip(1).map(|x| x.chars().take(60).collect::<String>()).collect::<Vec<_>>()).collect(); v.sort(); v };
        let first = std::fs::read(&epf).unwrap();
        assert!(types(&first).iter().any(|t| t.contains('#')));
        let scope = |text: &'static str, part: &str| Scope::new(text, &help, None, Box::leak(format!("Внешняя обработка ПробаЗаписи: {part}").into_boxed_str())).within(crate::around::get(&objects, &id, None));
        let check = |p: &Path| crate::around::add(&objects, &exe, &work, p).map(|_| ());
        let object = "Процедура Запомнить() Экспорт\n\tДата1 = '20270707';\n\tСлово = Слово + \"я\";\n\tС = Строки.Добавить();\n\tС.Сумма = 7;\nКонецПроцедуры\n\nФункция Итог() Экспорт\n\tВозврат \"\" + Формат(Дата1, \"ДФ=yyyyMMdd\") + Слово + Строки.Итог(\"Сумма\");\nКонецФункции\n";
        println!("{}", look(&scope(object, "Модуль объекта")).unwrap());
        println!("{}", save(&scope(object, "Модуль объекта"), true, check).unwrap());
        let form = "&НаКлиенте\nПроцедура ПриОткрытии(Отказ)\n\tОбъект.Слово = Объект.Слово + Новая();\nКонецПроцедуры\n&НаСервере\nФункция Новая()\n\tВозврат РеквизитФормыВЗначение(\"Объект\").Итог();\nКонецФункции";
        let c = crate::console::Console::default();
        c.open(&exe, &std::env::var("AI1C_BASE").unwrap(), None).unwrap();
        let t = std::time::Instant::now();
        while c.state()["state"] != "on" {
            assert!(t.elapsed().as_secs() < 60, "{}", c.state());
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        let run = async {
            let (about, file) = crate::shape::form(&scope(object, "Модуль объекта"))?;
            let got = c.form(true, &about, file).await?.ok_or("формы нет")?;
            crate::held::learn(&scope(object, "Модуль объекта"), got, true);
            // Реквизиты остаются между запусками, хотя изменения в базе отменяются.
            let go = |line: usize, keep: bool| {
                let own = crate::shape::own(&scope(object, "Модуль объекта"), line);
                c.code(None, crate::console::Run { own, text: object.into(), at: line, args: vec![], rollback: true, limit: 10, timed: false, client: None, debug: None, keep, watch: true })
            };
            for _ in 0..2 {
                let mut v = go(1, true).await?;
                let names = crate::held::keep(&scope(object, "Модуль объекта"), serde_json::from_value(v["after"].take()).map_err(|e| format!("{e} {v}"))?);
                println!("оставлено: {names:?}");
            }
            let v = go(8, false).await?;
            println!("итог: {v}");
            let l = look(&scope(form, "Форма Форма"))?;
            println!("{l}");
            save(&scope(form, "Форма Форма"), false, check)?;
            let (mut about, file) = crate::shape::form(&scope(form, "Форма Форма"))?;
            about["again"] = true.into();
            let got = c.form(true, &about, file).await?.ok_or("формы нет")?;
            Ok::<_, String>((v, got))
        }
        .await;
        c.close();
        let (v, got) = run.unwrap();
        assert!(v.to_string().contains("20270707яя19"), "{v}");
        let s = scope(object, "Модуль объекта");
        crate::held::learn(&s, got, true);
        let word = crate::held::get(&s, "объект.слово").unwrap().text;
        println!("новая форма: {word}");
        assert_eq!(word, "202603015");
        let last = std::fs::read(&epf).unwrap();
        assert_eq!(types(&first), types(&last));
        assert!(text(&scope("", "Форма Форма")).unwrap()["text"].as_str().unwrap().contains("Функция Новая()"));
        // Теперь модуль объекта в файле есть: меняем в нём один метод.
        save(&scope("Процедура Запомнить() Экспорт\n\tСлово = \"иначе\";\nКонецПроцедуры", "Модуль объекта"), false, check).unwrap();
        let now = text(&scope("", "Модуль объекта")).unwrap()["text"].as_str().unwrap().to_owned();
        assert!(now.contains("иначе") && now.contains("Функция Итог()"), "{now}");
        undo(&objects, &id, check).unwrap();
        // Занятый файл остаётся прежним, а возврат ставит прежнюю копию.
        let hold = { use std::os::windows::fs::OpenOptionsExt; std::fs::OpenOptions::new().read(true).share_mode(1).open(&epf).unwrap() };
        println!("{}", save(&scope("Процедура А()\nКонецПроцедуры", "Модуль объекта"), false, check).unwrap_err());
        drop(hold);
        assert_eq!(std::fs::read(&epf).unwrap(), last);
        undo(&objects, &id, check).unwrap();
        // Второй возврат отменяет первый: снова файл с изменённым методом.
        assert!(text(&scope("", "Модуль объекта")).unwrap()["text"].as_str().unwrap().contains("иначе"));
        std::fs::remove_dir_all(shelf(&shelves(), &epf)).unwrap();
        std::fs::remove_dir_all(at).ok();
    }
}
