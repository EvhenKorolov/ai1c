//! Ускорение кода по точным правилам, без модели: запрос в цикле превращается в один запрос
//! до цикла, отбор переезжает в параметры виртуальной таблицы. Если случай не похож
//! на описанный, код остаётся как был: ошибиться здесь хуже, чем не помочь.
use crate::patch;
use crate::query::{self, Dialect, Kind, Token};
use crate::translate;
use regex::Regex;

/// Переписать строки [from, to). Пустой диапазон: весь код. Второе значение: что сделано.
pub fn rewrite(code: &str, from: usize, to: usize) -> (String, Vec<String>) {
    let all: Vec<&str> = code.split('\n').collect();
    let (from, to) = if to <= from { (0, all.len()) } else { (from, to.min(all.len())) };
    let mut text = all[from..to].join("\n");
    let mut done = vec![];
    // Методы независимы: имена одного не должны мешать другому.
    let mut ends: Vec<(usize, usize)> = patch::methods(&text).iter().map(|m| (m.from, m.to)).collect();
    if ends.is_empty() {
        ends.push((0, to - from));
    }
    for (a, b) in ends.into_iter().rev() {
        let lines: Vec<&str> = text.split('\n').collect();
        let mut part = lines[a..b].join("\n");
        let moved = inward(&part);
        if moved != part {
            done.push("отбор перенесён в параметры виртуальной таблицы".to_owned());
            part = moved;
        }
        while let Some(new) = unloop(&part, code) {
            done.push("запрос выполняется один раз до цикла, в цикле поиск в готовой таблице".into());
            part = new;
        }
        text = [&lines[..a], &part.split('\n').collect::<Vec<_>>(), &lines[b..]].concat().join("\n");
    }
    done.sort();
    done.dedup();
    let new: Vec<&str> = text.split('\n').collect();
    ([&all[..from], &new, &all[to..]].concat().join("\n"), done)
}

fn inward(code: &str) -> String {
    let mut out = code.to_owned();
    for q in query::in_code(code).into_iter().rev().filter(|q| !q.joined && Dialect::guess(&q.text) == Dialect::OneC) {
        let new = translate::inward(&q.text);
        if new != q.text {
            out.replace_range(q.from..q.to, &query::literal(&new, &indent_of(&code[q.from..q.to])));
        }
    }
    out
}

fn indent_of(literal: &str) -> String {
    literal.split('\n').nth(1).unwrap_or("").chars().take_while(|c| c.is_whitespace()).collect()
}

fn word(name: &str) -> Regex {
    Regex::new(&format!(r"(?i)(^|[^\p{{L}}\p{{N}}_.]){}($|[^\p{{L}}\p{{N}}_])", regex::escape(name))).unwrap()
}

/// Свободное имя: в коде его ещё нет.
fn fresh(name: &str, code: &str) -> String {
    let low = code.to_lowercase();
    (1..).map(|i| if i == 1 { name.to_owned() } else { format!("{name}{i}") }).find(|n| !low.contains(&n.to_lowercase())).unwrap()
}

