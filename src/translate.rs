//! Перевод запроса между языком 1С и SQL по правилам, без модели, и проверка того,
//! что написала модель: слова, порядок частей, таблицы, смысл.
use crate::meta;
use crate::project;
use crate::query::{self, Dialect, Kind, Token};
use Dialect::*;
use std::path::Path;

/// Слова с одинаковым смыслом: язык запросов 1С и SQL.
const WORDS: &[(&str, &str)] = &[
    ("ВЫБРАТЬ", "SELECT"), ("РАЗЛИЧНЫЕ", "DISTINCT"), ("ИЗ", "FROM"), ("ГДЕ", "WHERE"), ("КАК", "AS"), ("ЛЕВОЕ", "LEFT"), ("ПРАВОЕ", "RIGHT"), ("ПОЛНОЕ", "FULL"),
    ("ВНУТРЕННЕЕ", "INNER"), ("ВНЕШНЕЕ", "OUTER"), ("СОЕДИНЕНИЕ", "JOIN"), ("СГРУППИРОВАТЬ", "GROUP"), ("УПОРЯДОЧИТЬ", "ORDER"), ("ИМЕЮЩИЕ", "HAVING"),
    ("ОБЪЕДИНИТЬ", "UNION"), ("ВСЕ", "ALL"), ("И", "AND"), ("ИЛИ", "OR"), ("НЕ", "NOT"), ("В", "IN"), ("МЕЖДУ", "BETWEEN"), ("ПОДОБНО", "LIKE"), ("ЕСТЬ", "IS"), ("NULL", "NULL"),
    ("ВЫБОР", "CASE"), ("КОГДА", "WHEN"), ("ТОГДА", "THEN"), ("ИНАЧЕ", "ELSE"), ("КОНЕЦ", "END"), ("ИСТИНА", "TRUE"), ("ЛОЖЬ", "FALSE"), ("ВОЗР", "ASC"), ("УБЫВ", "DESC"),
];
/// Функции, которые одинаковы во всех СУБД.
const CALLS: &[(&str, &str)] = &[("СУММА", "SUM"), ("КОЛИЧЕСТВО", "COUNT"), ("МИНИМУМ", "MIN"), ("МАКСИМУМ", "MAX"), ("СРЕДНЕЕ", "AVG")];
/// Функции дат: есть в 1С, T-SQL и MySQL.
const DATES: &[(&str, &str)] = &[("ГОД", "YEAR"), ("МЕСЯЦ", "MONTH"), ("ДЕНЬ", "DAY")];
const NULLS: &[&str] = &["естьnull", "isnull", "ifnull", "nvl", "coalesce"];
/// Слова, для которых нужен перевод по смыслу.
const HARD_1C: &[&str] = &["поместить", "итоги", "разрешенные", "индексировать", "уничтожить", "ссылка", "неопределено", "иерархии", "автоупорядочивание", "спецсимвол", "пустаятаблица", "добавить", "для"];
const HARD_SQL: &[&str] = &["with", "over", "into", "insert", "update", "delete", "create", "drop", "alter", "exec", "apply", "cross", "natural", "using", "offset", "fetch", "interval", "escape", "lateral", "returning", "exists", "any", "except", "intersect", "nolock", "set", "declare", "rownum", "straight_join", "pivot"];
/// Функции языка запросов 1С.
const KNOWN_1C: &[&str] = &["сумма", "количество", "минимум", "максимум", "среднее", "естьnull", "isnull", "подстрока", "substring", "год", "квартал", "месяц", "деньгода", "день", "неделя", "деньнедели", "час", "минута", "секунда", "началопериода", "конецпериода", "добавитькдате", "разностьдат", "датавремя", "выразить", "тип", "типзначения", "значение", "представление", "представлениессылки", "sum", "count", "min", "max", "avg", "year", "month", "day", "datetime", "cast", "value", "presentation", "beginofperiod", "endofperiod", "dateadd", "datediff", "группирующимнаборам", "сгруппировано", "строка", "число"];

fn pair(list: &[(&'static str, &'static str)], low: &str) -> Option<(&'static str, &'static str)> {
    list.iter().find(|p| p.0.to_lowercase() == low || p.1.to_lowercase() == low).copied()
}

fn date(s: &str) -> Option<[&str; 3]> {
    let p: Vec<&str> = s.split('-').collect();
    (p.len() == 3 && p[0].len() == 4 && p[1].len() == 2 && p[2].len() == 2 && p.iter().all(|x| x.bytes().all(|b| b.is_ascii_digit()))).then(|| [p[0], p[1].trim_start_matches('0'), p[2].trim_start_matches('0')])
}

