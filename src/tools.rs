//! Ответы на вопросы страницы редактора: подсказки, запросы, регистры, метаданные, справка.
//! Всё считается на этом компьютере без модели.
use crate::around;
use crate::help::Help;
use crate::meta::{self, Attr, Object};
use crate::onec::Code;
use crate::perf;
use crate::project;
use crate::query::{self, Dialect};
use crate::spec::{Command, Field, Section, Spec};
use crate::translate;
use crate::types::Scope;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Arg {
    pub text: String,
    pub title: String,
    /// Прочитанная внешняя обработка, для которой пишут код.
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub kind: String,
    pub name: String,
    pub what: String,
    pub doc: String,
    pub dialect: Option<Dialect>,
}

impl Arg {
    pub fn scope<'a>(&'a self, root: Option<&'a Path>, help: &'a Help) -> Scope<'a> {
        Scope::new(&self.text, help, root, &self.title).within(if self.file.is_empty() { None } else { around::get(&around::folder(), &self.file, root) })
    }
}

pub fn call(what: &str, a: &Arg, root: Option<&Path>, help: &Help) -> Result<Value, String> {
    let scope = || a.scope(root, help);
    let at = || Scope::offset(&a.text, a.line, a.col);
    let dialect = || a.dialect.unwrap_or_else(|| Dialect::guess(&a.text));
    let need = || root.ok_or_else(|| "Укажите в настройках папку с выгрузкой конфигурации в файлы".to_owned());
    Ok(match what {
        "near" => around::about(&around::folder(), &a.title, &a.file, root),
        "epf.look" => {
            around::renew_far(&around::folder(), &a.file)?;
            crate::epf::look(&scope())?
        }
        "epf.text" => crate::epf::text(&scope())?,
        "held" => crate::held::about(&scope()),
        "held.save" => json!(crate::held::save(&scope(), &a.name)?),
        "held.take" => json!(crate::held::take(&scope(), &a.name)?),
        "held.remove" => crate::held::remove(&scope(), &a.name).map(|_| Value::Null)?,
        "held.clear" => {
            crate::held::clear(&scope());
            Value::Null
        }
        "kept.add" => crate::versions::add(&crate::versions::folder(), &a.name, &a.text, &a.what)?,
        "kept.list" => crate::versions::list(&crate::versions::folder(), &a.name),
        "kept.look" => crate::versions::compare(&crate::versions::folder(), &a.name, a.line as u64, &a.text)?,
        "kept.back" => crate::versions::restore(&crate::versions::folder(), &a.name, a.line as u64, &a.text, &a.what)?,
        "kept.clear" => crate::versions::clear(&crate::versions::folder(), &a.name).map(|_| Value::Null)?,
        "changes" => crate::versions::changes(&a.doc, &a.text),
        // what: до шага, doc: после него, text: код сейчас.
        "undo.step" => crate::window::hunks(&crate::patch::diff(&a.text, &crate::versions::without(&a.what, &a.doc, &a.text)?)),
        "sent.list" => crate::sent::page(),
        "sent.text" => crate::sent::text(a.line as u64)?,
        "sent.clear" => {
            crate::sent::clear();
            Value::Null
        }
        "sent.bar" => crate::sent::bar(&a.name, &a.text, root, a.kind != "off").map(|_| Value::Null)?,
        "calls.head" => crate::calls::head(&a.text, a.line)?,
        "calls.look" => crate::calls::look(&a.text, &a.title, a.line, &a.doc, root)?,
        "hints" => json!(crate::hints::all(&scope(), a.line, a.col)),
        "own.list" => json!(crate::st::list(&crate::st::file())?),
        "own.save" => crate::st::save(&crate::st::file(), &a.text).map(|_| Value::Null)?,
        "twin.list" => crate::twin::list(&a.title, &a.file, root),
        "twin.open" => crate::twin::open(&a.name, &a.file, root)?,
        "deliver" => json!(crate::deliver::report(&scope())),
        "outer.list" => json!(around::list(&around::folder())),
        "outer.remove" => around::remove(&around::folder(), &a.file).map(|_| Value::Null)?,
        "audit" => crate::audit::run(need()?, help, &a.name)?,
        // В окно вернулись: выгрузку за это время могли обновить.
        "fresh" => json!(root.is_some_and(|r| crate::project::ready(r).is_some())),
        "find" => crate::find::page(need()?, &a.text, &a.name, crate::find::How::parse(&a.kind))?,
        "sense" => crate::sense::page(need()?, &a.text, &a.name, a.kind == "again")?,
        "sense.progress" => crate::sense::progress(),
        "sense.stop" => json!(crate::sense::stop()),
        "ext" => crate::merge::page(need()?, &a.text)?,
        "ext.near" => json!(crate::merge::nearby(need()?)),
        "ext.open" => crate::audit::open(Path::new(&a.text), &a.name)?,
        "ext.preview" => crate::merge::preview(need()?, &a.text, &a.name, &a.kind)?,
        "log.place" => crate::journal::place(need()?, &a.text)?,
        "log.progress" => crate::journal::progress(),
        "log.stop" => json!(crate::journal::stop()),
        "audit.progress" => crate::audit::progress(),
        "audit.stop" => json!(crate::audit::stop()),
        "audit.open" => crate::audit::open(need()?, &a.name)?,
        // Каких функций по тексту не понять.
        "shape" => json!(crate::shape::all(&scope()).iter().map(crate::shape::Want::about).collect::<Vec<_>>()),
        "complete" => scope().complete(at()),
        "hover" => scope().hover(at()),
        "signature" => scope().signature(at()),
        "definition" => scope().definition(at())?,
        "look" => {
            // Имена со скоростью и запросы проверяются независимо, в большом модуле это заметно быстрее вместе.
            let (mut slips, perf, queries) = std::thread::scope(|t| {
                let q = t.spawn(|| translate::slips(&a.text, root));
                let s = scope();
                (s.slips(), perf::report(&s), q.join().unwrap_or_default())
            });
            // Ошибки в запросах: строка, колонка и длина слова в знаках редактора.
            slips.extend(queries.into_iter().map(|x| {
                let col = a.text.lines().nth(x.line).and_then(|l| l.find(&x.word).map(|c| l[..c].encode_utf16().count())).unwrap_or(0);
                (x.line, col, x.word.encode_utf16().count(), x.text)
            }));
            json!({"perf": perf, "slips": slips})
        }
        "query.look" => look(&a.text, dialect(), root),
        "query.format" => json!(query::format(&a.text, dialect())),
        "query.extract" => json!(query::extract(&a.text, a.line)?),
        "query.code" => json!(query::code(&a.text, dialect())),
        "query.literal" => json!(query::literal(&a.text, &a.name)),
        "query.find" => json!(find_query(&a.text, a.line).ok_or("В коде нет текста запроса. Поставьте курсор внутрь запроса")?),
        "query.complete" => {
            let before = &a.text[..at()];
            json!(Scope::new("", help, root, "").complete_query(&a.text, before))
        }
        "query.signature" => Scope::new("", help, root, "").table_signature(&a.text[..at()]),
        "help" => found(help, &a.text),
        "objects" => match (root, meta::names()) {
            (None, Some(n)) => named(&n, &a.text, &a.kind),
            _ => objects(root.ok_or("Подключите базу или укажите в настройках папку с выгрузкой конфигурации в файлы")?, &a.text, &a.kind, &a.name),
        },
        "subsystems" => json!(subsystems(need()?).keys().collect::<Vec<_>>()),
        "object" => object(need()?, &a.kind, &a.name),
        "usage" => usage(need()?, &a.kind, &a.name),
        "register" => {
            let root = need()?;
            let o = meta::object(root, &a.kind, &a.name).ok_or_else(|| format!("{}.{} нет в выгрузке", a.kind, a.name))?;
            register(root, &o, &a.what, &a.doc)?
        }
        _ => return Err(format!("Неизвестная просьба страницы: {what}")),
    })
}

