//! Готовые процедуры для частых команд: загрузить файл, записать в регистр, заполнить таблицу.
//! Маленькая модель плохо пишет их с нуля, но хорошо правит образец с именами из самой обработки.
use crate::project;
use crate::spec::{Command, Field, Section, Spec, Type};
use crate::{onec, project::Fields};
use std::path::Path;

pub struct Pattern {
    pub code: String,
    /// Можно взять как есть, если модель не справилась. Иначе это только пример.
    pub whole: bool,
}

/// Начало слова без окончания: «Цена» есть и в «ценой».
fn stem(s: &str) -> String {
    let c: Vec<char> = s.to_lowercase().chars().collect();
    c[..c.len() - usize::from(c.len() > 3)].iter().collect()
}

fn re(s: &str) -> regex::Regex {
    regex::Regex::new(s).unwrap()
}

fn section<'a>(s: &'a Spec, c: &Command) -> Option<&'a Section> {
    s.sections.iter().find(|t| c.task.to_lowercase().contains(&t.name.to_lowercase())).or(s.sections.first())
}

/// Формулы колонок вида «Сумма = Цена * Количество»: колонка и выражение для строки `row`.
fn formulas(t: &Section, text: &str, row: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for f in &t.columns {
        let find = re(&format!(r"(?i)(?:^|[^\p{{L}}\p{{N}}_]){}\s*=\s*([^=;.\n]+)", f.name));
        let Some(c) = find.captures(text) else { continue };
        let mut ok = true;
        let word = re(r"[\p{L}_][\p{L}\p{N}_]*");
        let right = word.replace_all(c[1].trim(), |w: &regex::Captures| match t.columns.iter().find(|x| x.name.to_lowercase() == w[0].to_lowercase()) {
            Some(x) => format!("{row}.{}", x.name),
            None => {
                ok = false;
                String::new()
            }
        });
        if ok && re(r"^[\p{L}\p{N}_.\s*/+()-]+$").is_match(&right) && right.contains(['*', '/', '+', '-']) && !out.iter().any(|o| o.0 == f.name) {
            out.push((f.name.clone(), right.trim().to_owned()));
        }
    }
    out
}

fn is_ref(f: &Field) -> Option<(String, String)> {
    match f.ty() {
        Type::Ref(k, n) if !k.ru.starts_with("Перечисление") => Some((k.ru.trim_end_matches("Ссылка").to_owned(), n)),
        _ => None,
    }
}