/// Перевести по правилам. Второе значение: слова, которые правилами не перевести.
pub fn rules(text: &str, from: Dialect, to: Dialect) -> (String, Vec<String>) {
    let t = query::tokens(text);
    let c1 = to == OneC;
    let (mut out, mut hard): (Vec<String>, Vec<String>) = (vec![], vec![]);
    let mut miss = |w: &str| {
        if !hard.iter().any(|h| h.eq_ignore_ascii_case(w)) {
            hard.push(w.to_owned());
        }
    };
    let low = |i: usize| t.get(i).map_or("", |x: &Token| x.low.as_str());
    let sign = |i: usize, s: &str| t.get(i).is_some_and(|x| x.kind == Kind::Sign && x.text == s);
    // Первые N строк: в 1С и T-SQL в начале запроса, в остальных в конце.
    let (mut head, mut tail): (Vec<(usize, String)>, Vec<(usize, String)>) = (vec![], vec![]);
    let mut open: Vec<usize> = vec![];
    let mut select = vec![0usize];
    let mut limit: Option<(usize, String)> = None;
    let mut after = 0; // Разделитель перед лексемой: конец предыдущей.
    let mut by = false;
    let mut i = 0;
    while i < t.len() {
        let x = &t[i];
        let gap = text[after..x.at].to_owned();
        after = x.end();
        let free = i == 0 || !sign(i - 1, ".") && !matches!(low(i - 1), "как" | "as");
        let call = sign(i + 1, "(");
        let mut used = 1;
        let word: String = match x.kind {
            Kind::Comment => if let Some(c) = x.text.strip_prefix("//").or(x.text.strip_prefix("--")) { format!("{}{c}", if c1 { "//" } else { "--" }) } else if c1 { miss("/* */"); String::new() } else { x.text.clone() },
            Kind::Number => x.text.clone(),
            Kind::Param => {
                let name = x.text.trim_start_matches(['&', '@', ':']);
                if x.text.starts_with("@@") || x.text.starts_with('$') || x.text == "?" {
                    miss(&x.text);
                }
                format!("{}{name}", match to { OneC => "&", MsSql | MySql => "@", _ => ":" })
            }
            Kind::Text => {
                let q = x.text.chars().next().unwrap();
                let inside = &x.text[1..x.text.len().max(2) - 1];
                if q == '"' && !matches!(from, OneC | MySql) {
                    ident(inside, to)
                } else {
                    let raw = inside.replace(&format!("{q}{q}"), &q.to_string());
                    match date(&raw) {
                        Some([y, m, d]) if c1 => format!("ДАТАВРЕМЯ({y}, {m}, {d})"),
                        _ if c1 => format!("\"{}\"", raw.replace('"', "\"\"")),
                        _ => format!("'{}'", raw.replace('\'', "''")),
                    }
                }
            }
            Kind::Sign => {
                match x.text.as_str() {
                    "(" => {
                        open.push(i);
                        select.push(out.len() + 1);
                    }
                    ")" => {
                        if let Some((_, n)) = limit.take_if(|l| l.0 == select.len()) {
                            tail.push((out.len(), n));
                        }
                        open.pop();
                        select.truncate(select.len().max(2) - 1);
                    }
                    ";" => {
                        if let Some((_, n)) = limit.take() {
                            tail.push((out.len(), n));
                        }
                        select = vec![out.len() + 1];
                    }
                    "::" => miss("::"),
                    "||" if !c1 && to != MsSql && to != MySql => {}
                    "||" if to == MySql => miss("||"),
                    "+" if !matches!(to, OneC | MsSql) && (t.get(i + 1).is_some_and(|n| n.kind == Kind::Text) || i > 0 && t[i - 1].kind == Kind::Text) => miss("+"),
                    _ => {}
                }
                match x.text.as_str() {
                    "||" if c1 || to == MsSql => "+".into(),
                    "!=" => "<>".into(),
                    s => s.to_owned(),
                }
            }
            Kind::Word if x.text.starts_with(['[', '`']) => ident(x.text.trim_matches(['[', ']', '`']), to),
            Kind::Word if !free => {
                if call {
                    miss(&x.text);
                }
                x.text.clone()
            }
            Kind::Word if call && NULLS.contains(&x.low.as_str()) => match to { OneC => "ЕСТЬNULL", MsSql => "ISNULL", MySql | Sqlite => "IFNULL", Postgres => "COALESCE", Oracle => "NVL" }.into(),
            Kind::Word if call && ["подстрока", "substring", "substr"].contains(&x.low.as_str()) => match to { OneC => "ПОДСТРОКА", Oracle | Sqlite => "SUBSTR", _ => "SUBSTRING" }.into(),
            Kind::Word if call && ["датавремя", "datetime"].contains(&x.low.as_str()) && !c1 => {
                let n: Vec<&Token> = t[i + 2..].iter().take_while(|x| !(x.kind == Kind::Sign && x.text == ")")).filter(|x| x.text != ",").collect();
                if n.len() == 3 && n.iter().all(|x| x.kind == Kind::Number && x.text.len() <= 4) {
                    used = 7 + 1;
                    let s = format!("'{:0>4}-{:0>2}-{:0>2}'", n[0].text, n[1].text, n[2].text);
                    if matches!(to, Postgres | Oracle) { format!("DATE {s}") } else { s }
                } else {
                    miss(&x.text);
                    x.text.clone()
                }
            }
            Kind::Word if call && ["getdate", "now"].contains(&x.low.as_str()) && sign(i + 2, ")") => {
                used = 3;
                if c1 { "&ТекущаяДата" } else { "CURRENT_TIMESTAMP" }.into()
            }
            Kind::Word if ["current_timestamp", "sysdate"].contains(&x.low.as_str()) => if c1 { "&ТекущаяДата" } else { "CURRENT_TIMESTAMP" }.into(),
            Kind::Word if from != OneC && x.low == "date" && t.get(i + 1).is_some_and(|n| n.kind == Kind::Text) => if matches!(to, Postgres | Oracle) { "DATE".into() } else { String::new() },
            Kind::Word if ["первые", "top"].contains(&x.low.as_str()) && ["выбрать", "select", "различные", "distinct"].contains(&if i > 0 { low(i - 1) } else { "" }) => {
                let k = i + 1 + call as usize;
                match t.get(k).filter(|n| n.kind == Kind::Number) {
                    Some(n) => {
                        used = 2 + 2 * call as usize;
                        if matches!(to, OneC | MsSql) {
                            head.push((out.len(), n.text.clone()));
                        } else {
                            limit = Some((select.len(), n.text.clone()));
                        }
                    }
                    None => miss(&x.text),
                }
                String::new()
            }
            Kind::Word if x.low == "limit" && from != OneC => {
                match t.get(i + 1).filter(|n| n.kind == Kind::Number && !sign(i + 2, ",")) {
                    Some(n) => {
                        used = 2;
                        if matches!(to, OneC | MsSql) {
                            head.push((*select.last().unwrap() + 1, n.text.clone()));
                        } else {
                            limit = Some((select.len(), n.text.clone()));
                        }
                    }
                    None => miss("LIMIT"),
                }
                String::new()
            }
            Kind::Word if matches!(x.low.as_str(), "по" | "on" | "by") => {
                let grouped = by;
                by = false;
                if c1 { "ПО" } else if x.low == "by" || x.low == "по" && grouped { "BY" } else { "ON" }.into()
            }
            Kind::Word if pair(WORDS, &x.low).is_some() => {
                let p = pair(WORDS, &x.low).unwrap();
                by = matches!(p.1, "GROUP" | "ORDER");
                if p.1 == "SELECT" && open.last().is_none_or(|o| o + 1 == i) && !(i > 0 && matches!(low(i - 1), "объединить" | "union" | "все" | "all")) {
                    *select.last_mut().unwrap() = out.len();
                }
                if p.1 == "UNION" && (limit.is_some() || !head.is_empty()) {
                    miss(&x.text);
                }
                match p.1 {
                    "TRUE" if matches!(to, MsSql | Oracle | Sqlite) => "1".into(),
                    "FALSE" if matches!(to, MsSql | Oracle | Sqlite) => "0".into(),
                    _ => if c1 { p.0 } else { p.1 }.to_owned(),
                }
            }
            Kind::Word if call && pair(CALLS, &x.low).is_some() => { let p = pair(CALLS, &x.low).unwrap(); if c1 { p.0 } else { p.1 }.into() }
            Kind::Word if call && pair(DATES, &x.low).is_some() && matches!(to, OneC | MsSql | MySql) => { let p = pair(DATES, &x.low).unwrap(); if c1 { p.0 } else { p.1 }.into() }
            Kind::Word => {
                let list = if from == OneC { HARD_1C } else { HARD_SQL };
                // Имя таблицы может стоять перед скобкой только в определении, остальное функции.
                if list.contains(&x.low.as_str()) || call {
                    miss(&x.text);
                }
                x.text.clone()
            }
        };
        let last = (i + used - 1).min(t.len() - 1);
        after = after.max(t[last].end());
        out.push(format!("{gap}{word}"));
        i += used;
    }
    if let Some((_, n)) = limit {
        tail.push((out.len(), n));
    }
    // Вставляем с конца, чтобы номера не сдвигались.
    let mut put: Vec<(usize, String)> = tail.into_iter().map(|(at, n)| (at, if to == Oracle { format!("\nFETCH FIRST {n} ROWS ONLY") } else { format!("\nLIMIT {n}") })).collect();
    for (at, n) in head {
        let at = if out.get(at).is_some_and(|w| matches!(w.trim(), "РАЗЛИЧНЫЕ" | "DISTINCT")) { at + 1 } else { at };
        put.push((at, format!(" {} {n}", if c1 { "ПЕРВЫЕ" } else { "TOP" })));
    }
    put.sort_by_key(|p| std::cmp::Reverse(p.0));
    for (at, s) in put {
        out.insert(at.min(out.len()), s);
    }
    (query::format(out.concat().trim(), to), hard)
}

