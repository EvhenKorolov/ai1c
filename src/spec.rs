//! Описание обработки или отчёта. Модель заполняет только его и тела процедур,
//! а файлы 1С по нему строит программа: в XML формы и СКД модели ошибаются почти всегда.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    #[serde(rename = "обработка")]
    Processing,
    #[serde(rename = "отчет")]
    Report,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Field {
    #[serde(rename = "имя")]
    pub name: String,
    #[serde(rename = "заголовок", default)]
    pub title: String,
    #[serde(rename = "тип", default)]
    pub kind: String,
    #[serde(rename = "обязательный", default)]
    pub required: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Section {
    #[serde(rename = "имя")]
    pub name: String,
    #[serde(rename = "заголовок", default)]
    pub title: String,
    #[serde(rename = "колонки", default)]
    pub columns: Vec<Field>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Command {
    #[serde(rename = "имя")]
    pub name: String,
    #[serde(rename = "заголовок", default)]
    pub title: String,
    #[serde(rename = "что_делает", default)]
    pub task: String,
    /// Перед запуском передать на сервер выбранный файл.
    #[serde(rename = "читает_файл", default)]
    pub file: bool,
}

/// Обработчик изменения поля на форме.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Change {
    /// «Реквизит» или «ТабличнаяЧасть.Колонка».
    #[serde(rename = "поле")]
    pub field: String,
    #[serde(rename = "что_делает", default)]
    pub task: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spec {
    #[serde(rename = "вид")]
    pub kind: Kind,
    #[serde(rename = "имя")]
    pub name: String,
    #[serde(rename = "заголовок")]
    pub title: String,
    #[serde(rename = "реквизиты")]
    pub attributes: Vec<Field>,
    #[serde(rename = "табличные_части")]
    pub sections: Vec<Section>,
    #[serde(rename = "команды")]
    pub commands: Vec<Command>,
    #[serde(rename = "при_изменении")]
    pub changes: Vec<Change>,
    /// Только у отчёта.
    #[serde(rename = "запрос")]
    pub query: String,
    #[serde(rename = "параметры")]
    pub params: Vec<Field>,
    #[serde(rename = "группировки")]
    pub groups: Vec<String>,
    #[serde(rename = "итоги")]
    pub totals: Vec<String>,
    #[serde(rename = "отборы")]
    pub filters: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    /// Ноль: неограниченная.
    Text(u32),
    Number(u8, u8),
    Date,
    DateTime,
    Bool,
    /// Путь к файлу: на форме кнопка выбора, на сервер передаётся сам файл.
    File,
    Ref(&'static RefKind, String),
}

/// Вид ссылочного типа.
#[derive(Debug, PartialEq)]
pub struct RefKind {
    /// Как в языке: СправочникСсылка.
    pub ru: &'static str,
    /// Как в XML: CatalogRef.
    pub en: &'static str,
    /// Тег объекта и папка выгрузки.
    pub tag: &'static str,
    pub dir: &'static str,
}

pub static REFS: [RefKind; 7] = [
    RefKind { ru: "СправочникСсылка", en: "CatalogRef", tag: "Catalog", dir: "Catalogs" },
    RefKind { ru: "ДокументСсылка", en: "DocumentRef", tag: "Document", dir: "Documents" },
    RefKind { ru: "ПеречислениеСсылка", en: "EnumRef", tag: "Enum", dir: "Enums" },
    RefKind { ru: "ПланВидовХарактеристикСсылка", en: "ChartOfCharacteristicTypesRef", tag: "ChartOfCharacteristicTypes", dir: "ChartsOfCharacteristicTypes" },
    RefKind { ru: "ПланСчетовСсылка", en: "ChartOfAccountsRef", tag: "ChartOfAccounts", dir: "ChartsOfAccounts" },
    RefKind { ru: "ПланОбменаСсылка", en: "ExchangePlanRef", tag: "ExchangePlan", dir: "ExchangePlans" },
    RefKind { ru: "ЗадачаСсылка", en: "TaskRef", tag: "Task", dir: "Tasks" },
];

impl Type {
    pub fn parse(s: &str) -> Option<Type> {
        let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        let (head, tail) = s.split_once(['(', '.']).unwrap_or((&s, ""));
        let nums: Vec<u32> = tail.trim_end_matches(')').split([',', '.']).filter_map(|n| n.parse().ok()).collect();
        Some(match head.to_lowercase().as_str() {
            "строка" => Type::Text(nums.first().copied().unwrap_or(0).min(1024)),
            "число" | "целое" | "сумма" => {
                let len = nums.first().copied().unwrap_or(15).clamp(1, 32) as u8;
                Type::Number(len, nums.get(1).copied().unwrap_or(if nums.is_empty() && head.to_lowercase() != "целое" { 2 } else { 0 }).min(len as u32 - 1) as u8)
            }
            "дата" => if tail.to_lowercase().starts_with("датаивремя") { Type::DateTime } else { Type::Date },
            "датавремя" | "датаивремя" => Type::DateTime,
            "булево" => Type::Bool,
            "файл" => Type::File,
            h => {
                let name = ident(tail)?;
                Type::Ref(REFS.iter().find(|r| h == r.ru.to_lowercase() || h == r.ru.trim_end_matches("Ссылка").to_lowercase())?, name)
            }
        })
    }

    /// Каноническая запись для модели и человека.
    pub fn text(&self) -> String {
        match self {
            Type::Text(0) => "Строка".into(),
            Type::Text(n) => format!("Строка({n})"),
            Type::Number(a, b) => format!("Число({a},{b})"),
            Type::Date => "Дата".into(),
            Type::DateTime => "ДатаВремя".into(),
            Type::Bool => "Булево".into(),
            Type::File => "Файл".into(),
            Type::Ref(k, n) => format!("{}.{n}", k.ru),
        }
    }
}

impl Field {
    /// Тип уже проверен в `normalize`.
    pub fn ty(&self) -> Type {
        Type::parse(&self.kind).unwrap_or(Type::Text(0))
    }
}

/// Имя в правилах 1С: буквы, цифры, подчёркивание, не с цифры. Пробелы склеиваются в ВерблюжийРегистр.
pub fn ident(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut up = true;
    for c in s.trim().chars() {
        if c.is_alphanumeric() || c == '_' {
            if up { out.extend(c.to_uppercase()) } else { out.push(c) }
            up = false;
        } else {
            up = true;
        }
    }
    let out: String = out.chars().skip_while(|c| c.is_numeric()).take(80).collect();
    (!out.is_empty()).then_some(out)
}

/// «КоличествоОстаток» в «Количество остаток».
pub fn human(name: &str) -> String {
    let c: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for i in 0..c.len() {
        let next_lower = c.get(i + 1).is_some_and(|n| n.is_lowercase());
        let after_lower = i > 0 && (c[i - 1].is_lowercase() || c[i - 1].is_numeric());
        if c[i] == '_' {
            out.push(' ');
        } else if i > 0 && c[i].is_uppercase() && (after_lower || next_lower) {
            out.push(' ');
            // Сокращения вроде ИНН остаются прописными.
            let short = after_lower && "ВСКОУИ".contains(c[i]) && c.get(i + 2).is_some_and(|n| n.is_lowercase());
            if next_lower || short { out.extend(c[i].to_lowercase()) } else { out.push(c[i]) }
        } else {
            out.push(c[i]);
        }
    }
    out
}

/// Имена, занятые методами формы и объекта: процедура с таким именем не скомпилируется.
const TAKEN: [&str; 24] = [
    "закрыть", "открыть", "прочитать", "записать", "активизировать", "проверитьзаполнение", "метаданные", "получитьформу", "объект", "отчет", "параметры",
    "элементы", "команды", "заголовок", "этаформа", "этотобъект", "обновитьотображениеданных", "открыта", "модифицированность", "сообщить", "выполнить", "вычислить",
    "результат", "данныерасшифровки",
];

/// Слова языка: именем быть не могут.
const WORDS: [&str; 27] = [
    "если", "тогда", "иначе", "иначеесли", "конецесли", "для", "каждого", "из", "по", "пока", "цикл", "конеццикла", "процедура", "функция", "возврат", "новый", "и",
    "или", "не", "попытка", "исключение", "перем", "экспорт", "истина", "ложь", "неопределено", "null",
];

struct Names(HashSet<String>);
impl Names {
    fn take(&mut self, raw: &str, fallback: &str, taken: &[&str]) -> String {
        let mut base = ident(raw).unwrap_or_else(|| fallback.into());
        if taken.contains(&base.to_lowercase().as_str()) || WORDS.contains(&base.to_lowercase().as_str()) {
            base = format!("{fallback}{base}");
        }
        let mut name = base.clone();
        let mut n = 2;
        while !self.0.insert(name.to_lowercase()) {
            name = format!("{base}{n}");
            n += 1;
        }
        name
    }
}

fn title(t: &str, name: &str) -> String {
    if t.trim().is_empty() { human(name) } else { t.trim().trim_end_matches(':').chars().take(120).collect() }
}

/// Поля результата: псевдонимы последнего запроса пакета.
pub fn query_fields(q: &str) -> Vec<String> {
    let clean: String = q.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n");
    let last = clean.split(';').rfind(|p| !p.trim().is_empty()).unwrap_or("");
    let (mut depth, mut word, mut items, mut cur, mut on) = (0i32, String::new(), vec![], String::new(), false);
    // Посимвольный разбор: запятые и слово ИЗ внутри скобок не считаются.
    for c in last.chars().chain([' ']) {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        let w = word.to_lowercase();
        if depth == 0 && !on && (w == "выбрать" || w == "select") {
            on = true;
            word.clear();
        } else if depth == 0 && on && matches!(w.as_str(), "из" | "from" | "поместить" | "into" | "объединить" | "union" | "сгруппировать" | "упорядочить") {
            word.clear();
            break;
        }
        if on {
            cur.push_str(&word);
        }
        word.clear();
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if on && depth == 0 && c == ',' {
            items.push(std::mem::take(&mut cur));
        } else if on {
            cur.push(c);
        }
    }
    items.push(cur);
    let mut out: Vec<String> = vec![];
    for i in items {
        let Some(name) = i.split(|c: char| !(c.is_alphanumeric() || c == '_')).rfind(|w| !w.is_empty()) else { continue };
        if !i.trim_end().ends_with(['*', ')']) && !name.chars().all(|c| c.is_numeric()) && !out.iter().any(|o| o == name) {
            out.push(name.to_owned());
        }
    }
    out
}

/// Имена параметров запроса без «&».
pub fn query_params(q: &str) -> Vec<String> {
    let re = regex::Regex::new(r"&([\p{L}_][\p{L}\p{N}_]*)").unwrap();
    let mut out: Vec<String> = vec![];
    for c in re.captures_iter(q) {
        if !out.iter().any(|o| o.to_lowercase() == c[1].to_lowercase()) {
            out.push(c[1].to_owned());
        }
    }
    out
}

impl Spec {
    /// Привести к тому, что платформа примет. Возвращает замечания для человека.
    pub fn normalize(&mut self) -> Vec<String> {
        let mut notes = vec![];
        let word = if self.kind == Kind::Report { "Отчет" } else { "Обработка" };
        self.name = ident(&self.name).unwrap_or_else(|| format!("Новая{word}"));
        self.title = title(&self.title, &self.name);
        let mut names = Names(HashSet::new());
        let mut fix = |f: &mut Field, names: &mut Names, file: bool| {
            f.name = names.take(&f.name, "Реквизит", &["ссылка", "объект", "номерстроки", "отчет", "элементы", "команды", "параметры"]);
            f.title = title(&f.title, &f.name);
            f.kind = match Type::parse(&f.kind) {
                Some(Type::File) if !file => "Строка".into(),
                Some(t) => t.text(),
                None => {
                    notes.push(format!("Тип «{}» реквизита {} не распознан, взята строка", f.kind, f.name));
                    "Строка".into()
                }
            };
        };
        if self.kind == Kind::Report {
            // Данные отчёта описывает схема, остальное только запутает.
            self.sections.clear();
            self.commands.clear();
            self.changes.clear();
            self.attributes.clear();
        }
        let mut files = 0;
        for a in &mut self.attributes {
            fix(a, &mut names, true);
            // Файл передаётся на сервер один.
            if a.ty() == Type::File {
                files += 1;
                if files > 1 {
                    a.kind = "Строка".into();
                }
            }
        }
        for s in &mut self.sections {
            s.name = names.take(&s.name, "Таблица", &TAKEN);
            s.title = title(&s.title, &s.name);
            let mut own = Names(HashSet::new());
            for c in &mut s.columns {
                fix(c, &mut own, false);
            }
        }
        self.sections.retain(|s| !s.columns.is_empty());
        for c in &mut self.commands {
            c.name = names.take(&c.name, "Команда", &TAKEN);
            c.title = title(&c.title, &c.name);
        }
        if self.kind == Kind::Processing && self.commands.is_empty() {
            self.commands.push(Command { name: names.take("ВыполнитьОбработку", "Команда", &[]), title: "Выполнить".into(), task: self.title.clone(), file: false });
        }
        let has_file = self.file().is_some();
        for c in &mut self.commands {
            c.file &= has_file;
        }
        if has_file && !self.commands.iter().any(|c| c.file) {
            self.commands[0].file = true;
        }
        let paths: Vec<String> = self.paths();
        self.changes.retain_mut(|c| {
            let want = c.field.trim().trim_start_matches("Объект.").to_lowercase();
            match paths.iter().find(|p| p.to_lowercase() == want) {
                Some(p) => {
                    c.field = p.clone();
                    !c.task.trim().is_empty()
                }
                None => false,
            }
        });
        let mut seen = HashSet::new();
        self.changes.retain(|c| seen.insert(c.field.clone()));
        if self.kind == Kind::Report {
            notes.extend(self.normalize_report());
        }
        notes
    }

    fn normalize_report(&mut self) -> Vec<String> {
        let mut notes = vec![];
        // Модель могла прислать текст запроса как строку модуля.
        self.query = self
            .query
            .trim()
            .trim_matches('"')
            .lines()
            .map(|l| l.trim_start().strip_prefix('|').map_or(l, |r| r).trim_end())
            .collect::<Vec<_>>()
            .join("\n");
        let fields = query_fields(&self.query);
        let real = |v: &mut Vec<String>, what: &str, notes: &mut Vec<String>| {
            let mut seen = HashSet::new();
            v.retain_mut(|g| {
                let want = g.trim().to_lowercase();
                match fields.iter().find(|f| f.to_lowercase() == want) {
                    Some(f) => {
                        *g = f.clone();
                        seen.insert(want)
                    }
                    None => {
                        notes.push(format!("{what} «{g}» пропущено: такого поля нет в запросе"));
                        false
                    }
                }
            });
        };
        real(&mut self.groups, "Поле группировки", &mut notes);
        real(&mut self.totals, "Поле итога", &mut notes);
        real(&mut self.filters, "Поле отбора", &mut notes);
        let totals = self.totals.clone();
        self.groups.retain(|g| !totals.contains(g));
        let used = query_params(&self.query);
        self.params.retain_mut(|p| match used.iter().find(|u| u.to_lowercase() == p.name.trim().trim_start_matches('&').to_lowercase()) {
            Some(u) => {
                p.name = u.clone();
                true
            }
            None => false,
        });
        for u in used {
            if !self.params.iter().any(|p| p.name == u) {
                let l = u.to_lowercase();
                let date = ["дата", "дату", "период", "начало", "конец", "оконч"].iter().any(|k| l.contains(k));
                self.params.push(Field { name: u, kind: if date { "Дата".into() } else { String::new() }, ..Default::default() });
            }
        }
        for p in &mut self.params {
            p.title = title(&p.title, &p.name);
            p.kind = Type::parse(&p.kind).map_or(String::new(), |t| t.text());
        }
        notes
    }

    /// Поля объекта, как их видит форма.
    pub fn paths(&self) -> Vec<String> {
        let own = self.attributes.iter().map(|a| a.name.clone());
        own.chain(self.sections.iter().flat_map(|s| s.columns.iter().map(move |c| format!("{}.{}", s.name, c.name)))).collect()
    }

    pub fn file(&self) -> Option<&Field> {
        self.attributes.iter().find(|a| a.ty() == Type::File)
    }

    /// Ссылочные типы, которые нужны для сборки.
    pub fn refs(&self) -> Vec<(&'static RefKind, String)> {
        let all = self.attributes.iter().chain(self.sections.iter().flat_map(|s| &s.columns)).chain(&self.params);
        let mut out: Vec<(&'static RefKind, String)> = vec![];
        for f in all {
            if let Type::Ref(k, n) = f.ty()
                && !out.iter().any(|(a, b)| *a == k && b.to_lowercase() == n.to_lowercase())
            {
                out.push((k, n));
            }
        }
        out
    }

    /// Чего не хватает, чтобы собирать. Текст уходит модели.
    pub fn missing(&self) -> Option<String> {
        if self.kind == Kind::Report {
            if self.query.trim().is_empty() {
                return Some("Нет текста запроса.".into());
            }
            if query_fields(&self.query).is_empty() {
                return Some("В запросе не найдены поля. Перечисли поля явно, у каждого псевдоним через КАК, звёздочку не используй.".into());
            }
        } else if self.attributes.is_empty() && self.sections.is_empty() {
            return Some("Нет ни одного реквизита и ни одной табличной части.".into());
        }
        None
    }

    /// Описание для запроса модели при написании кода.
    pub fn brief(&self) -> String {
        let mut out = format!("Обработка {} («{}»).\n", self.name, self.title);
        if !self.attributes.is_empty() {
            out.push_str("Реквизиты:\n");
            for a in &self.attributes {
                out.push_str(&format!("- {}: {} ({})\n", a.name, a.kind, a.title));
            }
        }
        for s in &self.sections {
            let cols: Vec<String> = s.columns.iter().map(|c| format!("{}: {}", c.name, c.kind)).collect();
            out.push_str(&format!("Табличная часть {}, колонки: {}\n", s.name, cols.join("; ")));
        }
        out
    }
}

fn field_schema(types: &str) -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["имя", "заголовок", "тип"], "properties": {
        "имя": {"type": "string"}, "заголовок": {"type": "string"},
        "тип": {"type": "string", "pattern": types}, "обязательный": {"type": "boolean"}}})
}

/// Схема ответа: движок не даст модели выйти за неё.
pub fn schema(kind: Kind) -> Value {
    let refs = "(Справочник|Документ|Перечисление|ПланВидовХарактеристик|ПланСчетов|ПланОбмена|Задача)Ссылка\\\\.[А-Яа-яA-Za-z0-9_]{1,60}".replace("\\\\", "\\");
    let base = "Строка\\([0-9]{1,4}\\)|Строка|Число\\([0-9]{1,2},[0-9]{1,2}\\)|Дата|ДатаВремя|Булево";
    let col = field_schema(&format!("^({base}|{refs})$"));
    let own = field_schema(&format!("^({base}|Файл|{refs})$"));
    let text = json!({"type": "string"});
    let list = |v: &Value, max: usize| json!({"type": "array", "items": v, "maxItems": max});
    let task = |k: &str| json!({"type": "object", "additionalProperties": false, "required": [k, "что_делает"], "properties": {k: text, "заголовок": text, "что_делает": text, "читает_файл": {"type": "boolean"}}});
    let (props, required) = match kind {
        Kind::Processing => (
            json!({"имя": text, "заголовок": text, "реквизиты": list(&own, 20),
                "табличные_части": list(&json!({"type": "object", "additionalProperties": false, "required": ["имя", "заголовок", "колонки"],
                    "properties": {"имя": text, "заголовок": text, "колонки": list(&col, 20)}}), 4),
                "команды": list(&task("имя"), 6), "при_изменении": list(&task("поле"), 6)}),
            json!(["имя", "заголовок", "реквизиты", "табличные_части", "команды", "при_изменении"]),
        ),
        Kind::Report => (
            json!({"имя": text, "заголовок": text, "запрос": text, "параметры": list(&col, 8), "группировки": list(&text, 5), "итоги": list(&text, 10), "отборы": list(&text, 8)}),
            json!(["имя", "заголовок", "запрос", "параметры", "группировки", "итоги", "отборы"]),
        ),
    };
    json!({"type": "object", "additionalProperties": false, "properties": props, "required": required})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn types() {
        for (s, t) in [("Строка(50)", "Строка(50)"), ("строка", "Строка"), ("Число(15, 3)", "Число(15,3)"), ("Число", "Число(15,2)"), ("Справочник.Номенклатура", "СправочникСсылка.Номенклатура"), ("ДокументСсылка.Заказ клиента", "ДокументСсылка.Заказклиента"), ("Дата", "Дата")] {
            assert_eq!(Type::parse(s).unwrap().text(), t);
        }
        assert!(Type::parse("ТаблицаЗначений").is_none() && Type::parse("СправочникСсылка").is_none());
    }
    #[test]
    fn names() {
        assert_eq!(ident("дата начала (отчёт)").unwrap(), "ДатаНачалаОтчёт");
        assert_eq!(ident("1 цена").unwrap(), "Цена");
        assert_eq!(human("КоличествоОстаток"), "Количество остаток");
        assert_eq!(human("ИННКонтрагента"), "ИНН контрагента");
        assert_eq!(human("ЗаписатьВЦеныНоменклатуры"), "Записать в цены номенклатуры");
    }
    #[test]
    fn fields_and_params_of_query() {
        let q = "ВЫБРАТЬ Т.Ссылка КАК Ссылка ПОМЕСТИТЬ ВТ ИЗ Справочник.Т КАК Т;\nВЫБРАТЬ РАЗРЕШЕННЫЕ // отбор\n Т.Склад КАК Склад,\n ЕСТЬNULL(Т.Кол, 0) КАК Количество, ВЫБОР КОГДА Т.А В (ВЫБРАТЬ 1 ИЗ ВТ) ТОГДА 1 КОНЕЦ КАК Знак, Т.Цена\nИЗ ВТ КАК Т ГДЕ Т.Дата >= &НачалоПериода И Т.Д <= &началоПериода";
        assert_eq!(query_fields(q), ["Склад", "Количество", "Знак", "Цена"]);
        assert_eq!(query_params(q), ["НачалоПериода"]);
    }
    #[test]
    fn normalizes() {
        let mut s: Spec = serde_json::from_value(json!({"имя": "загрузка цен", "реквизиты": [{"имя": "Объект", "тип": "Что-то"}, {"имя": "Склад", "тип": "Справочник.Склады"}],
            "табличные_части": [{"имя": "Склад", "колонки": [{"имя": "Цена", "тип": "Число(10,2)"}, {"имя": "Цена", "тип": "Файл"}]}],
            "команды": [{"имя": "Записать"}], "при_изменении": [{"поле": "объект.склад", "что_делает": "а"}, {"поле": "Нет", "что_делает": "б"}]}))
        .unwrap();
        let notes = s.normalize();
        assert_eq!((s.name.as_str(), s.attributes[0].name.as_str(), s.attributes[0].kind.as_str()), ("ЗагрузкаЦен", "РеквизитОбъект", "Строка"));
        assert_eq!((s.sections[0].name.as_str(), s.sections[0].columns[1].name.as_str(), s.commands[0].name.as_str()), ("Склад2", "Цена2", "КомандаЗаписать"));
        assert_eq!((notes.len(), s.refs().len(), s.missing()), (1, 1, None));
    }
    #[test]
    fn normalizes_report() {
        let mut s = Spec { kind: Kind::Report, query: "\"ВЫБРАТЬ\n|\tА.Склад КАК Склад, А.К КАК Количество\n|ИЗ Т КАК А ГДЕ А.Д > &ДатаОтчета\"".into(), groups: vec!["склад".into(), "Нет".into()], totals: vec!["Количество".into()], ..Default::default() };
        assert_eq!(s.normalize().len(), 1);
        assert_eq!((s.groups[0].as_str(), s.params[0].kind.as_str(), s.query.contains('|')), ("Склад", "Дата", false));
    }
}
