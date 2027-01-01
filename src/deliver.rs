//! Проверка перед сдачей: то, что мешает отдать код другим, а сервер проверки и подсказки об этом молчат.
use crate::query::{self, Kind};
use crate::types::{K, Scope};
use crate::{lint, perf, risk};
use serde::Serialize;
use std::collections::HashSet;

#[derive(Debug, PartialEq, Serialize)]
pub struct Row {
    /// error, slow, risk, rights, debug.
    pub group: &'static str,
    /// Строка с нуля.
    pub line: usize,
    /// 1: исправить обязательно, 2: стоит исправить, 3: на усмотрение.
    pub level: u8,
    pub text: String,
}

pub fn report(s: &Scope) -> Vec<Row> {
    let mut out = vec![];
    out.extend(lint::leftovers(s.text).into_iter().chain(lint::lost_query(s.text)).map(|(line, text)| Row { group: "error", line: line.saturating_sub(1), level: 1, text }));
    out.extend(perf::report(s).list.into_iter().filter(|a| a.level < 3).map(|a| Row { group: "slow", line: a.line, level: a.level, text: a.title.to_string() }));
    out.extend(risk::find(s).into_iter().map(|(line, level, text)| Row { group: "risk", line, level, text }));
    rights(s, &mut out);
    debug(s, &mut out);
    let mut seen = HashSet::new();
    out.retain(|r| seen.insert((r.group, r.line, r.text.clone())));
    out.sort_by_key(|r| (r.level, r.line));
    out
}

const CHECKS: &[&str] = &["праводоступа", "accessright", "рольдоступна", "isinrole", "проверитьправодоступа", "verifyaccessrights", "выполнитьпроверкуправдоступа"];

/// Запись в базу: не файл, не JSON и не текст.
fn writes(s: &Scope, i: usize) -> bool {
    if !s.word(i, &["записать", "write", "удалить", "delete", "установитьпометкуудаления", "setdeletionmark"]) || !s.sign(i + 1, "(") || i < 2 || !s.sign(i - 1, ".") {
        return false;
    }
    let deletes = s.word(i, &["удалить", "delete"]);
    let start = s.chain_start(i - 1);
    let names = s.chain(start, i - 1, 0).0.names;
    if names.is_empty() {
        // Тип неизвестен. Удалить бывает у любой коллекции, а по имени видно запись в файл.
        let low = s.toks[start].low.as_str();
        return !deletes && !["json", "xml", "текст", "файл", "поток", "html", "zip", "лог", "картин", "text", "file", "stream"].iter().any(|w| low.contains(w));
    }
    names.iter().any(|n| ["Объект.", "НаборЗаписей", "МенеджерЗаписи", "КонстантаМенеджер"].iter().any(|k| n.contains(k)))
}

fn rights(s: &Scope, out: &mut Vec<Row>) {
    let inside = |m: &crate::types::Method| m.from..m.to.min(s.toks.len());
    let asks = |i: usize| s.toks[i].k == K::Word && (CHECKS.contains(&s.toks[i].low.as_str()) || s.toks[i].low.contains("праводоступа") || s.toks[i].low.contains("естьправо"));
    // Проверка в вызывающем методе защищает и то, что он вызывает.
    let mut safe: Vec<bool> = s.methods.iter().map(|m| inside(m).any(asks)).collect();
    let calls: Vec<Vec<usize>> = s.methods.iter().map(|m| inside(m).filter(|i| s.toks[*i].k == K::Word && s.sign(i + 1, "(") && (*i == 0 || !s.sign(i - 1, "."))).filter_map(|i| s.method_named(&s.toks[i].low)).collect()).collect();
    while let Some(x) = (0..safe.len()).filter(|a| safe[*a]).flat_map(|a| &calls[a]).find(|b| !safe[**b]).copied() {
        safe[x] = true;
    }
    let whole = safe.is_empty() && (0..s.toks.len()).any(asks);
    let of = |i: usize| s.methods.iter().position(|m| inside(m).contains(&i));
    let mut told = HashSet::new();
    for i in 0..s.toks.len() {
        let m = of(i);
        if whole || m.is_some_and(|m| safe[m]) {
            continue;
        }
        let line = s.toks[i].line;
        if s.word(i, &["установитьпривилегированныйрежим", "setprivilegedmode"]) && s.sign(i + 1, "(") && s.word(i + 2, &["истина", "true"]) {
            out.push(Row { group: "rights", line, level: 1, text: "Привилегированный режим включается без проверки прав: код выполнится у любого, кто его вызовет".into() });
            told.insert(m);
        } else if writes(s, i) && told.insert(m) {
            out.push(Row { group: "rights", line, level: 2, text: format!("{} без проверки прав: у пользователя без нужной роли код остановится с ошибкой. Проверьте ПравоДоступа и объясните, чего не хватает", s.raw(i)) });
        }
    }
}