fn ident(name: &str, to: Dialect) -> String {
    let plain = name.chars().all(|c| c.is_alphanumeric() || c == '_');
    match to {
        OneC => name.to_owned(),
        _ if plain && !name.is_empty() => match to { MsSql => format!("[{name}]"), MySql => format!("`{name}`"), _ => format!("\"{name}\"") },
        _ => format!("\"{name}\""),
    }
}

/// Поправить слова, которые модель путает: ЕСЛИNULL, ВОЗРАСТАЮЩЕ, COALESCE, LIMIT сразу после SELECT.
pub fn tidy(text: &str, d: Dialect) -> String {
    let t = query::tokens(text);
    let mut out = text.to_owned();
    let mut end = None;
    for (i, x) in t.iter().enumerate().rev() {
        if x.kind != Kind::Word || i > 0 && t[i - 1].text == "." {
            continue;
        }
        let call = t.get(i + 1).is_some_and(|n| n.text == "(");
        let new = match x.low.as_str() {
            "еслиnull" | "ifnull" | "coalesce" | "nvl" | "isnull" if d == OneC && call => "ЕСТЬNULL",
            "возрастающе" | "возрастание" | "возрастанию" | "asc" if d == OneC => "ВОЗР",
            "убывающе" | "убывание" | "убыванию" | "desc" if d == OneC => "УБЫВ",
            "limit" if d != OneC && i > 0 && matches!(t[i - 1].low.as_str(), "select" | "distinct") && t.get(i + 1).is_some_and(|n| n.kind == Kind::Number) && !text.contains(';') => {
                end = Some(t[i + 1].text.clone());
                out.replace_range(x.at..t[i + 1].end(), "");
                continue;
            }
            _ => continue,
        };
        out.replace_range(x.at..x.end(), new);
    }
    if let Some(n) = end {
        out = out.trim_end().to_owned() + &match d { MsSql => String::new(), Oracle => format!("\nFETCH FIRST {n} ROWS ONLY"), _ => format!("\nLIMIT {n}") };
        if d == MsSql {
            out = out.replacen("SELECT", &format!("SELECT TOP {n}"), 1);
        }
    }
    out
}

/// Перенести отбор по измерениям из ГДЕ в параметры виртуальной таблицы.
/// Только там, где результат точно тот же: таблица первая в ИЗ, условия соединены через И.
pub fn inward(text: &str) -> String {
    let mut out = bare_args(text);
    // За проход меняется одна таблица, после замены места в тексте другие.
    for _ in 0..8 {
        match step(&out) {
            Some(n) => out = n,
            None => break,
        }
    }
    out
}

/// В параметрах виртуальной таблицы её собственный псевдоним не виден: «Остатки(, О.Склад = ...) КАК О».
fn bare_args(text: &str) -> String {
    let t: Vec<Token> = query::tokens(text).into_iter().filter(|x| x.kind != Kind::Comment).collect();
    let mut cut = vec![];
    for i in 4..t.len() {
        if t[i].text != "(" || t[i - 2].text != "." || t[i - 4].text != "." || t[i - 5.min(i)].kind != Kind::Word || !t[i - 5.min(i)].low.starts_with("регистр") {
            continue;
        }
        let mut d = 0;
        let Some(end) = (i..t.len()).find(|k| {
            d += (t[*k].text == "(") as i32 - (t[*k].text == ")") as i32;
            d == 0
        }) else { continue };
        let Some(alias) = t.get(end + 1 + t.get(end + 1).is_some_and(|x| x.low == "как") as usize) else { continue };
        if t[i..end].iter().any(|x| x.low == "выбрать") {
            continue;
        }
        cut.extend((i + 1..end).filter(|k| t[*k].low == alias.low && t[*k + 1].text == "." && t[*k - 1].text != ".").map(|k| t[k].at..t[k + 1].end()));
    }
    let mut out = text.to_owned();
    cut.into_iter().rev().for_each(|r| out.replace_range(r, ""));
    out
}

fn step(text: &str) -> Option<String> {
    let t: Vec<Token> = query::tokens(text).into_iter().filter(|x| x.kind != Kind::Comment).collect();
    let is = |i: usize, w: &[&str]| t.get(i).is_some_and(|x| w.contains(&x.low.as_str()));
    let close = |open: usize| {
        let mut d = 0;
        (open..t.len()).find(|i| {
            d += is(*i, &["("]) as i32 - is(*i, &[")"]) as i32;
            d == 0
        })
    };
    for i in 1..t.len() {
        if !is(i, &["регистрнакопления", "регистрсведений"]) || !is(i - 1, &["из"]) || !is(i + 1, &["."]) || !is(i + 3, &["."]) {
            continue;
        }
        let place = match t.get(i + 4)?.low.as_str() {
            "остатки" | "срезпоследних" | "срезпервых" => 1,
            "обороты" => 3,
            "остаткииобороты" => 4,
            _ => continue,
        };
        let slice = place == 1 && t[i + 4].low != "остатки";
        let end = if is(i + 5, &["("]) { close(i + 5)? } else { i + 4 };
        let name = end + 1 + is(end + 1, &["как"]) as usize;
        let Some(alias) = t.get(name).filter(|x| x.kind == Kind::Word && !is(name, &["где", "левое", "внутреннее", "соединение", "сгруппировать", "упорядочить"])) else { continue };
        // Части этого же запроса: до закрывающей скобки, точки с запятой или следующего запроса.
        let (mut d, mut filter, mut stop, mut done) = (0i32, None, t.len(), false);
        for k in name + 1..t.len() {
            if is(k, &[")"]) {
                d -= 1;
            }
            if d < 0 || d == 0 && is(k, &[";", "объединить"]) {
                stop = stop.min(k);
                break;
            }
            let word = d == 0 && !is(k - 1, &["."]);
            if word && filter.is_none() && is(k, &["правое", "полное"]) {
                done = true;
            }
            if word && filter.is_none() && is(k, &["где"]) {
                filter = Some(k);
            } else if word && filter.is_some() && stop == t.len() && is(k, &["сгруппировать", "упорядочить", "имеющие", "итоги", "индексировать", "для", "автоупорядочивание"]) {
                stop = k;
            }
            if is(k, &["("]) {
                d += 1;
            }
        }
        let Some(filter) = filter.filter(|_| !done) else { continue };
        let (mut parts, mut from, mut d) = (vec![], filter + 1, 0);
        for k in filter + 1..stop {
            d += is(k, &["("]) as i32 - is(k, &[")"]) as i32;
            if d == 0 && is(k, &["или", "между", "выбор"]) {
                parts.clear();
                from = stop;
                break;
            }
            if d == 0 && is(k, &["и"]) && !is(k - 1, &["."]) {
                parts.push(from..k);
                from = k + 1;
            }
        }
        if from < stop {
            parts.push(from..stop);
        }
        let total = |f: &str| !slice && ["остаток", "оборот", "приход", "расход"].iter().any(|e| f.ends_with(e));
        let service = ["период", "периодсекунда", "периодминута", "периодчас", "периоддень", "периоднеделя", "периоддекада", "периодмесяц", "периодквартал", "периодполугодие", "периодгод", "регистратор", "номерстроки", "активность", "видзаписи"];
        // Срез выбирает последнюю запись: отбор по ресурсу внутри среза меняет смысл, а какие поля измерения, по тексту не видно.
        let own = |r: &std::ops::Range<usize>| {
            let mut any = false;
            let clean = r.clone().all(|k| {
                if is(k, &["выбрать", "или"]) {
                    return false;
                }
                if t[k].kind == Kind::Word && is(k + 1, &["."]) && !is(k - 1, &["."]) {
                    any = true;
                    let f = t.get(k + 2).map_or("", |x| x.low.as_str());
                    return t[k].low == alias.low && !total(f) && !service.contains(&f);
                }
                // Имя без псевдонима: чьё это поле, неизвестно.
                t[k].kind != Kind::Word || is(k - 1, &["."]) || is(k, &["в", "не", "есть", "null", "истина", "ложь", "неопределено", "значение", "иерархии"]) || is(k + 1, &["("])
            });
            clean && any && !slice
        };
        let (go, stay): (Vec<_>, Vec<_>) = parts.into_iter().partition(own);
        if go.is_empty() {
            continue;
        }
        let part = |r: &std::ops::Range<usize>, strip: bool| {
            let (mut s, mut at) = (String::new(), t[r.start].at);
            let mut k = r.start;
            while k < r.end {
                if strip && t[k].low == alias.low && is(k + 1, &["."]) && !is(k - 1, &["."]) {
                    s.push_str(&text[at..t[k].at]);
                    at = t[k + 1].end();
                    k += 1;
                }
                k += 1;
            }
            s.push_str(&text[at..t[r.end - 1].end()]);
            s
        };
        let moved = go.iter().map(|r| part(r, true)).collect::<Vec<_>>().join(" И ");
        // Готовые параметры таблицы.
        let mut args: Vec<String> = vec![];
        if end > i + 5 {
            let (mut d, mut a) = (0, t[i + 5].end());
            for k in i + 6..=end {
                if d == 0 && (is(k, &[","]) || k == end) {
                    args.push(text[a..t[k].at].trim().to_owned());
                    a = t[k].end();
                }
                d += is(k, &["("]) as i32 - is(k, &[")"]) as i32;
            }
        }
        args.resize(args.len().max(place + 1), String::new());
        let was = args[place].clone();
        args[place] = match was.as_str() {
            "" => moved,
            w if w.to_lowercase().contains("или") => format!("({w}) И {moved}"),
            w => format!("{w} И {moved}"),
        };
        let tail = if stay.is_empty() {
            // Вместе с ГДЕ уходит и перевод строки перед ним.
            let before = text[..t[filter].at].trim_end().len();
            (before, String::new())
        } else {
            (t[filter + 1].at, stay.iter().map(|r| part(r, false)).collect::<Vec<_>>().join(" И "))
        };
        let head = &text[..t[i + 4].end()];
        let middle = &text[t[end].end()..tail.0];
        return Some(format!("{head}({}){middle}{}{}", args.join(", "), tail.1, &text[t[stop - 1].end()..]));
    }
    None
}

