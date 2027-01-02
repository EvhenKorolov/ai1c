//! Правка кода по просьбе: модель присылает точечные замены, программа применяет их,
//! проверяет результат и возвращает модели новые ошибки.
use crate::ai::Progress;
use crate::bsl::Checker;
use crate::make::Query;
use crate::{lint, patch};

const TRIES: usize = 2;

pub const RULES: &str = "Изменения давай блоками SEARCH/REPLACE в таком виде:\n\
```bsl\n<<<<<<< SEARCH\nстроки из кода, которые нужно заменить, слово в слово\n=======\nновые строки\n>>>>>>> REPLACE\n```\n\
Правила блоков:\n\
- В SEARCH копируй строки точно как в коде, с отступами. Бери столько строк, чтобы место было единственным, обычно 2-6.\n\
- Каждое место правь отдельным блоком. Не присылай неизменённые процедуры.\n\
- Чтобы добавить код, повтори соседнюю строку в SEARCH и в REPLACE и допиши рядом новые.\n\
- Комментарии вида «изменено» и даты не добавляй: их ставит программа.";

/// Образец показываем, только когда он нужен: небольшая модель переносит его в код целиком.
const BATCH: &str = "Запрос в цикле замени одним запросом до цикла. Образец, имена таблиц и полей возьми из кода:\n\
    Запрос = Новый Запрос;\nЗапрос.Текст =\n\"ВЫБРАТЬ\n|\tЦены.Номенклатура КАК Номенклатура,\n|\tЦены.Цена КАК Цена\n|ИЗ\n|\tРегистрСведений.ЦеныНоменклатуры.СрезПоследних(, Номенклатура В (&Массив)) КАК Цены\";\n\
    Запрос.УстановитьПараметр(\"Массив\", Товары.ВыгрузитьКолонку(\"Номенклатура\"));\nТаблица = Запрос.Выполнить().Выгрузить();\n\
    Для Каждого Строка Из Товары Цикл\n\tНайденная = Таблица.Найти(Строка.Номенклатура, \"Номенклатура\");\n\tЕсли Найденная <> Неопределено Тогда\n\t\tСтрока.Цена = Найденная.Цена;\n\tКонецЕсли;\nКонецЦикла;\n";

fn system(batch: bool) -> String {
    let batch = if batch { BATCH } else { "" };
    format!(
        "Ты правишь код модуля 1С:Предприятие 8.3 по просьбе разработчика. Меняй только то, о чём просят, остальное не трогай.\n\
         Код пиши на встроенном языке 1С с русскими ключевыми словами, отступ табуляцией. Не равно: <>. Записи [1, 2] в языке нет: массив создают через Новый Массив и метод Добавить. Каждая строка текста запроса начинается с |.\n\
         {batch}Пиши код целиком: без многоточий, заглушек и слов «ваш код здесь». Каждую переменную сначала задай, потом используй.\n\
         Имена объектов и реквизитов не выдумывай.\n{RULES}\n\
         После блоков одним-двумя предложениями скажи, что изменено."
    )
}

pub struct Task<'a> {
    pub text: &'a str,
    pub request: &'a str,
    /// Сведения о конфигурации и образцы стиля.
    pub background: &'a str,
    /// Сколько знаков кода помещается в вопрос.
    pub limit: usize,
    /// Выгрузка конфигурации: по ней чинятся запросы.
    pub root: Option<&'a std::path::Path>,
}

/// Пояснение модели без блоков кода.
fn words(answer: &str) -> String {
    let mut out = vec![];
    let (mut code, mut block) = (false, false);
    for l in answer.lines() {
        let t = l.trim();
        if t.starts_with("```") {
            code = !code;
        } else if t.starts_with("<<<<<") {
            block = true;
        } else if t.starts_with(">>>>>") {
            block = false;
        } else if !code && !block {
            out.push(l);
        }
    }
    out.join("\n").trim().to_owned()
}

fn short(line: &str) -> String {
    if line.chars().count() > 70 { line.chars().take(66).collect::<String>().trim_end().to_owned() + "…" } else { line.to_owned() }
}

