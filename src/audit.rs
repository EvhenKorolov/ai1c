//! Проверка всей выгрузки: ошибки, медленные места и методы, которые нигде не упоминаются.
use crate::help::Help;
use crate::types::{K, Scope};
use crate::{perf, project, risk, translate};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

/// Больше строк на странице не прочитать, а посчитаны они все.
const MAX: usize = 1500;

#[derive(Clone, Debug, PartialEq)]
struct Row {
    kind: &'static str,
    title: String,
    path: String,
    line: usize,
    level: u8,
    text: String,
    method: String,
}

#[derive(Default)]
struct Found {
    rows: Vec<Row>,
    /// Методы, которых не видно в своём модуле: искать нужно по всей выгрузке.
    asked: Vec<(Row, String, bool)>,
    /// Слова кода и слова внутри строк.
    words: HashMap<String, u32>,
    texts: HashSet<String>,
    /// Обработчики, названные в описаниях форм, заданий и подписок.
    handlers: HashSet<String>,
    /// Модули, которые не удалось прочитать или разобрать.
    failed: usize,
}

static DONE: AtomicUsize = AtomicUsize::new(0);
static ALL: AtomicUsize = AtomicUsize::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
/// Последний отчёт целиком: его сохраняют в таблицу.
static LAST: Mutex<Vec<Row>> = Mutex::new(vec![]);

pub fn progress() -> Value {
    json!([DONE.load(SeqCst), ALL.load(SeqCst), BUSY.load(SeqCst)])
}

pub fn stop() {
    STOP.store(true, SeqCst);
}

/// Обработчики, которые платформа и стандартные библиотеки вызывают по имени.
const KNOWN: &[&str] = &[
    "обработкапроведения", "обработкаудаленияпроведения", "обработказаполнения", "обработкапроверкизаполнения", "передзаписью", "призаписи", "передудалением", "прикопировании", "приустановкеновогономера", "приустановкеновогокода", "обработкакоманды",
    "обработкаполученияданныхвыбора", "обработкаполученияформы", "обработкаполученияполейпредставления", "обработкаполученияпредставления", "прикомпоновкерезультата", "передначаломработысистемы", "приначалеработысистемы", "передзавершениемработысистемы", "призавершенииработысистемы",
    "обработкавнешнегособытия", "установкапараметровсеанса", "сведенияовнешнейобработке", "выполнитькоманду", "печать", "приотправкеданныхподчиненному", "приотправкеданныхглавному", "приполученииданныхотподчиненного", "приполученииданныхотглавного",
    "обработказагрузкинастроек", "обработкасохранениянастроек", "обработкаудалениянастроек", "обработкаполученияописаниянастроек", "передвыполнением", "привыполнении", "обработкапереходаистории", "обработкаотображенияошибки", "обработкапроверкивыполнения", "обработкаинтерактивнойактивации", "передвыполнениеминтерактивно", "передсозданиемвложенныхбизнеспроцессов", "присозданиивложенногобизнеспроцесса", "передсозданиемзадач", "присозданиизадачи", "призавершении", "передстартом",
    "beforewrite", "onwrite", "filling", "posting", "undoposting", "fillcheckprocessing", "beforedelete", "oncopy", "commandprocessing", "onstart", "beforestart", "onexit", "beforeexit", "sessionparameterssetting",
];

