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

/// Функции, которые модели придумывают по образцу других языков, и как они называются в 1С.
const INVENTED: [(&str, &str); 16] = [
    ("Округлить", "Окр"),
    ("ОкруглитьДо", "Окр"),
    ("Длина", "СтрДлина"),
    ("ДлинаСтроки", "СтрДлина"),
    ("Подстрока", "Сред"),
    ("Заменить", "СтрЗаменить"),
    ("Разделить", "СтрРазделить"),
    ("РазделитьСтроку", "СтрРазделить"),
    ("СоединитьСтроки", "СтрСоединить"),
    ("ПреобразоватьВЧисло", "Число"),
    ("ВЧисло", "Число"),
    ("СтрВЧисло", "Число"),
    ("ВСтроку", "Строка"),
    ("ЧислоВСтроку", "Строка"),
    ("ВывестиСообщение", "Сообщить"),
    ("ПоказатьСообщение", "Сообщить"),
];

/// Заменить придуманные функции настоящими. `known`: код человека, имена из него не трогаем.
pub fn real_names(code: &str, known: &str) -> String {
    let call = regex::Regex::new(r"([\p{L}_][\p{L}\p{N}_]*)(\s*\()").unwrap();
    let known = known.to_lowercase();
    let low = code.to_lowercase();
    let mut in_string = false;
    let mut out: Vec<String> = vec![];
    for line in code.split('\n') {
        let started = in_string;
        in_string = code_only(line, in_string).1;
        // Внутри текста запроса свои функции.
        if started || line.trim_start().starts_with("//") {
            out.push(line.to_owned());
            continue;
        }
        out.push(
            call.replace_all(line, |c: &regex::Captures| {
                let m = c.get(0).unwrap();
                let before = &line[..m.start()];
                let name = c[1].to_lowercase();
                let own = ["процедура ", "функция "].iter().any(|k| low.contains(&format!("{k}{name}(")));
                let quoted = before.matches('"').count() % 2 == 1 || before.contains("//");
                match INVENTED.iter().find(|x| x.0.to_lowercase() == name) {
                    Some((_, real)) if !own && !quoted && !before.trim_end().ends_with('.') && !known.contains(&name) => format!("{real}{}", &c[2]),
                    _ => m.as_str().to_owned(),
                }
            })
            .into_owned(),
        );
    }
    out.join("\n")
}

/// Многоточие вместо кода: небольшие модели переносят его из объяснений.
pub fn leftovers(code: &str) -> Vec<(usize, String)> {
    let (mut in_string, mut out) = (false, vec![]);
    for (i, l) in code.lines().enumerate() {
        let started = in_string;
        in_string = code_only(l, in_string).1;
        let t = l.trim_start().trim_start_matches(|c: char| started && (c == '|' || c.is_whitespace())).to_lowercase();
        let dots = |t: &str| t.trim_start().starts_with("...") || t.trim_start().starts_with('…');
        let query = (started || t.contains('"')) && t.find("выбрать").is_some_and(|p| dots(&t[p + "выбрать".len()..]));
        if !started && dots(&t) || query {
            out.push((i + 1, "Вместо кода стоит многоточие, здесь нужен настоящий код".to_owned()));
        }
    }
    out
}

/// Переменную цикла назвали одним словом, а в теле пишут другое: «Для Каждого Строки … Строка.Цена».
pub fn loop_names(code: &str) -> String {
    use crate::types::K;
    let (toks, _) = crate::types::lex(code);
    let low = |i: usize| toks.get(i).map_or("", |t| t.low.as_str());
    let own = |i: usize| toks[i].k == K::Word && (i == 0 || low(i - 1) != ".");
    let mut fixes: Vec<(usize, usize, String)> = vec![];
    for i in 0..toks.len() {
        if !(low(i) == "каждого" && low(i + 2) == "из" && toks[i + 1].k == K::Word) {
            continue;
        }
        let Some(from) = (i + 3..toks.len()).find(|k| low(*k) == "цикл") else { continue };
        let mut depth = 1;
        let Some(to) = (from + 1..toks.len()).find(|k| {
            depth += match low(*k) { "цикл" => 1, "конеццикла" => -1, _ => 0 };
            depth == 0
        }) else { continue };
        let name = low(i + 1);
        if (from..to).any(|k| own(k) && low(k) == name) {
            continue;
        }
        // Имя с точкой, похожее на переменную цикла и нигде не заданное.
        let stem: String = name.chars().take(name.chars().count().saturating_sub(1).max(4)).collect();
        let Some(k) = (from + 1..to).find(|k| own(*k) && low(k + 1) == "." && low(*k).starts_with(&stem) && low(*k).chars().count().abs_diff(name.chars().count()) <= 2) else { continue };
        let used = low(k);
        let known = (0..toks.len()).any(|j| own(j) && low(j) == used && (low(j + 1) == "=" || j > 0 && matches!(low(j - 1), "каждого" | "для" | "перем" | "," | "(" | "знач") && j < from));
        if !known {
            fixes.push((toks[i + 1].at, toks[i + 1].end, code[toks[k].at..toks[k].end].to_owned()));
        }
    }
    let mut out = code.to_owned();
    for (a, b, n) in fixes.into_iter().rev() {
        out.replace_range(a..b, &n);
    }
    out
}

/// Строка, где выполняют запрос, которого в методе никто не создал.
pub fn lost_query(code: &str) -> Vec<(usize, String)> {
    use crate::types::K;
    let (toks, _) = crate::types::lex(code);
    let low = |i: usize| toks.get(i).map_or("", |t| t.low.as_str());
    let own = |i: usize| toks[i].k == K::Word && toks[i].low == "запрос" && (i == 0 || low(i - 1) != ".");
    // Заданный где угодно запрос может быть переменной модуля, параметром или реквизитом.
    if (0..toks.len()).any(|i| own(i) && low(i + 1) != ".") {
        return vec![];
    }
    (0..toks.len()).find(|i| own(*i)).map(|i| (toks[i].line + 1, "Запрос не создан: нужны строки «Запрос = Новый Запрос;» и «Запрос.Текст = …»".to_owned())).into_iter().collect()
}

