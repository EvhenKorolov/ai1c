//! Скорость кода: что в нём обращается к базе, что повторяется в циклах, и как сделать быстрее.
//! Это разбор текста, а не замер: время работы зависит от данных.
use crate::query::{self, Dialect};
use crate::types::{K, Method, Scope};
use serde::Serialize;

/// Место, которое можно ускорить. Строка с нуля.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Advice {
    pub line: usize,
    /// 1: заметно тормозит, 2: стоит поправить, 3: совет.
    pub level: u8,
    pub code: &'static str,
    pub title: String,
    pub why: String,
    pub how: String,
    /// Готовый образец быстрого варианта.
    pub sample: String,
}

impl Advice {
    pub fn new(line: usize, level: u8, code: &'static str, title: impl Into<String>, why: impl Into<String>, how: impl Into<String>) -> Self {
        Self { line, level, code, title: title.into(), why: why.into(), how: how.into(), sample: String::new() }
    }
}

/// Обращения метода к базе.
#[derive(Clone, Debug, Serialize)]
pub struct Cost {
    pub name: String,
    pub line: usize,
    pub end_line: usize,
    /// Сколько раз в тексте метода стоит обращение к базе вне циклов.
    pub once: usize,
    /// Обращения внутри циклов: выполняются на каждом шаге.
    pub looped: usize,
    /// Наибольшая вложенность циклов.
    pub depth: usize,
    /// «1 + 2×N».
    pub formula: String,
    pub score: u8,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub score: u8,
    pub methods: Vec<Cost>,
    pub list: Vec<Advice>,
}

/// Что выполняет метод: одно место в коде.
struct Hit {
    line: usize,
    depth: usize,
}

struct Loop {
    from: usize,
    to: usize,
    line: usize,
    var: String,
    over: String,
}

fn loops(s: &Scope, m: (usize, usize)) -> Vec<Loop> {
    let (mut out, mut open): (Vec<Loop>, Vec<usize>) = (vec![], vec![]);
    for i in m.0..m.1.min(s.toks.len()) {
        let t = &s.toks[i];
        if t.k != K::Word {
            continue;
        }
        match t.low.as_str() {
            "цикл" | "do" => {
                // Заголовок стоит до слова «Цикл» и выполняется один раз.
                let head = (m.0..i).rev().find(|k| s.toks[*k].k == K::Word && matches!(s.toks[*k].low.as_str(), "для" | "пока" | "for" | "while")).unwrap_or(i);
                let each = s.toks.get(head + 1).is_some_and(|t| matches!(t.low.as_str(), "каждого" | "each"));
                let raw = |a: usize, b: usize| if a < b { s.text[s.toks[a].at..s.toks[b - 1].end].to_owned() } else { String::new() };
                let (var, over) = if each { (raw(head + 2, head + 3), raw(head + 4, i)) } else { (raw(head + 1, head + 2), String::new()) };
                open.push(out.len());
                out.push(Loop { from: i, to: m.1, line: s.toks[head].line, var, over });
            }
            "конеццикла" | "enddo" => {
                if let Some(n) = open.pop() {
                    out[n].to = i;
                }
            }
            _ => {}
        }
    }
    out
}

/// Как назвать вызов, который идёт в базу.
fn database_call(low: &str) -> Option<&'static str> {
    Some(match low {
        "выполнитьпакет" => "Пакет запросов",
        "получитьобъект" => "ПолучитьОбъект()",
        "найтипокоду" | "найтипонаименованию" | "найтипореквизиту" | "найтипономеру" => "Поиск ссылки",
        "срезпоследних" | "срезпервых" | "получитьпоследнее" | "получитьпервое" => "Срез регистра",
        "остатки" | "обороты" => "Итоги регистра",
        _ => return None,
    })
}

const POINTS: [i32; 4] = [0, 25, 10, 3];