/// Вынести из цикла один запрос вида «установили ключ строки, выполнили, взяли первую запись».
fn unloop(code: &str, whole: &str) -> Option<String> {
    // Тексты запросов прячем за метку: иначе одна инструкция занимает много строк.
    let found = query::in_code(code);
    let mut flat = code.to_owned();
    for (i, q) in found.iter().enumerate().rev() {
        flat.replace_range(q.from..q.to, &format!("§{i}§"));
    }
    let lines: Vec<&str> = flat.split('\n').collect();
    let re = |s: &str| Regex::new(&format!("(?i)^\\s*{s}\\s*;?\\s*$")).unwrap();
    let id = r"([\p{L}_][\p{L}\p{N}_]*)";
    let (head, foot) = (re(&format!(r"Для\s+Каждого\s+{id}\s+Из\s+([\p{{L}}\p{{N}}_.]+)\s+Цикл")), re("КонецЦикла"));
    let open = Regex::new(r"(?i)^\s*(Для|Пока)\s").unwrap();
    let run = re(&format!(r"{id}\s*=\s*{id}\.Выполнить\(\)\.Выбрать\(\)"));
    for at in 0..lines.len() {
        let Some(h) = head.captures(lines[at]) else { continue };
        let (row, list) = (&h[1], &h[2]);
        let mut depth = 0;
        let Some(end) = (at..lines.len()).find(|i| {
            depth += open.is_match(lines[*i]) as i32 - foot.is_match(lines[*i]) as i32;
            depth == 0
        }) else { continue };
        let body = &lines[at + 1..end];
        // Вложенный цикл, прерывание и попытка меняют порядок действий.
        if body.iter().any(|l| open.is_match(l)) || body.iter().filter(|l| l.to_lowercase().contains(".выполнить")).count() != 1 {
            continue;
        }
        let Some((ran, r)) = body.iter().enumerate().find_map(|(i, l)| run.captures(l).map(|c| (i, c))) else { continue };
        let (pick, q) = (r[1].to_owned(), r[2].to_owned());
        // Инструкции с запросом стоят в самом цикле, а не внутри условия.
        let block = |l: &str| {
            let l = l.trim_start().to_lowercase();
            (l.starts_with("если ") || l.starts_with("попытка") || l.starts_with('#')) as i32 - (l.starts_with("конецесли") || l.starts_with("конецпопытки")) as i32
        };
        let level = |k: usize| body[..k].iter().map(|l| block(l)).sum::<i32>();
        let next = re(&format!(r"Если\s+{}\.Следующий\(\)\s+Тогда", regex::escape(&pick)));
        let Some(test) = (ran + 1..body.len()).find(|i| !body[*i].trim().is_empty()).filter(|i| next.is_match(body[*i])) else { continue };
        let Some(close) = (test + 1..body.len()).find(|k| level(*k + 1) <= level(test)) else { continue };
        let stop = (test + 1..close).find(|k| level(*k) == level(test) + 1 && body[*k].trim_start().to_lowercase().starts_with("иначе")).unwrap_or(close);
        if level(ran) != 0 {
            continue;
        }
        // Выборка нужна только внутри условия, и только её поля.
        let field = Regex::new(&format!(r"(?i)(^|[^\p{{L}}\p{{N}}_.]){}\.[\p{{L}}_][\p{{L}}\p{{N}}_]*\s*($|[^\p{{L}}\p{{N}}_(\s])", regex::escape(&pick))).unwrap();
        let uses = |l: &str| word(&pick).is_match(l);
        if lines.iter().enumerate().any(|(i, l)| {
            let k = i.wrapping_sub(at + 1);
            uses(l) && k != ran && k != test && !(k > test && k < stop && field.replace_all(l, "$1$2").split_whitespace().all(|w| !word(&pick).is_match(w)))
        }) {
            continue;
        }
        // Из чего собран запрос: внутри цикла и до него.
        let make = re(&format!(r"{}\s*=\s*Новый\s+Запрос(?:\(\s*(?:§(\d+)§)?\s*\))?", regex::escape(&q)));
        let text = re(&format!(r"{}\.Текст\s*=\s*§(\d+)§", regex::escape(&q)));
        let given = re(&format!(r#"{}\.УстановитьПараметр\(\s*"([^"]+)"\s*,\s*(.+?)\s*\)"#, regex::escape(&q)));
        // «Запрос.Текст =» и сам текст часто стоят на соседних строках.
        let split = re(&format!(r"{}\.Текст\s*=", regex::escape(&q)));
        let bare = Regex::new(r"^\s*§(\d+)§\s*;\s*$").unwrap();
        let (mut texts, mut moved, mut params, mut other) = (vec![], vec![], vec![], false);
        for (i, l) in lines.iter().enumerate().take(end) {
            if i == at + 1 + ran || !word(&q).is_match(l) {
                continue;
            }
            let inside = i > at;
            let pair = split.is_match(l).then(|| lines.get(i + 1).and_then(|n| bare.captures(n))).flatten();
            let taken = if let Some(c) = make.captures(l) {
                texts.extend(c.get(1).and_then(|n| n.as_str().parse::<usize>().ok()));
                1
            } else if let Some(c) = text.captures(l).or(pair) {
                texts.extend(c[1].parse::<usize>().ok());
                1 + !text.is_match(l) as usize
            } else if let Some(c) = given.captures(l) {
                params.push((c[1].to_owned(), c[2].to_owned(), inside));
                1
            } else {
                other = true;
                0
            };
            if inside {
                if i - at - 1 > ran || level(i - at - 1) != 0 {
                    other = true;
                }
                moved.extend(i..i + taken);
            }
        }
        let ([source], false) = (&texts[..], other || lines[end..].iter().any(|l| word(&q).is_match(l))) else { continue };
        // Ключ: единственный параметр, который берётся из строки цикла.
        let mine = Regex::new(&format!(r"(?i)^{}\.([\p{{L}}_][\p{{L}}\p{{N}}_]*)$", regex::escape(row))).unwrap();
        let (keys, rest): (Vec<_>, Vec<_>) = params.iter().partition(|p| word(row).is_match(&p.1));
        let [key] = &keys[..] else { continue };
        if !key.2 || !mine.is_match(&key.1) {
            continue;
        }
        let set = Regex::new(&format!(r"(?i)^\s*{id}\s*=")).unwrap();
        let assigned: Vec<String> = body.iter().filter_map(|l| set.captures(l).map(|c| c[1].to_owned())).collect();
        if rest.iter().any(|p| p.2 && (p.1.contains('(') || assigned.iter().any(|a| word(a).is_match(&p.1)))) || assigned.iter().any(|a| a.eq_ignore_ascii_case(row) || word(a).is_match(list)) {
            continue;
        }
        let Some((new_text, column)) = by_list(&found[*source].text, &key.0) else { continue };
        // Собираем: ключи, один запрос, индекс, цикл с поиском.
        let tab: String = lines[at].chars().take_while(|c| c.is_whitespace()).collect();
        let (keys_, data, hit) = (fresh("КлючиПоиска", whole), fresh("ДанныеЗапроса", whole), fresh("НайденнаяСтрока", whole));
        let literal = query::literal(&new_text, &format!("{tab}"));
        let mut out: Vec<String> = vec![];
        for (i, l) in lines.iter().enumerate() {
            let k = i.wrapping_sub(at + 1);
            if i == at {
                out.push(format!("{tab}{keys_} = Новый Массив;"));
                out.push(format!("{tab}Для Каждого {row} Из {list} Цикл"));
                out.push(format!("{tab}\t{keys_}.Добавить({});", key.1));
                out.push(format!("{tab}КонецЦикла;"));
                out.push(String::new());
                for m in &moved {
                    let t = lines[*m].trim();
                    out.push(match given.captures(lines[*m]) {
                        Some(c) if c[1] == key.0 => format!("{tab}{q}.УстановитьПараметр(\"{}\", {keys_});", key.0),
                        _ => format!("{tab}{t}"),
                    });
                }
                out.push(format!("{tab}{data} = {q}.Выполнить().Выгрузить();"));
                out.push(format!("{tab}{data}.Индексы.Добавить(\"{column}\");"));
                out.push(String::new());
                out.push((*l).to_owned());
            } else if moved.contains(&i) {
                continue;
            } else if i > at && i < end && k == ran {
                out.push(format!("{}{hit} = {data}.Найти({}, \"{column}\");", l.chars().take_while(|c| c.is_whitespace()).collect::<String>(), key.1));
            } else if i > at && i < end && k == test {
                out.push(format!("{}Если {hit} <> Неопределено Тогда", l.chars().take_while(|c| c.is_whitespace()).collect::<String>()));
            } else if i > at && i < end && k > test && k < stop {
                let once = word(&pick).replace_all(l, format!("${{1}}{hit}${{2}}")).into_owned();
                out.push(word(&pick).replace_all(&once, format!("${{1}}{hit}${{2}}")).into_owned());
            } else {
                out.push((*l).to_owned());
            }
        }
        let mut new = out.join("\n");
        for (i, f) in found.iter().enumerate() {
            let old = &code[f.from..f.to];
            new = new.replace(&format!("§{i}§"), if i == *source { &literal } else { old });
        }
        return Some(new);
    }
    None
}

/// Запрос по одному ключу превратить в запрос по списку. Возвращает текст и колонку с ключом.
fn by_list(text: &str, param: &str) -> Option<(String, String)> {
    let t: Vec<Token> = query::tokens(text).into_iter().filter(|x| x.kind != Kind::Comment).collect();
    let low = |i: usize| t.get(i).map_or("", |x| x.low.as_str());
    // Итоги, порядок, первые записи и ИЛИ для списка значат другое.
    if t.iter().any(|x| ["или", "не", "объединить", "первые", "сгруппировать", "упорядочить", "итоги", "имеющие", "поместить", ";", "левое", "правое", "полное", "выбор"].contains(&x.low.as_str())) || t.iter().enumerate().any(|(i, x)| ["сумма", "количество", "минимум", "максимум", "среднее"].contains(&x.low.as_str()) && low(i + 1) == "(") {
        return None;
    }
    let parsed = query::parse(text);
    let [q] = &parsed[..] else { return None };
    let [s] = &q.selects[..] else { return None };
    let source = s.sources.first().filter(|x| s.sources.len() == 1 && x.query.is_none() && !x.alias.is_empty())?;
    let mut hits = t.iter().enumerate().filter(|(_, x)| x.kind == Kind::Param && x.text[1..].to_lowercase() == param.to_lowercase());
    let (p, None) = (hits.next()?.0, hits.next()) else { return None };
    if p < 3 || low(p - 1) != "=" || t[p - 2].kind != Kind::Word {
        return None;
    }
    let dotted = low(p - 3) == ".";
    let start = if dotted { p - 4 } else { p - 2 };
    if dotted && low(start) != source.alias.to_lowercase() || low(start.checked_sub(1)?) == "." || !["и", "где", ",", "("].contains(&low(start - 1)) || !["", "и", ")", ","].contains(&low(p + 1)) {
        return None;
    }
    // Срез и остатки по каждому ключу считаются отдельно, поэтому список даёт те же строки.
    let field = &t[p - 2].text;
    let expr = format!("{}.{field}", source.alias);
    let have = s.fields.iter().find(|f| f.expr.eq_ignore_ascii_case(&expr) || f.expr.to_lowercase() == expr.to_lowercase());
    let mut out = text.to_owned();
    out.replace_range(t[p - 1].at..t[p].end(), &format!("В ({})", t[p].text));
    let column = match have {
        Some(f) if !f.name.is_empty() => f.name.clone(),
        _ => {
            if s.fields.iter().any(|f| f.name.to_lowercase() == field.to_lowercase() || f.name == "*") {
                return None;
            }
            let first = (0..t.len()).find(|i| !["выбрать", "различные", "разрешенные"].contains(&low(*i)))?;
            // Отступ как у первого поля.
            let gap = &text[t[first - 1].end()..t[first].at];
            out.insert_str(t[first].at, &format!("{expr} КАК {field},{}", if gap.contains('\n') { gap } else { " " }));
            field.clone()
        }
    };
    Some((out, column))
}

#[cfg(test)]
mod tests {
    use super::*;
    const SLOW: &str = "// Остатки\nПроцедура Заполнить(Товары, Склад) Экспорт\n\n\tДля Каждого Строка Из Товары Цикл\n\t\tЗапрос = Новый Запрос;\n\t\tЗапрос.Текст =\n\t\t\"ВЫБРАТЬ\n\t\t|\tО.КоличествоОстаток КАК Остаток\n\t\t|ИЗ\n\t\t|\tРегистрНакопления.Запасы.Остатки КАК О\n\t\t|ГДЕ\n\t\t|\tО.Номенклатура = &Номенклатура\n\t\t|\tИ О.Склад = &Склад\";\n\t\tЗапрос.УстановитьПараметр(\"Номенклатура\", Строка.Номенклатура);\n\t\tЗапрос.УстановитьПараметр(\"Склад\", Склад);\n\t\tВыборка = Запрос.Выполнить().Выбрать();\n\t\tЕсли Выборка.Следующий() Тогда\n\t\t\tСтрока.Остаток = Выборка.Остаток;\n\t\tКонецЕсли;\n\tКонецЦикла;\n\nКонецПроцедуры";

    #[test]
    fn query_leaves_the_loop() {
        let (new, done) = rewrite(SLOW, 0, 0);
        assert_eq!(done.len(), 2, "{new}");
        assert_eq!(new, "// Остатки\nПроцедура Заполнить(Товары, Склад) Экспорт\n\n\tКлючиПоиска = Новый Массив;\n\tДля Каждого Строка Из Товары Цикл\n\t\tКлючиПоиска.Добавить(Строка.Номенклатура);\n\tКонецЦикла;\n\n\tЗапрос = Новый Запрос;\n\tЗапрос.Текст =\n\t\"ВЫБРАТЬ\n\t|\tО.Номенклатура КАК Номенклатура,\n\t|\tО.КоличествоОстаток КАК Остаток\n\t|ИЗ\n\t|\tРегистрНакопления.Запасы.Остатки(, Номенклатура В (&Номенклатура) И Склад = &Склад) КАК О\";\n\tЗапрос.УстановитьПараметр(\"Номенклатура\", КлючиПоиска);\n\tЗапрос.УстановитьПараметр(\"Склад\", Склад);\n\tДанныеЗапроса = Запрос.Выполнить().Выгрузить();\n\tДанныеЗапроса.Индексы.Добавить(\"Номенклатура\");\n\n\tДля Каждого Строка Из Товары Цикл\n\t\tНайденнаяСтрока = ДанныеЗапроса.Найти(Строка.Номенклатура, \"Номенклатура\");\n\t\tЕсли НайденнаяСтрока <> Неопределено Тогда\n\t\t\tСтрока.Остаток = НайденнаяСтрока.Остаток;\n\t\tКонецЕсли;\n\tКонецЦикла;\n\nКонецПроцедуры");
        let score = |t: &str| crate::perf::report(&crate::types::Scope::new(t, &Default::default(), None, "")).score;
        assert!(score(SLOW) < score(&new) && score(&new) == 100, "{} {}", score(SLOW), score(&new));
        // Повторно менять нечего.
        assert_eq!(rewrite(&new, 0, 0), (new.clone(), vec![]));
    }

    #[test]
    fn query_made_before_the_loop() {
        let code = "Запрос = Новый Запрос(\"ВЫБРАТЬ Н.Артикул КАК Артикул ИЗ Справочник.Номенклатура КАК Н ГДЕ Н.Ссылка = &Ссылка\");\nДля Каждого Стр Из Объект.Товары Цикл\n\tЗапрос.УстановитьПараметр(\"Ссылка\", Стр.Товар);\n\tВыборка = Запрос.Выполнить().Выбрать();\n\tЕсли Выборка.Следующий() Тогда\n\t\tСтр.Артикул = Выборка.Артикул + Выборка.Артикул;\n\tИначе\n\t\tСтр.Артикул = \"\";\n\tКонецЕсли;\nКонецЦикла;";
        let (new, _) = rewrite(code, 0, 0);
        assert!(new.starts_with("Запрос = Новый Запрос(\"ВЫБРАТЬ Н.Ссылка КАК Ссылка, Н.Артикул КАК Артикул ИЗ Справочник.Номенклатура КАК Н ГДЕ Н.Ссылка В (&Ссылка)\");\nКлючиПоиска = Новый Массив;"), "{new}");
        assert!(new.contains("Стр.Артикул = НайденнаяСтрока.Артикул + НайденнаяСтрока.Артикул;\n\tИначе") && new.matches("Выполнить").count() == 1, "{new}");
    }

    #[test]
    fn unsure_cases_stay() {
        let same = |a: &str, b: &str| {
            let c = SLOW.replace(a, b);
            assert_ne!(c, SLOW, "{a}");
            assert!(!rewrite(&c, 0, 0).0.contains("КлючиПоиска"), "{b}");
        };
        same("О.КоличествоОстаток КАК Остаток", "СУММА(О.КоличествоОстаток) КАК Остаток");
        same("ВЫБРАТЬ\n", "ВЫБРАТЬ ПЕРВЫЕ 1\n");
        same("\t|\tИ О.Склад = &Склад", "\t|\tИЛИ О.Склад = &Склад");
        same("\"Склад\", Склад)", "\"Склад\", Строка.Склад)");
        same("\"Склад\", Склад)", "\"Склад\", ПолучитьСклад())");
        same("Строка.Номенклатура)", "Строка.Номенклатура.Родитель)");
        same("Если Выборка.Следующий() Тогда", "Пока Выборка.Следующий() Цикл");
        same("\t\t\tСтрока.Остаток = Выборка.Остаток;", "\t\t\tДобавить(Выборка);");
        same("\t\t\tСтрока.Остаток = Выборка.Остаток;", "\t\t\tСсылка = Выборка.Ссылка.ПолучитьОбъект();\n\t\t\tВыборка.Сбросить();");
        same("\t\tЗапрос = Новый", "\t\tЕсли Истина Тогда\n\t\tЗапрос = Новый");
    }
}
