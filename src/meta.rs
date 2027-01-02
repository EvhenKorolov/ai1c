//! Состав объектов конфигурации с типами реквизитов: для подсказок, запросов и регистров.
use crate::project;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Attr {
    pub name: String,
    pub title: String,
    pub types: Vec<String>,
}

impl Attr {
    pub fn new(name: impl Into<String>, types: &[&str]) -> Self {
        Self { name: name.into(), title: String::new(), types: types.iter().map(|t| (*t).to_owned()).collect() }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Section {
    pub name: String,
    pub title: String,
    pub attrs: Vec<Attr>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Object {
    pub kind: String,
    pub name: String,
    pub title: String,
    pub dims: Vec<Attr>,
    pub res: Vec<Attr>,
    pub attrs: Vec<Attr>,
    pub sections: Vec<Section>,
    /// Значения перечисления.
    pub values: Vec<Attr>,
    /// Предопределённые данные менеджера.
    pub fixed: Vec<String>,
    /// Регистр сведений хранит значения по датам.
    pub periodic: bool,
    /// Записи регистра пишет документ.
    pub recorder: bool,
    /// У регистра накопления считаются остатки, иначе только обороты.
    pub balance: bool,
    /// Регистр бухгалтерии: у счёта в проводке есть дебет и кредит.
    pub correspondence: bool,
    /// Регистры, в которые пишет документ.
    pub moves: Vec<String>,
    pub forms: Vec<String>,
    pub owners: Vec<String>,
}

/// Вид объекта: имя в языке, папка выгрузки, начало типа в XML.
const KINDS: [(&str, &str, &str); 19] = [
    ("Справочник", "Catalogs", "Catalog"),
    ("Документ", "Documents", "Document"),
    ("Перечисление", "Enums", "Enum"),
    ("ПланВидовХарактеристик", "ChartsOfCharacteristicTypes", "ChartOfCharacteristicTypes"),
    ("ПланСчетов", "ChartsOfAccounts", "ChartOfAccounts"),
    ("ПланВидовРасчета", "ChartsOfCalculationTypes", "ChartOfCalculationTypes"),
    ("БизнесПроцесс", "BusinessProcesses", "BusinessProcess"),
    ("Задача", "Tasks", "Task"),
    ("ПланОбмена", "ExchangePlans", "ExchangePlan"),
    ("РегистрНакопления", "AccumulationRegisters", "AccumulationRegister"),
    ("РегистрСведений", "InformationRegisters", "InformationRegister"),
    ("РегистрБухгалтерии", "AccountingRegisters", "AccountingRegister"),
    ("РегистрРасчета", "CalculationRegisters", "CalculationRegister"),
    ("Отчет", "Reports", "Report"),
    ("Обработка", "DataProcessors", "DataProcessor"),
    ("Константа", "Constants", "Constant"),
    ("ЖурналДокументов", "DocumentJournals", "DocumentJournal"),
    // В выгрузке конфигурации их нет, состав читает модуль around.
    ("ВнешняяОбработка", "", "ExternalDataProcessor"),
    ("ВнешнийОтчет", "", "ExternalReport"),
];

/// Папки выгрузки с объектами.
pub fn folders() -> impl Iterator<Item = &'static str> {
    KINDS.iter().map(|k| k.1).filter(|d| !d.is_empty())
}

/// Вид по имени из XML: «Catalog» это «Справочник».
pub fn kind_en(en: &str) -> Option<&'static str> {
    KINDS.iter().find(|k| k.2 == en).map(|k| k.0)
}

/// Коллекции менеджеров: «Справочники» и вид, к которому они ведут.
pub const MANAGERS: [(&str, &str); 17] = [
    ("Справочники", "Справочник"), ("Документы", "Документ"), ("Перечисления", "Перечисление"), ("ПланыВидовХарактеристик", "ПланВидовХарактеристик"), ("ПланыСчетов", "ПланСчетов"),
    ("ПланыВидовРасчета", "ПланВидовРасчета"), ("БизнесПроцессы", "БизнесПроцесс"), ("Задачи", "Задача"), ("ПланыОбмена", "ПланОбмена"), ("РегистрыНакопления", "РегистрНакопления"),
    ("РегистрыСведений", "РегистрСведений"), ("РегистрыБухгалтерии", "РегистрБухгалтерии"), ("РегистрыРасчета", "РегистрРасчета"), ("Отчеты", "Отчет"), ("Обработки", "Обработка"),
    ("Константы", "Константа"), ("ЖурналыДокументов", "ЖурналДокументов"),
];

/// Вид из начала типа: «СправочникСсылка» это «Справочник».
pub fn kind_of(ty: &str) -> Option<&'static str> {
    let low = ty.to_lowercase();
    KINDS.iter().map(|k| k.0).filter(|k| low.starts_with(&k.to_lowercase())).max_by_key(|k| k.len())
}