fn load(s: &Spec, c: &Command) -> Option<String> {
    let t = section(s, c)?;
    let all = std::iter::once(c.task.as_str()).chain(s.changes.iter().filter(|x| x.field.starts_with(&format!("{}.", t.name))).map(|x| x.task.as_str())).collect::<Vec<_>>().join(";\n");
    let sums = formulas(t, &all, "НоваяСтрока");
    let plain = |f: &&Field| is_ref(f).is_none() && !sums.iter().any(|x| x.0 == f.name);
    let found = t.columns.iter().find(|f| is_ref(f).is_some());
    let by = re(r"[Рр]еквизит\p{L}*\s+([А-ЯЁ][\p{L}\p{N}_]*)").captures(&c.task).map(|m| m[1].to_owned());
    let key = by.or_else(|| t.columns.iter().filter(plain).find(|f| matches!(f.ty(), Type::Text(_))).map(|f| f.name.clone())).unwrap_or_else(|| "Наименование".into());
    // Порядок полей файла: перечисление после двоеточия, иначе порядок колонок таблицы.
    let mut fields: Vec<String> = re(r":\s*([^.:;\n]+,[^.:;\n]+)").captures(&c.task).map(|m| m[1].split(',').map(|x| x.trim().to_lowercase()).collect()).unwrap_or_default();
    let has = |list: &[String], n: &str| list.iter().position(|x| x.contains(&stem(n)));
    if !t.columns.iter().filter(plain).any(|f| has(&fields, &f.name).is_some()) {
        fields = t.columns.iter().filter(plain).map(|f| f.name.to_lowercase()).collect();
        if found.is_some() && has(&fields, &key).is_none() {
            fields.insert(0, key.to_lowercase());
        }
    }
    let mut o = format!("{}\n\n\t{}.Очистить();\n\tСтроки = ПрочитатьФайл(ИмяФайла);\n", onec::method_head(c), t.name);
    let mut tail = String::new();
    if let Some((f, (kind, name))) = found.and_then(|f| Some((f, is_ref(f)?))) {
        let k = has(&fields, &key).unwrap_or(0);
        o.push_str(&format!(
            "\n\t// Поиск одним запросом: {0}\n\tКлючи = Новый Массив;\n\tДля Каждого Поля Из Строки Цикл\n\t\tКлючи.Добавить(Поля[{k}]);\n\tКонецЦикла;\n\n\
             \tЗапрос = Новый Запрос;\n\tЗапрос.Текст =\n\t\"ВЫБРАТЬ\n\t|\tТаблица.Ссылка КАК Ссылка,\n\t|\tТаблица.{key} КАК Ключ\n\t|ИЗ\n\t|\t{kind}.{name} КАК Таблица\n\t|ГДЕ\n\t|\tТаблица.{key} В (&Ключи)\n\t|\tИ НЕ Таблица.ПометкаУдаления\";\n\
             \tЗапрос.УстановитьПараметр(\"Ключи\", Ключи);\n\tНайденные = Запрос.Выполнить().Выгрузить();\n",
            f.title
        ));
        tail = format!("\t\tНайденная = Найденные.Найти(Поля[{k}], \"Ключ\");\n\t\tЕсли Найденная = Неопределено Тогда\n\t\t\tСообщить(\"Не найдено: \" + Поля[{k}]);\n\t\tИначе\n\t\t\tНоваяСтрока.{} = Найденная.Ссылка;\n\t\tКонецЕсли;\n", f.name);
    }
    o.push_str(&format!("\n\tДля Каждого Поля Из Строки Цикл\n\t\tНоваяСтрока = {}.Добавить();\n", t.name));
    for f in t.columns.iter().filter(plain) {
        let Some(i) = has(&fields, &f.name) else { continue };
        match f.ty() {
            Type::Text(_) => o.push_str(&format!("\t\tНоваяСтрока.{} = Поля[{i}];\n", f.name)),
            Type::Number(..) => o.push_str(&format!("\t\tНоваяСтрока.{} = ЧислоИзТекста(Поля[{i}]);\n", f.name)),
            _ => {}
        }
    }
    o.push_str(&tail);
    for (n, x) in &sums {
        o.push_str(&format!("\t\tНоваяСтрока.{n} = {x};\n"));
    }
    o.push_str("\tКонецЦикла;\n\nКонецПроцедуры");
    Some(o)
}

fn write(s: &Spec, c: &Command, root: Option<&Path>, request: &str) -> Option<String> {
    let t = section(s, c)?;
    let low = c.task.to_lowercase();
    if !low.contains("регистр") || low.contains("накоплени") {
        return None;
    }
    let name = re(r"[Рр]егистр\p{Ll}*(?:\s+сведений)?\s+([А-ЯЁ][\p{L}\p{N}_]*)");
    let name = name.captures(&c.task).or_else(|| name.captures(request))?[1].to_owned();
    let known: Option<Fields> = match root {
        Some(r) => Some(project::register(r, &name)?),
        None => None,
    };
    let date = s.attributes.iter().find(|f| matches!(f.ty(), Type::Date | Type::DateTime));
    let mut set = String::new();
    if let Some(d) = date.filter(|_| known.as_ref().is_none_or(|k| k.periodic)) {
        set.push_str(&format!("\t\tЗапись.Период = {};\n", d.name));
    }
    let near = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase() || (stem(a).chars().count() > 3 && stem(a) == stem(b)) || a.to_lowercase().starts_with(&stem(b)) && a.chars().count().abs_diff(b.chars().count()) < 3;
    match &known {
        Some(k) => {
            for n in k.dimensions.iter().chain(&k.resources) {
                if let Some(f) = t.columns.iter().find(|f| near(&f.name, n)) {
                    set.push_str(&format!("\t\tЗапись.{n} = СтрокаТаблицы.{};\n", f.name));
                } else if let Some(f) = s.attributes.iter().find(|f| near(&f.name, n)) {
                    set.push_str(&format!("\t\tЗапись.{n} = {};\n", f.name));
                }
            }
        }
        None => {
            for f in s.attributes.iter().filter(|f| matches!(f.ty(), Type::Ref(..))) {
                set.push_str(&format!("\t\tЗапись.{0} = {0};\n", f.name));
            }
            for f in t.columns.iter().filter(|f| matches!(f.ty(), Type::Ref(..)) || matches!(f.ty(), Type::Number(..)) && low.contains(&stem(&f.name))) {
                set.push_str(&format!("\t\tЗапись.{0} = СтрокаТаблицы.{0};\n", f.name));
            }
        }
    }
    if !set.contains("СтрокаТаблицы") {
        return None;
    }
    let skip = t.columns.iter().find(|f| is_ref(f).is_some()).map_or(String::new(), |f| format!("\t\tЕсли Не ЗначениеЗаполнено(СтрокаТаблицы.{}) Тогда\n\t\t\tПродолжить;\n\t\tКонецЕсли;\n", f.name));
    Some(format!(
        "{}\n\n\tЗаписано = 0;\n\tДля Каждого СтрокаТаблицы Из {} Цикл\n{skip}\t\tЗапись = РегистрыСведений.{name}.СоздатьМенеджерЗаписи();\n{set}\t\tЗапись.Записать();\n\t\tЗаписано = Записано + 1;\n\tКонецЦикла;\n\tСообщить(\"Записано строк: \" + Записано);\n\nКонецПроцедуры",
        onec::method_head(c),
        t.name
    ))
}