/// Объекты, о составе которых стоит спросить базу: чей это модуль и кто упомянут в коде.
pub fn mentioned(title: &str, text: &str) -> Vec<(String, String)> {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        let names: Vec<&str> = meta::MANAGERS.iter().flat_map(|m| [m.0, m.1]).collect();
        regex::Regex::new(&format!(r"(?i)(?:^|[^\p{{L}}])({})(?:Ссылка|Объект)?[\s.]+([\p{{L}}_][\p{{L}}\p{{N}}_]*)", names.join("|"))).unwrap()
    });
    let mut out: Vec<(String, String)> = vec![];
    let title = if title.starts_with("Внешн") { "" } else { title };
    for c in RE.captures_iter(title).chain(RE.captures_iter(text)) {
        let low = c[1].to_lowercase();
        let Some(m) = meta::MANAGERS.iter().find(|m| m.0.to_lowercase() == low || m.1.to_lowercase() == low) else { continue };
        let one = (m.1.to_owned(), c[2].to_owned());
        if !out.iter().any(|x| x.0 == one.0 && x.1.to_lowercase() == one.1.to_lowercase()) {
            out.push(one);
        }
        if out.len() == 12 {
            break;
        }
    }
    out
}

// ---------- запросы ----------
fn look(text: &str, d: Dialect, root: Option<&Path>) -> Value {
    let mut advice = query::advise(text, d);
    if d == Dialect::OneC {
        let wrong = project::wrong_fields(root, text);
        advice.extend(wrong.into_iter().map(|w| {
            // Ищем строку, где стоит неверное имя.
            let name = regex::Regex::new(r"[\p{L}_][\p{L}\p{N}_.]*").unwrap().find_iter(&w).map(|m| m.as_str().to_owned()).find(|n| n.contains('.') && text.contains(n.as_str()));
            let line = name.and_then(|n| text.lines().position(|l| l.contains(&n))).unwrap_or(0);
            perf::Advice::new(line, 1, "q-field", w, "Такого поля или таблицы нет в выгрузке конфигурации.", "Проверьте имя.")
        }));
        advice.sort_by_key(|a| (a.line, a.level));
    }
    json!({"dialect": d, "title": d.title(), "tree": query::parse(text), "params": query::params(text), "advice": advice})
}

fn find_query(code: &str, line: usize) -> Option<Value> {
    let all = query::in_code(code);
    let best = all.iter().find(|f| f.line <= line && line <= f.end_line).or_else(|| all.iter().min_by_key(|f| f.line.abs_diff(line)))?;
    let col = |at: usize| code[..at].rsplit('\n').next().unwrap_or("").encode_utf16().count();
    let head = code[..best.from].rsplit('\n').next().unwrap_or("");
    let indent: String = code.lines().nth(best.line + 1).filter(|_| best.end_line > best.line).unwrap_or(head).chars().take_while(|c| *c == '\t' || *c == ' ').collect();
    Some(json!({"text": best.text, "joined": best.joined, "from": [best.line, col(best.from)], "to": [best.end_line, col(best.to)], "indent": indent, "count": all.len()}))
}

/// Обработка, которая выполняет запрос в базе и показывает время.
pub fn console(text: &str) -> (Spec, Code) {
    let f = |name: &str, title: &str, kind: &str| Field { name: name.into(), title: title.into(), kind: kind.into(), required: false };
    let mut s = Spec {
        name: "ПроверкаЗапроса".into(),
        title: "Проверка запроса".into(),
        attributes: vec![f("ТекстЗапроса", "Текст запроса", "Строка"), f("ВремяПервого", "Первый запуск, мс", "Число(12,0)"), f("ВремяПовтора", "Повторный запуск, мс", "Число(12,0)"), f("Строк", "Строк в результате", "Число(12,0)"), f("Результат", "Результат, первые 200 строк", "Строка")],
        sections: vec![Section { name: "Параметры".into(), title: "Параметры".into(), columns: vec![f("Имя", "Имя", "Строка(150)"), f("Выражение", "Выражение на языке 1С", "Строка(1000)")] }],
        commands: vec![Command { name: "ЗаполнитьЗапрос".into(), title: "Взять запрос из помощника".into(), ..Default::default() }, Command { name: "ВыполнитьЗапрос".into(), title: "Выполнить".into(), ..Default::default() }],
        ..Default::default()
    };
    s.normalize();
    let rows: String = query::params(text).iter().map(|p| format!("\tНоваяСтрока = Параметры.Добавить();\n\tНоваяСтрока.Имя = \"{p}\";\n\tНоваяСтрока.Выражение = \"{}\";\n", query::value_for(p))).collect();
    let fill = format!("Процедура ЗаполнитьЗапрос() Экспорт\n\n\tТекстЗапроса =\n\t\t{};\n\n\tПараметры.Очистить();\n{rows}\nКонецПроцедуры", query::literal(text, "\t\t"));
    (s, Code { object: vec![fill, RUN.into()], changes: vec![] })
}