/// Ошибка запроса внутри кода: строка, слово и что не так.
#[derive(Debug, PartialEq)]
pub struct Slip {
    pub line: usize,
    pub word: String,
    pub text: String,
}

const KINDS: &[&str] = &["справочник", "документ", "перечисление", "константа", "константы", "регистрнакопления", "регистрсведений", "регистрбухгалтерии", "регистррасчета", "планвидовхарактеристик", "плансчетов", "планвидоврасчета", "планобмена", "бизнеспроцесс", "задача", "журналдокументов", "критерийотбора", "последовательность", "внешнийисточникданных", "видсчета", "виддвижениянакопления", "виддвижениябухгалтерии"];

/// Псевдонимы, которых в запросе нет: имя и место в тексте.
fn strangers(text: &str, root: Option<&Path>) -> Vec<(String, usize)> {
    let (mut names, mut fields, mut known): (Vec<String>, Vec<String>, bool) = (vec![], vec![], root.is_some());
    // Заготовку вида «РегистрНакопления.%1» или «//#Соединение» код ещё допишет.
    if text.contains("%1") || text.contains("//#") {
        return vec![];
    }
    for q in query::parsed(text).iter() {
        names.push(q.temp.to_lowercase());
        query::walk(q, &mut |q| for s in &q.selects {
            // После УПОРЯДОЧИТЬ и ИТОГИ можно писать имена полей результата.
            fields.extend(s.fields.iter().map(|f| f.name.to_lowercase()));
            for x in &s.sources {
                let low = x.table.to_lowercase();
                names.push(x.alias.to_lowercase());
                names.push(low.split('.').skip(1).collect());
                names.extend(low.split('.').map(str::to_owned));
                // Поле можно писать и без псевдонима, поэтому нужны все поля источников.
                let own = root.map(|r| meta::table(r, &x.table)).unwrap_or_default();
                known &= !own.is_empty();
                fields.extend(own.iter().map(|a| a.name.to_lowercase()));
            }
        });
    }
    let t: Vec<Token> = query::tokens(text).into_iter().filter(|x| x.kind != Kind::Comment).collect();
    // Начало запроса без «ИЗ»: остальное дописывают ниже.
    if !t.iter().any(|x| ["из", "from"].contains(&x.low.as_str())) {
        return vec![];
    }
    // Вложенный запрос в отборе виртуальной таблицы разбор не раскрывает, его псевдонимы берём из текста.
    names.extend(t.windows(2).filter(|w| ["как", "as"].contains(&w[0].low.as_str())).map(|w| w[1].low.clone()));
    let mut out: Vec<(String, usize)> = vec![];
    for (i, x) in t.iter().enumerate() {
        let used = x.kind == Kind::Word && t.get(i + 1).is_some_and(|n| n.text == ".") && (i == 0 || t[i - 1].text != ".");
        let sure = known || x.low.chars().count() < 3;
        if used && sure && !KINDS.contains(&x.low.as_str()) && !names.contains(&x.low) && !fields.contains(&x.low) && !out.iter().any(|o| o.0.to_lowercase() == x.low) {
            out.push((x.text.clone(), x.at));
        }
    }
    out
}

/// Параметры запроса, которым код не даёт значения. `low`: код строчными буквами, в большом модуле его переводят один раз.
fn unset(low: &str, text: &str) -> Vec<String> {
    // Судим, только если остальные параметры этот код передаёт сам.
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"(?:установитьпараметр|setparameter)\s*\(\s*""#).unwrap());
    if !RE.is_match(low) {
        return vec![];
    }
    query::params(text).into_iter().filter(|p| !low.contains(&format!("\"{}\"", p.to_lowercase()))).collect()
}

/// Методы модуля: начало и конец в тексте.
fn methods(code: &str) -> Vec<(usize, usize)> {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?ims)^[ \t]*(?:асинх[ \t]+|async[ \t]+)?(?:процедура|функция|procedure|function)[ \t].*?^[ \t]*(?:конецпроцедуры|конецфункции|endprocedure|endfunction)").unwrap());
    RE.find_iter(code).map(|m| (m.start(), m.end())).collect()
}

/// Метод сам пишет текст запроса, сам передаёт параметры и сам выполняет. `low`: его код строчными буквами.
/// Если часть этого делает другой метод, о параметрах судить нельзя.
fn whole(low: &str) -> bool {
    static AWAY: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        // Запрос или текст отдают другому методу, текст получают от него, имя параметра берут из переменной.
        regex::Regex::new(r#"[(,]\s*[\p{L}\d_.]*(?:запрос|текст|построител|схем)[\p{L}\d_]*\s*[,)]|текст[\p{L}\d_]*\s*=\s*[\p{L}\d_.]+\s*\(|установитьпараметр\s*\(\s*[^"\s]"#).unwrap()
    });
    let own = kept(low);
    low.contains(".выполнить") && !low.contains("стрзаменить") && !low.contains(".параметры") && !AWAY.is_match(&own)
}

