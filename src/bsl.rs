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
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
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

struct Proc {
    child: Child,
    input: Option<ChildStdin>,
    out: mpsc::UnboundedReceiver<Value>,
    warm: bool,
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
            // Без этого Java берёт около 800 МБ.
            .env("_JAVA_OPTIONS", "-Xmx384m -XX:+UseSerialGC -XX:TieredStopAtLevel=1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .creation_flags(CREATE_NO_WINDOW)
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
        let mut p = Proc { input: child.stdin.take(), child, out, warm: false, _job: job };
        p.send(json!({"id": 1, "method": "initialize", "params": {"processId": std::process::id(), "rootUri": null,
            "capabilities": {"textDocument": {"publishDiagnostics": {}}}}}))?;
        p.wait(FIRST, |m| m["id"] == 1 && m.get("method").is_none()).await?;
        p.send(json!({"method": "initialized", "params": {}}))?;
        Ok(p)
    }

    async fn diagnostics(&mut self, code: &str, n: u64) -> Result<Vec<Value>, String> {
        let uri = format!("file:///C:/ai1c/{n}.bsl");
        self.send(json!({"method": "textDocument/didOpen", "params": {"textDocument": {"uri": uri, "languageId": "bsl", "version": 1, "text": code}}}))?;
        let limit = if self.warm { NEXT } else { FIRST };
        let m = self.wait(limit, |m| m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri.as_str()).await?;
        self.warm = true;
        self.send(json!({"method": "textDocument/didClose", "params": {"textDocument": {"uri": uri}}}))?;
        Ok(m["params"]["diagnostics"].as_array().cloned().unwrap_or_default())
    }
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
            Some(Problem { line, text: d["message"].as_str()?.trim().to_owned(), fix })
        })
        .collect();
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
    /// Запустить сервер заранее, пока модель пишет ответ.
    pub async fn warm(&self) {
        let _ = self.check("А = 1;").await;
    }

    /// Проверить фрагмент. Возвращает код с расставленными точками с запятой и список ошибок.
    pub async fn check(&self, code: &str) -> Result<(String, Vec<Problem>), String> {
        let code = &lint::real_names(code, "");
        let mut slot = self.slot.lock().await;
        let n = self.uses.fetch_add(1, SeqCst);
        // На время работы забираем сервер себе: прерванный запрос не оставит его в неясном состоянии.
        let mut p = match slot.take() {
            Some(p) => p,
            None => Proc::start().await?,
        };
        let (text, shift) = wrap(code);
        let mut found = p.diagnostics(&text, n * 2).await?;
        let fixed = semicolons(code, &found, shift);
        if fixed != *code {
            found = p.diagnostics(&wrap(&fixed).0, n * 2 + 1).await?;
        }
        *slot = Some(p);
        let list = problems(&fixed, &found, shift);
        Ok((fixed, list))
    }

    /// Замечания к коду как он есть, для редактора.
    pub async fn look(&self, code: &str) -> Result<Vec<Problem>, String> {
        let mut slot = self.slot.lock().await;
        let n = self.uses.fetch_add(1, SeqCst);
        let mut p = match slot.take() {
            Some(p) => p,
            None => Proc::start().await?,
        };
        let (text, shift) = wrap(code);
        let found = p.diagnostics(&text, n * 2).await?;
        *slot = Some(p);
        Ok(problems(code, &found, shift))
    }

    pub async fn stop(&self) {
        *self.slot.lock().await = None;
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

#[cfg(test)]
mod tests {
    use super::*;
    fn d(code: &str, line: u64, end: u64) -> Value {
        json!({"code": code, "message": "м", "range": {"start": {"line": line, "character": 0}, "end": {"line": line, "character": end}}})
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
}