/// Понятное название модуля по месту файла в выгрузке.
pub fn title(rel: &str) -> String {
    let p: Vec<&str> = rel.split('/').collect();
    let file = match p.last().copied().unwrap_or("") {
        "ObjectModule.bsl" => "Модуль объекта",
        "ManagerModule.bsl" => "Модуль менеджера",
        "RecordSetModule.bsl" => "Модуль набора записей",
        "ValueManagerModule.bsl" => "Модуль менеджера значения",
        "CommandModule.bsl" => "Модуль команды",
        "ManagedApplicationModule.bsl" => return "Модуль приложения".into(),
        "OrdinaryApplicationModule.bsl" => return "Модуль обычного приложения".into(),
        "SessionModule.bsl" => return "Модуль сеанса".into(),
        "ExternalConnectionModule.bsl" => return "Модуль внешнего соединения".into(),
        _ => "Модуль",
    };
    let (Some(dir), Some(name)) = (p.first(), p.get(1)) else { return rel.into() };
    let Some((_, kind)) = project::kinds().find(|k| k.0 == *dir) else { return rel.into() };
    match (kind, p.get(2).copied(), p.get(3)) {
        ("ОбщийМодуль", ..) => format!("Общий модуль {name}"),
        (_, Some("Forms"), Some(f)) => format!("{kind} {name}: Форма {f}"),
        (_, Some("Commands"), Some(c)) => format!("{kind} {name}: Команда {c}"),
        _ => format!("{kind} {name}: {file}"),
    }
}

/// Имена обработчиков из описания в XML и вызовы из выражений компоновки.
fn handlers(xml: &str, out: &mut HashSet<String>) {
    static RE: std::sync::LazyLock<[regex::Regex; 2]> = std::sync::LazyLock::new(|| [regex::Regex::new(r">\s*(?:[\p{L}\p{N}_]+\.)*([\p{L}\p{N}_]+)\s*</(?:\w+:)?(?:Event|Action|Handler|MethodName|ProcedureName)>").unwrap(), regex::Regex::new(r"([\p{L}_][\p{L}\p{N}_]*)\s*\(").unwrap()]);
    out.extend(RE[0].captures_iter(xml).map(|c| c[1].to_lowercase()));
    if xml.contains("DataCompositionSchema") {
        out.extend(RE[1].captures_iter(xml).map(|c| c[1].to_lowercase()));
    }
}

fn module(root: &Path, rel: &str, help: &Help, f: &mut Found) -> Result<(), String> {
    let text = project::read(&root.join(rel))?.replace('\r', "");
    let title = title(rel);
    let s = Scope::new(&text, help, Some(root), &title).with_index(project::index(root));
    let inside = |line: usize| s.methods.iter().find(|m| (m.line..=m.end_line).contains(&line)).map_or(String::new(), |m| m.name.clone());
    let row = |kind, line, level, text: String| Row { kind, title: title.clone(), path: rel.into(), line, level, text, method: inside(line) };
    let mut rows: Vec<Row> = s.slips().into_iter().map(|x| row("error", x.0, 1, x.3)).collect();
    rows.extend(translate::slips(&text, Some(root)).into_iter().map(|x| row("error", x.line, 1, x.text)));
    rows.extend(perf::report(&s).list.into_iter().filter(|a| a.level < 3).map(|a| row("slow", a.line, a.level, a.title)));
    rows.extend(risk::find(&s).into_iter().map(|(line, level, text)| row("risk", line, level, text)));
    // Слова считаем вместе с объявлениями: у забытого метода имя встречается один раз.
    let mut own: HashMap<&str, u32> = HashMap::new();
    let mut texts = HashSet::new();
    for t in &s.toks {
        match t.k {
            K::Word => *own.entry(t.low.as_str()).or_default() += 1,
            K::Text => texts.extend(text[t.at..t.end].split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| w.len() > 3 && !w.starts_with(|c: char| c.is_ascii_digit())).map(str::to_lowercase)),
            _ => {}
        }
    }
    let mut form = HashSet::new();
    if let Some(p) = rel.strip_suffix("/Form/Module.bsl")
        && let Ok(xml) = project::read(&root.join(format!("{p}/Form.xml")))
    {
        handlers(&xml, &mut form);
    }
    for m in &s.methods {
        let low = m.name.to_lowercase();
        let hooked = ["перед", "после", "вместо", "изменениеиконтроль", "before", "after", "around", "changeandvalidate"].iter().any(|h| m.directive.trim_start_matches('&').starts_with(h));
        if m.name.is_empty() || hooked || KNOWN.contains(&low.as_str()) || low.starts_with("подключаемый_") || low.starts_with("attachable_") || form.contains(&low) || texts.contains(&low) || own.get(low.as_str()).is_some_and(|n| *n > 1) {
            continue;
        }
        let export = s.toks[m.from..m.body.min(s.toks.len()).max(m.from)].iter().any(|t| t.low == "экспорт" || t.low == "export");
        let what = if m.function { "Функция" } else { "Процедура" };
        let text = format!("{what} {} нигде не упоминается{}", m.name, if export { ", хотя она экспортная" } else { "" });
        f.asked.push((Row { method: m.name.clone(), ..row("unused", m.line, if export { 2 } else { 1 }, text) }, low, export));
    }
    for (w, n) in own {
        *f.words.entry(w.to_owned()).or_default() += n;
    }
    f.texts.extend(texts);
    f.rows.extend(rows);
    Ok(())
}

