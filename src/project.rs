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
pub struct MeaningInput {
    /// Что делает нужный код, обычными словами. Например: пересчёт суммы в другую валюту
    pub question: String,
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

pub fn resolve(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let root = root.canonicalize().map_err(|e| format!("Папка выгрузки недоступна: {e}"))?;
    let p = root.join(rel.trim_start_matches(['/', '\\'])).canonicalize().map_err(|e| format!("{rel}: {e}"))?;
    if p.starts_with(&root) { Ok(p) } else { Err("Путь вне папки выгрузки".into()) }
}

pub fn read(p: &Path) -> Result<String, String> {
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
        if crate::sent::barred_path(&rel).is_some() {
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
    let at = resolve(root, &q.path)?;
    // Путь могли написать по-разному: сверяем тот, что получился.
    let rel = at.strip_prefix(resolve(root, "")?).map(|r| r.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some(n) = crate::sent::barred_path(&rel) {
        return Err(format!("Человек запретил читать код «{n}». Обойдись без него и скажи об этом в ответе"));
    }
    let text = read(&at)?;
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

/// Остальные виды: в запросах их нет, но знать о них нужно.
const OTHER: [(&str, &str); 24] = [
    ("CommonModules", "ОбщийМодуль"),
    ("Constants", "Константа"),
    ("DocumentJournals", "ЖурналДокументов"),
    ("ChartsOfCalculationTypes", "ПланВидовРасчета"),
    ("Subsystems", "Подсистема"),
    ("CommonForms", "ОбщаяФорма"),
    ("CommonTemplates", "ОбщийМакет"),
    ("CommonCommands", "ОбщаяКоманда"),
    ("CommonAttributes", "ОбщийРеквизит"),
    ("DefinedTypes", "ОпределяемыйТип"),
    ("SessionParameters", "ПараметрСеанса"),
    ("Roles", "Роль"),
    ("FunctionalOptions", "ФункциональнаяОпция"),
    ("EventSubscriptions", "ПодпискаНаСобытие"),
    ("ScheduledJobs", "РегламентноеЗадание"),
    ("HTTPServices", "HTTPСервис"),
    ("WebServices", "WebСервис"),
    ("WSReferences", "WSСсылка"),
    ("XDTOPackages", "ПакетXDTO"),
    ("FilterCriteria", "КритерийОтбора"),
    ("Sequences", "Последовательность"),
    ("DocumentNumerators", "НумераторДокументов"),
    ("SettingsStorages", "ХранилищеНастроек"),
    ("ExternalDataSources", "ВнешнийИсточникДанных"),
];

pub struct Object {
    pub kind: &'static str,
    pub name: String,
    pub title: String,
    dir: &'static str,
    /// Основы слов имени и синонима.
    own: Vec<String>,
}

/// Папка выгрузки для вида объекта.
pub fn dir_of(kind: &str) -> Option<&'static str> {
    KINDS.iter().chain(&OTHER).find(|k| k.1 == kind).map(|k| k.0)
}

/// Все виды: папка выгрузки и название.
pub fn kinds() -> impl Iterator<Item = (&'static str, &'static str)> {
    KINDS.iter().chain(&OTHER).copied()
}

/// Указатель всех объектов выгрузки.
#[derive(Default)]
pub struct Index {
    root: PathBuf,
    /// Какой выгрузке он соответствует.
    stamp: Stamp,
    pub config: String,
    pub objects: Vec<Object>,
    /// Вид и имя строчными буквами: место в списке.
    places: std::collections::HashMap<(&'static str, String), usize>,
}

/// Время файлов, которые 1С пишет в конце каждой выгрузки, полной и частичной.
type Stamp = [Option<std::time::SystemTime>; 2];

fn stamp(root: &Path) -> Stamp {
    ["ConfigDumpInfo.xml", "Configuration.xml"].map(|f| std::fs::metadata(root.join(f)).and_then(|m| m.modified()).ok())
}

/// Кому сообщить, что выгрузку перечитали.
pub static RENEWED: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>> = std::sync::OnceLock::new();

static INDEX: std::sync::Mutex<Option<std::sync::Arc<Index>>> = std::sync::Mutex::new(None);

/// Начало описания: имя и синоним стоят в первых строках, а сами файлы бывают по несколько мегабайт.
fn top(p: &Path) -> String {
    use std::io::Read;
    let mut b = vec![];
    if let Ok(f) = std::fs::File::open(p) {
        let _ = f.take(6000).read_to_end(&mut b);
    }
    String::from_utf8_lossy(&b).into_owned()
}

fn synonym(xml: &str) -> String {
    let re = regex::Regex::new(r"(?s)<Synonym>.*?<v8:content>([^<]*)</v8:content>").unwrap();
    // Синоним самого объекта стоит до описания его частей.
    let own = xml.split("<ChildObjects>").next().unwrap_or(xml);
    re.captures(own).map(|c| c[1].to_owned()).unwrap_or_default()
}

/// Указатель строится один раз для папки, дальше берётся из памяти.
pub fn index(root: &Path) -> std::sync::Arc<Index> {
    // Одну папку можно записать по-разному, указатель у неё один.
    let root = &resolve(root, "").unwrap_or_else(|_| root.to_owned());
    let mut slot = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = slot.as_ref().filter(|i| i.root == *root) {
        watch(i);
        return i.clone();
    }
    let i = std::sync::Arc::new(Index::build(root));
    *slot = Some(i.clone());
    i
}

/// Готовый указатель или запуск его построения в стороне.
pub fn ready(root: &Path) -> Option<std::sync::Arc<Index>> {
    static BUILDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::SeqCst;
    let root = resolve(root, "").ok()?;
    if let Ok(slot) = INDEX.try_lock()
        && let Some(i) = slot.as_ref().filter(|i| i.root == root)
    {
        watch(i);
        return Some(i.clone());
    }
    if !BUILDING.swap(true, SeqCst) {
        std::thread::spawn(move || {
            index(&root);
            BUILDING.store(false, SeqCst);
        });
    }
    None
}

/// Заметить новую выгрузку в ту же папку. Пока она читается, работает прежний указатель.
fn watch(i: &std::sync::Arc<Index>) {
    static LOOKED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let mut looked = LOOKED.lock().unwrap_or_else(|e| e.into_inner());
    if looked.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(5)) {
        return;
    }
    *looked = Some(std::time::Instant::now());
    let i = i.clone();
    std::thread::spawn(move || {
        if renew(&i, std::time::Duration::from_secs(3))
            && let Some(f) = RENEWED.get()
        {
            f();
        }
    });
}

/// Перечитать выгрузку, если она новее указателя. `calm`: сколько её файлы уже не меняются.
fn renew(old: &std::sync::Arc<Index>, calm: std::time::Duration) -> bool {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_one) = ONE.try_lock() else { return false };
    let now = stamp(&old.root);
    // Без Configuration.xml папка отключена или выгрузка ещё идёт.
    if now == old.stamp || now[1].is_none() || now.iter().flatten().any(|t| t.elapsed().is_ok_and(|e| e < calm)) {
        return false;
    }
    let new = std::sync::Arc::new(Index::build(&old.root));
    let mut slot = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    // Пока читали, могли выбрать другую папку.
    if !slot.as_ref().is_some_and(|i| std::sync::Arc::ptr_eq(i, old)) {
        return false;
    }
    *slot = Some(new);
    crate::meta::forget();
    crate::tools::forget();
    true
}

/// Прочитать выгрузку с начала.
pub fn forget() {
    crate::meta::forget();
    crate::tools::forget();
    *INDEX.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

impl Index {
    /// День, когда конфигурацию выгрузили.
    pub fn when(&self) -> Option<String> {
        crate::journal::day(self.stamp.iter().flatten().max().copied()?)
    }

    fn build(root: &Path) -> Self {
        let stamp = stamp(root);
        let mut found: Vec<(&'static str, &'static str, PathBuf)> = vec![];
        for (dir, kind) in KINDS.iter().chain(&OTHER) {
            let mut files: Vec<PathBuf> = std::fs::read_dir(root.join(dir)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("xml"))).collect();
            files.sort();
            found.extend(files.into_iter().map(|p| (*dir, *kind, p)));
        }
        // В больших конфигурациях больше десяти тысяч файлов, читаем их в несколько потоков.
        let one = |(dir, kind, p): &(&'static str, &'static str, PathBuf)| {
            let name = p.file_stem()?.to_string_lossy().into_owned();
            let title = synonym(&top(p));
            let own = crate::recall::stems(&format!("{name} {title}")).into_iter().collect();
            Some(Object { kind, name, title, dir, own })
        };
        let objects = std::thread::scope(|s| {
            let part = found.len().div_ceil(6).max(1);
            let jobs: Vec<_> = found.chunks(part).map(|c| s.spawn(move || c.iter().filter_map(one).collect::<Vec<_>>())).collect();
            jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
        });
        let head = read(&root.join("Configuration.xml")).unwrap_or_default();
        let get = |tag: &str| regex::Regex::new(&format!("<{tag}>([^<]*)</{tag}>")).unwrap().captures(&head).map(|c| c[1].to_owned()).unwrap_or_default();
        let config = format!("{} {}", Some(synonym(&head)).filter(|s| !s.is_empty()).unwrap_or_else(|| get("Name")), get("Version")).trim().to_owned();
        let objects: Vec<Object> = objects;
        let mut places = std::collections::HashMap::new();
        for (i, o) in objects.iter().enumerate() {
            places.entry((o.kind, o.name.to_lowercase())).or_insert(i);
        }
        Self { root: root.to_owned(), stamp, config, objects, places }
    }

    /// Объект по виду и имени строчными буквами.
    pub fn find(&self, kind: &'static str, low: &str) -> Option<&Object> {
        self.places.get(&(kind, low.to_owned())).map(|i| &self.objects[*i])
    }

    /// Имена для подсказок редактора: «Справочники» и дальше список.
    pub fn managers(&self) -> std::collections::BTreeMap<String, Vec<&str>> {
        const PLURAL: [(&str, &str, &str); 14] = [
            ("Справочник", "справочники", "справочник"),
            ("Документ", "документы", "документ"),
            ("РегистрНакопления", "регистрынакопления", "регистрнакопления"),
            ("РегистрСведений", "регистрысведений", "регистрсведений"),
            ("РегистрБухгалтерии", "регистрыбухгалтерии", "регистрбухгалтерии"),
            ("Перечисление", "перечисления", "перечисление"),
            ("ПланВидовХарактеристик", "планывидовхарактеристик", "планвидовхарактеристик"),
            ("ПланСчетов", "планысчетов", "плансчетов"),
            ("ПланОбмена", "планыобмена", "планобмена"),
            ("БизнесПроцесс", "бизнеспроцессы", "бизнеспроцесс"),
            ("Задача", "задачи", "задача"),
            ("Константа", "константы", "константа"),
            ("Отчет", "отчеты", "отчет"),
            ("Обработка", "обработки", "обработка"),
        ];
        let mut out = std::collections::BTreeMap::new();
        for (kind, many, one) in PLURAL {
            let list: Vec<&str> = self.objects.iter().filter(|o| o.kind == kind).map(|o| o.name.as_str()).collect();
            if !list.is_empty() {
                out.insert(one.to_owned(), list.clone());
                out.insert(many.to_owned(), list);
            }
        }
        out
    }

    /// Сколько каких объектов.
    pub fn counts(&self) -> String {
        KINDS
            .iter()
            .chain(&OTHER)
            .filter_map(|(_, k)| Some((k, self.objects.iter().filter(|o| o.kind == *k).count())).filter(|x| x.1 > 0))
            .map(|(k, n)| format!("{k} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Объекты, имена или синонимы которых похожи на слова вопроса. Лучшие первыми.
    fn similar(&self, text: &str) -> Vec<(&Object, f32)> {
        let want: Vec<String> = crate::recall::stems(text).into_iter().collect();
        let mut out: Vec<(&Object, f32)> = self
            .objects
            .iter()
            .filter(|o| !o.own.is_empty())
            .filter_map(|o| {
                let hit = o.own.iter().filter(|s| want.iter().any(|w| crate::recall::alike(s, w))).count() as f32;
                // Прикладные объекты полезнее ролей и форм с теми же словами.
                let weight = if KINDS[..12].iter().any(|k| k.0 == o.dir) { 1.2 } else if o.dir == "CommonModules" { 0.9 } else { 0.6 };
                (hit > 0.0).then(|| (o, hit * hit / o.own.len() as f32 * weight))
            })
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.name.len().cmp(&b.0.name.len())));
        out
    }

    /// Вид объектов, о списке которых спрашивают: «какие регистры накопления есть».
    fn listed(&self, text: &str) -> Option<&'static str> {
        let low = text.to_lowercase();
        if !["какие", "список", "сколько", "перечисли", "все ", "покажи"].iter().any(|w| low.contains(w)) {
            return None;
        }
        const WORDS: [(&str, &str); 19] = [
            ("регистры накопления", "РегистрНакопления"), ("регистров накопления", "РегистрНакопления"), ("регистры сведений", "РегистрСведений"), ("регистров сведений", "РегистрСведений"),
            ("регистры бухгалтерии", "РегистрБухгалтерии"), ("общие модули", "ОбщийМодуль"), ("общих модулей", "ОбщийМодуль"), ("подсистем", "Подсистема"), ("планы обмена", "ПланОбмена"),
            ("планы счетов", "ПланСчетов"), ("констант", "Константа"), ("справочник", "Справочник"), ("перечислени", "Перечисление"), ("регламентн", "РегламентноеЗадание"),
            ("документ", "Документ"), ("отчет", "Отчет"), ("отчёт", "Отчет"), ("обработ", "Обработка"), ("рол", "Роль"),
        ];
        WORDS.iter().find(|w| low.contains(w.0)).map(|w| w.1)
    }
}

/// Состав объекта из его описания: измерения, ресурсы, реквизиты, табличные части.
fn describe(kind: &str, name: &str, xml: &str) -> String {
    let c = composition(xml);
    if c.is_empty() { format!("{kind}.{name}") } else { format!("{kind}.{name}; {c}") }
}

pub fn composition(xml: &str) -> String {
    groups(xml).into_iter().map(|(t, names)| format!("{t}: {}", names.join(", "))).collect::<Vec<_>>().join("; ")
}

fn groups(xml: &str) -> Vec<(String, Vec<String>)> {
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
    groups
}

/// Состав регистра сведений.
pub struct Fields {
    pub dimensions: Vec<String>,
    pub resources: Vec<String>,
    pub periodic: bool,
}

pub fn register(root: &Path, name: &str) -> Option<Fields> {
    let xml = std::fs::read_to_string(root.join("InformationRegisters").join(format!("{name}.xml"))).ok()?;
    let mut g = groups(&xml);
    let mut take = |t: &str| g.iter_mut().find(|x| x.0 == t).map(|x| std::mem::take(&mut x.1)).unwrap_or_default();
    Some(Fields { dimensions: take("измерения"), resources: take("ресурсы"), periodic: !xml.contains("<InformationRegisterPeriodicity>Nonperiodical<") })
}

/// Поля, которые есть у таблиц и без описания в метаданных.
const STANDARD: [&str; 24] = [
    "ссылка", "дата", "номер", "проведен", "пометкаудаления", "код", "наименование", "родитель", "владелец", "этогруппа", "период", "регистратор", "номерстроки",
    "активность", "виддвижения", "порядок", "предопределенный", "имяпредопределенныхданных", "моментвремени", "представление", "типзначения", "вид", "забалансовый", "версияданных",
];
const SUFFIXES: [&str; 8] = ["остаток", "оборот", "приход", "расход", "начальныйостаток", "конечныйостаток", "оборотдт", "обороткт"];

/// Поля запроса, которых не может быть: по правилам виртуальных таблиц и, если есть выгрузка, по метаданным.
pub fn wrong_fields(root: Option<&Path>, query: &str) -> Vec<String> {
    let table = regex::Regex::new(r"([\p{L}]+)\.([\p{L}_][\p{L}\p{N}_]*)(?:\.([\p{L}_][\p{L}\p{N}_]*))?").unwrap();
    let alias = regex::Regex::new(r"(?i)^\s*(?:КАК|AS)\s+([\p{L}_][\p{L}\p{N}_]*)").unwrap();
    let common: Vec<String> = root.map(|r| r.join("CommonAttributes")).and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().filter_map(|e| e.path().file_stem().map(|s| s.to_string_lossy().to_lowercase())).collect();
    let mut out: Vec<String> = vec![];
    for c in table.captures_iter(query) {
        let Some((dir, kind)) = KINDS[..12].iter().find(|k| k.1.to_lowercase() == c[1].to_lowercase()) else { continue };
        let part = c.get(3).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
        let mut rest = &query[c.get(0).unwrap().end()..];
        // Параметры виртуальной таблицы стоят между её именем и псевдонимом.
        if rest.trim_start().starts_with('(') {
            let mut depth = 0;
            let Some(end) = rest.char_indices().find_map(|(i, ch)| {
                depth += (ch == '(') as i32 - (ch == ')') as i32;
                (ch == ')' && depth == 0).then_some(i + 1)
            }) else { continue };
            rest = &rest[end..];
        }
        let Some(name) = alias.captures(rest).map(|a| a[1].to_owned()) else { continue };
        let totals = part.contains("остатки") || part.contains("обороты");
        let known = root.and_then(|r| read(&r.join(dir).join(format!("{}.xml", &c[2]))).ok()).map(|x| groups(&x));
        let mut allowed: Vec<String> = vec![];
        for (title, names) in known.iter().flatten() {
            let section = title.strip_prefix("табличная часть ").map(str::to_lowercase);
            match &section {
                Some(s) if *s == part => allowed.extend(names.iter().cloned()),
                Some(s) => {
                    if part.is_empty() {
                        allowed.push(s.clone());
                    }
                }
                None if title == "ресурсы" && totals => allowed.extend(names.iter().flat_map(|n| SUFFIXES.iter().map(move |s| format!("{n}{s}")))),
                None => allowed.extend(names.iter().cloned()),
            }
        }
        let section = known.iter().flatten().find(|g| g.0.to_lowercase() == format!("табличная часть {part}"));
        if section.is_some() {
            allowed = section.unwrap().1.clone();
        }
        let shown = allowed.iter().filter(|n| !totals || !SUFFIXES[2..].iter().any(|s| n.ends_with(s))).take(30).cloned().collect::<Vec<_>>().join(", ");
        let allowed: Vec<String> = allowed.iter().map(|n| n.to_lowercase()).collect();
        let used = regex::Regex::new(&format!(r"(?i)(?:^|[^\p{{L}}\p{{N}}_.&]){name}\.([\p{{L}}_][\p{{L}}\p{{N}}_]*)")).unwrap();
        for u in used.captures_iter(query) {
            let f = u[1].to_lowercase();
            let msg = if totals && SUFFIXES[..4].contains(&f.as_str()) {
                format!("У таблицы {} нет поля {}: к нему спереди добавляется имя ресурса, например Количество{}", &c[0], &u[1], &u[1])
            } else if known.is_none() || STANDARD.contains(&f.as_str()) || common.contains(&f) || allowed.contains(&f) {
                continue;
            } else {
                format!("У {kind}.{} нет поля {}. Есть: {shown}", c.get(3).map_or(c[2].to_owned(), |p| format!("{}.{}", &c[2], p.as_str())), &u[1])
            };
            if !out.contains(&msg) {
                out.push(msg);
            }
        }
    }
    out
}

/// Объекты конфигурации, к которым обращается запрос: вид и имя.
pub fn objects(query: &str) -> Vec<(String, String)> {
    let re = regex::Regex::new(r"(?:^|[^\p{L}\p{N}_.&])([\p{L}]+)\.([\p{L}_][\p{L}\p{N}_]*)").unwrap();
    let mut out: Vec<(String, String)> = vec![];
    for c in re.captures_iter(query) {
        let Some((_, kind)) = KINDS[..12].iter().find(|k| k.1.to_lowercase() == c[1].to_lowercase()) else { continue };
        let o = ((*kind).to_owned(), c[2].to_owned());
        if !out.contains(&o) {
            out.push(o);
        }
    }
    out
}

/// Есть ли объект в выгрузке. None: вид неизвестен или папка не похожа на выгрузку.
pub fn exists(root: &Path, kind: &str, name: &str) -> Option<bool> {
    let dir = KINDS.iter().find(|k| k.1 == kind)?.0;
    if !root.join("Configuration.xml").is_file() {
        return None;
    }
    // Имена файлов Windows сравнивает без учёта регистра, как и 1С.
    Some(root.join(dir).join(format!("{name}.xml")).is_file())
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
            if !label.is_empty() {
                names.push(label);
            }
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
    let index = index(&root);
    let file = |o: &Object| root.join(o.dir).join(format!("{}.xml", o.name));
    let deep = |o: &Object| KINDS.iter().any(|k| k.0 == o.dir);
    let named = |o: &Object| words.contains(&o.name.to_lowercase());
    for o in index.objects.iter().filter(|o| deep(o) && named(o)) {
        if let Ok(xml) = read(&file(o)) {
            add(format!("{}.{}", o.kind, o.name), describe(o.kind, &o.name, &xml));
        }
    }
    // Остатки и цены лежат в регистрах, а называют в просьбе их измерения.
    for o in registers(&root, &index.objects, text) {
        if limit >= 2000 && !words.contains(&o.name.to_lowercase()) {
            if let Ok(xml) = read(&root.join(if o.kind == "РегистрНакопления" { "AccumulationRegisters" } else { "InformationRegisters" }).join(format!("{}.xml", o.name))) {
                add(format!("{}.{}", o.kind, o.name), describe(&o.kind, &o.name, &xml));
            }
        }
        let (table, params) = match (o.kind.as_str(), o.balance) {
            ("РегистрНакопления", true) => ("Остатки", "&Дата"),
            ("РегистрНакопления", false) => ("Обороты", "&Начало, &Конец,"),
            _ => ("СрезПоследних", "&Дата"),
        };
        let path = format!("{}.{}.{table}", o.kind, o.name);
        let fields: Vec<String> = crate::meta::table(&root, &path).into_iter().map(|a| a.name).collect();
        let dim = o.dims.last().map_or(String::new(), |d| format!(", {0} = &{0}", d.name));
        add(String::new(), format!("Таблица запроса: ИЗ {path}({params}) КАК Т. Её поля: {}. Если просят отбор, он пишется в скобках: {table}({params}{dim}), а не в ГДЕ", fields.join(", ")));
    }
    // Дополнению кода у каретки нужны только точные имена, и быстро.
    if limit < 2000 {
        return (names.join(", "), out.trim_end().to_owned());
    }
    // Точных имён человек обычно не помнит: ищем объекты, названные теми же словами.
    let near = index.similar(text);
    let limit_near = near.first().map_or(0.0, |x| (x.1 * 0.6).max(0.75));
    for (o, _) in near.iter().filter(|x| x.1 >= limit_near && deep(x.0) && !named(x.0)).take(4) {
        if let Ok(xml) = read(&file(o)) {
            add(format!("{}.{}", o.kind, o.name), describe(o.kind, &o.name, &xml));
        }
    }
    let label = |o: &Object| if o.title.is_empty() { format!("{}.{}", o.kind, o.name) } else { format!("{}.{} ({})", o.kind, o.name, o.title) };
    if let Some(kind) = index.listed(text) {
        let all: Vec<&str> = index.objects.iter().filter(|o| o.kind == kind).map(|o| o.name.as_str()).collect();
        let mut shown = String::new();
        for n in &all {
            if shown.chars().count() + n.chars().count() > limit / 3 {
                shown.push_str("и другие");
                break;
            }
            shown.push_str(&format!("{n}, "));
        }
        add(format!("{kind}: {}", all.len()), format!("Всего объектов вида {kind}: {}. {}", all.len(), shown.trim_end_matches(", ")));
    }
    let more: Vec<String> = near.iter().filter(|x| x.1 >= 0.3).skip(1).take(15).map(|x| label(x.0)).collect();
    if !more.is_empty() {
        add("похожие объекты".into(), format!("Похожие объекты: {}", more.join(", ")));
    }
    if !index.objects.is_empty() {
        add(String::new(), format!("Конфигурация {}. Объектов: {}", index.config, index.counts()));
    }
    (names.join(", "), out.trim_end().to_owned())
}

/// Поправить дополнение: придуманный регистр заменить настоящим, если подходит ровно один,
/// и передать в запрос аргументы метода, про которые модель забыла.
pub fn settle(root: &Path, before: &str, text: &str, after: &str) -> String {
    let Ok(root) = resolve(root, "") else { return text.to_owned() };
    let table = regex::Regex::new(r"(РегистрСведений|РегистрНакопления)\.([\p{L}_][\p{L}\p{N}_]*)").unwrap();
    let mut out = table
        .replace_all(text, |c: &regex::Captures| {
            if exists(&root, &c[1], &c[2]) == Some(false) {
                let fit: Vec<_> = registers(&root, &index(&root).objects, &format!("{before}\n{text}")).into_iter().filter(|o| o.kind == c[1]).collect();
                if let [one] = &fit[..] {
                    return format!("{}.{}", &c[1], one.name);
                }
            }
            c[0].to_owned()
        })
        .into_owned();
    // Код текущего метода: заголовок до каретки, дополнение и всё, что стоит после неё.
    let head = regex::Regex::new(r"(?im)^\s*(?:процедура|функция)\s+[\p{L}_][\p{L}\p{N}_]*\s*\(([^)]*)\)").unwrap();
    let Some(h) = head.captures_iter(before).last() else { return out };
    let whole = format!("{}{out}{after}", &before[h.get(0).unwrap().end()..]).to_lowercase();
    let set = regex::Regex::new(r"(?m)^([ \t]*)([\p{L}_][\p{L}\p{N}_]*)\.УстановитьПараметр\(.*$").unwrap();
    for arg in h[1].split(',').filter_map(|a| a.split('=').next()?.split_whitespace().last()) {
        let low = arg.to_lowercase();
        let used = regex::Regex::new(&format!(r"&{}($|[^\p{{L}}\p{{N}}_])", regex::escape(&low))).unwrap().is_match(&out.to_lowercase());
        if !used || whole.contains(&format!("установитьпараметр(\"{low}\"")) {
            continue;
        }
        let Some(c) = set.captures_iter(&out).last() else { continue };
        let (at, line) = (c.get(0).unwrap().end(), format!("\n{}{}.УстановитьПараметр(\"{arg}\", {arg});", &c[1], &c[2]));
        out.insert_str(at, &line);
    }
    out
}

/// Регистры, где хранится то, о чём просят: до двух, по совпадению измерений и ресурсов со словами просьбы.
fn registers(root: &Path, all: &[Object], text: &str) -> Vec<std::sync::Arc<crate::meta::Object>> {
    let low = text.to_lowercase();
    let any = |w: &[&str]| w.iter().any(|w| low.contains(w));
    let (stock, flow, slice) = (any(&["остат", "остач"]), any(&["оборот", "движен", "приход", "расход", "продаж"]), any(&["цен", "курс", "срез", "последн"]));
    if !(stock || flow || slice) {
        return vec![];
    }
    let words: Vec<Vec<char>> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 3).map(|w| w.chars().collect()).collect();
    // Окончания не важны: «складам» и «Склад» это одно слово.
    let same = |name: &str| {
        let n: Vec<char> = name.to_lowercase().chars().collect();
        words.iter().any(|w| w.iter().zip(&n).take_while(|(a, b)| a == b).count() >= n.len().min(5).max(4))
    };
    let mut found: Vec<(usize, std::sync::Arc<crate::meta::Object>)> = all
        .iter()
        .filter(|o| o.kind == "РегистрНакопления" && (stock || flow) || o.kind == "РегистрСведений" && slice)
        .take(400)
        .filter_map(|o| crate::meta::object(root, o.kind, &o.name))
        .filter(|o| if o.kind == "РегистрСведений" { o.periodic } else { o.balance || !stock })
        .map(|o| (o.dims.iter().chain(&o.res).filter(|a| same(&a.name)).count(), o))
        .filter(|x| x.0 > 0)
        .collect();
    found.sort_by_key(|x| std::cmp::Reverse(x.0));
    let best = found.first().map_or(0, |x| x.0);
    found.into_iter().filter(|x| x.0 == best).take(2).map(|x| x.1).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn notices_new_dump() {
        let _one = crate::meta::tests::alone();
        let root = super::resolve(&crate::meta::tests::sample("renew"), "").unwrap();
        super::forget();
        let old = super::index(&root);
        assert!(old.find("Справочник", "новинки").is_none() && !super::renew(&old, Default::default()));
        std::fs::write(root.join("Catalogs/Новинки.xml"), "<Catalog><Properties><Name>Новинки</Name></Properties></Catalog>").unwrap();
        std::fs::write(root.join("ConfigDumpInfo.xml"), "1").unwrap();
        // Файл только что записан: выгрузка могла не закончиться.
        assert!(!super::renew(&old, std::time::Duration::from_secs(60)));
        assert!(super::renew(&old, Default::default()));
        assert!(super::index(&root).find("Справочник", "новинки").is_some());
        // Папку отключили: работаем с тем, что уже прочитано.
        let new = super::index(&root);
        std::fs::remove_dir_all(&root).unwrap();
        assert!(!super::renew(&new, Default::default()));
        super::forget();
    }

    #[test]
    fn finds_register_by_dimensions() {
        let _one = crate::meta::tests::alone();
        let root = crate::meta::tests::sample("registers");
        let (names, facts) = super::related(&root, "остатки номенклатуры по складам на дату", 2500);
        assert!(names.contains("РегистрНакопления.Запасы") && facts.contains("РегистрНакопления.Запасы.Остатки(&Дата) КАК Т") && facts.contains("Остатки(&Дата, Склад = &Склад)") && facts.contains("КоличествоОстаток"), "{names}\n{facts}");
        assert!(super::related(&root, "последняя цена номенклатуры", 2500).1.contains("РегистрСведений.Цены.СрезПоследних(&Дата"));
        // Придуманный регистр и забытый параметр.
        let head = "Функция ЦенаНаДату(Номенклатура, Знач Дата = Неопределено) Экспорт\n\tЗапрос = Новый Запрос;\n\t";
        let ghost = "Запрос.Текст = \"ВЫБРАТЬ Т.Цена ИЗ РегистрСведений.ЦеныТоваров.СрезПоследних(&Дата, Номенклатура = &Номенклатура) КАК Т\";\n\tЗапрос.УстановитьПараметр(\"Дата\", Дата);\n\tА = 1;";
        let fixed = super::settle(&root, head, ghost, "\nКонецФункции");
        assert_eq!(fixed, ghost.replace("ЦеныТоваров", "Цены").replace("Дата);\n", "Дата);\n\tЗапрос.УстановитьПараметр(\"Номенклатура\", Номенклатура);\n"));
        assert_eq!(super::settle(&root, head, &fixed, "\nКонецФункции"), fixed);
        assert_eq!(super::settle(&root, "", "А = 1;", ""), "А = 1;");
        // Дополнение у каретки тоже должно знать настоящий регистр.
        assert!(super::related(&root, "Функция ЦенаНаДату(Номенклатура, Дата)", 1500).1.contains("РегистрСведений.Цены.СрезПоследних(&Дата"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finds_objects_by_words() {
        let _one = crate::meta::tests::alone();
        let root = std::env::temp_dir().join(format!("ai1c-index-{}", std::process::id()));
        for (d, n, t) in [("AccumulationRegisters", "ТоварыНаСкладах", "Товары на складах"), ("Catalogs", "Склады", "Склады"), ("Catalogs", "ВидыЦен", "Виды цен"), ("Roles", "ЧтениеСкладов", "Чтение складов"), ("Documents", "РеализацияТоваровУслуг", "Реализация товаров и услуг")] {
            std::fs::create_dir_all(root.join(d)).unwrap();
            let x = format!("<Name>{n}</Name><Synonym><v8:item><v8:lang>ru</v8:lang><v8:content>{t}</v8:content></v8:item></Synonym><ChildObjects><Attribute uuid=\"1\"><Properties><Name>Поле{n}</Name></Properties></Attribute></ChildObjects>");
            std::fs::write(root.join(d).join(format!("{n}.xml")), x).unwrap();
        }
        std::fs::write(root.join("Configuration.xml"), "<Name>Торговля</Name><Synonym/><Version>1.2</Version>").unwrap();
        let (names, facts) = related(&root, "сколько товара осталось на складе", 5000);
        assert!(names.contains("РегистрНакопления.ТоварыНаСкладах") && facts.contains("ПолеТоварыНаСкладах"), "{names}\n{facts}");
        assert!(facts.contains("Конфигурация Торговля 1.2") && facts.contains("Справочник 2") && facts.contains("Роль 1"), "{facts}");
        assert!(related(&root, "какие справочники есть?", 5000).1.contains("Справочник: 2. ВидыЦен, Склады") , "{}", related(&root, "какие справочники есть?", 5000).1);
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn query_fields_against_metadata() {
        let _one = crate::meta::tests::alone();
        let root = std::env::temp_dir().join(format!("ai1c-meta-{}", std::process::id()));
        let put = |p: &str, t: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        let item = |tag: &str, n: &str| format!("<{tag} uuid=\"1\"><Properties><Name>{n}</Name></Properties></{tag}>");
        put("Configuration.xml", "<a/>");
        put("AccumulationRegisters/Запасы.xml", &format!("<Name>Запасы</Name>{}{}", item("Resource", "Количество"), item("Dimension", "Склад")));
        put("Documents/Заказ.xml", &format!("<Name>Заказ</Name>{}<TabularSection uuid=\"2\"><Name>Товары</Name>{}</TabularSection>", item("Attribute", "Партнер"), item("Attribute", "Цена")));
        let q = "ВЫБРАТЬ О.Склад, О.КоличествоОстаток, О.Остаток, О.Партия, З.Партнер.ИНН, З.Дата, З.Клиент, Т.Цена, Т.Ссылка.Партнер, Т.Скидка ИЗ РегистрНакопления.Запасы.Остатки(&Дата, Склад В (&Склады)) КАК О, Документ.Заказ КАК З, Документ.Заказ.Товары КАК Т";
        let w = wrong_fields(Some(&root), q);
        assert_eq!(w.len(), 4, "{w:#?}");
        assert!(w[0].contains("поля Остаток") && w[1].contains("поля Партия") && w[2].contains("поля Клиент") && w[3].contains("Заказ.Товары нет поля Скидка"));
        // Без выгрузки остаётся только правило виртуальных таблиц.
        assert_eq!(wrong_fields(None, q).len(), 1);
        assert_eq!((exists(&root, "Документ", "Заказ"), exists(&root, "Документ", "Нет")), (Some(true), Some(false)));
        assert_eq!(objects(q).len(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn related_facts() {
        let _one = crate::meta::tests::alone();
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
