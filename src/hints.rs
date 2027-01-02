//! Подсказки прямо в строке: имена параметров у вызова и типы переменных там, где их не видно.
use crate::types::{K, Scope, Tok};
use serde_json::{Value, json};

const LITERAL: [&str; 8] = ["истина", "ложь", "неопределено", "null", "true", "false", "undefined", "новый"];

fn col(text: &str, at: usize) -> usize {
    text[text[..at].rfind('\n').map_or(0, |i| i + 1)..at].encode_utf16().count()
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() > n { s.chars().take(n).chain(['…']).collect() } else { s.to_owned() }
}

/// По имени аргумента и так понятно, что это за параметр.
fn same(arg: &str, param: &str) -> bool {
    let w = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let (a, p) = (w(arg), w(param));
    a.contains(&p) || p.contains(&a) && a.chars().count() > 3 || a.chars().zip(p.chars()).take_while(|(x, y)| x == y).count() >= 5
}

/// Строки [from, to). Места в знаках редактора.
pub fn all(s: &Scope, from: usize, to: usize) -> Vec<Value> {
    let t = &s.toks;
    let mut out = vec![];
    let start = t.partition_point(|x| x.line < from);
    for i in start..t.len() {
        if t[i].line >= to {
            break;
        }
        if t[i].k != K::Word {
            continue;
        }
        if s.sign(i + 1, "(") && !(i > 0 && s.word(i - 1, &["процедура", "функция", "procedure", "function"])) {
            params(s, i, &mut out);
        }
        if let Some(v) = variable(s, i) {
            out.push(v);
        }
    }
    out
}

fn params(s: &Scope, i: usize, out: &mut Vec<Value>) {
    let t = &s.toks;
    let args = s.args(i + 1);
    if args.is_empty() || args.iter().all(|(a, b)| b - a != 1 && !plain(&t[*a..*b])) {
        return;
    }
    let Some(m) = s.called(i) else { return };
    // Единственный параметр понятен из имени метода.
    if m.params.len() < 2 {
        return;
    }
    for ((a, b), p) in args.iter().zip(&m.params) {
        let Some(x) = t[*a..*b].first() else { continue };
        let name = s.raw(*a);
        let show = plain(&t[*a..*b]) || b - a == 1 && x.k == K::Word && m.params.len() > 2 && !same(name, &p.name);
        if show && !p.name.is_empty() {
            out.push(json!({"line": x.line, "col": col(s.text, x.at), "text": format!("{}:", short(&p.name, 32)), "kind": "param", "tip": p.about}));
        }
    }
}

/// Значение написано прямо в вызове.
fn plain(t: &[Tok]) -> bool {
    match t {
        [x] => x.k != K::Word || LITERAL.contains(&x.low.as_str()),
        [m, x] => m.low == "-" && x.k == K::Number,
        _ => false,
    }
}

fn variable(s: &Scope, i: usize) -> Option<Value> {
    let t = &s.toks;
    let each = i > 1 && s.word(i - 1, &["каждого", "each"]);
    let set = s.sign(i + 1, "=") && (i == 0 || t[i - 1].line < t[i].line || s.sign(i - 1, ";"));
    if !each && !set {
        return None;
    }
    let m = s.method_of(i);
    let first = m.map_or(0, |m| m.from);
    // Только первое присваивание: дальше тип уже известен.
    if (first..i).any(|k| t[k].k == K::Word && t[k].low == t[i].low && !(k > 0 && s.sign(k - 1, "."))) {
        return None;
    }
    let ty = if each {
        let end = (i + 2..t.len()).find(|k| s.word(*k, &["цикл", "do"]))?;
        s.item(&s.eval(i + 2, end, 0))
    } else {
        let end = s.statement_end(i + 2);
        if s.word(i + 2, &["новый", "new"]) || plain(&t[(i + 2).min(end)..end]) {
            return None;
        }
        s.eval(i + 2, end, 0)
    };
    let text = ty.text();
    if text.is_empty() {
        return None;
    }
    Some(json!({"line": t[i].line, "col": col(s.text, t[i].end), "text": format!(": {}", short(&text, 38)), "kind": "type", "tip": text}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_params_and_types() {
        let h = crate::help::tests::small();
        let code = "Функция Курс(Валюта, Дата, Точность = 4)\n\tТ = Новый ТаблицаЗначений;\n\tС = Т.Найти(5, \"Код\");\n\tДля Каждого Х Из Т Цикл\n\tКонецЦикла;\n\tВозврат Курс(Валюта, '20260101', 2);\nКонецФункции";
        let v = all(&Scope::new(code, &h, None, ""), 0, 7);
        let at = |line: u64| v.iter().filter(|x| x["line"] == line).map(|x| x["text"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert!(at(0).is_empty() && at(1).is_empty(), "{v:?}");
        assert!(at(2).contains(&"Значение:".to_owned()) && at(2).iter().any(|t| t.contains("СтрокаТаблицыЗначений")), "{v:?}");
        assert!(at(3)[0].contains("СтрокаТаблицыЗначений"), "{v:?}");
        // Имя переменной совпало с именем параметра: повторять его незачем.
        assert_eq!(at(5), ["Дата:", "Точность:"], "{v:?}");
        assert!(all(&Scope::new(code, &h, None, ""), 0, 2).is_empty());
    }
}