/// Пометить на удаление отмеченные строки.
fn mark(s: &Spec, c: &Command) -> Option<String> {
    let t = section(s, c)?;
    let low = c.task.to_lowercase();
    let flag = t.columns.iter().find(|f| f.ty() == Type::Bool)?;
    let what = t.columns.iter().find(|f| is_ref(f).is_some())?;
    (low.contains("удален") && !low.contains("заполн")).then(|| {
        format!(
            "{}\n\n\tДля Каждого СтрокаТаблицы Из {} Цикл\n\t\tЕсли Не СтрокаТаблицы.{} Тогда\n\t\t\tПродолжить;\n\t\tКонецЕсли;\n\t\tПопытка\n\t\t\tДанные = СтрокаТаблицы.{}.ПолучитьОбъект();\n\t\t\tДанные.УстановитьПометкуУдаления(Истина);\n\t\tИсключение\n\t\t\tСообщить(\"Не помечено: \" + СтрокаТаблицы.{3} + \". \" + КраткоеПредставлениеОшибки(ИнформацияОбОшибке()));\n\t\tКонецПопытки;\n\tКонецЦикла;\n\nКонецПроцедуры",
            onec::method_head(c), t.name, flag.name, what.name
        )
    })
}

/// Заполнить таблицу запросом. Условия отбора знает только задание, поэтому это лишь пример.
fn fill(s: &Spec, c: &Command) -> Option<String> {
    let t = section(s, c)?;
    let low = c.task.to_lowercase();
    if !["заполн", "показ", "выбрать", "получить"].iter().any(|w| low.contains(w)) {
        return None;
    }
    let what = t.columns.iter().find(|f| is_ref(f).is_some())?;
    let (kind, name) = is_ref(what)?;
    let mut list = vec![format!("\t|\tТаблица.Ссылка КАК {}", what.name)];
    list.extend(t.columns.iter().filter(|f| f.name != what.name && matches!(f.ty(), Type::Text(_))).map(|f| format!("\t|\tТаблица.{0} КАК {0}", f.name)));
    Some(format!(
        "{}\n\n\t{}.Очистить();\n\tЗапрос = Новый Запрос;\n\tЗапрос.Текст =\n\t\"ВЫБРАТЬ\n{}\n\t|ИЗ\n\t|\t{kind}.{name} КАК Таблица\n\t|ГДЕ\n\t|\tНЕ Таблица.ПометкаУдаления\";\n\tВыборка = Запрос.Выполнить().Выбрать();\n\tПока Выборка.Следующий() Цикл\n\t\tЗаполнитьЗначенияСвойств({1}.Добавить(), Выборка);\n\tКонецЦикла;\n\nКонецПроцедуры",
        onec::method_head(c), t.name, list.join(",\n")
    ))
}

