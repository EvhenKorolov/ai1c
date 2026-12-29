//! После ответа модели: проверить каждый блок кода и вернуть модели найденные ошибки.
use crate::ai::Progress;
use crate::bsl::{Checker, Problem};
use crate::markup::{self, Part};

/// Попыток на один блок и на весь ответ: на слабом компьютере каждая занимает до минуты.
const PER_BLOCK: usize = 2;
const TOTAL: usize = 3;

pub fn is_bsl(lang: &str, code: &str) -> bool {
    let first = code.trim_start_matches(|c: char| c.is_whitespace() || c == '|' || c == '"').to_lowercase();
    // Отдельный текст запроса это не код модуля.
    matches!(lang.to_lowercase().as_str(), "bsl" | "1c" | "1с" | "") && !code.trim().is_empty() && !["выбрать", "select"].iter().any(|k| first.starts_with(k))
}

fn list(p: &[Problem]) -> String {
    p.iter().take(5).map(|p| format!("строка {}: {}", p.line, p.text)).collect::<Vec<_>>().join("; ")
}

fn prompt(code: &str, p: &[Problem]) -> String {
    let lines: Vec<&str> = code.lines().collect();
    let found: String = p
        .iter()
        .filter(|p| p.fix)
        .take(8)
        .map(|p| format!("- строка {}, «{}»: {}\n", p.line, lines.get(p.line - 1).map_or("", |l| l.trim()), p.text))
        .collect();
    format!(
        "Проверка BSL Language Server нашла ошибки в коде:\n{found}\nКод:\n```bsl\n{code}\n```\n\n\
         Исправь эти ошибки и не меняй остальное. Ответь только одним блоком ```bsl с полным исправленным кодом, без пояснений."
    )
}

fn errors(p: &[Problem]) -> usize {
    p.iter().filter(|p| p.fix).count()
}

/// Имена процедур и функций: исправление не должно их терять.
fn methods(code: &str) -> Vec<String> {
    let re = regex::Regex::new(r"(?im)^\s*(?:асинх\s+)?(?:процедура|функция)\s+([\p{L}\p{N}_]+)").unwrap();
    re.captures_iter(code).map(|c| c[1].to_lowercase()).collect()
}

/// Модель иногда «чинит» ошибку тем, что выбрасывает код.
fn complete(old: &str, new: &str) -> bool {
    let n = |s: &str| s.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with("//")).count();
    methods(old) == methods(new) && n(new) * 3 >= n(old) * 2
}