/// Ошибки работы с запросом, которые видно без платформы: строка с единицы и пояснение.
pub fn query_slips(code: &str) -> Vec<(usize, String)> {
    let mut out = vec![];
    let lines: Vec<&str> = code.lines().collect();
    let mut parts: Vec<(usize, usize)> = crate::patch::methods(code).iter().map(|m| (m.from, m.to)).collect();
    if parts.is_empty() {
        parts.push((0, lines.len()));
    }
    let param = regex::Regex::new(r"&([\p{L}_][\p{L}\p{N}_]*)").unwrap();
    let set = regex::Regex::new(r#"(?i)\.\s*УстановитьПараметр\s*\(\s*"([^"]+)""#).unwrap();
    let pick = regex::Regex::new(r"(?i)^\s*([\p{L}_][\p{L}\p{N}_]*)\s*=.*\.\s*Выбрать\s*\(").unwrap();
    for (from, to) in parts {
        let body = lines[from..to].join("\n");
        let given: Vec<String> = set.captures_iter(&body).map(|c| c[1].to_lowercase()).collect();
        // Текст запроса и параметры могут жить в разных методах: судим, только если здесь есть и то и другое.
        if !given.is_empty() && body.to_lowercase().contains("новый запрос") {
            let (mut in_string, mut seen) = (false, vec![]);
            for (i, l) in lines[from..to].iter().enumerate() {
                let started = in_string;
                in_string = code_only(l, in_string).1;
                if l.trim_start().starts_with("//") || !(started || l.contains('"')) {
                    continue;
                }
                for c in param.captures_iter(l) {
                    let n = c[1].to_lowercase();
                    if !given.contains(&n) && !seen.contains(&n) {
                        out.push((from + i + 1, format!("Параметр запроса &{} не установлен, нужен Запрос.УстановитьПараметр(\"{}\", ...)", &c[1], &c[1])));
                        seen.push(n);
                    }
                }
            }
        }
        for l in &lines[from..to] {
            let Some(c) = pick.captures(l) else { continue };
            let bad = regex::Regex::new(&format!(r"(?i)(?:^|[^\p{{L}}\p{{N}}_.]){}\s*\.\s*(?:Найти|НайтиСтроки)\s*\(", &c[1])).unwrap();
            if let Some(i) = lines[from..to].iter().position(|l| bad.is_match(l)) {
                out.push((from + i + 1, format!("У выборки запроса нет метода Найти(). Для поиска возьми таблицу значений: {} = Запрос.Выполнить().Выгрузить(), и проверяй результат Найти() на Неопределено", &c[1])));
            }
        }
    }
    out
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
    fn query_slips_found() {
        let c = "Процедура А()\n\tЗапрос = Новый Запрос;\n\tЗапрос.Текст = \"ВЫБРАТЬ 1\n\t|ГДЕ А = &Дата И Б В (&Массив)\";\n\tЗапрос.УстановитьПараметр(\"Дата\", 1);\n\tВыборка = Запрос.Выполнить().Выбрать();\n\tБ = Выборка.Найти(1).Цена;\nКонецПроцедуры";
        let s = query_slips(c);
        assert_eq!(s.iter().map(|x| x.0).collect::<Vec<_>>(), [4, 7], "{s:?}");
        assert!(s[0].1.contains("&Массив"));
        assert!(query_slips(&c.replace("Выбрать()", "Выгрузить()").replace("&Массив", "&Дата")).is_empty());
    }
    #[test]
    fn copied_hints() {
        let c = "Процедура А()\n\t... условие запроса Б В (&М);\n\t// ... дальше\n\tС = \"...\";\n\tЗ.Текст = \"ВЫБРАТЬ ... ГДЕ А\";\nКонецПроцедуры";
        assert_eq!(leftovers(c).iter().map(|x| x.0).collect::<Vec<_>>(), [2, 5]);
        let c = "Для Каждого Строки Из Таблица Цикл\n\tН = Строка.Цена;\nКонецЦикла;";
        assert_eq!(loop_names(c), c.replace("Строки", "Строка"));
        for same in ["Для Каждого Строки Из Т Цикл\n\tН = Строки.Цена + Строка.Цена;\nКонецЦикла;", "Строка = 1;\nДля Каждого Строки Из Т Цикл\n\tН = Строка.Цена;\nКонецЦикла;", "Для Каждого Товар Из Т Цикл\n\tН = Справочники.А;\nКонецЦикла;"] {
            assert_eq!(loop_names(same), same);
        }
        assert_eq!(lost_query("Т = Запрос.Выполнить();")[0].0, 1);
        assert!(lost_query("Процедура А(Запрос)\nТ = Запрос.Выполнить();").is_empty() && lost_query("А = Б.Запрос.Выполнить();").is_empty());
    }
    #[test]
    fn invented_functions() {
        let c = "А = Округлить(Б * В, 2) + Список.Длина();\nТ = \"Длина(\" + Длина(Т);";
        assert_eq!(real_names(c, ""), "А = Окр(Б * В, 2) + Список.Длина();\nТ = \"Длина(\" + СтрДлина(Т);");
        assert_eq!(real_names(c, "Округлить(1) Длина"), c);
        assert_eq!(real_names("Функция Длина(А)\nБ = Длина(1);", ""), "Функция Длина(А)\nБ = Длина(1);");
    }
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
