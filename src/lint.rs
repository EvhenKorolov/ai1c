//! Простые проверки кода без ИИ. Небольшая модель такие ошибки часто не замечает,
//! поэтому получает их готовым списком.

/// Строка без текста в кавычках и комментария. Второе значение: строковая константа не закрыта.
fn code_only(line: &str, mut in_string: bool) -> (String, bool) {
    let mut out = String::new();
    let t = line.trim_start();
    let mut chars = if in_string { t.strip_prefix('|').unwrap_or(t) } else { t }.chars().peekable();
    if in_string && t.starts_with("//") {
        return (out, true);
    }
    while let Some(c) = chars.next() {
        match c {
            '"' => in_string = !in_string,
            '/' if !in_string && chars.peek() == Some(&'/') => break,
            _ if !in_string => out.extend(c.to_lowercase()),
            _ => {}
        }
    }
    (out, in_string)
}

/// Номера строк (с единицы), где запрос выполняется внутри цикла.
pub fn queries_in_loops(code: &str) -> Vec<usize> {
    let word = regex::Regex::new(r"[\p{L}_][\p{L}\p{N}_]*").unwrap();
    let run = regex::Regex::new(r"запрос[\p{L}\p{N}_]*\s*\.\s*(выполнить|выполнитьпакет)\s*\(").unwrap();
    let (mut depth, mut in_string, mut hits) = (0usize, false, vec![]);
    for (i, line) in code.lines().enumerate() {
        let (c, open) = code_only(line, in_string);
        in_string = open;
        // Заголовок цикла выполняется один раз, поэтому запрос до слова «Цикл» не считаем.
        let mut events: Vec<(usize, i8)> = word
            .find_iter(&c)
            .filter_map(|m| match m.as_str() {
                "цикл" => Some((m.start(), 1)),
                "конеццикла" => Some((m.start(), -1)),
                _ => None,
            })
            .chain(run.find_iter(&c).map(|m| (m.start(), 0)))
            .collect();
        events.sort();
        for (_, e) in events {
            match e {
                1 => depth += 1,
                -1 => depth = depth.saturating_sub(1),
                _ if depth > 0 => hits.push(i + 1),
                _ => {}
            }
        }
    }
    hits
}

/// Номера строк, где начинается запрос с непарными скобками.
pub fn unbalanced_queries(code: &str) -> Vec<usize> {
    let mut hits = vec![];
    // Скобки внутри строковых значений самого запроса не считаем.
    let (mut text, mut start, mut in_string, mut inner) = (String::new(), 0, false, false);
    for (i, line) in code.lines().enumerate() {
        let t = line.trim_start();
        let body = if in_string { t.strip_prefix('|').unwrap_or(t) } else { line };
        if in_string && t.starts_with("//") {
            continue;
        }
        let mut chars = body.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '"' if in_string && chars.peek() == Some(&'"') => {
                    chars.next();
                    inner = !inner;
                }
                '"' if in_string => {
                    in_string = false;
                    let q = text.trim_start().to_lowercase();
                    // Запрос, который склеивают из частей, проверять нельзя: скобка может закрываться дальше.
                    let joined = chars.clone().collect::<String>().trim_start().starts_with('+');
                    if (q.starts_with("выбрать") || q.starts_with("select")) && !joined && !balanced(&text) {
                        hits.push(start);
                    }
                }
                '"' => {
                    in_string = true;
                    inner = false;
                    text.clear();
                    start = i + 1;
                }
                '/' if chars.peek() == Some(&'/') => break,
                _ if in_string && !inner => text.push(c),
                _ => {}
            }
        }
        text.push('\n');
    }
    hits
}

fn balanced(q: &str) -> bool {
    let mut depth = 0i32;
    for c in q.chars() {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        if depth < 0 {
            return false;
        }
    }
    depth == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_unbalanced_query() {
        assert_eq!(unbalanced_queries("З.Текст =\n\"ВЫБРАТЬ А\n|ИЗ Р.Остатки(, Склад = &С)) КАК О\";\nБ = \"(\";"), [2]);
        assert!(unbalanced_queries("З.Текст = \"ВЫБРАТЬ А ИЗ Р.Остатки(, С = \"\"(\"\") КАК О\";").is_empty());
        assert!(unbalanced_queries("Т = \"ВЫБРАТЬ А ГДЕ (\" + У + \")\";\nТ = \"ВЫБРАТЬ СУММА(А)\";").is_empty());
    }
    #[test]
    fn finds_query_in_loop() {
        assert_eq!(queries_in_loops("Для Каждого С Из Т Цикл\n\tЗапрос.Текст = \"ВЫБРАТЬ\n\t|1 // КонецЦикла\";\n\tВ = Запрос.Выполнить().Выбрать();\nКонецЦикла;"), [4]);
        assert!(queries_in_loops("В = Запрос.Выполнить().Выбрать();\nПока В.Следующий() Цикл\n\t// Запрос.Выполнить()\n\tБлокировка = 1;\nКонецЦикла;\nР = Запрос.Выполнить();").is_empty());
        assert!(queries_in_loops("Для Каждого С Из Запрос.Выполнить().Выгрузить() Цикл\nКонецЦикла;").is_empty());
    }
}
