//! Схема компоновки данных и форма отчёта.
use crate::onec::{NS, esc, type_xml, uuid};
use crate::spec::{Field, Spec, Type, human, query_fields};

fn title(tag: &str, text: &str) -> String {
    format!(r#"<{tag} xsi:type="v8:LocalStringType"><v8:item><v8:lang>ru</v8:lang><v8:content>{}</v8:content></v8:item></{tag}>"#, esc(text))
}

const MONTH: &str = r#"xsi:type="v8:StandardPeriod"><v8:variant xsi:type="v8:StandardPeriodVariant">ThisMonth</v8:variant"#;

/// Пара параметров «начало и конец», вместо которой пользователь выбирает один период.
fn period(p: &[Field]) -> Option<(String, String)> {
    let date = |f: &&Field| matches!(f.ty(), Type::Date | Type::DateTime);
    let find = |keys: [&str; 2]| p.iter().filter(date).find(|f| keys.iter().any(|k| f.name.to_lowercase().contains(k))).map(|f| f.name.clone());
    match (find(["начал", "датас"]), find(["конец", "оконч"])) {
        (Some(a), Some(b)) if a != b && !p.iter().any(|f| f.name.to_lowercase() == "период") => Some((a, b)),
        _ => None,
    }
}

pub fn template(s: &Spec) -> String {
    let fields = query_fields(&s.query);
    let set: String = fields.iter().map(|f| format!(r#"<field xsi:type="DataSetFieldField"><dataPath>{f}</dataPath><field>{f}</field>{}</field>"#, title("title", &human(f)))).collect();
    let totals: String = s.totals.iter().map(|f| format!("<totalField><dataPath>{f}</dataPath><expression>Сумма({f})</expression></totalField>")).collect();
    let pair = period(&s.params);
    let mut params = String::new();
    let mut shown = String::new();
    // Параметр виден в быстрых настройках отчёта.
    let mut show = |name: &str, value: &str| {
        shown.push_str(&format!(r#"<dcscor:item xsi:type="dcsset:SettingsParameterValue"><dcscor:parameter>{name}</dcscor:parameter>{value}<dcsset:userSettingID>{}</dcsset:userSettingID></dcscor:item>"#, uuid()));
    };
    if pair.is_some() {
        params.push_str(&format!("<parameter><name>Период</name>{}<valueType><v8:Type>v8:StandardPeriod</v8:Type></valueType><value {MONTH}></value><useRestriction>false</useRestriction><use>Always</use></parameter>", title("title", "Период")));
        show("Период", &format!("<dcscor:value {MONTH}></dcscor:value>"));
    }
    let lists = regex::Regex::new(r"(?i)(?:\sВ|\sIN|ИЕРАРХИИ|HIERARCHY)\s*\(\s*&([\p{L}\p{N}_]+)\s*\)").unwrap();
    let lists: Vec<String> = lists.captures_iter(&s.query).map(|c| c[1].to_lowercase()).collect();
    for p in &s.params {
        let n = &p.name;
        let t = if p.kind.is_empty() { String::new() } else { format!("<valueType>{}</valueType>", type_xml(&p.ty())) };
        let bound = pair.as_ref().and_then(|(a, b)| if n == a { Some("ДатаНачала") } else if n == b { Some("ДатаОкончания") } else { None });
        if let Some(b) = bound {
            params.push_str(&format!("<parameter><name>{n}</name>{}<valueType>{}</valueType><value xsi:type=\"xs:dateTime\">0001-01-01T00:00:00</value><useRestriction>true</useRestriction><expression>&amp;Период.{b}</expression></parameter>", title("title", &p.title), type_xml(&Type::DateTime)));
            continue;
        }
        let list = if lists.contains(&n.to_lowercase()) { "<valueListAllowed>true</valueListAllowed>" } else { "" };
        // Дата отчёта по умолчанию сегодняшняя.
        let date = matches!(p.ty(), Type::Date | Type::DateTime);
        let value = if date { r#"<value xsi:type="v8:StandardBeginningDate"><v8:variant xsi:type="v8:StandardBeginningDateVariant">BeginningOfNextDay</v8:variant></value>"# } else { r#"<value xsi:nil="true"/>"# };
        params.push_str(&format!("<parameter><name>{n}</name>{}{t}{value}<useRestriction>false</useRestriction>{list}<use>Always</use></parameter>", title("title", &p.title)));
        show(n, &value.replace("<value", "<dcscor:value").replace("</value", "</dcscor:value"));
    }
    let selection: String = fields.iter().map(|f| format!(r#"<dcsset:item xsi:type="dcsset:SelectedItemField"><dcsset:field>{f}</dcsset:field></dcsset:item>"#)).collect();
    let filter: String = s.filters.iter().map(|f| {
        format!(r#"<dcsset:item xsi:type="dcsset:FilterItemComparison"><dcsset:use>false</dcsset:use><dcsset:left xsi:type="dcscor:Field">{f}</dcsset:left><dcsset:comparisonType>Equal</dcsset:comparisonType><dcsset:userSettingID>{}</dcsset:userSettingID></dcsset:item>"#, uuid())
    }).collect();
    let filter = if filter.is_empty() { filter } else { format!("<dcsset:filter>{filter}</dcsset:filter>") };
    let auto = r#"<dcsset:order><dcsset:item xsi:type="dcsset:OrderItemAuto"/></dcsset:order><dcsset:selection><dcsset:item xsi:type="dcsset:SelectedItemAuto"/></dcsset:selection>"#;
    // Внутри последней группировки детальные записи, если в них есть что показать.
    let rest = fields.iter().any(|f| !s.groups.contains(f) && !s.totals.contains(f)) || s.groups.is_empty();
    let mut groups = if rest { format!(r#"<dcsset:item xsi:type="dcsset:StructureItemGroup">{auto}</dcsset:item>"#) } else { String::new() };
    for g in s.groups.iter().rev() {
        groups = format!(r#"<dcsset:item xsi:type="dcsset:StructureItemGroup"><dcsset:groupItems><dcsset:item xsi:type="dcsset:GroupItemField"><dcsset:field>{g}</dcsset:field><dcsset:groupType>Items</dcsset:groupType><dcsset:periodAdditionType>None</dcsset:periodAdditionType><dcsset:periodAdditionBegin xsi:type="xs:dateTime">0001-01-01T00:00:00</dcsset:periodAdditionBegin><dcsset:periodAdditionEnd xsi:type="xs:dateTime">0001-01-01T00:00:00</dcsset:periodAdditionEnd></dcsset:item></dcsset:groupItems>{auto}{groups}</dcsset:item>"#);
    }
    let shown = if shown.is_empty() { shown } else { format!("<dcsset:dataParameters>{shown}</dcsset:dataParameters>") };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<DataCompositionSchema xmlns="http://v8.1c.ru/8.1/data-composition-system/schema" xmlns:cfg="http://v8.1c.ru/8.1/data/enterprise/current-config" xmlns:dcscom="http://v8.1c.ru/8.1/data-composition-system/common" xmlns:dcscor="http://v8.1c.ru/8.1/data-composition-system/core" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dataSource><name>ИсточникДанных1</name><dataSourceType>Local</dataSourceType></dataSource><dataSet xsi:type="DataSetQuery"><name>НаборДанных1</name>{set}<dataSource>ИсточникДанных1</dataSource><query>{query}</query></dataSet>{totals}{params}<settingsVariant><dcsset:name>Основной</dcsset:name>{presentation}<dcsset:settings><dcsset:selection>{selection}</dcsset:selection>{filter}{shown}<dcsset:outputParameters><dcscor:item xsi:type="dcsset:SettingsParameterValue"><dcscor:parameter>Заголовок</dcscor:parameter>{head}</dcscor:item></dcsset:outputParameters>{groups}</dcsset:settings></settingsVariant></DataCompositionSchema>"#,
        query = esc(&s.query),
        presentation = title("dcsset:presentation", "Основной"),
        head = title("dcscor:value", &s.title),
    )
}

pub fn form(s: &Spec, version: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:dcscor="http://v8.1c.ru/8.1/data-composition-system/core" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" {NS} version="{version}"><ReportResult>Результат</ReportResult><DetailsData>ДанныеРасшифровки</DetailsData><ReportFormType>Main</ReportFormType><CustomSettingsFolder>БыстрыеНастройки</CustomSettingsFolder><AutoCommandBar name="ФормаКоманднаяПанель" id="-1"/><ChildItems><UsualGroup name="БыстрыеНастройки" id="1"><Group>Vertical</Group><Representation>None</Representation><ShowTitle>false</ShowTitle><ExtendedTooltip name="БыстрыеНастройкиРасширеннаяПодсказка" id="2"/></UsualGroup><SpreadSheetDocumentField name="Результат" id="3"><DataPath>Результат</DataPath><TitleLocation>None</TitleLocation><ContextMenu name="РезультатКонтекстноеМеню" id="4"/><ExtendedTooltip name="РезультатРасширеннаяПодсказка" id="5"/></SpreadSheetDocumentField></ChildItems><Attributes><Attribute name="Отчет" id="1"><Type><v8:Type>cfg:ExternalReportObject.{name}</v8:Type></Type><MainAttribute>true</MainAttribute></Attribute><Attribute name="Результат" id="2"><Type><v8:Type xmlns:mxl="http://v8.1c.ru/8.2/data/spreadsheet">mxl:SpreadsheetDocument</v8:Type></Type></Attribute><Attribute name="ДанныеРасшифровки" id="3"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute></Attributes></Form>"#,
        name = s.name
    )
}

pub fn form_module() -> String {
    "// Отчёт формирует платформа по схеме компоновки данных: настройки, отборы\n// и команда «Сформировать» работают без кода в этом модуле.\n".into()
}
