//! Проверка кода через BSL Language Server из папки bsl-language-server рядом с программой.
//!
//! Сервер запускается один раз и общается по LSP через stdin и stdout, порты не открывает.
//! Код передаётся в сообщениях, на диск не пишется.
use crate::engine::{Job, home};
use crate::lint;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::SeqCst};
use std::time::Duration;
use tokio::sync::{Mutex, mpsc};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Первая проверка ждёт, пока сервер прочитает справку платформы.
const FIRST: Duration = Duration::from_secs(90);
const NEXT: Duration = Duration::from_secs(20);
/// После такого простоя сервер закрывается и отдаёт память.
const IDLE: Duration = Duration::from_secs(600);

/// Что исправляем сами. Остальные замечания касаются стиля и чужих имён, во фрагменте от них больше шума.
const FIX: [&str; 7] =
    ["ParseError", "QueryParseError", "CreateQueryInCycle", "FunctionShouldHaveReturn", "SelfAssign", "IdenticalExpressions", "UnreachableCode"];
/// Только показываем: иногда так и задумано.
const NOTE: [&str; 1] = ["VirtualTableCallWithoutParameters"];

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// Номер строки с единицы.
    pub line: usize,
    pub text: String,
    pub fix: bool,
}

/// Замечание сервера целиком, для списка под редактором.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Note {
    /// Строки и позиции с единицы.
    pub line: usize,
    pub col: usize,
    pub end_line: usize,
    pub end_col: usize,
    /// 1 ошибка, 2 предупреждение, 3 и 4 советы.
    pub level: u8,
    pub code: String,
    pub text: String,
}

/// Сервер не видит форму и метаданные, поэтому эти замечания почти всегда ложные.
const BLIND: [&str; 3] = ["UnusedLocalMethod", "MissingVariablesDescription", "UnknownPreprocessorSymbol"];
/// Исправления сервера, которые не меняют смысл кода.
const SAFE: [&str; 7] =
    ["SemicolonPresence", "EmptyStatement", "CanonicalSpellingKeywords", "MissingSpace", "SpaceAtStartComment", "ConsecutiveEmptyLines", "TrailingWhitespace"];

/// Что сейчас с сервером, для значка в заголовке.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Off,
    Starting,
    Ready,
    Busy,
}

struct Proc {
    child: Child,
    input: Option<ChildStdin>,
    out: mpsc::UnboundedReceiver<Value>,
    warm: bool,
    /// Номер последнего запроса.
    id: u64,
    // Запускатель сервера создаёт дочерний процесс, задание Windows закрывает оба.
    _job: Option<Job>,
}

