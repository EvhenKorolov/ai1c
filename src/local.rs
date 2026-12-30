//! Чат и дополнение на локальной модели.
use crate::ai::{Progress, first_lines, last_lines};
use crate::editor::Context;
#[cfg(test)]
use crate::engine::Role;
use crate::engine::Link;
use crate::{lint, project};
use serde_json::json;
use std::path::Path;

/// Образец правильного кода: без него маленькие модели путают 1С с SQL и Python.
const PRIMER: &str = include_str!("primer.bsl");

#[derive(Clone, PartialEq)]
pub struct Turn {
    pub role: &'static str,
    pub text: String,
}

pub fn chat_system(version: Option<&str>) -> String {
    let version = version.map(|v| format!(" Платформа 1С:Предприятие {v}.")).unwrap_or_default();
    format!(
        "Ты помощник разработчика 1С, встроенный в Конфигуратор.{version} Отвечай по-русски, кратко и по делу.\n\
         Код пиши только на встроенном языке 1С с русскими ключевыми словами, каждый фрагмент в блоке ```bsl.\n\
         Правила:\n\
         - Цикл: Для Каждого Строка Из Таблица Цикл ... КонецЦикла; Условие: Если ... Тогда ... ИначеЕсли ... Иначе ... КонецЕсли;\n\
         - Блоки закрываются словами КонецЕсли, КонецЦикла, КонецПроцедуры, фигурных скобок нет. Не равно: <>. Комментарий: //\n\
         - Запрос пишется на языке запросов 1С: ВЫБРАТЬ, ИЗ, ГДЕ, СГРУППИРОВАТЬ ПО, параметры через &Имя и УстановитьПараметр. Каждая строка текста запроса начинается с |\n\
         - Виртуальные таблицы: Остатки(&Дата, Склад = &Склад), СрезПоследних(&Дата, Номенклатура = &Номенклатура), Обороты(&Начало, &Конец, , Склад = &Склад). Дата это всегда отдельный первый параметр, в условие её не пиши.\n\
         - Запрос.Выполнить() внутри цикла это грубая ошибка. Исправление: до цикла Ключи = Товары.ВыгрузитьКолонку(\"Номенклатура\"), один запрос с условием Номенклатура В (&Ключи), результат в таблицу значений, в цикле только Таблица.Найти(Стр.Номенклатура, \"Номенклатура\") с проверкой на Неопределено.\n\
         - Проверяя код, ищи по порядку: запрос в цикле, выборка без Следующий(), обращение к Неопределено, условия виртуальных таблиц в ГДЕ, обращение к базе на клиенте. Называй только то, что действительно есть в коде.\n\
         - Не выдумывай методы, реквизиты и объекты. Если имя неизвестно, скажи об этом.\n\
         - При правке присланного кода давай его полную замену без сокращений.\n\n\
         Образец стиля и синтаксиса, на него не ссылайся:\n```bsl\n{PRIMER}```"
    )
}

fn closed(answer: &str) -> bool {
    answer.lines().filter(|l| l.trim_start().starts_with("```")).count() >= 2
}

/// Последние строки трижды повторяют друг друга.
fn looped(answer: &str) -> bool {
    let l: Vec<&str> = answer.lines().map(str::trim).filter(|l| !l.is_empty()).rev().take(36).collect();
    (1..=12).any(|p| l.len() >= p * 3 && (p..p * 3).all(|i| l[i] == l[i - p]) && l[..p].iter().map(|x| x.chars().count()).sum::<usize>() > 12)
}