const RUN: &str = r#"// Запрос только читает данные. Значения параметров задаёт разработчик, который открыл обработку.
Процедура ВыполнитьЗапрос() Экспорт

	Результат = "";
	Запрос = Новый Запрос(ТекстЗапроса);
	Для Каждого Параметр Из Параметры Цикл
		Если ПустаяСтрока(Параметр.Выражение) Тогда
			Запрос.УстановитьПараметр(Параметр.Имя, Неопределено);
		Иначе
			Запрос.УстановитьПараметр(Параметр.Имя, Вычислить(Параметр.Выражение));
		КонецЕсли;
	КонецЦикла;

	Начало = ТекущаяУниверсальнаяДатаВМиллисекундах();
	Таблица = Запрос.Выполнить().Выгрузить();
	ВремяПервого = ТекущаяУниверсальнаяДатаВМиллисекундах() - Начало;

	Начало = ТекущаяУниверсальнаяДатаВМиллисекундах();
	Таблица = Запрос.Выполнить().Выгрузить();
	ВремяПовтора = ТекущаяУниверсальнаяДатаВМиллисекундах() - Начало;
	Строк = Таблица.Количество();

	Части = Новый Массив;
	Имена = Новый Массив;
	Для Каждого Колонка Из Таблица.Колонки Цикл
		Имена.Добавить(Колонка.Имя);
	КонецЦикла;
	Части.Добавить(СтрСоединить(Имена, " | "));
	Для НомерСтроки = 0 По Мин(Строк, 200) - 1 Цикл
		Значения = Новый Массив;
		Для Каждого Значение Из Таблица[НомерСтроки] Цикл
			Значения.Добавить(Строка(Значение));
		КонецЦикла;
		Части.Добавить(СтрСоединить(Значения, " | "));
	КонецЦикла;
	Результат = СтрСоединить(Части, Символы.ПС);

КонецПроцедуры"#;

// ---------- справка ----------
fn found(help: &Help, q: &str) -> Value {
    let about = help.kind(q.trim()).map(|k| json!({"name": k.name, "en": k.en, "about": k.about}));
    json!({"version": help.version, "kind": about, "list": help.search(q, 120).into_iter().map(|(owner, m)| json!({
        "owner": owner, "name": m.name, "en": m.en, "method": m.method, "about": m.about, "types": m.types, "calls": m.calls, "server": m.server, "client": m.client,
        "params": m.params.iter().map(|p| json!({"name": p.name, "types": p.types, "about": p.about, "optional": p.optional})).collect::<Vec<_>>(),
    })).collect::<Vec<_>>()})
}

// ---------- метаданные ----------
/// Имя вида в XML по папке выгрузки: Catalogs, Catalog.
fn tag(dir: &str) -> String {
    match dir {
        "BusinessProcesses" => "BusinessProcess".into(),
        "FilterCriteria" => "FilterCriterion".into(),
        d if d.starts_with("ChartsOf") => format!("ChartOf{}", &d[8..]),
        d => d.trim_end_matches('s').to_owned(),
    }
}

fn russian(item: &str) -> Option<String> {
    let (t, n) = item.split_once('.')?;
    project::kinds().find(|(d, _)| tag(d) == t).map(|(_, k)| format!("{k}.{n}"))
}

type Tree = BTreeMap<String, Vec<String>>;

static SEEN: Mutex<Option<(PathBuf, Arc<Tree>)>> = Mutex::new(None);

pub fn forget() {
    *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Подсистемы вместе с вложенными: путь и состав.
fn subsystems(root: &Path) -> Arc<Tree> {
    let mut slot = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, t)) = slot.as_ref().filter(|s| s.0 == root) {
        return t.clone();
    }
    let re = regex::Regex::new(r"<xr:Item[^>]*>([^<]+)</xr:Item>").unwrap();
    let mut out = Tree::new();
    let base = root.join("Subsystems");
    for e in walkdir::WalkDir::new(&base).sort_by_file_name().into_iter().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "xml")) {
        let rel = e.path().strip_prefix(&base).unwrap_or(e.path()).with_extension("");
        let names: Vec<String> = rel.iter().map(|p| p.to_string_lossy().into_owned()).filter(|p| p != "Subsystems").collect();
        if names.iter().any(|n| n == "Ext") {
            continue;
        }
        let xml = std::fs::read_to_string(e.path()).unwrap_or_default();
        out.insert(names.join(" / "), re.captures_iter(&xml).filter_map(|c| russian(&c[1])).collect());
    }
    let t = Arc::new(out);
    *slot = Some((root.to_owned(), t.clone()));
    t
}

/// То же, что `objects`, по именам из подключённой базы.
fn named(all: &[[String; 3]], q: &str, kind: &str) -> Value {
    let q = q.trim().to_lowercase();
    let words: Vec<&str> = q.split(|c: char| c.is_whitespace() || c == '.').filter(|w| !w.is_empty()).collect();
    let mut list: Vec<(usize, &[String; 3])> = all.iter().filter(|o| kind.is_empty() || o[0] == kind).filter_map(|o| {
        let (n, t) = (o[1].to_lowercase(), o[2].to_lowercase());
        let line = format!("{} {n} {t}", o[0].to_lowercase());
        words.iter().all(|w| line.contains(w)).then(|| (if n == q { 0 } else if n.starts_with(&q) || t.starts_with(&q) { 1 } else { 2 }, o))
    }).collect();
    list.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1[1].cmp(&b.1[1])));
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    all.iter().for_each(|o| *kinds.entry(&o[0]).or_default() += 1);
    json!({"config": "", "total": list.len(), "kinds": kinds, "list": list.iter().take(300).map(|x| x.1).collect::<Vec<_>>()})
}