impl Drop for Proc {
    fn drop(&mut self) {
        self.input = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
pub struct Checker {
    slot: Mutex<Option<Proc>>,
    uses: AtomicU64,
    state: AtomicU8,
    /// Вызывается при смене состояния.
    pub on_state: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
}

fn exe() -> PathBuf {
    home().join("bsl-language-server").join("bsl-language-server.exe")
}

pub fn installed() -> bool {
    exe().is_file()
}

impl Proc {
    fn send(&mut self, mut m: Value) -> Result<(), String> {
        m["jsonrpc"] = "2.0".into();
        let body = m.to_string();
        let input = self.input.as_mut().ok_or("сервер закрыт")?;
        write!(input, "Content-Length: {}\r\n\r\n{body}", body.len()).and_then(|_| input.flush()).map_err(|e| e.to_string())
    }

    async fn wait(&mut self, limit: Duration, want: impl Fn(&Value) -> bool) -> Result<Value, String> {
        let end = tokio::time::Instant::now() + limit;
        loop {
            let m = tokio::time::timeout_at(end, self.out.recv()).await.map_err(|_| "сервер не ответил вовремя")?.ok_or("сервер закрылся")?;
            if want(&m) {
                return Ok(m);
            }
            // На запросы самого сервера отвечаем пустым результатом, иначе он ждёт.
            if m.get("method").is_some() && m.get("id").is_some() {
                self.send(json!({"id": m["id"], "result": null}))?;
            }
        }
    }

    async fn start() -> Result<Self, String> {
        let dir = crate::config::Config::path().with_file_name("bsl");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let conf = dir.join(".bsl-language-server.json");
        std::fs::write(&conf, r#"{"language":"ru","sendErrors":"never"}"#).map_err(|e| e.to_string())?;
        let log = std::fs::File::create(dir.join("server.log")).map_err(|e| e.to_string())?;
        let mut child = Command::new(exe())
            .arg("lsp")
            .arg("-c")
            .arg(&conf)
            .current_dir(&dir)
            // Без этого Java берёт около 800 МБ. Меньше 640 МБ нельзя: при запуске серверу нужно до 400 МБ сразу, и в тесной
            // памяти он половину времени чистит её, а не работает. Лишнее после запуска Java отдаёт обратно.
            .env("_JAVA_OPTIONS", "-Xmx640m -XX:+UseSerialGC -XX:MinHeapFreeRatio=10 -XX:MaxHeapFreeRatio=30 -XX:TieredStopAtLevel=1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .creation_flags(CREATE_NO_WINDOW | crate::engine::BELOW_NORMAL)
            .spawn()
            .map_err(|e| e.to_string())?;
        let job = Job::new();
        if let Some(j) = &job {
            j.add(&child);
        }
        let (tx, out) = mpsc::unbounded_channel();
        let mut r = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            while let Some(m) = read(&mut r) {
                if tx.send(m).is_err() {
                    break;
                }
            }
        });
        let mut p = Proc { input: child.stdin.take(), child, out, warm: false, id: 1, _job: job };
        p.send(json!({"id": 1, "method": "initialize", "params": {"processId": std::process::id(), "rootUri": null,
            "capabilities": {"textDocument": {"publishDiagnostics": {}}}}}))?;
        p.wait(FIRST, |m| m["id"] == 1 && m.get("method").is_none()).await?;
        p.send(json!({"method": "initialized", "params": {}}))?;
        Ok(p)
    }

    async fn diagnostics(&mut self, code: &str, n: u64) -> Result<Vec<Value>, String> {
        let uri = uri(n);
        self.send(json!({"method": "textDocument/didOpen", "params": {"textDocument": {"uri": uri, "languageId": "bsl", "version": 1, "text": code}}}))?;
        let limit = if self.warm { NEXT } else { FIRST };
        let m = self.wait(limit, |m| m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri.as_str()).await?;
        self.warm = true;
        Ok(m["params"]["diagnostics"].as_array().cloned().unwrap_or_default())
    }

    fn close(&mut self, n: u64) -> Result<(), String> {
        self.send(json!({"method": "textDocument/didClose", "params": {"textDocument": {"uri": uri(n)}}}))
    }

    async fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.id += 1;
        let id = self.id;
        self.send(json!({"id": id, "method": method, "params": params}))?;
        let mut m = self.wait(NEXT, |m| m["id"] == id && m.get("method").is_none()).await?;
        Ok(m["result"].take())
    }
}

fn uri(n: u64) -> String {
    format!("file:///C:/ai1c/{n}.bsl")
}

/// Применить правки LSP. Позиции считаются в единицах UTF-16.
fn apply(text: &str, edits: &[Value]) -> String {
    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let at = |p: &Value| -> usize {
        let (l, c) = (p["line"].as_u64().unwrap_or(0) as usize, p["character"].as_u64().unwrap_or(0) as usize);
        let Some(&from) = starts.get(l) else { return text.len() };
        let line = text[from..].split('\n').next().unwrap_or("");
        let mut units = 0;
        for (i, ch) in line.char_indices() {
            if units >= c {
                return from + i;
            }
            units += ch.len_utf16();
        }
        from + line.len()
    };
    let mut list: Vec<(usize, usize, &str)> = edits.iter().map(|e| (at(&e["range"]["start"]), at(&e["range"]["end"]), e["newText"].as_str().unwrap_or(""))).collect();
    list.sort();
    let (mut out, mut done) = (String::new(), 0);
    for (a, b, new) in list {
        if a < done || b < a {
            continue;
        }
        out.push_str(&text[done..a]);
        out.push_str(new);
        done = b;
    }
    out.push_str(&text[done..]);
    out
}

fn notes(code: &str, found: &[Value], shift: usize) -> Vec<Note> {
    let total = code.split('\n').count().max(1);
    let mut v: Vec<Note> = found
        .iter()
        .filter_map(|d| {
            let code = d["code"].as_str()?;
            if BLIND.contains(&code) {
                return None;
            }
            let pos = |p: &Value| Some(((p["line"].as_u64()? as usize + 1).saturating_sub(shift).clamp(1, total), p["character"].as_u64()? as usize + 1));
            let ((line, col), (end_line, end_col)) = (pos(&d["range"]["start"])?, pos(&d["range"]["end"])?);
            Some(Note { line, col, end_line, end_col, level: d["severity"].as_u64().unwrap_or(3) as u8, code: code.to_owned(), text: plain(d["message"].as_str()?) })
        })
        .collect();
    let own = |line: usize, code: &str, text: String| Note { line, col: 1, end_line: line, end_col: 1000, level: 1, code: code.into(), text };
    for p in problems(code, &[], 0) {
        v.push(own(p.line, "Запрос", p.text));
    }
    for line in lint::queries_in_loops(code) {
        if !v.iter().any(|n| n.code == "CreateQueryInCycle" && n.line == line) {
            v.push(own(line, "Запрос", "Запрос выполняется в цикле".into()));
        }
    }
    v.sort_by_key(|n| (n.line, n.col, n.level));
    v.dedup();
    v
}

fn read(r: &mut impl BufRead) -> Option<Value> {
    let mut len = 0;
    loop {
        let mut l = String::new();
        if r.read_line(&mut l).ok()? == 0 {
            return None;
        }
        let l = l.trim();
        if l.is_empty() {
            break;
        }
        if let Some(n) = l.to_ascii_lowercase().strip_prefix("content-length:") {
            len = n.trim().parse().ok()?;
        }
    }
    let mut b = vec![0; len];
    r.read_exact(&mut b).ok()?;
    serde_json::from_slice(&b).ok()
}

/// Фрагмент без процедур заворачиваем: на уровне модуля «Возврат» недопустим.
fn wrap(code: &str) -> (String, usize) {
    let has_method = code.lines().any(|l| {
        let l = l.trim_start().to_lowercase();
        ["процедура ", "функция ", "асинх ", "procedure ", "function ", "async "].iter().any(|k| l.starts_with(k))
    });
    if has_method { (code.to_owned(), 0) } else { (format!("Процедура Фрагмент()\n{code}\nКонецПроцедуры"), 1) }
}

/// Точки с запятой ставим сами, для этого модель не нужна.
fn semicolons(code: &str, found: &[Value], shift: usize) -> String {
    let mut at: Vec<(usize, usize)> = found
        .iter()
        .filter(|d| d["code"] == "SemicolonPresence")
        .filter_map(|d| Some(((d["range"]["end"]["line"].as_u64()? as usize).checked_sub(shift)?, d["range"]["end"]["character"].as_u64()? as usize)))
        .collect();
    at.sort();
    at.dedup();
    let mut lines: Vec<String> = code.split('\n').map(str::to_owned).collect();
    for (l, c) in at.into_iter().rev() {
        let Some(line) = lines.get_mut(l) else { continue };
        // LSP считает позиции в единицах UTF-16.
        let mut units = 0;
        let byte = line.char_indices().find(|(_, ch)| { let here = units; units += ch.len_utf16(); here >= c }).map_or(line.len(), |(i, _)| i);
        if !line[..byte].ends_with(';') {
            line.insert(byte, ';');
        }
    }
    lines.join("\n")
}

/// Сообщение разбора перечисляет внутренние имена лексем. Человеку и модели нужны слова языка.
fn plain(text: &str) -> String {
    let text = text.trim();
    let Some((_, list)) = text.split_once("Ожидался один из следующих токенов:").or_else(|| text.split_once("Ожидался токен:")) else { return text.to_owned() };
    const WORDS: [(&str, &str); 19] = [
        ("THEN", "Тогда"), ("DO", "Цикл"), ("ENDDO", "КонецЦикла"), ("ENDIF", "КонецЕсли"), ("ENDTRY", "КонецПопытки"), ("EXCEPT", "Исключение"), ("ENDPROCEDURE", "КонецПроцедуры"), ("ENDFUNCTION", "КонецФункции"),
        ("IN", "Из"), ("TO", "По"), ("EACH", "Каждого"), ("ELSE", "Иначе"), ("ELSIF", "ИначеЕсли"), ("IDENTIFIER", "имя"), ("DECIMAL", "число"), ("STRING", "строка"), ("EOF", "конец модуля"), ("EXPORT", "Экспорт"), ("<EOF>", "конец модуля"),
    ];
    let mut list: Vec<String> = list
        .split(", ")
        .map(|t| t.trim().trim_matches('\'').trim_end_matches("_KEYWORD"))
        .filter(|t| !t.is_empty())
        .map(|t| WORDS.iter().find(|w| w.0 == t).map_or(t, |w| w.1).to_owned())
        .collect();
    list.dedup();
    let odd = list.iter().any(|t| t.len() > 2 && t.is_ascii());
    if list.is_empty() || list.len() > 4 || odd {
        return "1С не поймёт эту строку: проверьте запись и точку с запятой".into();
    }
    format!("Здесь ожидалось: {}", list.join(" или "))
}

fn problems(code: &str, found: &[Value], shift: usize) -> Vec<Problem> {
    let total = code.lines().count().max(1);
    let mut v: Vec<Problem> = found
        .iter()
        .filter_map(|d| {
            let id = d["code"].as_str()?;
            let fix = FIX.contains(&id);
            if !fix && !NOTE.contains(&id) {
                return None;
            }
            let line = (d["range"]["start"]["line"].as_u64()? as usize + 1).saturating_sub(shift).clamp(1, total);
            Some(Problem { line, text: plain(d["message"].as_str()?), fix })
        })
        .collect();
    for (line, text) in lint::leftovers(code) {
        // Одной понятной причины достаточно: остальное на этой строке её следствия.
        v.retain(|p| p.line != line);
        v.push(Problem { line, text, fix: true });
    }
    for line in lint::unbalanced_queries(code) {
        // Сервер мог назвать тот же запрос сам, но без причины.
        v.push(Problem { line, text: "В тексте запроса не совпадает число открывающих и закрывающих скобок".into(), fix: true });
    }
    v.extend(lint::query_slips(code).into_iter().map(|(line, text)| Problem { line, text, fix: true }));
    v.sort_by_key(|p| p.line);
    v.dedup();
    v
}

impl Checker {
    pub fn state(&self) -> State {
        match self.state.load(SeqCst) {
            0 => State::Off,
            1 => State::Starting,
            2 => State::Ready,
            _ => State::Busy,
        }
    }