pub fn of(s: &Spec, c: &Command, root: Option<&Path>, request: &str) -> Option<Pattern> {
    if c.file {
        return load(s, c).map(|code| Pattern { code, whole: true });
    }
    write(s, c, root, request).map(|code| Pattern { code, whole: true }).or_else(|| mark(s, c).or_else(|| fill(s, c)).map(|code| Pattern { code, whole: false }))
}

/// Код без строк и комментариев, в нижнем регистре.
fn bare(code: &str) -> String {
    let (mut out, mut text) = (String::new(), false);
    for l in code.to_lowercase().lines() {
        let mut c = l.chars().peekable();
        while let Some(x) = c.next() {
            if x == '"' {
                text = !text;
                out.push(' ');
            } else if !text && x == '/' && c.peek() == Some(&'/') {
                break;
            } else if !text {
                out.push(x);
            }
        }
        out.push('\n');
    }
    out
}

/// Имена, которым в коде что-то присвоено: переменные, циклы, параметры.
fn declared(code: &str) -> Vec<String> {
    let b = bare(code);
    let set = re(r"(?m)(?:^|;)[ \t]*([\p{L}_][\p{L}\p{N}_]*)\s*=|для\s+(?:каждого\s+)?([\p{L}_][\p{L}\p{N}_]*)|перем\s+([^;]+);|(?:процедура|функция)\s+[\p{L}\p{N}_]+\s*\(([^)]*)\)");
    set.captures_iter(&b)
        .flat_map(|c| (1..5).filter_map(|i| c.get(i)).flat_map(|m| m.as_str().split(',').map(|x| x.split('=').next().unwrap_or("").trim().trim_start_matches("знач ").trim().to_owned()).collect::<Vec<_>>()).collect::<Vec<_>>())
        .filter(|n| !n.is_empty())
        .collect()
}

/// Обращение по индексу к переменной, которой нигде нет. `model` добавляет имена из образца: их проверяем в любом месте.
pub fn undeclared(s: &Spec, code: &str, model: Option<&str>) -> Vec<String> {
    let mut known = declared(code);
    known.extend(s.attributes.iter().map(|f| f.name.to_lowercase()).chain(s.sections.iter().map(|t| t.name.to_lowercase())));
    let expected = model.map(declared).unwrap_or_default();
    let b = bare(code);
    let mut out: Vec<String> = vec![];
    for c in re(r"(^|[^\p{L}\p{N}_.])([\p{L}_][\p{L}\p{N}_]*)(\s*\[)?").captures_iter(&b) {
        let n = &c[2];
        if (c.get(3).is_some() || expected.iter().any(|e| e == n)) && !known.iter().any(|k| k == n) && !out.iter().any(|o| o == n) {
            out.push(n.to_owned());
        }
    }
    out
}

