//! Разбор ответа на текст и блоки кода, подсветка встроенного языка.
use crate::look::Palette;
use eframe::egui::{FontId, TextFormat, text::LayoutJob};

#[derive(Debug, PartialEq)]
pub enum Part {
    Text(String),
    Code { lang: String, code: String },
}

pub fn split(src: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut code: Option<(String, String)> = None;
    for line in src.lines() {
        let t = line.trim_start();
        match &mut code {
            None if t.starts_with("```") => {
                if !text.trim().is_empty() {
                    parts.push(Part::Text(text.trim_matches('\n').to_owned()));
                }
                text.clear();
                code = Some((t.trim_start_matches('`').trim().to_owned(), String::new()));
            }
            None => {
                text.push_str(line);
                text.push('\n');
            }
            Some(_) if t.trim_end() == "```" => {
                let (lang, body) = code.take().unwrap();
                parts.push(Part::Code { lang, code: body.trim_end_matches('\n').to_owned() });
            }
            Some((_, body)) => {
                body.push_str(line);
                body.push('\n');
            }
        }
    }
    // Незакрытый блок бывает, пока ответ ещё идёт.
    if let Some((lang, body)) = code {
        parts.push(Part::Code { lang, code: body.trim_end_matches('\n').to_owned() });
    } else if !text.trim().is_empty() {
        parts.push(Part::Text(text.trim_matches('\n').to_owned()));
    }
    parts
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tok {
    Keyword,
    Comment,
    Str,
    Num,
    Directive,
    Punct,
    Plain,
}

const KEYWORDS: &str = " если тогда иначеесли иначе конецесли для каждого из по цикл конеццикла пока процедура функция \
конецпроцедуры конецфункции перем возврат попытка исключение конецпопытки вызватьисключение новый экспорт знач и или не \
истина ложь неопределено null прервать продолжить перейти асинх ждать выполнить \
if then elsif else enddo endif for each in to do while procedure function endprocedure endfunction var return try except \
endtry raise new export val and or not true false undefined break continue goto async await execute ";

pub fn tokens(src: &str) -> Vec<(Tok, &str)> {
    let mut out = Vec::new();
    let mut rest = src;
    let mut line_start = true;
    let mut in_str = false;
    while let Some(c) = rest.chars().next() {
        let end_of = |f: &dyn Fn(char) -> bool| rest.find(|x| !f(x)).unwrap_or(rest.len());
        let eol = rest.find('\n').unwrap_or(rest.len());
        // Строка 1С продолжается на следующей строке с символа |
        let continued = in_str && line_start && c == '|';
        let (kind, n) = if c.is_whitespace() {
            (Tok::Plain, c.len_utf8())
        } else if c == '"' || continued {
            let body = &rest[1..eol];
            let mut close = None;
            let mut it = body.char_indices().peekable();
            while let Some((i, ch)) = it.next() {
                if ch == '"' {
                    if it.peek().is_some_and(|(_, n)| *n == '"') {
                        it.next();
                    } else {
                        close = Some(i);
                        break;
                    }
                }
            }
            in_str = close.is_none();
            (Tok::Str, close.map_or(eol, |i| i + 2))
        } else if rest.starts_with("//") {
            (Tok::Comment, eol)
        } else if line_start && (c == '&' || c == '#') {
            (Tok::Directive, eol)
        } else if c.is_ascii_digit() {
            (Tok::Num, end_of(&|x| x.is_ascii_digit() || x == '.'))
        } else if c.is_alphabetic() || c == '_' {
            let n = end_of(&|x| x.is_alphanumeric() || x == '_');
            let kw = KEYWORDS.contains(&format!(" {} ", rest[..n].to_lowercase()));
            (if kw { Tok::Keyword } else { Tok::Plain }, n)
        } else {
            (Tok::Punct, c.len_utf8())
        };
        if c == '\n' {
            line_start = true;
        } else if !c.is_whitespace() {
            line_start = false;
        }
        out.push((kind, &rest[..n]));
        rest = &rest[n..];
    }
    out
}

pub fn highlight(src: &str, size: f32, p: &Palette) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (k, s) in tokens(src) {
        let color = match k {
            Tok::Keyword | Tok::Punct => p.keyword,
            Tok::Comment => p.comment,
            Tok::Str | Tok::Num => p.string,
            Tok::Directive => p.directive,
            Tok::Plain => p.name,
        };
        job.append(s, 0.0, TextFormat { font_id: FontId::monospace(size), color, ..Default::default() });
    }
    job
}

/// Простая разметка: **жирный**, `код`, заголовки #.
pub fn rich(src: &str, size: f32, p: &Palette) -> LayoutJob {
    let ink = p.ink;
    let mut job = LayoutJob::default();
    for (n, line) in src.lines().enumerate() {
        if n > 0 {
            job.append("\n", 0.0, TextFormat::default());
        }
        let head = line.starts_with('#') && line.trim_start_matches('#').starts_with(' ');
        let line = if head { line.trim_start_matches('#').trim_start() } else { line };
        for (i, seg) in line.split('`').enumerate() {
            for (j, s) in seg.split("**").enumerate() {
                let mut f = TextFormat { font_id: FontId::proportional(size), color: ink, ..Default::default() };
                if i % 2 == 1 {
                    f.font_id = FontId::monospace(size - 1.0);
                    f.color = p.name;
                } else if head || j % 2 == 1 {
                    f.font_id = FontId::new(size, eframe::egui::FontFamily::Name("bold".into()));
                }
                job.append(s, 0.0, f);
            }
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits() {
        let p = split("Вот:\n```bsl\nА = 1;\n```\nГотово");
        assert_eq!(p, vec![Part::Text("Вот:".into()), Part::Code { lang: "bsl".into(), code: "А = 1;".into() }, Part::Text("Готово".into())]);
        assert_eq!(split("```bsl\nА").len(), 1);
    }
    #[test]
    fn lexes_losslessly() {
        let src = "&НаСервере\nФункция Ф(А) // к\n\tЗ = \"ВЫБРАТЬ \"\"x\"\"\n\t|ИЗ Т\"; Если А = 1.5 Тогда\n";
        let t = tokens(src);
        assert_eq!(t.iter().map(|x| x.1).collect::<String>(), src);
        assert!(t.contains(&(Tok::Keyword, "Функция")) && t.contains(&(Tok::Str, "|ИЗ Т\"")) && t.contains(&(Tok::Num, "1.5")));
        assert!(t.contains(&(Tok::Directive, "&НаСервере")) && t.contains(&(Tok::Comment, "// к")));
    }
}