/// «Новый Запрос(Текст)» это не передача текста другому методу.
fn kept(low: &str) -> String {
    low.replace("новый запрос(", "новый запрос ").replace("новый запрос (", "новый запрос ")
}

/// Ошибки запросов внутри кода модуля: чужой псевдоним, параметр без значения, лишний параметр.
pub fn slips(code: &str, root: Option<&Path>) -> Vec<Slip> {
    let mut out = vec![];
    let all = query::in_code(code);
    let small = code.to_lowercase();
    // В модуле параметры смотрим внутри метода, в отдельном куске кода по всему куску.
    let parts = methods(code);
    // В методе бывают десятки запросов, поэтому каждый метод судим один раз.
    let mut lows: std::collections::HashMap<usize, Option<String>> = Default::default();
    let mut judge = |p: (usize, usize)| lows.entry(p.0).or_insert_with(|| Some(code[p.0..p.1].to_lowercase()).filter(|low| whole(low) && !all.iter().any(|q| q.joined && (p.0..p.1).contains(&q.from)))).clone();
    let mut part = |at: usize| match parts.get(parts.partition_point(|p| p.1 <= at)).filter(|p| p.0 <= at) {
        None if !parts.is_empty() => None,
        None => Some(small.clone()),
        Some(p) => judge(*p),
    };
    // Текст, склеенный из частей, по одной части не проверить.
    for q in all.iter().filter(|q| !q.joined && Dialect::guess(&q.text) == OneC) {
        let line = |at: usize| q.line + q.text[..at].matches('\n').count();
        let mut tables: Vec<String> = vec![];
        for q in query::parsed(&q.text).iter() {
            query::walk(q, &mut |q| tables.extend(q.selects.iter().flat_map(|s| &s.sources).map(|x| x.table.clone()).filter(|t| t.contains('.') && !t.ends_with('.'))));
        }
        tables.sort();
        tables.dedup();
        for t in tables {
            // «Таблицы … нет» про имя без вида сюда не попадает: это бывают временные таблицы.
            // Недописанное имя разбор склеивает со следующим словом, целиком в тексте его нет.
            let Some(at) = q.text.find(&t) else { continue };
            if let Some(text) = root.and_then(|r| missing(r, &t)) {
                out.push(Slip { line: line(at), text, word: t });
            }
        }
        out.extend(strangers(&q.text, root).into_iter().map(|(w, at)| Slip { line: line(at), text: format!("В запросе нет таблицы с псевдонимом {w}"), word: w }));
        let Some(near) = part(q.from) else { continue };
        out.extend(unset(&near, &q.text).into_iter().map(|p| {
            let at = q.text.to_lowercase().find(&format!("&{}", p.to_lowercase())).filter(|a| q.text.is_char_boundary(*a)).unwrap_or(0);
            Slip { line: line(at), text: format!("Параметру {p} код не передаёт значение"), word: format!("&{p}") }
        }));
    }
    let judged = if parts.is_empty() { vec![(0, code.len())] } else { parts.iter().copied().filter(|p| code[p.0..p.1].contains("араметр") && whole(&code[p.0..p.1].to_lowercase())).collect() };
    for (from, to) in judged {
        if all.iter().any(|q| q.joined && (from..to).contains(&q.from)) {
            continue;
        }
        for p in idle(&code[from..to]) {
            let quoted = format!("\"{p}\"");
            let line = code[..from].matches('\n').count() + code[from..to].lines().position(|l| l.contains(&quoted)).unwrap_or(0);
            out.push(Slip { line, text: format!("Параметра {p} в тексте запроса нет"), word: quoted });
        }
    }
    out
}

/// «В Массиве(&Список)» → «В (&Список)»: слова «Массиве» в языке запросов нет.
fn in_list(text: &str) -> String {
    static RE: std::sync::LazyLock<[regex::Regex; 2]> = std::sync::LazyLock::new(|| {
        [r"(?i)\b(В)\s+(?:Массиве?|Списке|Список)\s*\(\s*(&[\p{L}\p{N}_]+)\s*\)", r"(?i)\b(В)\s+(?:Массиве?|Списке|Список)\s+(&[\p{L}\p{N}_]+)"].map(|r| regex::Regex::new(r).unwrap())
    });
    RE.iter().fold(text.to_owned(), |t, re| re.replace_all(&t, "$1 ($2)").into_owned())
}

/// Точный ремонт запросов после модели: потерянный псевдоним, лишняя дата, отбор в ГДЕ.
/// Прежние запросы из `old` не трогаем.
pub fn mend(code: &str, old: &str, root: Option<&Path>) -> String {
    let mut out = code.to_owned();
    for q in query::in_code(code).into_iter().rev().filter(|q| !q.joined && Dialect::guess(&q.text) == OneC) {
        let was = &code[q.from..q.to];
        if old.contains(was) {
            continue;
        }
        let mut new = in_list(&q.text);
        let lost = strangers(&new, root);
        let mut sources = vec![];
        query::parse(&new).iter().for_each(|q| query::walk(q, &mut |q| sources.extend(q.selects.iter().flat_map(|s| &s.sources).cloned())));
        if let ([(name, _)], [only]) = (&lost[..], &sources[..])
            && only.alias.is_empty()
            && only.query.is_none()
        {
            // Псевдоним ставим после таблицы и её параметров.
            let t = query::tokens(&new);
            let from = t.iter().position(|x| x.low == "из").unwrap_or(0);
            let mut k = from + 1;
            while t.get(k + 1).is_some_and(|x| x.text == ".") {
                k += 2;
            }
            if t.get(k + 1).is_some_and(|x| x.text == "(") {
                let mut d = 0;
                k += 1;
                while let Some(x) = t.get(k) {
                    d += (x.text == "(") as i32 - (x.text == ")") as i32;
                    if d == 0 {
                        break;
                    }
                    k += 1;
                }
            }
            if let Some(x) = t.get(k) {
                new.insert_str(x.end(), &format!(" КАК {name}"));
            }
        }
        // Дату модель берёт из образца, а значения ей не даёт. Без неё остатки и срез текущие.
        for p in unset(&code.to_lowercase(), &new) {
            let re = regex::RegexBuilder::new(&format!(r"(\.(?:Остатки|СрезПоследних|СрезПервых)\s*\()\s*&{}\s*([,)])", regex::escape(&p))).case_insensitive(true).build().unwrap();
            if !old.to_lowercase().contains(&format!("&{}", p.to_lowercase())) {
                new = re.replace_all(&new, "$1$2").into_owned();
            }
        }
        new = inward(&new);
        if new != q.text {
            let indent: String = was.split('\n').nth(1).unwrap_or("").chars().take_while(|c| c.is_whitespace()).collect();
            out.replace_range(q.from..q.to, &query::literal(&new, &indent));
        }
    }
    out
}