/// Проверить всю выгрузку или объекты, в пути к которым есть `only`. Идёт минуты: страница спрашивает о ходе отдельно.
pub fn run(root: &Path, help: &Help, only: &str) -> Result<Value, String> {
    if BUSY.swap(true, SeqCst) {
        return Err("Проверка уже идёт".into());
    }
    struct Free;
    impl Drop for Free {
        fn drop(&mut self) {
            BUSY.store(false, SeqCst);
        }
    }
    let _free = Free;
    STOP.store(false, SeqCst);
    DONE.store(0, SeqCst);
    ALL.store(0, SeqCst);
    let root = &project::resolve(root, "")?;
    let begun = std::time::Instant::now();
    // Обработчики в описаниях ищем только там, где они бывают.
    let useful = |r: &str| r.ends_with(".bsl") || r.ends_with(".xml") && (["EventSubscriptions/", "ScheduledJobs/", "HTTPServices/", "WebServices/"].iter().any(|d| r.starts_with(d)) || r.ends_with("/Ext/Form.xml") || r.ends_with("/Ext/Template.xml"));
    let all: Vec<String> = walkdir::WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| e.path().strip_prefix(root).unwrap_or(e.path()).to_string_lossy().replace('\\', "/"))
        .filter(|r| useful(r))
        .collect();
    let modules = all.iter().filter(|r| r.ends_with(".bsl")).count();
    if modules == 0 {
        return Err("В папке выгрузки нет модулей. Выгрузите конфигурацию в файлы ещё раз".into());
    }
    ALL.store(all.len(), SeqCst);
    // Модуль известного объекта не изменится от того, сколько потоков его читают.
    project::index(root);
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2)).min(8);
    let parts: Vec<Found> = std::thread::scope(|s| {
        let work = || {
            let mut f = Found::default();
            while !STOP.load(SeqCst) {
                let Some(rel) = all.get(next.fetch_add(1, SeqCst)) else { break };
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if rel.ends_with(".bsl") {
                        module(root, rel, help, &mut f)
                    } else {
                        project::read(&root.join(rel)).map(|t| handlers(&t, &mut f.handlers))
                    }
                }));
                if !matches!(done, Ok(Ok(()))) {
                    f.failed += 1;
                }
                DONE.fetch_add(1, SeqCst);
            }
            f
        };
        let list: Vec<_> = (0..workers).map(|_| s.spawn(work)).collect();
        list.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    if STOP.load(SeqCst) {
        return Err("Проверка остановлена".into());
    }
    let mut f = Found::default();
    let mut asked = vec![];
    for p in parts {
        f.rows.extend(p.rows);
        asked.extend(p.asked);
        f.texts.extend(p.texts);
        f.handlers.extend(p.handlers);
        f.failed += p.failed;
        for (w, n) in p.words {
            *f.words.entry(w).or_default() += n;
        }
    }
    // Имя из строк другого модуля может стоять в УстановитьДействие или в оповещении.
    f.rows.extend(asked.into_iter().filter(|(_, low, export)| !f.texts.contains(low) && !(*export && f.words.get(low).is_some_and(|n| *n > 1)) && !f.handlers.contains(low)).map(|x| x.0));
    let only = only.trim().to_lowercase();
    let mut rows = f.rows;
    rows.retain(|r| only.is_empty() || r.title.to_lowercase().contains(&only));
    rows.sort_by(|a, b| (a.kind, a.level, &a.title, a.line, &a.text).cmp(&(b.kind, b.level, &b.title, b.line, &b.text)));
    rows.dedup();
    let count = |k: &str| rows.iter().filter(|r| r.kind == k).count();
    let shown = |k: &str| rows.iter().filter(|r| r.kind == k).take(MAX).map(|r| json!([r.title, r.path, r.line, r.level, r.text, r.method])).collect::<Vec<_>>();
    let kinds = ["error", "risk", "slow", "unused"].map(|k| json!({"id": k, "total": count(k), "list": shown(k)}));
    let out = json!({
        "modules": modules, "failed": f.failed, "seconds": begun.elapsed().as_secs(), "only": only, "kinds": kinds,
    });
    *LAST.lock().unwrap() = rows;
    Ok(out)
}