pub fn report(s: &Scope) -> Report {
    let mut r = Report::default();
    // Код вне методов это одна общая часть.
    let whole = [Method { name: String::new(), function: false, from: 0, to: s.toks.len(), body: 0, line: 0, end_line: s.toks.last().map_or(0, |t| t.line), params: vec![], directive: String::new() }];
    let methods = if s.methods.is_empty() { &whole[..] } else { &s.methods[..] };
    // Какие свои методы сами ходят в базу: вызов такого метода в цикле тоже дорог.
    let mut heavy: Vec<Vec<Hit>> = methods.iter().map(|m| direct(s, m).0).collect();
    let calls: Vec<Vec<(usize, usize)>> = methods.iter().map(|m| own_calls(s, m, methods)).collect();
    let mut deep = heavy.iter().map(|h| !h.is_empty()).collect::<Vec<_>>();
    for _ in 0..methods.len().min(12) {
        for i in 0..methods.len() {
            deep[i] |= calls[i].iter().any(|(_, k)| deep[*k]);
        }
    }
    for (i, m) in methods.iter().enumerate() {
        let (_, mut list) = direct(s, m);
        let ls = loops(s, (m.body, m.to));
        for (tok, k) in &calls[i] {
            let depth = ls.iter().filter(|l| l.from < *tok && *tok < l.to).count();
            let line = s.toks[*tok].line;
            let client = m.directive.starts_with("&наклиенте") || m.directive == "&atclient";
            let server = methods[*k].directive.starts_with("&насервере") || methods[*k].directive.starts_with("&atserver");
            if depth > 0 && client && server {
                list.push(Advice::new(line, 1, "p-server-loop", format!("{} вызывает сервер в цикле", methods[*k].name), "Каждый шаг цикла это отдельный обмен с сервером по сети.", "Передайте на сервер все данные одним вызовом и обработайте их там."));
            } else if deep[*k] {
                if depth > 0 {
                    list.push(Advice::new(line, 1, "p-call-loop", format!("{} обращается к базе и вызывается в цикле", methods[*k].name), "Внутри этого метода есть запрос, он выполнится на каждом шаге.", format!("Получите данные для всех строк одним запросом до цикла, а в {} передавайте готовое значение.", methods[*k].name)));
                }
                heavy[i].push(Hit { line, depth });
            }
        }
        for f in query::in_code(&s.text[s.toks.get(m.from).map_or(0, |t| t.at)..s.toks.get(m.to).map_or(s.text.len(), |t| t.end)]) {
            let line = s.toks.get(m.from).map_or(0, |t| t.line) + f.line;
            // Часть склеенного запроса сама по себе может быть неполной.
            if !f.joined {
                list.extend(query::advise(&f.text, Dialect::guess(&f.text)).into_iter().map(|mut a| {
                    a.line += line;
                    a
                }));
            }
        }
        list.sort_by(|a, b| a.line.cmp(&b.line).then(a.level.cmp(&b.level)));
        list.dedup_by(|a, b| a.line == b.line && a.code == b.code);
        let score = list.iter().fold(100, |n, a| n - POINTS[a.level.min(3) as usize]).max(5) as u8;
        let (once, looped) = (heavy[i].iter().filter(|h| h.depth == 0).count(), heavy[i].iter().filter(|h| h.depth > 0).count());
        let depth = (m.body..m.to.min(s.toks.len())).map(|t| ls.iter().filter(|l| l.from < t && t < l.to).count()).max().unwrap_or(0);
        if once + looped > 0 || !list.is_empty() {
            r.methods.push(Cost { name: m.name.clone(), line: m.line, end_line: m.end_line, once, looped, depth, formula: formula(&heavy[i]), score });
        }
        r.list.append(&mut list);
    }
    // Модуль настолько быстр, насколько быстр его худший метод.
    r.score = r.methods.iter().map(|m| m.score).min().unwrap_or(100);
    r.list.sort_by(|a, b| a.level.cmp(&b.level).then(a.line.cmp(&b.line)));
    r
}

