//! Создание обработки или отчёта по описанию словами. Модель проектирует состав
//! и пишет тела процедур, программа проверяет их, строит форму и схему и собирает файл.
use crate::ai::Progress;
use crate::bsl::Checker;
use crate::markup::{self, Part};
use crate::onec::{self, Code};
use crate::spec::{self, Change, Command, Kind, Spec, Type};
use crate::{pattern, project, refine};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Сколько раз вернуть модели описание с найденными ошибками.
const RETRIES: usize = 2;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Made {
    pub spec: Spec,
    pub code: Code,
    pub path: Option<PathBuf>,
}

/// Вопрос к модели. Со схемой ответ должен быть JSON.
pub struct Query {
    pub system: String,
    pub prompt: String,
    pub schema: Option<Value>,
    /// Нужен только первый блок кода.
    pub one_block: bool,
}

pub struct Job {
    pub kind: Kind,
    pub request: String,
    /// Прошлый результат, если его просят изменить.
    pub prev: Option<Made>,
    pub project: Option<PathBuf>,
    pub platform: Option<PathBuf>,
    pub work: PathBuf,
    pub out: PathBuf,
    /// Писать в стиле загруженных обработок.
    pub style: bool,
}

const TYPES: &str = "Типы: Строка, Строка(50), Число(15,2), Дата, ДатаВремя, Булево, Файл (путь к файлу, который выбирает пользователь), \
СправочникСсылка.Имя, ДокументСсылка.Имя, ПеречислениеСсылка.Имя. Имена справочников и документов бери из задания или сведений о конфигурации.";

fn design_system(kind: Kind) -> String {
    match kind {
        Kind::Processing => format!(
            "Ты проектируешь внешнюю обработку 1С:Предприятие 8.3 с управляемой формой. По заданию составь её описание в JSON. Форму, её элементы и модули построит программа.\n\
             Поля:\n\
             - имя: без пробелов, с большой буквы, например ЗагрузкаЦен. заголовок: обычным текстом.\n\
             - реквизиты: то, что пользователь задаёт в шапке формы, и то, что нужно командам. {TYPES}\n\
             - табличные_части: таблицы на форме. Колонки того, что видно и правится построчно. Не нужны, тогда пустой список.\n\
             - команды: кнопки формы. что_делает: точно и по шагам, что читается, что считается, что и куда записывается, с именами реквизитов и колонок. читает_файл: true, если команда читает выбранный файл.\n\
             - при_изменении: пересчёт на форме сразу после ввода. поле: Реквизит или ТабличнаяЧасть.Колонка. Не нужен, тогда пустой список.\n\
             Не добавляй команду закрытия формы, номер строки и то, о чём не просили.\n\n\
             Пример. Задание: загрузить количество товаров из csv и создать документ оприходования.\n\
             {{\"имя\":\"ЗагрузкаОприходования\",\"заголовок\":\"Загрузка оприходования из файла\",\"реквизиты\":[{{\"имя\":\"ИмяФайлаЗагрузки\",\"заголовок\":\"Файл\",\"тип\":\"Файл\",\"обязательный\":true}},{{\"имя\":\"Склад\",\"заголовок\":\"Склад\",\"тип\":\"СправочникСсылка.Склады\",\"обязательный\":true}}],\
             \"табличные_части\":[{{\"имя\":\"Товары\",\"заголовок\":\"Товары\",\"колонки\":[{{\"имя\":\"Номенклатура\",\"заголовок\":\"Номенклатура\",\"тип\":\"СправочникСсылка.Номенклатура\"}},{{\"имя\":\"Количество\",\"заголовок\":\"Количество\",\"тип\":\"Число(15,3)\"}},{{\"имя\":\"Цена\",\"заголовок\":\"Цена\",\"тип\":\"Число(15,2)\"}},{{\"имя\":\"Сумма\",\"заголовок\":\"Сумма\",\"тип\":\"Число(15,2)\"}}]}}],\
             \"команды\":[{{\"имя\":\"ЗагрузитьИзФайла\",\"заголовок\":\"Загрузить из файла\",\"что_делает\":\"Очистить Товары. Прочитать csv, разделитель точка с запятой: артикул, количество, цена. Номенклатуру найти одним запросом по реквизиту Артикул. Заполнить Товары, Сумма = Количество * Цена. О ненайденных артикулах сообщить.\",\"читает_файл\":true}},\
             {{\"имя\":\"СоздатьДокумент\",\"заголовок\":\"Создать документ\",\"что_делает\":\"Создать документ ОприходованиеТоваров с датой сеанса и складом Склад, перенести в его табличную часть Товары строки Товары, записать и сообщить номер.\",\"читает_файл\":false}}],\
             \"при_изменении\":[{{\"поле\":\"Товары.Количество\",\"что_делает\":\"Сумма = Количество * Цена\"}},{{\"поле\":\"Товары.Цена\",\"что_делает\":\"Сумма = Количество * Цена\"}}]}}"
        ),
        Kind::Report => format!(
            "Ты проектируешь внешний отчёт 1С:Предприятие 8.3 на системе компоновки данных. По заданию составь его описание в JSON. Схему компоновки и форму построит программа.\n\
             Поля:\n\
             - имя: без пробелов, с большой буквы. заголовок: обычным текстом.\n\
             - запрос: один запрос на языке запросов 1С, обычным текстом со строками через \\n, без кавычек вокруг и без знака | в начале строк. У каждого поля псевдоним через КАК. Звёздочку не используй. Группировку ради итогов не пиши: итоги считает отчёт. Период виртуальной таблицы задавай её параметрами: Обороты(&НачалоПериода, &КонецПериода), Остатки(&НаДату). Поля виртуальных таблиц называются по ресурсу: КоличествоОстаток, КоличествоОборот, СуммаПриход.\n\
             - параметры: каждый &Параметр запроса с типом. Период это два параметра: НачалоПериода и КонецПериода типа Дата. {TYPES}\n\
             - группировки: псевдонимы полей от внешней к внутренней.\n\
             - итоги: псевдонимы числовых полей, которые суммируются.\n\
             - отборы: псевдонимы полей, по которым пользователь может отобрать данные. Необязательный отбор по складу, контрагенту или номенклатуре делай здесь, а не параметром запроса.\n\n\
             Пример. Задание: продажи по менеджерам и контрагентам за период с отбором по контрагенту.\n\
             {{\"имя\":\"ПродажиПоМенеджерам\",\"заголовок\":\"Продажи по менеджерам\",\"запрос\":\"ВЫБРАТЬ\\n\\tПродажи.Менеджер КАК Менеджер,\\n\\tПродажи.Контрагент КАК Контрагент,\\n\\tПродажи.КоличествоОборот КАК Количество,\\n\\tПродажи.СуммаОборот КАК Сумма\\nИЗ\\n\\tРегистрНакопления.Продажи.Обороты(&НачалоПериода, &КонецПериода) КАК Продажи\",\
             \"параметры\":[{{\"имя\":\"НачалоПериода\",\"заголовок\":\"Начало периода\",\"тип\":\"Дата\"}},{{\"имя\":\"КонецПериода\",\"заголовок\":\"Конец периода\",\"тип\":\"Дата\"}}],\"группировки\":[\"Менеджер\",\"Контрагент\"],\"итоги\":[\"Количество\",\"Сумма\"],\"отборы\":[\"Контрагент\"]}}"
        ),
    }
}

