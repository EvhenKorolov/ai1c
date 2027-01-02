//! Точечные правки: разбор блоков SEARCH/REPLACE, список изменений «до/после»,
//! маркировка комментариями и выбор фрагмента, который помещается в память модели.
use crate::markup::{self, Part};
use crate::recall;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Verdict {
    Wait,
    Yes,
    No,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Hunk {
    /// Номер первой строки в исходном тексте, с нуля.
    pub at: usize,
    pub old: Vec<String>,
    pub new: Vec<String>,
    pub verdict: Verdict,
}

/// Изменения одного фрагмента модуля.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Review {
    pub title: String,
    pub original: String,
    pub hunks: Vec<Hunk>,
    /// Шаблон маркировки и время правки. None: без комментариев.
    pub mark: Option<(String, Stamp)>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stamp {
    pub date: String,
    pub time: String,
}

impl Stamp {
    pub fn now() -> Self {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        Self { date: format!("{:02}.{:02}.{}", t.wDay, t.wMonth, t.wYear), time: format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond) }
    }
}

pub const TEMPLATE: &str = "// Доработка START {date}\n{newCode}\n// Доработка END";

fn indent(l: &str) -> &str {
    &l[..l.len() - l.trim_start().len()]
}

/// Строка без оформления.
fn plain(line: &str) -> String {
    line.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect::<String>().trim_end_matches(';').to_owned()
}

/// Обернуть изменение по шаблону: {date}, {datetime}, {newCode}, {oldCode}.
pub fn mark(template: &str, stamp: &Stamp, old: &[String], new: &[String]) -> Vec<String> {
    // Пробелы, регистр и точка с запятой ещё не доработка: такие строки остаются снаружи меток.
    let same = |a: &String, b: &String| plain(a) == plain(b);
    let head = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| same(a, b)).count();
    if head + tail > 0 {
        let inner = mark(template, stamp, &old[head..old.len() - tail], &new[head..new.len() - tail]);
        return [&new[..head], &inner, &new[new.len() - tail..]].concat();
    }
    // Описание метода и другие комментарии тоже без меток: иначе метка попала бы в само описание.
    if old.iter().chain(new).all(|l| l.trim().is_empty() || l.trim_start().starts_with("//")) {
        return new.to_vec();
    }
    let full = |v: &[String]| v.iter().any(|l| !l.trim().is_empty());
    // Меняются только пустые строки: комментарии тут ни к чему.
    if !full(old) && !full(new) {
        return new.to_vec();
    }
    let pad = new.iter().chain(old).find(|l| !l.trim().is_empty()).map_or("", |l| indent(l)).to_owned();
    let mut out = vec![];
    let mut placed = false;
    for l in template.lines() {
        match l.trim() {
            "{newCode}" => {
                out.extend(new.iter().cloned());
                placed = true;
            }
            "{oldCode}" => out.extend(old.iter().filter(|l| !l.trim().is_empty()).map(|l| format!("{}// {}", indent(l), l.trim_start()))),
            _ => {
                let one = |v: &[String]| v.iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
                placed |= l.contains("{newCode}");
                let l = l
                    .replace("{datetime}", &format!("{} {}", stamp.date, stamp.time))
                    .replace("{date}", &stamp.date)
                    .replace("{newCode}", &one(new))
                    .replace("{oldCode}", &one(old));
                out.push(if l.trim().is_empty() { String::new() } else { format!("{pad}{l}") });
            }
        }
    }
    // Шаблон без {newCode} не должен терять код.
    if !placed {
        out.extend(new.iter().cloned());
    }
    out
}

