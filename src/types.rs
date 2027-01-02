//! Какого типа выражение в коде: по присваиваниям, циклам, описаниям методов, тексту запроса,
//! справке платформы и метаданным конфигурации. На этом держатся подсказки редактора.
use crate::around;
use crate::help::{self, Help, Member};
use crate::meta::{self, Attr, Export};
use crate::query;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum K {
    Word,
    Number,
    Text,
    Date,
    Sign,
}

#[derive(Clone, Debug)]
pub struct Tok {
    pub k: K,
    pub at: usize,
    pub end: usize,
    pub line: usize,
    pub low: String,
}

/// Лексемы кода и комментарии отдельно. Незакрытая строка тянется до конца.
pub fn lex(text: &str) -> (Vec<Tok>, Vec<(usize, usize, usize)>) {
    let b = text.as_bytes();
    let (mut out, mut notes, mut line, mut i): (Vec<Tok>, Vec<(usize, usize, usize)>, usize, usize) = (vec![], vec![], 0, 0);
    while i < b.len() {
        let (at, start) = (i, line);
        let c = text[i..].chars().next().unwrap();
        if c == '\n' {
            line += 1;
        }
        if c.is_whitespace() || c == '\u{feff}' {
            i += c.len_utf8();
            continue;
        }
        let k = if text[i..].starts_with("//") {
            i = text[i..].find('\n').map_or(b.len(), |p| i + p);
            notes.push((at, i, start));
            continue;
        } else if c == '#' {
            // Директивы препроцессора на типы не влияют.
            i = text[i..].find('\n').map_or(b.len(), |p| i + p);
            continue;
        } else if c == '"' {
            i += 1;
            while i < b.len() {
                if b[i] == b'"' {
                    if b.get(i + 1) != Some(&b'"') {
                        break;
                    }
                    i += 1;
                }
                line += (b[i] == b'\n') as usize;
                i += 1;
            }
            i = (i + 1).min(b.len());
            K::Text
        } else if c == '\'' {
            i = text[i + 1..].find('\'').map_or(b.len(), |p| i + p + 2);
            K::Date
        } else if c.is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
                i += 1;
            }
            K::Number
        } else if c.is_alphabetic() || c == '_' || c == '&' {
            i += text[i..].char_indices().skip(1).find(|(_, c)| !c.is_alphanumeric() && *c != '_').map_or(text.len() - i, |x| x.0);
            K::Word
        } else {
            i += c.len_utf8();
            if matches!(text.get(at..at + 2), Some("<>" | "<=" | ">=")) {
                i = at + 2;
            }
            K::Sign
        };
        out.push(Tok { k, at, end: i, line: start, low: text[at..i].to_lowercase() });
    }
    (out, notes)
}

/// Тип значения. Имён несколько, если значение бывает разным.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ty {
    pub names: Vec<String>,
    /// Ключи структуры, колонки таблицы, поля выборки.
    pub keys: Vec<(String, Ty)>,
    /// Текст запроса, который даст результат.
    pub query: Option<String>,
    /// Что лежит внутри: элемент массива, строка результата запроса.
    pub items: Option<Box<Ty>>,
}

impl Ty {
    pub fn one(n: impl Into<String>) -> Self {
        Ty { names: vec![n.into()], ..Default::default() }
    }
    pub fn of(names: &[String]) -> Self {
        Ty { names: names.to_vec(), ..Default::default() }
    }
    pub fn is(&self, n: &str) -> bool {
        self.names.iter().any(|x| x == n)
    }
    /// Ссылка на объект базы.
    pub fn is_ref(&self) -> bool {
        self.names.iter().any(|n| n.split('.').next().unwrap_or("").ends_with("Ссылка"))
    }
    /// Массив, элементы которого известны.
    #[cfg(test)]
    pub fn list(name: &str, item: Ty) -> Self {
        Ty { items: Some(Box::new(item)), ..Ty::one(name) }
    }
    pub fn text(&self) -> String {
        self.names.join(", ")
    }
}

#[derive(Clone, Debug)]
pub struct Method {
    pub name: String,
    pub function: bool,
    /// Лексемы от заголовка до конца метода.
    pub from: usize,
    pub to: usize,
    /// С какой лексемы начинается тело.
    pub body: usize,
    pub line: usize,
    pub end_line: usize,
    pub params: Vec<(String, Option<usize>)>,
    pub directive: String,
}

pub struct Scope<'a> {
    pub text: &'a str,
    pub help: &'a Help,
    pub root: Option<&'a Path>,
    /// Заголовок модуля: по нему видно, чей это модуль.
    pub title: &'a str,
    pub toks: Vec<Tok>,
    pub notes: Vec<(usize, usize, usize)>,
    pub methods: Vec<Method>,
    known: Known,
    /// Внешняя обработка или отчёт, для которых пишут код.
    pub outer: Option<std::sync::Arc<around::Outer>>,
}

/// Какой это модуль: от него зависит, к чему можно обратиться без точки.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Object,
    Form,
    Other,
}

type Known1<K, V> = std::cell::RefCell<std::collections::HashMap<K, V>>;

/// Уже найденное в этом тексте. Без памяти каждый шаг через точку заново проходит все присваивания выше.
#[derive(Default)]
struct Known {
    /// Тип выражения и глубина, с которой его искали: более глубокий поиск узнаёт не больше.
    evals: Known1<(usize, usize), (u8, Ty)>,
    names: Known1<usize, (u8, Ty)>,
    returns: Known1<usize, (u8, Ty)>,
    outer: Known1<String, Ty>,
    fields: Known1<String, Vec<(String, Ty)>>,
    own: Known1<String, std::rc::Rc<Vec<Attr>>>,
    exports: Known1<String, std::sync::Arc<Vec<Export>>>,
    index: std::cell::OnceCell<Option<std::sync::Arc<crate::project::Index>>>,
    owner: std::cell::OnceCell<Option<(&'static str, String)>>,
    this: std::cell::OnceCell<Option<Ty>>,
    form: std::cell::OnceCell<Option<std::sync::Arc<around::Form>>>,
    /// Переменные модуля: имя и место первого присваивания.
    globals: std::cell::OnceCell<std::collections::HashMap<String, usize>>,
    /// Свои методы: имя строчными буквами и номер.
    places: std::cell::OnceCell<std::collections::HashMap<String, usize>>,
}

/// Текст модуля и место метода в нём, строка и колонка с нуля. Без имени метода это начало модуля.
fn place(title: &str, p: &Path, method: Option<&str>) -> Result<Option<Value>, String> {
    let text = crate::project::read(p)?.replace('\r', "");
    let at = match method {
        Some(m) => {
            let re = regex::Regex::new(&format!(r"(?im)^[ \t]*(?:асинх[ \t]+|async[ \t]+)?(?:процедура|функция|procedure|function)[ \t]+({})[ \t]*(?:\(|$)", regex::escape(m))).unwrap();
            let Some(c) = re.captures(&text) else { return Ok(None) };
            c.get(1).unwrap().start()
        }
        None => 0,
    };
    let head = &text[..at];
    let (line, col) = (head.matches('\n').count(), head.rsplit('\n').next().unwrap_or("").encode_utf16().count());
    Ok(Some(json!({"title": title, "line": line, "col": col, "len": method.map_or(0, |m| m.encode_utf16().count()), "text": text})))
}

const START: &[&str] = &["процедура", "функция", "procedure", "function"];
const END: &[&str] = &["конецпроцедуры", "конецфункции", "endprocedure", "endfunction"];
const DEEP: u8 = 14;
/// После этих слов начинается новый оператор.
const OPENERS: &[&str] = &["тогда", "цикл", "иначе", "попытка", "исключение", "then", "do", "else", "try", "except", "экспорт", "export"];

impl<'a> Scope<'a> {
    pub fn new(text: &'a str, help: &'a Help, root: Option<&'a Path>, title: &'a str) -> Self {
        let (toks, notes) = lex(text);
        let mut s = Self { text, help, root, title, toks, notes, methods: vec![], known: Known::default(), outer: None };
        s.methods = s.find_methods();
        s
    }

    /// Код пишут для этой внешней обработки.
    pub fn within(mut self, outer: Option<std::sync::Arc<around::Outer>>) -> Self {
        self.outer = outer;
        self
    }

    /// Указатель выгрузки, если он уже построен.
    fn index(&self) -> Option<&crate::project::Index> {
        self.known.index.get_or_init(|| self.root.and_then(crate::project::ready)).as_deref()
    }
    /// Готовый указатель: при проверке всей выгрузки его не ищут для каждого модуля.
    pub fn with_index(self, i: std::sync::Arc<crate::project::Index>) -> Self {
        let _ = self.known.index.set(Some(i));
        self
    }

    pub fn sign(&self, i: usize, s: &str) -> bool {
        self.toks.get(i).is_some_and(|t| t.k == K::Sign && t.low == s)
    }
    pub fn word(&self, i: usize, w: &[&str]) -> bool {
        self.toks.get(i).is_some_and(|t| t.k == K::Word && w.contains(&t.low.as_str()))
    }
    pub fn raw(&self, i: usize) -> &'a str {
        self.toks.get(i).map_or("", |t| &self.text[t.at..t.end])
    }
    /// Содержимое строковой константы.
    pub fn string(&self, i: usize) -> Option<String> {
        let t = self.toks.get(i).filter(|t| t.k == K::Text)?;
        Some(self.text[t.at..t.end].trim_matches('"').replace("\"\"", "\""))
    }
    /// Парная скобка.
    pub fn close(&self, open: usize) -> usize {
        let mut d = 0i32;
        for i in open..self.toks.len() {
            if self.toks[i].k == K::Sign {
                d += matches!(self.toks[i].low.as_str(), "(" | "[") as i32 - matches!(self.toks[i].low.as_str(), ")" | "]") as i32;
                if d == 0 {
                    return i;
                }
            }
        }
        self.toks.len()
    }

    fn find_methods(&self) -> Vec<Method> {
        let (mut out, mut i): (Vec<Method>, usize) = (vec![], 0);
        while i < self.toks.len() {
            if !self.word(i, START) || !self.toks.get(i + 1).is_some_and(|t| t.k == K::Word) || !self.sign(i + 2, "(") {
                i += 1;
                continue;
            }
            let end = self.close(i + 2);
            let mut params = vec![];
            let (mut d, mut fresh) = (0, true);
            for k in i + 3..end.min(self.toks.len()) {
                match self.toks[k].low.as_str() {
                    "(" => d += 1,
                    ")" => d -= 1,
                    "," if d == 0 => fresh = true,
                    "=" if d == 0 => {
                        if let Some(p) = params.last_mut() {
                            *p = (std::mem::take(&mut (p as &mut (String, Option<usize>)).0), Some(k + 1));
                        }
                    }
                    "знач" | "val" => {}
                    _ if fresh && self.toks[k].k == K::Word => {
                        params.push((self.raw(k).to_owned(), None));
                        fresh = false;
                    }
                    _ => {}
                }
            }
            let to = (end..self.toks.len()).find(|k| self.word(*k, END) || self.word(*k, START) && self.toks.get(k + 1).is_some_and(|t| t.k == K::Word) && self.sign(k + 2, "(")).unwrap_or(self.toks.len());
            let mut d = i;
            while d > 0 && self.toks[d - 1].low.starts_with('&') || d > 0 && self.word(d - 1, &["асинх", "async"]) {
                d -= 1;
            }
            let directive = self.toks[d..i].iter().find(|t| t.low.starts_with('&')).map_or(String::new(), |t| t.low.clone());
            let export = self.word(end + 1, &["экспорт", "export"]);
            out.push(Method {
                name: self.raw(i + 1).to_owned(),
                function: self.word(i, &["функция", "function"]),
                from: i,
                to,
                body: end + 1 + export as usize,
                line: self.toks[i].line,
                end_line: self.toks.get(to.min(self.toks.len().saturating_sub(1))).map_or(0, |t| t.line),
                params,
                directive,
            });
            i = to.max(i + 1);
        }
        out
    }

    pub fn method_of(&self, tok: usize) -> Option<&Method> {
        // Методы стоят по порядку.
        self.methods.get(self.methods.partition_point(|m| m.to < tok)).filter(|m| m.from <= tok)
    }

    /// Свой метод по имени строчными буквами.
    pub fn method_named(&self, low: &str) -> Option<usize> {
        let all = self.known.places.get_or_init(|| {
            let mut out = std::collections::HashMap::new();
            for (i, m) in self.methods.iter().enumerate() {
                out.entry(m.name.to_lowercase()).or_insert(i);
            }
            out
        });
        all.get(low).copied()
    }

