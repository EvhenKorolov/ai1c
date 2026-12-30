//! Замер времени по строкам: перед каждым оператором ставим отметку времени.
//! Номера строк не меняются, поэтому итог сразу ложится на код в редакторе.
use crate::query::{self, Kind, Token};

/// Строки, которые нужно мерить: [from, to) и тело ли это модуля.
pub struct Part {
    pub from: usize,
    pub to: usize,
    pub body: bool,
}

const SHUT: &str = "ИИ_З(ИИ_Н, ИИ_Т, 0);";

fn is(t: &Token, words: &[&str]) -> bool {
    t.kind == Kind::Word && words.contains(&t.low.as_str())
}

/// Расставить отметки. Вставки только внутри строк, переносов не добавляем.
pub fn mark(text: &str, parts: &[Part]) -> String {
    let all = query::tokens(text);
    // Строки препроцессора к операторам не относятся.
    let service: std::collections::HashSet<usize> = text.lines().enumerate().filter(|(_, l)| l.trim_start().starts_with('#')).map(|l| l.0).collect();
    let mut put: Vec<(usize, usize, String)> = vec![];
    for p in parts {
        let t: Vec<&Token> = all.iter().filter(|t| (p.from..p.to).contains(&t.line) && t.kind != Kind::Comment && !service.contains(&t.line)).collect();
        let mut i = 0;
        if !p.body {
            // Заголовок метода до закрывающей скобки и слова Экспорт.
            while i < t.len() && !is(t[i], &["процедура", "функция", "procedure", "function"]) {
                i += 1;
            }
            let mut depth = 0;
            while i < t.len() {
                match t[i].text.as_str() {
                    "(" => depth += 1,
                    ")" => depth -= 1,
                    _ => {}
                }
                i += 1;
                if depth == 0 && t[i - 1].text == ")" {
                    break;
                }
            }
            if i < t.len() && is(t[i], &["экспорт", "export"]) {
                i += 1;
            }
        }
        let (mut start, mut begun, mut back, mut loops): (bool, bool, bool, Vec<usize>) = (true, false, false, vec![]);
        while i < t.len() {
            let k = t[i];
            let named = i > 0 && t[i - 1].text == "." && t[i - 1].line + 1 >= k.line;
            let closes = !named && is(k, &["конецпроцедуры", "конецфункции", "конеццикла", "конецесли", "конецпопытки", "иначеесли", "иначе", "исключение", "endprocedure", "endfunction", "enddo", "endif", "endtry", "elsif", "else", "except"]);
            if closes || k.text == ";" {
                let mut add = String::new();
                if back {
                    add = format!("; {SHUT} Возврат ИИ_Р");
                    back = false;
                }
                if closes && is(k, &["конецпроцедуры", "конецфункции", "endprocedure", "endfunction"]) {
                    if begun {
                        add += if start && add.is_empty() { "" } else { ";" };
                        add += SHUT;
                        add.push(' ');
                    }
                    if !add.is_empty() {
                        put.push((k.at, k.at, add));
                    }
                    break;
                }
                if closes && is(k, &["конеццикла", "enddo"]) {
                    let line = loops.pop().unwrap_or(k.line);
                    if begun {
                        add += if start && add.is_empty() { "" } else { ";" };
                        add += &format!("ИИ_З(ИИ_Н, ИИ_Т, {}); ", line + 1);
                    }
                } else if closes && !add.is_empty() {
                    add.push_str("; ");
                }
                if !add.is_empty() {
                    put.push((k.at, k.at, add));
                }
                start = k.text == ";" || is(k, &["иначе", "исключение", "else", "except"]);
                i += 1;
                continue;
            }
            if !start {
                if !named && is(k, &["тогда", "цикл", "then", "do"]) {
                    start = true;
                }
                i += 1;
                continue;
            }
            if is(k, &["перем", "var"]) {
                while i < t.len() && t[i].text != ";" {
                    i += 1;
                }
                i += 1;
                continue;
            }
            if k.text == "~" {
                while i < t.len() && t[i].text != ":" {
                    i += 1;
                }
                i += 1;
                continue;
            }
            if is(k, &["попытка", "try"]) {
                i += 1;
                continue;
            }
            let mut add = if begun { String::new() } else { "ИИ_Н = 0; ИИ_Т = 0; ".to_owned() };
            begun = true;
            add += &format!("ИИ_З(ИИ_Н, ИИ_Т, {}); ", k.line + 1);
            if is(k, &["для", "пока", "for", "while"]) {
                loops.push(k.line);
            }
            let mut end = k.at;
            if is(k, &["возврат", "return"]) {
                let bare = t.get(i + 1).is_none_or(|n| n.text == ";" || n.low.starts_with("конец") || n.low.starts_with("end") || is(n, &["иначе", "иначеесли", "исключение", "else", "elsif", "except"]));
                if bare {
                    add += SHUT;
                    add.push(' ');
                } else {
                    // Время выражения относится к этой же строке.
                    add += "ИИ_Р =";
                    end = k.end();
                    back = true;
                }
            }
            put.push((k.at, end, add));
            start = false;
            i += 1;
        }
        if p.body && begun
            && let Some(l) = t.last()
        {
            put.push((l.end(), l.end(), format!("; {SHUT}")));
        }
    }
    put.sort_by_key(|p| p.0);
    let (mut out, mut at) = (String::with_capacity(text.len() * 2), 0);
    for (a, b, s) in put {
        out.push_str(&text[at..a]);
        out.push_str(&s);
        at = b;
    }
    out.push_str(&text[at..]);
    out
}

