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

/// Всё, что чинится по точным правилам в коде модели.
pub fn tidy(code: &str, known: &str) -> String {
    columns(&loop_names(&query_loops(&real_types(&real_names(code, known), known), known)), known)
}

/// Таблицу создали, строки заполняют, а колонок нет: такая запись падает. Колонки берём из самих строк.
pub fn columns(code: &str, known: &str) -> String {
    use crate::types::K;
    let known = known.to_lowercase();
    let (toks, _) = crate::types::lex(code);
    let low = |i: usize| toks.get(i).map_or("", |t| t.low.as_str());
    let own = |i: usize| toks[i].k == K::Word && (i == 0 || low(i - 1) != ".");
    let mut out = code.to_owned();
    for i in (0..toks.len()).rev().filter(|i| own(*i) && low(i + 1) == "=" && low(i + 2) == "новый" && low(i + 3) == "таблицазначений") {
        let table = low(i);
        let Some(end) = (i + 4..toks.len()).find(|k| low(*k) == ";") else { continue };
        let to = (i..toks.len()).find(|k| ["конецпроцедуры", "конецфункции"].contains(&low(*k))).unwrap_or(toks.len());
        // Первое же обращение к таблице добавляет строку: колонки никто раньше не задал.
        let Some(first) = (end..to).find(|k| own(*k) && low(*k) == table) else { continue };
        let adds = |k: usize| low(k + 1) == "." && low(k + 2) == "добавить" && low(k + 3) == "(" && low(k + 4) == ")";
        if !adds(first) || first < 2 || low(first - 1) != "=" || (i..to).any(|k| low(k) == "колонки") || known.contains(&format!("{table} = новый таблицазначений")) {
            continue;
        }
        let row = low(first - 2);
        // Строку с тем же именем берут и из другого места: чьи это поля, неясно.
        if (i..to).any(|k| own(k) && low(k) == row && (low(k + 1) == "=" && k != first - 2 || k > 0 && low(k - 1) == "каждого")) {
            continue;
        }
        let mut names: Vec<&str> = vec![];
        for k in (first..to).filter(|k| own(*k) && low(*k) == row && low(k + 1) == "." && low(k + 3) == "=" && [";", "тогда", "иначе", "цикл"].contains(&low(k - 1))) {
            let name = &code[toks[k + 2].at..toks[k + 2].end];
            if !names.iter().any(|n| n.to_lowercase() == name.to_lowercase()) {
                names.push(name);
            }
        }
        let pad: String = code[..toks[i].at].rsplit('\n').next().unwrap_or("").chars().take_while(|c| c.is_whitespace()).collect();
        let name = &code[toks[i].at..toks[i].end];
        let add: String = names.iter().map(|n| format!("\n{pad}{name}.Колонки.Добавить(\"{n}\");")).collect();
        out.insert_str(toks[end].end, &add);
    }
    out
}

/// Типы, которых в 1С нет, и настоящие.
const TYPES: [(&str, &str); 4] = [("таблица", "ТаблицаЗначений"), ("список", "СписокЗначений"), ("дерево", "ДеревоЗначений"), ("словарь", "Соответствие")];

/// «Новый Таблица» → «Новый ТаблицаЗначений». `known`: код человека, такое же место в нём не трогаем.
pub fn real_types(code: &str, known: &str) -> String {
    let known = known.to_lowercase();
    let (toks, _) = crate::types::lex(code);
    let mut out = code.to_owned();
    for w in toks.windows(2).rev().filter(|w| w[0].k == crate::types::K::Word && w[0].low == "новый" && w[1].k == crate::types::K::Word) {
        if let Some((name, real)) = TYPES.iter().find(|x| x.0 == w[1].low)
            && !known.contains(&format!("новый {name}"))
        {
            out.replace_range(w[1].at..w[1].end, real);
        }
    }
    out
}

