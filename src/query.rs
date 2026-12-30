//! Тексты запросов: язык запросов 1С и SQL разных СУБД. Структура, оформление,
//! замечания по скорости, перенос между кодом модуля и отдельным редактором.
use crate::perf::Advice;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dialect {
    #[serde(rename = "1c")]
    OneC,
    MsSql,
    MySql,
    Postgres,
    Oracle,
    Sqlite,
}
use Dialect::*;

impl Dialect {
    pub fn title(self) -> &'static str {
        match self {
            OneC => "язык запросов 1С",
            MsSql => "Microsoft SQL Server (T-SQL)",
            MySql => "MySQL",
            Postgres => "PostgreSQL",
            Oracle => "Oracle",
            Sqlite => "SQLite",
        }
    }

    /// Узнать СУБД по тексту. Общий SQL считаем за T-SQL: с ним 1С встречается чаще всего.
    pub fn guess(text: &str) -> Dialect {
        let t = tokens(text);
        let has = |w: &[&str]| t.iter().any(|t| t.kind == Kind::Word && w.contains(&t.low.as_str()));
        let sym = |s: &str| t.iter().any(|t| t.text == s);
        if has(&["выбрать", "уничтожить", "выразить", "поместить"]) || t.iter().any(|t| t.kind == Kind::Param && t.text.starts_with('&')) {
            OneC
        } else if sym("`") || t.iter().any(|t| t.text.starts_with('`')) || has(&["ifnull", "group_concat", "auto_increment", "straight_join"]) {
            MySql
        } else if has(&["rownum", "nvl", "sysdate", "dual", "decode"]) {
            Oracle
        } else if sym("::") || has(&["ilike", "returning", "string_agg", "generate_series", "to_char", "lateral"]) {
            Postgres
        } else if has(&["top", "nolock", "getdate", "isnull", "dateadd", "datediff", "nvarchar", "apply"]) || t.iter().any(|t| t.text.starts_with('[') && t.kind == Kind::Word || t.text.starts_with('#')) {
            MsSql
        } else if has(&["sqlite_master", "strftime", "autoincrement"]) {
            Sqlite
        } else if has(&["limit"]) {
            MySql
        } else {
            MsSql
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Word,
    Number,
    Text,
    Param,
    Sign,
    Comment,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: Kind,
    pub text: String,
    pub low: String,
    pub at: usize,
    pub line: usize,
}

impl Token {
    pub fn end(&self) -> usize {
        self.at + self.text.len()
    }
    fn is(&self, words: &[&str]) -> bool {
        self.kind == Kind::Word && words.contains(&self.low.as_str())
    }
    fn sign(&self, s: &str) -> bool {
        self.kind == Kind::Sign && self.text == s
    }
}

pub fn tokens(text: &str) -> Vec<Token> {
    let c: Vec<(usize, char)> = text.char_indices().collect();
    let at = |i: usize| c.get(i).map_or(text.len(), |x| x.0);
    let ch = |i: usize| c.get(i).map_or('\0', |x| x.1);
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let (mut out, mut i, mut line): (Vec<Token>, usize, usize) = (vec![], 0, 0);
    while i < c.len() {
        let (from, a) = (i, ch(i));
        if a == '\n' {
            line += 1;
        }
        if a.is_whitespace() || a == '\u{feff}' {
            i += 1;
            continue;
        }
        let kind = if a == '/' && ch(i + 1) == '/' || a == '-' && ch(i + 1) == '-' {
            while i < c.len() && ch(i) != '\n' {
                i += 1;
            }
            Kind::Comment
        } else if a == '/' && ch(i + 1) == '*' {
            i += 2;
            while i < c.len() && !(ch(i) == '*' && ch(i + 1) == '/') {
                i += 1;
            }
            i = (i + 2).min(c.len());
            Kind::Comment
        } else if a == '"' || a == '\'' || a == '`' || a == '[' && (word(ch(i + 1)) && !ch(i + 1).is_numeric()) {
            let close = if a == '[' { ']' } else { a };
            i += 1;
            while i < c.len() {
                if ch(i) == close {
                    if a != '[' && ch(i + 1) == close {
                        i += 1;
                    } else {
                        break;
                    }
                }
                i += 1;
            }
            i = (i + 1).min(c.len());
            // Имена в кавычках бывают в SQL, в языке 1С кавычки это строка.
            if a == '`' || a == '[' { Kind::Word } else { Kind::Text }
        } else if a.is_numeric() {
            while word(ch(i)) || ch(i) == '.' && ch(i + 1).is_numeric() {
                i += 1;
            }
            Kind::Number
        } else if matches!(a, '&' | '@' | '#') && (word(ch(i + 1)) || ch(i + 1) == a) || a == ':' && word(ch(i + 1)) && (from == 0 || ch(from - 1) != ':') || a == '$' && ch(i + 1).is_numeric() {
            i += 1;
            while word(ch(i)) || ch(i) == a {
                i += 1;
            }
            if a == '#' { Kind::Word } else { Kind::Param }
        } else if a == '?' {
            i += 1;
            Kind::Param
        } else if word(a) {
            while word(ch(i)) {
                i += 1;
            }
            Kind::Word
        } else {
            i += 1;
            if matches!((a, ch(i)), ('<', '>' | '=') | ('>', '=') | ('!', '=') | (':', ':') | ('|', '|')) {
                i += 1;
            }
            Kind::Sign
        };
        let t = &text[at(from)..at(i)];
        out.push(Token { kind, text: t.to_owned(), low: t.to_lowercase(), at: at(from), line });
        line += t.matches('\n').count();
    }
    out
}

// ---------- структура ----------
#[derive(Clone, Debug, Default, Serialize)]
pub struct Field {
    pub name: String,
    pub expr: String,
    pub line: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Source {
    /// Имя таблицы. Пусто: вложенный запрос.
    pub table: String,
    pub alias: String,
    /// Параметры виртуальной таблицы.
    pub args: Vec<String>,
    pub called: bool,
    pub join: String,
    pub on: String,
    pub query: Option<Box<Query>>,
    pub line: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Select {
    pub fields: Vec<Field>,
    pub sources: Vec<Source>,
    pub filter: String,
    pub group: String,
    pub having: String,
    /// Запросы внутри условий и выражений.
    pub inner: Vec<Query>,
    pub all: bool,
    pub top: bool,
    pub distinct: bool,
    pub line: usize,
    #[serde(skip)]
    pub filter_line: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Query {
    /// Имя временной таблицы, куда попадёт результат.
    pub temp: String,
    pub drops: String,
    pub selects: Vec<Select>,
    pub order: String,
    pub totals: String,
    pub index: String,
    pub limit: bool,
    pub line: usize,
    pub end_line: usize,
    pub from: usize,
    pub to: usize,
    /// Не выборка: insert, update и подобное.
    pub verb: String,
}

const SELECT: &[&str] = &["выбрать", "select"];
const INTO: &[&str] = &["поместить", "into"];
const FROM: &[&str] = &["из", "from"];
const WHERE: &[&str] = &["где", "where"];
const GROUP: &[&str] = &["сгруппировать", "group"];
const HAVING: &[&str] = &["имеющие", "having"];
const ORDER: &[&str] = &["упорядочить", "order"];
const TOTALS: &[&str] = &["итоги", "totals"];
const INDEX: &[&str] = &["индексировать", "index"];
const UNION: &[&str] = &["объединить", "union", "except", "intersect"];
const JOIN: &[&str] = &["соединение", "join"];
const SIDE: &[&str] = &["левое", "правое", "полное", "внутреннее", "внешнее", "left", "right", "full", "inner", "outer", "cross", "natural"];
const ON: &[&str] = &["по", "on"];
const AS: &[&str] = &["как", "as"];
const LIMIT: &[&str] = &["limit", "offset", "fetch"];
const TAIL: &[&str] = &["автоупорядочивание", "autoorder", "option", "returning"];

/// Глубина скобок перед каждой лексемой.
fn depths(t: &[Token]) -> Vec<usize> {
    let mut d = 0usize;
    t.iter()
        .map(|x| {
            if x.sign(")") {
                d = d.saturating_sub(1);
            }
            let now = d;
            if x.sign("(") {
                d += 1;
            }
            now
        })
        .collect()
}

/// Слово это ключевое слово, а не поле после точки и не псевдоним после КАК.
fn free(t: &[Token], i: usize) -> bool {
    i == 0 || !t[i - 1].sign(".") && !t[i - 1].is(AS)
}

fn join_text(t: &[Token]) -> String {
    let mut out = String::new();
    for (i, x) in t.iter().enumerate() {
        let tight = i == 0 || x.sign(".") || x.sign(",") || x.sign(")") || x.sign("::") || t[i - 1].sign(".") || t[i - 1].sign("(") || t[i - 1].sign("::") || x.sign("(") && t[i - 1].kind == Kind::Word && !t[i - 1].is(&["в", "in", "и", "или", "не", "and", "or", "not", "когда", "тогда", "иначе", "when", "then", "else", "между", "between", "как", "as", "по", "on", "exists", "существует"]);
        if !tight {
            out.push(' ');
        }
        out.push_str(&x.text);
    }
    out
}

fn split<'a>(t: &'a [Token], sign: &str) -> Vec<&'a [Token]> {
    let d = depths(t);
    let mut out = vec![];
    let mut from = 0;
    for i in 0..t.len() {
        if d[i] == 0 && t[i].sign(sign) {
            out.push(&t[from..i]);
            from = i + 1;
        }
    }
    out.push(&t[from..]);
    out
}

/// Запросы в скобках внутри выражений.
fn inner(t: &[Token]) -> Vec<Query> {
    let (mut out, mut i) = (vec![], 0);
    while i + 1 < t.len() {
        if t[i].sign("(") && t[i + 1].is(SELECT) {
            let end = close(t, i);
            out.push(query(&t[i + 1..end]));
            i = end;
        }
        i += 1;
    }
    out
}

fn close(t: &[Token], open: usize) -> usize {
    let mut d = 0;
    for (i, x) in t.iter().enumerate().skip(open) {
        d += x.sign("(") as i32 - x.sign(")") as i32;
        if d == 0 {
            return i;
        }
    }
    t.len()
}

fn field(t: &[Token]) -> Option<Field> {
    let first = t.first()?;
    let d = depths(t);
    let at = (0..t.len()).rev().find(|i| d[*i] == 0 && t[*i].is(AS));
    let last = t.last()?;
    // Псевдоним без КАК: слово сразу после выражения.
    let bare = t.len() > 1 && last.kind == Kind::Word && !last.is(&["конец", "end", "null", "истина", "ложь"]) && { let p = &t[t.len() - 2]; p.sign(")") || p.kind == Kind::Word && !p.is(AS) && !p.is(&["не", "not", "и", "или", "and", "or"]) || p.kind == Kind::Number || p.kind == Kind::Text };
    let (expr, name) = match at {
        Some(i) if i + 1 < t.len() => (&t[..i], t[i + 1].text.clone()),
        Some(i) => (&t[..i], String::new()),
        None if bare => (&t[..t.len() - 1], last.text.clone()),
        None => {
            // Поле без псевдонима: 1С склеивает путь без первой части.
            let path: Vec<&str> = t.iter().filter(|x| x.kind == Kind::Word).map(|x| x.text.as_str()).collect();
            let simple = t.iter().all(|x| x.kind == Kind::Word || x.sign("."));
            (t, if simple { if path.len() > 1 { path[1..].concat() } else { path.concat() } } else if last.sign("*") { "*".into() } else { String::new() })
        }
    };
    Some(Field { name: name.trim_matches(['`', '"', '[', ']']).to_owned(), expr: join_text(expr), line: first.line })
}

fn source(t: &[Token], join: String) -> Source {
    let mut s = Source { join, line: t.first().map_or(0, |x| x.line), ..Default::default() };
    let d = depths(t);
    let on = (0..t.len()).find(|i| d[*i] == 0 && t[*i].is(ON) && free(t, *i)).unwrap_or(t.len());
    s.on = join_text(t.get(on + 1..).unwrap_or(&[]));
    let t = &t[..on];
    let mut i = 0;
    if t.first().is_some_and(|x| x.sign("(")) {
        let end = close(t, 0);
        s.query = Some(Box::new(query(&t[1..end.max(1)])));
        i = end + 1;
    } else {
        while i < t.len() && (t[i].kind == Kind::Word && (i == 0 || t[i - 1].sign(".")) || t[i].kind == Kind::Param && i == 0 || t[i].sign(".") || t[i].kind == Kind::Text && (i == 0 || t[i - 1].sign("."))) {
            s.table.push_str(&t[i].text);
            i += 1;
        }
        if t.get(i).is_some_and(|x| x.sign("(")) {
            let end = close(t, i);
            s.called = true;
            s.args = split(&t[(i + 1).min(end)..end], ",").iter().map(|a| join_text(a)).collect();
            i = end + 1;
        }
    }
    let rest = t.get(i..).unwrap_or(&[]);
    s.alias = match rest {
        [a, b, ..] if a.is(AS) => b.text.clone(),
        [a, ..] if a.kind == Kind::Word && !a.is(AS) && !a.is(&["with"]) => a.text.clone(),
        _ => String::new(),
    };
    s
}

/// Часть запроса между двумя ключевыми словами.
fn clause<'a>(t: &'a [Token], marks: &[(usize, &'static str)], name: &str) -> &'a [Token] {
    let Some(p) = marks.iter().position(|m| m.1 == name) else { return &[] };
    let from = marks[p].0 + 1;
    let to = marks.get(p + 1).map_or(t.len(), |m| m.0);
    &t[from.min(to)..to]
}

fn marks(t: &[Token]) -> Vec<(usize, &'static str)> {
    let d = depths(t);
    let names: [(&[&str], &str); 11] = [(SELECT, "select"), (INTO, "into"), (FROM, "from"), (WHERE, "where"), (GROUP, "group"), (HAVING, "having"), (ORDER, "order"), (TOTALS, "totals"), (INDEX, "index"), (LIMIT, "limit"), (TAIL, "tail")];
    (0..t.len()).filter(|i| d[*i] == 0 && t[*i].kind == Kind::Word && free(t, *i)).filter_map(|i| names.iter().find(|n| t[i].is(n.0)).map(|n| (i, n.1))).collect()
}

/// «ПО» после УПОРЯДОЧИТЬ, СГРУППИРОВАТЬ, ИНДЕКСИРОВАТЬ в текст не нужно.
fn list(t: &[Token]) -> String {
    let t = if t.first().is_some_and(|x| x.is(&["по", "by"])) { &t[1..] } else { t };
    join_text(t)
}

fn select(t: &[Token], all: bool) -> Select {
    let m = marks(t);
    let mut s = Select { all, line: t.first().map_or(0, |x| x.line), ..Default::default() };
    let mut f = clause(t, &m, "select");
    while let Some(x) = f.first() {
        if x.is(&["разрешенные", "allowed", "all"]) {
            f = &f[1..];
        } else if x.is(&["различные", "distinct"]) {
            s.distinct = true;
            f = &f[1..];
        } else if x.is(&["первые", "top"]) {
            s.top = true;
            f = &f[1..];
            f = if f.first().is_some_and(|x| x.sign("(")) { &f[(close(f, 0) + 1).min(f.len())..] } else { f.get(1..).unwrap_or(&[]) };
        } else {
            break;
        }
    }
    s.inner.extend(inner(f));
    s.fields = split(f, ",").into_iter().filter_map(field).collect();
    let from = clause(t, &m, "from");
    let d = depths(from);
    let (mut at, mut join) = (0, String::new());
    let mut i = 0;
    while i < from.len() {
        if d[i] == 0 && (from[i].sign(",") || (from[i].is(JOIN) || from[i].is(&["apply", "straight_join"])) && free(from, i)) {
            let mut end = i;
            while end > at && from[end - 1].is(SIDE) && !from[i].sign(",") {
                end -= 1;
            }
            if end > at {
                s.inner.extend(inner(&from[(at..end).find(|k| d[*k] == 0 && from[*k].is(ON)).unwrap_or(end)..end]));
                s.sources.push(source(&from[at..end], std::mem::take(&mut join)));
            }
            join = if from[i].sign(",") { ",".into() } else { from[end..=i].iter().map(|x| x.text.to_uppercase()).collect::<Vec<_>>().join(" ") };
            at = i + 1;
        }
        i += 1;
    }
    if at < from.len() {
        s.inner.extend(inner(&from[(at..from.len()).find(|k| d[*k] == 0 && from[*k].is(ON)).unwrap_or(from.len())..]));
        s.sources.push(source(&from[at..], join));
    }
    let w = clause(t, &m, "where");
    s.inner.extend(inner(w));
    s.filter = join_text(w);
    s.filter_line = w.first().map_or(s.line, |x| x.line);
    s.group = list(clause(t, &m, "group"));
    s.having = join_text(clause(t, &m, "having"));
    s
}

fn query(t: &[Token]) -> Query {
    let mut q = Query { line: t.first().map_or(0, |x| x.line), end_line: t.last().map_or(0, |x| x.line + x.text.matches('\n').count()), from: t.first().map_or(0, |x| x.at), to: t.last().map_or(0, Token::end), ..Default::default() };
    let Some(first) = t.first() else { return q };
    if first.is(&["уничтожить", "drop"]) {
        q.drops = t.iter().skip(1).filter(|x| !x.is(&["table", "if", "exists"])).map(|x| x.text.as_str()).collect::<Vec<_>>().join("");
        return q;
    }
    if !first.is(SELECT) && !first.sign("(") {
        q.verb = first.text.to_uppercase();
    }
    let d = depths(t);
    let (mut from, mut all) = (0, false);
    for i in 0..=t.len() {
        if i == t.len() || d[i] == 0 && t[i].is(UNION) && free(t, i) {
            q.selects.push(select(&t[from.min(i)..i], all));
            all = t.get(i + 1).is_some_and(|x| x.is(&["все", "all"]));
            from = i + 1 + all as usize;
        }
    }
    // Порядок, итоги и индекс относятся ко всему запросу, стоят они после последней части.
    let m = marks(t);
    if let Some(x) = clause(t, &m, "into").first() {
        q.temp = x.text.clone();
    }
    q.order = list(clause(t, &m, "order"));
    q.totals = join_text(clause(t, &m, "totals"));
    q.index = list(clause(t, &m, "index"));
    q.limit = m.iter().any(|x| x.1 == "limit");
    q
}

/// Все запросы пакета.
pub fn parse(text: &str) -> Vec<Query> {
    let t: Vec<Token> = tokens(text).into_iter().filter(|x| x.kind != Kind::Comment).collect();
    let mut out = vec![];
    for part in split(&t, ";") {
        let mut part = part;
        // WITH имя AS (запрос), ...: имена работают как временные таблицы.
        if part.first().is_some_and(|x| x.is(&["with"])) {
            let mut i = 1 + part.get(1).is_some_and(|x| x.is(&["recursive"])) as usize;
            while let Some(name) = part.get(i) {
                let Some(open) = (i..part.len()).find(|k| part[*k].sign("(") && part.get(k + 1).is_some_and(|x| x.is(SELECT))) else { break };
                let end = close(part, open);
                let mut q = query(&part[open + 1..end]);
                q.temp = name.text.clone();
                out.push(q);
                i = end + 1;
                if !part.get(i).is_some_and(|x| x.sign(",")) {
                    break;
                }
                i += 1;
            }
            part = part.get(i..).unwrap_or(&[]);
        }
        if !part.is_empty() {
            out.push(query(part));
        }
    }
    out
}

/// Имена параметров по порядку, без повторов.
pub fn params(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in tokens(text).iter().filter(|t| t.kind == Kind::Param && t.text != "?" && !t.text.starts_with("@@")) {
        let n = t.text.trim_start_matches(['&', '@', ':', '$']).to_owned();
        if !out.iter().any(|o| o.to_lowercase() == n.to_lowercase()) {
            out.push(n);
        }
    }
    out
}

/// Обойти все вложенные запросы.
pub fn walk<'a>(q: &'a Query, f: &mut impl FnMut(&'a Query)) {
    f(q);
    for s in &q.selects {
        s.sources.iter().filter_map(|s| s.query.as_deref()).chain(&s.inner).for_each(|q| walk(q, f));
    }
}

// ---------- оформление ----------
/// Разложить запрос по строкам, как это делает конструктор 1С.
pub fn format(text: &str, dialect: Dialect) -> String {
    let t = tokens(text);
    let solid: Vec<Token> = t.iter().filter(|x| x.kind != Kind::Comment).cloned().collect();
    let mut open = 0i32;
    // Непарные скобки: переставить строки можно, но лучше не гадать.
    for x in &solid {
        open += x.sign("(") as i32 - x.sign(")") as i32;
        if open < 0 {
            return text.to_owned();
        }
    }
    if open != 0 {
        return text.to_owned();
    }
    let keys: Vec<&str> = [SELECT, INTO, FROM, WHERE, GROUP, HAVING, ORDER, TOTALS, INDEX, UNION, JOIN, SIDE, ON, AS, LIMIT, TAIL].concat().into_iter()
        .chain(["разрешенные", "различные", "первые", "все", "и", "или", "не", "в", "иерархии", "между", "подобно", "есть", "null", "выбор", "когда", "тогда", "иначе", "конец", "убыв", "возр", "общие", "сумма", "количество", "максимум", "минимум", "среднее", "выразить", "естьnull", "distinct", "top", "all", "and", "or", "not", "in", "between", "like", "is", "case", "when", "then", "else", "end", "asc", "desc", "by", "sum", "count", "max", "min", "avg", "cast", "with", "exists", "insert", "update", "delete", "set", "values", "drop", "table", "уничтожить", "ссылка"])
        .collect();
    // У каждой скобки свой отступ: внутри запроса строки сдвинуты, внутри выражения идут подряд.
    struct Level { tabs: usize, query: bool, part: &'static str, cases: usize }
    let mut stack = vec![Level { tabs: 0, query: true, part: "", cases: 0 }];
    let (mut out, mut line): (String, String) = (String::new(), String::new());
    fn flush(out: &mut String, line: &mut String, tabs: usize) {
        if !line.trim().is_empty() {
            out.push_str(line.trim_end());
            out.push('\n');
        }
        *line = "\t".repeat(tabs);
    }
    let mut last: Option<Token> = None;
    for (i, x) in t.iter().enumerate() {
        let next = t[i + 1..].iter().find(|x| x.kind != Kind::Comment);
        let top = stack.last().unwrap();
        let (tabs, in_query, cases) = (top.tabs, top.query, top.cases);
        if x.kind == Kind::Comment {
            // Черту между запросами пакета ставим сами.
            if x.text.trim_matches('/').is_empty() {
                continue;
            }
            if last.as_ref().is_some_and(|l| l.line == x.line) { line.push(' ') } else { flush(&mut out, &mut line, tabs + 1) }
            line.push_str(&x.text);
            let part = tabs + !stack.last().unwrap().part.is_empty() as usize;
            flush(&mut out, &mut line, part);
            last = Some(x.clone());
            continue;
        }
        let key = x.kind == Kind::Word && keys.contains(&x.low.as_str()) && !last.as_ref().is_some_and(|l| l.sign(".") || l.is(AS)) && !next.is_some_and(|n| n.sign("."));
        let word = if key && !x.is(&["ссылка"]) { x.text.to_uppercase() } else { x.text.clone() };
        let mut glued = false;
        if in_query && key {
            let head = |s: &str| -> &'static str { if SELECT.contains(&s) { "select" } else if FROM.contains(&s) { "from" } else if WHERE.contains(&s) || HAVING.contains(&s) { "where" } else { "list" } };
            let l = x.low.as_str();
            let starts = [SELECT, FROM, WHERE, GROUP, HAVING, ORDER, INDEX, TOTALS, LIMIT, TAIL].iter().any(|g| g.contains(&l));
            let part = stack.last().unwrap().part;
            if UNION.contains(&l) {
                flush(&mut out, &mut line, 0);
                out.push('\n');
                line = "\t".repeat(tabs) + &word;
                stack.last_mut().unwrap().part = "union";
                last = Some(x.clone());
                continue;
            } else if INTO.contains(&l) && part != "insert" {
                flush(&mut out, &mut line, tabs);
                line.push_str(&word);
                stack.last_mut().unwrap().part = "into";
                last = Some(x.clone());
                continue;
            } else if starts && !(l == "index" && dialect != OneC) {
                if part == "union" {
                    flush(&mut out, &mut line, 0);
                    out.push('\n');
                }
                flush(&mut out, &mut line, tabs);
                line.push_str(&word);
                stack.last_mut().unwrap().part = head(l);
                // Слова после ВЫБРАТЬ и ПО остаются на той же строке, список начинается с новой.
                let stay = next.is_some_and(|n| n.is(&["разрешенные", "различные", "первые", "distinct", "top", "all", "allowed", "по", "by"])) || LIMIT.contains(&l) || TAIL.contains(&l) || TOTALS.contains(&l);
                if !stay {
                    flush(&mut out, &mut line, tabs + 1);
                    glued = true;
                }
                last = Some(x.clone());
                if glued { last = None }
                continue;
            } else if part == "from" && (SIDE.contains(&l) && !last.as_ref().is_some_and(|p| p.is(SIDE)) || JOIN.contains(&l) && !last.as_ref().is_some_and(|p| p.is(SIDE))) {
                flush(&mut out, &mut line, tabs + 2);
                line.push_str(&word);
                last = Some(x.clone());
                continue;
            } else if part == "from" && ON.contains(&l) {
                flush(&mut out, &mut line, tabs + 2);
                line.push_str(&word);
                last = Some(x.clone());
                continue;
            } else if ["и", "и", "или", "and", "or"].contains(&l) && cases == 0 && (part == "where" || part == "from") && !between(&t, i) {
                flush(&mut out, &mut line, tabs + if part == "from" { 3 } else { 1 });
                line.push_str(&word);
                last = Some(x.clone());
                continue;
            } else if ["выбор", "case"].contains(&l) {
                stack.last_mut().unwrap().cases += 1;
            } else if ["конец", "end"].contains(&l) && cases > 0 {
                flush(&mut out, &mut line, tabs + cases);
                line.push_str(&word);
                stack.last_mut().unwrap().cases -= 1;
                last = Some(x.clone());
                continue;
            } else if cases > 0 && ["когда", "иначе", "when", "else"].contains(&l) {
                flush(&mut out, &mut line, tabs + cases + 1);
                line.push_str(&word);
                last = Some(x.clone());
                continue;
            }
        }
        if x.sign(";") && stack.len() == 1 {
            flush(&mut out, &mut line, 0);
            out.push_str(";\n");
            if next.is_some() {
                out.push_str(if dialect == OneC { "\n////////////////////////////////////////////////////////////////////////////////\n" } else { "\n" });
            }
            line.clear();
            stack[0].part = "";
            stack[0].cases = 0;
            last = None;
            continue;
        }
        let tight = last.as_ref().is_none_or(|l| l.sign(".") || l.sign("(") || l.sign("::") || l.is(&[]) )
            || [".", ",", ")", "::"].iter().any(|s| x.sign(s))
            || x.sign("(") && last.as_ref().is_some_and(|l| l.kind == Kind::Word && (!keys.contains(&l.low.as_str()) || ["сумма", "количество", "максимум", "минимум", "среднее", "выразить", "естьnull", "sum", "count", "max", "min", "avg", "cast"].contains(&l.low.as_str())))
            || last.as_ref().is_some_and(|l| (l.sign("-") || l.sign("+")) && line.trim_end().ends_with(['(', ',', '=']));
        if !tight && !line.ends_with([' ', '\t']) {
            line.push(' ');
        }
        if x.sign(")") {
            if stack.len() > 1 {
                stack.pop();
            }
            line.push(')');
        } else if x.sign("(") {
            let sub = next.is_some_and(|n| n.is(SELECT));
            line.push('(');
            let tabs = if sub { tabs + 2 } else { tabs };
            stack.push(Level { tabs, query: sub, part: "", cases: 0 });
            if sub {
                flush(&mut out, &mut line, tabs);
                last = None;
                continue;
            }
        } else {
            line.push_str(&word);
        }
        if x.sign(",") && in_query && cases == 0 && stack.last().unwrap().part != "" {
            let part = stack.last().unwrap().part;
            flush(&mut out, &mut line, tabs + 1);
            let _ = part;
            last = None;
            continue;
        }
        if key && x.is(&["по", "by"]) && in_query && stack.last().unwrap().part == "list" {
            flush(&mut out, &mut line, tabs + 1);
            last = None;
            continue;
        }
        // После РАЗЛИЧНЫЕ и ПЕРВЫЕ 10 поля тоже с новой строки.
        if in_query && stack.last().unwrap().part == "select" && line.trim_start().to_lowercase().starts_with(['в', 's'])
            && (x.is(&["различные", "distinct", "разрешенные", "allowed"]) && !next.is_some_and(|n| n.is(&["первые", "top", "различные", "distinct"])) || x.kind == Kind::Number && i > 0 && t[i - 1].is(&["первые", "top"]) && !next.is_some_and(|n| n.is(&["различные", "distinct"])))
        {
            flush(&mut out, &mut line, tabs + 1);
            last = None;
            continue;
        }
        last = Some(x.clone());
    }
    flush(&mut out, &mut line, 0);
    let out = out.trim().to_owned();
    // Меняться могли только пробелы и регистр слов.
    let same = |s: &str| tokens(s).into_iter().filter(|x| !(x.kind == Kind::Comment && x.text.trim_matches('/').is_empty())).map(|x| x.low.split_whitespace().collect::<String>()).collect::<Vec<_>>();
    if same(&out) == same(text) { out } else { text.to_owned() }
}

/// «И» внутри МЕЖДУ ... И ... новой строки не требует.
fn between(t: &[Token], i: usize) -> bool {
    let mut d = 0i32;
    for x in t[..i].iter().rev() {
        d += x.sign(")") as i32 - x.sign("(") as i32;
        if d < 0 || d == 0 && x.is(&["и", "или", "and", "or", "где", "where", "по", "on"]) {
            return false;
        }
        if d == 0 && x.is(&["между", "between"]) {
            return true;
        }
    }
    false
}

// ---------- запрос внутри кода ----------
/// Строковая константа с запросом: где она в модуле и сам текст.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Found {
    pub from: usize,
    pub to: usize,
    pub line: usize,
    pub end_line: usize,
    pub text: String,
    /// Константу склеивают с другими частями.
    pub joined: bool,
}

/// Все запросы в коде модуля. `line` у них с нуля.
pub fn in_code(code: &str) -> Vec<Found> {
    let b = code.as_bytes();
    let (mut out, mut i, mut line) = (vec![], 0, 0);
    while i < b.len() {
        match b[i] {
            b'\n' => line += 1,
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'"' => {
                let (from, start) = (i, line);
                i += 1;
                let mut raw = vec![];
                while i < b.len() {
                    if b[i] == b'"' {
                        if b.get(i + 1) != Some(&b'"') {
                            break;
                        }
                        i += 1;
                    }
                    line += (b[i] == b'\n') as usize;
                    raw.push(b[i]);
                    i += 1;
                }
                let to = (i + 1).min(b.len());
                let raw = String::from_utf8_lossy(&raw).into_owned();
                let mut lines = raw.split('\n').map(|l| l.trim_end_matches('\r'));
                let mut text = lines.next().unwrap_or("").to_owned();
                for l in lines {
                    text.push('\n');
                    let l = l.trim_start();
                    // Между строками константы бывают комментарии самого языка 1С.
                    text.push_str(if l.starts_with("//") { "" } else { l.strip_prefix('|').unwrap_or(l) });
                }
                let q = tokens(&text).into_iter().find(|t| t.kind != Kind::Comment);
                if q.is_some_and(|t| t.is(SELECT) || t.is(&["уничтожить", "with", "insert", "update", "delete", "merge"]) && text.contains([' ', '\n'])) {
                    let plus = |s: &str| s.trim_start().starts_with('+');
                    let joined = plus(&code[to..]) || code[..from].trim_end().ends_with('+');
                    out.push(Found { from, to, line: start, end_line: line, text, joined });
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Текст запроса как строковая константа. `indent`: отступ продолжений.
pub fn literal(text: &str, indent: &str) -> String {
    let t = text.trim_end().replace('\r', "").replace('"', "\"\"");
    format!("\"{}\"", t.replace('\n', &format!("\n{indent}|")))
}

pub fn value_for(name: &str) -> &'static str {
    let l = name.to_lowercase();
    match () {
        _ if l.contains("начал") => "НачалоМесяца(ТекущаяДатаСеанса())",
        _ if l.contains("конец") || l.contains("конч") || l.contains("конца") => "КонецДня(ТекущаяДатаСеанса())",
        _ if l.contains("дата") || l == "период" || l.starts_with("момент") => "ТекущаяДатаСеанса()",
        _ if l.contains("массив") || l.contains("список") => "Новый Массив",
        _ => "",
    }
}

/// Готовый код, который выполняет запрос и обходит результат.
pub fn code(text: &str, dialect: Dialect) -> String {
    let batch = parse(text);
    let last = batch.iter().rev().find(|q| !q.selects.is_empty() && q.temp.is_empty() && q.verb.is_empty());
    let fields: Vec<String> = last.and_then(|q| q.selects.first()).map(|s| s.fields.iter().filter(|f| !f.name.is_empty() && f.name != "*").map(|f| f.name.clone()).collect()).unwrap_or_default();
    let mut names = params(text);
    let given = |n: &str| if value_for(n).is_empty() { crate::spec::ident(n).unwrap_or_else(|| "Значение".into()) } else { value_for(n).to_owned() };
    let mut out = String::new();
    if dialect == OneC {
        out.push_str(&format!("Запрос = Новый Запрос;\nЗапрос.Текст =\n\t{};\n", literal(text, "\t")));
        for n in &names {
            out.push_str(&format!("Запрос.УстановитьПараметр(\"{n}\", {});\n", given(n)));
        }
        if last.is_some_and(|q| !q.totals.is_empty()) {
            out.push_str("\nРезультатЗапроса = Запрос.Выполнить();\nЕсли Не РезультатЗапроса.Пустой() Тогда\n\tДерево = РезультатЗапроса.Выгрузить(ОбходРезультатаЗапроса.ПоГруппировкам);\nКонецЕсли;\n");
            return out;
        }
        out.push_str("\nРезультатЗапроса = Запрос.Выполнить();\nЕсли Не РезультатЗапроса.Пустой() Тогда\n\tВыборка = РезультатЗапроса.Выбрать();\n\tПока Выборка.Следующий() Цикл\n");
        fields.iter().for_each(|f| out.push_str(&format!("\t\t// Выборка.{f}\n")));
        out.push_str("\tКонецЦикла;\nКонецЕсли;\n");
        return out;
    }
    // ADO знает только безымянные параметры: ставим «?» по порядку, повтор имени это ещё один параметр.
    let mut sql = String::new();
    let mut at = 0;
    names.clear();
    for t in tokens(text).iter().filter(|t| t.kind == Kind::Param && !t.text.starts_with("@@")) {
        sql.push_str(&text[at..t.at]);
        sql.push('?');
        at = t.end();
        names.push(if t.text == "?" { format!("Параметр{}", names.len() + 1) } else { t.text.trim_start_matches(['&', '@', ':', '$']).to_owned() });
    }
    sql.push_str(&text[at..]);
    let driver = match dialect {
        MySql => "Driver={MySQL ODBC 8.0 Unicode Driver};Server=сервер;Database=база;Trusted_Connection=Yes",
        Postgres => "Driver={PostgreSQL Unicode(x64)};Server=сервер;Port=5432;Database=база",
        Oracle => "Provider=OraOLEDB.Oracle;Data Source=сервер/база;OSAuthent=1",
        Sqlite => "Driver={SQLite3 ODBC Driver};Database=C:\\\\база.db",
        _ => "Provider=MSOLEDBSQL;Data Source=сервер;Initial Catalog=база;Integrated Security=SSPI",
    };
    out.push_str(&format!(
        "// {}. Строку подключения с именем и паролем храните в безопасном хранилище, а не в коде.\nСтрокаПодключения = \"{driver}\";\nСоединение = Новый COMОбъект(\"ADODB.Connection\");\nСоединение.Open(СтрокаПодключения);\nПопытка\n\tКоманда = Новый COMОбъект(\"ADODB.Command\");\n\tКоманда.ActiveConnection = Соединение;\n\tКоманда.CommandText =\n\t\t{};\n",
        dialect.title(),
        literal(&sql, "\t\t")
    ));
    for n in &names {
        // 202 строка переменной длины, 135 дата и время, 1 входной параметр.
        let (kind, len) = if value_for(n).contains("Дата") { (135, 0) } else { (202, 255) };
        out.push_str(&format!("\tКоманда.Parameters.Append(Команда.CreateParameter(\"{n}\", {kind}, 1, {len}, {}));\n", given(n)));
    }
    if last.is_none() {
        out.push_str("\tКоманда.Execute();\n");
    } else {
        out.push_str("\tНаборЗаписей = Команда.Execute();\n\tПока Не НаборЗаписей.EOF Цикл\n");
        fields.iter().for_each(|f| out.push_str(&format!("\t\t// НаборЗаписей.Fields(\"{f}\").Value\n")));
        out.push_str("\t\tНаборЗаписей.MoveNext();\n\tКонецЦикла;\n\tНаборЗаписей.Close();\n");
    }
    out.push_str("\tСоединение.Close();\nИсключение\n\tСоединение.Close();\n\tВызватьИсключение;\nКонецПопытки;\n");
    out
}

/// Вынести вложенный запрос из ИЗ во временную таблицу. `line`: строка вложенного запроса.
pub fn extract(text: &str, line: usize) -> Result<String, String> {
    let batch = parse(text);
    let dialect = Dialect::guess(text);
    for q in &batch {
        let mut hit = None;
        walk(q, &mut |x| {
            for s in x.selects.iter().flat_map(|s| &s.sources) {
                if let Some(i) = &s.query
                    && i.line <= line && line <= i.end_line
                {
                    hit = Some((i.clone(), s.alias.clone()));
                }
            }
        });
        let Some((inner, alias)) = hit else { continue };
        let taken: Vec<String> = batch.iter().map(|q| q.temp.to_lowercase()).collect();
        let base = format!("ВТ_{}", if alias.is_empty() { "Данные" } else { &alias });
        let name = (1..).map(|i| if i == 1 { base.clone() } else { format!("{base}{i}") }).find(|n| !taken.contains(&n.to_lowercase())).unwrap();
        let body = &text[inner.from..inner.to];
        let t: Vec<Token> = tokens(body).into_iter().filter(|x| x.kind != Kind::Comment).collect();
        if !inner.temp.is_empty() {
            return Err("Этот запрос уже во временной таблице".into());
        }
        // ПОМЕСТИТЬ стоит в первом запросе объединения, перед ИЗ. Порядок без ПЕРВЫЕ во временной таблице не нужен.
        let d = depths(&t);
        let into = (0..t.len()).find(|i| d[*i] == 0 && (t[*i].is(FROM) || t[*i].is(UNION) || t[*i].is(WHERE)) && free(&t, *i)).map_or(body.len(), |i| t[i].at);
        let temp = match dialect {
            OneC => format!("{}\nПОМЕСТИТЬ {name}\n{}", body[..into].trim_end(), &body[into..]),
            MsSql => format!("{}\nINTO #{name}\n{}", body[..into].trim_end(), &body[into..]),
            _ => format!("CREATE TEMPORARY TABLE {name} AS\n{body}"),
        };
        let used = if dialect == MsSql { format!("#{name}") } else { name };
        // Скобки вокруг вложенного запроса уходят вместе с ним.
        let open = text[..inner.from].rfind('(').ok_or("Не нашёл начало вложенного запроса")?;
        let end = inner.to + text[inner.to..].find(')').ok_or("Не нашёл конец вложенного запроса")? + 1;
        let out = format!("{}{temp}\n;\n{}{used}{}", &text[..q.from], &text[q.from..open], &text[end..]);
        return Ok(format(&out, dialect));
    }
    Err("В этой строке нет вложенного запроса. Поставьте курсор внутрь скобок после ИЗ или СОЕДИНЕНИЕ".into())
}

// ---------- замечания ----------
/// Замечания к запросу зависят только от его текста, поэтому прежние запросы модуля второй раз не разбираем.
pub fn advised(text: &str, d: Dialect) -> Vec<Advice> {
    static KEPT: Kept<Vec<Advice>> = Kept::new(None);
    kept(&KEPT, d as u8, text, || advise(text, d))
}

/// Разбор запроса из памяти.
pub fn parsed(text: &str) -> std::sync::Arc<Vec<Query>> {
    static KEPT: Kept<std::sync::Arc<Vec<Query>>> = Kept::new(None);
    kept(&KEPT, 0, text, || parse(text).into())
}

type Kept<T> = std::sync::Mutex<Option<std::collections::HashMap<(u8, String), T>>>;

fn kept<T: Clone>(all: &Kept<T>, kind: u8, text: &str, make: impl FnOnce() -> T) -> T {
    let key = (kind, text.to_owned());
    let lock = || all.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = lock().get_or_insert_default().get(&key) {
        return v.clone();
    }
    let v = make();
    let mut slot = lock();
    let map = slot.get_or_insert_default();
    // Больше бывает только при проверке всей выгрузки, там повторов почти нет.
    if map.len() >= 2000 {
        map.clear();
    }
    map.insert(key, v.clone());
    v
}

/// Что в запросе работает медленно или опасно. Строки с нуля от начала запроса.
pub fn advise(text: &str, dialect: Dialect) -> Vec<Advice> {
    let mut out = vec![];
    let batch = parse(text);
    let all = tokens(text);
    let temps: Vec<(String, &Query)> = batch.iter().filter(|q| !q.temp.is_empty()).map(|q| (q.temp.to_lowercase(), q)).collect();
    for q in &batch {
        if q.selects.is_empty() || !q.verb.is_empty() {
            let v = q.verb.to_lowercase();
            if ["update", "delete"].contains(&v.as_str()) && !tokens(&text[q.from..q.to]).iter().any(|t| t.is(WHERE)) {
                out.push(Advice::new(q.line, 1, "sql-no-where", format!("{} без WHERE", q.verb), "Изменятся все строки таблицы.", "Добавьте условие WHERE."));
            }
        }
        walk(q, &mut |x| one(x, dialect, &temps, &mut out));
    }
    for (i, t) in all.iter().enumerate() {
        let next = all.get(i + 1);
        if t.is(&["подобно", "like", "ilike"]) && next.is_some_and(|n| n.kind == Kind::Text && n.text[1..].starts_with('%')) {
            out.push(Advice::new(t.line, 2, "q-like", "Поиск по середине строки", "Шаблон начинается с %, поэтому индекс не помогает и читается вся таблица.", "Ищите по началу строки или сначала сузьте выборку другими условиями."));
        }
        if dialect == OneC || t.kind != Kind::Word || i > 0 && all[i - 1].sign(".") {
            continue;
        }
        let call = next.is_some_and(|n| n.sign("("));
        let foreign = match t.low.as_str() {
            "limit" if matches!(dialect, MsSql | Oracle) => Some(if dialect == MsSql { "TOP (n) или OFFSET ... FETCH" } else { "FETCH FIRST n ROWS ONLY" }),
            "top" if dialect != MsSql && i > 0 && (all[i - 1].is(SELECT) || all[i - 1].is(&["distinct"])) => Some(if dialect == Oracle { "FETCH FIRST n ROWS ONLY" } else { "LIMIT n" }),
            "isnull" if call && matches!(dialect, Postgres | Oracle | Sqlite) => Some("COALESCE"),
            "isnull" if call && dialect == MySql => Some("IFNULL или COALESCE"),
            "ifnull" if call && matches!(dialect, MsSql | Postgres | Oracle) => Some("COALESCE"),
            "nvl" if call && dialect != Oracle => Some("COALESCE"),
            "getdate" if call && dialect != MsSql => Some("CURRENT_TIMESTAMP"),
            "now" if call && matches!(dialect, MsSql | Oracle | Sqlite) => Some("CURRENT_TIMESTAMP"),
            "ilike" if dialect != Postgres => Some("LOWER(поле) LIKE LOWER(образец)"),
            "group_concat" if call && matches!(dialect, MsSql | Postgres) => Some("STRING_AGG"),
            "string_agg" if call && matches!(dialect, MySql | Sqlite) => Some("GROUP_CONCAT"),
            "nolock" if dialect != MsSql => Some("уровень изоляции транзакции"),
            _ => None,
        };
        if let Some(use_) = foreign {
            out.push(Advice::new(t.line, 1, "sql-dialect", format!("{} нет в {}", t.text.to_uppercase(), dialect.title()), "Запрос написан для другой СУБД и завершится ошибкой.", format!("Используйте {use_}.")));
        } else if t.low == "nolock" {
            out.push(Advice::new(t.line, 2, "sql-nolock", "NOLOCK читает незафиксированные данные", "Запрос может вернуть строки, которых потом не будет, или пропустить существующие.", "Включите в базе READ_COMMITTED_SNAPSHOT."));
        } else if matches!(t.low.as_str(), "rand" | "newid" | "random") && call && all[..i].iter().rev().take(3).any(|x| x.is(&["by"])) {
            out.push(Advice::new(t.line, 2, "sql-random", "Сортировка по случайному числу", "СУБД вычислит число для каждой строки и отсортирует всю таблицу.", "Выберите случайный ключ отдельно и найдите строку по нему."));
        }
        if t.is(&["in"]) && i > 0 && all[i - 1].is(&["not"]) && all.get(i + 2).is_some_and(|x| x.is(SELECT)) {
            out.push(Advice::new(t.line, 2, "sql-not-in", "NOT IN с подзапросом", "Если подзапрос вернёт хотя бы один NULL, результат будет пустым.", "Замените на NOT EXISTS."));
        }
    }
    out.sort_by(|a, b| a.line.cmp(&b.line).then(a.level.cmp(&b.level)));
    out.dedup_by(|a, b| a.line == b.line && a.code == b.code && a.title == b.title);
    out
}

fn one(q: &Query, dialect: Dialect, temps: &[(String, &Query)], out: &mut Vec<Advice>) {
    let c1 = dialect == OneC;
    for (n, s) in q.selects.iter().enumerate() {
        if n > 0 && !s.all && !s.line.eq(&usize::MAX) {
            out.push(Advice::new(s.line.saturating_sub(1), 3, "q-union", if c1 { "ОБЪЕДИНИТЬ без ВСЕ" } else { "UNION без ALL" }, "Сервер сортирует весь результат, чтобы убрать повторы.", if c1 { "Если повторы невозможны или не мешают, напишите ОБЪЕДИНИТЬ ВСЕ." } else { "Если повторы не мешают, напишите UNION ALL." }));
        }
        if let Some(f) = s.fields.iter().find(|f| f.name == "*" || f.expr.ends_with('*') && f.expr.len() < 40 && !f.expr.contains('(')) {
            out.push(Advice::new(f.line, 3, "q-star", "Выбираются все поля", "Лишние поля читаются с диска и передаются по сети.", "Перечислите только нужные поля."));
        }
        for x in &s.sources {
            source_advice(s, x, c1, temps, out);
        }
        let tables = s.sources.iter().filter(|x| x.join == ",").count();
        if tables > 0 && (s.filter.is_empty() || !c1 && !s.filter.contains('=')) {
            out.push(Advice::new(s.line, 1, "q-cross", "Таблицы через запятую без условия связи", "Каждая строка одной таблицы соединяется с каждой строкой другой.", "Свяжите таблицы соединением с условием."));
        }
        let or = tokens(&s.filter).iter().any(|t| t.is(&["или", "or"]));
        if or {
            out.push(Advice::new(s.filter_line, 2, "q-or", "ИЛИ в условии отбора".replace("ИЛИ", if c1 { "ИЛИ" } else { "OR" }), "С таким условием СУБД часто не использует индекс.", if c1 { "Для одного поля используйте В (&Список), для разных разделите запрос на два через ОБЪЕДИНИТЬ ВСЕ." } else { "Для одного поля используйте IN, для разных разделите запрос через UNION ALL." }));
        }
        if let Some(f) = wrapped(&s.filter, c1) {
            out.push(Advice::new(s.filter_line, 2, "q-func", format!("Функция {f} над полем в отборе"), "Значение вычисляется для каждой строки, индекс по полю не работает.", if c1 { "Сравнивайте само поле с готовым значением или интервалом МЕЖДУ." } else { "Сравнивайте само поле с интервалом: дата >= начало AND дата < конец." }));
        }
        // Чтение таблицы целиком: ни отбора, ни связи, ни ограничения.
        let physical = |x: &Source| x.query.is_none() && !x.called && !temps.iter().any(|t| t.0 == x.table.to_lowercase());
        let big = |x: &Source| if c1 { let l = x.table.to_lowercase(); l.starts_with("регистр") || l.starts_with("документ") } else { true };
        if s.filter.is_empty() && !s.top && !q.limit && s.sources.len() == 1 && s.group.is_empty() && physical(&s.sources[0]) && big(&s.sources[0]) && !s.sources[0].table.is_empty() && !s.fields.iter().all(|f| f.expr.contains('(')) {
            out.push(Advice::new(s.sources[0].line, 2, "q-all", format!("{} читается целиком", s.sources[0].table), "В запросе нет отбора, время растёт вместе с таблицей.", if c1 { "Добавьте ГДЕ с отбором по периоду или ключу либо ПЕРВЫЕ." } else { "Добавьте WHERE или ограничьте число строк." }));
        }
        if c1 {
            dereference(s, out);
        }
    }
    if c1 && !q.order.is_empty() && !q.temp.is_empty() && !q.selects.iter().any(|s| s.top) {
        out.push(Advice::new(q.line, 3, "q-order-temp", "Сортировка временной таблицы", "Порядок строк во временной таблице не сохраняется, работа лишняя.", "Уберите УПОРЯДОЧИТЬ ПО или перенесите его в последний запрос."));
    }
}

fn source_advice(s: &Select, x: &Source, c1: bool, temps: &[(String, &Query)], out: &mut Vec<Advice>) {
    if x.query.is_some() && s.sources.len() > 1 {
        out.push(Advice::new(x.line, 2, "q-join-sub", "Соединение с вложенным запросом", "СУБД не знает, сколько строк вернёт вложенный запрос, и часто выбирает медленный план.", if c1 { "Вынесите вложенный запрос во временную таблицу и проиндексируйте поля связи. Это сделает кнопка «Вынести во временную таблицу»." } else { "Вынесите подзапрос во временную таблицу или CTE с отбором." }));
    }
    if !c1 {
        return;
    }
    let low = x.table.to_lowercase();
    let part = low.split('.').nth(2).unwrap_or("").to_owned();
    if ["остатки", "обороты", "остаткииобороты", "срезпоследних", "срезпервых"].contains(&part.as_str()) && low.starts_with("регистр") {
        let slice = part.starts_with("срез");
        let filled = |i: usize| x.args.get(i).is_some_and(|a| !a.is_empty());
        let condition = (if slice || part == "остатки" { 1 } else { 3 }..8).any(filled);
        let alias = if x.alias.is_empty() { String::new() } else { format!("{}.", x.alias.to_lowercase()) };
        let outside = !alias.is_empty() && s.filter.to_lowercase().contains(&alias) && {
            // Отбор по итоговым полям в параметры не перенести.
            let f = tokens(&s.filter);
            f.iter().enumerate().any(|(i, t)| t.low == alias[..alias.len() - 1] && f.get(i + 2).is_some_and(|n| !["остаток", "оборот", "приход", "расход", "остатокдт", "остатоккт", "период"].iter().any(|e| n.low.ends_with(e))))
        };
        if outside {
            out.push(Advice::new(s.filter_line, 1, "q-virtual", format!("Отбор по таблице {} стоит в ГДЕ", x.alias), "Сначала таблица считается по всем данным регистра, и только потом лишнее отбрасывается.", format!("Перенесите условие в параметры: {}({}условие).", x.table, if slice || part == "остатки" { "&Дата, " } else { "&Начало, &Конец, , " })));
        } else if !condition && s.sources.len() > 1 {
            out.push(Advice::new(x.line, 2, "q-virtual-all", format!("{} без отбора", x.table), "Таблица считается по всем данным регистра, а потом соединяется с остальными.", "Передайте в параметры условие, например Номенклатура В (ВЫБРАТЬ ... ИЗ ВТ_Отбор)."));
        }
        if x.join.contains("СОЕДИНЕНИЕ") || x.join.contains("JOIN") {
            out.push(Advice::new(x.line, 3, "q-join-virtual", "Соединение с виртуальной таблицей", "Внутри это вложенный запрос, на больших регистрах план бывает неудачным.", "Поместите её во временную таблицу с индексом по полям связи."));
        }
    }
    if x.join.starts_with("ПОЛНОЕ") || x.join.starts_with("FULL") {
        out.push(Advice::new(x.line, 2, "q-full", "Полное соединение", "На PostgreSQL оно работает медленно и допускает только простые условия.", "Замените на ОБЪЕДИНИТЬ ВСЕ с группировкой."));
    }
    if !x.join.is_empty() && x.join != "," {
        if x.on.is_empty() {
            out.push(Advice::new(x.line, 1, "q-join-on", format!("Соединение с {} без условия", x.table), "Каждая строка соединится с каждой.", "Добавьте ПО с полями связи."));
        } else if tokens(&x.on).iter().any(|t| t.is(&["или", "or"])) {
            out.push(Advice::new(x.line, 2, "q-join-or", "ИЛИ в условии соединения", "СУБД перебирает строки вложенным циклом.", "Разделите на два соединения или на ОБЪЕДИНИТЬ ВСЕ."));
        }
        if let Some((_, t)) = temps.iter().find(|t| t.0 == low)
            && t.index.is_empty()
        {
            out.push(Advice::new(t.line, 3, "q-index", format!("Временная таблица {} без индекса", t.temp), "Она участвует в соединении, на больших объёмах индекс ускоряет поиск.", "Добавьте ИНДЕКСИРОВАТЬ ПО с полями связи."));
        }
    }
}

/// Обращения через несколько точек: каждая точка это скрытое соединение.
fn dereference(s: &Select, out: &mut Vec<Advice>) {
    let check = |expr: &str, line: usize, out: &mut Vec<Advice>| {
        let t = tokens(expr);
        let mut i = 0;
        while i < t.len() {
            let mut path = vec![];
            let mut k = i;
            while k < t.len() && t[k].kind == Kind::Word {
                path.push(t[k].text.as_str());
                if t.get(k + 1).is_some_and(|x| x.sign(".")) { k += 2 } else { break }
            }
            let known = path.first().is_some_and(|a| s.sources.iter().any(|x| x.alias.to_lowercase() == a.to_lowercase()));
            if known && path.len() > 2 {
                let low = path[1].to_lowercase();
                if low == "регистратор" || low == "владелец" && path.len() > 3 {
                    out.push(Advice::new(line, 2, "q-dot-many", format!("{} через точку", path.join(".")), "Регистратор бывает документом любого вида: запрос соединится с таблицей каждого из них.", format!("Напишите ВЫРАЗИТЬ({}.{} КАК Документ.Имя).{}.", path[0], path[1], path[2..].join("."))));
                } else if path.len() > 3 {
                    out.push(Advice::new(line, 3, "q-dot", format!("{}: несколько точек", path.join(".")), "Каждая точка после первой это ещё одно скрытое соединение.", "Соедините нужную таблицу явно и берите поля из неё."));
                }
            }
            i = k.max(i) + 1;
        }
    };
    s.fields.iter().for_each(|f| check(&f.expr, f.line, out));
    check(&s.filter, s.filter_line, out);
}

/// Функция, под которую завёрнуто поле в условии отбора.
fn wrapped(filter: &str, c1: bool) -> Option<String> {
    let names: &[&str] = if c1 { &["началопериода", "конецпериода", "год", "месяц", "день", "подстрока", "разностьдат", "добавитькдате", "естьnull"] } else { &["year", "month", "day", "date", "convert", "cast", "upper", "lower", "substring", "left", "isnull", "ifnull", "coalesce", "datepart", "date_format", "to_char", "trunc", "trim"] };
    let t = tokens(filter);
    (0..t.len()).find(|i| t[*i].is(names) && t.get(i + 1).is_some_and(|x| x.sign("(")) && {
        // Функция над параметром безвредна: она вычисляется один раз.
        let end = close(&t, i + 1);
        t[i + 2..end.min(t.len()).max(i + 2)].iter().any(|x| x.sign("."))
            || !c1 && t.get(i + 2).is_some_and(|x| x.kind == Kind::Word && !x.is(SELECT)) && !t.get(i + 3).is_some_and(|x| x.sign("("))
    }).map(|i| t[i].text.to_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    const BATCH: &str = "ВЫБРАТЬ РАЗРЕШЕННЫЕ РАЗЛИЧНЫЕ Т.Ссылка, Т.Склад.Код, СУММА(Т.Количество) КАК Кол ПОМЕСТИТЬ ВТ_Т ИЗ Документ.Заказ.Товары КАК Т ГДЕ Т.Ссылка.Дата МЕЖДУ &Начало И &Конец И НЕ Т.Отмена СГРУППИРОВАТЬ ПО Т.Ссылка, Т.Склад.Код ИНДЕКСИРОВАТЬ ПО Ссылка; ВЫБРАТЬ ВТ_Т.Кол, О.КоличествоОстаток, ВЫБОР КОГДА О.КоличествоОстаток > 0 ТОГДА \"да\" ИНАЧЕ \"нет\" КОНЕЦ КАК Есть ИЗ ВТ_Т КАК ВТ_Т ЛЕВОЕ СОЕДИНЕНИЕ РегистрНакопления.Запасы.Остатки(&Конец, Склад В (ВЫБРАТЬ С.Ссылка ИЗ Справочник.Склады КАК С)) КАК О ПО ВТ_Т.Склад = О.Склад И ВТ_Т.Ссылка = О.Ссылка ОБЪЕДИНИТЬ ВСЕ ВЫБРАТЬ 1, 2, 3 УПОРЯДОЧИТЬ ПО Кол УБЫВ";

    #[test]
    fn structure() {
        let q = parse(BATCH);
        assert_eq!((q.len(), q[0].temp.as_str(), q[0].index.as_str(), q[1].selects.len()), (2, "ВТ_Т", "Ссылка", 2));
        let s = &q[0].selects[0];
        assert!(s.distinct);
        assert_eq!(s.fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Ссылка", "СкладКод", "Кол"]);
        let s = &q[1].selects[0];
        assert_eq!(s.fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Кол", "КоличествоОстаток", "Есть"]);
        assert_eq!((s.sources[1].table.as_str(), s.sources[1].alias.as_str(), s.sources[1].join.as_str(), s.sources[1].args.len()), ("РегистрНакопления.Запасы.Остатки", "О", "ЛЕВОЕ СОЕДИНЕНИЕ", 2));
        assert_eq!(s.sources[1].on, "ВТ_Т.Склад = О.Склад И ВТ_Т.Ссылка = О.Ссылка");
        assert_eq!((params(BATCH), q[1].order.as_str()), (vec!["Начало".to_owned(), "Конец".into()], "Кол УБЫВ"));
    }

    #[test]
    fn sql_structure() {
        let t = "WITH a AS (SELECT id FROM t1 WHERE x = 1) SELECT TOP (10) a.id, [Имя поля] AS n, COUNT(*) cnt FROM a INNER JOIN dbo.t2 b ON a.id = b.id WHERE b.d >= @from GROUP BY a.id";
        let q = parse(t);
        assert_eq!((q.len(), q[0].temp.as_str(), q[1].selects[0].top), (2, "a", true));
        assert_eq!(q[1].selects[0].fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["id", "n", "cnt"]);
        assert_eq!((q[1].selects[0].sources[1].table.as_str(), q[1].selects[0].sources[1].alias.as_str()), ("dbo.t2", "b"));
        for (t, d) in [(t, MsSql), ("SELECT `a` FROM b LIMIT 5", MySql), ("SELECT a::int FROM b", Postgres), ("ВЫБРАТЬ 1", OneC), ("SELECT * FROM x WHERE rownum < 5", Oracle)] {
            assert_eq!(Dialect::guess(t), d, "{t}");
        }
    }

    #[test]
    fn formats_like_designer() {
        let f = format(BATCH, OneC);
        println!("{f}");
        assert!(f.starts_with("ВЫБРАТЬ РАЗРЕШЕННЫЕ РАЗЛИЧНЫЕ\n\tТ.Ссылка,\n\tТ.Склад.Код,\n\tСУММА(Т.Количество) КАК Кол\nПОМЕСТИТЬ ВТ_Т\nИЗ\n\tДокумент.Заказ.Товары КАК Т\nГДЕ\n\tТ.Ссылка.Дата МЕЖДУ &Начало И &Конец\n\tИ НЕ Т.Отмена\nСГРУППИРОВАТЬ ПО\n\tТ.Ссылка,\n\tТ.Склад.Код\nИНДЕКСИРОВАТЬ ПО\n\tСсылка\n;\n\n//////"), "{f}");
        assert!(f.contains("\tВТ_Т КАК ВТ_Т\n\t\tЛЕВОЕ СОЕДИНЕНИЕ РегистрНакопления.Запасы.Остатки(&Конец, Склад В"), "{f}");
        assert!(f.contains("\n\t\tПО ВТ_Т.Склад = О.Склад\n\t\t\tИ ВТ_Т.Ссылка = О.Ссылка\n\nОБЪЕДИНИТЬ ВСЕ\n\nВЫБРАТЬ\n\t1,"), "{f}");
        assert_eq!(format(&f, OneC), f);
        let broken = "ВЫБРАТЬ (1 ИЗ Т";
        assert_eq!(format(broken, OneC), broken);
        let sql = format("select a.id, count(*) as n from t a left join b on a.id=b.id where a.x between 1 and 2 and b.y is null group by a.id order by n desc", MsSql);
        assert_eq!(sql, "SELECT\n\ta.id,\n\tCOUNT(*) AS n\nFROM\n\tt a\n\t\tLEFT JOIN b\n\t\tON a.id = b.id\nWHERE\n\ta.x BETWEEN 1 AND 2\n\tAND b.y IS NULL\nGROUP BY\n\ta.id\nORDER BY\n\tn DESC");
    }

    #[test]
    fn code_round_trip() {
        let code_ = "Запрос.Текст =\n\t\"ВЫБРАТЬ\n\t|\tТ.А КАК А // поле\n\t|ИЗ\n\t|\tСправочник.Т КАК Т\n\t|ГДЕ\n\t|\tТ.Б = \"\"х\"\"\";\nС = \"просто\"; // \"ВЫБРАТЬ\"\nТ = \"ВЫБРАТЬ 1\" + Х;";
        let f = in_code(code_);
        assert_eq!((f.len(), f[0].line, f[0].end_line, f[0].joined, f[1].joined), (2, 1, 6, false, true));
        assert!(f[0].text.ends_with("Т.Б = \"х\""));
        assert_eq!(literal(&f[0].text, "\t"), code_[f[0].from..f[0].to]);
        let c = code("ВЫБРАТЬ Т.А ИЗ Т КАК Т ГДЕ Т.Д > &НачалоПериода И Т.Б = &Склад", OneC);
        assert!(c.contains("УстановитьПараметр(\"НачалоПериода\", НачалоМесяца(ТекущаяДатаСеанса()))") && c.contains("УстановитьПараметр(\"Склад\", Склад)") && c.contains("// Выборка.А"));
        let c = code("SELECT a FROM t WHERE x = @p AND y = @p", MsSql);
        assert!(c.contains("x = ? AND y = ?") && c.matches("CreateParameter").count() == 2 && c.contains("Fields(\"a\")"), "{c}");
    }

    #[test]
    fn extracts_subquery() {
        let q = "ВЫБРАТЬ\n\tА.К\nИЗ\n\tСправочник.А КАК А\n\t\tЛЕВОЕ СОЕДИНЕНИЕ (ВЫБРАТЬ\n\t\t\tБ.К КАК К\n\t\tИЗ\n\t\t\tСправочник.Б КАК Б) КАК Б\n\t\tПО А.К = Б.К";
        let r = extract(q, 5).unwrap();
        assert!(r.starts_with("ВЫБРАТЬ\n\tБ.К КАК К\nПОМЕСТИТЬ ВТ_Б\nИЗ\n\tСправочник.Б КАК Б\n;"), "{r}");
        assert!(r.contains("ЛЕВОЕ СОЕДИНЕНИЕ ВТ_Б КАК Б\n\t\tПО А.К = Б.К"), "{r}");
        assert!(extract(q, 1).is_err());
    }

    #[test]
    fn slow_queries() {
        let codes = |q: &str, d| advise(q, d).into_iter().map(|a| a.code).collect::<Vec<_>>();
        assert_eq!(codes("ВЫБРАТЬ О.КоличествоОстаток ИЗ РегистрНакопления.Запасы.Остатки КАК О ГДЕ О.Склад = &Склад", OneC), ["q-virtual"]);
        assert!(codes("ВЫБРАТЬ О.КоличествоОстаток ИЗ РегистрНакопления.Запасы.Остатки(&Дата, Склад = &Склад) КАК О ГДЕ О.КоличествоОстаток > 0", OneC).is_empty());
        assert_eq!(codes("ВЫБРАТЬ П.Регистратор.Дата ИЗ РегистрНакопления.П КАК П ГДЕ П.Период > &Д", OneC), ["q-dot-many"]);
        assert_eq!(codes("ВЫБРАТЬ Д.Ссылка ИЗ Документ.Д КАК Д", OneC), ["q-all"]);
        assert_eq!(codes("ВЫБРАТЬ Д.Ссылка ИЗ Документ.Д КАК Д ГДЕ ГОД(Д.Дата) = 2026 ИЛИ Д.А ПОДОБНО \"%х\"", OneC).len(), 3);
        assert!(codes("ВЫБРАТЬ Д.Ссылка ИЗ Документ.Д КАК Д ГДЕ Д.Дата >= НАЧАЛОПЕРИОДА(&Д, ДЕНЬ)", OneC).is_empty());
        assert_eq!(codes("SELECT id FROM t WHERE YEAR(d) = 2026 LIMIT 5", MsSql), ["sql-dialect", "q-func"]);
        assert_eq!(codes("DELETE FROM t", MySql), ["sql-no-where"]);
        assert_eq!(codes("SELECT id FROM t WHERE a NOT IN (SELECT b FROM c WHERE z = 1)", Postgres), ["sql-not-in"]);
        assert!(codes(BATCH, OneC).contains(&"q-join-virtual"));
    }
}