/// «cfg:CatalogRef.Валюты» в «СправочникСсылка.Валюты».
pub fn type_name(root: &Path, t: &str, depth: u8) -> Vec<String> {
    let t = t.split_once(':').map_or(t, |x| x.1).trim();
    let one = |s: &str| vec![s.to_owned()];
    match t {
        "string" => return one("Строка"),
        "decimal" => return one("Число"),
        "boolean" => return one("Булево"),
        "dateTime" => return one("Дата"),
        "ValueStorage" => return one("ХранилищеЗначения"),
        "UUID" => return one("УникальныйИдентификатор"),
        "TypeDescription" => return one("ОписаниеТипов"),
        "base64Binary" => return one("ДвоичныеДанные"),
        _ => {}
    }
    let Some((head, name)) = t.split_once('.') else {
        // «AnyRef», «CatalogRef» без имени: любые справочники.
        return head_name(t).map(|h| vec![h]).unwrap_or_default();
    };
    if head == "DefinedType" && depth < 3 {
        let xml = std::fs::read_to_string(root.join("DefinedTypes").join(format!("{name}.xml"))).unwrap_or_default();
        return regex::Regex::new(r"<v8:Type(?:Set)?>([^<]*)</v8:Type(?:Set)?>").unwrap().captures_iter(&xml).flat_map(|c| type_name(root, &c[1], depth + 1)).collect();
    }
    if head == "Characteristic" {
        return vec!["Характеристика".into()];
    }
    head_name(head).map(|h| vec![format!("{h}.{name}")]).unwrap_or_default()
}

fn head_name(h: &str) -> Option<String> {
    if h == "AnyRef" {
        return Some("ЛюбаяСсылка".into());
    }
    let (ru, _, en) = KINDS.iter().filter(|k| h.starts_with(k.2)).max_by_key(|k| k.2.len())?;
    let tail = match &h[en.len()..] {
        "Ref" => "Ссылка",
        "Object" => "Объект",
        "Manager" => "Менеджер",
        "RecordSet" => "НаборЗаписей",
        "Selection" => "Выборка",
        _ => return None,
    };
    Some(format!("{ru}{tail}"))
}

pub fn parse(root: &Path, kind: &str, name: &str, xml: &str) -> Object {
    let re = regex::Regex::new(
        r"<(Attribute|Dimension|Resource|EnumValue|TabularSection|AccountingFlag|ExtDimensionAccountingFlag|AddressingAttribute)\b[^>]*[^/]>|<(/TabularSection|/Properties)>|<Name>([^<]*)</Name>|<v8:content>([^<]*)</v8:content>|<v8:Type(?:Set)?>([^<]*)</v8:Type(?:Set)?>|<(?:Form|Template)>([^<]*)</(Form|Template)>",
    )
    .unwrap();
    let has = |t: &str| xml.contains(t);
    let mut o = Object {
        kind: kind.into(),
        name: name.into(),
        periodic: has("<InformationRegisterPeriodicity>") && !has("<InformationRegisterPeriodicity>Nonperiodical<"),
        recorder: kind != "РегистрСведений" && kind.starts_with("Регистр") || has("<WriteMode>RecorderSubordinate<"),
        balance: !has("<RegisterType>Turnovers<"),
        correspondence: has("<Correspondence>true<"),
        ..Default::default()
    };
    let list = |tag: &str| {
        let body = xml.split_once(&format!("<{tag}>")).and_then(|x| x.1.split_once(&format!("</{tag}>"))).map(|x| x.0).unwrap_or("");
        regex::Regex::new(r">([A-Za-z]+)\.([^<]+)<").unwrap().captures_iter(body).filter_map(|c| Some(format!("{}.{}", KINDS.iter().find(|k| k.2 == &c[1])?.0, &c[2]))).collect::<Vec<_>>()
    };
    (o.moves, o.owners) = (list("RegisterRecords"), list("Owners"));
    // Куда попадёт следующий реквизит; `head`: ещё идут свойства самого объекта.
    let (mut tag, mut current, mut section, mut head, mut wait) = (String::new(), None::<Attr>, false, true, false);
    let put = |o: &mut Object, tag: &str, section: bool, a: Attr| match tag {
        "Dimension" => o.dims.push(a),
        "Resource" => o.res.push(a),
        "EnumValue" => o.values.push(a),
        "TabularSection" => o.sections.push(Section { name: a.name, title: a.title, attrs: vec![] }),
        _ if section => {
            if let Some(s) = o.sections.last_mut() {
                s.attrs.push(a);
            }
        }
        _ => o.attrs.push(a),
    };
    for c in re.captures_iter(xml) {
        if let Some(t) = c.get(1) {
            (tag, wait, head) = (t.as_str().to_owned(), true, false);
        } else if let Some(t) = c.get(2) {
            if t.as_str() == "/TabularSection" {
                section = false;
            } else if let Some(a) = current.take() {
                put(&mut o, &tag, section, a);
                section |= tag == "TabularSection";
            }
            head &= t.as_str() != "/Properties";
        } else if let (Some(n), true) = (c.get(3), wait) {
            wait = false;
            current = Some(Attr { name: n.as_str().to_owned(), ..Default::default() });
        } else if let Some(t) = c.get(4) {
            match &mut current {
                Some(a) if a.title.is_empty() => a.title = t.as_str().to_owned(),
                None if head && o.title.is_empty() => o.title = t.as_str().to_owned(),
                _ => {}
            }
        } else if let Some(t) = c.get(5) {
            let list = type_name(root, t.as_str(), 0);
            match &mut current {
                Some(a) => a.types.extend(list.into_iter().filter(|t| !a.types.contains(t)).collect::<Vec<_>>()),
                // У константы тип стоит в свойствах самого объекта.
                None if head && kind == "Константа" => match o.attrs.first_mut() {
                    Some(a) => a.types.extend(list),
                    None => o.attrs.push(Attr { name: "Значение".into(), types: list, ..Default::default() }),
                },
                None => {}
            }
        } else if let (Some(n), Some(t)) = (c.get(6), c.get(7))
            && t.as_str() == "Form"
        {
            o.forms.push(n.as_str().to_owned());
        }
    }
    let fixed = root.join(KINDS.iter().find(|k| k.0 == kind).map_or("", |k| k.1)).join(name).join("Ext/Predefined.xml");
    if let Ok(x) = std::fs::read_to_string(fixed) {
        o.fixed = regex::Regex::new(r"<Name>([^<]*)</Name>").unwrap().captures_iter(&x).map(|c| c[1].to_owned()).collect();
    }
    o
}