/// Возвращает замены «было, стало».
pub async fn run<F>(checker: &Checker, answer: &str, progress: impl Fn(Progress), mut ask: impl FnMut(String) -> F) -> Vec<(String, String)>
where
    F: Future<Output = Result<String, String>>,
{
    let blocks: Vec<String> = markup::split(answer)
        .into_iter()
        .filter_map(|p| match p {
            Part::Code { lang, code } if is_bsl(&lang, &code) => Some(code),
            _ => None,
        })
        .collect();
    let (mut changes, mut left, mut fixed, mut asked) = (vec![], vec![], 0, 0);
    let many = blocks.len() > 1;
    for (i, old) in blocks.iter().enumerate() {
        progress(Progress::Status("Проверяю код".into()));
        let (mut code, mut found) = match checker.check(old).await {
            Ok(r) => r,
            Err(e) => {
                progress(Progress::Check(false, format!("Код не проверен: {e}")));
                return changes;
            }
        };
        let at_first = errors(&found);
        let mut tries = 0;
        while errors(&found) > 0 && tries < PER_BLOCK && asked < TOTAL {
            tries += 1;
            asked += 1;
            progress(Progress::Status(format!("Исправляю код, ошибок: {}", errors(&found))));
            let Ok(reply) = ask(prompt(&code, &found)).await else { break };
            let new = markup::split(&reply).into_iter().find_map(|p| match p {
                Part::Code { lang, code } if is_bsl(&lang, &code) => Some(code),
                _ => None,
            });
            let Some(new) = new.filter(|n| complete(&code, n)) else { continue };
            // Берём правку, только если ошибок стало меньше.
            if let Ok((c, f)) = checker.check(&new).await
                && errors(&f) < errors(&found)
            {
                (code, found) = (c, f);
            }
        }
        fixed += at_first - errors(&found);
        if code != *old {
            progress(Progress::Replace(old.clone(), code.clone()));
            changes.push((old.clone(), code));
        }
        if !found.is_empty() {
            left.push(if many { format!("блок {}, {}", i + 1, list(&found)) } else { list(&found) });
        }
    }
    if !blocks.is_empty() {
        let done = if fixed > 0 { format!("Исправлено ошибок: {fixed}. ") } else { String::new() };
        progress(if left.is_empty() {
            Progress::Check(true, format!("{done}Проверка кода пройдена"))
        } else {
            Progress::Check(false, format!("{done}Проверьте вручную: {}", left.join("; ")))
        });
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chooses_module_code() {
        assert!(is_bsl("bsl", "А = 1;"));
        assert!(!is_bsl("bsl", "\"ВЫБРАТЬ\n|1"));
        assert!(!is_bsl("xml", "<a/>") && !is_bsl("", " "));
    }
    #[test]
    fn rejects_truncated_fix() {
        let old = "Функция А()\n\tБ = 1;\n\tВ = 2;\n\tВозврат Б;\nКонецФункции";
        assert!(complete(old, &old.replace("1", "3")));
        assert!(!complete(old, "Функция А()\nКонецФункции"));
        assert!(!complete(old, &old.replace("А()", "Б()")));
    }
    #[test]
    fn prompt_quotes_lines() {
        let p = [Problem { line: 2, text: "ошибка".into(), fix: true }, Problem { line: 1, text: "совет".into(), fix: false }];
        let t = prompt("А;\n\tБ;", &p);
        assert!(t.contains("строка 2, «Б;»: ошибка") && !t.contains("совет"));
    }
    /// Настоящие сервер и модель.
    #[tokio::test]
    #[ignore]
    async fn real_model_repair() {
        use crate::engine::{Engine, Role};
        let (c, e, cfg) = (Checker::default(), Engine::new(), crate::config::Config::default());
        let link = e.link(Role::Chat, &cfg.local_chat, true, |_| ()).await.unwrap();
        c.warm().await;
        let answer = "```bsl\nФункция ОстатокТовара(Номенклатура, Склад)\n\n\tЕсли Не ЗначениеЗаполнено(Склад) {\n\t\tВозврат 0;\n\t}\n\n\tЗапрос = Новый Запрос;\n\tЗапрос.Текст =\n\t\"ВЫБРАТЬ\n\t|\tОстатки.КоличествоОстаток КАК Количество\n\t|ИЗ\n\t|\tРегистрНакопления.ТоварыНаСкладах.Остатки(, Склад = &Склад И Номенклатура = &Номенклатура)) КАК Остатки\";\n\tЗапрос.УстановитьПараметр(\"Склад\", Склад);\n\tЗапрос.УстановитьПараметр(\"Номенклатура\", Номенклатура)\n\tВыборка = Запрос.Выполнить().Выбрать();\n\tЕсли Выборка.Следующий() Тогда\n\t\tВозврат Выборка.Количество;\n\tКонецЕсли;\n\tВозврат 0;\n\nКонецФункции\n```";
        let t = std::time::Instant::now();
        let good = std::sync::Mutex::new(None);
        let say = |p| match p {
            Progress::Check(ok, s) => {
                println!("{:.1?} {ok} {s}", t.elapsed());
                *good.lock().unwrap() = Some(ok);
            }
            Progress::Status(s) => println!("{:.1?} {s}", t.elapsed()),
            _ => {}
        };
        let r = run(&c, answer, say, |q| {
            let link = link.clone();
            async move { crate::local::chat(link, None, "", None, vec![], q, String::new(), |_| ()).await.map(|h| h[1].text.clone()) }
        })
        .await;
        for (_, new) in &r {
            println!("{new}");
        }
        assert_eq!(*good.lock().unwrap(), Some(true));
    }

    /// Настоящий сервер, вместо модели готовый ответ.
    #[tokio::test]
    #[ignore]
    async fn real_repair() {
        let c = Checker::default();
        let log = std::sync::Mutex::new(vec![]);
        let answer = "Вот:\n```bsl\nЕсли А = 1 {\n\tБ = 2;\nКонецЕсли;\n```\nГотово.";
        let r = run(&c, answer, |p| if let Progress::Check(ok, t) = p { log.lock().unwrap().push((ok, t)) }, |_| async {
            Ok("```bsl\nЕсли А = 1 Тогда\n\tБ = 2\nКонецЕсли;\n```".to_owned())
        })
        .await;
        println!("{r:?}\n{:?}", log.lock().unwrap());
        assert_eq!(r[0].1, "Если А = 1 Тогда\n\tБ = 2;\nКонецЕсли;");
        assert!(log.lock().unwrap()[0].0);
        // Модель не справилась: код прежний, о проблеме сказано.
        let r = run(&c, answer, |p| if let Progress::Check(ok, t) = p { log.lock().unwrap().push((ok, t)) }, |_| async { Err("нет".to_owned()) }).await;
        assert!(r.is_empty() && !log.lock().unwrap()[1].0);
    }
}