/// Отдельное поручение без истории. `on` получает написанное к этому времени.
pub async fn once(link: Link, q: crate::make::Query, on: impl Fn(&str)) -> Result<String, String> {
    let need = link.tokens(&q.system).await? + link.tokens(&q.prompt).await? + 100;
    let room = link.ctx.saturating_sub(need);
    if room < 700 {
        return Err("Задание не помещается в память локальной модели. Опишите короче или уберите приложенный код.".into());
    }
    let mut body = json!({"messages": [{"role": "system", "content": q.system}, {"role": "user", "content": q.prompt}],
        "stream": true, "temperature": 0.1, "top_p": 0.9, "max_tokens": room.min(link.answer()), "cache_prompt": true});
    if q.schema.is_none() {
        // Без штрафа маленькая модель может зациклиться на одной строке. JSON он портит: там повторы нормальны.
        body["repeat_penalty"] = json!(1.05);
    }
    if let Some(schema) = q.schema {
        body["response_format"] = json!({"type": "json_schema", "json_schema": {"name": "description", "strict": true, "schema": schema}});
    }
    let (mut answer, mut finish) = (String::new(), String::new());
    link.stream("/v1/chat/completions", &body, |v| {
        let c = &v["choices"][0];
        if let Some(t) = c["delta"]["content"].as_str() {
            answer.push_str(t);
            on(&answer);
            // Первый блок кода закрыт или пошли повторы: дальше ждать нечего.
            if t.contains(['\n', '`']) && (q.one_block && closed(&answer) || looped(&answer)) {
                finish = "stop".into();
                return false;
            }
        }
        if let Some(f) = c["finish_reason"].as_str() {
            finish = f.to_owned();
        }
        true
    })
    .await?;
    match finish.as_str() {
        "stop" => Ok(answer),
        // В обрезанном ответе главная процедура может быть уже целой.
        "length" if q.one_block && answer.to_lowercase().contains("конецпроцедуры") => Ok(answer),
        #[cfg(test)]
        "length" => Err(format!("Ответ модели не поместился. {answer}")),
        #[cfg(not(test))]
        "length" => Err("Ответ модели не поместился. Разбейте задачу на части.".into()),
        _ => Err("Ответ прервался: движок закрыл соединение.".into()),
    }
}

/// Один вопрос. Возвращает новую историю, при ошибке прежняя остаётся в силе.
pub async fn chat(
    link: Link,
    version: Option<String>,
    // Правила команды.
    rules: &str,
    project: Option<&Path>,
    mut history: Vec<Turn>,
    question: String,
    // Сведения только для этого вопроса: в истории они не остаются.
    extra: String,
    progress: impl Fn(Progress),
) -> Result<Vec<Turn>, String> {
    let system = chat_system(version.as_deref()) + &crate::rules::system(rules);
    let mut budget = link.ctx.saturating_sub(link.answer() + 200);
    let mut need = link.tokens(&system).await? + link.tokens(&question).await?;
    if need > budget {
        return Err("Приложенный код не помещается в память локальной модели. Выделите одну процедуру вместо всего модуля.".into());
    }
    let mut sent = question.clone();
    if !extra.is_empty() {
        let n = link.tokens(&extra).await?;
        if need + n <= budget {
            need += n;
            sent = format!("{extra}\n{question}");
        } else {
            progress(Progress::Tool("Образцы и описание обработки не поместились, отвечаю без них".into()));
        }
    }
    if let Some(root) = project {
        let (names, facts) = related(root, &question, 5000).await;
        if !facts.is_empty() {
            let extra = format!("Сведения из конфигурации пользователя, имена бери отсюда:\n{facts}\n\n");
            let n = link.tokens(&extra).await?;
            if need + n <= budget {
                need += n;
                sent = extra + &sent;
                // Общие сведения о конфигурации есть всегда, а сказать стоит только о найденных объектах.
                if !names.is_empty() {
                    progress(Progress::Tool(format!("Из выгрузки: {names}")));
                }
            }
        }
    }
    let loops = lint::queries_in_loops(&question);
    if !loops.is_empty() {
        // Номера строк в вопросе сдвинуты тегом вложения, поэтому показываем сами строки.
        let all: Vec<&str> = question.lines().collect();
        let list: Vec<&str> = loops.iter().take(5).map(|n| all[n - 1].trim()).collect();
        let hint = format!(
            "\n\nПроверка кода точно установила: запрос выполняется внутри цикла, строка «{}». Назови это первой и главной ошибкой. \
             Сначала объясни её одним предложением, затем дай исправление по этому шаблону, подставив имена из кода:\n\
             Массив = Товары.ВыгрузитьКолонку(\"Номенклатура\");\n\
             Запрос = Новый Запрос;\n\
             Запрос.Текст =\n\
             \"ВЫБРАТЬ\n\
             |\tЦ.Номенклатура КАК Номенклатура,\n\
             |\tЦ.Цена КАК Цена\n\
             |ИЗ\n\
             |\tРегистрСведений.Цены.СрезПоследних(, Номенклатура В (&Массив)) КАК Ц\";\n\
             Запрос.УстановитьПараметр(\"Массив\", Массив);\n\
             Таблица = Запрос.Выполнить().Выгрузить();\n\
             Для Каждого Стр Из Товары Цикл\n\
             \tНайденная = Таблица.Найти(Стр.Номенклатура, \"Номенклатура\");\n\
             \tЕсли Найденная <> Неопределено Тогда\n\
             \t\tСтр.Цена = Найденная.Цена;\n\
             \tКонецЕсли;\n\
             КонецЦикла;",
            list.join("», «")
        );
        let n = link.tokens(&hint).await?;
        if need + n <= budget {
            need += n;
            sent.push_str(&hint);
            progress(Progress::Tool("Проверка кода: запрос выполняется в цикле".into()));
        }
    }
    budget -= need;
    // Из прошлого разговора берём столько последних пар, сколько помещается.
    let mut from = history.len();
    while from >= 2 {
        let n = link.tokens(&history[from - 2].text).await? + link.tokens(&history[from - 1].text).await? + 20;
        if n > budget {
            break;
        }
        budget -= n;
        from -= 2;
    }
    if from > 0 {
        progress(Progress::Tool("Начало разговора не поместилось и модели не видно".into()));
    }
    let mut messages = vec![json!({"role": "system", "content": system})];
    messages.extend(history[from..].iter().map(|t| json!({"role": t.role, "content": t.text})));
    messages.push(json!({"role": "user", "content": sent}));
    progress(Progress::Status("Читаю вопрос".into()));
    let body = json!({"messages": messages, "stream": true, "temperature": 0.2, "top_p": 0.9, "repeat_penalty": 1.05,
        "max_tokens": link.answer(), "cache_prompt": true});
    let (mut answer, mut finish) = (String::new(), String::new());
    link.stream("/v1/chat/completions", &body, |v| {
        let c = &v["choices"][0];
        if let Some(t) = c["delta"]["content"].as_str().filter(|t| !t.is_empty()) {
            answer.push_str(t);
            progress(Progress::Text(t.to_owned()));
        }
        if let Some(f) = c["finish_reason"].as_str() {
            finish = f.to_owned();
        }
        true
    })
    .await?;
    match finish.as_str() {
        "stop" => {}
        "length" => return Err("Ответ не поместился в лимит. Разбейте задачу на части.".into()),
        _ => return Err("Ответ прервался: движок закрыл соединение.".into()),
    }
    history.push(Turn { role: "user", text: question });
    history.push(Turn { role: "assistant", text: answer });
    Ok(history)
}