type Cache = HashMap<(PathBuf, String), Option<Arc<Object>>>;
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// Состав, прочитанный из подключённой базы. Он новее выгрузки, пока её не обновят.
static LIVE: Mutex<Option<HashMap<String, Arc<Object>>>> = Mutex::new(None);

/// Подключена база на сервере другой конфигурации, чем выгрузка: выгрузка к ней не относится.
static FOREIGN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn foreign() -> bool {
    FOREIGN.load(std::sync::atomic::Ordering::SeqCst)
}

/// Имена всех объектов подключённой базы: вид, имя, синоним. Нужны, когда выгрузки нет.
static NAMES: Mutex<Option<Arc<Vec<[String; 3]>>>> = Mutex::new(None);

pub fn names() -> Option<Arc<Vec<[String; 3]>>> {
    NAMES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Код для консоли: имена всех объектов.
pub fn ask_names() -> String {
    const LISTS: [(&str, &str); 19] = [("Справочники", "Справочник"), ("Документы", "Документ"), ("Перечисления", "Перечисление"), ("РегистрыСведений", "РегистрСведений"), ("РегистрыНакопления", "РегистрНакопления"), ("РегистрыБухгалтерии", "РегистрБухгалтерии"), ("РегистрыРасчета", "РегистрРасчета"), ("Отчеты", "Отчет"), ("Обработки", "Обработка"), ("ОбщиеМодули", "ОбщийМодуль"), ("Константы", "Константа"), ("ПланыВидовХарактеристик", "ПланВидовХарактеристик"), ("ПланыСчетов", "ПланСчетов"), ("ПланыВидовРасчета", "ПланВидовРасчета"), ("ПланыОбмена", "ПланОбмена"), ("БизнесПроцессы", "БизнесПроцесс"), ("Задачи", "Задача"), ("ЖурналыДокументов", "ЖурналДокументов"), ("ОбщиеФормы", "ОбщаяФорма")];
    let body: String = LISTS.iter().map(|(l, k)| format!("Для Каждого О Из Метаданные.{l} Цикл\nСтроки.Добавить(\"{k}\" + Символы.Таб + О.Имя + Символы.Таб + СтрЗаменить(О.Синоним, Символы.ПС, \" \"));\nКонецЦикла;\n")).collect();
    format!("Строки = Новый Массив;\n{body}Сообщить(СтрСоединить(Строки, Символы.ПС));")
}

pub fn learn_names(said: &str) {
    let all: Vec<[String; 3]> = said.lines().filter_map(|l| { let mut p = l.split('\t').map(str::to_owned); Some([p.next()?, p.next()?, p.next().unwrap_or_default()]) }).collect();
    *NAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(all)).filter(|a| !a.is_empty());
}

/// Подключают или отключают базу: имена и чужой состав от прежней не годятся.
pub fn another() {
    *NAMES.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if FOREIGN.swap(false, std::sync::atomic::Ordering::SeqCst) {
        forget();
    }
}

pub fn live(kind: &str, name: &str) -> Option<Arc<Object>> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&format!("{kind}.{name}").to_lowercase()).cloned()
}

/// Код для консоли: что база знает о себе и состав объектов, строками.
pub fn ask(objects: &[(String, String)]) -> String {
    let head = "Результат = \"К\" + Символы.Таб + Метаданные.Имя + Символы.Таб + ?(КонфигурацияИзменена(), \"да\", \"нет\") + Символы.Таб + ?(КонфигурацияБазыДанныхИзмененаДинамически(), \"да\", \"нет\") + Символы.ПС;\n";
    let body: String = objects.iter().filter_map(|(k, n)| ask_one(k, n)).collect();
    format!("{head}{body}Сообщить(Результат);")
}