fn objects(root: &Path, q: &str, kind: &str, subsystem: &str) -> Value {
    let index = project::index(root);
    let q = q.trim().to_lowercase();
    // «Документ.Заказ» и «заказ докум» ищут одно и то же.
    let words: Vec<&str> = q.split(|c: char| c.is_whitespace() || c == '.').filter(|w| !w.is_empty()).collect();
    let inside = (!subsystem.is_empty()).then(|| {
        let t = subsystems(root);
        t.iter().filter(|(p, _)| *p == subsystem || p.starts_with(&format!("{subsystem} / "))).flat_map(|x| x.1.clone()).collect::<std::collections::HashSet<_>>()
    });
    let mut list: Vec<(usize, &project::Object)> = index.objects.iter()
        .filter(|o| kind.is_empty() || o.kind == kind)
        .filter(|o| inside.as_ref().is_none_or(|s| s.contains(&format!("{}.{}", o.kind, o.name))))
        .filter_map(|o| {
            let (n, t) = (o.name.to_lowercase(), o.title.to_lowercase());
            let all = format!("{} {n} {t}", o.kind.to_lowercase());
            words.iter().all(|w| all.contains(w)).then(|| (if n == q { 0 } else if n.starts_with(&q) || t.starts_with(&q) { 1 } else { 2 }, o))
        })
        .collect();
    list.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    index.objects.iter().for_each(|o| *kinds.entry(o.kind).or_default() += 1);
    json!({"config": index.config, "total": list.len(), "kinds": kinds, "list": list.iter().take(300).map(|(_, o)| json!([o.kind, o.name, o.title])).collect::<Vec<_>>()})
}

fn between<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    xml.split_once(&format!("<{tag}>"))?.1.split_once(&format!("</{tag}>")).map(|x| x.0)
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "xml")).collect();
    out.sort();
    out
}

fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Подписки на события, которые срабатывают для объекта.
fn subscriptions(root: &Path, en: &str, name: &str) -> Vec<Value> {
    files(&root.join("EventSubscriptions")).iter().filter_map(|p| {
        let xml = std::fs::read_to_string(p).ok()?;
        let source = between(&xml, "Source")?;
        let hit = ["Object", "RecordSet", "Manager"].iter().any(|k| source.contains(&format!("{en}{k}.{name}<")) || source.contains(&format!("cfg:{en}{k}<")));
        hit.then(|| json!({"name": stem(p), "event": event(between(&xml, "Event").unwrap_or("")), "handler": between(&xml, "Handler").unwrap_or("").replace("CommonModule.", "")}))
    }).collect()
}

fn event(e: &str) -> &str {
    match e {
        "BeforeWrite" => "ПередЗаписью",
        "OnWrite" => "ПриЗаписи",
        "BeforeDelete" => "ПередУдалением",
        "Posting" => "ОбработкаПроведения",
        "UndoPosting" => "ОбработкаУдаленияПроведения",
        "Filling" => "ОбработкаЗаполнения",
        "FillCheckProcessing" => "ОбработкаПроверкиЗаполнения",
        "OnCopy" => "ПриКопировании",
        "OnSetNewNumber" => "ПриУстановкеНовогоНомера",
        "OnSetNewCode" => "ПриУстановкеНовогоКода",
        "FormGetProcessing" => "ОбработкаПолученияФормы",
        "ChoiceDataGetProcessing" => "ОбработкаПолученияДанныхВыбора",
        "PresentationGetProcessing" => "ОбработкаПолученияПредставления",
        "PresentationFieldsGetProcessing" => "ОбработкаПолученияПолейПредставления",
        e => e,
    }
}

/// Какие роли что разрешают делать с объектом.
fn rights(root: &Path, full: &str) -> Vec<Value> {
    let re = regex::Regex::new(r"(?s)<right>\s*<name>([^<]+)</name>\s*<value>true</value>(.*?)</right>").unwrap();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root.join("Roles")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    dirs.iter().filter_map(|d| {
        let xml = std::fs::read_to_string(d.join("Ext/Rights.xml")).ok()?;
        let body = xml.split_once(&format!("<name>{full}</name>"))?.1.split("</object>").next()?;
        let mut limited = false;
        let list: Vec<&str> = re.captures_iter(body).map(|c| {
            limited |= c[2].contains("restrictionByCondition");
            match c.get(1).unwrap().as_str() {
                "Read" => "Чтение",
                "Insert" => "Добавление",
                "Update" => "Изменение",
                "Delete" => "Удаление",
                "Posting" => "Проведение",
                "UndoPosting" => "Отмена проведения",
                "View" => "Просмотр",
                "Edit" => "Редактирование",
                "InteractiveInsert" => "Интерактивное добавление",
                "InteractiveDelete" => "Интерактивное удаление",
                "InteractivePosting" => "Интерактивное проведение",
                "InputByString" => "Ввод по строке",
                "Use" => "Использование",
                // Остальные права уточняют эти, в списке они только мешают.
                _ => "",
            }
        }).filter(|r| !r.is_empty()).collect();
        (!list.is_empty()).then(|| json!({"role": d.file_name().map(|n| n.to_string_lossy()), "rights": list, "limited": limited}))
    }).collect()
}