/// Ошибки в запросе, который написала модель.
pub fn faults(text: &str, d: Dialect, root: Option<&Path>) -> Vec<String> {
    let t: Vec<Token> = query::tokens(text).into_iter().filter(|x| x.kind != Kind::Comment).collect();
    let mut out: Vec<String> = query::advise(text, d).into_iter().filter(|a| a.code == "sql-dialect").map(|a| format!("{}. {}", a.title, a.how)).collect();
    if (Dialect::guess(text) == OneC) != (d == OneC) {
        out.push(format!("Нужен {}", d.title()));
    }
    let count = |s: &str| t.iter().filter(|x| x.kind == Kind::Sign && x.text == s).count();
    if count("(") != count(")") {
        out.push("Скобки не парные".into());
    }
    let mut temps: Vec<String> = vec![];
    for q in query::parse(text) {
        if !q.verb.is_empty() {
            out.push(format!("Запрос начинается с {}, а нужна выборка", q.verb));
        }
        query::walk(&q, &mut |q| {
            for s in &q.selects {
                if s.fields.is_empty() {
                    out.push("Нет списка полей".into());
                }
                for x in s.sources.iter().filter(|x| x.query.is_none()) {
                    if !x.join.is_empty() && x.on.is_empty() && !x.join.to_lowercase().contains("cross") {
                        out.push(format!("У соединения с {} нет условия {}", x.table, if d == OneC { "ПО" } else { "ON" }));
                    }
                    if d != OneC || temps.contains(&x.table.to_lowercase()) {
                        continue;
                    }
                    if let Some(root) = root {
                        out.extend(missing(root, &x.table));
                    }
                }
            }
        });
        temps.push(q.temp.to_lowercase());
    }
    if d == OneC {
        let mut tables: Vec<(String, bool)> = vec![];
        query::parse(text).iter().for_each(|q| query::walk(q, &mut |q| tables.extend(q.selects.iter().flat_map(|s| &s.sources).map(|x| (x.table.to_lowercase(), x.alias.is_empty())))));
        for (i, x) in t.iter().enumerate() {
            let after = |s: &str| i > 0 && t[i - 1].text == s;
            // Поле таблицы, которой в этом запросе нет или у которой есть псевдоним.
            let place = if i > 0 { t[i - 1].low.as_str() } else { "" };
            if x.kind == Kind::Word && !after(".") && t.get(i + 1).is_some_and(|n| n.text == ".") && !["из", "from", "соединение", "join", "ссылка", "refs"].contains(&place) && !(place == "(" && i > 1 && ["значение", "тип", "value", "type"].contains(&t[i - 2].low.as_str())) {
                if let Some((_, name)) = project::objects(&format!("{}.{}", x.text, t.get(i + 2).map_or("", |n| n.text.as_str()))).first().cloned() {
                    let path = format!("{}.{}", x.low, name.to_lowercase());
                    if !tables.iter().any(|(n, bare)| (*bare || place == ",") && n.starts_with(&path)) {
                        out.push(format!("{}.{name} нельзя использовать в этом месте: таблицы нет в ИЗ или у неё есть псевдоним. Обращайся к полям через псевдоним, а лишний отбор убери", x.text));
                    }
                }
            }
            if after(".") && x.kind == Kind::Number {
                out.push(format!("После точки стоит число {}, а нужно имя", x.text));
            }
            if x.kind == Kind::Word && !after(".") && t.get(i + 1).is_some_and(|n| n.text == "(") && !KNOWN_1C.contains(&x.low.as_str()) && pair(WORDS, &x.low).is_none() && !["по", "первые", "top"].contains(&x.low.as_str()) {
                out.push(format!("В языке запросов 1С нет функции {}", x.text));
            }
        }
        out.extend(project::wrong_fields(root, text));
    }
    if d == OneC {
        out.extend(strangers(text, root).into_iter().map(|(w, _)| format!("В запросе нет таблицы с псевдонимом {w}")));
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|x| seen.insert(x.clone()));
    out
}

/// Таблицы нет в выгрузке.
fn missing(root: &Path, table: &str) -> Option<String> {
    // Имя подставит код: «Документ.#Имя#», «ПланОбмена.[Имя]».
    if table.contains(['#', '[', '%', '&', '{']) {
        return None;
    }
    let p: Vec<&str> = table.split('.').collect();
    let [kind, name, ..] = p[..] else { return Some(format!("Таблицы {table} нет: имя пишется с видом объекта, например Справочник.Имя")) };
    if project::exists(root, kind, name) == Some(false) {
        return Some(format!("В конфигурации нет таблицы {kind}.{name}"));
    }
    let part = p.get(2)?.to_lowercase();
    // Эти таблицы платформа заводит сама, в описании объекта их нет.
    let given: &[&str] = match kind.to_lowercase().as_str() {
        "плансчетов" => &["видысубконто"],
        "планвидоврасчета" => &["вытесняющиевидырасчета", "ведущиевидырасчета", "базовыевидырасчета"],
        "регистррасчета" => &["фактическийпериоддействия", "данныеграфика"],
        "регистрбухгалтерии" => &["субконто", "оборотыдткт", "движенияссубконто"],
        _ => &[],
    };
    if given.contains(&part.as_str()) || kind.to_lowercase() == "регистррасчета" && part.starts_with("база") {
        return None;
    }
    let o = meta::object(root, kind, name)?;
    let tables: Vec<String> = meta::virtual_tables(&o).iter().map(|v| v.0.to_owned()).chain(o.sections.iter().map(|s| s.name.clone())).collect();
    (!kind.contains("Регистр") || !["изменения", "записьпоследних"].contains(&part.as_str())).then_some(())?;
    (!tables.iter().any(|v| v.to_lowercase() == part) && !["изменения", "движенияссубконто"].contains(&part.as_str())).then(|| format!("У {kind}.{name} нет таблицы {}{}", p[2], if tables.is_empty() { String::new() } else { format!(". Есть: {}", tables.join(", ")) }))
}

/// Чем перевод отличается по смыслу: счёт полей, таблиц, параметров, порядок.
pub fn differs(a: &str, b: &str) -> Vec<String> {
    let sum = |s: &str| {
        let q = query::parse(s);
        let t = query::tokens(s);
        let (mut fields, mut tables, mut filters) = (0, 0, 0);
        for q in &q {
            query::walk(q, &mut |q| for s in &q.selects {
                fields += s.fields.len();
                tables += s.sources.len();
                filters += !s.filter.is_empty() as usize;
            });
        }
        let words = |w: &[&str]| t.iter().filter(|x| x.kind == Kind::Word && w.contains(&x.low.as_str())).count();
        [("полей", fields), ("таблиц", tables), ("отборов", filters), ("параметров", query::params(s).len()), ("сортировок по убыванию", words(&["убыв", "desc"])), ("ограничений числа строк", words(&["первые", "top", "limit", "fetch"]))]
    };
    sum(a).into_iter().zip(sum(b)).filter(|(x, y)| x.1 != y.1).map(|(x, y)| format!("В исходном запросе {}: {}, а в новом: {}", x.0, x.1, y.1)).collect()
}