/// Состав одного объекта. Виды и имена проверены, в текст попадают только они.
fn ask_one(kind: &str, name: &str) -> Option<String> {
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let parts: &[&str] = match kind {
        "Справочник" | "Документ" | "ПланВидовХарактеристик" | "ПланСчетов" | "ПланВидовРасчета" | "БизнесПроцесс" | "Задача" | "ПланОбмена" | "Отчет" | "Обработка" => &["Реквизиты", "ТабличныеЧасти"],
        "РегистрСведений" | "РегистрНакопления" | "РегистрБухгалтерии" | "РегистрРасчета" => &["Измерения", "Ресурсы", "Реквизиты"],
        _ => return None,
    };
    let row = |list: &str, mark: &str, inner: &str| {
        format!(
            "Для Каждого Р Из {list} Цикл\n\tТипы = \"\";\n\tДля Каждого Т Из Р.Тип.Типы() Цикл\n\t\tМ = Метаданные.НайтиПоТипу(Т);\n\t\tИмяТипа = \"\";\n\t\tЕсли М <> Неопределено Тогда ИмяТипа = М.ПолноеИмя();\n\t\tИначеЕсли Т = Тип(\"Строка\") Тогда ИмяТипа = \"Строка\";\n\t\tИначеЕсли Т = Тип(\"Число\") Тогда ИмяТипа = \"Число\";\n\t\tИначеЕсли Т = Тип(\"Дата\") Тогда ИмяТипа = \"Дата\";\n\t\tИначеЕсли Т = Тип(\"Булево\") Тогда ИмяТипа = \"Булево\";\n\t\tИначеЕсли Т = Тип(\"ХранилищеЗначения\") Тогда ИмяТипа = \"ХранилищеЗначения\";\n\t\tИначеЕсли Т = Тип(\"УникальныйИдентификатор\") Тогда ИмяТипа = \"УникальныйИдентификатор\";\n\t\tКонецЕсли;\n\t\tТипы = Типы + ИмяТипа + \",\";\n\tКонецЦикла;\n\tРезультат = Результат + \"{mark}\" + Символы.Таб + Р.Имя + Символы.Таб + СтрЗаменить(СтрЗаменить(Р.Синоним, Символы.ПС, \" \"), Символы.Таб, \" \") + Символы.Таб + Типы + Символы.ПС;\n{inner}КонецЦикла;\n"
        )
    };
    let mut code = format!("О = Метаданные.НайтиПоПолномуИмени(\"{kind}.{name}\");\nЕсли О <> Неопределено Тогда\nРезультат = Результат + \"О\" + Символы.Таб + О.Имя + Символы.Таб + СтрЗаменить(О.Синоним, Символы.ПС, \" \") + Символы.Таб + \"{kind}\" + Символы.ПС;\n");
    for p in parts {
        code += &match *p {
            "ТабличныеЧасти" => format!("Для Каждого Ч Из О.ТабличныеЧасти Цикл\nРезультат = Результат + \"Ч\" + Символы.Таб + Ч.Имя + Символы.Таб + СтрЗаменить(Ч.Синоним, Символы.ПС, \" \") + Символы.ПС;\n{}КонецЦикла;\n", row("Ч.Реквизиты", "Т", "")),
            "Измерения" => row("О.Измерения", "И", ""),
            "Ресурсы" => row("О.Ресурсы", "Р", ""),
            _ => row("О.Реквизиты", "А", ""),
        };
    }
    code += "Для Каждого Ф Из О.Формы Цикл\nРезультат = Результат + \"Ф\" + Символы.Таб + Ф.Имя + Символы.ПС;\nКонецЦикла;\n";
    Some(code + "КонецЕсли;\n")
}

/// Что рассказала база.
#[derive(Debug, Default, PartialEq, serde::Serialize)]
pub struct Told {
    /// У каких объектов изменился состав.
    pub new: Vec<String>,
    /// База другой конфигурации, чем выгрузка: её составу не верим.
    pub alien: Option<String>,
    /// Изменения сохранены в конфигураторе, но к базе не применены.
    pub unapplied: bool,
    /// Базу обновили после подключения, этот сеанс видит прежний состав.
    pub old: bool,
}