fn object(root: &Path, kind: &str, name: &str) -> Value {
    let full = format!("{kind}.{name}");
    let inside: Vec<String> = subsystems(root).iter().filter(|(_, l)| l.contains(&full)).map(|x| x.0.clone()).collect();
    let en = project::dir_of(kind).map(tag).unwrap_or_default();
    let Some(o) = meta::object(root, kind, name) else {
        let safe = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
        let xml = project::dir_of(kind).filter(|_| safe).and_then(|d| std::fs::read_to_string(root.join(d).join(format!("{name}.xml"))).ok()).unwrap_or_default();
        let mut rows = vec![];
        let mut row = |t: &str, v: String| if !v.is_empty() { rows.push(json!([t, v])) };
        let yes = |t: &str| if between(&xml, t) == Some("true") { "да" } else { "нет" }.to_owned();
        match kind {
            "РегламентноеЗадание" => {
                row("Метод", between(&xml, "MethodName").unwrap_or("").replace("CommonModule.", ""));
                row("Используется", yes("Use"));
                row("Предопределённое", yes("Predefined"));
            }
            "ПодпискаНаСобытие" => {
                row("Событие", event(between(&xml, "Event").unwrap_or("")).to_owned());
                row("Обработчик", between(&xml, "Handler").unwrap_or("").replace("CommonModule.", ""));
                let sources: Vec<String> = regex::Regex::new(r"<v8:Type(?:Set)?>(?:cfg:)?([^<]+)<").unwrap().captures_iter(&xml).map(|c| c[1].to_owned()).collect();
                row("Источников", sources.len().to_string());
            }
            "ОбщийМодуль" => {
                for (t, k) in [("Сервер", "Server"), ("Вызов сервера", "ServerCall"), ("Клиент", "ClientManagedApplication"), ("Глобальный", "Global"), ("Привилегированный", "Privileged")] {
                    row(t, yes(k));
                }
            }
            _ => {}
        }
        let exports = if kind == "ОбщийМодуль" { meta::module(root, name).unwrap_or_default() } else { Default::default() };
        return json!({"kind": kind, "name": name, "rows": rows, "exports": *exports, "subsystems": inside});
    };
    let tables: Vec<Value> = meta::virtual_tables(&o).into_iter().map(|(n, a)| json!({"name": n, "args": a})).collect();
    let mut v = json!(*o);
    v["tables"] = json!(tables);
    v["subsystems"] = json!(inside);
    v["subscriptions"] = json!(subscriptions(root, &en, &o.name));
    v["rights"] = json!(rights(root, &format!("{en}.{}", o.name)));
    v["actions"] = json!(actions(&o).iter().map(|a| json!([a.0, a.1])).collect::<Vec<_>>());
    if o.kind.starts_with("Регистр") {
        // Документы, которые пишут в регистр: для них строим движения.
        let me = format!("{}.{}", o.kind, o.name);
        let index = project::index(root);
        v["documents"] = json!(index.objects.iter().filter(|d| d.kind == "Документ").filter(|d| meta::object(root, "Документ", &d.name).is_some_and(|d| d.moves.contains(&me))).map(|d| d.name.clone()).collect::<Vec<_>>());
    }
    v
}

/// Где в модулях и описаниях упоминается объект. Большую выгрузку читаем в несколько потоков.
fn usage(root: &Path, kind: &str, name: &str) -> Value {
    const MAX: usize = 400;
    let en = project::dir_of(kind).map(tag).unwrap_or_default();
    let many = meta::MANAGERS.iter().find(|m| m.1 == kind).map_or(kind, |m| m.0);
    let n = regex::escape(name);
    let start = if kind == "ОбщийМодуль" { format!(r"(?i)(?:^|[^\p{{L}}\p{{N}}_.]){n}\.") } else { format!(r"(?i)(?:{many}|{kind}\p{{L}}*|Движения)\.{n}(?:[^\p{{L}}\p{{N}}_]|$)") };
    let (code, xml) = (regex::Regex::new(&start).unwrap(), regex::Regex::new(&format!(r"{en}\p{{L}}*\.{n}(?:[^\p{{L}}\p{{N}}_]|$)")).unwrap());
    let all: Vec<PathBuf> = walkdir::WalkDir::new(root).into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| e.into_path()).filter(|p| p.extension().is_some_and(|x| x == "bsl" || x == "xml")).collect();
    let (next, stop) = (std::sync::atomic::AtomicUsize::new(0), Instant::now() + Duration::from_secs(40));
    let hits = Mutex::new(vec![]);
    let own = project::dir_of(kind).map(|d| format!("{d}/{name}")).unwrap_or_default();
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2)).min(6);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(p) = all.get(i).filter(|_| Instant::now() < stop) else { return };
                let rel = p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");
                let bsl = rel.ends_with(".bsl");
                // Собственное описание объекта состоит из его же имени.
                if !bsl && (rel == format!("{own}.xml") || rel.starts_with(&format!("{own}/"))) {
                    continue;
                }
                let Ok(text) = project::read(p) else { continue };
                let re = if bsl { &code } else { &xml };
                if !re.is_match(&text) {
                    continue;
                }
                let found: Vec<(usize, String)> = text.lines().enumerate().filter(|(_, l)| re.is_match(l) && !(bsl && l.trim_start().starts_with("//"))).take(if bsl { 40 } else { 1 }).map(|(i, l)| (i + 1, l.trim().chars().take(200).collect())).collect();
                hits.lock().unwrap().extend(found.into_iter().map(|(l, t)| (!bsl, rel.clone(), l, if bsl { t } else { "Описание метаданных".into() })));
            });
        }
    });
    let mut list = hits.into_inner().unwrap();
    list.sort();
    let total = list.len();
    json!({"total": total, "partial": Instant::now() >= stop, "list": list.into_iter().take(MAX).map(|(_, f, l, t)| json!([f, l, t])).collect::<Vec<_>>()})
}

// ---------- регистры ----------
/// Что умеем написать для объекта: ключ и название.
fn actions(o: &Object) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    for (t, _) in meta::virtual_tables(o) {
        out.push(match t {
            "Остатки" => ("Остатки", "Остатки на дату"),
            "Обороты" => ("Обороты", "Обороты за период"),
            "ОстаткиИОбороты" => ("ОстаткиИОбороты", "Остатки и обороты"),
            "СрезПоследних" => ("СрезПоследних", "Срез последних"),
            "СрезПервых" => ("СрезПервых", "Срез первых"),
            _ => ("ДвиженияССубконто", "Проводки с субконто"),
        });
    }
    out.push(("Выборка", "Запрос к таблице"));
    if o.kind.starts_with("Регистр") {
        if o.recorder {
            out.push(("Движения", "Движения документа"));
            if o.kind == "РегистрНакопления" && o.balance {
                out.push(("Контроль", "Контроль остатков при проведении"));
            }
        }
        out.push(("Набор", "Набор записей"));
        if o.kind == "РегистрСведений" && !o.recorder {
            out.push(("Менеджер", "Менеджер записи"));
        }
    }
    out
}