const CODE_SYSTEM: &str = "Ты пишешь модуль объекта внешней обработки 1С:Предприятие 8.3. Код выполняется на сервере.\n\
Пиши только на встроенном языке 1С с русскими ключевыми словами, отступ табуляцией.\n\
Правила:\n\
- Реквизиты и табличные части обработки доступны прямо по имени: Склад, Товары.Очистить(), НоваяСтрока = Товары.Добавить(). Объявлять и передавать их не нужно. Обращения к форме, Элементы и Объект здесь нет.\n\
- Используй только перечисленные реквизиты и колонки. Имена других объектов и их реквизитов бери из задания и сведений о конфигурации.\n\
- Цикл: Для Каждого Строка Из Товары Цикл ... КонецЦикла; Условие: Если ... Тогда ... КонецЕсли; Не равно: <>\n\
- Запрос в цикле запрещён. Собери ключи в массив, выполни один запрос с условием В (&Массив), результат выгрузи в таблицу значений, в цикле ищи через Найти() с проверкой на Неопределено.\n\
- Поля виртуальных таблиц называются по ресурсу: КоличествоОстаток, КоличествоОборот.\n\
- Текст запроса в кавычках, каждая его строка начинается с |, параметры через &Имя и УстановитьПараметр.\n\
- Сообщение пользователю: Сообщить(\"текст\");\n\
- Число из строки: внутри Попытка ... Исключение ... КонецПопытки, запятую замени на точку.\n\
Ответь одним блоком ```bsl: нужная процедура целиком и, если нужны, вспомогательные функции после неё. Без пояснений.";

/// Чтение файла пишет программа, модели остаётся разложить поля по колонкам.
fn file_hint() -> &'static str {
    "Файл читать не нужно, для этого уже есть готовые функции, не пиши их:\n\
        - ПрочитатьФайл(ИмяФайла) понимает Excel и текст, возвращает массив строк без заголовка. Каждая строка это массив текстовых полей: Поля[0] первая колонка файла, Поля[1] вторая.\n\
        - ЧислоИзТекста(Текст) возвращает число, для пустого и непонятного текста 0.\n\
        Если по полю нужно найти объект в базе, сначала собери поля всех строк в массив и выполни один запрос.\n"
}

/// JSON из ответа: модель могла добавить ограждение или пояснение.
fn parse(kind: Kind, answer: &str) -> Result<Spec, String> {
    let (from, to) = (answer.find('{'), answer.rfind('}'));
    let text = from.zip(to).filter(|(a, b)| a < b).map(|(a, b)| &answer[a..=b]).ok_or("В ответе нет JSON")?;
    let mut s: Spec = serde_json::from_str(text).map_err(|e| format!("JSON не читается: {e}"))?;
    s.kind = kind;
    Ok(s)
}