/// Чем отличаются тексты. Близкие изменения объединяются.
pub fn diff(old: &str, new: &str) -> Vec<Hunk> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let same = |x: &str, y: &str| x.trim_end() == y.trim_end();
    let head = a.iter().zip(&b).take_while(|(x, y)| same(x, y)).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| same(x, y)).count();
    let (ma, mb) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let (n, m) = (ma.len(), mb.len());
    if n + m == 0 {
        return vec![];
    }
    // Пары одинаковых строк. На огромных различиях таблицу не строим: это одна большая замена.
    let mut pairs = vec![];
    if n * m <= 9_000_000 {
        let w = m + 1;
        let mut t = vec![0u16; (n + 1) * w];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[i * w + j] = if same(ma[i], mb[j]) { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if same(ma[i], mb[j]) {
                pairs.push((i, j));
                i += 1;
                j += 1;
            } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    pairs.push((n, m));
    let mut raw: Vec<(usize, usize, usize, usize)> = vec![];
    let (mut i, mut j) = (0, 0);
    for (x, y) in pairs {
        if x > i || y > j {
            match raw.last_mut() {
                // Между изменениями одна пустая или короткая строка: читать их удобнее вместе.
                Some(l) if i - l.1 <= 1 && (l.1..i).all(|k| ma[k].trim().chars().count() < 4) => (l.1, l.3) = (x, y),
                _ => raw.push((i, x, j, y)),
            }
        }
        (i, j) = (x + 1, y + 1);
    }
    let own = |v: &[&str]| v.iter().map(|l| l.to_string()).collect();
    raw.into_iter().map(|(a0, a1, b0, b1)| Hunk { at: head + a0, old: own(&ma[a0..a1]), new: own(&mb[b0..b1]), verdict: Verdict::Wait }).collect()
}

impl Review {
    pub fn new(title: String, original: String, changed: &str, mark: Option<(String, Stamp)>) -> Self {
        let hunks = diff(&original, changed);
        Self { title, original, hunks, mark }
    }

    /// Исходный текст, в котором применены выбранные изменения.
    fn build(&self, use_it: impl Fn(&Hunk) -> bool, marked: bool) -> String {
        let lines: Vec<&str> = self.original.lines().collect();
        let (mut out, mut i): (Vec<String>, usize) = (vec![], 0);
        for h in self.hunks.iter().filter(|h| use_it(h)) {
            out.extend(lines[i..h.at].iter().map(|l| l.to_string()));
            match &self.mark {
                Some((t, s)) if marked => out.extend(mark(t, s, &h.old, &h.new)),
                _ => out.extend(h.new.iter().cloned()),
            }
            i = h.at + h.old.len();
        }
        out.extend(lines[i.min(lines.len())..].iter().map(|l| l.to_string()));
        let mut s = out.join("\n");
        if self.original.ends_with('\n') {
            s.push('\n');
        }
        s
    }

    /// То, что сейчас должно стоять в модуле.
    pub fn accepted(&self) -> String {
        self.build(|h| h.verdict == Verdict::Yes, true)
    }

    /// Модуль с учётом правок, по которым ещё не решили: их и показываем в редакторе.
    pub fn offered(&self) -> String {
        let done = Self { hunks: self.hunks.iter().filter(|h| h.verdict == Verdict::Yes).cloned().collect(), ..self.clone() }.accepted();
        if done == self.original {
            return self.build(|h| h.verdict != Verdict::No, false);
        }
        // Принятые правки уже с пометками, остальные накладываем поверх них.
        let mut out: Vec<String> = vec![];
        let (lines, mut i) = (self.original.lines().map(str::to_owned).collect::<Vec<_>>(), 0);
        for h in self.hunks.iter().filter(|h| h.verdict != Verdict::No) {
            out.extend_from_slice(&lines[i..h.at]);
            match &self.mark {
                Some((t, s)) if h.verdict == Verdict::Yes => out.extend(mark(t, s, &h.old, &h.new)),
                _ => out.extend_from_slice(&h.new),
            }
            i = h.at + h.old.len();
        }
        out.extend_from_slice(&lines[i..]);
        out.join("\n") + if self.original.ends_with('\n') { "\n" } else { "" }
    }

    /// Предложение модели целиком, без маркировки: для проверки кода.
    #[cfg(test)]
    pub fn proposal(&self) -> String {
        self.build(|_| true, false)
    }

    pub fn count(&self, v: Verdict) -> usize {
        self.hunks.iter().filter(|h| h.verdict == v).count()
    }

    pub fn set_all(&mut self, from: Verdict, to: Verdict) {
        self.hunks.iter_mut().filter(|h| h.verdict == from).for_each(|h| h.verdict = to);
    }
}

pub type Edit = (Vec<String>, Vec<String>);

/// Блоки SEARCH/REPLACE из ответа модели.
pub fn edits(answer: &str) -> Vec<Edit> {
    let (mut out, mut cur, mut side): (Vec<Edit>, Edit, u8) = (vec![], Default::default(), 0);
    for l in answer.lines() {
        let t = l.trim();
        if t.starts_with("<<<<<") {
            (cur, side) = (Default::default(), 1);
        } else if side == 1 && t.starts_with("=====") {
            side = 2;
        } else if side > 0 && t.starts_with(">>>>>") {
            if side == 2 {
                out.push(std::mem::take(&mut cur));
            }
            side = 0;
        } else if side > 0 && !t.starts_with("```") {
            if side == 1 { cur.0.push(l.to_owned()) } else { cur.1.push(l.to_owned()) }
        }
    }
    out
}

/// Какие строки текста модель правит сейчас: [от, до). Смотрим на последний начатый блок SEARCH.
pub fn working(text: &str, answer: &str) -> Option<(usize, usize)> {
    let (_, block) = answer.rsplit_once("<<<<<")?;
    let (_, block) = block.split_once('\n')?;
    // Последняя строка без перевода ещё не дописана.
    let whole = block.rfind('\n').map_or("", |i| &block[..i]);
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let from: Vec<String> = whole.lines().take_while(|l| !l.trim().starts_with("=====")).map(norm).skip_while(String::is_empty).filter(|l| !l.starts_with("```")).collect();
    let from = &from[..from.iter().rposition(|l| !l.is_empty())? + 1];
    let lines: Vec<String> = text.lines().map(norm).collect();
    let mut at = lines.windows(from.len()).enumerate().filter(|(_, w)| *w == from).map(|(i, _)| i);
    let i = at.next()?;
    // Одинаковых мест несколько: ждём следующих строк.
    at.next().is_none().then_some((i, i + from.len()))
}

/// Применить блоки. Второе значение: что не нашлось, словами для модели.
pub fn apply(text: &str, edits: &[Edit]) -> (String, Vec<String>) {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let mut misses = vec![];
    for (from, to) in edits {
        let mut from: &[String] = from;
        while from.first().is_some_and(|l| l.trim().is_empty()) {
            from = &from[1..];
        }
        while from.last().is_some_and(|l| l.trim().is_empty()) {
            from = &from[..from.len() - 1];
        }
        if from.is_empty() {
            misses.push("в блоке SEARCH нет строк".into());
            continue;
        }
        let find = |same: &dyn Fn(&str, &str) -> bool| -> Vec<usize> {
            if from.len() > lines.len() {
                return vec![];
            }
            (0..=lines.len() - from.len()).filter(|i| from.iter().zip(&lines[*i..]).all(|(a, b)| same(a, b))).collect()
        };
        let mut at = find(&|a, b| a.trim_end() == b.trim_end());
        if at.is_empty() {
            // Модель часто теряет отступы и лишние пробелы.
            let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
            at = find(&|a, b| norm(a) == norm(b));
        }
        let first = from[0].trim();
        match at[..] {
            [i] => {
                let (was, now) = (indent(&from[0]).to_owned(), indent(&lines[i]).to_owned());
                let new: Vec<String> = to
                    .iter()
                    .map(|l| match l.strip_prefix(was.as_str()) {
                        Some(r) if was != now && !l.trim().is_empty() => format!("{now}{r}"),
                        _ => l.clone(),
                    })
                    .collect();
                lines.splice(i..i + from.len(), new);
            }
            [] => misses.push(format!("в коде нет фрагмента, который начинается строкой «{first}»")),
            _ => misses.push(format!("фрагмент «{first}» встречается несколько раз, добавь в SEARCH соседние строки")),
        }
    }
    let mut s = lines.join("\n");
    if text.ends_with('\n') {
        s.push('\n');
    }
    (s, misses)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Method {
    pub name: String,
    /// Строки вместе с описанием и директивой: [from, to).
    pub from: usize,
    pub to: usize,
    pub head: String,
}

pub fn methods(text: &str) -> Vec<Method> {
    let re = regex::Regex::new(r"(?i)^\s*(?:асинх\s+|async\s+)?(?:процедура|функция|procedure|function)\s+([\p{L}\p{N}_]+)\s*\(").unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let (mut out, mut open): (Vec<Method>, Option<(String, usize)>) = (vec![], None);
    for (i, l) in lines.iter().enumerate() {
        if open.is_none()
            && let Some(c) = re.captures(l)
        {
            let mut from = i;
            while from > 0 && ["//", "&"].iter().any(|p| lines[from - 1].trim_start().starts_with(p)) {
                from -= 1;
            }
            let end = (i..lines.len().min(i + 10)).find(|k| lines[*k].contains(')')).unwrap_or(i);
            open = Some((c[1].to_owned(), from));
            out.push(Method { name: c[1].to_owned(), from, to: lines.len(), head: lines[i..=end].iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ") });
        }
        let t = l.trim().to_lowercase();
        if open.is_some() && ["конецпроцедуры", "конецфункции", "endprocedure", "endfunction"].iter().any(|k| t.starts_with(k)) {
            open = None;
            out.last_mut().unwrap().to = i + 1;
        }
    }
    out
}

pub fn lines_of(text: &str, from: usize, to: usize) -> String {
    text.lines().skip(from).take(to - from).collect::<Vec<_>>().join("\n")
}

/// Метод, в котором стоит каретка.
pub fn method_at(text: &str, line: usize) -> Option<Method> {
    methods(text).into_iter().find(|m| (m.from..m.to).contains(&line))
}

/// Методы модуля, которых нет в показанном фрагменте [from, to).
pub fn others(text: &str, from: usize, to: usize) -> Vec<Method> {
    let (own, mut rest): (Vec<_>, Vec<_>) = methods(text).into_iter().partition(|m| m.to > from && m.from < to);
    // Имя, которое есть и тут и там, не повтор модели: так пишут варианты внутри #Если.
    rest.retain(|m| !own.iter().any(|o| o.name.to_lowercase() == m.name.to_lowercase()));
    rest
}

/// Убрать из фрагмента методы, которые уже есть в остальном модуле: дважды один метод 1С не примет.
pub fn without(part: &str, others: &[Method]) -> String {
    let mut lines: Vec<&str> = part.split('\n').collect();
    for m in methods(part).iter().rev().filter(|m| others.iter().any(|o| o.name.to_lowercase() == m.name.to_lowercase())) {
        let mut from = m.from;
        while from > 0 && lines[from - 1].trim().is_empty() {
            from -= 1;
        }
        lines.drain(from..m.to.min(lines.len()));
    }
    lines.join("\n")
}

/// Новые методы из ответа, без повторов того, что в модуле уже есть.
pub fn fresh(answer: &str, others: &[Method]) -> Result<String, String> {
    let list = edits(answer);
    let code: Vec<String> = if list.is_empty() {
        markup::split(answer).into_iter().filter_map(|p| if let Part::Code { code, .. } = p { Some(code) } else { None }).collect()
    } else {
        list.into_iter().map(|e| e.1.join("\n")).collect()
    };
    let code = without(&code.join("\n\n"), others);
    let new: Vec<String> = methods(&code).iter().map(|m| lines_of(&code, m.from, m.to)).collect();
    if new.is_empty() { Err("в ответе нет нового метода".into()) } else { Ok(new.join("\n\n")) }
}

/// Поставить новые методы в модуль: экспортные после последнего экспортного, остальные после последнего метода.
pub fn insert(text: &str, new: &str) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    let all = methods(text);
    let open = |m: &Method| ["экспорт", "export"].iter().any(|w| m.head.to_lowercase().trim_end().ends_with(w));
    let last = all.iter().rfind(|m| open(m)).filter(|_| methods(new).iter().any(open)).or(all.last());
    // Методов нет: код модуля должен остаться после них, а объявления переменных до.
    let at = last.map_or_else(
        || {
            let code = |l: &&str| {
                let t = l.trim().to_lowercase();
                !(t.is_empty() || t.starts_with("//") || t.starts_with('&') || t.starts_with('#') || t.starts_with("перем ") || t.starts_with("var "))
            };
            lines.iter().position(|l| code(&l)).unwrap_or(lines.len())
        },
        |m| m.to,
    );
    let mut put: Vec<&str> = new.trim_matches('\n').lines().collect();
    if at > 0 && !lines[at - 1].trim().is_empty() {
        put.insert(0, "");
    }
    if lines.get(at).is_some_and(|l| !l.trim().is_empty()) {
        put.push("");
    }
    lines.splice(at..at, put);
    lines.join("\n") + if text.ends_with('\n') { "\n" } else { "" }
}

/// Большой модуль целиком модели не показать: берём подходящие к просьбе методы и заголовки остальных.
pub fn focus(text: &str, request: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let all = methods(text);
    let order = ranked(text, request, &all);
    let mut heads = String::new();
    for m in &all {
        if heads.chars().count() + m.head.chars().count() > limit / 4 {
            break;
        }
        heads += &format!("// {}\n", m.head);
    }
    let mut left = limit.saturating_sub(heads.chars().count());
    let mut take = vec![];
    for (i, _) in order {
        let n = lines_of(text, all[i].from, all[i].to).chars().count();
        if n < left {
            left -= n;
            take.push(i);
        }
    }
    take.sort();
    if take.is_empty() {
        return text.chars().take(limit).collect();
    }
    let body: Vec<String> = take.iter().map(|i| lines_of(text, all[*i].from, all[*i].to)).collect();
    format!("// Все методы модуля:\n{heads}// Показаны только подходящие:\n\n{}", body.join("\n\n"))
}

/// Образцы для нового метода: самые похожие на просьбу, а если похожих нет, любой один, чтобы был виден стиль.
pub fn nearby(text: &str, request: &str, limit: usize) -> String {
    let all = methods(text);
    let (mut take, mut left) = (vec![], limit);
    for (i, hit) in ranked(text, request, &all) {
        let n = lines_of(text, all[i].from, all[i].to).chars().count();
        if n <= left && (hit > 0.0 || take.is_empty()) {
            left -= n;
            take.push(i);
        }
    }
    take.sort();
    take.iter().map(|i| lines_of(text, all[*i].from, all[*i].to)).collect::<Vec<_>>().join("\n\n")
}

/// Методы от самого подходящего к просьбе: номер и сколько совпало.
fn ranked(text: &str, request: &str, all: &[Method]) -> Vec<(usize, f32)> {
    let want = recall::stems(request);
    let low = request.to_lowercase();
    let mut order: Vec<(usize, f32)> = all
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let have = recall::stems(&lines_of(text, m.from, m.to));
            let name = recall::stems(&m.name);
            let hit = want.iter().filter(|w| have.contains(*w)).count() as f32 + 2.0 * want.iter().filter(|w| name.contains(*w)).count() as f32;
            (i, hit + if low.contains(&m.name.to_lowercase()) { 100.0 } else { 0.0 })
        })
        .collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    order
}

/// Ответ модели превращаем в новый текст фрагмента. Ошибка: слова для повторного вопроса.
pub fn from_answer(text: &str, answer: &str) -> Result<String, String> {
    let list = edits(answer);
    if !list.is_empty() {
        let (new, misses) = apply(text, &list);
        return if misses.is_empty() { Ok(new) } else { Err(misses.join("; ")) };
    }
    // Блоков нет, но есть код: замена всего фрагмента или методов с теми же именами.
    let code = markup::split(answer).into_iter().find_map(|p| match p {
        Part::Code { code, .. } if !code.trim().is_empty() => Some(code),
        _ => None,
    });
    let Some(code) = code else { return Err("нет ни одного блока SEARCH/REPLACE".into()) };
    let (old, new) = (methods(text), methods(&code));
    if new.is_empty() {
        let n = |s: &str| s.lines().filter(|l| !l.trim().is_empty()).count();
        // Обрывок вместо целого фрагмента не принимаем.
        return if old.is_empty() && n(&code) * 2 >= n(text) { Ok(code) } else { Err("нет ни одного блока SEARCH/REPLACE".into()) };
    }
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    for m in old.iter().rev() {
        if let Some(x) = new.iter().find(|x| x.name.to_lowercase() == m.name.to_lowercase()) {
            // Описание и директива остаются, если модель их не повторила.
            let kept = lines[m.from..m.to].iter().take_while(|l| ["//", "&"].iter().any(|p| l.trim_start().starts_with(p))).count();
            let body = lines_of(&code, x.from, x.to);
            let own = body.lines().next().is_some_and(|l| ["//", "&"].iter().any(|p| l.trim_start().starts_with(p)));
            lines.splice(m.from + if own { 0 } else { kept }..m.to, body.lines().map(str::to_owned));
        }
    }
    for x in new.iter().filter(|x| !old.iter().any(|m| m.name.to_lowercase() == x.name.to_lowercase())) {
        lines.push(String::new());
        lines.extend(lines_of(&code, x.from, x.to).lines().map(str::to_owned));
    }
    Ok(lines.join("\n") + if text.ends_with('\n') { "\n" } else { "" })
}

/// Заменить фрагмент в тексте модуля. Он должен встречаться ровно один раз.
pub fn swap(module: &str, from: &str, to: &str) -> Result<String, String> {
    if from.trim().is_empty() {
        return Err("Исходный фрагмент пуст".into());
    }
    let mut it = module.match_indices(from);
    match (it.next(), it.next()) {
        (Some((i, _)), None) => Ok(format!("{}{to}{}", &module[..i], &module[i + from.len()..])),
        (None, _) => Err("Код в модуле уже изменился, исходный фрагмент не найден. Откройте нужный модуль или повторите правку".into()),
        _ => Err("Такой фрагмент встречается в модуле несколько раз. Выделите побольше строк и повторите".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_method_finds_its_place() {
        let m = "#Область А\nПроцедура Раз() Экспорт\nКонецПроцедуры\n#КонецОбласти\n\nФункция Два()\nКонецФункции\n\nРаз();\n";
        let own = fresh("Вот:\n```bsl\n// Три.\nФункция Три()\nКонецФункции\n\nФункция два()\nКонецФункции\n```", &methods(m)).unwrap();
        assert_eq!(own, "// Три.\nФункция Три()\nКонецФункции");
        assert_eq!(insert(m, &own), m.replace("\n\nРаз();", &format!("\n\n{own}\n\nРаз();")));
        let open = "Функция Три() Экспорт\nКонецФункции";
        assert_eq!(insert(m, open), m.replace("\n#КонецОбласти", &format!("\n\n{open}\n\n#КонецОбласти")));
        assert_eq!(insert("Перем А;\n\nА = 1;\n", open), format!("Перем А;\n\n{open}\n\nА = 1;\n"));
        // Образцы: похожий метод целиком, посторонние не нужны, но хоть один виден.
        assert_eq!(nearby(m, "сделай как Два", 500), "Функция Два()\nКонецФункции");
        assert_eq!(nearby(m, "ничего похожего", 500).matches("Конец").count(), 1);
        assert_eq!(nearby("А = 1;", "что угодно", 500), "");
        assert!(fresh("```bsl\nА = 1;\n```", &[]).is_err());
    }
    const M: &str = "// Описание\n&НаСервере\nПроцедура А()\n\tБ = 1;\n\tВ = 2;\nКонецПроцедуры\n\nФункция Г(Д,\n\tЕ)\n\tВозврат Д;\nКонецФункции\n";
    fn v(s: &str) -> Vec<String> {
        s.lines().map(str::to_owned).collect()
    }
    fn stamp() -> Stamp {
        Stamp { date: "01.02.2027".into(), time: "03:04:05".into() }
    }

    #[test]
    fn review_steps() {
        let new = M.replace("Б = 1;", "Б = 10;").replace("Возврат Д;", "Возврат Д + Е;");
        let mut r = Review::new("А".into(), M.into(), &new, None);
        assert_eq!(r.hunks.len(), 2, "{:#?}", r.hunks);
        assert_eq!((r.accepted(), r.proposal()), (M.to_owned(), new.clone()));
        r.hunks[1].verdict = Verdict::Yes;
        assert_eq!(r.accepted(), M.replace("Возврат Д;", "Возврат Д + Е;"));
        r.set_all(Verdict::Wait, Verdict::Yes);
        assert_eq!(r.accepted(), new);
        r.set_all(Verdict::Yes, Verdict::No);
        assert_eq!(r.accepted(), M);
        // Вставка в пустое, удаление в конце.
        assert_eq!(Review::new("".into(), "а\nб".into(), "а", None).proposal(), "а");
        assert_eq!(Review::new("".into(), "а".into(), "я\nа\nб", None).proposal(), "я\nа\nб");
        assert!(diff(M, M).is_empty());
    }
    #[test]
    fn marks_changes() {
        let t = "// Доработка START {datetime}\n{oldCode}\n{newCode}\n// Доработка END";
        let m = mark(t, &stamp(), &v("\tБ = 1;"), &v("\tБ = 2;\n\tВ = 3;"));
        assert_eq!(m, v("\t// Доработка START 01.02.2027 03:04:05\n\t// Б = 1;\n\tБ = 2;\n\tВ = 3;\n\t// Доработка END"));
        assert_eq!(mark(TEMPLATE, &stamp(), &v("\tБ = 1;"), &[]), v("\t// Доработка START 01.02.2027\n\t// Доработка END"));
        assert_eq!(mark("// {date}", &stamp(), &[], &v("А = 1;")), v("// 01.02.2027\nА = 1;"));
        // Оформление и описания не помечаются, а заголовок метода остаётся перед меткой.
        assert_eq!(mark(t, &stamp(), &v("процедура А(Б,В)\nКонецЦикла"), &v("Процедура А(Б, В)\nКонецЦикла;")), v("Процедура А(Б, В)\nКонецЦикла;"));
        assert_eq!(mark(t, &stamp(), &[], &v("// Считает.\n//")), v("// Считает.\n//"));
        let got = mark("// {date}\n{newCode}", &stamp(), &v("Процедура А(Б,В)\n\tВ = 1;"), &v("Процедура А(Б, В)\n\tВ = 2;"));
        assert_eq!(got, v("Процедура А(Б, В)\n\t// 01.02.2027\n\tВ = 2;"));
        assert_eq!(mark(TEMPLATE, &stamp(), &[], &v("\n")), v("\n"));
    }
    #[test]
    fn search_replace() {
        let a = "Правлю:\n```bsl\n<<<<<<< SEARCH\nБ = 1;\nВ  = 2;\n=======\nБ = 5;\n>>>>>>> REPLACE\n```\n";
        assert_eq!(from_answer(M, a).unwrap(), M.replace("\tБ = 1;\n\tВ = 2;", "\tБ = 5;"));
        assert!(from_answer(M, "<<<<<<< SEARCH\nНет\n=======\n1\n>>>>>>> REPLACE").unwrap_err().contains("«Нет»"));
        assert!(from_answer("а\nа", "<<<<<<< SEARCH\nа\n=======\n1\n>>>>>>> REPLACE").unwrap_err().contains("несколько раз"));
        assert!(from_answer(M, "Всё хорошо").is_err());
    }
    #[test]
    fn whole_method_instead_of_blocks() {
        let a = "```bsl\nПроцедура А()\n\tБ = 7;\nКонецПроцедуры\n\nФункция Новая()\nКонецФункции\n```";
        let r = from_answer(M, a).unwrap();
        assert!(r.starts_with("// Описание\n&НаСервере\nПроцедура А()\n\tБ = 7;\nКонецПроцедуры") && r.contains("Возврат Д;") && r.contains("Функция Новая()"), "{r}");
        assert!(from_answer(M, "```bsl\nБ = 7;\n```").is_err());
        assert_eq!(from_answer("Б = 1;", "```bsl\nБ = 7;\n```").unwrap(), "Б = 7;");
    }
    #[test]
    fn finds_methods() {
        let m = methods(M);
        assert_eq!((m[0].from, m[0].to, m[1].head.as_str()), (0, 6, "Функция Г(Д, Е)"));
        assert_eq!(method_at(M, 9).unwrap().name, "Г");
        assert!(method_at(M, 6).is_none());
        let big: String = (0..50).map(|i| format!("Процедура Метод{i}()\n\tСклад{i} = 1;\nКонецПроцедуры\n")).collect::<String>() + "Процедура ЗаписатьЦены()\n\tЦены.Записать();\nКонецПроцедуры\n";
        let f = focus(&big, "исправь запись цен", 900);
        assert!(f.contains("Цены.Записать()") && f.chars().count() < 1100, "{f}");
    }
    #[test]
    fn shows_working_lines() {
        let t = "А = 1;\nБ = 2;\n\nА = 1;\nВ = 3;";
        assert_eq!(working(t, "Правлю\n<<<<<<< SEARCH\nБ = 2"), None);
        assert_eq!(working(t, "<<<<<<< SEARCH\n  Б = 2;\n"), Some((1, 2)));
        assert_eq!(working(t, "<<<<<<< SEARCH\nА = 1;\n"), None);
        assert_eq!(working(t, "<<<<<<< SEARCH\nБ = 2;\n=======\n>>>>>>> REPLACE\n<<<<<<< SEARCH\nА = 1;\nВ = 3;\n=======\nА = 5;\n"), Some((3, 5)));
    }
    #[test]
    fn swaps_once() {
        assert_eq!(swap("а б в", "б", "г").unwrap(), "а г в");
        assert!(swap("б б", "б", "г").is_err() && swap("а", "б", "г").is_err());
    }
}