/// Модель оставила заготовку вместо кода: пустой цикл или запрос на чужом языке.
pub fn hollow(code: &str) -> bool {
    let bare: String = code.lines().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with("//")).collect::<Vec<_>>().join("\n").to_lowercase();
    re(r"цикл\s*;?\nконеццикла|тогда\nконецесли").is_match(&bare) || bare.contains("|select ") || bare.contains("\"select ") || bare.lines().count() < 3
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spec() -> Spec {
        let mut s: Spec = serde_json::from_str(r#"{"имя":"Т","реквизиты":[{"имя":"ИмяФайлаЗагрузки","тип":"Файл"},{"имя":"ВидЦены","тип":"СправочникСсылка.ВидыЦен"},{"имя":"Дата","тип":"Дата"}],"табличные_части":[{"имя":"Товары","колонки":[{"имя":"Номенклатура","тип":"СправочникСсылка.Номенклатура"},{"имя":"Артикул","тип":"Строка(50)"},{"имя":"Цена","тип":"Число(15,2)"},{"имя":"Количество","тип":"Число(15,3)"},{"имя":"Сумма","тип":"Число(15,2)"}]}],
          "команды":[{"имя":"Загрузить","что_делает":"Очистить Товары. Прочитать Excel, разделитель табуляция: артикул, цена, количество. Номенклатуру найти одним запросом по реквизиту Артикул. Заполнить Товары, Сумма = Цена * Количество.","читает_файл":true},{"имя":"ЗаписатьЦены","что_делает":"Создать запись в регистр ЦеныНоменклатуры с датой, видом цены, артикулом и ценой из Товары."}]}"#).unwrap();
        s.normalize();
        s
    }
    #[test]
    fn loads_and_writes() {
        let s = spec();
        let a = of(&s, &s.commands[0], None, "").unwrap();
        assert!(a.whole && !hollow(&a.code), "{}", a.code);
        for want in ["НоваяСтрока.Артикул = Поля[0];", "НоваяСтрока.Цена = ЧислоИзТекста(Поля[1]);", "НоваяСтрока.Количество = ЧислоИзТекста(Поля[2]);", "НоваяСтрока.Сумма = НоваяСтрока.Цена * НоваяСтрока.Количество;", "Справочник.Номенклатура КАК Таблица", "Таблица.Артикул В (&Ключи)"] {
            assert!(a.code.contains(want), "{want}\n{}", a.code);
        }
        let b = of(&s, &s.commands[1], None, "").unwrap().code;
        for want in ["РегистрыСведений.ЦеныНоменклатуры.", "Запись.Период = Дата;", "Запись.ВидЦены = ВидЦены;", "Запись.Номенклатура = СтрокаТаблицы.Номенклатура;", "Запись.Цена = СтрокаТаблицы.Цена;"] {
            assert!(b.contains(want), "{want}\n{b}");
        }
        assert!(!b.contains("Количество"));
    }
    #[test]
    fn finds_undeclared() {
        let s = spec();
        let p = of(&s, &s.commands[0], None, "").unwrap().code;
        assert!(undeclared(&s, &p, Some(&p)).is_empty());
        // Так ответила настоящая модель: переменная цикла переименована только в заголовке.
        let broken = p.replace("Каждого Поля Из", "Каждого Строка Из");
        assert_eq!(undeclared(&s, &broken, None), ["поля"]);
        assert_eq!(undeclared(&s, &p.replace("НоваяСтрока = Товары", "Другая = Товары"), Some(&p)), ["новаястрока"]);
        assert!(undeclared(&s, "Процедура А(Знач Б, В = 1)\n\tПерем Г, Д;\n\tБ[0] = В[1] + Г[2] + Д[0] + Товары[0].Цена; // Е[0]\n\tЖ = \"З[0]\";\nКонецПроцедуры", None).is_empty());
    }
    #[test]
    fn finds_hollow_code() {
        assert!(hollow("Процедура А()\n\tДля Каждого Б Из В Цикл\n\t\t// тут\n\tКонецЦикла;\nКонецПроцедуры"));
        assert!(!hollow("Процедура А()\n\tДля Каждого Б Из В Цикл\n\t\tБ.Г = 1;\n\tКонецЦикла;\nКонецПроцедуры"));
    }

    /// Собирает обработки из одних образцов, чтобы выполнить их в 1С: AI1C_OUT.
    #[test]
    #[ignore]
    fn real_patterns() {
        let out = std::path::PathBuf::from(std::env::var("AI1C_OUT").unwrap());
        let exe = onec::platform(None).unwrap();
        let mut two: Spec = serde_json::from_str(r#"{"имя":"Пометка","табличные_части":[{"имя":"Список","колонки":[{"имя":"Выбран","тип":"Булево"},{"имя":"Товар","тип":"СправочникСсылка.Номенклатура"},{"имя":"Артикул","тип":"Строка(50)"}]}],
          "команды":[{"имя":"Заполнить","что_делает":"Заполнить Список номенклатурой."},{"имя":"Пометить","что_делает":"Пометить на удаление выбранные строки Список."}]}"#).unwrap();
        two.normalize();
        for (s, file) in [(spec(), "Образец1.epf"), (two, "Образец2.epf")] {
            let code = onec::Code { object: s.commands.iter().map(|c| of(&s, c, None, "").unwrap().code).collect(), changes: vec![] };
            onec::build(&exe, &out.join("work"), &s, &code, &out.join(file)).unwrap();
        }
    }
}