/// Запрос как строка модуля: в таком виде его умеет проверять BSL Language Server.
fn as_module(q: &str) -> String {
    let body = q.replace('"', "\"\"").lines().collect::<Vec<_>>().join("\n\t|");
    format!("Процедура Проверка()\n\tЗапрос = Новый Запрос;\n\tЗапрос.Текст =\n\t\"{body}\";\n\tЗапрос.Выполнить();\nКонецПроцедуры")
}

/// Объекты конфигурации, которых нет в выгрузке.
fn absent(root: &Path, s: &Spec) -> Vec<String> {
    let mut all: Vec<(String, String)> = s.refs().into_iter().map(|(k, n)| (k.ru.trim_end_matches("Ссылка").to_owned(), n)).collect();
    all.extend(project::objects(&s.query));
    let mut out: Vec<String> = all.into_iter().filter(|(k, n)| project::exists(root, k, n) == Some(false)).map(|(k, n)| format!("{k}.{n}")).collect();
    out.sort();
    out.dedup();
    out
}

async fn problems(s: &Spec, root: Option<&Path>, checker: Option<&Checker>) -> Vec<String> {
    if let Some(m) = s.missing() {
        return vec![m];
    }
    let mut out: Vec<String> = root.map(|r| absent(r, s)).unwrap_or_default().into_iter().map(|o| format!("В конфигурации нет объекта {o}.")).collect();
    if s.kind == Kind::Report {
        out.extend(project::wrong_fields(root, &s.query));
    }
    if s.kind == Kind::Report
        && let Some(c) = checker
        && let Ok((_, found)) = c.check(&as_module(&s.query)).await
    {
        out.extend(found.iter().filter(|p| p.fix).take(3).map(|p| {
            let line = s.query.lines().nth(p.line.saturating_sub(4)).unwrap_or("").trim();
            format!("Ошибка в запросе, строка «{line}»: {}.", p.text.trim_end_matches('.'))
        }));
    }
    out
}

/// Процедуры и функции по отдельности, вместе с комментариями над ними.
fn methods(code: &str) -> Vec<(String, String)> {
    let head = regex::Regex::new(r"(?i)^\s*(?:процедура|функция)\s+([\p{L}\p{N}_]+)\s*\(").unwrap();
    let (mut out, mut cur, mut name): (Vec<(String, String)>, Vec<&str>, Option<String>) = (vec![], vec![], None);
    for l in code.lines() {
        let low = l.trim().to_lowercase();
        // Директивы и области в модуле объекта лишние, свои расставляет программа.
        if low.starts_with('&') && name.is_none() || low.starts_with('#') {
            continue;
        }
        if name.is_none() {
            name = head.captures(l).map(|c| c[1].to_owned());
            if name.is_none() && !low.starts_with("//") {
                cur.clear();
                continue;
            }
        }
        cur.push(l);
        if low.starts_with("конецпроцедуры") || low.starts_with("конецфункции") {
            if let Some(n) = name.take() {
                out.push((n, cur.join("\n")));
            }
            cur.clear();
        }
    }
    out
}

/// Собрать из ответа процедуру команды с нужным заголовком и вспомогательные методы.
fn method_of(c: &Command, answer: &str) -> Option<String> {
    let code = markup::split(answer).into_iter().find_map(|p| match p {
        Part::Code { code, .. } => Some(code),
        _ => None,
    });
    let mut all = methods(&code.unwrap_or_else(|| answer.to_owned()));
    let want = c.name.to_lowercase();
    // Имя могло измениться, тогда берём первую процедуру.
    let i = all.iter().position(|m| m.0.to_lowercase() == want).or_else(|| all.iter().position(|m| m.1.to_lowercase().contains("процедура ")))?;
    let head = regex::Regex::new(r"(?im)^\s*процедура\s+[^(\n]*\([^)]*\)[^\n]*$").unwrap();
    let main = all.remove(i).1;
    if !head.is_match(&main) {
        return None;
    }
    let main = head.replace(&main, onec::method_head(c).as_str()).into_owned();
    let rest: String = all.into_iter().filter(|m| m.0.to_lowercase() != want && !onec::HELPERS.iter().any(|h| h.0.eq_ignore_case(&m.0))).map(|m| format!("\n\n{}", m.1)).collect();
    Some(main + &rest)
}

/// Две команды могли получить одинаковую вспомогательную функцию: оставляем первую.
fn dedupe(list: &mut [String], names: &[String]) {
    let mut seen: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    for (i, text) in list.iter_mut().enumerate() {
        let own = names[i].to_lowercase();
        let keep: Vec<String> = methods(text)
            .into_iter()
            .filter(|(n, _)| {
                let n = n.to_lowercase();
                if n == own {
                    return true;
                }
                let new = !seen.contains(&n);
                seen.push(n);
                new
            })
            .map(|m| m.1)
            .collect();
        if !keep.is_empty() {
            *text = keep.join("\n\n");
        }
    }
}

