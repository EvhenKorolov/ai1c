//! Файлы внешней обработки и отчёта в формате выгрузки 1С и сборка .epf и .erf платформой.
use crate::spec::{Command, Field, Kind, Section, Spec, Type};
use crate::skd;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const NS: &str = r#"xmlns:app="http://v8.1c.ru/8.2/managed-application/core" xmlns:cfg="http://v8.1c.ru/8.1/data/enterprise/current-config" xmlns:cmi="http://v8.1c.ru/8.2/managed-application/cmi" xmlns:ent="http://v8.1c.ru/8.1/data/enterprise" xmlns:lf="http://v8.1c.ru/8.2/managed-application/logform" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:sys="http://v8.1c.ru/8.1/data/ui/fonts/system" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:web="http://v8.1c.ru/8.1/data/ui/colors/web" xmlns:win="http://v8.1c.ru/8.1/data/ui/colors/windows" xmlns:xen="http://v8.1c.ru/8.3/xcf/enums" xmlns:xpr="http://v8.1c.ru/8.3/xcf/predef" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance""#;
pub const SCHEMA_NAME: &str = "ОсновнаяСхемаКомпоновкиДанных";

/// Тексты, которые пишет модель. Процедуры целиком, без директив.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Code {
    /// По команде: процедура модуля объекта вместе со вспомогательными.
    pub object: Vec<String>,
    /// По обработчику изменения: тело процедуры модуля формы.
    pub changes: Vec<String>,
}