/// Возвращает новый текст и пояснение.
pub async fn run<F>(task: Task<'_>, checker: Option<&Checker>, progress: impl Fn(Progress), ask: impl Fn(Query) -> F) -> Result<(String, String), String>
where
    F: Future<Output = Result<String, String>>,
{
    let shown = patch::focus(task.text, task.request, task.limit);
    if shown.len() != task.text.len() {
        progress(Progress::Tool("Модуль большой: модели показаны подходящие методы и список остальных".into()));
    }
    let batch = !lint::queries_in_loops(task.text).is_empty();
    let ask = |code: &str, request: String| ask(Query { system: system(batch), prompt: format!("{}Код:\n```bsl\n{code}\n```\n\n{request}", task.background), schema: None, one_block: false });
    progress(Progress::Status("Готовлю правки".into()));
    let want = format!("Что сделать: {}", task.request);
    let mut answer = ask(&shown, want.clone()).await?;
    let mut tries = 0;
    let mut new = loop {
        match patch::from_answer(task.text, &answer) {
            Ok(t) => break t,
            Err(e) if tries < TRIES => {
                tries += 1;
                // Модель может ответить, что менять нечего.
                if patch::edits(&answer).is_empty() && !answer.contains("```") && answer.chars().count() < 600 && tries > 1 {
                    return Ok((task.text.to_owned(), words(&answer)));
                }
                progress(Progress::Status("Уточняю место правки".into()));
                answer = ask(&shown, format!("{want}\n\nТвой прошлый ответ не удалось применить: {e}.\nПрошлый ответ:\n{answer}\n\nПришли все блоки SEARCH/REPLACE заново, строки SEARCH скопируй из кода точно.")).await?;
            }
            Err(e) => return Err(format!("Модель не смогла точно указать место правки: {e}. Выделите меньший фрагмент или опишите правку подробнее.")),
        }
    };
    // Что чинится по точным правилам, на то модель времени не тратит.
    let names = |t: &str| lint::loop_names(&lint::real_names(t, task.text));
    new = crate::translate::mend(&names(&new), task.text, task.root);
    let note = words(&answer);
    if new.trim_end() == task.text.trim_end() {
        return Ok((task.text.to_owned(), if note.is_empty() { "Модель не предложила изменений.".into() } else { note }));
    }
    let Some(checker) = checker else { return Ok((new, note)) };
    progress(Progress::Status("Проверяю код".into()));
    let Ok((clean, before)) = checker.check(task.text).await else {
        progress(Progress::Check(false, "Код не проверен: сервер проверки не ответил".into()));
        return Ok((new, note));
    };
    // Чужие старые ошибки не исправляем: просили о другом.
    let fresh = |f: &[crate::bsl::Problem], text: &str| -> Vec<(String, String)> {
        let at = |t: &str, n: usize| t.lines().nth(n.saturating_sub(1)).unwrap_or("").trim().to_owned();
        let old: Vec<(String, String)> = before.iter().map(|p| (at(task.text, p.line), p.text.clone())).collect();
        let lost = if lint::lost_query(task.text).is_empty() { lint::lost_query(text) } else { vec![] };
        let mut out: Vec<(String, String)> = f.iter().filter(|p| p.fix).map(|p| (at(text, p.line), p.text.clone())).chain(lost.into_iter().map(|(l, t)| (at(text, l), t))).filter(|p| !old.contains(p)).collect();
        // Об одной строке достаточно сказать один раз.
        let mut seen = std::collections::HashSet::new();
        out.retain(|p| seen.insert(p.clone()));
        out
    };
    let mut fixed = false;
    let mut left = vec![];
    for i in 0..=TRIES {
        let Ok((code, found)) = checker.check(&new).await else { break };
        if clean == task.text {
            // Точки с запятой ставим, только если в самом коде их ставят всегда: чужие строки не трогаем.
            new = code;
        }
        left = fresh(&found, &new);
        if left.is_empty() || i == TRIES {
            break;
        }
        progress(Progress::Status(format!("Исправляю код, ошибок: {}", left.len())));
        let list: String = left.iter().take(6).map(|(l, t)| format!("- строка «{l}»: {t}\n")).collect();
        let code = patch::focus(&new, &format!("{} {list}", task.request), task.limit);
        let Ok(a) = ask(&code, format!("В коде после правки остались ошибки:\n{list}\nИсправь только их.")).await else { break };
        let Ok(t) = patch::from_answer(&new, &a) else { continue };
        if let Ok((_, f)) = checker.check(&t).await
            && fresh(&f, &t).len() < left.len()
        {
            (new, fixed) = (names(&t), true);
        }
    }
    let done = if fixed { "Ошибки правки исправлены. " } else { "" };
    progress(if left.is_empty() {
        Progress::Check(true, format!("{done}Проверка кода пройдена"))
    } else {
        Progress::Check(false, format!("{done}Проверьте вручную: {}", left.iter().take(4).map(|(l, t)| format!("«{}»: {t}", short(l))).collect::<Vec<_>>().join("; ")))
    });
    Ok((new, note))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    #[tokio::test]
    async fn retries_wrong_place() {
        let text = "Процедура А()\n\tБ = 1;\nКонецПроцедуры";
        let replies = Mutex::new(vec!["```bsl\n<<<<<<< SEARCH\nБ = 1;\n=======\nБ = 2;\n>>>>>>> REPLACE\n```\nГотово.", "<<<<<<< SEARCH\nВ = 1;\n=======\nВ = 2;\n>>>>>>> REPLACE"]);
        let asked = Mutex::new(vec![]);
        let ask = |q: Query| {
            asked.lock().unwrap().push(q.prompt);
            let a = replies.lock().unwrap().pop().unwrap().to_owned();
            async move { Ok::<_, String>(a) }
        };
        let r = run(Task { text, request: "поменяй", background: "", limit: 1000, root: None }, None, |_| (), ask).await.unwrap();
        assert_eq!(r, (text.replace("Б = 1", "Б = 2"), "Готово.".into()));
        assert!(asked.lock().unwrap()[1].contains("«В = 1;»"));
    }
    /// Настоящие модель и проверка: AI1C_HOME, запуск с --ignored --nocapture.
    #[tokio::test]
    #[ignore]
    async fn real_edit() {
        use crate::engine::{Engine, Role};
        let text = "Процедура ЗаполнитьЦены(Товары, Дата) Экспорт\n\t\n\tДля Каждого Строка Из Товары Цикл\n\t\tЗапрос = Новый Запрос;\n\t\tЗапрос.Текст =\n\t\t\"ВЫБРАТЬ\n\t\t|\tЦены.Цена КАК Цена\n\t\t|ИЗ\n\t\t|\tРегистрСведений.ЦеныНоменклатуры.СрезПоследних(&Дата, Номенклатура = &Номенклатура) КАК Цены\";\n\t\tЗапрос.УстановитьПараметр(\"Дата\", Дата);\n\t\tЗапрос.УстановитьПараметр(\"Номенклатура\", Строка.Номенклатура);\n\t\tВыборка = Запрос.Выполнить().Выбрать();\n\t\tЕсли Выборка.Следующий() Тогда\n\t\t\tСтрока.Цена = Выборка.Цена;\n\t\tКонецЕсли;\n\t\tСтрока.Сумма = Строка.Цена * Строка.Количество;\n\tКонецЦикла;\n\t\nКонецПроцедуры\n";
        let (e, cfg, checker) = (Engine::new(), crate::config::Config::default(), Checker::default());
        let link = e.link(Role::Chat, &cfg.local_chat, true, |s| println!("{s}")).await.unwrap();
        let t = std::time::Instant::now();
        for request in ["Округли сумму до двух знаков и пропускай строки с нулевым количеством", "Убери запрос из цикла"] {
            let ask = |q: Query| {
                let link = link.clone();
                async move {
                    let r = crate::local::once(link, q, |_| ()).await;
                    println!("<<<\n{r:?}\n>>>");
                    r
                }
            };
            let say = |p| match p {
                Progress::Status(s) | Progress::Tool(s) => println!("{:.0?} {s}", t.elapsed()),
                Progress::Check(ok, s) => println!("{:.0?} {ok} {s}", t.elapsed()),
                _ => {}
            };
            match run(Task { text, request, background: "", limit: 9000, root: None }, Some(&checker), say, ask).await {
                Ok((new, note)) => println!("{:.0?}\n{new}\n--- {note}\n{:#?}", t.elapsed(), patch::diff(text, &new)),
                Err(e) => println!("ОШИБКА {e}"),
            }
        }
    }
}