/// Обращения к колонкам, которых в табличной части нет.
fn unknown_columns(s: &Spec, code: &str) -> Vec<String> {
    let mut out = vec![];
    for (_, text) in methods(code) {
        for t in &s.sections {
            let var = regex::Regex::new(&format!(r"(?i)для\s+каждого\s+([\p{{L}}\p{{N}}_]+)\s+из\s+{0}\s+цикл|([\p{{L}}\p{{N}}_]+)\s*=\s*{0}\s*\.\s*(?:добавить|вставить)\s*\(", t.name)).unwrap();
            for c in var.captures_iter(&text) {
                let v = c.get(1).or(c.get(2)).unwrap().as_str();
                // Переменная с другими источниками может быть строкой другой таблицы.
                let other = regex::Regex::new(&format!(r"(?i)для\s+каждого\s+{v}\s+из\s+([\p{{L}}\p{{N}}_.]+)|(?:^|[\s;]){v}\s*=\s*([\p{{L}}\p{{N}}_]+)\s*\.")).unwrap();
                if other.captures_iter(&text).any(|o| !o.get(1).or(o.get(2)).unwrap().as_str().eq_ignore_case(&t.name)) {
                    continue;
                }
                let used = regex::Regex::new(&format!(r"(?i)(?:^|[^\p{{L}}\p{{N}}_.]){v}\s*\.\s*([\p{{L}}\p{{N}}_]+)\s*(\(?)")).unwrap();
                for u in used.captures_iter(&text) {
                    let col = &u[1];
                    let known = !u[2].is_empty() || col.eq_ignore_case("НомерСтроки") || t.columns.iter().any(|c| c.name.eq_ignore_case(col));
                    let cols: Vec<&str> = t.columns.iter().map(|c| c.name.as_str()).collect();
                    let msg = format!("В табличной части {} нет колонки {col}. Есть только: {}", t.name, cols.join(", "));
                    if !known && !out.contains(&msg) {
                        out.push(msg);
                    }
                }
            }
        }
    }
    out
}

/// Ошибки в именах: колонки обработки и поля запросов.
fn wrong_names(s: &Spec, root: Option<&Path>, code: &str) -> Vec<String> {
    let mut out = unknown_columns(s, code);
    out.extend(pattern::undeclared(s, code, None).into_iter().map(|n| format!("Переменная «{n}» нигде не определена")));
    // Тексты запросов: строковые литералы, которые начинаются с ВЫБРАТЬ.
    let text = regex::Regex::new(r#"(?i)"\s*(?:\|\s*)?ВЫБРАТЬ[^"]*(?:""[^"]*)*""#).unwrap();
    for q in text.find_iter(code) {
        let q = q.as_str().replace('|', " ").replace("\"\"", " ");
        if let Some(r) = root {
            out.extend(project::objects(&q).into_iter().filter(|(k, n)| project::exists(r, k, n) == Some(false)).map(|(k, n)| format!("В конфигурации нет объекта {k}.{n}")));
        }
        out.extend(project::wrong_fields(root, &q));
    }
    out
}

trait EqCase {
    fn eq_ignore_case(&self, o: &str) -> bool;
}
impl EqCase for str {
    fn eq_ignore_case(&self, o: &str) -> bool {
        self.to_lowercase() == o.to_lowercase()
    }
}

/// Тело обработчика: модель часто присылает процедуру целиком.
fn body_of(answer: &str) -> String {
    let code = markup::split(answer).into_iter().find_map(|p| if let Part::Code { code, .. } = p { Some(code) } else { None }).unwrap_or_else(|| answer.to_owned());
    let lines: Vec<&str> = code
        .lines()
        .filter(|l| {
            let t = l.trim().to_lowercase();
            !(t.starts_with('&') || t.starts_with("процедура ") || t.starts_with("конецпроцедуры") || t.starts_with("текущаястрока = элементы"))
        })
        .collect();
    let cut = lines.iter().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start_matches('\t').len()).min().unwrap_or(0);
    lines.iter().map(|l| l.get(cut..).unwrap_or("").trim_end()).collect::<Vec<_>>().join("\n").trim_matches('\n').to_owned()
}

fn change_prompt(s: &Spec, c: &Change) -> String {
    let (data, example) = match c.field.split_once('.') {
        Some((t, _)) => {
            let cols: Vec<&str> = s.sections.iter().find(|x| x.name == t).into_iter().flat_map(|x| x.columns.iter().map(|c| c.name.as_str())).collect();
            (format!("Изменённая строка таблицы {t} уже получена и проверена, она в переменной ТекущаяСтрока. Её колонки: {}.", cols.join(", ")), "ТекущаяСтрока.Сумма = ТекущаяСтрока.Количество * ТекущаяСтрока.Цена;")
        }
        None => ("Реквизиты доступны через Объект, например Объект.Склад.".to_owned(), "Объект.Сумма = Объект.Количество * Объект.Цена;"),
    };
    format!("{}\nПользователь изменил поле {}. Напиши тело обработчика в модуле формы, он выполняется на клиенте, поэтому запросов и обращений к базе в нём быть не может.\n{data}\nЧто сделать: {}\n\nОтветь одним блоком ```bsl с операторами, без заголовка процедуры. Например:\n```bsl\n{example}\n```", s.brief(), c.field, c.task)
}