/// Выборку запроса «Для Каждого» не обходит, только таблицу: «Выбрать()» меняется на «Выгрузить()».
/// Заодно чинится имя: «Выборка = …; Для Каждого Строка Из Выборки». `known`: код человека.
pub fn query_loops(code: &str, known: &str) -> String {
    use crate::types::K;
    let known = known.to_lowercase();
    let (toks, _) = crate::types::lex(code);
    let low = |i: usize| toks.get(i).map_or("", |t| t.low.as_str());
    let word = |i: usize, s: &str| toks.get(i).is_some_and(|t| t.k == K::Word && t.low == s);
    let own = |i: usize| toks[i].k == K::Word && (i == 0 || low(i - 1) != ".");
    // «Выполнить().Выбрать()», i стоит на «Выбрать».
    let picks = |i: usize| i >= 4 && word(i, "выбрать") && low(i + 1) == "(" && low(i + 2) == ")" && low(i - 1) == "." && low(i - 2) == ")" && low(i - 3) == "(" && word(i - 4, "выполнить");
    let mut fixes: Vec<(usize, usize, String)> = vec![];
    for i in (0..toks.len()).filter(|i| word(*i, "каждого") && low(i + 2) == "из") {
        let Some(end) = (i + 3..toks.len()).find(|k| word(*k, "цикл")) else { continue };
        if end >= i + 7 && picks(end - 3) {
            fixes.push((toks[end - 3].at, toks[end - 3].end, "Выгрузить".into()));
            continue;
        }
        if end != i + 4 || toks[i + 3].k != K::Word {
            continue;
        }
        let from = (0..i).rfind(|k| ["процедура", "функция"].iter().any(|w| word(*k, w))).unwrap_or(0);
        let to = (i..toks.len()).find(|k| ["конецпроцедуры", "конецфункции"].iter().any(|w| word(*k, w))).unwrap_or(toks.len());
        let name = low(i + 3);
        let uses = |n: &str| (from..to).filter(|k| own(*k) && low(*k) == n).collect::<Vec<_>>();
        // Последняя выборка выше цикла: «Имя = … Выполнить().Выбрать();».
        let Some((at, set)) = (from..i).rev().filter(|k| picks(*k) && low(k + 3) == ";").find_map(|k| {
            let a = (from..k).rev().take_while(|j| low(*j) != ";").find(|j| low(j + 1) == "=" && own(*j))?;
            Some((k, a))
        }) else { continue };
        let real = low(set);
        let stem: String = real.chars().take(real.chars().count().saturating_sub(1).max(4)).collect();
        // Имя другое, но похоже и больше нигде не встречается.
        let typo = name != real && name.starts_with(&stem) && name.chars().count().abs_diff(real.chars().count()) <= 2 && toks.iter().filter(|t| t.low == name).count() == 1 && !known.contains(name);
        // Если выборку читают и по-другому, менять её нельзя.
        let alone = uses(real).len() == if typo { 1 } else { 2 };
        if !alone || name != real && !typo || known.contains(&format!("из {real} цикл")) {
            continue;
        }
        fixes.push((toks[at].at, toks[at].end, "Выгрузить".into()));
        if typo {
            fixes.push((toks[i + 3].at, toks[i + 3].end, code[toks[set].at..toks[set].end].to_owned()));
        }
    }
    fixes.sort();
    let mut out = code.to_owned();
    for (a, b, n) in fixes.into_iter().rev() {
        out.replace_range(a..b, &n);
    }
    out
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
    fn invented_types() {
        let c = "Т = Новый Таблица;\nА = новый Словарь();\nБ = Новый ТаблицаЗначений;\nС = \"Новый Таблица\"; // Новый Таблица";
        assert_eq!(real_types(c, ""), c.replacen("Таблица;", "ТаблицаЗначений;", 1).replace("Словарь", "Соответствие"));
        assert_eq!(real_types(c, c), c);
    }

    #[test]
    fn table_gets_columns() {
        let c = "\tТ = Новый ТаблицаЗначений;\n\tДля Каждого С Из Список Цикл\n\t\tН = Т.Добавить();\n\t\tН.Код = С.Код;\n\t\tЕсли Н.Вид = 1 Тогда\n\t\t\tН.Имя = 1;\n\t\tКонецЕсли;\n\t\tН.код = 2;\n\tКонецЦикла;";
        assert_eq!(columns(c, ""), c.replacen("Значений;", "Значений;\n\tТ.Колонки.Добавить(\"Код\");\n\tТ.Колонки.Добавить(\"Имя\");", 1));
        for same in [
            &c.replacen("Значений;", "Значений;\n\tТ.Колонки.Добавить(\"Код\");", 1),
            &c.replacen("Значений;", "Значений;\n\tЗадатьКолонки(Т);", 1),
            &c.replacen("Новый ТаблицаЗначений", "Запрос.Выполнить().Выгрузить()", 1),
            &c.replace("Н.код = 2", "Н = Другая.Добавить()"),
        ] {
            assert_eq!(columns(same, ""), *same);
        }
        assert_eq!(columns(c, c), c);
    }

    #[test]
    fn loops_over_selection() {
        let c = "Функция А()\n\tВыборка = Запрос.Выполнить().Выбрать();\n\tДля Каждого Стр Из Выборки Цикл\n\t\tБ = Стр.В;\n\tКонецЦикла;\nКонецФункции\n";
        let good = c.replace("Выбрать", "Выгрузить").replace("Выборки", "Выборка");
        assert_eq!(query_loops(c, ""), good);
        assert_eq!(query_loops(&c.replace("Выборки", "Выборка"), ""), good);
        assert_eq!(query_loops("Для Каждого С Из Запрос.Выполнить().Выбрать() Цикл\nКонецЦикла;", ""), "Для Каждого С Из Запрос.Выполнить().Выгрузить() Цикл\nКонецЦикла;");
        // Свой список, обычный обход, выборка для других целей и код человека остаются.
        for same in [
            &c.replace("А()", "А(Выборки)"),
            &c.replace("Выборки", "Товары"),
            &c.replace("Выборки", "Выборка").replace("Б = Стр.В", "Выборка.Следующий()"),
            &c.replace("Для Каждого Стр Из Выборки", "Пока Выборка.Следующий()"),
            &format!("{}{}", c.split("\tДля").next().unwrap(), "КонецФункции\nФункция Б()\n\tДля Каждого Стр Из Выборка Цикл\n\tКонецЦикла;\nКонецФункции"),
        ] {
            assert_eq!(query_loops(same, ""), *same);
        }
        let own = c.replace("Выборки", "Выборка");
        assert_eq!(query_loops(&own, &own), own);
    }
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