fn formula(h: &[Hit]) -> String {
    let mut parts = vec![];
    for d in 0..=h.iter().map(|x| x.depth).max().unwrap_or(0) {
        let n = h.iter().filter(|x| x.depth == d).count();
        if n > 0 {
            let power = match d { 0 => String::new(), 1 => "N".into(), 2 => "N²".into(), 3 => "N³".into(), d => format!("N^{d}") };
            parts.push(if d == 0 { n.to_string() } else if n == 1 { power } else { format!("{n}×{power}") });
        }
    }
    if parts.is_empty() { "0".into() } else { parts.join(" + ") }
}

/// Вызовы своих методов: лексема и номер метода.
fn own_calls(s: &Scope, m: &Method, all: &[Method]) -> Vec<(usize, usize)> {
    (m.body..m.to.min(s.toks.len())).filter(|i| s.toks[*i].k == K::Word && s.toks.get(i + 1).is_some_and(|t| t.low == "(") && (*i == 0 || s.toks[i - 1].low != "."))
        .filter_map(|i| Some((i, all.iter().position(|x| !x.name.is_empty() && x.name.to_lowercase() == s.toks[i].low)?)))
        .collect()
}

/// Обращения к базе в самом методе и замечания к нему.
fn direct(s: &Scope, m: &Method) -> (Vec<Hit>, Vec<Advice>) {
    let (mut hits, mut list) = (vec![], vec![]);
    let ls = loops(s, (m.body, m.to));
    let inside = |i: usize| ls.iter().filter(|l| l.from < i && i < l.to).collect::<Vec<_>>();
    let t = &s.toks;
    let word = |i: usize| t.get(i).filter(|t| t.k == K::Word).map_or("", |t| t.low.as_str());
    let sign = |i: usize, c: &str| t.get(i).is_some_and(|t| t.k == K::Sign && t.low == c);
    let raw = |i: usize| t.get(i).map_or("", |t| &s.text[t.at..t.end]);
    let mut dots: Vec<(usize, String)> = vec![];
    for i in m.body..m.to.min(t.len()) {
        let around = inside(i);
        let (depth, line) = (around.len(), t[i].line);
        let method = i > 0 && sign(i - 1, ".") && sign(i + 1, "(");
        if method {
            let low = word(i);
            // Запрос узнаём по типу, а если он неизвестен, по имени переменной.
            let owner = || s.chain(start(s, i - 1), i - 1, 0).0;
            let query = low == "выполнить" && { let o = owner(); o.is("Запрос") || o.names.is_empty() && word(i - 2).contains("запрос") };
            let name = if query { Some("Запрос") } else { database_call(low) };
            // «Остатки» и «Обороты» бывают у чего угодно, проверяем владельца.
            let name = name.filter(|_| !matches!(low, "остатки" | "обороты" | "срезпоследних" | "срезпервых" | "получитьпоследнее" | "получитьпервое") || owner().names.iter().any(|n| n.starts_with("Регистр")));
            let write = matches!(low, "записать" | "удалить" | "прочитать") && owner().names.iter().any(|n| { let h = n.split('.').next().unwrap_or(""); h.ends_with("Объект") && h != "ЭтотОбъект" || h.ends_with("НаборЗаписей") || h.ends_with("МенеджерЗаписи") });
            if let Some(n) = name {
                hits.push(Hit { line, depth });
                if let Some(l) = around.last() {
                    let mut a = if query || low == "выполнитьпакет" {
                        Advice::new(line, 1, "p-query-loop", "Запрос в цикле", format!("Запрос уходит в базу на каждом шаге. Для 1000 строк это 1000 запросов вместо одного{}.", if depth > 1 { ", а циклы ещё и вложены" } else { "" }), "Соберите ключи до цикла, выполните один запрос с условием В (&Ключи), в цикле ищите в готовой таблице.")
                    } else {
                        Advice::new(line, 1, "p-read-loop", format!("{n} в цикле"), "Каждый вызов это отдельное чтение из базы.", if low == "получитьобъект" { "Если объект не записывается, получите нужные реквизиты одним запросом до цикла." } else { "Получите все нужные значения одним запросом до цикла." })
                    };
                    if query && !l.over.is_empty() {
                        a.sample = batch_sample(&l.over, &l.var, field_in_loop(s, l).as_deref().unwrap_or("Номенклатура"));
                    }
                    // Объект, который потом записывают, прочитать всё равно придётся.
                    let written = (l.from..l.to).any(|k| word(k) == "записать");
                    if !(low == "получитьобъект" && written) {
                        list.push(a);
                    }
                }
            } else if write {
                hits.push(Hit { line, depth });
                if depth > 0 && low == "записать" && !begins(s, m) {
                    list.push(Advice::new(line, 3, "p-write-loop", "Запись в цикле без транзакции", "Каждая запись открывает и закрывает свою транзакцию.", "Оберните порцию записей в НачатьТранзакцию() и ЗафиксироватьТранзакцию() с отменой при ошибке."));
                }
            } else if depth > 0 && matches!(low, "найти" | "найтистроки") {
                let o = owner();
                let table = o.is("ТаблицаЗначений") || o.names.iter().any(|n| n.contains("ТабличнаяЧасть"));
                let name = raw(i - 2).to_owned();
                let indexed = (m.body..m.to.min(t.len())).any(|k| word(k) == "индексы" && k > 1 && t[k - 2].low == name.to_lowercase());
                if table && !indexed && o.is("ТаблицаЗначений") {
                    let mut a = Advice::new(line, 2, "p-find", format!("Поиск в таблице {name} без индекса"), "На каждом шаге таблица просматривается с начала: время растёт как произведение строк.", "Добавьте индекс по полям поиска сразу после заполнения таблицы.");
                    let columns = s.args(i + 1).get(1).map(|x| raw(x.0).to_owned()).filter(|c| c.starts_with('"')).unwrap_or_else(|| "\"Номенклатура\"".into());
                    a.sample = format!("{name}.Индексы.Добавить({columns});");
                    list.push(a);
                }
            }
        }
        // Реквизит ссылки через точку читает из базы весь объект.
        if depth > 0 && i > 1 && sign(i - 1, ".") && t[i].k == K::Word && !sign(i + 1, "(") && !sign(i + 1, "=") {
            let ty = s.chain(start(s, i - 1), i - 1, 0).0;
            let low = word(i);
            if ty.is_ref() && !["ссылка", "пустая"].contains(&low) && !ty.names.iter().any(|n| n.starts_with("Перечисление")) {
                hits.push(Hit { line, depth });
                let path = s.text[t[start(s, i - 1)].at..t[i].end].to_owned();
                if !dots.iter().any(|d| d.1 == path) {
                    dots.push((line, path));
                }
            }
        }
        // Строка = Строка + ...
        if depth > 0 && t[i].k == K::Word && sign(i + 1, "=") && word(i) == word(i + 2) && sign(i + 3, "+") && (i == 0 || !sign(i - 1, ".")) && s.chain(i + 2, i + 3, 0).0.is("Строка") {
            let n = raw(i);
            let mut a = Advice::new(line, 3, "p-concat", format!("{n} наращивается в цикле"), "Каждое сложение копирует всю накопленную строку.", "Складывайте части в массив и соедините их после цикла через СтрСоединить.");
            a.sample = format!("Части = Новый Массив;\n// в цикле\nЧасти.Добавить(Часть);\n// после цикла\n{n} = СтрСоединить(Части, \"\");");
            list.push(a);
        }
        if depth > 0 && matches!(word(i), "выполнить" | "вычислить") && sign(i + 1, "(") && !sign(i.wrapping_sub(1), ".") {
            list.push(Advice::new(line, 2, "p-eval", format!("{} в цикле", raw(i)), "Код разбирается заново на каждом шаге.", "Вызовите метод напрямую или вынесите разбор из цикла."));
        }
        if depth > 0 && word(i) == "сообщить" && sign(i + 1, "(") && !sign(i.wrapping_sub(1), ".") {
            list.push(Advice::new(line, 3, "p-message", "Сообщить в цикле", "Тысячи сообщений заметно замедляют клиент.", "Соберите текст и покажите одно сообщение после цикла."));
        }
    }
    for (line, path) in dots {
        list.push(Advice::new(line, 1, "p-dot-loop", format!("{path}: чтение из базы в цикле"), "Обращение к реквизиту ссылки через точку читает из базы весь объект.", "Выберите этот реквизит сразу в запросе, который заполняет таблицу."));
    }
    // Вложенный обход двух таблиц.
    for l in &ls {
        let outer = ls.iter().filter(|o| o.from < l.from && l.to < o.to).last();
        if let Some(o) = outer
            && !l.over.is_empty() && !o.over.is_empty()
            // Обход части внешней строки это не перебор всех пар.
            && !l.over.to_lowercase().contains(&o.var.to_lowercase())
            && s.toks[l.from..l.to].iter().any(|t| t.low == "если")
        {
            list.push(Advice::new(l.line, 2, "p-nested", format!("Полный перебор {} внутри {}", l.over, o.over), "Число шагов равно произведению числа строк: 1000 на 1000 это миллион.", "Замените внутренний цикл поиском по индексу, Соответствием или соединением в запросе."));
        }
    }
    let _ = hits.iter().map(|h: &Hit| h.line).max();
    (hits, list)
}