/// Отчёт для Excel: точка с запятой и метка UTF-8, иначе он откроется в одну колонку и без русских букв.
pub fn save(p: &PathBuf) -> Result<(), String> {
    // Ячейку с формулой Excel выполнит, а нам нужен текст.
    let cell = |s: &str| format!("\"{}{}\"", if s.starts_with(['=', '+', '-', '@']) { "'" } else { "" }, s.replace('"', "\"\"").replace(['\n', '\r'], " "));
    let mut out = String::from("\u{FEFF}Вид;Важность;Модуль;Строка;Метод;Замечание;Файл\r\n");
    for r in LAST.lock().unwrap().iter() {
        let kind = match r.kind {
            "error" => "Ошибка",
            "risk" => "Опасно",
            "slow" => "Медленно",
            _ => "Не используется",
        };
        out.push_str(&format!("{kind};{};{};{};{};{};{}\r\n", r.level, cell(&r.title), r.line + 1, cell(&r.method), cell(&r.text), cell(&r.path)));
    }
    std::fs::write(p, out).map_err(|e| format!("Отчёт не записан: {e}"))
}

/// Модуль из отчёта для просмотра в редакторе.
pub fn open(root: &Path, rel: &str) -> Result<Value, String> {
    if !rel.ends_with(".bsl") {
        return Err("Это не модуль".into());
    }
    Ok(json!({"title": title(rel), "text": project::read(&project::resolve(root, rel)?)?.replace('\r', "")}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_modules() {
        assert_eq!(title("CommonModules/Курсы/Ext/Module.bsl"), "Общий модуль Курсы");
        assert_eq!(title("Documents/Заказ/Ext/ObjectModule.bsl"), "Документ Заказ: Модуль объекта");
        assert_eq!(title("Documents/Заказ/Forms/Форма/Ext/Form/Module.bsl"), "Документ Заказ: Форма Форма");
        assert_eq!(title("Ext/SessionModule.bsl"), "Модуль сеанса");
    }

    #[test]
    fn checks_whole_dump() {
        let _alone = crate::meta::tests::alone();
        let root = crate::meta::tests::sample("audit");
        let put = |p: &str, t: &str| {
            std::fs::create_dir_all(root.join(p).parent().unwrap()).unwrap();
            std::fs::write(root.join(p), t).unwrap();
        };
        put("CommonModules/Общий/Ext/Module.bsl", "\u{FEFF}// Забытая упомянута только здесь.\nПроцедура Забытая() Экспорт\nКонецПроцедуры\nПроцедура Нужная() Экспорт\nКонецПроцедуры\nПроцедура ПоРасписанию() Экспорт\nКонецПроцедуры\nПроцедура ИзСтроки() Экспорт\nКонецПроцедуры\nПроцедура Рекурсия()\n\tРекурсия();\n\tНачатьТранзакцию();\nКонецПроцедуры\n");
        put("ScheduledJobs/Ночью.xml", "<ScheduledJob><Properties><MethodName>CommonModule.Общий.ПоРасписанию</MethodName></Properties></ScheduledJob>");
        put("Documents/Заказ/Forms/Ф/Ext/Form.xml", "<Form><Events><Event name=\"OnOpen\">ПриОткрытииФ</Event></Events></Form>");
        put("Documents/Заказ/Forms/Ф/Ext/Form/Module.bsl", "&НаКлиенте\nПроцедура ПриОткрытииФ(Отказ)\n\tОбщий.Нужная();\n\tВыполнить(\"Общий.ИзСтроки()\");\nКонецПроцедуры\n&НаСервере\nФункция Лишняя()\n\tДля Каждого С Из М Цикл\n\t\tЗапрос = Новый Запрос(\"ВЫБРАТЬ 1\");\n\t\tР = Запрос.Выполнить();\n\tКонецЦикла;\nКонецФункции\n");
        let v = run(&root, &Help::default(), "").unwrap();
        let list = |k: usize| v["kinds"][k]["list"].as_array().unwrap().iter().map(|r| (r[5].as_str().unwrap().to_owned(), r[2].as_u64().unwrap())).collect::<Vec<_>>();
        let unused: Vec<_> = list(3).into_iter().filter(|r| !["Получить", "Своя"].contains(&r.0.as_str())).collect();
        assert_eq!(unused, [("Лишняя".into(), 6), ("Забытая".into(), 1)], "{v}");
        assert!(list(2).contains(&("Лишняя".into(), 9)), "{v}");
        assert_eq!(list(1), [("Рекурсия".into(), 11)], "{v}");
        assert_eq!((v["modules"].as_u64(), v["failed"].as_u64()), (Some(3), Some(0)));
        assert_eq!(progress()[2], false);
        // Фильтр оставляет строки одного объекта, но имена ищет везде.
        let v = run(&root, &Help::default(), "общий модуль общий").unwrap();
        assert_eq!((v["kinds"][3]["total"].as_u64(), v["kinds"][2]["total"].as_u64()), (Some(1), Some(0)));
        let csv = root.join("отчёт.csv");
        save(&csv).unwrap();
        let t = std::fs::read_to_string(&csv).unwrap();
        assert!(t.starts_with("\u{FEFF}Вид;") && t.contains("Не используется;2;\"Общий модуль Общий\";2;\"Забытая\""), "{t}");
        assert!(open(&root, "CommonModules/Общий/Ext/Module.bsl").unwrap()["text"].as_str().unwrap().starts_with("//"));
        assert!(open(&root, "../a.bsl").is_err() && open(&root, "Configuration.xml").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Настоящая выгрузка: AI1C_DUMP=папка, запуск с --ignored. Только чтение.
    #[test]
    #[ignore]
    fn real_audit() {
        let root = PathBuf::from(std::env::var("AI1C_DUMP").unwrap());
        let limit: u64 = std::env::var("AI1C_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(3600);
        std::thread::spawn(move || {
            for i in 1.. {
                std::thread::sleep(std::time::Duration::from_secs(10));
                println!("{} с: {}", i * 10, progress());
                if i * 10 >= limit {
                    stop();
                }
            }
        });
        let v = match run(&root, &crate::help::ready().unwrap_or_default(), "") {
            Ok(v) => v,
            Err(e) => return println!("{e}"),
        };
        println!("{} модулей, не разобрано {}, {} с, найдено {:?}", v["modules"], v["failed"], v["seconds"], v["kinds"].as_array().unwrap().iter().map(|k| k["total"].clone()).collect::<Vec<_>>());
        if let Ok(p) = std::env::var("AI1C_OUT") {
            std::fs::write(p, v.to_string()).unwrap();
        }
    }
}