/// Счётчики и процедуры замера. `side`: директива перед каждым методом, если это модуль формы.
pub fn helpers(side: &str) -> String {
    format!(
        "{side}Процедура ИИ_З(ИИ_Было, ИИ_Начало, ИИ_Стало)
ИИ_Сейчас = ТекущаяУниверсальнаяДатаВМиллисекундах();
Если ИИ_Сч = Неопределено Тогда ИИ_Сч = Новый Соответствие; ИИ_Вр = Новый Соответствие; КонецЕсли;
Если ИИ_Было > 0 Тогда ИИ_Вр[ИИ_Было] = ИИ_Вр[ИИ_Было] + ИИ_Сейчас - ИИ_Начало; КонецЕсли;
Если ИИ_Стало > 0 Тогда
Если ИИ_Сч[ИИ_Стало] = Неопределено Тогда ИИ_Сч[ИИ_Стало] = 0; ИИ_Вр[ИИ_Стало] = 0; КонецЕсли;
ИИ_Сч[ИИ_Стало] = ИИ_Сч[ИИ_Стало] + 1;
КонецЕсли;
ИИ_Было = ИИ_Стало; ИИ_Начало = ИИ_Сейчас;
КонецПроцедуры
{side}Функция ИИ_Собрать()
ИИ_М = Новый Массив;
Если ИИ_Сч <> Неопределено Тогда
Для Каждого ИИ_С Из ИИ_Сч Цикл ИИ_М.Добавить(Новый Структура(\"line, count, ms\", ИИ_С.Ключ - 1, ИИ_С.Значение, ИИ_Вр[ИИ_С.Ключ])); КонецЦикла;
КонецЕсли;
Возврат ИИ_М;
КонецФункции"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn m(t: &str) -> String {
        mark(t, &[Part { from: 0, to: t.lines().count(), body: false }]).replace("ИИ_З(ИИ_Н, ИИ_Т, ", "#(").replace("ИИ_Н = 0; ИИ_Т = 0; ", "@")
    }

    #[test]
    fn marks_statements() {
        assert_eq!(
            m("&НаСервере\nФункция А(Б = \")\", В) Экспорт\n\tПерем Г;\n\t// слово; Возврат\n\tДля Каждого С Из Б Цикл\n\t\tГ = С.Цикл + 1\n\tКонецЦикла;\n\tЕсли Г > 1 Тогда Возврат Г * 2 КонецЕсли;\n\tВозврат;\nКонецФункции"),
            "&НаСервере\nФункция А(Б = \")\", В) Экспорт\n\tПерем Г;\n\t// слово; Возврат\n\t@#(5); Для Каждого С Из Б Цикл\n\t\t#(6); Г = С.Цикл + 1\n\t;#(5); КонецЦикла;\n\t#(8); Если Г > 1 Тогда #(8); ИИ_Р = Г * 2 ; #(0); Возврат ИИ_Р; КонецЕсли;\n\t#(9); #(0); Возврат;\n#(0); КонецФункции"
        );
        // Попытка, иначе, метка, препроцессор и строка на несколько строк.
        assert_eq!(
            m("Процедура А()\n#Если Сервер Тогда\n\tПопытка\n\t\tБ = \"раз;\n\t\t|два\";\n\tИсключение\n\t\tВ();\n\tКонецПопытки;\n#КонецЕсли\n\t~М: Если А Тогда Б(); Иначе В() КонецЕсли\nКонецПроцедуры"),
            "Процедура А()\n#Если Сервер Тогда\n\tПопытка\n\t\t@#(4); Б = \"раз;\n\t\t|два\";\n\tИсключение\n\t\t#(7); В();\n\tКонецПопытки;\n#КонецЕсли\n\t~М: #(10); Если А Тогда #(10); Б(); Иначе #(10); В() КонецЕсли\n;#(0); КонецПроцедуры"
        );
        assert_eq!(m("Процедура А()\nКонецПроцедуры"), "Процедура А()\nКонецПроцедуры");
        let b = mark("А = 1;\nБ = 2 // всё", &[Part { from: 0, to: 2, body: true }]);
        assert!(b.starts_with("ИИ_Н = 0; ИИ_Т = 0; ИИ_З(ИИ_Н, ИИ_Т, 1); А = 1;\n") && b.ends_with("Б = 2; ИИ_З(ИИ_Н, ИИ_Т, 0); // всё"), "{b}");
    }
}