/// Начало цепочки перед точкой `dot`.
fn start(s: &Scope, dot: usize) -> usize {
    s.chain_start(dot)
}

fn begins(s: &Scope, m: &Method) -> bool {
    s.toks[m.body..m.to.min(s.toks.len())].iter().any(|t| t.low == "начатьтранзакцию")
}

/// Поле строки цикла, по которому ищет запрос.
fn field_in_loop(s: &Scope, l: &Loop) -> Option<String> {
    let var = l.var.to_lowercase();
    (l.from..l.to).find(|i| s.toks[*i].low == "установитьпараметр").and_then(|i| (i..(i + 14).min(l.to)).find(|k| s.toks[*k].low == var && s.toks.get(k + 1).is_some_and(|t| t.low == "."))).and_then(|k| s.toks.get(k + 2)).map(|t| s.text[t.at..t.end].to_owned())
}

fn batch_sample(over: &str, var: &str, field: &str) -> String {
    format!("Запрос = Новый Запрос;\nЗапрос.Текст = \"ВЫБРАТЬ ... ГДЕ {field} В (&Ключи)\";\nЗапрос.УстановитьПараметр(\"Ключи\", {over}.ВыгрузитьКолонку(\"{field}\"));\nДанные = Запрос.Выполнить().Выгрузить();\nДанные.Индексы.Добавить(\"{field}\");\nДля Каждого {var} Из {over} Цикл\n\tНайденная = Данные.Найти({var}.{field}, \"{field}\");\n\tЕсли Найденная <> Неопределено Тогда\n\t\t// ...\n\tКонецЕсли;\nКонецЦикла;")
}