async fn related(root: &Path, text: &str, limit: usize) -> (String, String) {
    let (root, text) = (root.to_owned(), text.to_owned());
    tokio::task::spawn_blocking(move || project::related(&root, &text, limit)).await.unwrap_or_default()
}

/// Начало окна сдвигается шагами: пока оно на месте, движок берёт
/// уже прочитанный код из кэша и отвечает быстрее.
fn window(prefix: &str) -> &str {
    const KEEP: usize = 40;
    const STEP: usize = 32;
    let n = prefix.matches('\n').count();
    let skip = n.saturating_sub(KEEP) / STEP * STEP;
    let mut s = last_lines(prefix, n - skip);
    while s.chars().count() > 5000 {
        match s.split_once('\n') {
            Some((_, rest)) => s = rest,
            None => {
                let from = s.char_indices().rev().nth(4999).map_or(0, |(i, _)| i);
                return &s[from..];
            }
        }
    }
    s
}

fn is_close(line: &str) -> bool {
    let l = line.trim().to_lowercase();
    l.starts_with("конецпроцедуры") || l.starts_with("конецфункции") || l.starts_with("endprocedure") || l.starts_with("endfunction")
}
fn is_open(line: &str) -> bool {
    let l = line.trim().to_lowercase();
    ["процедура ", "функция ", "procedure ", "function ", "&на", "&at"].iter().any(|k| l.starts_with(k))
}

/// Каретка стоит внутри процедуры, у которой уже есть конец.
fn inside_method(suffix: &str) -> bool {
    suffix.lines().find(|l| is_close(l) || is_open(l)).is_some_and(is_close)
}