fn debug(s: &Scope, out: &mut Vec<Row>) {
    let mut add = |line: usize, level: u8, text: &str| out.push(Row { group: "debug", line, level, text: text.to_owned() });
    for i in 0..s.toks.len() {
        let t = &s.toks[i];
        let text = |i: usize| s.toks.get(i).filter(|t| t.k == K::Text).map(|t| s.text[t.at..t.end].trim_matches('"').to_owned());
        match t.k {
            K::Word if ["результаттеста", "отпечатоктеста", "хештеста"].contains(&t.low.as_str()) && s.sign(i + 1, "=") => add(t.line, 1, "В коде остался тест"),
            K::Word if s.word(i, &["сообщить", "message"]) && s.sign(i + 1, "(") && (i == 0 || !s.sign(i - 1, ".")) => {
                let lone = s.sign(i + 3, ")");
                let odd = text(i + 2).is_some_and(|x| {
                    let x = x.trim().to_lowercase();
                    lone && (x.is_empty() || !x.chars().any(char::is_alphabetic) || ["тест", "test", "отладка", "debug", "проверка", "тут", "здесь", "ок", "ok"].iter().any(|w| x == *w || x.strip_prefix(w).is_some_and(|r| !r.starts_with(char::is_alphabetic) && r.trim().chars().count() < 4)))
                });
                if odd {
                    add(t.line, 2, "Похоже на отладочное сообщение");
                } else if lone && s.toks.get(i + 2).is_some_and(|x| x.k == K::Word) && !s.word(i + 2, &["текст", "текстсообщения", "сообщение", "текстошибки", "описаниеошибки"]) {
                    add(t.line, 3, "Сообщить выводит голое значение: проверьте, не осталось ли от отладки");
                }
            }
            K::Word if s.word(i, &["если", "if"]) && s.word(i + 1, &["ложь", "false", "истина", "true"]) && s.word(i + 2, &["тогда", "then"]) => add(t.line, 2, "Условие всегда одно и то же: похоже, код отключили на время отладки"),
            K::Word if s.word(i, &["уникальныйидентификатор", "uuid"]) && s.sign(i + 1, "(") && text(i + 2).is_some_and(|x| x.len() == 36) => add(t.line, 2, "Идентификатор записан в коде: ссылка по нему есть только в одной базе"),
            K::Text => {
                let low = s.text[t.at..t.end].trim_matches('"').to_lowercase();
                let disk = low.get(1..3) == Some(":\\") && low.starts_with(|c: char| c.is_ascii_alphabetic());
                if disk {
                    add(t.line, 2, "Путь к папке на одном компьютере: у других его не будет");
                } else if low.contains("localhost") || low.contains("127.0.0.1") {
                    add(t.line, 2, "Адрес этого компьютера: у других по нему ничего нет");
                }
            }
            _ => {}
        }
    }
    // Комментарии: пометки самому себе и отключённый код.
    let (mut run, mut last) = (vec![], usize::MAX);
    let close = |run: &mut Vec<usize>, out: &mut Vec<Row>| {
        if run.len() >= 3 {
            out.push(Row { group: "debug", line: run[0], level: 3, text: format!("Отключённый код в комментариях, строк: {}", run.len()) });
        }
        run.clear();
    };
    let mut notes = vec![];
    for c in query::tokens(s.text).iter().filter(|t| t.kind == Kind::Comment) {
        let body = c.text.trim_start_matches('/').trim();
        let low = body.to_lowercase();
        if ["todo", "fixme", "xxx", "hack"].iter().any(|w| low.split(|c: char| !c.is_alphanumeric()).any(|x| x == *w)) || ["доделать", "отладк", "временно", "убрать", "не забыть", "удалить перед"].iter().any(|w| low.contains(w)) {
            notes.push((c.line, 2, format!("Пометка на потом: «{}»", body.chars().take(80).collect::<String>())));
        }
        let code = body.ends_with(';') || ["если ", "для ", "пока ", "конецесли", "конеццикла", "попытка", "исключение", "иначе"].iter().any(|w| low.starts_with(w)) && !body.ends_with('.');
        if code && (last == usize::MAX || c.line == last + 1) {
            run.push(c.line);
        } else {
            close(&mut run, out);
            if code {
                run.push(c.line);
            }
        }
        last = c.line;
    }
    close(&mut run, out);
    out.extend(notes.into_iter().map(|(line, level, text)| Row { group: "debug", line, level, text }));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rows(code: &str) -> Vec<(&'static str, usize, u8)> {
        let help = crate::help::Help::default();
        report(&Scope::new(code, &help, None, "")).into_iter().filter(|r| matches!(r.group, "rights" | "debug")).map(|r| (r.group, r.line + 1, r.level)).collect()
    }

    #[test]
    fn finds_writes_without_rights() {
        let code = "Процедура А(Д)\n\tД.Записать();\nКонецПроцедуры\nПроцедура Б(Д)\n\tЕсли ПравоДоступа(\"Изменение\", М) Тогда\n\t\tВ(Д);\n\tКонецЕсли;\nКонецПроцедуры\nПроцедура В(Д)\n\tД.Записать();\nКонецПроцедуры\nПроцедура Г(ЗаписьТекста, Список)\n\tЗаписьТекста.Записать(1);\n\tСписок.Удалить(0);\nКонецПроцедуры\nПроцедура Е()\n\tУстановитьПривилегированныйРежим(Истина);\nКонецПроцедуры";
        assert_eq!(rows(code), [("rights", 17, 1), ("rights", 2, 2)]);
    }
    #[test]
    fn finds_traces_of_debugging() {
        let code = "Сообщить(\"тест 1\");\nСообщить(\"Документ проведён\");\nСообщить(Сч);\n// TODO проверить\n// А = 1;\n// Б = 2;\n// В = 3;\nЕсли Ложь Тогда\nКонецЕсли;\nП = \"C:\\Temp\\1.txt\";\nТ = \"Тестовый контур\"; // обычное пояснение\n";
        assert_eq!(rows(code), [("debug", 1, 2), ("debug", 4, 2), ("debug", 8, 2), ("debug", 10, 2), ("debug", 3, 3), ("debug", 5, 3)]);
    }
}