/// Свободное имя: чужие и правленые файлы не перезаписываем.
fn free(dir: &Path, name: &str, ext: &str) -> PathBuf {
    (1..).map(|i| dir.join(if i == 1 { format!("{name}.{ext}") } else { format!("{name} {i}.{ext}") })).find(|p| !p.exists()).unwrap()
}

pub async fn run<F>(job: Job, checker: Option<&Checker>, progress: impl Fn(Progress), ask: impl Fn(Query) -> F) -> Result<Made, String>
where
    F: Future<Output = Result<String, String>>,
{
    let root = job.project.clone();
    let facts = match &root {
        Some(r) => {
            let (r, mut text) = (r.clone(), job.request.clone());
            if let Some(p) = &job.prev {
                text.push_str(&p.spec.query);
            }
            tokio::task::spawn_blocking(move || project::related(&r, &text, 3500)).await.unwrap_or_default()
        }
        None => Default::default(),
    };
    let about = if facts.1.is_empty() { String::new() } else { format!("Сведения из конфигурации пользователя, имена бери отсюда:\n{}\n\n", facts.1) };
    if !facts.0.is_empty() {
        progress(Progress::Tool(format!("Из выгрузки: {}", facts.0)));
    }

    progress(Progress::Status(if job.kind == Kind::Report { "Составляю запрос и схему отчёта" } else { "Составляю реквизиты, таблицы и команды" }.into()));
    let task = match &job.prev {
        Some(p) => format!(
            "{about}Сейчас описание такое:\n{}\n\nИзмени его по просьбе: {}\nВерни описание целиком. Что не просили менять, оставь как есть. Если меняется работа команды, измени её что_делает.",
            serde_json::to_string(&p.spec).unwrap_or_default(),
            job.request
        ),
        None => format!("{about}Задание: {}", job.request),
    };
    let design = |prompt: String| ask(Query { system: design_system(job.kind), prompt, schema: Some(spec::schema(job.kind)), one_block: false });
    let mut answer = design(task.clone()).await?;
    let mut tries = 0;
    let (spec, notes) = loop {
        let (bad, ready) = match parse(job.kind, &answer) {
            Ok(mut s) => {
                let notes = s.normalize();
                (problems(&s, root.as_deref(), checker).await, Some((s, notes)))
            }
            Err(e) => (vec![e], None),
        };
        if bad.is_empty() {
            break ready.unwrap();
        }
        if tries == RETRIES {
            // Неизвестные имена не мешают собрать файл, остальное мешает.
            match ready {
                Some((s, mut n)) if s.missing().is_none() => {
                    n.extend(bad);
                    break (s, n);
                }
                _ => return Err(format!("Модель не справилась с описанием: {}\nОпишите задачу подробнее или разбейте на части.", bad.join(" "))),
            }
        }
        tries += 1;
        progress(Progress::Status(format!("Исправляю описание: {}", bad[0])));
        answer = design(format!("{task}\n\nТвой прошлый ответ:\n{answer}\n\nВ нём ошибки:\n- {}\nВерни исправленное описание целиком.", bad.join("\n- "))).await?;
    };

    let style = if job.style {
        let tasks: String = spec.commands.iter().map(|c| format!("{} {} ", c.title, c.task)).collect();
        crate::samples::library().style(&format!("{} {tasks}", job.request), 2200)
    } else {
        Default::default()
    };
    if spec.kind == Kind::Processing && !style.0.is_empty() {
        progress(Progress::Tool(format!("Образцы стиля: {}", style.0)));
    }
    let about = format!("{about}{}", style.1);
    let mut code = Code::default();
    let mut left = notes;
    if spec.kind == Kind::Processing {
        code = write_code(&spec, &job, &about, checker, &progress, &ask, &mut left).await?;
    }

    let mut path = None;
    match &job.platform {
        None => left.push("Не найдена установленная 1С, поэтому файл не собран. Модули можно скопировать ниже".into()),
        Some(exe) => {
            progress(Progress::Status("Собираю файл в 1С".into()));
            let to = free(&job.out, &spec.name, if spec.kind == Kind::Report { "erf" } else { "epf" });
            let (exe, work, s, c, t) = (exe.clone(), job.work.clone(), spec.clone(), code.clone(), to.clone());
            tokio::task::spawn_blocking(move || onec::build(&exe, &work, &s, &c, &t)).await.map_err(|e| e.to_string())?.map_err(|e| format!("1С не собрала файл:\n{e}"))?;
            path = Some(to);
        }
    }
    if root.is_none() && (!spec.refs().is_empty() || !project::objects(&spec.query).is_empty()) {
        left.push("Имена справочников, документов и регистров взяты из задания: выгрузка конфигурации не подключена, сверьте их".into());
    }
    if left.is_empty() {
        progress(Progress::Check(true, if checker.is_some() { "Проверка кода пройдена" } else { "Готово" }.into()));
    } else {
        progress(Progress::Check(false, format!("Проверьте вручную: {}", left.join("; "))));
    }
    Ok(Made { spec, code, path })
}