/// Привести ответ модели к вставке. Второе значение: дальше генерировать незачем.
/// `done`: модель закончила сама, последняя строка полная.
fn shape(raw: &str, done: bool, suffix: &str) -> (String, bool) {
    let inside = inside_method(suffix);
    let mut lines: Vec<&str> = raw.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    if !done {
        lines.pop();
    }
    let mut out: Vec<&str> = vec![];
    let mut stop = false;
    for (i, l) in lines.into_iter().enumerate() {
        let t = l.trim();
        let looped = out.len() >= 2 && t.len() > 8 && out[out.len() - 2..].iter().all(|p| p.trim() == t);
        if is_close(l) && !inside {
            out.push(l);
            stop = true;
        } else if is_close(l) || looped || i > 0 && inside && is_open(l) {
            stop = true;
        }
        if stop {
            break;
        }
        out.push(l);
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    // Модель иногда повторяет строку, которая уже стоит после каретки.
    let next = suffix.lines().map(str::trim).find(|l| !l.is_empty());
    if (done || stop) && out.len() > 1 && out.last().map(|l| l.trim()) == next {
        out.pop();
    }
    (out.join("\n").trim_end().to_owned(), stop)
}

/// Дополнение. `partial` получает растущий текст из целых строк.
pub async fn complete(link: Link, project: Option<&Path>, ctx: Context, partial: impl Fn(String)) -> Result<String, String> {
    let prefix = window(&ctx.prefix);
    let suffix: String = first_lines(&ctx.suffix, 15).chars().take(1200).collect();
    let mut head = format!("<|repo_name|>1c\n<|file_sep|>CommonModules/Примеры/Ext/Module.bsl\n{PRIMER}\n");
    if !ctx.about.is_empty() {
        head.push_str(&format!("<|file_sep|>Объект.txt\n{}\n", ctx.about));
    }
    if let Some(root) = project {
        let (_, facts) = related(root, last_lines(prefix, 25), 1500).await;
        if !facts.is_empty() {
            head.push_str(&format!("<|file_sep|>Метаданные.txt\n{facts}\n"));
        }
    }
    let prompt = format!("{head}<|file_sep|>Module.bsl\n<|fim_prefix|>{prefix}<|fim_suffix|>{suffix}<|fim_middle|>");
    let body = json!({"prompt": prompt, "n_predict": 256, "temperature": 0, "stream": true, "cache_prompt": true,
        "stop": ["<|file_sep|>", "<|repo_name|>", "<|fim_pad|>", "<|fim_prefix|>", "<|endoftext|>"]});
    let (mut raw, mut natural, mut shown) = (String::new(), false, 0);
    link.stream("/completion", &body, |v| {
        raw.push_str(v["content"].as_str().unwrap_or(""));
        if v["stop"].as_bool() == Some(true) {
            natural = v["stop_type"].as_str() != Some("limit");
            return false;
        }
        let (text, stop) = shape(&raw, false, &suffix);
        if text.len() > shown && !text.trim().is_empty() {
            shown = text.len();
            partial(text);
        }
        !stop
    })
    .await?;
    let one_line = !raw.contains('\n');
    let text = shape(&raw, natural || one_line, &suffix).0;
    Ok(match project {
        Some(root) => project::settle(root, prefix, &text, &suffix),
        None => text,
    })
}

/// Дополнение моделью чата: у чужого сервера нет вставки в середину кода.
pub async fn complete_by_chat(link: Link, version: Option<&str>, ctx: Context) -> Result<String, String> {
    let (system, prompt) = crate::ai::completion(version, &ctx);
    let said = once(link, crate::make::Query { system, prompt, schema: None, one_block: false }, |_| ()).await?;
    Ok(crate::ai::strip_fence(&said).to_owned())
}

/// Прочитать образец заранее, чтобы первое дополнение не ждало.
pub async fn warm(link: Link) -> Result<(), String> {
    let prompt = format!("<|repo_name|>1c\n<|file_sep|>CommonModules/Примеры/Ext/Module.bsl\n{PRIMER}\n");
    link.stream("/completion", &json!({"prompt": prompt, "n_predict": 0, "stream": true, "cache_prompt": true}), |_| true).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    const END: &str = "\n\nКонецПроцедуры\n";

    #[test]
    fn notices_repeats() {
        assert!(looped("А = 1;\nВыполнить(А);\nБ();\nВыполнить(А);\nБ();\nВыполнить(А);\nБ();"));
        assert!(!looped("А = Метод(1);\nБ = Метод(2);\nВ = Метод(3);\nКонецЕсли;\nКонецЕсли;\nКонецЕсли;"));
        assert!(closed("```bsl\nА\n```") && !closed("```bsl\nА"));
    }
    #[test]
    fn stops_at_method_end() {
        assert_eq!(shape("А = 1;\nКонецПроцедуры\n\nПроц", false, END), ("А = 1;".into(), true));
        // Конца процедуры после каретки нет: он нужен в подсказке.
        assert_eq!(shape("\tА = 1;\nКонецПроцедуры\n\nПроцедура Б", false, ""), ("\tА = 1;\nКонецПроцедуры".into(), true));
        assert_eq!(shape("А;\nКонецПроцедуры\nБ", false, "\nПроцедура Другая()\nКонецПроцедуры").0, "А;\nКонецПроцедуры");
    }
    #[test]
    fn drops_partial_repeated_and_looped_lines() {
        assert_eq!(shape("А = 1;\nБ = ", false, END), ("А = 1;".into(), false));
        assert_eq!(shape("А = 1;\nБ = 2;", true, END).0, "А = 1;\nБ = 2;");
        assert_eq!(shape("Б.Записать();\nБ.Записать();\nБ.Записать();\nБ.Записать();\n", false, END), ("Б.Записать();\nБ.Записать();".into(), true));
        assert_eq!(shape("А = 1;\n\tКонецЕсли;", true, "\n\tКонецЕсли;\nКонецПроцедуры").0, "А = 1;");
    }
    #[test]
    fn window_start_is_stable() {
        let text = |n: usize| (0..n).map(|i| format!("с{i}\n")).collect::<String>();
        assert!(window(&text(30)).starts_with("с0\n"));
        assert!(window(&text(80)).starts_with("с32\n"));
        assert!(window(&text(100)).starts_with("с32\n"));
        assert!(window(&"я".repeat(9000)).chars().count() == 5000);
    }

    /// Проверка на настоящей модели: AI1C_HOME=папка с engine и models, запуск с --ignored --nocapture.
    #[tokio::test]
    #[ignore]
    async fn real_completion() {
        let e = crate::engine::Engine::new();
        let cfg = crate::config::Config::default();
        let link = e.link(Role::Fim, &cfg.local_completion, true, |s| println!("{s}")).await.unwrap();
        let t = std::time::Instant::now();
        warm(link.clone()).await.unwrap();
        println!("образец {:.1?}", t.elapsed());
        let fact = "// Возвращает остаток товара на складе из регистра накопления ТоварыНаСкладах\nФункция ОстатокТовара(Номенклатура, Склад) Экспорт\n\n";
        for (p, s) in [
            (format!("{fact}\tЗапрос = Новый Запрос;\n\tЗапрос.Текст =\n\t"), "\n\nКонецФункции\n"),
            (fact.to_owned(), ""),
            ("Процедура ЗаполнитьТаблицу(ТаблицаТоваров)\n\n\tДля Каждого Стр".into(), END),
            ("&НаКлиенте\nПроцедура ТоварыКоличествоПриИзменении(Элемент)\n\n\tСтр = Элементы.Товары.ТекущиеДанные;\n\tСтр.Сумма = ".into(), END),
            ("// Возвращает массив ссылок контрагентов с пустым ИНН\n".into(), ""),
        ] {
            let t = std::time::Instant::now();
            let first = Mutex::new(None);
            let ctx = Context { prefix: p.clone(), suffix: s.into(), about: String::new() };
            let r = complete(link.clone(), None, ctx, |_| { first.lock().unwrap().get_or_insert(t.elapsed()); }).await.unwrap();
            println!("--- {:.1?}, первая строка {:.1?}\n{p}⟦{r}⟧", t.elapsed(), first.lock().unwrap());
        }
    }

    #[tokio::test]
    #[ignore]
    async fn real_chat() {
        let e = crate::engine::Engine::new();
        let cfg = crate::config::Config::default();
        let t = std::time::Instant::now();
        let link = e.link(Role::Chat, &cfg.local_chat, true, |s| println!("{s}")).await.unwrap();
        println!("загрузка {:.1?}", t.elapsed());
        let bad = "<выделенный_код>\nДля Каждого Стр Из Товары Цикл\n\tЗапрос = Новый Запрос;\n\tЗапрос.Текст = \"ВЫБРАТЬ Цена ИЗ РегистрСведений.Цены.СрезПоследних КАК Ц ГДЕ Номенклатура = &Н\";\n\tЗапрос.УстановитьПараметр(\"Н\", Стр.Номенклатура);\n\tВыборка = Запрос.Выполнить().Выбрать();\n\tСтр.Цена = Выборка.Цена;\nКонецЦикла;\n</выделенный_код>\n\nНайди ошибки и дай исправление.";
        for q in [bad, "Напиши функцию: по складу и дате вернуть таблицу значений с остатками номенклатуры из регистра накопления ТоварыНаСкладах."].into_iter().take(std::env::var("AI1C_Q").map_or(9, |q| q.parse().unwrap())) {
            let t = std::time::Instant::now();
            let first = Mutex::new(None);
            let h = chat(link.clone(), Some("8.3.16".into()), "", None, vec![], q.into(), String::new(), |p| {
                if matches!(p, Progress::Text(_)) { first.lock().unwrap().get_or_insert(t.elapsed()); }
            })
            .await
            .unwrap();
            println!("--- {:.1?}, первое слово {:.1?}, знаков {}\n{}", t.elapsed(), first.lock().unwrap(), h[1].text.chars().count(), h[1].text);
        }
    }
}
