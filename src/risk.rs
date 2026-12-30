//! Опасные места в коде: чужой код через Выполнить, пароли в тексте, транзакции без отмены, спрятанные ошибки.
use crate::types::{K, Scope};

/// Строка с нуля, важность, пояснение.
pub type Risk = (usize, u8, String);

fn is(t: &str, names: &[&str]) -> bool {
    names.contains(&t)
}

pub fn find(s: &Scope) -> Vec<Risk> {
    let (t, mut out) = (&s.toks, vec![]);
    let low = |i: usize| t.get(i).map_or("", |x| x.low.as_str());
    let before = |i: usize| i.checked_sub(1).map_or("", low);
    // Конец аргументов вызова: закрывающая скобка или точка с запятой.
    let end = |from: usize| {
        let mut depth = 0;
        (from..t.len()).find(|&i| match low(i) {
            "(" => { depth += 1; false }
            ")" => { depth -= 1; depth == 0 }
            ";" => true,
            _ => false,
        }).unwrap_or(t.len())
    };
    let fixed = |a: usize, b: usize| t[a.min(t.len())..b.min(t.len())].iter().all(|x| x.k == K::Text || x.k == K::Sign);
    let around = |i: usize, names: &[&str]| {
        let (a, b) = s.method_of(i).map_or((0, t.len()), |m| (m.from, m.to.min(t.len())));
        t[a.min(b)..b].iter().any(|x| x.k == K::Word && is(&x.low, names))
    };
    for (i, x) in t.iter().enumerate().filter(|(_, x)| x.k == K::Word) {
        let (w, prev) = (x.low.as_str(), before(i));
        if prev == "." || is(prev, &["процедура", "функция", "procedure", "function", "новый", "new"]) {
            continue;
        }
        let call = low(i + 1) == "(";
        if is(w, &["выполнить", "execute"]) && !is(low(i + 1), &["=", ".", ",", ")", ";"]) || is(w, &["вычислить", "eval"]) && call {
            if !fixed(i + 1, end(i + 1)) && !around(i, &["установитьбезопасныйрежим", "setsafemode"]) {
                out.push((x.line, 1, format!("{} исполняет текст из переменной без безопасного режима: в него может попасть чужой код", if is(w, &["выполнить", "execute"]) { "Выполнить" } else { "Вычислить" })));
            }
        } else if call && is(w, &["запуститьприложение", "командасистемы", "начатьзапускприложения", "runapp", "system", "beginrunningapplication"]) {
            // Проверяем только саму команду, остальные аргументы её не меняют.
            let stop = s.args(i + 1).get(usize::from(w.starts_with("начать") || w.starts_with("begin"))).copied();
            if stop.is_some_and(|(a, b)| !fixed(a, b) && t[a..b.min(t.len())].iter().any(|x| x.low == "+")) {
                out.push((x.line, 2, "Команда операционной системы собирается из частей: проверьте, откуда берутся значения".into()));
            }
        } else if ["пароль", "password", "токен", "token", "секрет", "secret", "apikey"].iter().any(|n| w.contains(n)) && low(i + 1) == "=" && t.get(i + 2).is_some_and(|v| v.k == K::Text) && matches!(low(i + 3), ";" | "" | "тогда" | "then") {
            let v = s.text[t[i + 2].at..t[i + 2].end].trim_matches('"');
            let l = v.to_lowercase();
            let name = ["пароль", "password", "токен", "token", "секрет", "secret"].iter().any(|n| l.contains(n));
            if v.chars().count() >= 4 && !name && !v.contains(char::is_whitespace) && v.chars().any(|c| c.is_ascii_alphanumeric()) {
                out.push((x.line, 1, "Пароль или ключ записан прямо в коде: его увидит каждый, у кого есть конфигурация".into()));
            }
        } else if call && is(w, &["начатьтранзакцию", "begintransaction"]) {
            if !around(i, &["отменитьтранзакцию", "rollbacktransaction"]) {
                out.push((x.line, 1, "Транзакция без ОтменитьТранзакцию в этом же методе: после ошибки она останется открытой".into()));
            }
        } else if is(w, &["исключение", "except"]) && is(low(i + 1), &["конецпопытки", "endtry"]) {
            // Комментарий внутри значит, что пусто здесь намеренно.
            let (a, b) = (x.end, t[i + 1].at);
            if !s.text[a..b].contains("//") {
                out.push((x.line, 2, "Ошибка молча пропадает: в блоке Исключение ничего нет".into()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lines(code: &str) -> Vec<usize> {
        let help = crate::help::Help::default();
        find(&Scope::new(code, &help, None, "")).into_iter().map(|r| r.0 + 1).collect()
    }

    #[test]
    fn finds_foreign_code() {
        assert_eq!(lines("Процедура А(Т)\n\tВыполнить(Т);\n\tВыполнить Т;\n\tБ = Вычислить(\"1 + \" + Т);\nКонецПроцедуры"), [2, 3, 4]);
        assert!(lines("Процедура А(Т)\n\tРезультат = Запрос.Выполнить();\n\tВыполнить(\"А = 1\");\nКонецПроцедуры").is_empty());
        assert!(lines("Процедура А(Т)\n\tУстановитьБезопасныйРежим(Истина);\n\tВыполнить(Т);\nКонецПроцедуры").is_empty());
        assert_eq!(lines("КомандаСистемы(\"del \" + Файл);\nКомандаСистемы(\"dir\");\nКомандаСистемы(\"dir\", А + Б);"), [1]);
    }
    #[test]
    fn finds_secrets_without_showing_them() {
        assert_eq!(lines("ПарольПользователя = \"qwerty12\";\nПароль = \"\";\nИмяПароль = \"Пароль\";\nТекстПароля = \"Введите новый код1\";"), [1]);
        let help = crate::help::Help::default();
        assert!(find(&Scope::new("Токен = \"abc12345\";", &help, None, "")).iter().all(|r| !r.2.contains("abc")));
    }
    #[test]
    fn finds_open_transactions_and_lost_errors() {
        let good = "Процедура А()\n\tНачатьТранзакцию();\n\tПопытка\n\t\tЗафиксироватьТранзакцию();\n\tИсключение\n\t\tОтменитьТранзакцию();\n\t\tВызватьИсключение;\n\tКонецПопытки;\nКонецПроцедуры";
        assert!(lines(good).is_empty());
        assert_eq!(lines("Процедура А()\n\tНачатьТранзакцию();\n\tЗафиксироватьТранзакцию();\nКонецПроцедуры\nПроцедура Б()\n\tОтменитьТранзакцию();\nКонецПроцедуры"), [2]);
        assert_eq!(lines("Попытка\n\tА = 1;\nИсключение\nКонецПопытки;"), [3]);
        assert!(lines("Попытка\n\tА = 1;\nИсключение\n\t// так и надо\nКонецПопытки;").is_empty());
    }
}