    fn set(&self, s: State) {
        if self.state.swap(s as u8, SeqCst) != s as u8
            && let Some(f) = self.on_state.get()
        {
            f();
        }
    }

    /// Запустить сервер заранее, пока модель пишет ответ.
    pub async fn warm(&self) {
        let _ = self.check("А = 1;").await;
    }

    /// Поработать с сервером. На время работы забираем его себе: прерванный запрос не оставит его в неясном состоянии.
    async fn with<T>(&self, f: impl AsyncFnOnce(&mut Proc, u64) -> Result<T, String>) -> Result<T, String> {
        /// Отменённая работа роняет сервер, значок должен это показать.
        struct Lost<'a>(&'a Checker, bool);
        impl Drop for Lost<'_> {
            fn drop(&mut self) {
                self.0.set(if self.1 { State::Ready } else { State::Off });
            }
        }
        let mut slot = self.slot.lock().await;
        let n = self.uses.fetch_add(1, SeqCst) * 1000;
        let mut lost = Lost(self, false);
        let mut p = match slot.take() {
            Some(p) => p,
            None => {
                self.set(State::Starting);
                Proc::start().await?
            }
        };
        self.set(if p.warm { State::Busy } else { State::Starting });
        let r = f(&mut p, n).await?;
        *slot = Some(p);
        lost.1 = true;
        Ok(r)
    }

    /// Проверить фрагмент. Возвращает код с расставленными точками с запятой и список ошибок.
    pub async fn check(&self, code: &str) -> Result<(String, Vec<Problem>), String> {
        let code = &lint::real_names(code, "");
        let (text, shift) = wrap(code);
        self.with(async |p, n| {
            let mut found = p.diagnostics(&text, n).await?;
            p.close(n)?;
            let fixed = semicolons(code, &found, shift);
            if fixed != *code {
                found = p.diagnostics(&wrap(&fixed).0, n + 1).await?;
                p.close(n + 1)?;
            }
            let list = problems(&fixed, &found, shift);
            Ok((fixed, list))
        })
        .await
    }

    /// Все замечания к коду как он есть, для редактора.
    pub async fn look(&self, code: &str) -> Result<Vec<Note>, String> {
        let (text, shift) = wrap(code);
        self.with(async |p, n| {
            let found = p.diagnostics(&text, n).await?;
            p.close(n)?;
            Ok(notes(code, &found, shift))
        })
        .await
    }

    /// Исправить без модели то, что сервер умеет сам: пробелы, точки с запятой, написание слов.
    pub async fn tidy(&self, code: &str) -> Result<String, String> {
        let (mut text, shift) = wrap(code);
        self.with(async |p, n| {
            let mut stuck: Vec<String> = vec![];
            for i in 0..60 {
                let found = p.diagnostics(&text, n + i).await?;
                let next = found.iter().find(|d| d["code"].as_str().is_some_and(|c| SAFE.contains(&c) && !stuck.iter().any(|s| s == c)));
                let Some(d) = next else {
                    p.close(n + i)?;
                    break;
                };
                let u = uri(n + i);
                let got = p.ask("textDocument/codeAction", json!({"textDocument": {"uri": u}, "range": d["range"], "context": {"diagnostics": [d], "only": ["quickfix"]}})).await?;
                p.close(n + i)?;
                // Сервер предлагает исправить одно место или сразу все такие: берём то, где правок больше.
                let edits = got.as_array().into_iter().flatten().filter_map(|a| a["edit"]["changes"][&u].as_array()).max_by_key(|e| e.len());
                let new = edits.map_or_else(|| text.clone(), |e| apply(&text, e));
                if new == text {
                    stuck.push(d["code"].as_str().unwrap_or("").to_owned());
                }
                text = new;
            }
            Ok(())
        })
        .await?;
        // После удаления лишней точки с запятой остаётся пробел. Чужие строки не трогаем.
        let old: std::collections::HashSet<&str> = code.split('\n').collect();
        Ok(unwrap(&text, shift).split('\n').map(|l| if old.contains(l) { l } else { l.trim_end() }).collect::<Vec<_>>().join("\n"))
    }

    /// Выровнять отступы и пробелы.
    pub async fn format(&self, code: &str) -> Result<String, String> {
        let (text, shift) = wrap(code);
        let new = self
            .with(async |p, n| {
                p.diagnostics(&text, n).await?;
                let e = p.ask("textDocument/formatting", json!({"textDocument": {"uri": uri(n)}, "options": {"tabSize": 4, "insertSpaces": false}})).await?;
                p.close(n)?;
                Ok(e.as_array().map_or_else(|| text.clone(), |e| apply(&text, e)))
            })
            .await?;
        let new = unwrap(&new, shift);
        Ok(if shift > 0 { new.split('\n').map(|l| l.strip_prefix('\t').unwrap_or(l)).collect::<Vec<_>>().join("\n") } else { new })
    }

    pub async fn stop(&self) {
        *self.slot.lock().await = None;
        self.set(State::Off);
    }

    /// Закрыть сервер, если за время простоя его никто не вызывал.
    pub async fn stop_when_idle(&self) {
        let before = self.uses.load(SeqCst);
        tokio::time::sleep(IDLE).await;
        if self.uses.load(SeqCst) == before {
            self.stop().await;
        }
    }
}