async fn write_code<F>(spec: &Spec, job: &Job, about: &str, checker: Option<&Checker>, progress: &impl Fn(Progress), ask: &impl Fn(Query) -> F, left: &mut Vec<String>) -> Result<Code, String>
where
    F: Future<Output = Result<String, String>>,
{
    let mut code = Code::default();
    let root = job.project.as_deref();
    let old = |c: &Command| job.prev.as_ref().and_then(|p| p.spec.commands.iter().position(|x| x.name == c.name).map(|i| (p.spec.commands[i] == *c && p.spec.brief() == spec.brief(), p.code.object.get(i).cloned().unwrap_or_default())));
    let code_ask = |prompt: String| ask(Query { system: CODE_SYSTEM.into(), prompt, schema: None, one_block: true });
    let n = spec.commands.len();
    for (i, c) in spec.commands.iter().enumerate() {
        let before = old(c);
        if let Some((true, text)) = &before
            && !text.is_empty()
        {
            code.object.push(text.clone());
            continue;
        }
        progress(Progress::Status(format!("Пишу команду «{}», {} из {n}", c.title, i + 1)));
        let others: Vec<&str> = spec.commands.iter().filter(|x| x.name != c.name).map(|x| x.name.as_str()).collect();
        let mut prompt = format!("{about}{}", spec.brief());
        if !others.is_empty() {
            prompt.push_str(&format!("Другие команды пишутся отдельно: {}\n", others.join(", ")));
        }
        prompt.push_str(&format!("Общее задание: {}\n\n", job.request));
        if c.file {
            prompt.push_str(file_hint());
        }
        let edited = before.as_ref().is_some_and(|b| !b.1.is_empty());
        let pattern = pattern::of(spec, c, root, &job.request);
        if let Some((_, text)) = before.filter(|b| !b.1.is_empty()) {
            prompt.push_str(&format!("\nСейчас процедура такая, измени её:\n```bsl\n{text}\n```\n"));
        }
        prompt.push_str(&format!("\nНапиши процедуру:\n{}\nЧто она делает: {}", onec::method_head(c), c.task));
        if let Some(p) = pattern.as_ref().filter(|_| !edited) {
            prompt.push_str(&format!("\n\nРабочий образец для этой обработки. Повтори его целиком и поправь только то, что расходится с заданием:\n```bsl\n{}\n```", p.code));
        }
        let mut answer = code_ask(prompt.clone()).await;
        if answer.as_ref().is_ok_and(|a| method_of(c, a).is_none()) {
            answer = code_ask(format!("{prompt}\n\nНужна именно процедура {} целиком, от заголовка до КонецПроцедуры.", c.name)).await;
        }
        // Неудача с одной командой не должна губить форму, реквизиты и остальные команды.
        let text = match answer {
            Ok(a) => method_of(c, &a),
            Err(e) if n == 1 || code.object.len() + 1 == n && code.object.iter().all(|t| t.is_empty()) => return Err(e),
            Err(_) => None,
        };
        // Готовая процедура надёжнее ответа, в котором пустые циклы или ошибки разбора.
        let spare = pattern.filter(|p| p.whole && !edited);
        if let Some(p) = spare {
            let mut bad = text.as_ref().is_none_or(|t| pattern::hollow(t) || !pattern::undeclared(spec, t, Some(&p.code)).is_empty() || !wrong_names(spec, root, t).is_empty());
            if let (false, Some(checker), Some(t)) = (bad, checker, &text) {
                bad = checker.check(t).await.is_ok_and(|(_, found)| found.iter().any(|p| p.fix));
            }
            if bad {
                left.push(format!("команда «{}» собрана по готовому образцу, сверьте {}", c.title, if c.file { "порядок колонок файла" } else { "поля регистра" }));
                code.object.push(p.code);
                continue;
            }
        }
        let Some(mut text) = text else {
            left.push(format!("команда «{}» осталась пустой, модель не написала процедуру", c.title));
            code.object.push(String::new());
            continue;
        };
        let bad = wrong_names(spec, root, &text);
        if !bad.is_empty() {
            progress(Progress::Status(format!("Исправляю: {}", bad[0])));
            let fixed = code_ask(format!("{}\nВ коде ошибки:\n- {}\n\nКод:\n```bsl\n{text}\n```\nИсправь их и не меняй остальное. Если значение негде хранить, используй переменную. Верни код целиком.", spec.brief(), bad.join("\n- "))).await.unwrap_or_default();
            if let Some(f) = method_of(c, &fixed).filter(|f| wrong_names(spec, root, f).len() < bad.len()) {
                text = f;
            }
        }
        left.extend(wrong_names(spec, root, &text));
        code.object.push(text);
    }
    for c in &spec.changes {
        let same = job.prev.as_ref().and_then(|p| p.spec.changes.iter().position(|x| x == c).and_then(|i| p.code.changes.get(i).cloned()));
        match same {
            Some(t) => code.changes.push(t),
            None => {
                progress(Progress::Status(format!("Пишу пересчёт для поля {}", c.field)));
                code.changes.push(body_of(&code_ask(change_prompt(spec, c)).await?));
            }
        }
    }
    let names: Vec<String> = spec.commands.iter().map(|c| c.name.clone()).collect();
    if let Some(checker) = checker {
        for text in code.object.iter_mut().chain(&mut code.changes).filter(|t| !t.trim().is_empty()) {
            let bad = Mutex::new(vec![]);
            let say = |p| match p {
                Progress::Status(s) => progress(Progress::Status(s)),
                Progress::Check(false, t) => bad.lock().unwrap().push(t.trim_start_matches("Проверьте вручную: ").to_owned()),
                _ => {}
            };
            for (from, to) in refine::run(checker, &format!("```bsl\n{text}\n```"), say, &code_ask).await {
                if text.trim_end() == from.trim_end() { *text = to } else { *text = text.replace(&from, &to) }
            }
            left.extend(bad.into_inner().unwrap());
        }
    }
    dedupe(&mut code.object, &names);
    Ok(code)
}

