//! Работа со всем модулем: описания процедур и функций, исправление замечаний проверки.
//! Модель получает по одному методу: так модуль любого размера помещается в её память.
use crate::ai::Progress;
use crate::bsl::{Checker, Note};
use crate::make::Query;
use crate::patch::{self, Method};
use crate::{edit, spec};
use serde_json::{Value, json};

/// Столько методов правит модель за один раз: дальше ждать слишком долго.
const FIX_METHODS: usize = 12;

pub struct Param {
    pub name: String,
    /// Значение по умолчанию: параметр необязательный.
    pub optional: bool,
}

pub fn params(head: &str) -> Vec<Param> {
    let Some(open) = head.find('(') else { return vec![] };
    let (mut depth, mut quoted, mut part, mut out) = (0, false, String::new(), vec![]);
    for c in head[open..].chars() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => {
                depth += 1;
                if depth == 1 {
                    continue;
                }
            }
            ')' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            ',' if !quoted && depth == 1 => {
                out.push(std::mem::take(&mut part));
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    out.push(part);
    out.iter()
        .filter_map(|p| {
            let (left, rest) = p.split_once('=').map_or((p.as_str(), false), |(l, _)| (l, true));
            let name = left.split_whitespace().rfind(|w| !["знач", "val"].contains(&w.to_lowercase().as_str()))?;
            Some(Param { name: name.to_owned(), optional: rest })
        })
        .collect()
}

fn is_function(m: &Method) -> bool {
    let h = m.head.to_lowercase();
    let h = h.trim_start_matches("асинх ").trim_start_matches("async ").trim_start();
    h.starts_with("функция") || h.starts_with("function")
}

/// Методы без комментария перед заголовком.
pub fn undescribed(text: &str) -> Vec<Method> {
    let lines: Vec<&str> = text.lines().collect();
    patch::methods(text).into_iter().filter(|m| !lines[m.from..m.to].iter().take_while(|l| l.trim_start().starts_with(['/', '&'])).any(|l| l.trim_start().starts_with("//"))).collect()
}

fn schema(m: &Method) -> Value {
    let one = json!({"type": "object", "properties": {"имя": {"type": "string"}, "тип": {"type": "string"}, "описание": {"type": "string"}}, "required": ["имя", "тип", "описание"], "additionalProperties": false});
    let mut p = json!({"назначение": {"type": "string"}, "параметры": {"type": "array", "items": one}});
    let mut need = vec!["назначение", "параметры"];
    if is_function(m) {
        p["возврат"] = json!({"type": "object", "properties": {"тип": {"type": "string"}, "описание": {"type": "string"}}, "required": ["тип", "описание"], "additionalProperties": false});
        need.push("возврат");
    }
    json!({"type": "object", "properties": p, "required": need, "additionalProperties": false})
}

/// Описание по стандарту 1С. Имена параметров берём из заголовка, из ответа только слова.
fn comment(m: &Method, answer: &Value) -> Vec<String> {
    let clean = |v: &Value| v.as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ").trim_start_matches(['/', ' ']).to_owned();
    let or = |s: String, d: &str| if s.is_empty() { d.to_owned() } else { s };
    let end = |s: String| if s.is_empty() || s.ends_with(['.', '!', '?', ':']) { s } else { s + "." };
    let mut out = vec![format!("// {}", end(or(clean(&answer["назначение"]), &spec::human(&m.name))))];
    let list = params(&m.head);
    if !list.is_empty() {
        out.extend(["//".into(), "// Параметры:".into()]);
        for p in &list {
            let said = answer["параметры"].as_array().into_iter().flatten().find(|a| a["имя"].as_str().is_some_and(|n| n.trim().to_lowercase() == p.name.to_lowercase()));
            let said = said.unwrap_or(&Value::Null);
            let text = end(or(clean(&said["описание"]), &spec::human(&p.name)));
            out.push(format!("//  {} - {} - {}{text}", p.name, or(clean(&said["тип"]), "Произвольный"), if p.optional { "необязательный, " } else { "" }));
        }
    }
    if is_function(m) {
        out.extend(["//".into(), "// Возвращаемое значение:".into()]);
        let (t, d) = (or(clean(&answer["возврат"]["тип"]), "Произвольный"), end(clean(&answer["возврат"]["описание"])));
        out.push(if d.is_empty() { format!("//  {t}") } else { format!("//  {t} - {d}") });
    }
    out.push("//".into());
    out
}

/// Вставить описания перед методами. Номера строк относятся к исходному тексту.
fn insert(text: &str, list: &[(usize, Vec<String>)]) -> String {
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    for (at, c) in list.iter().rev() {
        lines.splice(at..at, c.iter().cloned());
    }
    lines.join("\n")
}

/// Описать все методы без описания. `ready` получает текст после каждого метода: остановка не теряет сделанное.
pub async fn describe<F>(text: &str, limit: usize, progress: impl Fn(Progress), ready: impl Fn(String), ask: impl Fn(Query) -> F) -> Result<(String, String), String>
where
    F: Future<Output = Result<String, String>>,
{
    let todo = undescribed(text);
    if todo.is_empty() {
        return Ok((text.to_owned(), "У всех процедур и функций уже есть описание.".into()));
    }
    let mut done = vec![];
    let mut bare = 0;
    for (i, m) in todo.iter().enumerate() {
        progress(Progress::Status(format!("Описание {} из {}: {}", i + 1, todo.len(), m.name)));
        progress(Progress::Place(m.from, m.to));
        let code: String = patch::lines_of(text, m.from, m.to).chars().take(limit).collect();
        let q = Query {
            system: "Ты описываешь процедуры и функции 1С:Предприятие 8.3 по-русски. Назначение: одно короткое предложение о том, что метод делает, с глагола в третьем лице, без слов «процедура» и «функция». \
                     Тип: тип платформы 1С, например Строка, Число, Дата, Булево, Массив, Структура, ТаблицаЗначений, СправочникСсылка.Номенклатура. Если тип из кода не ясен: Произвольный. Описание параметра: до десяти слов."
                .into(),
            prompt: format!("Опиши метод {}:\n```bsl\n{code}\n```", m.name),
            schema: Some(schema(m)),
            one_block: false,
        };
        let said = ask(q).await?;
        let v = serde_json::from_str::<Value>(crate::ai::strip_fence(&said).trim()).unwrap_or(Value::Null);
        bare += v.is_null() as usize;
        done.push((m.from, comment(m, &v)));
        ready(insert(text, &done));
    }
    let mut note = format!("Добавлено описаний: {}. Проверьте типы параметров: модель определяет их по коду.", done.len());
    if bare > 0 {
        note.push_str(&format!(" Для {bare} модель не дала текста, там стоит заготовка."));
    }
    Ok((insert(text, &done), note))
}

/// Исправить замечания: сначала то, что сервер умеет сам, остальное по методам правит модель.
pub async fn fix<F>(text: &str, limit: usize, checker: &Checker, progress: impl Fn(Progress), ready: impl Fn(String), ask: impl Fn(Query) -> F) -> Result<(String, String), String>
where
    F: Future<Output = Result<String, String>>,
{
    progress(Progress::Status("Исправляю простые замечания".into()));
    let before = checker.look(text).await?;
    if before.is_empty() {
        return Ok((text.to_owned(), "Замечаний нет.".into()));
    }
    let mut now = checker.tidy(text).await?;
    ready(now.clone());
    // Советы не трогаем: они о стиле, а каждая правка моделью это риск.
    let hard = |n: &Note| n.level <= 2;
    let mut left = checker.look(&now).await?;
    let names: Vec<String> = {
        let mut v: Vec<String> = vec![];
        for n in left.iter().filter(|n| hard(n)) {
            if let Some(m) = patch::method_at(&now, n.line - 1)
                && !v.contains(&m.name)
            {
                v.push(m.name);
            }
        }
        v
    };
    for (i, name) in names.iter().take(FIX_METHODS).enumerate() {
        // Прошлые правки сдвинули строки, ищем метод заново.
        let Some(m) = patch::methods(&now).into_iter().find(|m| m.name == *name) else { continue };
        let mine: Vec<&Note> = left.iter().filter(|n| hard(n) && (m.from + 1..=m.to).contains(&n.line)).collect();
        if mine.is_empty() {
            continue;
        }
        progress(Progress::Status(format!("Метод {} из {}: {name}, замечаний: {}", i + 1, names.len().min(FIX_METHODS), mine.len())));
        // В редакторе пока прежний текст, поэтому место ищем в нём.
        if let Some(m) = patch::methods(text).into_iter().find(|m| m.name == *name) {
            progress(Progress::Place(m.from, m.to));
        }
        let part = patch::lines_of(&now, m.from, m.to);
        let list: String = mine.iter().take(8).map(|n| format!("- строка «{}»: {}\n", now.lines().nth(n.line - 1).unwrap_or("").trim(), n.text)).collect();
        let request = format!("исправь замечания проверки, поведение не меняй:\n{list}");
        let quiet = |_| ();
        let Ok((new, _)) = edit::run(edit::Task { text: &part, request: &request, background: "", limit, add: None, others: &[], root: None }, None, quiet, &ask).await else { continue };
        let all: Vec<&str> = now.split('\n').collect();
        let next = [&all[..m.from], &new.split('\n').collect::<Vec<_>>(), &all[m.to.min(all.len())..]].concat().join("\n");
        // Берём правку, только если замечаний стало меньше и ошибок не прибавилось.
        let found = checker.look(&next).await?;
        let count = |v: &[Note], l: u8| v.iter().filter(|n| n.level <= l).count();
        if count(&found, 1) <= count(&left, 1) && count(&found, 2) < count(&left, 2) {
            (now, left) = (next, found);
            ready(now.clone());
        }
    }
    let rest = left.iter().filter(|n| hard(n)).count();
    let mut note = format!("Замечаний было {}, осталось {}.", before.len(), left.len());
    if rest > 0 {
        note.push_str(&format!(" Ошибок и предупреждений среди них: {rest}, их нужно посмотреть самому."));
    }
    Ok((now, note))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    const CODE: &str = "// Старое\nПроцедура А() Экспорт\nКонецПроцедуры\n\n&НаСервере\nФункция Цена(Знач Товар, Дата = Неопределено, Разделитель = \",\")\n\tВозврат 1;\nКонецФункции\n";

    #[test]
    fn reads_signature() {
        let m = undescribed(CODE);
        assert_eq!(m.len(), 1);
        let p: Vec<(String, bool)> = params(&m[0].head).into_iter().map(|p| (p.name, p.optional)).collect();
        assert_eq!(p, [("Товар".into(), false), ("Дата".into(), true), ("Разделитель".into(), true)]);
        assert!(params("Процедура А()").is_empty());
    }

    #[tokio::test]
    async fn describes_before_directive_and_keeps_code() {
        let ask = |_: Query| async { Ok::<_, String>(r#"{"назначение":"Возвращает цену товара","параметры":[{"имя":"товар","тип":"СправочникСсылка.Номенклатура","описание":"товар"},{"имя":"Лишний","тип":"Число","описание":"нет такого"}],"возврат":{"тип":"Число","описание":"цена"}}"#.into()) };
        let steps = Mutex::new(0);
        let (new, note) = describe(CODE, 5000, |_| (), |_| *steps.lock().unwrap() += 1, ask).await.unwrap();
        assert!(new.contains("КонецПроцедуры\n\n// Возвращает цену товара.\n//\n// Параметры:\n//  Товар - СправочникСсылка.Номенклатура - товар.\n//  Дата - Произвольный - необязательный, Дата.\n"), "{new}");
        assert!(new.contains("// Возвращаемое значение:\n//  Число - цена.\n//\n&НаСервере\nФункция Цена("), "{new}");
        assert!(!new.contains("Лишний"));
        let kept: Vec<&str> = new.lines().filter(|l| !l.starts_with("//")).collect();
        assert_eq!(kept, CODE.lines().filter(|l| !l.starts_with("//")).collect::<Vec<_>>());
        assert!(note.contains('1') && *steps.lock().unwrap() == 1);
        assert!(undescribed(&new).is_empty());
    }

    /// Настоящие модель и сервер: AI1C_HOME, запуск с --ignored --nocapture.
    #[tokio::test]
    #[ignore]
    async fn real_whole_module() {
        use crate::engine::{Engine, Role};
        let text = "процедура РассчитатьСуммы(Товары,Скидка) Экспорт\n\tЛишнее = 1;\n\tДля Каждого Строка Из Товары Цикл\n\t\tСтрока.Сумма=Строка.Цена * Строка.Количество * (1 - Скидка / 100);\n\tКонецЦикла\nКонецПроцедуры\n\nФункция ОстатокТовара(Знач Товар, Склад = Неопределено) Экспорт\n\tЗапрос = Новый Запрос(\"ВЫБРАТЬ\n\t|\tО.КоличествоОстаток КАК Количество\n\t|ИЗ\n\t|\tРегистрНакопления.ТоварыНаСкладах.Остатки(, Номенклатура = &Товар) КАК О\");\n\tЗапрос.УстановитьПараметр(\"Товар\", Товар);\n\tВыборка = Запрос.Выполнить().Выбрать();\n\tЕсли Выборка.Следующий() Тогда\n\t\tВозврат Выборка.Количество;\n\tКонецЕсли;\nКонецФункции\n";
        let (e, cfg, checker) = (Engine::new(), crate::config::Config::default(), Checker::default());
        println!("{:#?}", checker.look(text).await.unwrap());
        let link = e.link(Role::Chat, &cfg.local_chat, true, |s| println!("{s}")).await.unwrap();
        let t = std::time::Instant::now();
        let say = |p| if let Progress::Status(s) = p { println!("{:.0?} {s}", t.elapsed()) };
        let ask = |q: Query| {
            let link = link.clone();
            async move { crate::local::once(link, q, |_| ()).await }
        };
        let (fixed, note) = fix(text, 6500, &checker, say, |_| (), ask).await.unwrap();
        println!("{:.0?} {note}\n{fixed}", t.elapsed());
        let (done, note) = describe(&fixed, 6500, say, |_| (), ask).await.unwrap();
        println!("{:.0?} {note}\n{done}", t.elapsed());
    }
}