/// Снять обёртку, которую добавил `wrap`.
fn unwrap(text: &str, shift: usize) -> String {
    if shift == 0 {
        return text.to_owned();
    }
    let l: Vec<&str> = text.split('\n').collect();
    l[1..l.len().saturating_sub(1).max(1)].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(code: &str, line: u64, end: u64) -> Value {
        json!({"code": code, "message": "м", "range": {"start": {"line": line, "character": 0}, "end": {"line": line, "character": end}}})
    }
    #[test]
    fn speaks_plainly() {
        let m = |l: &str| plain(&format!("Ошибка разбора исходного кода. Ожидался один из следующих токенов: {l}"));
        assert_eq!(m("';', '#', '~', ENDPROCEDURE_KEYWORD, IF_KEYWORD, IDENTIFIER"), "1С не поймёт эту строку: проверьте запись и точку с запятой");
        assert_eq!(m("THEN_KEYWORD, ')'"), "Здесь ожидалось: Тогда или )");
        assert_eq!(plain(" Лишний пробел "), "Лишний пробел");
        let c = "А = 1;\n... условие запроса;";
        let v = problems(c, &[d("ParseError", 1, 3), d("ParseError", 1, 5)], 0);
        assert!(v.len() == 1 && v[0].line == 2 && v[0].text.contains("многоточие"), "{v:?}");
    }
    #[test]
    fn reads_messages() {
        let mut r = std::io::Cursor::new(b"Content-Length: 8\r\nX: y\r\n\r\n{\"id\":7}Content-Length: 2\r\n\r\n{}".to_vec());
        assert_eq!(read(&mut r).unwrap()["id"], 7);
        assert_eq!(read(&mut r).unwrap(), json!({}));
        assert!(read(&mut r).is_none());
    }
    #[test]
    fn inserts_semicolons() {
        let found = [d("SemicolonPresence", 1, 5), d("SemicolonPresence", 2, 9), d("SemicolonPresence", 1, 5)];
        assert_eq!(semicolons("Б = 2 // Б\nКонецЕсли", &found, 1), "Б = 2; // Б\nКонецЕсли;");
    }
    #[test]
    fn keeps_only_real_errors_with_own_lines() {
        let p = problems("А\nБ", &[d("UnusedLocalVariable", 1, 1), d("ParseError", 2, 1)], 1);
        assert_eq!(p, [Problem { line: 2, text: "м".into(), fix: true }]);
        assert_eq!(wrap("Возврат 1;").1, 1);
        assert_eq!(wrap("&НаКлиенте\nПроцедура А()\nКонецПроцедуры").1, 0);
    }

    /// На настоящем сервере: AI1C_HOME=папка с bsl-language-server, запуск с --ignored --nocapture.
    #[tokio::test]
    #[ignore]
    async fn real_server() {
        let c = Checker::default();
        let t = std::time::Instant::now();
        c.warm().await;
        println!("запуск {:.1?}", t.elapsed());
        let (code, p) = c.check("Если А = 1 Тогда\n\tБ = 2\nКонецЕсли\nВозврат Б").await.unwrap();
        assert_eq!((code.as_str(), p.len()), ("Если А = 1 Тогда\n\tБ = 2;\nКонецЕсли;\nВозврат Б;", 0));
        let (_, p) = c.check("Функция Ф(А)\n\tЕсли А = 1 {\n\t\tВозврат 1;\n\tКонецЕсли;\n\tВозврат 2;\nКонецФункции").await.unwrap();
        assert!(p.iter().any(|p| p.line == 2 && p.fix), "{p:?}");
        let (_, p) = c.check("Для Каждого С Из Т Цикл\n\tЗ = Новый Запрос(\"ВЫБРАТЬ 1 КАК А\");\n\tВ = З.Выполнить();\nКонецЦикла;").await.unwrap();
        assert!(p.iter().any(|p| p.line == 3 && p.fix), "{p:?}");
        println!("всё {:.1?}", t.elapsed());
        c.stop().await;
    }

    #[tokio::test]
    #[ignore]
    async fn real_tidy() {
        let c = Checker::default();
        let bad = "процедура Обработка(Отказ,Режим)\n    //Проверка\n\tЕсли Отказ=Истина Тогда\n\tВозврат;;\n\tКонецЕсли\n\tДля каждого Стр из Товары Цикл\n\t\tА=Стр.Цена+1;\n\tКонецЦикла;\nКонецПроцедуры\n";
        println!("{:#?}", c.look(bad).await.unwrap());
        let t = std::time::Instant::now();
        let good = c.tidy(bad).await.unwrap();
        println!("{:.1?}\n{good}\n---\n{}", t.elapsed(), c.format(&good).await.unwrap());
        assert!(good.starts_with("Процедура Обработка(Отказ, Режим)\n    // Проверка\n\tЕсли Отказ = Истина Тогда\n\tВозврат;\n\tКонецЕсли;"), "{good}");
        assert_eq!(c.format("Если А=1 Тогда\nБ=2;\nКонецЕсли;").await.unwrap(), "Если А = 1 Тогда\n\tБ = 2;\nКонецЕсли;");
        c.stop().await;
    }

    #[test]
    fn applies_edits_from_the_end() {
        let e = |l: u64, a: u64, b: u64, t: &str| json!({"range": {"start": {"line": l, "character": a}, "end": {"line": l, "character": b}}, "newText": t});
        assert_eq!(apply("А=1\nБ;;", &[e(1, 2, 3, ""), e(0, 1, 1, " "), e(0, 2, 2, " ")]), "А = 1\nБ;");
        assert_eq!(unwrap(&wrap("А = 1;\nБ = 2;").0, 1), "А = 1;\nБ = 2;");
    }
    #[test]
    fn list_hides_blind_notes() {
        let mut v = [d("UnusedLocalMethod", 1, 1), d("MissingSpace", 2, 3)];
        v[1]["severity"] = 4.into();
        let n = notes("А\nБ=1", &v, 1);
        assert_eq!((n.len(), n[0].line, n[0].end_col, n[0].level), (1, 2, 4, 4));
    }
}