/// Принять ответ базы на вопрос из `ask`.
/// `server`: база на сервере. Её выбрали намеренно, поэтому верим ей, а не выгрузке.
pub fn learn(root: Option<&Path>, said: &str, server: bool) -> Result<Told, String> {
    const BAD: &str = "База ответила не то, что ожидалось";
    let mut lines = said.lines().map(|l| l.split('\t').collect::<Vec<_>>());
    let head = lines.next().filter(|l| l.len() == 4 && l[0] == "К").ok_or(BAD)?;
    let mut told = Told { unapplied: head[2] == "да", old: head[3] == "да", ..Default::default() };
    // Состав из чужой базы только запутает.
    let own = root.and_then(|r| project::read(&r.join("Configuration.xml")).ok()).and_then(|x| Some(x.split_once("<Name>")?.1.split_once("</Name>")?.0.to_owned()));
    if own.is_some_and(|n| n.to_lowercase() != head[1].to_lowercase()) {
        told.alien = Some(head[1].to_owned());
        if !server {
            return Ok(told);
        }
        if !foreign() {
            forget();
            FOREIGN.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let root = root.filter(|_| !foreign());
    let mut found: Vec<Object> = vec![];
    for l in lines {
        let get = |i: usize| l.get(i).copied().unwrap_or("").to_owned();
        if l[0] == "О" {
            found.push(Object { kind: get(3), name: get(1), title: get(2), ..Default::default() });
            continue;
        }
        let list = get(3);
        let types = list.split(',').filter(|t| !t.is_empty()).map(|t| match t.split_once('.') {
            Some((k, n)) => format!("{k}Ссылка.{n}"),
            None => t.to_owned(),
        });
        let attr = Attr { name: get(1), title: get(2), types: types.collect() };
        let Some(o) = found.last_mut() else { continue };
        match l[0] {
            "Ф" => o.forms.push(get(1)),
            "И" => o.dims.push(attr),
            "Р" => o.res.push(attr),
            "А" => o.attrs.push(attr),
            "Ч" => o.sections.push(Section { name: get(1), title: get(2), attrs: vec![] }),
            "Т" => o.sections.last_mut().ok_or(BAD)?.attrs.push(attr),
            _ => {}
        }
    }
    let names = |o: &Object| {
        let one = |a: &Attr| {
            let mut t = a.types.clone();
            t.sort();
            format!("{}:{}", a.name, t.join("|"))
        };
        let mut n: Vec<String> = o.dims.iter().chain(&o.res).chain(&o.attrs).map(one).chain(o.sections.iter().flat_map(|s| std::iter::once(s.name.clone()).chain(s.attrs.iter().map(|a| format!("{}.{}", s.name, one(a)))))).collect();
        n.sort();
        n
    };
    for new in found {
        let was = live(&new.kind, &new.name).or_else(|| object(root?, &new.kind, &new.name));
        if was.as_ref().is_some_and(|w| names(w) == names(&new)) {
            continue;
        }
        told.new.push(format!("{} {}", new.kind, new.name));
        // Формы, движения и предопределённые остаются из выгрузки.
        let forms = if new.forms.is_empty() { was.as_ref().map(|w| w.forms.clone()).unwrap_or_default() } else { new.forms };
        let o = Object { forms, dims: new.dims, res: new.res, attrs: new.attrs, sections: new.sections, kind: new.kind, name: new.name, title: new.title, ..was.as_deref().cloned().unwrap_or_default() };
        LIVE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(format!("{}.{}", o.kind, o.name).to_lowercase(), Arc::new(o));
    }
    Ok(told)
}

pub fn forget() {
    crate::around::forget();
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Объект выгрузки по виду и имени.
pub fn object(root: &Path, kind: &str, name: &str) -> Option<Arc<Object>> {
    let (ru, dir, _) = KINDS.iter().find(|k| k.0.to_lowercase() == kind.to_lowercase() && !k.1.is_empty())?;
    // Имя приходит из текста: только буквы, цифры и подчёркивание, в сторону от папки не уйти.
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    if let Some(o) = live(ru, name) {
        return Some(o);
    }
    let key = (root.to_owned(), format!("{ru}.{name}").to_lowercase());
    if let Some(o) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().get(&key) {
        return o.clone();
    }
    let found = std::fs::read_to_string(root.join(dir).join(format!("{name}.xml"))).ok().map(|x| {
        // Имя пишем как в конфигурации, а не как набрал человек.
        let own = x.split_once("<Name>").and_then(|x| x.1.split_once("</Name>")).map_or(name, |x| x.0).to_owned();
        Arc::new(parse(root, ru, &own, &x))
    });
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(key, found.clone());
    found
}

/// Виртуальные таблицы регистра и их параметры.
pub fn virtual_tables(o: &Object) -> Vec<(&'static str, &'static [&'static str])> {
    match o.kind.as_str() {
        "РегистрНакопления" if o.balance => vec![("Остатки", &["Период", "Условие"]), ("Обороты", &["НачалоПериода", "КонецПериода", "Периодичность", "Условие"]), ("ОстаткиИОбороты", &["НачалоПериода", "КонецПериода", "Периодичность", "МетодДополнения", "Условие"])],
        "РегистрНакопления" => vec![("Обороты", &["НачалоПериода", "КонецПериода", "Периодичность", "Условие"])],
        "РегистрСведений" if o.periodic => vec![("СрезПоследних", &["Период", "Условие"]), ("СрезПервых", &["Период", "Условие"])],
        "РегистрБухгалтерии" => vec![
            ("Остатки", &["Период", "УсловиеСчета", "Субконто", "Условие"]),
            ("Обороты", &["НачалоПериода", "КонецПериода", "Периодичность", "УсловиеСчета", "Субконто", "Условие", "УсловиеКорСчета", "КорСубконто"]),
            ("ОстаткиИОбороты", &["НачалоПериода", "КонецПериода", "Периодичность", "МетодДополнения", "УсловиеСчета", "Субконто", "Условие"]),
            ("ДвиженияССубконто", &["НачалоПериода", "КонецПериода", "Условие", "Порядок", "Первые"]),
        ],
        _ => vec![],
    }
}

/// Поля таблицы запроса: «Документ.Заказ.Товары», «РегистрНакопления.Запасы.Остатки».
pub fn table(root: &Path, path: &str) -> Vec<Attr> {
    let p: Vec<&str> = path.split('.').collect();
    let (Some(kind), Some(name)) = (p.first(), p.get(1)) else { return vec![] };
    let Some(o) = object(root, kind, name) else { return vec![] };
    let own = format!("{}Ссылка.{}", o.kind, o.name);
    let a = |n: &str, t: &[&str]| Attr::new(n, t);
    let mut out = vec![];
    if let Some(part) = p.get(2).map(|s| s.to_lowercase()) {
        if let Some(s) = o.sections.iter().find(|s| s.name.to_lowercase() == part) {
            out = vec![a("Ссылка", &[&own]), a("НомерСтроки", &["Число"])];
            out.extend(s.attrs.iter().cloned());
            return out;
        }
        let res = |list: &[&str]| -> Vec<Attr> { o.res.iter().flat_map(|r| list.iter().map(move |s| Attr { name: format!("{}{s}", r.name), title: r.title.clone(), types: r.types.clone() })).collect() };
        if o.kind == "РегистрБухгалтерии" {
            out.push(a("Счет", &["ПланСчетовСсылка"]));
            out.extend((1..=3).map(|i| a(&format!("Субконто{i}"), &["Характеристика"])));
        }
        match part.as_str() {
            "остатки" => {
                out.extend(o.dims.iter().cloned());
                out.extend(res(if o.kind == "РегистрБухгалтерии" { &["Остаток", "ОстатокДт", "ОстатокКт"] } else { &["Остаток"] }));
            }
            "обороты" => {
                out.push(a("Период", &["Дата"]));
                out.extend(o.dims.iter().cloned());
                out.extend(res(if o.kind == "РегистрБухгалтерии" { &["Оборот", "ОборотДт", "ОборотКт"] } else if o.balance { &["Оборот", "Приход", "Расход"] } else { &["Оборот"] }));
            }
            "остаткииобороты" => {
                out.push(a("Период", &["Дата"]));
                out.extend(o.dims.iter().cloned());
                out.extend(res(if o.kind == "РегистрБухгалтерии" { &["НачальныйОстаток", "ОборотДт", "ОборотКт", "КонечныйОстаток"] } else { &["НачальныйОстаток", "Приход", "Расход", "Оборот", "КонечныйОстаток"] }));
            }
            _ => {
                out.push(a("Период", &["Дата"]));
                out.extend(o.dims.iter().chain(&o.res).chain(&o.attrs).cloned());
            }
        }
        return out;
    }
    match o.kind.as_str() {
        "Справочник" | "ПланВидовХарактеристик" | "ПланСчетов" | "ПланВидовРасчета" | "ПланОбмена" => {
            out = vec![a("Ссылка", &[&own]), a("Код", &["Строка"]), a("Наименование", &["Строка"]), a("ПометкаУдаления", &["Булево"]), a("Родитель", &[&own]), a("ЭтоГруппа", &["Булево"]), a("Предопределенный", &["Булево"])];
            if !o.owners.is_empty() {
                out.push(Attr { name: "Владелец".into(), title: String::new(), types: o.owners.iter().filter_map(|w| w.split_once('.')).map(|(k, n)| format!("{k}Ссылка.{n}")).collect() });
            }
        }
        "Документ" | "БизнесПроцесс" | "Задача" => out = vec![a("Ссылка", &[&own]), a("Номер", &["Строка"]), a("Дата", &["Дата"]), a("Проведен", &["Булево"]), a("ПометкаУдаления", &["Булево"])],
        "Перечисление" => out = vec![a("Ссылка", &[&own]), a("Порядок", &["Число"])],
        "Константа" => {}
        k => {
            if k != "РегистрСведений" || o.periodic {
                out.push(a("Период", &["Дата"]));
            }
            if o.recorder {
                out.extend([a("Регистратор", &["ДокументСсылка"]), a("НомерСтроки", &["Число"]), a("Активность", &["Булево"])]);
            }
            if k == "РегистрНакопления" && o.balance {
                out.push(a("ВидДвижения", &["ВидДвиженияНакопления"]));
            }
            if k == "РегистрБухгалтерии" {
                out.extend(if o.correspondence { vec![a("СчетДт", &["ПланСчетовСсылка"]), a("СчетКт", &["ПланСчетовСсылка"])] } else { vec![a("Счет", &["ПланСчетовСсылка"]), a("ВидДвижения", &["ВидДвиженияБухгалтерии"])] });
            }
        }
    }
    out.extend(o.dims.iter().chain(&o.res).chain(&o.attrs).cloned());
    out.extend(o.sections.iter().map(|s| Attr { name: s.name.clone(), title: s.title.clone(), types: vec![format!("{}ТабличнаяЧасть.{}.{}", o.kind, o.name, s.name)] }));
    out
}

/// Экспортный метод общего модуля.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Export {
    pub name: String,
    pub params: Vec<String>,
    pub about: String,
    pub returns: Vec<String>,
    pub function: bool,
}

/// Экспортные методы модуля. Описание берётся из комментария над методом.
pub fn exports(text: &str, all: bool) -> Vec<Export> {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?im)^[ \t]*(?:асинх[ \t]+|async[ \t]+)?(процедура|функция|procedure|function)[ \t]+([\p{L}_][\p{L}\p{N}_]*)[ \t]*\(([^)]*)\)([ \t]*(?:экспорт|export))?").unwrap());
    let mut out = vec![];
    for c in RE.captures_iter(text) {
        if !all && c.get(4).is_none() {
            continue;
        }
        let head = &text[..c.get(0).unwrap().start()];
        let mut about: Vec<&str> = head.lines().rev().take(60).skip_while(|l| l.trim_start().starts_with('&')).take_while(|l| l.trim_start().starts_with("//")).map(|l| l.trim_start().trim_start_matches('/').trim_end()).collect();
        about.reverse();
        let returns = about.iter().position(|l| l.trim().to_lowercase().starts_with("возвращаемое значение")).and_then(|i| about[i + 1..].iter().find(|l| !l.trim().is_empty())).map(|l| doc_types(l)).unwrap_or_default();
        let params = c[3].split(',').map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|p| !p.is_empty()).collect();
        out.push(Export { name: c[2].to_owned(), params, about: about.join("\n"), returns, function: matches!(c[1].to_lowercase().as_str(), "функция" | "function") });
    }
    out
}