    /// Комментарий над методом.
    fn doc(&self, m: &Method) -> Vec<&'a str> {
        let mut line = m.line;
        while line > 0 && self.toks[m.from.saturating_sub(8)..m.from].iter().any(|t| t.line == line - 1 && t.low.starts_with('&')) {
            line -= 1;
        }
        let (mut out, first) = (vec![], line);
        for (a, b, l) in self.notes[..self.notes.partition_point(|n| n.2 < first)].iter().rev() {
            if *l + 1 != line {
                break;
            }
            line = *l;
            out.push(self.text[*a..*b].trim_start_matches('/'));
        }
        out.reverse();
        out
    }

    /// Чей это модуль: «Справочник Валюты: Модуль объекта».
    fn owner(&self) -> Option<(&'static str, String)> {
        self.known.owner.get_or_init(|| self.find_owner()).clone()
    }

    fn find_owner(&self) -> Option<(&'static str, String)> {
        if let Some(o) = &self.outer {
            return Some((meta::kind_of(&o.object.kind)?, o.object.name.clone()));
        }
        // Внешний файл не прочитан: одноимённая обработка конфигурации тут ни при чём.
        if self.title.starts_with("Внешн") {
            return None;
        }
        static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            let kinds: Vec<&str> = meta::MANAGERS.iter().map(|m| m.1).collect();
            regex::Regex::new(&format!(r"(?i)(?:^|[^\p{{L}}])({}|Отчёт)[\s.]+([\p{{L}}_][\p{{L}}\p{{N}}_]*)", kinds.join("|"))).unwrap()
        });
        let c = RE.captures(self.title)?;
        Some((meta::kind_of(&c[1].replace('ё', "е"))?, c[2].to_owned()))
    }

    /// Что это за модуль: по хвосту заголовка, а без него по директивам компиляции.
    pub fn part(&self) -> Part {
        let tail = self.title.rsplit_once(": ").map_or(String::new(), |x| x.1.to_lowercase());
        match tail.as_str() {
            "" if self.text.contains("&На") || self.text.contains("&At") => Part::Form,
            "" | "модуль объекта" | "модуль набора записей" => Part::Object,
            t if t.starts_with("форма ") || t == "модуль формы" => Part::Form,
            _ => Part::Other,
        }
    }

    /// Описание объекта: внешней обработки или из выгрузки.
    fn object(&self, kind: &str, name: &str) -> Option<std::sync::Arc<meta::Object>> {
        match &self.outer {
            Some(o) if o.object.kind == kind && o.object.name.to_lowercase() == name.to_lowercase() => Some(o.object.clone()),
            _ => meta::live(kind, name).or_else(|| meta::object(self.root?, kind, name)),
        }
    }

    /// Объект, которому принадлежит модуль.
    pub fn subject(&self) -> Option<std::sync::Arc<meta::Object>> {
        let (kind, name) = self.owner()?;
        self.object(kind, &name)
    }

    /// Форма, которой принадлежит модуль. Если она не названа, узнаём её по методам.
    pub fn form(&self) -> Option<std::sync::Arc<around::Form>> {
        self.known.form.get_or_init(|| self.find_form()).clone()
    }

    fn find_form(&self) -> Option<std::sync::Arc<around::Form>> {
        let o = self.subject()?;
        let tail = self.title.rsplit_once(": ").map_or("", |x| x.1);
        let dir = match &self.outer {
            Some(x) => x.dir.clone(),
            None => self.root?.join(crate::project::dir_of(&o.kind)?).join(&o.name),
        };
        let read = |n: &str| around::form(&dir, n, self.root, self.outer.as_deref());
        if let Some(n) = tail.strip_prefix("Форма ").or_else(|| tail.strip_prefix("форма ")) {
            return o.forms.iter().find(|f| f.to_lowercase() == n.to_lowercase()).and_then(|f| read(f));
        }
        if self.part() == Part::Object && !tail.is_empty() {
            return None;
        }
        if let [one] = &o.forms[..] {
            return read(one);
        }
        let score = |f: &around::Form| self.methods.iter().filter(|m| f.methods.contains(&m.name.to_lowercase())).count();
        o.forms.iter().filter_map(|f| read(f)).map(|f| (score(&f), f)).filter(|x| x.0 > 0).max_by_key(|x| x.0).map(|x| x.1)
    }

    /// Данные объекта в форме: реквизиты, табличные части и стандартные реквизиты, но не методы объекта.
    fn data(&self, kind: &str, name: &str, how: &str, extra: &[(String, Vec<Attr>)], me: &str) -> Ty {
        let mut keys: Vec<(String, Ty)> = vec![];
        let full = format!("{kind}{how}.{name}");
        if let Some(o) = self.object(kind, name) {
            keys.extend(o.dims.iter().chain(&o.res).chain(&o.attrs).map(|a| (a.name.clone(), Ty::of(&a.types))));
            for s in &o.sections {
                let more = extra.iter().filter(|x| x.0.to_lowercase() == format!("{me}.{}", s.name).to_lowercase()).flat_map(|x| &x.1);
                keys.push((s.name.clone(), Self::rows("ДанныеФормыКоллекция", s.attrs.iter().chain(more), true)));
            }
        }
        const NOT: [&str; 5] = ["ЭтотОбъект", "ДополнительныеСвойства", "ОбменДанными", "Движения", "ПринадлежностьПоследовательностям"];
        if let Some(k) = self.kind(&full) {
            for m in k.members.iter().filter(|m| !m.method && !m.name.starts_with('<') && !NOT.contains(&m.name.as_str())) {
                if !keys.iter().any(|x| x.0.to_lowercase() == m.name.to_lowercase()) {
                    keys.push((m.name.clone(), Ty::of(&m.types.iter().map(|t| self.concrete(&full, t)).collect::<Vec<_>>())));
                }
            }
        }
        Ty { names: vec!["ДанныеФормыСтруктура".into()], keys, query: None, items: None }
    }

    fn rows<'x>(name: &str, columns: impl Iterator<Item = &'x Attr>, numbered: bool) -> Ty {
        let mut keys: Vec<(String, Ty)> = columns.map(|a| (a.name.clone(), Ty::of(&a.types))).collect();
        if numbered && !keys.iter().any(|k| k.0 == "НомерСтроки") {
            keys.push(("НомерСтроки".into(), Ty::one("Число")));
        }
        Ty { names: vec![name.into()], keys, query: None, items: None }
    }

    /// Объект или форма, к которым модуль обращается без точки.
    pub fn this(&self) -> Option<&Ty> {
        self.known.this.get_or_init(|| self.find_this()).as_ref()
    }

    fn find_this(&self) -> Option<Ty> {
        let (kind, name) = self.owner()?;
        match self.part() {
            Part::Other => None,
            Part::Object => Some(Ty::one(if kind.starts_with("Регистр") { format!("{kind}НаборЗаписей.{name}") } else { format!("{kind}Объект.{name}") })),
            Part::Form => {
                let known = ["ФормаКлиентскогоПриложения", "УправляемаяФорма"].into_iter().find(|n| self.help.kind(n).is_some()).unwrap_or("УправляемаяФорма");
                let mut ty = Ty::one(known);
                if let Some(f) = self.form() {
                    for x in &f.fields {
                        let t = match &x.of {
                            Some((k, n, how)) => self.data(k, n, how, &f.extra, &x.attr.name),
                            None if x.columns.is_empty() => Ty::of(&x.attr.types),
                            None => Self::rows(x.attr.types.first().map_or("", String::as_str), x.columns.iter(), false),
                        };
                        ty.keys.push((x.attr.name.clone(), t));
                    }
                    // Текущая строка таблицы формы знает колонки своих данных.
                    let path = |p: &str| p.split('.').try_fold(&ty, |t, n| t.keys.iter().find(|k| k.0 == n).map(|k| &k.1)).cloned();
                    let items = f.items.iter().map(|(n, t, p)| {
                        let row = path(p).filter(|t| t.is("ДанныеФормыКоллекция") || t.is("ДанныеФормыДерево")).map(|t| Ty { names: vec![if t.is("ДанныеФормыДерево") { "ДанныеФормыЭлементДерева" } else { "ДанныеФормыЭлементКоллекции" }.into()], ..t });
                        (n.clone(), Ty { names: vec![(*t).into()], keys: row.map(|r| ("ТекущиеДанные".to_owned(), r)).into_iter().collect(), query: None, items: None })
                    });
                    let items = Ty { names: vec!["ВсеЭлементыФормы".into()], keys: items.collect(), query: None, items: None };
                    ty.keys.push(("Элементы".into(), items));
                } else {
                    ty.keys.push(("Объект".into(), self.data(kind, &name, "Объект", &[], "Объект")));
                }
                Some(ty)
            }
        }
    }

    // ---------- выражения ----------
    /// Тип выражения из лексем [a, b).
    pub fn eval(&self, a: usize, b: usize, depth: u8) -> Ty {
        if depth > DEEP || a >= b {
            return Ty::default();
        }
        if let Some((d, t)) = self.known.evals.borrow().get(&(a, b))
            && *d <= depth
        {
            return t.clone();
        }
        let ty = self.find_type(a, b, depth);
        self.known.evals.borrow_mut().insert((a, b), (depth, ty.clone()));
        ty
    }

    fn find_type(&self, a: usize, b: usize, depth: u8) -> Ty {
        if self.word(a, &["не", "not"]) {
            return Ty::one("Булево");
        }
        let a = if self.sign(a, "-") || self.sign(a, "+") { a + 1 } else { a };
        let (first, next) = self.chain(a, b, depth);
        let mut out = first;
        let mut i = next;
        let mut d = 0;
        while i < b {
            let t = &self.toks[i];
            match t.low.as_str() {
                "(" | "[" => d += 1,
                ")" | "]" => d -= 1,
                "=" | "<>" | "<" | ">" | "<=" | ">=" | "и" | "или" | "and" | "or" if d == 0 => return Ty::one("Булево"),
                "*" | "/" | "%" if d == 0 => out = Ty::one("Число"),
                "-" if d == 0 && out.is("Дата") => {
                    let right = self.eval(i + 1, b, depth + 1);
                    return if right.is("Дата") { Ty::one("Число") } else { Ty::one("Дата") };
                }
                "+" | "-" if d == 0 => {
                    if !out.is("Строка") && !out.is("Дата") {
                        out = Ty::one("Число");
                    }
                }
                _ => {}
            }
            i += 1;
        }
        out
    }

    /// Обращение через точки, начиная с лексемы `i`. Возвращает тип и следующую лексему.
    pub fn chain(&self, i: usize, b: usize, depth: u8) -> (Ty, usize) {
        let Some(t) = self.toks.get(i).filter(|_| i < b) else { return (Ty::default(), i) };
        let mut at = i + 1;
        let mut ty = match t.k {
            K::Text => Ty::one("Строка"),
            K::Number => Ty::one("Число"),
            K::Date => Ty::one("Дата"),
            K::Sign if t.low == "(" => {
                let end = self.close(i);
                at = end + 1;
                self.eval(i + 1, end.min(b), depth + 1)
            }
            K::Sign if t.low == "?" => {
                // ?(условие, да, нет): берём тип первого варианта, который удалось узнать.
                let end = self.close(i + 1);
                at = end + 1;
                let parts = self.args(i + 1);
                parts.iter().skip(1).map(|p| self.eval(p.0, p.1, depth + 1)).find(|t| !t.names.is_empty() && !t.is("Неопределено")).unwrap_or_default()
            }
            K::Word => match t.low.as_str() {
                "истина" | "ложь" | "true" | "false" => Ty::one("Булево"),
                "неопределено" | "undefined" => Ty::one("Неопределено"),
                "новый" | "new" => {
                    let (ty, next) = self.created(i + 1, depth);
                    at = next;
                    ty
                }
                "ждать" | "await" => {
                    let (ty, next) = self.chain(i + 1, b, depth + 1);
                    return (ty, next);
                }
                _ if self.sign(i + 1, "(") => {
                    at = self.close(i + 1) + 1;
                    self.call(i, depth)
                }
                _ => self.name(i, depth),
            },
            _ => return (Ty::default(), i + 1),
        };
        while at < b.min(self.toks.len()) {
            if self.sign(at, ".") && self.toks.get(at + 1).is_some_and(|t| t.k == K::Word) && at + 1 < b {
                let name = self.raw(at + 1).to_owned();
                let called = self.sign(at + 2, "(");
                // ОбщегоНазначения.ОбщийМодуль("Имя") возвращает сам модуль.
                let module = (called && matches!(name.to_lowercase().as_str(), "общиймодуль" | "commonmodule")).then(|| self.string(at + 3)).flatten().and_then(|n| self.common_module(&n.to_lowercase()));
                ty = module.map_or_else(|| self.step(&ty, &name, called), |m| Ty::one(format!("ОбщийМодуль.{m}")));
                at = if called { self.close(at + 2) + 1 } else { at + 2 };
            } else if self.sign(at, "[") {
                ty = match self.string(at + 1) {
                    // У соответствия виденных в базе ключей может быть больше, чем запомнено.
                    Some(k) if self.sign(at + 2, "]") && ty.is("Соответствие") && !ty.keys.iter().any(|x| x.0.eq_ignore_ascii_case(&k)) => ty.items.as_ref().and_then(|i| i.keys.iter().find(|x| x.0 == "Значение")).map(|x| x.1.clone()).unwrap_or_default(),
                    Some(k) if self.sign(at + 2, "]") => self.step(&ty, &k, false),
                    _ => self.item(&ty),
                };
                at = self.close(at) + 1;
            } else {
                break;
            }
        }
        (ty, at)
    }

    /// Аргументы вызова: границы каждого. `open`: открывающая скобка.
    pub fn args(&self, open: usize) -> Vec<(usize, usize)> {
        let end = self.close(open).min(self.toks.len());
        let (mut out, mut d, mut from) = (vec![], 0, open + 1);
        for i in open + 1..end {
            match self.toks[i].low.as_str() {
                "(" | "[" if self.toks[i].k == K::Sign => d += 1,
                ")" | "]" if self.toks[i].k == K::Sign => d -= 1,
                "," if d == 0 && self.toks[i].k == K::Sign => {
                    out.push((from, i));
                    from = i + 1;
                }
                _ => {}
            }
        }
        if from < end || !out.is_empty() {
            out.push((from, end));
        }
        out
    }

    fn created(&self, i: usize, depth: u8) -> (Ty, usize) {
        let name = if self.sign(i, "(") {
            // Новый("ТаблицаЗначений")
            self.string(i + 1).unwrap_or_default()
        } else {
            self.raw(i).to_owned()
        };
        let open = if self.sign(i, "(") { i } else { i + 1 };
        let next = if self.sign(open, "(") { self.close(open) + 1 } else { i + 1 };
        let mut ty = Ty::one(self.help.kind(&name).map_or(name.clone(), |k| k.name.clone()));
        if open == i + 1 && self.sign(open, "(") {
            let args = self.args(open);
            if ty.is("Структура") || ty.is("ФиксированнаяСтруктура") {
                let list = args.first().and_then(|a| self.string(a.0)).unwrap_or_default();
                ty.keys = list.split(',').map(str::trim).filter(|k| !k.is_empty()).enumerate().map(|(n, k)| (k.to_owned(), args.get(n + 1).map(|a| self.eval(a.0, a.1, depth + 1)).unwrap_or_default())).collect();
                if ty.keys.is_empty() && let Some(a) = args.first() {
                    ty.keys = self.eval(a.0, a.1, depth + 1).keys;
                }
            } else if ty.is("Запрос") {
                ty.query = args.first().and_then(|a| self.query_text(a.0));
            }
        }
        (ty, next)
    }

    /// Текст запроса из константы, которая начинается с этой лексемы.
    fn query_text(&self, i: usize) -> Option<String> {
        let t = self.toks.get(i).filter(|t| t.k == K::Text)?;
        query::in_code(&self.text[t.at..t.end]).into_iter().next().map(|f| f.text)
    }

    /// Вызов своей или глобальной функции.
    fn call(&self, i: usize, depth: u8) -> Ty {
        let low = &self.toks[i].low;
        if let Some(m) = self.method_named(low).map(|i| &self.methods[i]) {
            return if m.function { self.returns(m, depth + 1) } else { Ty::default() };
        }
        let ty = self.help.global(low).map(|g| Ty::of(&g.types)).unwrap_or_default();
        if let (true, Some(this)) = (ty.names.is_empty(), self.this()) {
            // РеквизитФормыВЗначение("Объект") это сам объект, у таблицы значений останутся колонки.
            if matches!(low.as_str(), "реквизитформывзначение" | "formattributetovalue") && let Some(name) = self.string(i + 2) {
                let low = name.to_lowercase();
                let field = self.form().and_then(|f| f.fields.iter().find(|x| x.attr.name.to_lowercase() == low).cloned());
                let own = this.keys.iter().find(|k| k.0.to_lowercase() == low).map(|k| k.1.clone()).unwrap_or_default();
                return match (field.and_then(|x| x.of), self.owner()) {
                    (Some((k, n, how)), _) => Ty::one(format!("{k}{how}.{n}")),
                    (None, Some((k, n))) if self.form().is_none() && low == "объект" => Ty::one(format!("{k}Объект.{n}")),
                    _ if own.is("ДанныеФормыКоллекция") => Ty { names: vec!["ТаблицаЗначений".into()], ..own },
                    _ if own.is("ДанныеФормыДерево") => Ty { names: vec!["ДеревоЗначений".into()], ..own },
                    _ => own,
                };
            }
            return self.step(this, self.raw(i), true);
        }
        ty
    }

    /// Что возвращает функция модуля: по описанию, иначе по «Возврат».
    pub fn returns(&self, m: &Method, depth: u8) -> Ty {
        if let Some((d, t)) = self.known.returns.borrow().get(&m.from)
            && *d <= depth
        {
            return t.clone();
        }
        // Что функция вернула на самом деле, точнее догадок по тексту.
        let ty = crate::shape::known(self, m).unwrap_or_else(|| self.find_returns(m, depth));
        self.known.returns.borrow_mut().insert(m.from, (depth, ty.clone()));
        ty
    }

    pub fn find_returns(&self, m: &Method, depth: u8) -> Ty {
        let doc = self.doc(m);
        let mut ty = Ty::default();
        if let Some(i) = doc.iter().position(|l| l.trim().to_lowercase().starts_with("возвращаемое значение")) {
            let mut rest = doc[i + 1..].iter().filter(|l| !l.trim().is_empty());
            ty.names = rest.next().map(|l| meta::doc_types(l)).unwrap_or_default();
            // «* Ключ - Тип - пояснение» описывает состав структуры.
            ty.keys = rest.filter_map(|l| l.trim().strip_prefix('*')).filter_map(|l| l.trim().split_once(" - ")).map(|(k, t)| (k.trim().to_owned(), Ty::of(&meta::doc_types(t)))).collect();
        }
        if depth > DEEP / 2 || !ty.names.is_empty() && !ty.keys.is_empty() {
            return ty;
        }
        let all = self.outcomes(m, depth);
        // Пустая заготовка на выходе по ошибке говорит меньше, чем возврат с известным составом.
        let rich = |t: &&Ty| !t.keys.is_empty() || t.query.is_some() || t.items.is_some();
        match all.iter().find(rich).or_else(|| all.iter().find(|t| !t.names.is_empty())) {
            Some(f) if ty.names.is_empty() => f.clone(),
            Some(f) => Ty { keys: f.keys.clone(), query: f.query.clone(), items: f.items.clone(), ..ty },
            None => ty,
        }
    }

    /// Тип каждого «Возврат», кроме «Неопределено». Пустой тип значит, что узнать его не удалось.
    pub fn outcomes(&self, m: &Method, depth: u8) -> Vec<Ty> {
        (m.body..m.to).filter(|i| self.word(*i, &["возврат", "return"])).map(|i| self.eval(i + 1, self.statement_end(i + 1), depth + 2)).filter(|t| !t.is("Неопределено")).collect()
    }

    pub fn statement_end(&self, from: usize) -> usize {
        let mut d = 0;
        for i in from..self.toks.len() {
            let t = &self.toks[i];
            match t.low.as_str() {
                "(" | "[" if t.k == K::Sign => d += 1,
                ")" | "]" if t.k == K::Sign => d -= 1,
                ";" if t.k == K::Sign => return i,
                _ if d == 0 && self.word(i, &["цикл", "do", "тогда", "then", "конецесли", "конеццикла", "конецпроцедуры", "конецфункции", "конецпопытки", "endif", "enddo"]) => return i,
                _ => {}
            }
        }
        self.toks.len()
    }

    /// Имя без точки слева: переменная, параметр, общий модуль, глобальное свойство.
    fn name(&self, i: usize, depth: u8) -> Ty {
        if let Some((d, t)) = self.known.names.borrow().get(&i)
            && *d <= depth
        {
            return t.clone();
        }
        let low = &self.toks[i].low;
        let mut ty = self.variable(low, i, depth);
        if ty == Ty::default() {
            ty = self.outer(low);
        }
        self.known.names.borrow_mut().insert(i, (depth, ty.clone()));
        ty
    }

    /// Имя, которого нет среди переменных.
    fn outer(&self, low: &str) -> Ty {
        if let Some(t) = self.known.outer.borrow().get(low) {
            return t.clone();
        }
        let ty = self.find_outer(low);
        self.known.outer.borrow_mut().insert(low.to_owned(), ty.clone());
        ty
    }

    fn find_outer(&self, low: &str) -> Ty {
        if let Some(this) = self.this() {
            let form = self.part() == Part::Form;
            if low == "этотобъект" || low == "thisobject" || form && (low == "этаформа" || low == "thisform") {
                return this.clone();
            }
            let own = self.step(this, low, false);
            if own != Ty::default() {
                return own;
            }
            // Чистый лист без директив: ещё неизвестно, модуль это объекта или формы.
            if low == "объект" && !self.title.contains(": ") && let Some((kind, name)) = self.owner() {
                return self.data(kind, &name, "Объект", &[], "Объект");
            }
        }
        if let Some((many, _)) = meta::MANAGERS.iter().find(|m| m.0.to_lowercase() == low) {
            return Ty::one(format!("{many}Менеджер"));
        }
        if let Some(g) = self.help.global(low).filter(|g| !g.method) {
            return Ty::of(&g.types);
        }
        if let Some(o) = self.common_module(low) {
            return Ty::one(format!("ОбщийМодуль.{o}"));
        }
        // Системное перечисление: ВидДвиженияНакопления.Приход
        match self.help.kind(low).filter(|k| k.ctors.is_empty() && !k.members.is_empty() && k.members.iter().all(|m| !m.method)) {
            Some(k) => Ty::one(k.name.clone()),
            None => Ty::default(),
        }
    }

    pub fn common_module(&self, low: &str) -> Option<String> {
        self.index()?.find("ОбщийМодуль", low).map(|o| o.name.clone())
    }

    /// Тип переменной в месте `i`.
    fn variable(&self, low: &str, i: usize, depth: u8) -> Ty {
        if depth > DEEP {
            return Ty::default();
        }
        let method = self.method_of(i);
        let start = method.map_or(0, |m| m.body);
        let is_name = |k: usize| self.toks[k].k == K::Word && self.toks[k].low == low && (k == 0 || !self.sign(k - 1, "."));
        let mut found = None;
        for k in (start..i.min(self.toks.len())).rev() {
            if !is_name(k) {
                continue;
            }
            if self.word(k.wrapping_sub(1), &["каждого", "each"]) && self.word(k + 1, &["из", "in"]) {
                let end = self.statement_end(k + 2);
                // Внутри заголовка цикла переменной ещё нет.
                if end <= i {
                    found = Some((k, self.item(&self.eval(k + 2, end, depth + 1))));
                    break;
                }
            }
            let begins = k == start || self.toks[k - 1].low == ";" || self.word(k - 1, OPENERS) || self.word(k - 1, &["для", "for"]) || self.toks[k - 1].line < self.toks[k].line && self.sign(k - 1, ")");
            if begins && self.sign(k + 1, "=") {
                let end = self.statement_end(k + 2);
                if end <= i {
                    let ty = self.eval(k + 2, end, depth + 1);
                    // «Таблица = Неопределено» выше настоящего присваивания ничего не говорит.
                    if !ty.names.is_empty() && !ty.is("Неопределено") || found.is_some() {
                        found = Some((k, ty));
                        break;
                    }
                }
            }
        }
        let mut ty = found.as_ref().map(|f| f.1.clone()).unwrap_or_default();
        if ty.names.is_empty() || ty.names == ["Произвольный"] {
            if let Some(t) = self.commented(low, start, i) {
                ty = t;
            } else if let Some(m) = method {
                ty = self.parameter(m, low, depth);
            }
        }
        if ty.names.is_empty() && method.is_some() {
            // Переменная модуля.
            let all = self.known.globals.get_or_init(|| {
                let (mut out, mut k) = (std::collections::HashMap::new(), 0);
                while k < self.toks.len() {
                    if let Some(m) = self.method_of(k) {
                        k = m.to + 1;
                        continue;
                    }
                    if self.toks[k].k == K::Word && (k == 0 || !self.sign(k - 1, ".")) && self.sign(k + 1, "=") {
                        out.entry(self.toks[k].low.clone()).or_insert(k);
                    }
                    k += 1;
                }
                out
            });
            if let Some(&k) = all.get(low) {
                ty = self.eval(k + 2, self.statement_end(k + 2), depth + 1);
            }
        }
        self.enrich(low, &mut ty, found.map_or(start, |f| f.0), i, depth);
        ty
    }

    /// Пояснение типа в стиле EDT: // Таблица - ТаблицаЗначений
    fn commented(&self, low: &str, from: usize, to: usize) -> Option<Ty> {
        let (a, b) = (self.toks.get(from.saturating_sub(1)).map_or(0, |t| t.at), self.toks.get(to).map_or(self.text.len(), |t| t.at));
        let (first, last) = (self.notes.partition_point(|n| n.0 < a), self.notes.partition_point(|n| n.1 <= b));
        self.notes.get(first..last)?.iter().rev().find_map(|n| {
            let (name, ty) = self.text[n.0..n.1].trim_start_matches('/').split_once(" - ")?;
            let types = meta::doc_types(ty);
            (name.trim().to_lowercase() == low && !types.is_empty()).then(|| Ty::of(&types))
        })
    }

    fn parameter(&self, m: &Method, low: &str, depth: u8) -> Ty {
        let Some((_, default)) = m.params.iter().find(|p| p.0.to_lowercase() == low) else { return Ty::default() };
        let doc = self.doc(m);
        let at = doc.iter().position(|l| l.trim().trim_start_matches('*').split_once(" - ").is_some_and(|(n, _)| n.trim().to_lowercase() == low));
        if let Some(i) = at {
            let names = meta::doc_types(doc[i].split_once(" - ").unwrap().1);
            let keys = doc[i + 1..].iter().map(|l| l.trim()).take_while(|l| l.starts_with('*')).filter_map(|l| l[1..].split_once(" - ")).map(|(k, t)| (k.trim().to_owned(), Ty::of(&meta::doc_types(t)))).collect();
            if !names.is_empty() {
                return Ty { names, keys, query: None, items: None };
            }
        }
        if let Some(d) = default {
            let ty = self.eval(*d, d + 1, depth + 1);
            if !ty.names.is_empty() && !ty.is("Неопределено") {
                return ty;
            }
        }
        // Имя параметра обработчика говорит о типе.
        match low {
            "отказ" | "стандартнаяобработка" => Ty::one("Булево"),
            _ => Ty::default(),
        }
    }

    /// Дополнить составом: Вставить у структуры, Колонки.Добавить у таблицы, Текст у запроса.
    fn enrich(&self, low: &str, ty: &mut Ty, from: usize, to: usize, depth: u8) {
        let (st, table, q, list) = (ty.is("Структура"), ty.is("ТаблицаЗначений") || ty.is("ДеревоЗначений"), ty.is("Запрос"), ty.is("Массив") && ty.keys.is_empty());
        if !(st || table || q || list) {
            return;
        }
        for k in from..to.min(self.toks.len()) {
            if self.toks[k].low != low || k > 0 && self.sign(k - 1, ".") || !self.sign(k + 1, ".") {
                continue;
            }
            if list {
                if ty.items.is_none() && self.word(k + 2, &["добавить", "add"]) && self.sign(k + 3, "(") && let Some(a) = self.args(k + 3).first() {
                    ty.items = Some(self.eval(a.0, a.1, depth + 1)).filter(|t| !t.names.is_empty()).map(Box::new);
                }
                continue;
            }
            let (open, value) = if st && self.word(k + 2, &["вставить", "insert"]) {
                (k + 3, true)
            } else if table && self.word(k + 2, &["колонки", "columns"]) && self.word(k + 4, &["добавить", "add"]) {
                (k + 5, false)
            } else {
                if q && self.word(k + 2, &["текст", "text"]) && self.sign(k + 3, "=")
                    && let Some(t) = self.query_text(k + 4)
                {
                    ty.query = Some(t);
                }
                continue;
            };
            let args = if self.sign(open, "(") { self.args(open) } else { vec![] };
            // Имя из нескольких частей по тексту не узнать.
            let Some(name) = args.first().filter(|a| a.1 == a.0 + 1).and_then(|a| self.string(a.0)) else { continue };
            let t = match args.get(1) {
                Some(a) if value => self.eval(a.0, a.1, depth + 1),
                // Новый ОписаниеТипов("Число")
                Some(a) => (a.0..a.1).find_map(|i| self.string(i)).map(|s| Ty::of(&s.split(',').map(|x| x.trim().to_owned()).collect::<Vec<_>>())).unwrap_or_default(),
                None => Ty::default(),
            };
            if !ty.keys.iter().any(|x| x.0.to_lowercase() == name.to_lowercase()) {
                ty.keys.push((name, t));
            }
        }
    }

    // ---------- состав типов ----------
    /// Описание типа платформы с поправкой на имена конфигурации.
    fn kind(&self, name: &str) -> Option<&'a help::Kind> {
        self.help.kind(name).or_else(|| {
            let head = name.split('.').next()?;
            if let Some(tail) = head.strip_prefix("Внешняя").or_else(|| head.strip_prefix("Внешний")) && tail.ends_with("Объект") {
                // Внешняя обработка умеет то же, что и встроенная.
                return self.help.kind(tail);
            }
            if head.ends_with("ТабличнаяЧастьСтрока") { self.help.kind("СтрокаТабличнойЧасти") } else if head.ends_with("ТабличнаяЧасть") { self.help.kind("ТабличнаяЧасть") } else { None }
        })
    }

    /// Реквизиты и подчинённые объекты из конфигурации.
    pub fn own(&self, name: &str) -> std::rc::Rc<Vec<Attr>> {
        if let Some(a) = self.known.own.borrow().get(name) {
            return a.clone();
        }
        let list = std::rc::Rc::new(self.find_own(name));
        self.known.own.borrow_mut().insert(name.to_owned(), list.clone());
        list
    }

    fn find_own(&self, name: &str) -> Vec<Attr> {
        let mut p = name.split('.');
        let (Some(head), obj, part) = (p.next(), p.next(), p.next()) else { return vec![] };
        if let Some((_, kind)) = meta::MANAGERS.iter().find(|m| head == format!("{}Менеджер", m.0)) {
            let Some(index) = self.index() else { return vec![] };
            return index.objects.iter().filter(|o| o.kind == *kind).map(|o| Attr { name: o.name.clone(), title: o.title.clone(), types: vec![format!("{kind}Менеджер.{}", o.name)] }).collect();
        }
        let (Some(kind), Some(obj)) = (meta::kind_of(head), obj) else { return vec![] };
        let Some(o) = self.object(kind, obj) else { return vec![] };
        if let Some(part) = part {
            let rows = head.ends_with("Строка");
            let Some(s) = o.sections.iter().find(|s| rows && s.name == part) else { return vec![] };
            return s.attrs.iter().cloned().chain([Attr::new("НомерСтроки", &["Число"])]).collect();
        }
        match &head[kind.len()..] {
            "Ссылка" | "Объект" | "Выборка" if !kind.starts_with("Регистр") => {
                let mut out = o.attrs.clone();
                out.extend(o.sections.iter().map(|s| Attr { name: s.name.clone(), title: s.title.clone(), types: vec![format!("{kind}ТабличнаяЧасть.{}.{}", o.name, s.name)] }));
                // У стандартных реквизитов справка знает вид, но не имя.
                if let Some(root) = self.root.filter(|_| !o.owners.is_empty()) {
                    out.extend(meta::table(root, &format!("{kind}.{}", o.name)).into_iter().filter(|a| a.name == "Владелец"));
                }
                out
            }
            "Запись" | "Выборка" | "МенеджерЗаписи" | "КлючЗаписи" => o.dims.iter().chain(&o.res).chain(&o.attrs).cloned().collect(),
            "Менеджер" => {
                let own = if kind == "Перечисление" { o.values.iter().map(|v| v.name.clone()).collect() } else { o.fixed.clone() };
                own.into_iter().map(|n| Attr { name: n, title: String::new(), types: vec![format!("{kind}Ссылка.{}", o.name)] }).collect()
            }
            _ => vec![],
        }
    }

    /// Экспортные методы модулей конфигурации.
    fn exports(&self, name: &str) -> std::sync::Arc<Vec<Export>> {
        if let Some(e) = self.known.exports.borrow().get(name) {
            return e.clone();
        }
        let list = self.find_exports(name).unwrap_or_default();
        self.known.exports.borrow_mut().insert(name.to_owned(), list.clone());
        list
    }

    fn find_exports(&self, name: &str) -> Option<std::sync::Arc<Vec<Export>>> {
        if let Some(obj) = name.strip_prefix("ОбщийМодуль.") {
            return meta::module(self.root?, obj);
        }
        meta::exported(&self.module_of(name)?.1)
    }

    /// Модуль выгрузки, где описаны методы типа: заголовок и файл.
    pub fn module_of(&self, name: &str) -> Option<(String, PathBuf)> {
        let (head, obj) = name.split_once('.')?;
        let obj = obj.split('.').next()?;
        if head == "ОбщийМодуль" {
            return Some((format!("Общий модуль {obj}"), self.root?.join("CommonModules").join(obj).join("Ext/Module.bsl")));
        }
        let kind = meta::kind_of(head)?;
        if let Some(o) = self.outer.as_ref().filter(|o| o.object.kind == kind && head == format!("{kind}Объект")) {
            return Some((format!("{} {obj}: Модуль объекта", if kind == "ВнешнийОтчет" { "Внешний отчёт" } else { "Внешняя обработка" }), o.dir.join("Ext/ObjectModule.bsl")));
        }
        let (file, whose) = match &head[kind.len()..] {
            "Менеджер" => ("ManagerModule.bsl", "менеджера"),
            "Объект" => ("ObjectModule.bsl", "объекта"),
            "НаборЗаписей" => ("RecordSetModule.bsl", "набора записей"),
            _ => return None,
        };
        Some((format!("{kind} {obj}: Модуль {whose}"), self.root?.join(crate::project::dir_of(kind)?).join(obj).join("Ext").join(file)))
    }

    /// Где описан метод или общий модуль под курсором. Свои методы модуля страница находит сама.
    pub fn definition(&self, at: usize) -> Result<Value, String> {
        let mut i = self.toks.partition_point(|t| t.end <= at);
        // Курсор сразу за именем, перед скобкой: так бывает, когда имя выделили целиком.
        if i > 0 && self.toks[i - 1].end == at && self.toks[i - 1].k == K::Word {
            i -= 1;
        }
        let Some(t) = self.toks.get(i).filter(|t| t.at <= at && t.k == K::Word) else { return Ok(Value::Null) };
        let (word, call, dot) = (self.raw(i), self.sign(i + 1, "("), i > 0 && self.sign(i - 1, "."));
        if !call && (dot || self.sign(i + 1, "=") || self.variable(&t.low, i, 0) != Ty::default()) {
            return Ok(Value::Null);
        }
        if !dot && self.help.global(&t.low).is_some() {
            return Err(format!("{word} встроено в платформу. Описание: Ctrl+F1"));
        }
        let Some(root) = self.root else { return Err("Чтобы переходить в другие модули, укажите папку с выгрузкой: Настройки, Конфигурация".into()) };
        // Указатель мог ещё не построиться, а без него общие модули не узнать.
        let index = crate::project::index(root);
        // Дальше тот же указатель: спрошенный заново мог бы оказаться занят.
        let _ = self.known.index.set(Some(index.clone()));
        let when = index.when().map_or(String::new(), |d| format!(" от {d}"));
        if !call {
            let Some((title, p)) = self.common_module(&t.low).and_then(|m| self.module_of(&format!("ОбщийМодуль.{m}"))) else { return Ok(Value::Null) };
            return place(&title, &p, None)?.ok_or_else(|| format!("В выгрузке нет текста модуля {word}"));
        }
        let names = if dot {
            self.chain(self.chain_start(i - 1), i - 1, 0).0.names
        } else {
            // Без точки вызывают методы глобальных общих модулей.
            let global = |n: &str| crate::project::read(&root.join("CommonModules").join(format!("{n}.xml"))).is_ok_and(|x| x.contains("<Global>true"));
            index.objects.iter().filter(|o| o.kind == "ОбщийМодуль" && global(&o.name)).map(|o| format!("ОбщийМодуль.{}", o.name)).collect()
        };
        let places: Vec<_> = names.iter().filter_map(|n| self.module_of(n)).collect();
        for (title, p) in &places {
            if let Some(v) = place(title, p, Some(word)).unwrap_or(None) {
                return Ok(v);
            }
        }
        Err(match places.first() {
            _ if dot && self.called(i).is_some() => format!("{word} встроено в платформу. Описание: Ctrl+F1"),
            Some((_, p)) if dot && !p.is_file() => format!("В выгрузке{when} нет текста модуля с методом {word}. Выгрузите конфигурацию в файлы заново. Если модуль закрыт паролем, его текст недоступен"),
            Some((title, _)) if dot => format!("{title}: в выгрузке{when} метода {word} ещё нет. Выгрузите конфигурацию в файлы заново"),
            _ if dot && i > 1 && self.toks[i - 2].k == K::Word && !self.sign(i.wrapping_sub(3), ".") && self.variable(&self.toks[i - 2].low, i, 0) == Ty::default() => format!("Не удалось понять, чей метод {word}: общего модуля {} в выгрузке{when} нет", self.raw(i - 2)),
            _ if dot => format!("Не удалось понять, чей метод {word}"),
            _ => format!("Метода {word} нет ни в этом модуле, ни в глобальных общих модулях выгрузки"),
        })
    }

    /// Шаг через точку: реквизит, свойство или результат метода.
    fn step(&self, ty: &Ty, name: &str, called: bool) -> Ty {
        let low = name.to_lowercase();
        if !called && let Some((_, t)) = ty.keys.iter().find(|k| k.0.to_lowercase() == low) {
            return t.clone();
        }
        // Запрос, его результат, выборка и таблица знают свои поля.
        if let Some(q) = &ty.query && called {
            if ty.is("Запрос") && low == "выполнить" {
                return Ty { names: vec!["РезультатЗапроса".into()], keys: vec![], query: Some(q.clone()), items: None };
            }
            if ty.is("РезультатЗапроса") && (low == "выбрать" || low == "выгрузить") {
                let n = if low == "выбрать" { "ВыборкаИзРезультатаЗапроса" } else { "ТаблицаЗначений" };
                return Ty { names: vec![n.into()], keys: self.query_fields(q), query: None, items: None };
            }
        }
        // Состав результата узнали, выполнив функцию: текста запроса у него нет.
        if let (Some(row), true, true) = (&ty.items, called, ty.is("РезультатЗапроса")) {
            match low.as_str() {
                "выбрать" | "select" => return Ty { names: vec!["ВыборкаИзРезультатаЗапроса".into()], ..(**row).clone() },
                "выгрузить" | "unload" => return Ty { names: vec!["ТаблицаЗначений".into()], ..(**row).clone() },
                _ => {}
            }
        }
        if let (Some(row), true, "получить" | "get") = (&ty.items, called, low.as_str()) {
            return (**row).clone();
        }
        if called && let Some(m) = ty.names.first().and_then(|n| n.strip_prefix("ОбщийМодуль.")) && let Some(t) = crate::shape::known_common(m, &low) {
            return t;
        }
        if called && let Some(t) = self.rowed(ty, &low) {
            return t;
        }
        let mut out = Ty::default();
        for n in &ty.names {
            // Менеджеров тысячи, их берём из указателя, а не перебором.
            if let Some((many, kind)) = n.strip_suffix("Менеджер").and_then(|h| meta::MANAGERS.iter().find(|m| m.0 == h)) {
                let _ = many;
                if !called && let Some(o) = self.index().and_then(|i| i.find(kind, &low)) {
                    return Ty::one(format!("{kind}Менеджер.{}", o.name));
                }
            } else if !called && let Some(a) = self.own(n).iter().find(|a| a.name.to_lowercase() == low) {
                return Ty::of(&a.types);
            }
            if low == "движения" && n.starts_with("ДокументОбъект") {
                return Ty::one(n.replace("ДокументОбъект", "КоллекцияДвижений"));
            }
            if n.starts_with("КоллекцияДвижений") && !called && let Some(r) = self.moves(n).into_iter().find(|a| a.name.to_lowercase() == low) {
                return Ty::of(&r.types);
            }
            if called && let Some(e) = self.exports(n).iter().find(|e| e.name.to_lowercase() == low) {
                return Ty::of(&e.returns);
            }
            let Some(m) = self.kind(n).and_then(|k| k.members.iter().find(|m| m.name.to_lowercase() == low || m.en.to_lowercase() == low)) else { continue };
            for t in &m.types {
                let t = self.concrete(n, t);
                if !out.names.contains(&t) {
                    out.names.push(t);
                }
            }
            // Копия таблицы и её строки сохраняют колонки.
            if !ty.keys.is_empty() && ["скопировать", "добавить", "вставить", "найти", "получить", "найтистроки", "скопироватьколонки", "владелец"].contains(&low.as_str()) {
                out.keys = ty.keys.clone();
            }
        }
        // «Неопределено» среди вариантов подсказке не помогает.
        if out.names.len() > 1 {
            out.names.retain(|n| n != "Неопределено" && n != "Null");
        }
        out
    }

    /// Методы таблиц, которые отдают строки или копию: колонки известны.
    fn rowed(&self, ty: &Ty, low: &str) -> Option<Ty> {
        let n = ty.names.iter().find(|n| n.split('.').next().is_some_and(|h| h.ends_with("ТабличнаяЧасть") || h == "ДанныеФормыКоллекция" || h == "ДанныеФормыСтруктураСКоллекцией"))?;
        let row = if n.starts_with("ДанныеФормы") { Ty { names: vec!["ДанныеФормыЭлементКоллекции".into()], keys: ty.keys.clone(), query: None, items: None } } else { Ty::one(n.replacen("ТабличнаяЧасть", "ТабличнаяЧастьСтрока", 1)) };
        let name = match low {
            "добавить" | "вставить" | "получить" | "найти" | "найтипоидентификатору" | "add" | "insert" | "get" | "find" | "findbyid" => return Some(row),
            "найтистроки" | "findrows" => "Массив",
            "выгрузить" | "выгрузитьколонки" | "unload" | "unloadcolumns" => "ТаблицаЗначений",
            _ => return None,
        };
        let keys = if row.keys.is_empty() { self.own(&row.names[0]).iter().map(|a| (a.name.clone(), Ty::of(&a.types))).collect() } else { row.keys };
        Some(Ty { names: vec![name.into()], keys, query: None, items: None })
    }

    /// «СправочникОбъект» у «СправочникСсылка.Валюты» это «СправочникОбъект.Валюты».
    fn concrete(&self, owner: &str, t: &str) -> String {
        let Some((head, name)) = owner.split_once('.') else { return t.to_owned() };
        if head.ends_with("ТабличнаяЧасть") && (t == "СтрокаТабличнойЧасти" || t.ends_with("ТабличнаяЧастьСтрока")) {
            return format!("{head}Строка.{name}");
        }
        let same = meta::kind_of(head).is_some_and(|k| t.starts_with(k) && meta::kind_of(t) == Some(k)) && !t.contains('.');
        if same { format!("{t}.{}", name.split('.').next().unwrap_or(name)) } else { t.to_owned() }
    }

    fn moves(&self, n: &str) -> Vec<Attr> {
        let (Some(root), Some((_, doc))) = (self.root, n.split_once('.')) else { return vec![] };
        meta::object(root, "Документ", doc).map(|o| o.moves.iter().filter_map(|m| m.split_once('.')).map(|(k, r)| Attr { name: r.to_owned(), title: String::new(), types: vec![format!("{k}НаборЗаписей.{r}")] }).collect()).unwrap_or_default()
    }

    /// Что получит переменная в цикле «Для Каждого».
    pub fn item(&self, ty: &Ty) -> Ty {
        if let Some(t) = ty.items.as_ref().filter(|_| !ty.is("РезультатЗапроса")) {
            return (**t).clone();
        }
        for n in &ty.names {
            let head = n.split('.').next().unwrap_or(n);
            if head.ends_with("ТабличнаяЧасть") {
                return Ty::one(n.replacen("ТабличнаяЧасть", "ТабличнаяЧастьСтрока", 1));
            }
            if head == "ДанныеФормыКоллекция" {
                return Ty { names: vec!["ДанныеФормыЭлементКоллекции".into()], keys: ty.keys.clone(), query: None, items: None };
            }
            if let Some(k) = self.kind(n).filter(|k| !k.items.is_empty()) {
                let names: Vec<String> = k.items.iter().map(|t| self.concrete(n, t)).filter(|t| t != "Произвольный").collect();
                // У пары «ключ и значение» своих ключей структуры нет.
                let pair = names.iter().any(|n| n == "КлючИЗначение");
                return Ty { names, keys: if pair { vec![] } else { ty.keys.clone() }, query: None, items: None };
            }
            // Найденные строки таблицы лежат в массиве. Без справки платформы строка таблицы тоже известна.
            if matches!(n.as_str(), "Массив" | "ТаблицаЗначений") && !ty.keys.is_empty() {
                return Ty { names: vec!["СтрокаТаблицыЗначений".into()], keys: ty.keys.clone(), query: None, items: None };
            }
        }
        Ty::default()
    }

    // ---------- запросы ----------
    /// Поля последнего запроса пакета.
    pub fn query_fields(&self, text: &str) -> Vec<(String, Ty)> {
        if let Some(f) = self.known.fields.borrow().get(text) {
            return f.clone();
        }
        let list = self.find_fields(text);
        self.known.fields.borrow_mut().insert(text.to_owned(), list.clone());
        list
    }

    fn find_fields(&self, text: &str) -> Vec<(String, Ty)> {
        let batch = query::parse(text);
        batch.iter().rposition(|q| !q.selects.is_empty() && q.temp.is_empty()).map(|i| self.fields_of(&batch[i], &batch[..i], 0)).unwrap_or_default()
    }

    fn fields_of(&self, q: &query::Query, before: &[query::Query], depth: u8) -> Vec<(String, Ty)> {
        let Some(s) = q.selects.first().filter(|_| depth < 8) else { return vec![] };
        let mut out = vec![];
        for f in &s.fields {
            if f.name == "*" {
                for x in &s.sources {
                    out.extend(self.source_fields(x, before, depth + 1));
                }
            } else if !f.name.is_empty() {
                out.push((f.name.clone(), self.query_expr(&f.expr, s, before, depth + 1)));
            }
        }
        out
    }

    /// Поля таблицы, временной таблицы или вложенного запроса.
    pub fn source_fields(&self, x: &query::Source, before: &[query::Query], depth: u8) -> Vec<(String, Ty)> {
        if let Some(q) = &x.query {
            return self.fields_of(q, before, depth + 1);
        }
        let low = x.table.to_lowercase();
        if let Some(i) = before.iter().rposition(|q| !q.temp.is_empty() && q.temp.to_lowercase() == low) {
            return self.fields_of(&before[i], &before[..i], depth + 1);
        }
        self.root.map(|r| meta::table(r, &x.table)).unwrap_or_default().into_iter().map(|a| (a.name, Ty { names: a.types, ..Default::default() })).collect()
    }

    fn query_expr(&self, expr: &str, s: &query::Select, before: &[query::Query], depth: u8) -> Ty {
        let t = query::tokens(expr);
        let Some(first) = t.first() else { return Ty::default() };
        match (first.kind, first.low.as_str()) {
            (query::Kind::Number, _) => return Ty::one("Число"),
            (query::Kind::Text, _) => return Ty::one("Строка"),
            (_, "сумма" | "количество" | "среднее" | "год" | "месяц" | "день" | "sum" | "count" | "avg") => return Ty::one("Число"),
            (_, "истина" | "ложь") => return Ty::one("Булево"),
            (_, "началопериода" | "конецпериода" | "датавремя" | "добавитькдате") => return Ty::one("Дата"),
            (_, "естьnull" | "максимум" | "минимум" | "isnull" | "max" | "min") if t.len() > 3 => return self.query_expr(&expr[t[2].at..], s, before, depth + 1),
            _ => {}
        }
        // Т.Номенклатура.Артикул
        let path: Vec<&str> = t.iter().take_while(|x| x.kind == query::Kind::Word || x.text == ".").filter(|x| x.text != ".").map(|x| x.text.as_str()).collect();
        if t.get(path.len() * 2 - path.len().min(1)).is_some_and(|x| x.text != "," && x.text != ")") {
            return Ty::default();
        }
        self.query_path(&path, s, before, depth)
    }

    /// Тип по пути от псевдонима таблицы.
    fn query_path(&self, path: &[&str], s: &query::Select, before: &[query::Query], depth: u8) -> Ty {
        let Some(x) = path.first().and_then(|a| s.sources.iter().find(|x| x.alias.to_lowercase() == a.to_lowercase())) else { return Ty::default() };
        let Some(field) = path.get(1) else { return Ty::default() };
        let mut ty = self.source_fields(x, before, depth + 1).into_iter().find(|f| f.0.to_lowercase() == field.to_lowercase()).map(|f| f.1).unwrap_or_default();
        for p in &path[2..] {
            ty = self.step(&ty, p, false);
        }
        ty
    }

    // ---------- подсказки ----------
    /// Место курсора: строка и столбец с нуля, столбец в единицах UTF-16.
    pub fn offset(text: &str, line: usize, col: usize) -> usize {
        let at = if line == 0 { 0 } else { text.match_indices('\n').nth(line - 1).map_or(text.len(), |x| x.0 + 1) };
        let mut n = 0;
        for (i, c) in text[at..].char_indices() {
            if n >= col || c == '\n' {
                return at + i;
            }
            n += c.len_utf16();
        }
        text.len()
    }

    /// Начало цепочки обращений, которая кончается перед лексемой `end`.
    pub fn chain_start(&self, end: usize) -> usize {
        let mut i = end;
        loop {
            let Some(p) = i.checked_sub(1) else { return i };
            let t = &self.toks[p];
            if t.k == K::Sign && matches!(t.low.as_str(), ")" | "]") {
                let mut d = 0i32;
                let mut k = p;
                loop {
                    let l = self.toks[k].low.as_str();
                    if self.toks[k].k == K::Sign {
                        d += matches!(l, ")" | "]") as i32 - matches!(l, "(" | "[") as i32;
                    }
                    if d == 0 || k == 0 {
                        break;
                    }
                    k -= 1;
                }
                i = k;
                // Перед скобкой имя функции или ещё одно обращение по индексу.
                if i > 0 && self.toks[i - 1].k == K::Word && !self.word(i - 1, OPENERS) && self.toks[p].low == ")" || i > 0 && self.toks[p].low == "]" {
                    continue;
                }
            } else if matches!(t.k, K::Word | K::Text) {
                i = p;
            } else {
                return i;
            }
            if i > 0 && self.sign(i - 1, ".") {
                i -= 1;
                continue;
            }
            if i > 0 && self.word(i - 1, &["новый", "new"]) {
                i -= 1;
            }
            return i;
        }
    }

    /// Где стоит место: на сервере, на клиенте или неизвестно.
    fn side(&self, tok: usize) -> (bool, bool) {
        match self.method_of(tok).map_or("", |m| m.directive.as_str()) {
            "&наклиенте" | "&atclient" => (false, true),
            d if d.starts_with("&насервере") || d.starts_with("&atserver") => (true, false),
            _ => (false, false),
        }
    }

    fn fits(m: &Member, side: (bool, bool)) -> bool {
        (!side.0 || m.server) && (!side.1 || m.client) || !m.server && !m.client
    }

    /// Подсказки в месте курсора.
    pub fn complete(&self, at: usize) -> Value {
        if let Some(f) = query::in_code(self.text).into_iter().find(|f| f.from < at && at < f.to || f.from < at && f.to == self.text.len()) {
            let bar = regex::Regex::new(r"\n[ \t]*\|?").unwrap();
            let before = bar.replace_all(&self.text[f.from + 1..at], "\n").replace("\"\"", "\"");
            return json!({"query": true, "items": self.complete_query(&f.text, &before)});
        }
        // Имя в скобках: Строка["Код"], Ответ["Данные"].
        if let Some(i) = self.toks.iter().position(|t| t.k == K::Text && t.at < at && at < t.end.max(t.at + 2)).filter(|i| *i > 1 && self.sign(i - 1, "[")) {
            let ty = self.chain(self.chain_start(i - 1), i - 1, 0).0;
            let mut items: Vec<Value> = ty.keys.iter().map(|(n, t)| json!({"label": n, "kind": "field", "type": t.text(), "near": true})).collect();
            if !ty.is("Соответствие") {
                items.extend(ty.names.iter().flat_map(|n| self.own(n).iter().cloned().collect::<Vec<_>>()).map(|a| json!({"label": a.name, "kind": "field", "type": a.types.join(", "), "about": a.title, "near": true})));
            }
            once(&mut items);
            return json!({"inside": true, "items": items});
        }
        if self.notes.iter().any(|n| n.0 < at && at <= n.1) || self.toks.iter().any(|t| t.k == K::Text && t.at < at && at < t.end) {
            return json!({"items": []});
        }
        // Недописанное слово под курсором к цепочке не относится.
        let mut i = self.toks.partition_point(|t| t.end <= at);
        if i > 0 && self.toks[i - 1].end == at && self.toks[i - 1].k == K::Word {
            i -= 1;
        }
        let side = self.side(i.saturating_sub(1));
        let mut items = vec![];
        if i > 0 && self.sign(i - 1, ".") {
            let start = self.chain_start(i - 1);
            let ty = self.chain(start, i - 1, 0).0;
            self.members(&ty, side, &mut items);
            return json!({"type": ty.text(), "items": items});
        }
        if i > 0 && self.word(i - 1, &["новый", "new"]) {
            items.extend(self.help.kinds.iter().filter(|k| !k.ctors.is_empty() && !k.name.contains('.') && k.name.chars().next().is_some_and(char::is_uppercase)).map(|k| json!({"label": k.name, "kind": "class", "about": k.about, "call": k.ctors.iter().any(|c| !c.params.is_empty())})));
            return json!({"items": items});
        }
        // Локальные имена.
        let method = self.method_of(i.saturating_sub(1));
        let (from, to) = method.map_or((0, 0), |m| (m.body, i));
        let mut seen = std::collections::HashSet::new();
        for p in method.iter().flat_map(|m| &m.params) {
            if seen.insert(p.0.to_lowercase()) {
                items.push(json!({"label": p.0, "kind": "variable", "type": self.variable(&p.0.to_lowercase(), i, 0).text(), "near": true}));
            }
        }
        for k in from..to {
            let begins = k == from || self.toks[k - 1].low == ";" || self.word(k - 1, OPENERS) || self.word(k - 1, &["для", "for", "каждого", "each"]);
            if begins && self.toks[k].k == K::Word && (self.sign(k + 1, "=") || self.word(k + 1, &["из", "in"])) && seen.insert(self.toks[k].low.clone()) {
                items.push(json!({"label": self.raw(k), "kind": "variable", "type": self.variable(&self.toks[k].low, i, 0).text(), "near": true}));
            }
        }
        for m in &self.methods {
            if seen.insert(m.name.to_lowercase()) {
                items.push(json!({"label": m.name, "kind": "function", "type": if m.function { self.returns(m, 0).text() } else { String::new() }, "about": self.doc(m).join("\n"), "call": !m.params.is_empty(), "method": true, "near": true}));
            }
        }
        if let Some(this) = self.this() {
            // Реквизиты и методы своего объекта или формы пишут без точки.
            self.members(this, side, &mut items);
            let form = self.part() == Part::Form;
            for n in ["ЭтотОбъект"].into_iter().chain((!form && !self.title.contains(": ")).then_some("Объект")) {
                items.push(json!({"label": n, "kind": "variable", "type": self.outer(n.to_lowercase().as_str()).text(), "near": true}));
            }
        }
        items.extend(self.help.globals.iter().filter(|g| Self::fits(g, side)).map(|g| member_item(g, "")));
        if !side.1 {
            items.extend(meta::MANAGERS.iter().filter(|m| self.help.global(m.0).is_none()).map(|m| json!({"label": m.0, "kind": "property"})));
        }
        if let Some(index) = self.root.and_then(crate::project::ready) {
            items.extend(index.objects.iter().filter(|o| o.kind == "ОбщийМодуль").map(|o| json!({"label": o.name, "kind": "module", "type": "Общий модуль", "about": o.title})));
        }
        once(&mut items);
        json!({"items": items})
    }

    fn members(&self, ty: &Ty, side: (bool, bool), items: &mut Vec<Value>) {
        // К ключам соответствия через точку не обращаются.
        items.extend(ty.keys.iter().filter(|_| !ty.is("Соответствие")).map(|(n, t)| json!({"label": n, "kind": "field", "type": t.text(), "near": true})));
        for n in &ty.names {
            items.extend(self.own(n).iter().cloned().chain(if n.starts_with("КоллекцияДвижений") { self.moves(n) } else { vec![] }).map(|a| json!({"label": a.name, "kind": if n.contains("Менеджер") { "value" } else { "field" }, "type": a.types.join(", "), "about": a.title, "near": true})));
            items.extend(self.exports(n).iter().map(|e| json!({"label": e.name, "kind": "method", "type": e.returns.join(", "), "about": e.about, "call": !e.params.is_empty(), "method": true, "near": true})));
            if let Some(k) = self.kind(n) {
                items.extend(k.members.iter().filter(|m| Self::fits(m, side)).map(|m| member_item(m, n)));
            }
        }
        // Один и тот же метод у нескольких возможных типов показываем один раз.
        once(items);
    }

    /// Подсказки в тексте запроса. `before`: текст до курсора.
    pub fn complete_query(&self, text: &str, before: &str) -> Vec<Value> {
        let t: Vec<query::Token> = query::tokens(before);
        if t.last().is_some_and(|x| x.kind == query::Kind::Comment && x.line == before.matches('\n').count()) {
            return vec![];
        }
        let mut n = t.len();
        if before.ends_with(|c: char| c.is_alphanumeric() || c == '_') || t.last().is_some_and(|x| x.kind == query::Kind::Param) {
            n = n.saturating_sub(1);
        }
        let line = before.matches('\n').count();
        let mut out = vec![];
        // После точки имени ещё нет, и следующее слово сошло бы за поле. Ставим вместо него заглушку.
        let whole = match text.strip_prefix(before) {
            Some(rest) if before.ends_with('.') && !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') => format!("{before}Поле {rest}"),
            _ => text.to_owned(),
        };
        let batch = query::parse(&whole);
        // Запрос пакета, в котором стоит курсор, и все его части, видимые отсюда.
        let i = batch.iter().rposition(|q| q.line <= line).unwrap_or(0);
        let mut sources: Vec<&query::Source> = vec![];
        let mut selects: Vec<&query::Select> = vec![];
        if let Some(q) = batch.get(i) {
            query::walk(q, &mut |x| {
                if x.line <= line && line <= x.end_line + 1 {
                    selects.extend(&x.selects);
                }
            });
            // Ближняя часть объединения важнее дальней.
            selects.sort_by_key(|s| (s.line > line, std::cmp::Reverse(s.line)));
            sources.extend(selects.iter().flat_map(|s| &s.sources));
        }
        let field = |f: (String, Ty)| json!({"label": f.0, "kind": "field", "type": f.1.text(), "near": true});
        if n > 0 && t[n - 1].text == "." {
            let mut path = vec![];
            let mut k = n - 1;
            while k > 0 && t[k].text == "." && t[k - 1].kind == query::Kind::Word {
                path.push(t[k - 1].text.as_str());
                if k < 2 { break }
                k -= 2;
            }
            path.reverse();
            let Some(first) = path.first() else { return out };
            if let Some(x) = sources.iter().find(|x| x.alias.to_lowercase() == first.to_lowercase()) {
                if path.len() == 1 {
                    return self.source_fields(x, &batch[..i], 0).into_iter().map(field).collect();
                }
                if let Some(s) = selects.iter().find(|s| s.sources.iter().any(|y| std::ptr::eq(y, *x))) {
                    let ty = self.query_path(&path, s, &batch[..i], 0);
                    out.extend(ty.names.iter().flat_map(|n| {
                        let (kind, name) = n.split_once('.').map_or((None, ""), |(h, o)| (meta::kind_of(h), o));
                        kind.zip(self.root).map(|(k, r)| meta::table(r, &format!("{k}.{name}"))).unwrap_or_default()
                    }).map(|a| field((a.name, Ty::of(&a.types)))));
                }
                return out;
            }
            let Some(kind) = meta::MANAGERS.iter().map(|m| m.1).find(|k| k.to_lowercase() == first.to_lowercase()) else { return out };
            match path.len() {
                1 => {
                    if let Some(index) = self.root.and_then(crate::project::ready) {
                        out.extend(index.objects.iter().filter(|o| o.kind == kind).map(|o| json!({"label": o.name, "kind": "class", "about": o.title, "near": true})));
                    }
                }
                2 => {
                    if let Some(o) = self.root.and_then(|r| meta::object(r, kind, path[1])) {
                        out.extend(meta::virtual_tables(&o).into_iter().map(|(n, a)| json!({"label": n, "kind": "function", "type": format!("({})", a.join(", ")), "call": true, "near": true})));
                        out.extend(o.sections.iter().map(|s| json!({"label": s.name, "kind": "class", "type": "Табличная часть", "about": s.title, "near": true})));
                    }
                }
                _ => {}
            }
            return out;
        }
        if before.ends_with('&') || t.last().is_some_and(|x| x.kind == query::Kind::Param) {
            return query::params(text).into_iter().filter(|p| !p.is_empty()).map(|p| json!({"label": format!("&{p}"), "kind": "variable", "near": true})).collect();
        }
        out.extend(sources.iter().filter(|x| !x.alias.is_empty()).map(|x| json!({"label": x.alias, "kind": "variable", "type": if x.table.is_empty() { "Вложенный запрос" } else { &x.table }, "near": true})));
        out.extend(batch[..i].iter().filter(|q| !q.temp.is_empty()).map(|q| json!({"label": q.temp, "kind": "class", "type": "Временная таблица", "near": true})));
        out.extend(meta::MANAGERS.iter().filter(|m| !["Отчет", "Обработка"].contains(&m.1)).map(|m| json!({"label": m.1, "kind": "class"})));
        out
    }

    /// Описание вызова, внутри скобок которого стоит курсор.
    pub fn signature(&self, at: usize) -> Value {
        let mut i = self.toks.partition_point(|t| t.end <= at);
        let (mut d, mut arg) = (0, 0);
        while i > 0 {
            i -= 1;
            let t = &self.toks[i];
            if t.k == K::Sign {
                match t.low.as_str() {
                    ")" | "]" => d += 1,
                    "[" => d -= 1,
                    "," if d == 0 => arg += 1,
                    ";" if d == 0 => return Value::Null,
                    "(" if d > 0 => d -= 1,
                    "(" => break,
                    _ => {}
                }
            }
        }
        if !self.sign(i, "(") || i == 0 || self.toks[i - 1].k != K::Word {
            // Виртуальная таблица в тексте запроса описана отдельно.
            return self.query_signature(at);
        }
        if let v @ Value::Object(_) = self.query_signature(at) {
            return v;
        }
        let Some(m) = self.called(i - 1) else { return Value::Null };
        let params: Vec<Value> = m.params.iter().map(|p| json!({"label": p.name, "about": format!("{}{}{}", p.types.join(", "), if p.optional { ", необязательный" } else { "" }, if p.about.is_empty() { String::new() } else { format!("\n\n{}", p.about) })})).collect();
        json!({"label": format!("{}({})", m.name, m.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")), "about": m.about, "params": params, "active": arg})
    }

    fn query_signature(&self, at: usize) -> Value {
        let Some(f) = query::in_code(self.text).into_iter().find(|f| f.from < at && at < f.to) else { return Value::Null };
        let bar = regex::Regex::new(r"\n[ \t]*\|?").unwrap();
        self.table_signature(&bar.replace_all(&self.text[f.from + 1..at], "\n"))
    }

    /// Параметры виртуальной таблицы, внутри скобок которой кончается текст.
    pub fn table_signature(&self, before: &str) -> Value {
        let t = query::tokens(before);
        let (mut d, mut arg) = (0, 0);
        for i in (0..t.len()).rev() {
            match t[i].text.as_str() {
                ")" => d += 1,
                "(" if d > 0 => d -= 1,
                "," if d == 0 => arg += 1,
                "(" => {
                    if i < 5 || t[i - 2].text != "." || t[i - 4].text != "." {
                        return Value::Null;
                    }
                    let (kind, name, part) = (&t[i - 5].text, &t[i - 3].text, &t[i - 1].low);
                    let Some((n, args)) = self.root.and_then(|r| meta::object(r, kind, name)).and_then(|o| meta::virtual_tables(&o).into_iter().find(|v| v.0.to_lowercase() == *part)) else { return Value::Null };
                    let about = |a: &str| match a {
                        "Период" => "Дата, МоментВремени или Граница. Пусто: последние данные",
                        "НачалоПериода" | "КонецПериода" => "Дата, МоментВремени или Граница. Пусто: без ограничения",
                        "Периодичность" => "Период, День, Неделя, Месяц, Квартал, Год, Регистратор, Запись, Авто",
                        "МетодДополнения" => "Движения или ДвиженияИГраницыПериода",
                        "Условие" => "Отбор по измерениям. Он сокращает расчёт, поэтому стоит здесь, а не в ГДЕ",
                        "УсловиеСчета" | "УсловиеКорСчета" => "Отбор по счёту: Счет В ИЕРАРХИИ (&Счет)",
                        "Субконто" | "КорСубконто" => "Вид субконто или список видов",
                        _ => "",
                    };
                    return json!({"label": format!("{n}({})", args.join(", ")), "about": format!("{kind}.{name}"), "params": args.iter().map(|a| json!({"label": a, "about": about(a)})).collect::<Vec<_>>(), "active": arg});
                }
                _ => {}
            }
        }
        Value::Null
    }

    /// Метод, имя которого стоит в лексеме `i`.
    pub fn called(&self, i: usize) -> Option<Member> {
        let low = &self.toks[i].low;
        let from_export = |e: Export| Member {
            name: e.name.clone(),
            method: true,
            params: e.params.iter().map(|p| {
                let name = p.trim_start_matches("Знач ").split('=').next().unwrap_or(p).trim().to_owned();
                let about = e.about.lines().find(|l| l.trim().split(" - ").next().is_some_and(|n| n.trim().to_lowercase() == name.to_lowercase())).unwrap_or("").trim().to_owned();
                help::Param { name, about, optional: p.contains('='), types: vec![] }
            }).collect(),
            types: e.returns,
            about: e.about,
            ..Default::default()
        };
        if i > 0 && self.sign(i - 1, ".") {
            let ty = self.chain(self.chain_start(i - 1), i - 1, 0).0;
            for n in &ty.names {
                if let Some(m) = self.kind(n).and_then(|k| k.members.iter().find(|m| m.name.to_lowercase() == *low || m.en.to_lowercase() == *low)) {
                    return Some(m.clone());
                }
                if let Some(e) = self.exports(n).iter().find(|e| e.name.to_lowercase() == *low) {
                    return Some(from_export(e.clone()));
                }
            }
            return None;
        }
        if i > 0 && self.word(i - 1, &["новый", "new"]) {
            return self.help.kind(low)?.ctors.iter().max_by_key(|c| c.params.len()).map(|c| Member { name: self.raw(i).to_owned(), ..c.clone() });
        }
        if self.methods.iter().any(|m| m.name.to_lowercase() == *low) {
            return meta::exports(self.text, true).into_iter().find(|e| e.name.to_lowercase() == *low).map(from_export);
        }
        self.help.global(low).cloned()
    }

    /// Пояснение к имени под курсором.
    pub fn hover(&self, at: usize) -> Value {
        let i = self.toks.partition_point(|t| t.end <= at);
        let Some(t) = self.toks.get(i).filter(|t| t.at <= at && t.k == K::Word) else { return Value::Null };
        let span = json!([t.line, self.text[..t.at].rsplit('\n').next().unwrap_or("").encode_utf16().count(), self.raw(i).encode_utf16().count()]);
        let after_dot = i > 0 && self.sign(i - 1, ".");
        if self.sign(i + 1, "(") || i > 0 && self.word(i - 1, &["новый", "new"]) {
            let Some(m) = self.called(i) else { return Value::Null };
            let result = if m.types.is_empty() { String::new() } else { format!(": {}", m.types.join(", ")) };
            return json!({"span": span, "code": format!("{}({}){result}", m.name, m.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")), "about": m.about});
        }
        let start = if after_dot { self.chain_start(i + 1) } else { i };
        // Переменную слева от «=» описывает само присваивание.
        let ty = if !after_dot && self.sign(i + 1, "=") { self.variable(&t.low, self.statement_end(i + 2), 0) } else { self.chain(start, i + 1, 0).0 };
        let held = crate::held::hover(self, i);
        if ty.names.is_empty() && held.is_null() {
            return Value::Null;
        }
        let keys: Vec<String> = ty.keys.iter().take(30).map(|(n, t)| if t.names.is_empty() { n.clone() } else { format!("{n}: {}", t.text()) }).collect();
        // «Строка» в справке платформы это ещё и строка табличной части: для простых типов пояснение лишнее.
        let about = ty.names.first().filter(|n| !matches!(n.as_str(), "Строка" | "Число" | "Дата" | "Булево")).and_then(|n| self.kind(n)).map(|k| k.about.clone()).unwrap_or_default();
        let code = if ty.names.is_empty() { self.raw(i).to_owned() } else { format!("{}: {}", self.raw(i), ty.text()) };
        json!({"span": span, "code": code, "keys": keys, "about": about, "value": held["value"], "ask": held["ask"]})
    }

    /// Обращения к методам и реквизитам, которых у типа точно нет.
    pub fn slips(&self) -> Vec<(usize, usize, usize, String)> {
        const SURE: [&str; 8] = ["ТаблицаЗначений", "Массив", "Соответствие", "Запрос", "РезультатЗапроса", "СписокЗначений", "ВыборкаИзРезультатаЗапроса", "Структура"];
        let mut out = vec![];
        let mut taken = None;
        for i in 1..self.toks.len() {
            if !self.sign(i, ".") || !self.toks.get(i + 1).is_some_and(|t| t.k == K::Word) {
                continue;
            }
            let called = self.sign(i + 2, "(");
            let ty = self.chain(self.chain_start(i), i, 0).0;
            let [n] = &ty.names[..] else { continue };
            if let Some(module) = n.strip_prefix("ОбщийМодуль.") {
                let taken = taken.get_or_insert_with(|| self.taken());
                if let Some(text) = called.then(|| self.lost(module, i, taken)).flatten() {
                    let t = &self.toks[i + 1];
                    let col = self.text[..t.at].rsplit('\n').next().unwrap_or("").encode_utf16().count();
                    out.push((t.line, col, self.raw(i + 1).encode_utf16().count(), text));
                }
                continue;
            }
            let reference = self.root.is_some() && !called && n.split('.').count() == 2 && n.split('.').next().unwrap().ends_with("Ссылка") && !n.starts_with("ТочкаМаршрута");
            // Колонки и ключи добавляют и по-другому, поэтому без вызова молчим.
            let platform = SURE.contains(&n.as_str()) && (called || matches!(n.as_str(), "Массив" | "Запрос" | "РезультатЗапроса"));
            if !(reference || platform) {
                continue;
            }
            let Some(k) = self.kind(n) else { continue };
            let t = &self.toks[i + 1];
            let name = self.raw(i + 1);
            let own = self.own(n);
            if reference && own.is_empty() || k.members.iter().any(|m| m.name.to_lowercase() == t.low || m.en.to_lowercase() == t.low) || own.iter().any(|a| a.name.to_lowercase() == t.low) || self.common(&t.low) {
                continue;
            }
            // Похожее имя помогает найти опечатку.
            let near = k.members.iter().filter(|m| m.method == called).map(|m| m.name.clone()).chain(own.iter().map(|a| a.name.clone())).filter(|x| alike(&x.to_lowercase(), &t.low)).take(2).collect::<Vec<_>>().join(", ");
            let hint = if near.is_empty() { String::new() } else { format!(". Похоже на: {near}") };
            let col = self.text[..t.at].rsplit('\n').next().unwrap_or("").encode_utf16().count();
            out.push((t.line, col, name.encode_utf16().count(), format!("У {n} нет {} {name}{hint}", if called { "метода" } else { "реквизита" })));
        }
        out
    }

    /// Имена, которые в этом тексте где-нибудь объявлены или получают значение.
    fn taken(&self) -> std::collections::HashSet<&str> {
        let begins = |i: usize| i > 0 && (self.sign(i - 1, ",") || self.word(i - 1, &["перем", "var", "каждого", "each", "для", "for"]));
        (0..self.toks.len()).filter(|&i| self.toks[i].k == K::Word && !(i > 0 && self.sign(i - 1, ".")) && (self.sign(i + 1, "=") || begins(i))).map(|i| self.toks[i].low.as_str()).collect()
    }

    /// Что не так с вызовом метода общего модуля. `i`: точка перед именем метода.
    fn lost(&self, module: &str, i: usize, taken: &std::collections::HashSet<&str>) -> Option<String> {
        let name = self.raw(i + 1);
        let low = &self.toks[i + 1].low;
        if self.exports(&format!("ОбщийМодуль.{module}")).iter().any(|e| e.name.to_lowercase() == *low) {
            return None;
        }
        let same = module.to_lowercase();
        if self.toks[i - 1].low == same {
            // Так же могут звать переменную, параметр или реквизит формы, а их тип известен не всегда.
            let param = self.method_of(i).is_some_and(|m| m.params.iter().any(|p| p.0.to_lowercase() == same));
            let platform = || self.help.kinds.iter().any(|k| k.members.iter().any(|m| m.method && (m.name.to_lowercase() == *low || m.en.to_lowercase() == *low)));
            if param || taken.contains(same.as_str()) || !self.title.starts_with("Общий модуль ") && (self.help.kinds.is_empty() || platform()) {
                return None;
            }
        } else if self.toks[i - 1].k == K::Word {
            // Модуль лежит в переменной. Если её заполняют в нескольких местах, какой он сейчас, неизвестно.
            let v = &self.toks[i - 1].low;
            let (a, b) = self.method_of(i).map_or((0, self.toks.len()), |m| (m.from, m.to.min(self.toks.len())));
            if (a..b).filter(|&k| self.toks[k].low == *v && self.sign(k + 1, "=") && !(k > 0 && self.sign(k - 1, "."))).count() != 1 {
                return None;
            }
        }
        // Метод уже написан в открытом коде, а выгрузка ещё старая.
        if self.method_named(low).is_some() {
            return None;
        }
        let (_, p) = self.module_of(&format!("ОбщийМодуль.{module}"))?;
        let text = crate::project::read(&p).ok()?;
        // В расширении лежит только то, что оно добавило к модулю.
        if crate::project::read(&self.root?.join("CommonModules").join(format!("{module}.xml"))).is_ok_and(|x| x.contains(">Adopted<")) {
            return None;
        }
        // Быстрый разбор заголовков мог споткнуться о скобки в параметрах, поэтому перед выводом разбираем модуль целиком.
        let m = Scope::new(&text, self.help, None, "");
        if let Some(f) = m.methods.iter().find(|f| f.name.to_lowercase() == *low) {
            let open = m.word(f.body.wrapping_sub(1), &["экспорт", "export"]);
            return (!open).then(|| format!("Метод {name} модуля {module} не экспортный, снаружи его не вызвать"));
        }
        let near = m.methods.iter().map(|f| f.name.as_str()).filter(|x| alike(&x.to_lowercase(), low)).take(2).collect::<Vec<_>>().join(", ");
        Some(format!("В общем модуле {module} нет метода {name}{}", if near.is_empty() { String::new() } else { format!(". Похоже на: {near}") }))
    }

    /// Общий реквизит есть у многих объектов, в их описании его нет.
    fn common(&self, low: &str) -> bool {
        self.index().is_some_and(|i| i.find("ОбщийРеквизит", low).is_some())
    }
}

/// Оставить первую подсказку с каждым именем.
fn once(items: &mut Vec<Value>) {
    let mut seen = std::collections::HashSet::new();
    items.retain(|v| seen.insert(v["label"].as_str().unwrap_or("").to_lowercase()));
}

fn member_item(m: &Member, owner: &str) -> Value {
    let _ = owner;
    json!({"label": m.name, "kind": if m.method { "method" } else { "property" }, "type": m.types.join(", "), "about": m.about, "call": !m.params.is_empty(), "method": m.method})
}

/// Имена отличаются одной-двумя буквами или одно продолжает другое.
fn alike(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().min(b.len()) >= 5 && (a.starts_with(&b) || b.starts_with(&a)) {
        return true;
    }
    if a.len().abs_diff(b.len()) > 2 || a.len() < 4 {
        return false;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = (prev + (x != y) as usize).min(row[j] + 1).min(row[j + 1] + 1);
            prev = std::mem::replace(&mut row[j + 1], cost);
        }
    }
    row[b.len()] <= 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::help::tests::small;

    /// Тип выражения перед знаком ¦.
    fn at(code: &str, root: Option<&Path>, title: &str) -> (Ty, Vec<String>) {
        let p = code.find('¦').unwrap();
        let text = code.replace('¦', "");
        let h = small();
        let s = Scope::new(&text, &h, root, title);
        let v = s.complete(p);
        let i = s.toks.partition_point(|t| t.end <= p);
        let ty = if i > 0 && s.sign(i - 1, ".") { s.chain(s.chain_start(i - 1), i - 1, 0).0 } else { Ty::default() };
        (ty, v["items"].as_array().unwrap().iter().map(|x| x["label"].as_str().unwrap().to_owned()).collect())
    }

    #[test]
    fn platform_types() {
        let t = |c: &str| at(c, None, "").0.text();
        assert_eq!(t("Т = Новый ТаблицаЗначений;\nС = Т.Добавить();\nС.¦"), "СтрокаТаблицыЗначений");
        assert_eq!(t("Т = Новый ТаблицаЗначений;\nДля Каждого С Из Т Цикл\n\tС.¦\nКонецЦикла;"), "СтрокаТаблицыЗначений");
        assert_eq!(t("Процедура А()\n\tТ = 1;\nКонецПроцедуры\nПроцедура Б()\n\tТ = Новый Массив;\n\tТ.¦\nКонецПроцедуры"), "Массив");
        assert_eq!(t("Процедура А(П)\n\t// П - ТаблицаЗначений\n\tП.¦\nКонецПроцедуры"), "ТаблицаЗначений");
        assert_eq!(t("// Описание\n//\n// Параметры:\n//  П - Массив - список\n&НаСервере\nПроцедура А(П)\n\tП.¦\nКонецПроцедуры"), "Массив");
        assert_eq!(t("Функция Д()\n\tВозврат Новый Структура(\"Имя, Цена\", \"\", 5);\nКонецФункции\nПроцедура Б()\n\tХ = Д();\n\tХ.¦\nКонецПроцедуры"), "Структура");
        assert_eq!(t("Х = ?(А, Неопределено, Новый Массив);\nХ.¦"), "Массив");
        assert_eq!(t("(Новый Массив).¦"), "Массив");
    }

    #[test]
    fn known_keys_and_columns() {
        let l = |c: &str| at(c, None, "").1;
        let has = |c: &str, n: &[&str]| { let l = l(c); assert!(n.iter().all(|n| l.contains(&(*n).to_owned())), "{l:?}"); };
        has("С = Новый Структура(\"Имя, Цена\", \"\", 5);\nС.Вставить(\"Склад\", Неопределено);\nС.¦", &["Имя", "Цена", "Склад", "Вставить"]);
        has("Т = Новый ТаблицаЗначений;\nТ.Колонки.Добавить(\"Товар\");\nДля Каждого С Из Т Цикл\n\tС.¦", &["Товар", "Владелец"]);
        has("Запрос = Новый Запрос;\nЗапрос.Текст =\n\t\"ВЫБРАТЬ\n\t|\tТ.Код КАК Код,\n\t|\t1 КАК Число\n\t|ИЗ\n\t|\tХ КАК Т\";\nВ = Запрос.Выполнить().Выбрать();\nПока В.Следующий() Цикл\n\tВ.¦", &["Код", "Число", "Следующий"]);
        // Серверное на клиенте не предлагаем.
        assert!(!l("&НаКлиенте\nПроцедура А()\n\t¦\nКонецПроцедуры").contains(&"Справочники".into()));
        has("&НаСервере\nПроцедура А(П)\n\tБ = 1;\n\t¦\nКонецПроцедуры", &["Справочники", "Сообщить", "П", "Б", "А"]);
        assert!(l("А = \"текст.¦\";").is_empty() && l("// текст.¦").is_empty());
    }

    #[test]
    fn configuration_types() {
        let _alone = meta::tests::alone();
        let root = meta::tests::sample("types");
        crate::project::index(&root);
        let r = Some(root.as_path());
        let t = |c: &str| at(c, r, "").0.text();
        assert_eq!(t("Т = Справочники.Номенклатура.НайтиПоКоду(1);\nТ.¦"), "СправочникСсылка.Номенклатура");
        assert_eq!(t("Т = Справочники.Номенклатура.НайтиПоКоду(1).Поставщик;\nТ.¦"), "СправочникСсылка.Контрагенты");
        assert_eq!(t("Запрос = Новый Запрос(\"ВЫБРАТЬ З.Контрагент, О.КоличествоОстаток КАК К ИЗ Документ.Заказ КАК З, РегистрНакопления.Запасы.Остатки КАК О\");\nВ = Запрос.Выполнить().Выбрать();\nВ.Контрагент.¦"), "СправочникСсылка.Контрагенты");
        let l = |c: &str, title: &str| at(c, r, title).1;
        assert!(l("Справочники.¦", "").contains(&"Номенклатура".into()));
        assert!(l("Перечисления.Статусы.¦", "").contains(&"Новый".into()));
        assert!(l("Курсы.¦", "").contains(&"Получить".into()));
        assert!(l("Процедура А()\n\tДля Каждого С Из Товары Цикл\n\t\tС.¦", "Документ Заказ: Модуль объекта").contains(&"Количество".into()));
        // Внутри запроса.
        let q = |q: &str| l(&format!("З = Новый Запрос(\"{q}\");"), "");
        assert_eq!(q("ВЫБРАТЬ О.¦ ИЗ РегистрНакопления.Запасы.Остатки КАК О"), ["Номенклатура", "Склад", "КоличествоОстаток"]);
        assert!(q("ВЫБРАТЬ О.Номенклатура.¦ ИЗ РегистрНакопления.Запасы.Остатки КАК О").contains(&"Артикул".into()));
        assert!(q("ВЫБРАТЬ 1 ИЗ РегистрНакопления.Запасы.¦").contains(&"ОстаткиИОбороты".into()));
        assert_eq!(q("ВЫБРАТЬ Т.Код КАК К ПОМЕСТИТЬ ВТ ИЗ Справочник.Склады КАК Т;\n|ВЫБРАТЬ В.¦ ИЗ ВТ КАК В"), ["К"]);
        let slips = |c: &str| { let h = small(); Scope::new(c, &h, r, "").slips().into_iter().map(|s| s.3).collect::<Vec<_>>() };
        assert_eq!(slips("Т = Справочники.Номенклатура.НайтиПоКоду(1);\nА = Т.Артикл + Т.Артикул + Т.Код;"), ["У СправочникСсылка.Номенклатура нет реквизита Артикл. Похоже на: Артикул"]);
        assert_eq!(slips("М = Новый Массив;\nМ.Вставка(1);\nМ.Добавить(1);\nХ.Любое();").len(), 1);
        // Общие модули: нет метода, метод закрыт, метод на месте.
        assert_eq!(slips("Курсы.Получит(1);\nкурсы.Своя();\nКурсы.получить(1);"), ["В общем модуле Курсы нет метода Получит. Похоже на: Получить", "Метод Своя модуля Курсы не экспортный, снаружи его не вызвать"]);
        assert_eq!(slips("М = ОбщегоНазначения.ОбщийМодуль(\"Курсы\");\nМ.Нету();").len(), 1);
        // Переменная, параметр и реквизит формы с именем модуля, свой новый метод.
        for c in ["Курсы = Прочее();\nКурсы.Нету();", "Процедура А(Курсы)\n\tКурсы.Нету();\nКонецПроцедуры", "Перем А, Курсы;\nПроцедура Б()\n\tКурсы.Нету();\nКонецПроцедуры", "Для Каждого Курсы Из Всё Цикл\n\tКурсы.Нету();\nКонецЦикла;", "Курсы.Добавить();", "Функция Нету() Экспорт\nКонецФункции\nА = Курсы.Нету();", "Другой.Нету();", "М = ОбщегоНазначения.ОбщийМодуль(Имя);\nЕсли А Тогда\n\tМ = Курсы;\nКонецЕсли;\nМ.Нету();"] {
            assert_eq!(slips(c), Vec::<String>::new(), "{c}");
        }
        std::fs::write(root.join("CommonModules/Курсы/Ext/Module.bsl"), "Функция Формат(А = \"(ЧЦ=2)\", // (так)\n\tБ) Экспорт\nКонецФункции").unwrap();
        assert_eq!(slips("Курсы.Формат(1);\nКурсы.Формат2(1);"), ["В общем модуле Курсы нет метода Формат2. Похоже на: Формат"]);
        std::fs::write(root.join("CommonModules/Курсы.xml"), "<CommonModule><Properties><ObjectBelonging>Adopted</ObjectBelonging><Name>Курсы</Name></Properties></CommonModule>").unwrap();
        assert!(slips("Курсы.Нету();").is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Код для внешней обработки: её реквизиты и вся конфигурация сразу.
    #[test]
    fn outer_object_and_form() {
        let _alone = meta::tests::alone();
        let root = meta::tests::sample("around");
        let id = around::tests::sample(&root.join("objects"), &root);
        crate::project::index(&root);
        let outer = around::get(&root.join("objects"), &id, Some(&root));
        let h = small();
        let see = |code: &str, title: &str| {
            let p = code.find('¦').unwrap();
            let text = code.replace('¦', "");
            let s = Scope::new(&text, &h, Some(&root), title).within(outer.clone());
            s.complete(p)["items"].as_array().unwrap().iter().map(|x| format!("{}:{}", x["label"].as_str().unwrap(), x["type"].as_str().unwrap_or(""))).collect::<Vec<_>>()
        };
        let has = |code: &str, title: &str, want: &[&str]| { let l = see(code, title); assert!(want.iter().all(|w| l.contains(&(*w).to_owned())), "{code}\n{l:?}"); };
        let (auto, module, form) = ("Внешняя обработка Пополнение", "Внешняя обработка Пополнение: Модуль объекта", "Внешняя обработка Пополнение: Форма Форма");
        let columns = ["НомерСчета:Строка", "Сумма:Число", "Склад:СправочникСсылка.Склады", "НомерСтроки:Число"];
        // Модуль объекта: реквизиты и таблицы без точки.
        has("Процедура А()\n\t¦\nКонецПроцедуры", module, &["ДатаНачала:Дата", "Склад:СправочникСсылка.Склады", "Счета:ВнешняяОбработкаТабличнаяЧасть.Пополнение.Счета", "Курсы:Общий модуль", "ЭтотОбъект:ВнешняяОбработкаОбъект.Пополнение"]);
        for c in ["Для Каждого С Из Счета Цикл\n\tС.¦\nКонецЦикла;", "С = Счета.Добавить();\nС.¦", "С = ЭтотОбъект.Счета[0];\nС.¦", "Т = Счета.Выгрузить();\nДля Каждого С Из Т Цикл\n\tС.¦", "Для Каждого С Из Счета.НайтиСтроки(О) Цикл\n\tС.¦"] {
            has(c, module, &columns);
        }
        // Форма: через Объект, свои реквизиты и колонки, которые форма добавила сама.
        for (c, t) in [("&НаКлиенте\nПроцедура А()\n\tДля Каждого С Из Объект.Счета Цикл\n\t\tС.¦", auto), ("НС = Объект.Счета.Добавить();\nНС.¦", form), ("С = Элементы.СчетаТаблица.ТекущиеДанные;\nС.¦", form)] {
            has(c, t, &columns);
            has(c, t, &["Пометка:Булево"]);
        }
        has("&НаСервере\nПроцедура А()\n\t¦\nКонецПроцедуры", auto, &["Объект:ДанныеФормыСтруктура", "Отбор:СправочникСсылка.Склады", "Элементы:ВсеЭлементыФормы", "Курсы:Общий модуль"]);
        has("Элементы.¦", form, &["СчетаТаблица:ТаблицаФормы", "Начало:ПолеФормы"]);
        has("О = РеквизитФормыВЗначение(\"Объект\");\nО.¦", form, &["ДатаНачала:Дата", "Загрузить:"]);
        has("Т = РеквизитФормыВЗначение(\"Ответ\");\nДля Каждого С Из Т Цикл\n\tС.¦", form, &["Код:Число"]);
        // Чистый лист: ещё неизвестно, чей это модуль, работает и так, и так.
        has("Для Каждого С Из Объект.Счета Цикл\n\tС.¦", auto, &columns);
        has("Для Каждого С Из Счета Цикл\n\tС.¦", auto, &columns);
        // Рядом остаются методы конфигурации, а переход находит метод самой обработки.
        has("Курсы.¦", form, &["Получить:Структура"]);
        let c = "О = РеквизитФормыВЗначение(\"Объект\");\nО.Загрузить(1);";
        let v = Scope::new(c, &h, Some(&root), form).within(outer.clone()).definition(c.find("Загрузить").unwrap() + 2).unwrap();
        assert_eq!((v["title"].as_str(), v["line"].as_u64()), (Some("Внешняя обработка Пополнение: Модуль объекта"), Some(0)));
        // Имя переменной важнее одноимённого реквизита.
        has("Счета = Новый Массив;\nСчета.¦", module, &["Количество:Число"]);
        // Объект конфигурации: справочник и документ, со своей формой и без неё.
        let near = |c: &str, title: &str| { let p = c.find('¦').unwrap(); let t = c.replace('¦', ""); Scope::new(&t, &h, Some(&root), title).complete(p).to_string() };
        assert!(near("С = Объект.Товары.Добавить();\nС.¦", "Документ Заказ").contains("Количество"));
        assert!(near("Для Каждого С Из Объект.Товары Цикл\n\tС.Номенклатура.¦", "Документ Заказ: Форма Форма").contains("Артикул"));
        assert!(near("¦", "Справочник Номенклатура: Модуль объекта").contains("Поставщик") && !near("¦", "Справочник Номенклатура: Модуль менеджера").contains("Поставщик"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finds_definitions() {
        let _alone = meta::tests::alone();
        let root = meta::tests::sample("def");
        let put = |p: &str, t: &str| {
            std::fs::create_dir_all(root.join(p).parent().unwrap()).unwrap();
            std::fs::write(root.join(p), t).unwrap();
        };
        put("CommonModules/Общие.xml", "<CommonModule><Properties><Name>Общие</Name><Global>true</Global></Properties></CommonModule>");
        put("CommonModules/Общие/Ext/Module.bsl", "\u{feff}\r\n\r\n\tФункция  Всем() Экспорт\r\nКонецФункции");
        put("Catalogs/Номенклатура/Ext/ManagerModule.bsl", "Функция Подобрать() Экспорт\nКонецФункции");
        put("Catalogs/Номенклатура/Ext/ObjectModule.bsl", "Процедура Пересчитать() Экспорт\nКонецПроцедуры");
        crate::project::forget();
        let h = small();
        let at = |c: &str, r: Option<&Path>| { let i = c.find('¦').unwrap(); let c = c.replace('¦', ""); Scope::new(&c, &h, r, "").definition(i) };
        let found = |c: &str| { let v = at(c, Some(&root)).unwrap(); (v["title"].as_str().unwrap_or("").to_owned(), v["line"].as_u64().unwrap_or(99), v["col"].as_u64().unwrap_or(99)) };
        let is = |t: &str, l, c| (t.to_owned(), l, c);
        // Модуль с первого раза, пока указатель объектов ещё не построен. Регистр букв не важен.
        assert_eq!(found("курсы.полу¦чить(А, Б);"), is("Общий модуль Курсы", 8, 8));
        assert_eq!(found("Кур¦сы.Получить(А);"), is("Общий модуль Курсы", 0, 0));
        assert_eq!(found("Х = Все¦м();"), is("Общий модуль Общие", 2, 10));
        assert_eq!(found("М = ОбщегоНазначения.ОбщийМодуль(\"Курсы\");\nМ.Полу¦чить(1);"), is("Общий модуль Курсы", 8, 8));
        assert_eq!(found("Справочники.Номенклатура.Подо¦брать();"), is("Справочник Номенклатура: Модуль менеджера", 0, 8));
        assert_eq!(found("О = Справочники.Номенклатура.СоздатьЭлемент();\nО.Пересч¦итать();"), is("Справочник Номенклатура: Модуль объекта", 0, 10));
        // Имя выделено целиком: курсор за последней буквой.
        assert_eq!(found("Курсы.Получить¦(А, Б);").1, 8);
        assert_eq!(found("Курсы¦.Получить(А);").1, 0);
        let no = |c: &str, r| at(c, r).unwrap_err();
        assert!(no("Курсы.Не¦т();", Some(&root)).contains("метода Нет ещё нет. Выгрузите"));
        assert!(no("Новый1.Не¦т();", Some(&root)).contains("общего модуля Новый1 в выгрузке"));
        assert!(no("Курсы.Получ¦ить();", None).contains("Настройки, Конфигурация"));
        assert!(no("Сообщ¦ить(1);", Some(&root)).contains("Ctrl+F1"));
        assert!(no("Х = Непоня¦тно();", Some(&root)).contains("ни в этом модуле"));
        assert!(at("Кур¦сы = 1;", Some(&root)).unwrap().is_null() && at("А = 1¦;", Some(&root)).unwrap().is_null());
        std::fs::remove_dir_all(&root).unwrap();
        crate::project::forget();
    }

    /// Настоящая выгрузка: AI1C_DUMP=папка, AI1C_CALL=Модуль.Метод.
    #[test]
    #[ignore]
    fn real_definition() {
        let root = std::path::PathBuf::from(std::env::var("AI1C_DUMP").unwrap());
        let c = format!("{}();", std::env::var("AI1C_CALL").unwrap());
        let (h, now) = (small(), std::time::Instant::now());
        for _ in 0..2 {
            let r = Scope::new(&c, &h, Some(&root), "").definition(c.find('(').unwrap() - 1);
            println!("{:?} {:?}", r.map(|v| (v["title"].clone(), v["line"].clone(), v["col"].clone())), now.elapsed());
        }
        // Как в окне: выбран контекст внешней обработки, а рядом идут другие проверки.
        let at = std::env::temp_dir().join(format!("ai1c-near-{}", std::process::id()));
        let id = crate::around::tests::sample(&at, &root);
        let outer = crate::around::get(&at, &id, Some(&root));
        let code = format!("Функция Дать(А)\n\tВозврат Новый Соответствие;\nКонецФункции\nПроцедура П()\n\tТЗ = Дать(1);\n\tТЗ_= {}(ТЗ);\nКонецПроцедуры\n", c.trim_end_matches("();"));
        let place = code.find("(ТЗ)").unwrap() - 1;
        let bad = std::sync::Mutex::new(std::collections::HashMap::<String, usize>::new());
        std::thread::scope(|t| {
            for _ in 0..8 {
                t.spawn(|| for _ in 0..40 {
                    if let Err(e) = Scope::new(&code, &h, Some(&root), "Внешняя обработка Проба: Модуль объекта").within(outer.clone()).definition(place) {
                        *bad.lock().unwrap().entry(e).or_default() += 1;
                    }
                });
            }
        });
        println!("в 8 потоков из 320 не найдено: {:?} {:?}", bad.lock().unwrap(), now.elapsed());
        std::fs::remove_dir_all(at).ok();
    }

    #[test]
    fn signature_and_hover() {
        let h = small();
        let c = "Т = Новый ТаблицаЗначений;\nС = Т.Найти(1, ";
        let s = Scope::new(c, &h, None, "");
        let v = s.signature(c.len());
        assert_eq!((v["label"].as_str(), v["active"].as_u64()), (Some("Найти(Значение, Колонки)"), Some(1)));
        assert_eq!(s.hover(0)["code"], "Т: ТаблицаЗначений");
        assert_eq!(s.hover(Scope::offset(c, 1, 7))["code"], "Найти(Значение, Колонки): СтрокаТаблицыЗначений, Неопределено");
        let own = "// Сложить числа\n//\n// Параметры:\n//  А - Число - первое\nФункция Сложить(Знач А, Б = 2)\n\tВозврат А + Б;\nКонецФункции\nХ = Сложить(1, ";
        let s = Scope::new(own, &h, None, "");
        let v = s.signature(own.len());
        assert_eq!((v["params"][0]["label"].as_str(), v["params"].as_array().unwrap().len()), (Some("А"), 2));
        assert_eq!(s.hover(own.rfind("Сложить").unwrap())["about"].as_str().unwrap().contains("Сложить числа"), true);
        let _alone = meta::tests::alone();
        let root = meta::tests::sample("sig");
        let q = "З = Новый Запрос(\"ВЫБРАТЬ 1 ИЗ РегистрНакопления.Запасы.Остатки(&Д, \");";
        assert_eq!(Scope::new(q, &h, Some(&root), "").signature(q.find("\");").unwrap())["active"], 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