pub fn esc(s: &str) -> String {
    // Управляющие знаки XML не допускает.
    s.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn uuid() -> String {
    let r = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    let (a, b) = (r(), r());
    format!("{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}", a >> 32, a >> 16 & 0xffff, a & 0xfff, b >> 48 & 0x3fff | 0x8000, b & 0xffff_ffff_ffff)
}

pub fn local(tag: &str, text: &str) -> String {
    format!("<{tag}><v8:item><v8:lang>ru</v8:lang><v8:content>{}</v8:content></v8:item></{tag}>", esc(text))
}

/// Содержимое элемента Type.
pub fn type_xml(t: &Type) -> String {
    match t {
        Type::Text(n) => format!("<v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>{n}</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers>"),
        Type::File => type_xml(&Type::Text(0)),
        Type::Number(a, b) => format!("<v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>{a}</v8:Digits><v8:FractionDigits>{b}</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers>"),
        Type::Date | Type::DateTime => format!("<v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>{}</v8:DateFractions></v8:DateQualifiers>", if *t == Type::Date { "Date" } else { "DateTime" }),
        Type::Bool => "<v8:Type>xs:boolean</v8:Type>".into(),
        Type::Ref(k, n) => format!("<v8:Type>cfg:{}.{}</v8:Type>", k.en, esc(n)),
    }
}

fn generated(name: &str, category: &str) -> String {
    format!(r#"<xr:GeneratedType name="{name}" category="{category}"><xr:TypeId>{}</xr:TypeId><xr:ValueId>{}</xr:ValueId></xr:GeneratedType>"#, uuid(), uuid())
}

fn attribute(f: &Field) -> String {
    let check = if f.required { "<FillChecking>ShowError</FillChecking>" } else { "" };
    format!(r#"<Attribute uuid="{}"><Properties><Name>{}</Name>{}<Comment/><Type>{}</Type>{check}</Properties></Attribute>"#, uuid(), f.name, local("Synonym", &f.title), type_xml(&f.ty()))
}

fn head(version: &str) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<MetaDataObject xmlns=\"http://v8.1c.ru/8.3/MDClasses\" {NS} version=\"{version}\">")
}

/// Выдаёт номера элементов формы.
struct Ids(u32);
impl Ids {
    fn next(&mut self) -> u32 {
        self.0 += 1;
        self.0
    }
    /// Подсказка и контекстное меню есть у каждого элемента.
    fn extras(&mut self, name: &str, menu: bool) -> String {
        let menu = if menu { format!(r#"<ContextMenu name="{name}КонтекстноеМеню" id="{}"/>"#, self.next()) } else { String::new() };
        format!(r#"{menu}<ExtendedTooltip name="{name}РасширеннаяПодсказка" id="{}"/>"#, self.next())
    }
}

fn input(ids: &mut Ids, name: &str, path: &str, f: &Field, changed: bool) -> String {
    let id = ids.next();
    let t = f.ty();
    let mut events = String::new();
    if changed {
        events.push_str(&format!("<Event name=\"OnChange\">{name}ПриИзменении</Event>"));
    }
    let (tag, props) = match t {
        Type::Bool => ("CheckBoxField", "<TitleLocation>Right</TitleLocation><CheckBoxType>Auto</CheckBoxType>"),
        Type::File => {
            events.push_str(&format!("<Event name=\"StartChoice\">{name}НачалоВыбора</Event>"));
            ("InputField", "<ChoiceButton>true</ChoiceButton>")
        }
        _ => ("InputField", ""),
    };
    // Заголовок над колонкой таблицы платформа берёт из синонима, флажку в ней сторона не нужна.
    let props = if path.matches('.').count() > 1 { props.replace("<TitleLocation>Right</TitleLocation>", "") } else { props.into() };
    let events = if events.is_empty() { events } else { format!("<Events>{events}</Events>") };
    format!(r#"<{tag} name="{name}" id="{id}"><DataPath>{path}</DataPath>{props}{}{events}</{tag}>"#, ids.extras(name, true))
}

fn group(ids: &mut Ids, tag: &str, name: &str, props: &str, body: &str) -> String {
    let id = ids.next();
    format!(r#"<{tag} name="{name}" id="{id}">{props}{}<ChildItems>{body}</ChildItems></{tag}>"#, ids.extras(name, false))
}

const PLAIN: &str = "<Representation>None</Representation><ShowTitle>false</ShowTitle>";

fn table(ids: &mut Ids, s: &Section, spec: &Spec) -> String {
    let id = ids.next();
    let bar = ids.next();
    let extras = ids.extras(&s.name, true).replace("<ExtendedTooltip", &format!(r#"<AutoCommandBar name="{}КоманднаяПанель" id="{bar}"/><ExtendedTooltip"#, s.name));
    let number = input(ids, &format!("{}НомерСтроки", s.name), &format!("Объект.{}.LineNumber", s.name), &Field { kind: "Число(5,0)".into(), ..Default::default() }, false).replace("InputField", "LabelField");
    let cols: String = s
        .columns
        .iter()
        .map(|c| {
            let changed = spec.changes.iter().any(|x| x.field == format!("{}.{}", s.name, c.name));
            input(ids, &format!("{}{}", s.name, c.name), &format!("Объект.{}.{}", s.name, c.name), c, changed)
        })
        .collect();
    format!(r#"<Table name="{0}" id="{id}"><Representation>List</Representation><DataPath>Объект.{0}</DataPath>{extras}<ChildItems>{number}{cols}</ChildItems></Table>"#, s.name)
}

fn form_xml(spec: &Spec, version: &str) -> String {
    let mut ids = Ids(0);
    let changed = |f: &Field| spec.changes.iter().any(|c| c.field == f.name);
    let field = |ids: &mut Ids, f: &Field| input(ids, &f.name, &format!("Объект.{}", f.name), f, changed(f));
    // Длинную шапку делим на две колонки, как принято в формах 1С.
    let mut body = String::new();
    if spec.attributes.len() > 4 {
        let half = spec.attributes.len().div_ceil(2);
        let cols: String = spec.attributes.chunks(half).enumerate().map(|(i, part)| {
            let b: String = part.iter().map(|f| field(&mut ids, f)).collect();
            group(&mut ids, "UsualGroup", if i == 0 { "ГруппаЛеваяКолонка" } else { "ГруппаПраваяКолонка" }, &format!("<Group>Vertical</Group>{PLAIN}"), &b)
        }).collect();
        body.push_str(&group(&mut ids, "UsualGroup", "ГруппаШапка", &format!("<Group>Horizontal</Group>{PLAIN}"), &cols));
    } else {
        spec.attributes.iter().for_each(|f| body.push_str(&field(&mut ids, f)));
    }
    if spec.sections.len() > 1 {
        let pages: String = spec.sections.iter().map(|s| {
            let t = table(&mut ids, s, spec);
            group(&mut ids, "Page", &format!("Страница{}", s.name), &local("Title", &s.title), &t)
        }).collect();
        body.push_str(&group(&mut ids, "Pages", "СтраницыТаблиц", "<PagesRepresentation>TabsOnTop</PagesRepresentation>", &pages));
    } else {
        spec.sections.iter().for_each(|s| body.push_str(&table(&mut ids, s, spec)));
    }
    let buttons: String = spec.commands.iter().enumerate().map(|(i, c)| {
        let id = ids.next();
        let main = if i == 0 { "<DefaultButton>true</DefaultButton>" } else { "" };
        let name = format!("Форма{}", c.name);
        format!(r#"<Button name="{name}" id="{id}"><Type>CommandBarButton</Type>{main}<CommandName>Form.Command.{}</CommandName>{}</Button>"#, c.name, ids.extras(&name, false))
    }).collect();
    let commands: String = spec.commands.iter().enumerate().map(|(i, c)| {
        format!(r#"<Command name="{0}" id="{1}">{2}{3}<Action>{0}</Action></Command>"#, c.name, i + 1, local("Title", &c.title), local("ToolTip", &c.title))
    }).collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:dcscor="http://v8.1c.ru/8.1/data-composition-system/core" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" {NS} version="{version}">{title}<AutoTitle>false</AutoTitle><AutoCommandBar name="ФормаКоманднаяПанель" id="-1"><ChildItems>{buttons}</ChildItems></AutoCommandBar><Events><Event name="OnCreateAtServer">ПриСозданииНаСервере</Event></Events><ChildItems>{body}</ChildItems><Attributes><Attribute name="Объект" id="1"><Type><v8:Type>cfg:ExternalDataProcessorObject.{name}</v8:Type></Type><MainAttribute>true</MainAttribute></Attribute></Attributes><Commands>{commands}</Commands></Form>"#,
        title = local("Title", &spec.title), name = spec.name
    )
}

fn indent(body: &str) -> String {
    body.lines().map(|l| if l.trim().is_empty() { "\n".into() } else { format!("\t{}\n", l.trim_end()) }).collect()
}

fn command_module(c: &Command, file: Option<&Field>) -> String {
    let (n, title) = (&c.name, c.title.replace(['\n', '"'], " "));
    let Some(f) = file.filter(|_| c.file) else {
        return format!(
            "// {title}\n&НаКлиенте\nПроцедура {n}(Команда)\n\n\tЕсли Не ПроверитьЗаполнение() Тогда\n\t\tВозврат;\n\tКонецЕсли;\n\n\t{n}НаСервере();\n\nКонецПроцедуры\n\n\
             &НаСервере\nПроцедура {n}НаСервере()\n\n\tОбработкаОбъект = РеквизитФормыВЗначение(\"Объект\");\n\tОбработкаОбъект.{n}();\n\tЗначениеВРеквизитФормы(ОбработкаОбъект, \"Объект\");\n\nКонецПроцедуры\n"
        );
    };
    let a = &f.name;
    format!(
        "// {title}\n&НаКлиенте\nПроцедура {n}(Команда)\n\n\tЕсли Не ПроверитьЗаполнение() Тогда\n\t\tВозврат;\n\tКонецЕсли;\n\n\tЕсли ПустаяСтрока(Объект.{a}) Тогда\n\t\tПоказатьПредупреждение(, \"Выберите файл\");\n\t\tВозврат;\n\tКонецЕсли;\n\n\
         \tОповещение = Новый ОписаниеОповещения(\"{n}ПослеПомещенияФайла\", ЭтотОбъект);\n\tНачатьПомещениеФайла(Оповещение, , Объект.{a}, Ложь, УникальныйИдентификатор);\n\nКонецПроцедуры\n\n\
         &НаКлиенте\nПроцедура {n}ПослеПомещенияФайла(Результат, Адрес, ВыбранноеИмяФайла, ДополнительныеПараметры) Экспорт\n\n\tЕсли Результат Тогда\n\t\t{n}НаСервере(Адрес);\n\tКонецЕсли;\n\nКонецПроцедуры\n\n\
         &НаСервере\nПроцедура {n}НаСервере(Адрес)\n\n\tРасширение = Сред(Объект.{a}, СтрНайти(Объект.{a}, \".\", НаправлениеПоиска.СКонца) + 1);\n\tИмяВременногоФайла = ПолучитьИмяВременногоФайла(Расширение);\n\tДвоичныеДанные = ПолучитьИзВременногоХранилища(Адрес);\n\tДвоичныеДанные.Записать(ИмяВременногоФайла);\n\n\
         \tОбработкаОбъект = РеквизитФормыВЗначение(\"Объект\");\n\tПопытка\n\t\tОбработкаОбъект.{n}(ИмяВременногоФайла);\n\tИсключение\n\t\tУдалитьФайлы(ИмяВременногоФайла);\n\t\tВызватьИсключение;\n\tКонецПопытки;\n\tУдалитьФайлы(ИмяВременногоФайла);\n\tЗначениеВРеквизитФормы(ОбработкаОбъект, \"Объект\");\n\nКонецПроцедуры\n"
    )
}

pub fn form_module(spec: &Spec, code: &Code) -> String {
    let mut out = String::from("#Область ОбработчикиСобытийФормы\n\n&НаСервере\nПроцедура ПриСозданииНаСервере(Отказ, СтандартнаяОбработка)\n\n");
    for a in spec.attributes.iter().filter(|a| matches!(a.ty(), Type::Date | Type::DateTime)) {
        let l = a.name.to_lowercase();
        let v = if l.contains("начал") { "НачалоМесяца(ТекущаяДатаСеанса())" } else if l.contains("кон") { "КонецДня(ТекущаяДатаСеанса())" } else { "ТекущаяДатаСеанса()" };
        out.push_str(&format!("\tОбъект.{} = {v};\n", a.name));
    }
    out.push_str("\nКонецПроцедуры\n\n#КонецОбласти\n\n");
    let mut fields = String::new();
    if let Some(f) = spec.file() {
        let n = &f.name;
        fields.push_str(&format!(
            "&НаКлиенте\nПроцедура {n}НачалоВыбора(Элемент, ДанныеВыбора, СтандартнаяОбработка)\n\n\tСтандартнаяОбработка = Ложь;\n\tДиалог = Новый ДиалогВыбораФайла(РежимДиалогаВыбораФайла.Открытие);\n\tДиалог.Заголовок = \"Выберите файл\";\n\tДиалог.Фильтр = \"Все файлы (*.*)|*.*|Таблицы (*.xlsx, *.xls, *.ods)|*.xlsx;*.xls;*.ods|Текст (*.csv, *.txt)|*.csv;*.txt\";\n\tДиалог.Показать(Новый ОписаниеОповещения(\"{n}ПослеВыбора\", ЭтотОбъект));\n\nКонецПроцедуры\n\n\
             &НаКлиенте\nПроцедура {n}ПослеВыбора(ВыбранныеФайлы, ДополнительныеПараметры) Экспорт\n\n\tЕсли ВыбранныеФайлы <> Неопределено Тогда\n\t\tОбъект.{n} = ВыбранныеФайлы[0];\n\tКонецЕсли;\n\nКонецПроцедуры\n\n"
        ));
    }
    for (i, c) in spec.changes.iter().enumerate() {
        let body = code.changes.get(i).map(String::as_str).unwrap_or("");
        let row = c.field.split_once('.').map_or(String::new(), |(s, _)| format!("\tТекущаяСтрока = Элементы.{s}.ТекущиеДанные;\n\tЕсли ТекущаяСтрока = Неопределено Тогда\n\t\tВозврат;\n\tКонецЕсли;\n\n"));
        fields.push_str(&format!("// {}\n&НаКлиенте\nПроцедура {}ПриИзменении(Элемент)\n\n{row}{}\nКонецПроцедуры\n\n", c.task.replace('\n', " "), c.field.replace('.', ""), indent(body)));
    }
    if !fields.is_empty() {
        out.push_str(&format!("#Область ОбработчикиСобытийЭлементовФормы\n\n{fields}#КонецОбласти\n\n"));
    }
    out.push_str("#Область ОбработчикиКомандФормы\n\n");
    for c in &spec.commands {
        out.push_str(&command_module(c, spec.file()));
        out.push('\n');
    }
    out.push_str("#КонецОбласти\n");
    out
}

/// Заголовок процедуры модуля объекта, которую вызывает форма.
pub fn method_head(c: &Command) -> String {
    format!("Процедура {}({}) Экспорт", c.name, if c.file { "ИмяФайла" } else { "" })
}

/// Готовые функции: в модуль попадают те, что нужны коду.
pub const HELPERS: [(&str, &str); 2] = [
    ("ПрочитатьФайл", r#"// Строки файла Excel или текста. Каждая строка это массив полей, заголовок пропущен.
Функция ПрочитатьФайл(ИмяФайла)

	Строки = Новый Массив;
	Расширение = НРег(Сред(ИмяФайла, СтрНайти(ИмяФайла, ".", НаправлениеПоиска.СКонца) + 1));

	Если Расширение = "xls" Или Расширение = "xlsx" Или Расширение = "ods" Или Расширение = "mxl" Тогда

		Документ = Новый ТабличныйДокумент;
		Документ.Прочитать(ИмяФайла);
		Для НомерСтроки = 1 По Документ.ВысотаТаблицы Цикл
			Поля = Новый Массив;
			Для НомерКолонки = 1 По Документ.ШиринаТаблицы Цикл
				Поля.Добавить(СокрЛП(Документ.Область(НомерСтроки, НомерКолонки, НомерСтроки, НомерКолонки).Текст));
			КонецЦикла;
			Строки.Добавить(Поля);
		КонецЦикла;

	Иначе

		Чтение = Новый ЧтениеТекста(ИмяФайла, КодировкаТекста.UTF8);
		ОчереднаяСтрока = Чтение.ПрочитатьСтроку();
		Пока ОчереднаяСтрока <> Неопределено Цикл
			Разделитель = ?(СтрНайти(ОчереднаяСтрока, Символы.Таб) > 0, Символы.Таб, ";");
			Поля = Новый Массив;
			Для Каждого Поле Из СтрРазделить(ОчереднаяСтрока, Разделитель) Цикл
				Поля.Добавить(СокрЛП(Поле));
			КонецЦикла;
			Строки.Добавить(Поля);
			ОчереднаяСтрока = Чтение.ПрочитатьСтроку();
		КонецЦикла;
		Чтение.Закрыть();

	КонецЕсли;

	Результат = Новый Массив;
	Для Каждого Поля Из Строки Цикл

		ВсяСтрока = СтрСоединить(Поля, "");
		ЭтоЗаголовок = Результат.Количество() = 0 И Не СтрНайтиЦифру(ВсяСтрока);
		Если ПустаяСтрока(ВсяСтрока) Или ЭтоЗаголовок Тогда
			Продолжить;
		КонецЕсли;

		// Недостающие поля пустые, чтобы обращение к ним не было ошибкой.
		Пока Поля.Количество() < 20 Цикл
			Поля.Добавить("");
		КонецЦикла;
		Результат.Добавить(Поля);

	КонецЦикла;

	Возврат Результат;

КонецФункции

Функция СтрНайтиЦифру(Текст)

	Для Цифра = 0 По 9 Цикл
		Если СтрНайти(Текст, Строка(Цифра)) > 0 Тогда
			Возврат Истина;
		КонецЕсли;
	КонецЦикла;

	Возврат Ложь;

КонецФункции"#),
    ("ЧислоИзТекста", r#"// Число из текста вида «1 234,50». Пустой и непонятный текст даёт 0.
Функция ЧислоИзТекста(Текст)

	Чистый = СтрЗаменить(СтрЗаменить(СокрЛП(Текст), Символы.НПП, ""), " ", "");
	Чистый = СтрЗаменить(Чистый, ",", ".");
	Попытка
		Возврат Число(Чистый);
	Исключение
		Возврат 0;
	КонецПопытки;

КонецФункции"#),
];

fn helpers(code: &str) -> String {
    let used: Vec<&str> = HELPERS.iter().filter(|h| code.to_lowercase().contains(&format!("{}(", h.0.to_lowercase()))).map(|h| h.1).collect();
    if used.is_empty() { String::new() } else { format!("#Область СлужебныеПроцедурыИФункции\n\n{}\n\n#КонецОбласти\n\n", used.join("\n\n")) }
}

pub fn object_module(spec: &Spec, code: &Code) -> String {
    if spec.kind == Kind::Report {
        return "#Если Сервер Или ТолстыйКлиентОбычноеПриложение Или ВнешнееСоединение Тогда\n\n// Данные и оформление отчёта описаны в схеме компоновки данных.\n\n#КонецЕсли\n".into();
    }
    let mut body = String::new();
    for (i, c) in spec.commands.iter().enumerate() {
        match code.object.get(i).filter(|t| !t.trim().is_empty()) {
            Some(t) => body.push_str(t.trim()),
            None => body.push_str(&format!("// {}\n{}\n\n\t// Не заполнено\n\nКонецПроцедуры", c.task.replace('\n', " "), method_head(c))),
        }
        body.push_str("\n\n");
    }
    format!("#Если Сервер Или ТолстыйКлиентОбычноеПриложение Или ВнешнееСоединение Тогда\n\n#Область ПрограммныйИнтерфейс\n\n{body}#КонецОбласти\n\n{}#КонецЕсли\n", helpers(&body))
}

/// Все файлы объекта: относительный путь и содержимое.
pub fn files(spec: &Spec, code: &Code, version: &str) -> BTreeMap<String, String> {
    let n = &spec.name;
    let report = spec.kind == Kind::Report;
    let (tag, class, form) = if report { ("ExternalReport", "e41aff26-25cf-4bb6-b6c1-3f478a75f374", "ФормаОтчета") } else { ("ExternalDataProcessor", "c3831ec8-d8d5-4f93-8a22-f9bfae07327f", "Форма") };
    let mut children: String = spec.attributes.iter().map(attribute).collect();
    for s in &spec.sections {
        let t = "ExternalDataProcessorTabularSection";
        children.push_str(&format!(
            r#"<TabularSection uuid="{}"><InternalInfo>{}{}</InternalInfo><Properties><Name>{}</Name>{}<Comment/></Properties><ChildObjects>{}</ChildObjects></TabularSection>"#,
            uuid(), generated(&format!("{t}.{n}.{}", s.name), "TabularSection"), generated(&format!("{t}Row.{n}.{}", s.name), "TabularSectionRow"), s.name, local("Synonym", &s.title), s.columns.iter().map(attribute).collect::<String>()
        ));
    }
    children.push_str(&format!("<Form>{form}</Form>"));
    let mut props = format!("<DefaultForm>{tag}.{n}.Form.{form}</DefaultForm><AuxiliaryForm/>");
    let mut out = BTreeMap::new();
    if report {
        children.push_str(&format!("<Template>{SCHEMA_NAME}</Template>"));
        props.push_str(&format!("<MainDataCompositionSchema>{tag}.{n}.Template.{SCHEMA_NAME}</MainDataCompositionSchema>"));
        out.insert(format!("{n}/Templates/{SCHEMA_NAME}.xml"), format!(
            r#"{}<Template uuid="{}"><Properties><Name>{SCHEMA_NAME}</Name>{}<Comment/><TemplateType>DataCompositionSchema</TemplateType></Properties></Template></MetaDataObject>"#,
            head(version), uuid(), local("Synonym", "Основная схема компоновки данных")
        ));
        out.insert(format!("{n}/Templates/{SCHEMA_NAME}/Ext/Template.xml"), skd::template(spec));
    }
    out.insert(format!("{n}.xml"), format!(
        r#"{}<{tag} uuid="{}"><InternalInfo><xr:ContainedObject><xr:ClassId>{class}</xr:ClassId><xr:ObjectId>{}</xr:ObjectId></xr:ContainedObject>{}</InternalInfo><Properties><Name>{n}</Name>{}<Comment/>{props}</Properties><ChildObjects>{children}</ChildObjects></{tag}></MetaDataObject>"#,
        head(version), uuid(), uuid(), generated(&format!("{tag}Object.{n}"), "Object"), local("Synonym", &spec.title)
    ));
    out.insert(format!("{n}/Ext/ObjectModule.bsl"), object_module(spec, code));
    out.insert(format!("{n}/Forms/{form}.xml"), format!(
        r#"{}<Form uuid="{}"><Properties><Name>{form}</Name>{}<Comment/><FormType>Managed</FormType><IncludeHelpInContents>false</IncludeHelpInContents><UsePurposes><v8:Value xsi:type="app:ApplicationUsePurpose">PlatformApplication</v8:Value></UsePurposes></Properties></Form></MetaDataObject>"#,
        head(version), uuid(), local("Synonym", if report { "Форма отчета" } else { "Форма" })
    ));
    let (xml, module) = if report { (skd::form(spec, version), skd::form_module()) } else { (form_xml(spec, version), form_module(spec, code)) };
    out.insert(format!("{n}/Forms/{form}/Ext/Form.xml"), xml);
    out.insert(format!("{n}/Forms/{form}/Ext/Form/Module.bsl"), module);
    out
}

fn put(dir: &Path, rel: &str, text: &str) -> Result<(), String> {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    // Платформа ждёт UTF-8 с меткой и строки Windows.
    std::fs::write(&p, format!("\u{feff}{}", text.replace("\r\n", "\n").replace('\n', "\r\n"))).map_err(|e| format!("{}: {e}", p.display()))
}

/// Описание пустого объекта: платформе нужно только имя типа, в файле обработки остаётся оно же.
fn stub(kind: &crate::spec::RefKind, name: &str, head: &str) -> String {
    let t = kind.tag;
    let mut types = vec!["Object", "Ref", "Selection", "List", "Manager"];
    let mut extra = String::new();
    match t {
        "Enum" => types = vec!["Ref", "Manager", "List"],
        "ChartOfCharacteristicTypes" => {
            types.push("Characteristic");
            extra = "<Type><v8:Type>xs:string</v8:Type></Type>".into();
        }
        "ChartOfAccounts" => types.extend(["ExtDimensionTypes", "ExtDimensionTypesRow"]),
        _ => {}
    }
    let types: String = types.iter().map(|c| generated(&format!("{t}{c}.{name}"), c)).collect();
    let node = if t == "ExchangePlan" { format!("<xr:ThisNode>{}</xr:ThisNode>", uuid()) } else { String::new() };
    format!(r#"{head}<{t} uuid="{}"><InternalInfo>{node}{types}</InternalInfo><Properties><Name>{name}</Name><Synonym/><Comment/>{extra}</Properties><ChildObjects/></{t}></MetaDataObject>"#, uuid())
}

/// Журнал платформы бывает в UTF-8 и в кодировке Windows-1251.
pub fn decode(b: &[u8]) -> String {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_owned();
    }
    b.iter()
        .map(|c| match c {
            0..=0x7F => *c as char,
            0xC0..=0xFF => char::from_u32(0x410 + *c as u32 - 0xC0).unwrap(),
            0xA8 => 'Ё',
            0xB8 => 'ё',
            0xB2 => 'І',
            0xB3 => 'і',
            0xAF => 'Ї',
            0xBF => 'ї',
            0xAA => 'Є',
            0xBA => 'є',
            0xB9 => '№',
            0xAB => '«',
            0xBB => '»',
            _ => ' ',
        })
        .collect()
}

fn run(exe: &Path, args: &str, log: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let _ = std::fs::remove_file(log);
    // Платформа разбирает строку сама, обычное экранирование аргументов ей не подходит.
    let mut child = std::process::Command::new(exe).raw_arg(format!("{args} /Out \"{}\"", log.display())).spawn().map_err(|e| format!("1С не запустилась: {e}"))?;
    let begin = Instant::now();
    let code = loop {
        if let Some(c) = child.try_wait().map_err(|e| e.to_string())? {
            break c;
        }
        if begin.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            return Err("1С не ответила за две минуты. Возможно, не найдена лицензия".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if code.success() {
        return Ok(());
    }
    let text = decode(&std::fs::read(log).unwrap_or_default());
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("Загрузка внешней") && !l.starts_with("Корневой файл") && !l.starts_with("Целевой")).collect();
    let mut lines = lines;
    lines.dedup();
    Err(if lines.is_empty() { format!("1С завершилась с ошибкой {code}") } else { lines.join("\n") })
}

/// Установленная платформа: сперва та, в которой открыт конфигуратор.
pub fn platform(host_exe: Option<PathBuf>) -> Option<PathBuf> {
    let full = |p: PathBuf| Some(p.with_file_name("1cv8.exe")).filter(|p| p.is_file());
    if let Some(p) = host_exe.and_then(full) {
        return Some(p);
    }
    let mut all: Vec<(Vec<u32>, PathBuf)> = ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .flat_map(|d| std::fs::read_dir(PathBuf::from(d).join("1cv8")).into_iter().flatten().flatten())
        .filter_map(|e| {
            let v: Vec<u32> = e.file_name().to_string_lossy().split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
            full(e.path().join("bin").join("1cv8.exe")).map(|p| (v, p))
        })
        .collect();
    all.sort();
    all.pop().map(|a| a.1)
}

static BUSY: Mutex<()> = Mutex::new(());

/// Своя база для сборки и разбора файлов. База пользователя не участвует.
struct Workshop<'a> {
    exe: &'a Path,
    dir: PathBuf,
}

impl<'a> Workshop<'a> {
    fn open(exe: &'a Path, work: &Path) -> Result<Self, String> {
        let version = exe.components().rev().nth(2).map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
        let me = Self { exe, dir: work.join(version) };
        std::fs::create_dir_all(&me.dir).map_err(|e| e.to_string())?;
        let (base, empty) = (me.dir.join("base"), me.dir.join("empty"));
        if !base.join("1Cv8.1CD").is_file() || !empty.join("Configuration.xml").is_file() {
            let _ = std::fs::remove_dir_all(&base);
            let _ = std::fs::remove_dir_all(&empty);
            run(exe, &format!("CREATEINFOBASE File=\"{}\"", base.display()), &me.dir.join("log.txt"))?;
            me.designer(&format!("/DumpConfigToFiles \"{}\"", empty.display()))?;
        }
        Ok(me)
    }

    fn designer(&self, args: &str) -> Result<(), String> {
        run(self.exe, &format!("DESIGNER /F \"{}\" /DisableStartupMessages /DisableStartupDialogs {args}", self.dir.join("base").display()), &self.dir.join("log.txt"))
    }
}

/// Разложить внешний отчёт или обработку на описание, формы и модули. `to`: путь будущего .xml.
pub fn dump(exe: &Path, work: &Path, file: &Path, to: &Path) -> Result<(), String> {
    let _g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    let shop = Workshop::open(exe, work)?;
    shop.designer(&format!("/DumpExternalDataProcessorOrReportToFiles \"{}\" \"{}\"", to.display(), file.display())).map_err(|e| format!("1С не прочитала файл:\n{e}"))
}

/// Собрать .epf или .erf. В своей базе на время появляются заглушки нужных справочников и документов.
pub fn build(exe: &Path, work: &Path, spec: &Spec, code: &Code, out: &Path) -> Result<(), String> {
    assemble(exe, work, &spec.name, &spec.refs(), out, |version| files(spec, code, version))
}

/// Собрать файл обработки из готовых файлов описания.
pub fn assemble(exe: &Path, work: &Path, name: &str, refs: &[(&'static crate::spec::RefKind, String)], out: &Path, files: impl Fn(&str) -> BTreeMap<String, String>) -> Result<(), String> {
    let _g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    let shop = Workshop::open(exe, work)?;
    let (empty, cfg, src) = (shop.dir.join("empty"), shop.dir.join("cfg"), shop.dir.join("src"));
    let designer = |a: &str| shop.designer(a);
    let root = std::fs::read_to_string(empty.join("Configuration.xml")).map_err(|e| e.to_string())?;
    let find = |re: &str| regex::Regex::new(re).unwrap().captures(&root).map(|c| c[1].to_owned());
    let version = find(r#"<MetaDataObject[^>]*\sversion="([^"]+)""#).ok_or("Неизвестный формат выгрузки этой версии 1С")?;
    if !refs.is_empty() {
        let _ = std::fs::remove_dir_all(&cfg);
        let mut list = String::new();
        for (k, n) in refs {
            list.push_str(&format!("<{0}>{n}</{0}>", k.tag));
            put(&cfg, &format!("{}/{n}.xml", k.dir), &stub(k, n, &head(&version)))?;
        }
        put(&cfg, "Configuration.xml", &root.trim_start_matches('\u{feff}').replace("</ChildObjects>", &format!("{list}</ChildObjects>")))?;
        for e in std::fs::read_dir(empty.join("Languages")).map_err(|e| e.to_string())?.flatten() {
            let to = cfg.join("Languages");
            std::fs::create_dir_all(&to).and_then(|_| std::fs::copy(e.path(), to.join(e.file_name()))).map_err(|e| e.to_string())?;
        }
        designer(&format!("/LoadConfigFromFiles \"{}\"", cfg.display())).map_err(|e| format!("Не удалось подготовить типы:\n{e}"))?;
    }
    let _ = std::fs::remove_dir_all(&src);
    for (rel, text) in files(&version) {
        put(&src, &rel, &text)?;
    }
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    designer(&format!("/LoadExternalDataProcessorOrReportFromFiles \"{}\" \"{}\"", src.join(format!("{name}.xml")).display(), out.display()))?;
    if out.is_file() { Ok(()) } else { Err("1С не создала файл".into()) }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::spec::{Change, REFS};

    fn f(name: &str, kind: &str) -> Field {
        Field { name: name.into(), kind: kind.into(), required: kind == "Файл", ..Default::default() }
    }
    pub fn processing() -> (Spec, Code) {
        let mut attrs = vec![f("ФайлЗагрузки", "Файл"), f("НачалоПериода", "Дата"), f("Обновлять", "Булево"), f("Комментарий", "Строка(100)")];
        attrs.extend(REFS.iter().enumerate().map(|(i, r)| f(&format!("Ссылка{i}"), &format!("{}.Объект{i}", r.ru))));
        let mut s = Spec {
            name: "Проверка".into(),
            title: "Проверка <генератора> & форм".into(),
            attributes: attrs,
            sections: vec![
                Section { name: "Товары".into(), columns: vec![f("Номенклатура", "СправочникСсылка.Номенклатура"), f("Количество", "Число(15,3)"), f("Цена", "Число(15,2)"), f("Сумма", "Число(15,2)"), f("Выбран", "Булево")], ..Default::default() },
                Section { name: "Ошибки".into(), columns: vec![f("Текст", "Строка")], ..Default::default() },
            ],
            commands: vec![Command { name: "Загрузить".into(), file: true, ..Default::default() }, Command { name: "Очистить".into(), ..Default::default() }],
            changes: vec![Change { field: "Товары.Количество".into(), task: "Сумма".into() }, Change { field: "Обновлять".into(), task: "Ничего".into() }],
            ..Default::default()
        };
        assert!(s.normalize().is_empty());
        let code = Code { object: vec!["Процедура Загрузить(ИмяФайла) Экспорт\n\tСтрока = Товары.Добавить();\n\tСтрока.Количество = 2;\nКонецПроцедуры".into(), String::new()], changes: vec!["ТекущаяСтрока.Сумма = ТекущаяСтрока.Количество * ТекущаяСтрока.Цена;".into(), String::new()] };
        (s, code)
    }
    pub fn report() -> Spec {
        let mut s = Spec {
            kind: Kind::Report,
            name: "ОстаткиТоваров".into(),
            title: "Остатки товаров".into(),
            query: "ВЫБРАТЬ\n\tТ.Склад КАК Склад,\n\tТ.Товар КАК Товар,\n\tТ.Количество КАК Количество\nИЗ\n\t(ВЫБРАТЬ \"Основной\" КАК Склад, \"Стол\" КАК Товар, 5 КАК Количество, ДАТАВРЕМЯ(2026, 12, 10) КАК Дата ОБЪЕДИНИТЬ ВСЕ ВЫБРАТЬ \"Основной\", \"Стул\", 7, ДАТАВРЕМЯ(2026, 12, 31, 23, 0, 0) ОБЪЕДИНИТЬ ВСЕ ВЫБРАТЬ \"Резерв\", \"Стул\", 1, ДАТАВРЕМЯ(2026, 12, 1) ОБЪЕДИНИТЬ ВСЕ ВЫБРАТЬ \"Старый\", \"Стул\", 100, ДАТАВРЕМЯ(2026, 11, 30)) КАК Т\nГДЕ\n\tТ.Дата МЕЖДУ &НачалоПериода И &КонецПериода\n\tИ Т.Дата < &НаДату\n\tИ &Кроме <> 1".into(),
            params: vec![f("Кроме", "СправочникСсылка.Номенклатура")],
            groups: vec!["Склад".into(), "Товар".into()],
            totals: vec!["Количество".into()],
            filters: vec!["Товар".into()],
            ..Default::default()
        };
        assert!(s.normalize().is_empty());
        s
    }
    #[test]
    fn modules_match_form() {
        let (s, c) = processing();
        let files = files(&s, &c, "2.9");
        let (form, module) = (&files["Проверка/Forms/Форма/Ext/Form.xml"], &files["Проверка/Forms/Форма/Ext/Form/Module.bsl"]);
        // У каждого обработчика формы есть процедура, номера элементов не повторяются.
        let re = regex::Regex::new(r"<(?:Event name=\x22\w+\x22|Action)>([^<]+)<").unwrap();
        let handlers: Vec<String> = re.captures_iter(form).map(|c| c[1].to_owned()).collect();
        assert_eq!(handlers.len(), 6);
        for h in handlers {
            assert!(module.contains(&format!("Процедура {h}(")), "{h}");
        }
        let items = form.split("<Attributes>").next().unwrap();
        let ids: Vec<&str> = items.split(" id=\"").skip(1).map(|s| s.split('"').next().unwrap()).collect();
        assert_eq!(ids.len(), ids.iter().collect::<std::collections::HashSet<_>>().len());
        assert!(files["Проверка/Ext/ObjectModule.bsl"].contains("Процедура Очистить() Экспорт"));
        assert_eq!(uuid().len(), 36);
        assert_eq!(decode(b"\xCF\xF0\xE8\xE2\xE5\xF2"), "Привет");
    }
    /// Нужна установленная 1С: AI1C_OUT=папка, запуск с --ignored --nocapture.
    #[test]
    #[ignore]
    fn real_build() {
        let out = PathBuf::from(std::env::var("AI1C_OUT").unwrap());
        let exe = platform(None).unwrap();
        let (s, c) = processing();
        for (s, c, f) in [(report(), Code::default(), "Отчет.erf"), (s, c, "Проверка.epf")] {
            let t = Instant::now();
            build(&exe, &out.join("work"), &s, &c, &out.join(f)).unwrap();
            println!("{f} {:.1?}", t.elapsed());
        }
    }
}