/// Типы из строки описания: «Структура - итоги», «СправочникСсылка.Валюты, Неопределено».
pub fn doc_types(l: &str) -> Vec<String> {
    let l = l.trim().trim_start_matches(['-', '–', '*']).trim();
    let head = l.split(" - ").next().unwrap_or(l).split(" – ").next().unwrap_or(l).trim_end_matches([':', '.']);
    head.split([',', '|'])
        .map(|t| t.trim().split(" из ").next().unwrap_or("").split(" Из ").next().unwrap_or("").trim().trim_end_matches(':'))
        .filter(|t| !t.is_empty() && !t.contains(' ') && t.chars().next().is_some_and(char::is_uppercase))
        .map(str::to_owned)
        .collect()
}

pub fn module(root: &Path, name: &str) -> Option<Arc<Vec<Export>>> {
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    exported(&root.join("CommonModules").join(name).join("Ext/Module.bsl"))
}

/// Экспортные методы файла. Разобранное помним, пока файл не изменится.
pub fn exported(p: &Path) -> Option<Arc<Vec<Export>>> {
    type Seen = HashMap<PathBuf, (std::time::SystemTime, Arc<Vec<Export>>)>;
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    let when = p.metadata().ok()?.modified().ok()?;
    if let Some((w, list)) = SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().get(p)
        && *w == when
    {
        return Some(list.clone());
    }
    let list = Arc::new(exports(&project::read(p).ok()?, false));
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = seen.get_or_insert_default();
    // Проверка всей выгрузки проходит тысячи модулей, держать их все незачем.
    if seen.len() > 1500 {
        seen.clear();
    }
    seen.insert(p.to_owned(), (when, list.clone()));
    Some(list)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Указатель объектов один на программу: тесты с ним идут по очереди.
    pub fn alone() -> std::sync::MutexGuard<'static, ()> {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        ONE.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Маленькая выгрузка для проверок.
    pub fn sample(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("ai1c-{tag}-{}", std::process::id()));
        let put = |p: &str, t: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        let item = |tag: &str, n: &str, t: &str| format!("<{tag} uuid=\"1\"><Properties><Name>{n}</Name><Synonym><v8:item><v8:lang>ru</v8:lang><v8:content>{n} (син)</v8:content></v8:item></Synonym><Type><v8:Type>{t}</v8:Type></Type></Properties></{tag}>");
        put("Configuration.xml", "<Name>Торговля</Name>");
        put("Catalogs/Номенклатура.xml", &format!("<Catalog uuid=\"0\"><Properties><Name>Номенклатура</Name><Synonym><v8:item><v8:content>Товары</v8:content></v8:item></Synonym></Properties><ChildObjects>{}{}</ChildObjects></Catalog>", item("Attribute", "Артикул", "xs:string"), item("Attribute", "Поставщик", "cfg:CatalogRef.Контрагенты")));
        put("Catalogs/Контрагенты.xml", &format!("<Catalog uuid=\"0\"><Properties><Name>Контрагенты</Name></Properties><ChildObjects>{}</ChildObjects></Catalog>", item("Attribute", "ИНН", "xs:string")));
        put("Catalogs/Номенклатура/Ext/Predefined.xml", "<Item><Name>Услуга</Name></Item>");
        put("Catalogs/Склады.xml", "<Catalog uuid=\"0\"><Properties><Name>Склады</Name></Properties></Catalog>");
        put(
            "Documents/Заказ.xml",
            &format!(
                "<Document uuid=\"0\"><Properties><Name>Заказ</Name><RegisterRecords><xr:Item>AccumulationRegister.Запасы</xr:Item></RegisterRecords></Properties><ChildObjects>{}<TabularSection uuid=\"2\"><Properties><Name>Товары</Name></Properties><ChildObjects>{}{}</ChildObjects></TabularSection><Form>ФормаДокумента</Form></ChildObjects></Document>",
                item("Attribute", "Контрагент", "cfg:DefinedType.Партнер"), item("Attribute", "Номенклатура", "cfg:CatalogRef.Номенклатура"), item("Attribute", "Количество", "xs:decimal")
            ),
        );
        put("DefinedTypes/Партнер.xml", "<Type><v8:Type>cfg:CatalogRef.Контрагенты</v8:Type></Type>");
        put("AccumulationRegisters/Запасы.xml", &format!("<AccumulationRegister uuid=\"0\"><Properties><Name>Запасы</Name><RegisterType>Balance</RegisterType></Properties><ChildObjects>{}{}{}</ChildObjects></AccumulationRegister>", item("Resource", "Количество", "xs:decimal"), item("Dimension", "Номенклатура", "cfg:CatalogRef.Номенклатура"), item("Dimension", "Склад", "cfg:CatalogRef.Склады")));
        put("InformationRegisters/Цены.xml", &format!("<InformationRegister uuid=\"0\"><Properties><Name>Цены</Name><InformationRegisterPeriodicity>Day</InformationRegisterPeriodicity><WriteMode>Independent</WriteMode></Properties><ChildObjects>{}{}</ChildObjects></InformationRegister>", item("Dimension", "Номенклатура", "cfg:CatalogRef.Номенклатура"), item("Resource", "Цена", "xs:decimal")));
        put("Enums/Статусы.xml", "<Enum uuid=\"0\"><Properties><Name>Статусы</Name></Properties><ChildObjects><EnumValue uuid=\"1\"><Properties><Name>Новый</Name></Properties></EnumValue></ChildObjects></Enum>");
        put("CommonModules/Курсы.xml", "<CommonModule><Properties><Name>Курсы</Name><Server>true</Server></Properties></CommonModule>");
        put("CommonModules/Курсы/Ext/Module.bsl", "// Курс на дату.\n//\n// Параметры:\n//  Валюта - СправочникСсылка.Валюты - валюта\n//\n// Возвращаемое значение:\n//  Структура - курс\n//\nФункция Получить(Валюта, Знач Дата = Неопределено) Экспорт\nКонецФункции\nПроцедура Своя()\nКонецПроцедуры\n");
        root.canonicalize().unwrap()
    }

    #[test]
    fn reads_objects() {
        let _alone = alone();
        let root = sample("obj");
        let o = object(&root, "документ", "заказ").unwrap();
        assert_eq!((o.name.as_str(), o.attrs[0].types.clone(), o.moves.clone(), o.forms.len()), ("Заказ", vec!["СправочникСсылка.Контрагенты".to_owned()], vec!["РегистрНакопления.Запасы".to_owned()], 1));
        assert_eq!(o.sections[0].attrs.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Номенклатура", "Количество"]);
        assert!(object(&root, "Документ", "../Заказ").is_none() && object(&root, "Документ", "Нет").is_none());
        let c = object(&root, "Справочник", "Номенклатура").unwrap();
        assert_eq!((c.title.as_str(), c.attrs[0].title.as_str(), c.fixed[0].as_str()), ("Товары", "Артикул (син)", "Услуга"));
        let names = |t: &str| table(&root, t).into_iter().map(|a| a.name).collect::<Vec<_>>();
        assert_eq!(names("РегистрНакопления.Запасы.Остатки"), ["Номенклатура", "Склад", "КоличествоОстаток"]);
        assert_eq!(names("РегистрСведений.Цены.СрезПоследних"), ["Период", "Номенклатура", "Цена"]);
        assert_eq!(names("Документ.Заказ.Товары"), ["Ссылка", "НомерСтроки", "Номенклатура", "Количество"]);
        assert!(names("РегистрСведений.Цены").contains(&"Период".into()) && !names("РегистрСведений.Цены").contains(&"Регистратор".into()));
        assert_eq!(object(&root, "Перечисление", "Статусы").unwrap().values[0].name, "Новый");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Состав из подключённой базы: новый реквизит виден сразу, без обновления выгрузки.
    #[test]
    fn learns_from_base() {
        let _alone = alone();
        let root = sample("live");
        forget();
        let one = |k: &str, n: &str| ask(&[(k.to_owned(), n.to_owned())]);
        assert!(one("Справочник", "Склады").contains("Справочник.Склады") && !one("Справочник", "А\");Удалить(").contains("Удалить") && !one("Перечисление", "Статусы").contains("Статусы"));
        let said = "К\tТорговля\tда\tнет\nО\tНоменклатура\tТовары\tСправочник\nА\tАртикул\tАртикул (син)\tСтрока,\nА\tПоставщик\t\tСправочник.Контрагенты,\n";
        assert_eq!(learn(Some(&root), said, false).unwrap(), Told { unapplied: true, ..Default::default() });
        let more = format!("{said}А\tБренд\tБренд\tСтрока,Справочник.Склады,\nЧ\tШтрихкоды\tШтрихкоды\nТ\tКод\t\tЧисло,\n");
        assert_eq!(learn(Some(&root), &more, false).unwrap().new, ["Справочник Номенклатура"]);
        assert!(learn(Some(&root), &more, false).unwrap().new.is_empty());
        let o = object(&root, "Справочник", "номенклатура").unwrap();
        assert_eq!((o.attrs[2].types.join("|"), o.sections[0].attrs[0].name.as_str()), ("Строка|СправочникСсылка.Склады".into(), "Код"));
        assert_eq!(learn(Some(&root), "К\tДругая\tнет\tда\nО\tНоменклатура\t\tСправочник", false).unwrap(), Told { alien: Some("Другая".into()), old: true, ..Default::default() });
        assert!(learn(Some(&root), "ошибка", false).is_err());
        // База на сервере другой конфигурации: верим ей, выгрузку не смешиваем.
        let far = learn(Some(&root), "К\tДругая\tнет\tнет\nО\tНоменклатура\t\tСправочник\nА\tВес\t\tЧисло,\nФ\tФормаЭлемента", true).unwrap();
        assert!(far.alien.is_some() && far.new == ["Справочник Номенклатура"] && foreign());
        let o = live("Справочник", "Номенклатура").unwrap();
        assert_eq!((o.attrs.len(), o.forms.join(",")), (1, "ФормаЭлемента".into()));
        another();
        assert!(!foreign() && live("Справочник", "Номенклатура").is_none());
        learn_names("Справочник\tСклады\tСклады\nДокумент\tЗаказ\t");
        assert_eq!(names().unwrap()[1][1], "Заказ");
        another();
        assert!(names().is_none());
        // Новая выгрузка главнее.
        forget();
        assert_eq!(object(&root, "Справочник", "Номенклатура").unwrap().attrs.len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_exports() {
        let _alone = alone();
        let root = sample("exp");
        let m = module(&root, "Курсы").unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].name.as_str(), m[0].params.clone(), m[0].returns.clone()), ("Получить", vec!["Валюта".to_owned(), "Знач Дата = Неопределено".into()], vec!["Структура".to_owned()]));
        assert_eq!(doc_types("Массив Из СправочникСсылка.Валюты - список"), ["Массив"]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