/// Параметры, которые код передаёт, а запрос не использует.
pub fn idle(code: &str) -> Vec<String> {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"(?i)(?:УстановитьПараметр|SetParameter)\s*\(\s*"([^"]+)""#).unwrap());
    let low = code.to_lowercase();
    let used = |n: &str| low.match_indices(&format!("&{}", n.to_lowercase())).any(|(i, m)| !low[i + m.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'));
    // Текст запроса может лежать в другом месте: без него судить не о чем.
    if !low.contains("выбрать") {
        return vec![];
    }
    let mut out: Vec<String> = RE.captures_iter(code).map(|c| c[1].to_owned()).filter(|n| !used(n)).collect();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const Q: &str = "ВЫБРАТЬ ПЕРВЫЕ 10\n\tТ.Наименование КАК Наименование,\n\tЕСТЬNULL(Т.Артикул, \"\") КАК Артикул\nИЗ\n\tСправочник.Номенклатура КАК Т\nГДЕ\n\tТ.Код = &Код\nУПОРЯДОЧИТЬ ПО\n\tНаименование";

    #[test]
    fn translates_by_rules() {
        let flat = |r: (String, Vec<String>)| (r.0.split_whitespace().collect::<Vec<_>>().join(" "), r.1);
        let (my, hard) = flat(rules(Q, OneC, MySql));
        assert_eq!(my, "SELECT Т.Наименование AS Наименование, IFNULL(Т.Артикул, '') AS Артикул FROM Справочник.Номенклатура AS Т WHERE Т.Код = @Код ORDER BY Наименование LIMIT 10");
        assert!(hard.is_empty(), "{hard:?}");
        assert!(flat(rules(Q, OneC, MsSql)).0.starts_with("SELECT TOP 10 Т.Наименование"));
        assert!(flat(rules(Q, OneC, Oracle)).0.ends_with("FETCH FIRST 10 ROWS ONLY"));
        let sql = "SELECT TOP 5 c.Name, ISNULL(SUM(o.Total), 0) AS Total FROM Customers c LEFT JOIN Orders o ON o.CustomerId = c.Id WHERE c.City = @City AND o.Day > '2026-01-31' GROUP BY c.Name ORDER BY Total DESC";
        let (one, hard) = flat(rules(sql, MsSql, OneC));
        assert_eq!(one, "ВЫБРАТЬ ПЕРВЫЕ 5 c.Name, ЕСТЬNULL(СУММА(o.Total), 0) КАК Total ИЗ Customers c ЛЕВОЕ СОЕДИНЕНИЕ Orders o ПО o.CustomerId = c.Id ГДЕ c.City = &City И o.Day > ДАТАВРЕМЯ(2026, 1, 31) СГРУППИРОВАТЬ ПО c.Name УПОРЯДОЧИТЬ ПО Total УБЫВ");
        assert!(hard.is_empty(), "{hard:?}");
        assert!(differs(sql, &one).is_empty());
        assert_eq!(flat(rules("SELECT DISTINCT a FROM t WHERE x IN (SELECT id FROM u ORDER BY id LIMIT 3) LIMIT 7", MySql, MsSql)).0, "SELECT DISTINCT TOP 7 a FROM t WHERE x IN ( SELECT TOP 3 id FROM u ORDER BY id)");
        assert_eq!(flat(rules("SELECT [Имя], N FROM dbo.[t] WHERE d < GETDATE() AND s = 'a''b'", MsSql, Postgres)).0, "SELECT \"Имя\", N FROM dbo.\"t\" WHERE d < CURRENT_TIMESTAMP AND s = 'a''b'");
        assert_eq!(flat(rules("ВЫБРАТЬ Д.Сумма ИЗ Документ.Д КАК Д ГДЕ Д.Дата >= ДАТАВРЕМЯ(2026, 1, 5) И Д.Проведен = ИСТИНА", OneC, MsSql)).0, "SELECT Д.Сумма FROM Документ.Д AS Д WHERE Д.Дата >= '2026-01-05' AND Д.Проведен = 1");
        // Что правилами не взять, перечисляется для модели.
        assert_eq!(rules("ВЫБРАТЬ О.КОст ПОМЕСТИТЬ ВТ ИЗ РегистрНакопления.З.Остатки(&Д) КАК О", OneC, MsSql).1, ["ПОМЕСТИТЬ", "Остатки"]);
        assert_eq!(rules("SELECT ROW_NUMBER() OVER (ORDER BY a) FROM t", MsSql, OneC).1, ["ROW_NUMBER", "OVER"]);
    }

    #[test]
    fn repairs_model_queries() {
        assert_eq!(tidy("ВЫБРАТЬ ЕСЛИNULL(А.Б, 0) КАК Б ИЗ Т КАК А УПОРЯДОЧИТЬ ПО Б ВОЗРАСТАЮЩЕ", OneC), "ВЫБРАТЬ ЕСТЬNULL(А.Б, 0) КАК Б ИЗ Т КАК А УПОРЯДОЧИТЬ ПО Б ВОЗР");
        assert_eq!(tidy("SELECT LIMIT 10 a FROM t", MySql), "SELECT  a FROM t\nLIMIT 10");
        assert_eq!(differs("SELECT a FROM t ORDER BY a DESC", "ВЫБРАТЬ а ИЗ т УПОРЯДОЧИТЬ ПО а ВОЗР").len(), 1);
        assert_eq!(idle("Запрос.Текст = \"ВЫБРАТЬ 1 ГДЕ А = &Склад2 И Б = &Дата\";\nЗапрос.УстановитьПараметр(\"Склад\", 1);\nЗапрос.УстановитьПараметр(\"Дата\", 1);"), ["Склад"]);
    }

    #[test]
    fn moves_filter_inward() {
        assert_eq!(inward("ВЫБРАТЬ О.КоличествоОстаток КАК К\nИЗ\n\tРегистрНакопления.Запасы.Остатки(&Дата, Склад = &Склад) КАК О\nГДЕ\n\tО.Номенклатура = &Н"), "ВЫБРАТЬ О.КоличествоОстаток КАК К\nИЗ\n\tРегистрНакопления.Запасы.Остатки(&Дата, Склад = &Склад И Номенклатура = &Н) КАК О");
        assert_eq!(inward("ВЫБРАТЬ О.К ИЗ РегистрНакопления.З.Остатки КАК О ГДЕ О.Н В (&Ключи) И О.КОстаток > 0 УПОРЯДОЧИТЬ ПО О.К"), "ВЫБРАТЬ О.К ИЗ РегистрНакопления.З.Остатки(, Н В (&Ключи)) КАК О ГДЕ О.КОстаток > 0 УПОРЯДОЧИТЬ ПО О.К");
        assert_eq!(inward("ВЫБРАТЬ О.К ИЗ РегистрНакопления.З.Обороты(&А, &Б) КАК О ГДЕ О.Н = &Н; ВЫБРАТЬ 1"), "ВЫБРАТЬ О.К ИЗ РегистрНакопления.З.Обороты(&А, &Б, , Н = &Н) КАК О; ВЫБРАТЬ 1");
        assert_eq!(inward("ВЫБРАТЬ О.К ИЗ РегистрНакопления.З.Остатки(, О.Н = &Н И О.С = &С) КАК О"), "ВЫБРАТЬ О.К ИЗ РегистрНакопления.З.Остатки(, Н = &Н И С = &С) КАК О");
        // Здесь перенос изменил бы результат или смысл неясен.
        for q in [
            "ВЫБРАТЬ О.К ИЗ РегистрНакопления.З.Остатки КАК О ГДЕ О.Н = &Н ИЛИ О.С = &С",
            "ВЫБРАТЬ О.К ИЗ РегистрНакопления.З.Остатки КАК О ГДЕ О.КОстаток > 0",
            "ВЫБРАТЬ О.К ИЗ Справочник.Н КАК Н ЛЕВОЕ СОЕДИНЕНИЕ РегистрНакопления.З.Остатки КАК О ПО О.Н = Н.Ссылка ГДЕ О.С = &С",
            "ВЫБРАТЬ О.К ИЗ РегистрНакопления.З.Остатки КАК О ПОЛНОЕ СОЕДИНЕНИЕ Справочник.Н КАК Н ПО ИСТИНА ГДЕ О.С = &С",
            "ВЫБРАТЬ Ц.Цена ИЗ РегистрСведений.Цены.СрезПоследних КАК Ц ГДЕ Ц.Цена > 5",
        ] {
            assert_eq!(inward(q), q);
        }
        let code = "\tЗапрос.Текст =\n\t\"ВЫБРАТЬ О.К\n\t|ИЗ РегистрНакопления.З.Остатки КАК О\n\t|ГДЕ О.Н = &Н\";\n\tА = 1;";
        assert_eq!(mend(code, "", None), "\tЗапрос.Текст =\n\t\"ВЫБРАТЬ О.К\n\t|ИЗ РегистрНакопления.З.Остатки(, Н = &Н) КАК О\";\n\tА = 1;");
        assert_eq!(mend(code, code, None), code);
        let q = |w: &str| format!("З = Новый Запрос(\"ВЫБРАТЬ Н.Ссылка ИЗ Справочник.Н КАК Н ГДЕ (Н.Ссылка {w})\");\nЗ.УстановитьПараметр(\"Список\", С);");
        for bad in ["В Массиве(&Список)", "В МАССИВ (&Список)", "В Списке &Список"] {
            assert_eq!(mend(&q(bad), "", None), q("В (&Список)"));
        }
        for same in ["В (&Список)", "В ИЕРАРХИИ(&Список)"] {
            assert_eq!(mend(&q(same), "", None), q(same));
        }
    }

    #[test]
    fn mends_queries_in_code() {
        let _one = meta::tests::alone();
        let root = meta::tests::sample("mend");
        let old = "Запрос = Новый Запрос(\"ВЫБРАТЬ О.КоличествоОстаток ИЗ РегистрНакопления.Запасы.Остатки КАК О ГДЕ О.Номенклатура = &Н\");\nЗапрос.УстановитьПараметр(\"Н\", 1);";
        let code = "Запрос.Текст = \"ВЫБРАТЬ О.Номенклатура, О.КоличествоОстаток КАК Остаток ИЗ РегистрНакопления.Запасы.Остатки(&Дата) ГДЕ О.Номенклатура В (&Ключи)\";\nЗапрос.УстановитьПараметр(\"Ключи\", К);";
        let bad: Vec<String> = slips(code, Some(&root)).into_iter().map(|s| s.text).collect();
        assert_eq!(bad, ["В запросе нет таблицы с псевдонимом О", "Параметру Дата код не передаёт значение"]);
        let new = mend(code, old, Some(&root));
        assert!(new.contains("Запасы.Остатки(, Номенклатура В (&Ключи)) КАК О\";"), "{new}");
        assert!(slips(&new, Some(&root)).is_empty() && slips(old, Some(&root)).is_empty());
        // Верные запросы, где псевдонима нет или стоит имя поля.
        for q in ["ВЫБРАТЬ Номенклатура.Артикул ИЗ РегистрНакопления.Запасы.Остатки КАК О", "ВЫБРАТЬ Склады.Ссылка ИЗ Справочник.Склады", "ВЫБРАТЬ А.Ссылка КАК С ПОМЕСТИТЬ ВТ ИЗ Справочник.Склады КАК А; ВЫБРАТЬ ВТ.С ИЗ ВТ", "ВЫБРАТЬ ЗапасыОстатки.Склад ИЗ РегистрНакопления.Запасы.Остатки", "ВЫБРАТЬ 1 ИЗ Справочник.Склады КАК А ГДЕ А.Ссылка = ЗНАЧЕНИЕ(Перечисление.Статусы.Новый)"] {
            let code = format!("Запрос = Новый Запрос(\"{q}\");");
            assert_eq!(slips(&code, Some(&root)), [], "{q}");
        }
        let one = |t: &str| slips(&format!("З = Новый Запрос(\"ВЫБРАТЬ 1 ИЗ {t} КАК Т\");"), Some(&root)).into_iter().map(|s| s.text).collect::<Vec<_>>();
        assert_eq!(one("РегистрНакопления.Запас.Остатки"), ["В конфигурации нет таблицы РегистрНакопления.Запас"]);
        assert_eq!(one("РегистрНакопления.Запасы.СрезПоследних").len(), 1);
        assert!(one("РегистрНакопления.Запасы.Остатки").is_empty() && one("РегистрНакопления.").is_empty());
        // В модуле судим о методе, который делает всё сам.
        let all = "Процедура А()\nЗ = Новый Запрос(\"ВЫБРАТЬ &А, &В\");\nЗ.УстановитьПараметр(\"Б\", 1);\nЗ.УстановитьПараметр(\"В\", 1);\nР = З.Выполнить();\nКонецПроцедуры\n";
        assert_eq!(slips(all, None).into_iter().map(|s| (s.line, s.word)).collect::<Vec<_>>(), [(1, "&А".to_owned()), (2, "\"Б\"".to_owned())]);
        assert!(slips(&all.replace("Р = З", "Дополнить(Запрос);\nР = З"), None).is_empty());
        assert!(slips(&all.replace("Р = З.Выполнить()", "Возврат З"), None).is_empty());
        assert_eq!(slips("З.Текст = \"ВЫБРАТЬ &А\";\nЗ.УстановитьПараметр(\"Б\", 1);", None).len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finds_model_faults() {
        let _one = meta::tests::alone();
        let root = meta::tests::sample("faults");
        let all = |q: &str| faults(q, OneC, Some(&root));
        assert!(all("ВЫБРАТЬ О.Номенклатура, О.КоличествоОстаток КАК Остаток ИЗ РегистрНакопления.Запасы.Остатки(&Дата, ) КАК О ГДЕ О.КоличествоОстаток > 0").is_empty());
        assert!(all("ВЫБРАТЬ А.Ссылка КАК С ПОМЕСТИТЬ ВТ ИЗ Справочник.Склады КАК А; ВЫБРАТЬ ВТ.С ИЗ ВТ КАК ВТ").is_empty());
        let bad = all("ВЫБРАТЬ РегистрНакопления.1.Остаток ИЗ РегистрНакопления.Склад.Остатки КАК О ЛЕВОЕ СОЕДИНЕНИЕ Справочник.Номенклатура КАК Н ГДЕ НАЙТИ(Н.Артикул) = 1");
        for w in ["нет таблицы РегистрНакопления.Склад", "нет условия ПО", "число 1", "нет функции НАЙТИ"] {
            assert!(bad.iter().any(|b| b.contains(w)), "{w}: {bad:?}");
        }
        assert!(all("ВЫБРАТЬ Т.Склад ИЗ РегистрНакопления.Запасы.Остатки(&Дата) КАК Т ГДЕ Справочник.Склады.Наименование = &Склад")[0].contains("нельзя использовать"));
        assert!(all("ВЫБРАТЬ Справочник.Склады.Наименование ИЗ Справочник.Склады ГДЕ Справочник.Склады.Ссылка <> ЗНАЧЕНИЕ(Справочник.Склады.ПустаяСсылка)").is_empty());
        assert!(all("ВЫБРАТЬ Ц.Цена ИЗ РегистрСведений.Цены.Остатки КАК Ц")[0].contains("Есть: СрезПоследних"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