/// Просьба к модели ускорить метод: что найдено и как исправлять.
pub fn request(list: &[Advice]) -> String {
    let mut out = String::from("Сделай этот код быстрее, результат и поведение должны остаться прежними. Исправь только перечисленное:\n");
    for a in list.iter().take(6) {
        out.push_str(&format!("- {}. {}\n", a.title, a.how));
        if !a.sample.is_empty() {
            out.push_str(&format!("  Образец, имена возьми из кода:\n{}\n", a.sample));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::help::tests::small;

    fn codes(c: &str, root: Option<&std::path::Path>) -> (Vec<&'static str>, Report) {
        let h = small();
        let r = report(&Scope::new(c, &h, root, ""));
        (r.list.iter().map(|a| a.code).collect(), r)
    }

    #[test]
    fn finds_loops() {
        let (l, r) = codes("Процедура А(Товары)\n\tДля Каждого Стр Из Товары Цикл\n\t\tЗапрос = Новый Запрос(\"ВЫБРАТЬ 1\");\n\t\tЗапрос.УстановитьПараметр(\"Т\", Стр.Товар);\n\t\tВ = Запрос.Выполнить().Выбрать();\n\tКонецЦикла;\nКонецПроцедуры", None);
        assert_eq!(l, ["p-query-loop"]);
        assert!(r.list[0].sample.contains("Товары.ВыгрузитьКолонку(\"Товар\")"), "{}", r.list[0].sample);
        assert_eq!((r.list[0].line, r.methods[0].formula.as_str(), r.score), (4, "N", 75));
        // Запрос спрятан в другом методе.
        let (l, r) = codes("Функция Цена(Т)\n\tЗапрос = Новый Запрос(\"ВЫБРАТЬ 1\");\n\tВозврат Запрос.Выполнить();\nКонецФункции\nПроцедура А(Товары)\n\tДля Каждого Стр Из Товары Цикл\n\t\tСтр.Цена = Цена(Стр.Т);\n\tКонецЦикла;\nКонецПроцедуры", None);
        assert_eq!(l, ["p-call-loop"]);
        assert_eq!(r.methods.iter().map(|m| m.formula.as_str()).collect::<Vec<_>>(), ["1", "N"]);
        assert_eq!(codes("&НаСервере\nПроцедура Б(С)\nКонецПроцедуры\n&НаКлиенте\nПроцедура А()\n\tДля Н = 1 По 5 Цикл\n\t\tБ(Н);\n\tКонецЦикла;\nКонецПроцедуры", None).0, ["p-server-loop"]);
        assert!(codes("Процедура А()\n\tВ = Запрос.Выполнить().Выбрать();\n\tПока В.Следующий() Цикл\n\t\tХ = 1;\n\tКонецЦикла;\nКонецПроцедуры", None).0.is_empty());
    }

    #[test]
    fn finds_slow_collections() {
        let head = "Т = Новый ТаблицаЗначений;\n";
        let find = "Для Каждого С Из Данные Цикл\n\tХ = Т.Найти(С.А, \"Товар\");\nКонецЦикла;";
        let (l, r) = codes(&format!("{head}{find}"), None);
        assert_eq!((l, r.list[0].sample.as_str()), (vec!["p-find"], "Т.Индексы.Добавить(\"Товар\");"));
        assert!(codes(&format!("{head}Т.Индексы.Добавить(\"Товар\");\n{find}"), None).0.is_empty());
        assert_eq!(codes("Т = \"\";\nДля Н = 1 По 9 Цикл\n\tТ = Т + \"а\";\nКонецЦикла;", None).0, ["p-concat"]);
        assert!(codes("Т = 0;\nДля Н = 1 По 9 Цикл\n\tТ = Т + 1;\nКонецЦикла;", None).0.is_empty());
        assert_eq!(codes("Для Каждого А Из Т1 Цикл\nДля Каждого Б Из Т2 Цикл\nЕсли А.К = Б.К Тогда\nКонецЕсли;\nКонецЦикла;\nКонецЦикла;", None).0, ["p-nested"]);
        assert!(codes("Для Каждого А Из Т1 Цикл\nДля Каждого Б Из А.Строки Цикл\nЕсли Б.К Тогда\nКонецЕсли;\nКонецЦикла;\nКонецЦикла;", None).0.is_empty());
    }

    #[test]
    fn finds_reference_reads() {
        let _alone = crate::meta::tests::alone();
        let root = crate::meta::tests::sample("perf");
        let (l, r) = codes("Запрос = Новый Запрос(\"ВЫБРАТЬ Т.Номенклатура КАК Н ИЗ Документ.Заказ.Товары КАК Т ГДЕ Т.Ссылка = &С\");\nВ = Запрос.Выполнить().Выбрать();\nПока В.Следующий() Цикл\n\tА = В.Н.Артикул;\nКонецЦикла;", Some(&root));
        assert_eq!((l, r.methods[0].formula.as_str()), (vec!["p-dot-loop"], "1 + N"));
        assert!(r.list[0].title.starts_with("В.Н.Артикул"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