/// Что показать человеку: состав одной строкой на раздел.
pub fn summary(s: &Spec) -> Vec<(&'static str, String)> {
    let field = |f: &spec::Field| format!("{} ({})", f.title, if f.ty() == Type::File { "выбор файла".into() } else { f.ty().text() });
    let join = |v: Vec<String>| v.join(", ");
    let mut out = vec![];
    let mut add = |name, text: String| if !text.is_empty() { out.push((name, text)) };
    if s.kind == Kind::Report {
        add("Поля", join(spec::query_fields(&s.query)));
        add("Группировки", s.groups.join(" → "));
        add("Итоги", join(s.totals.clone()));
        add("Параметры", join(s.params.iter().map(|p| p.title.clone()).collect()));
        add("Отборы", join(s.filters.clone()));
    } else {
        add("Реквизиты", join(s.attributes.iter().map(field).collect()));
        for t in &s.sections {
            add("Таблица", format!("{}: {}", t.title, join(t.columns.iter().map(|c| c.title.clone()).collect())));
        }
        add("Команды", join(s.commands.iter().map(|c| c.title.clone()).collect()));
        add("Пересчёт", join(s.changes.iter().map(|c| format!("при изменении {}", c.field)).collect()));
    }
    out
}

/// Модули и запрос для показа в панели.
pub fn sources(m: &Made) -> Vec<(&'static str, String)> {
    if m.spec.kind == Kind::Report {
        return vec![("Запрос", m.spec.query.clone())];
    }
    vec![("Модуль объекта", onec::object_module(&m.spec, &m.code)), ("Модуль формы", onec::form_module(&m.spec, &m.code))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onec::tests as sample;

    #[test]
    fn takes_method_from_answer() {
        let c = Command { name: "Загрузить".into(), file: true, ..Default::default() };
        let a = "Вот:\n```bsl\n&НаСервере\n// Загрузка\nПроцедура Загрузить() Экспорт\n\tА = 1;\nКонецПроцедуры\n\nФункция Б()\n\tВозврат 1;\nКонецФункции\n```";
        let m = method_of(&c, a).unwrap();
        assert!(m.starts_with("// Загрузка\nПроцедура Загрузить(ИмяФайла) Экспорт\n") && m.contains("Функция Б()") && !m.contains('&'), "{m}");
        assert!(method_of(&c, "Не могу").is_none());
        // Другое имя главной процедуры приводится к нужному.
        assert!(method_of(&c, "```bsl\nПроцедура ЗагрузитьДанные(Файл)\nКонецПроцедуры\n```").unwrap().starts_with("Процедура Загрузить(ИмяФайла) Экспорт"));
    }
    #[test]
    fn finds_unknown_columns() {
        let (s, _) = sample::processing();
        let code = "Процедура А()\n\tДля Каждого Стр Из Товары Цикл\n\t\tСтр.Сумма = Стр.Количество * Стр.Скидка;\n\tКонецЦикла;\n\tН = Товары.Добавить();\n\tН.НомерСтроки = 1;\n\tН.Артикул = 2;\nКонецПроцедуры\nПроцедура Б()\n\tДля Каждого Стр Из Другие Цикл\n\t\tСтр.Нет = 1;\n\tКонецЦикла;\n\tДля Каждого Стр Из Товары Цикл\n\tКонецЦикла;\nКонецПроцедуры";
        let u = unknown_columns(&s, code);
        assert_eq!(u.len(), 2, "{u:?}");
        assert!(u[0].contains("колонки Скидка") && u[1].contains("колонки Артикул"));
    }
    #[test]
    fn one_helper_for_two_commands() {
        let f = "Функция Найти1()\n\tВозврат 1;\nКонецФункции";
        let mut v = vec![format!("Процедура А()\nКонецПроцедуры\n\n{f}"), format!("Процедура Б()\nКонецПроцедуры\n\n{f}")];
        dedupe(&mut v, &["А".into(), "Б".into()]);
        assert!(v[0].contains("Найти1") && !v[1].contains("Найти1") && v[1].contains("Процедура Б"));
    }
    #[test]
    fn handler_body() {
        assert_eq!(body_of("```bsl\n&НаКлиенте\nПроцедура А(Элемент)\n\tЕсли Б Тогда\n\t\tВ = 1;\n\tКонецЕсли;\nКонецПроцедуры\n```"), "Если Б Тогда\n\tВ = 1;\nКонецЕсли;");
    }
    #[tokio::test]
    async fn repairs_design_and_keeps_old_code() {
        let answers = Mutex::new(vec!["не JSON", r#"{"имя":"Тест","реквизиты":[{"имя":"Склад","тип":"Строка"}],"команды":[{"имя":"Один","что_делает":"а"}]}"#, "```bsl\nПроцедура Один() Экспорт\n\tСклад = 1;\nКонецПроцедуры\n```"].into_iter().rev().collect::<Vec<_>>());
        let job = |prev| Job { kind: Kind::Processing, request: "сделай".into(), prev, project: None, platform: None, work: ".".into(), out: ".".into(), style: false };
        let ask = |_: Query| { let a = answers.lock().unwrap().pop().unwrap().to_owned(); async move { Ok::<_, String>(a) } };
        let m = run(job(None), None, |_| (), ask).await.unwrap();
        assert!(m.code.object[0].contains("Склад = 1") && m.path.is_none());
        // Состав не изменился: код прежний, модель о нём не спрашивают.
        answers.lock().unwrap().push(r#"{"имя":"Тест","реквизиты":[{"имя":"Склад","тип":"Строка"}],"команды":[{"имя":"Один","что_делает":"а"}]}"#);
        assert_eq!(run(job(Some(m.clone())), None, |_| (), ask).await.unwrap(), m);
    }

    /// Настоящие модель, проверка и 1С: AI1C_HOME, AI1C_OUT, AI1C_CASE=номер, запуск с --ignored --nocapture.
    #[tokio::test]
    #[ignore]
    async fn real_make() {
        use crate::engine::{Engine, Role};
        let cases = [
            (Kind::Processing, "Обработка для установки цен: выбираем файл Excel, в нём артикул и цена, вид цен из справочника ВидыЦен и дату. Загружаем в таблицу товаров с номенклатурой, ценой, количеством и суммой, сумма считается сама. Вторая кнопка записывает цены в регистр сведений ЦеныНоменклатуры."),
            (Kind::Report, "Отчёт по остаткам товаров на складах на дату из регистра накопления ТоварыНаСкладах, сгруппировать по складу и номенклатуре, отбор по складу"),
            (Kind::Processing, "Пометить на удаление контрагентов без ИНН: показать их списком с флажком, кнопки Заполнить и Пометить выбранные"),
        ];
        let out = PathBuf::from(std::env::var("AI1C_OUT").unwrap());
        let (kind, text) = cases[std::env::var("AI1C_CASE").map_or(0, |c| c.parse().unwrap())];
        let (e, cfg, checker) = (Engine::new(), crate::config::Config::default(), Checker::default());
        let link = e.link(Role::Chat, &cfg.local_chat, true, |s| println!("{s}")).await.unwrap();
        checker.warm().await;
        let t = std::time::Instant::now();
        let say = |p| match p {
            Progress::Status(s) => println!("{:.0?} {s}", t.elapsed()),
            Progress::Check(ok, s) => println!("{:.0?} {ok} {s}", t.elapsed()),
            Progress::Tool(s) => println!("  {s}"),
            _ => {}
        };
        let job = |prev, request: &str| Job { kind, request: request.into(), prev, project: std::env::var_os("AI1C_CFG").map(Into::into), platform: onec::platform(None), work: out.join("work"), out: out.join("made"), style: false };
        let ask = |q: Query| { let link = link.clone(); let t = std::time::Instant::now(); async move { let r = crate::local::once(link, q, |_| ()).await; println!("<<< {:.0?}\n{}\n>>>", t.elapsed(), r.as_deref().unwrap_or_else(|e| e)); r } };
        let mut m = run(job(None, text), Some(&checker), say, ask).await.unwrap();
        if let Ok(more) = std::env::var("AI1C_MORE") {
            m = run(job(Some(m), &more), Some(&checker), say, ask).await.unwrap();
        }
        println!("{:#?}\n{:?}", m.spec, m.path);
        for (n, s) in sources(&m) {
            println!("===== {n}\n{s}");
        }
    }
}