fn register(root: &Path, o: &Object, what: &str, doc: &str) -> Result<Value, String> {
    if !actions(o).iter().any(|a| a.0 == what) {
        return Err(format!("Для {}.{} это не подходит", o.kind, o.name));
    }
    let full = format!("{}.{}", o.kind, o.name);
    let many = meta::MANAGERS.iter().find(|m| m.1 == o.kind).map_or("", |m| m.0);
    let filter = o.dims.first().map(|d| d.name.clone());
    if !["Движения", "Контроль", "Набор", "Менеджер"].contains(&what) {
        let virt = what != "Выборка";
        let path = if virt { format!("{full}.{what}") } else { full.clone() };
        let alias = if virt { what.to_owned() } else { o.name.clone() };
        let args = meta::virtual_tables(o).into_iter().find(|t| t.0 == what).map(|t| t.1).unwrap_or(&[]);
        let call: Vec<String> = args.iter().map(|a| match *a {
            "Период" => "&Период".into(),
            "НачалоПериода" => "&НачалоПериода".into(),
            "КонецПериода" => "&КонецПериода".into(),
            "УсловиеСчета" => "Счет В ИЕРАРХИИ (&Счет)".into(),
            "Условие" if what != "ДвиженияССубконто" => filter.as_ref().map(|f| format!("{f} В (&{f})")).unwrap_or_default(),
            _ => String::new(),
        }).collect();
        let call = call.join(", ").trim_end_matches([',', ' ']).to_owned();
        // Период у оборотов появляется, только если задана периодичность.
        let fields: Vec<Attr> = meta::table(root, &path).into_iter().filter(|f| !(virt && what.contains("борот") && f.name == "Период") && !f.types.iter().any(|t| t.contains("ТабличнаяЧасть"))).collect();
        if fields.is_empty() {
            return Err("В описании объекта нет полей".into());
        }
        let mut q = format!("ВЫБРАТЬ\n{}\nИЗ\n\t{path}{} КАК {alias}", fields.iter().map(|f| format!("\t{alias}.{0} КАК {0}", f.name)).collect::<Vec<_>>().join(",\n"), if virt { format!("({call})") } else { String::new() });
        if !virt {
            let has = |n: &str| fields.iter().any(|f| f.name == n);
            let period = if has("Период") { Some("Период") } else if has("Дата") { Some("Дата") } else { None };
            q.push_str(&match (period, &filter) {
                (Some(p), _) => format!("\nГДЕ\n\t{alias}.{p} МЕЖДУ &НачалоПериода И &КонецПериода"),
                (None, Some(f)) => format!("\nГДЕ\n\t{alias}.{f} = &{f}"),
                _ if has("ПометкаУдаления") => format!("\nГДЕ\n\tНЕ {alias}.ПометкаУдаления"),
                _ => String::new(),
            });
        }
        return Ok(json!({"query": q, "code": query::code(&q, Dialect::OneC)}));
    }
    // Откуда брать значения: табличная часть, где совпало больше всего имён, затем реквизиты документа.
    let d = meta::object(root, "Документ", doc);
    let wanted: Vec<&Attr> = o.dims.iter().chain(&o.res).chain(&o.attrs).collect();
    let part = d.as_ref().and_then(|d| d.sections.iter().max_by_key(|s| s.attrs.iter().filter(|a| wanted.iter().any(|w| w.name == a.name)).count()));
    let row = "ТекущаяСтрока";
    let value = |a: &Attr| -> Option<String> {
        if part.is_some_and(|s| s.attrs.iter().any(|x| x.name == a.name)) {
            return Some(format!("{row}.{}", a.name));
        }
        let d = d.as_ref()?;
        if d.attrs.iter().any(|x| x.name == a.name) {
            return Some(a.name.clone());
        }
        // Имена разные, но тип ссылки один и он единственный.
        let same: Vec<String> = part.iter().flat_map(|s| &s.attrs).map(|x| (format!("{row}.{}", x.name), x)).chain(d.attrs.iter().map(|x| (x.name.clone(), x))).filter(|(_, x)| a.types.len() == 1 && a.types[0].contains("Ссылка") && x.types == a.types).map(|x| x.0).collect();
        if let [one] = &same[..] { Some(one.clone()) } else { None }
    };
    let section = part.map_or("Товары", |s| &s.name);
    let code = match what {
        "Движения" => {
            let mut c = format!("Движения.{0}.Записывать = Истина;\nДля Каждого {row} Из {section} Цикл\n\n\tДвижение = Движения.{0}.Добавить();\n", o.name);
            if o.kind == "РегистрНакопления" && o.balance {
                c.push_str("\tДвижение.ВидДвижения = ВидДвиженияНакопления.Расход;\n");
            }
            c.push_str("\tДвижение.Период = Дата;\n");
            for a in wanted {
                c.push_str(&match value(a) {
                    Some(v) => format!("\tДвижение.{} = {v};\n", a.name),
                    None => format!("\t// Заполните: Движение.{}, тип {}\n", a.name, a.types.join(", ")),
                });
            }
            c + "\nКонецЦикла;\n"
        }
        "Контроль" => {
            let d = d.as_ref().ok_or("Выберите документ, для которого нужен контроль остатков")?;
            let known: Vec<(&Attr, String)> = o.dims.iter().filter_map(|a| {
                let v = value(a)?;
                Some((a, v.strip_prefix(&format!("{row}.")).map_or(format!("Ссылка.{v}"), str::to_owned)))
            }).collect();
            if known.is_empty() {
                return Err(format!("В документе {} нет реквизитов, похожих на измерения регистра", d.name));
            }
            let names: Vec<&str> = known.iter().map(|k| k.0.name.as_str()).collect();
            let list = if names.len() == 1 { names[0].to_owned() } else { format!("({})", names.join(", ")) };
            let res = o.res.first().ok_or("У регистра нет ресурсов")?;
            let q = format!(
                "ВЫБРАТЬ\n{},\n\tОстатки.{r}Остаток КАК {r}Остаток\nИЗ\n\tРегистрНакопления.{}.Остатки(\n\t\t\t,\n\t\t\t{list} В\n\t\t\t\t(ВЫБРАТЬ\n{}\n\t\t\t\tИЗ\n\t\t\t\t\tДокумент.{}.{section} КАК Таблица\n\t\t\t\tГДЕ\n\t\t\t\t\tТаблица.Ссылка = &Ссылка)) КАК Остатки\nГДЕ\n\tОстатки.{r}Остаток < 0",
                names.iter().map(|n| format!("\tОстатки.{n} КАК {n}")).collect::<Vec<_>>().join(",\n"), o.name, known.iter().map(|k| format!("\t\t\t\t\tТаблица.{}", k.1)).collect::<Vec<_>>().join(",\n"), d.name, r = res.name
            );
            format!(
                "// Движения записываем сразу: остатки проверяем уже с ними.\nДвижения.{0}.БлокироватьДляИзменения = Истина;\nДвижения.Записать();\n\nЗапрос = Новый Запрос;\nЗапрос.Текст =\n\t{1};\nЗапрос.УстановитьПараметр(\"Ссылка\", Ссылка);\n\nРезультатЗапроса = Запрос.Выполнить();\nЕсли Не РезультатЗапроса.Пустой() Тогда\n\tОтказ = Истина;\n\tВыборка = РезультатЗапроса.Выбрать();\n\tПока Выборка.Следующий() Цикл\n\t\tСообщение = Новый СообщениеПользователю;\n\t\tСообщение.Текст = СтрШаблон(\"Не хватает: %1, количество %2\", Выборка.{2}, -Выборка.{3}Остаток);\n\t\tСообщение.Сообщить();\n\tКонецЦикла;\nКонецЕсли;\n",
                o.name, query::literal(&q, "\t"), names[0], res.name
            )
        }
        "Набор" => {
            let key: Vec<String> = if o.recorder { vec!["Регистратор".into()] } else { o.dims.iter().map(|d| d.name.clone()).collect() };
            let mut c = format!("НаборЗаписей = {many}.{}.СоздатьНаборЗаписей();\n", o.name);
            key.iter().for_each(|k| c.push_str(&format!("НаборЗаписей.Отбор.{k}.Установить({});\n", if k == "Регистратор" { "Ссылка" } else { k })));
            c.push_str("НаборЗаписей.Прочитать();\n\nЗапись = НаборЗаписей.Добавить();\n");
            if o.recorder || o.periodic {
                c.push_str("Запись.Период = ТекущаяДатаСеанса();\n");
            }
            wanted.iter().for_each(|a| c.push_str(&format!("Запись.{0} = {0};\n", a.name)));
            c + "\n// Запись заменит в регистре все строки с этим отбором.\nНаборЗаписей.Записать();\n"
        }
        _ => {
            let mut c = format!("МенеджерЗаписи = {many}.{}.СоздатьМенеджерЗаписи();\n", o.name);
            if o.periodic {
                c.push_str("МенеджерЗаписи.Период = ТекущаяДатаСеанса();\n");
            }
            wanted.iter().for_each(|a| c.push_str(&format!("МенеджерЗаписи.{0} = {0};\n", a.name)));
            c + "МенеджерЗаписи.Записать();\n"
        }
    };
    Ok(json!({"code": code}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::help::tests::small;

    fn ask(root: &Path, what: &str, a: Value) -> Result<Value, String> {
        call(what, &serde_json::from_value(a).unwrap(), Some(root), &small())
    }

    #[test]
    fn writes_register_code() {
        let _alone = meta::tests::alone();
        let root = meta::tests::sample("reg");
        let r = |what: &str, doc: &str| ask(&root, "register", json!({"kind": "РегистрНакопления", "name": "Запасы", "what": what, "doc": doc})).unwrap();
        let q = r("Остатки", "")["query"].as_str().unwrap().to_owned();
        assert_eq!(q, "ВЫБРАТЬ\n\tОстатки.Номенклатура КАК Номенклатура,\n\tОстатки.Склад КАК Склад,\n\tОстатки.КоличествоОстаток КАК КоличествоОстаток\nИЗ\n\tРегистрНакопления.Запасы.Остатки(&Период, Номенклатура В (&Номенклатура)) КАК Остатки");
        assert!(query::advise(&q, Dialect::OneC).is_empty());
        let c = r("Движения", "Заказ")["code"].as_str().unwrap().to_owned();
        assert!(c.contains("Из Товары Цикл") && c.contains("Движение.Номенклатура = ТекущаяСтрока.Номенклатура;") && c.contains("// Заполните: Движение.Склад, тип СправочникСсылка.Склады"), "{c}");
        let c = r("Контроль", "Заказ")["code"].as_str().unwrap().to_owned();
        assert!(c.contains("|\t\t\tНоменклатура В") && c.contains("Документ.Заказ.Товары КАК Таблица"), "{c}");
        assert!(ask(&root, "register", json!({"kind": "РегистрНакопления", "name": "Запасы", "what": "Менеджер"})).is_err());
        let c = ask(&root, "register", json!({"kind": "РегистрСведений", "name": "Цены", "what": "Менеджер"})).unwrap()["code"].as_str().unwrap().to_owned();
        assert!(c.contains("РегистрыСведений.Цены.СоздатьМенеджерЗаписи()") && c.contains("МенеджерЗаписи.Цена = Цена;"), "{c}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn describes_objects() {
        let _alone = meta::tests::alone();
        let root = meta::tests::sample("tools");
        let put = |p: &str, t: &str| {
            std::fs::create_dir_all(root.join(p).parent().unwrap()).unwrap();
            std::fs::write(root.join(p), t).unwrap();
        };
        put("Subsystems/Продажи.xml", "<xr:Item xsi:type=\"xr:MDObjectRef\">Document.Заказ</xr:Item>");
        put("Subsystems/Продажи/Subsystems/Цены.xml", "<xr:Item xsi:type=\"xr:MDObjectRef\">InformationRegister.Цены</xr:Item>");
        put("EventSubscriptions/Следить.xml", "<Source><v8:Type>cfg:DocumentObject.Заказ</v8:Type></Source><Event>BeforeWrite</Event><Handler>CommonModule.Курсы.Своя</Handler>");
        put("Roles/Менеджер/Ext/Rights.xml", "<object><name>Document.Заказ</name><right><name>Read</name><value>true</value></right><right><name>Delete</name><value>false</value></right></object>");
        put("CommonModules/Цены/Ext/Module.bsl", "Процедура А()\n\tБ = Документы.Заказ.Выбрать();\n\t// Документы.Заказ\n\tВ = Документы.ЗаказПокупателя;\nКонецПроцедуры");
        let l = |a: Value| ask(&root, "objects", a).unwrap()["list"].clone();
        assert_eq!(l(json!({"text": "Документ.Заказ"})), json!([["Документ", "Заказ", ""]]));
        assert_eq!(l(json!({"name": "Продажи"})), json!([["Документ", "Заказ", ""], ["РегистрСведений", "Цены", ""]]));
        let o = ask(&root, "object", json!({"kind": "Документ", "name": "Заказ"})).unwrap();
        assert_eq!((&o["subsystems"], &o["subscriptions"][0]["event"], &o["rights"][0]["rights"]), (&json!(["Продажи"]), &json!("ПередЗаписью"), &json!(["Чтение"])));
        let r = ask(&root, "object", json!({"kind": "РегистрНакопления", "name": "Запасы"})).unwrap();
        assert_eq!(r["documents"], json!(["Заказ"]));
        let u = ask(&root, "usage", json!({"kind": "Документ", "name": "Заказ"})).unwrap();
        let bsl: Vec<&Value> = u["list"].as_array().unwrap().iter().filter(|x| x[0].as_str().unwrap().ends_with(".bsl")).collect();
        assert_eq!(bsl.len(), 1, "{u}");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// О каких объектах спросить базу: свой и упомянутые в коде, каждый один раз.
    #[test]
    fn finds_mentioned() {
        let m = |t: &str, c: &str| mentioned(t, c).into_iter().map(|x| format!("{}.{}", x.0, x.1)).collect::<Vec<_>>();
        let code = "С = Справочники.Склады.ПустаяСсылка();\nЗ = \"ВЫБРАТЬ * ИЗ РегистрСведений.Цены КАК Ц, Справочник.Склады\";\nТ = Тип(\"ДокументСсылка.Заказ\");\nМоиСправочники.Нет;";
        assert_eq!(m("Документ Заказ: Модуль объекта", code), ["Документ.Заказ", "Справочник.Склады", "РегистрСведений.Цены"]);
        assert!(m("Внешняя обработка Пополнение", "").is_empty());
    }

    #[test]
    fn query_answers() {
        let _alone = meta::tests::alone();
        let root = meta::tests::sample("qt");
        let v = ask(&root, "query.look", json!({"text": "SELECT TOP 5 a FROM t WHERE b = @x"})).unwrap();
        assert_eq!((&v["dialect"], &v["params"]), (&json!("mssql"), &json!(["x"])));
        let code = "А = 1;\nЗ.Текст =\n\t\"ВЫБРАТЬ\n\t|\t1\";";
        let f = ask(&root, "query.find", json!({"text": code, "line": 3})).unwrap();
        assert_eq!((&f["text"], &f["from"], &f["indent"]), (&json!("ВЫБРАТЬ\n\t1"), &json!([2, 1]), &json!("\t")));
        let (s, c) = console("ВЫБРАТЬ 1 ГДЕ &Дата > 1");
        assert!(c.object[0].contains("НоваяСтрока.Имя = \"Дата\"") && c.object[0].starts_with(&crate::onec::method_head(&s.commands[0])), "{}", c.object[0]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Страница панели в обычном браузере, отвечает настоящий код. AI1C_STUB: сценарий вместо программы,
    /// AI1C_DUMP: папка выгрузки. Работает, пока не остановят.
    #[test]
    #[ignore]
    fn page_in_browser() {
        use std::io::{Read, Write};
        let root = std::env::var("AI1C_DUMP").map(PathBuf::from).unwrap_or_else(|_| meta::tests::sample("page"));
        let stub = std::env::var("AI1C_STUB").unwrap();
        crate::help::load(&crate::onec::platform(None).unwrap(), &std::env::temp_dir()).unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:8791").unwrap();
        for s in server.incoming().flatten() {
            let (root, stub) = (root.clone(), stub.clone());
            std::thread::spawn(move || {
                let mut s = s;
                let (mut got, mut buf) = (vec![], [0u8; 65536]);
                let (head, body) = loop {
                    let n = s.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    got.extend_from_slice(&buf[..n]);
                    let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let head = String::from_utf8_lossy(&got[..at]).into_owned();
                    let len = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse().ok())).unwrap_or(0);
                    if got.len() >= at + 4 + len {
                        break (head, got[at + 4..].to_vec());
                    }
                };
                let path = head.split_whitespace().nth(1).unwrap_or("/").split('?').next().unwrap_or("/").to_owned();
                if path == "/quit" {
                    std::process::exit(0);
                }
                let (kind, out) = if path == "/call" {
                    let m: Value = serde_json::from_slice(&body).unwrap();
                    let r = call(m["what"].as_str().unwrap(), &serde_json::from_value(m["arg"].clone()).unwrap(), Some(&root), &crate::help::ready().unwrap());
                    ("application/json".to_owned(), serde_json::to_vec(&r.map_or_else(|e| json!({"error": e}), |v| json!({"value": v}))).unwrap())
                } else if path == "/stub.js" {
                    ("text/javascript; charset=utf-8".into(), std::fs::read(stub).unwrap())
                } else {
                    let (kind, embedded) = crate::window::file(&path).unwrap_or(("text/plain", b""));
                    let disk = Path::new("assets/editor").join(if path == "/" { "index.html" } else { &path[1..] });
                    let data = std::fs::read(disk).unwrap_or(embedded.to_vec());
                    let html = kind.starts_with("text/html");
                    (kind.into(), if html { String::from_utf8(data).unwrap().replace("<script src=\"/icons.js\">", "<script src=\"/stub.js\"></script><script src=\"/icons.js\">").into_bytes() } else { data })
                };
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", out.len());
                let _ = s.write_all(&out);
            });
        }
    }

    /// Нужна установленная 1С: AI1C_OUT=папка, запуск с --ignored.
    #[test]
    #[ignore]
    fn real_console() {
        let out = PathBuf::from(std::env::var("AI1C_OUT").unwrap());
        let (s, c) = console("ВЫБРАТЬ\n\tИСТИНА КАК Поле\nГДЕ\n\t&Дата > ДАТАВРЕМЯ(2020, 1, 1)");
        crate::onec::build(&crate::onec::platform(None).unwrap(), &out.join("work"), &s, &c, &out.join("Консоль.epf")).unwrap();
    }
}
