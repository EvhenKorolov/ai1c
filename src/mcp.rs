//! Сервер MCP: другие программы с AI читают через него выгрузку конфигурации и справку платформы.
//! Запуск: ai1c.exe --mcp. Общение идёт через стандартный ввод и вывод, сети нет, файлы только читаются.
use crate::config::Config;
use crate::find::{self, How};
use crate::help::{self, Help};
use crate::tools::{self, Arg};
use crate::{project, risk, types, update};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// Столько знаков в одном ответе: длиннее чужая модель всё равно не прочитает.
const MAX: usize = 40_000;

/// Имя, описание, поля: имя, вид, пояснение, обязательно ли.
type Field = (&'static str, &'static str, &'static str, bool);
const TOOLS: [(&str, &str, &[Field]); 8] = [
    ("search_code", "Поиск по коду всех модулей выгруженной конфигурации 1С. Возвращает путь модуля, номер строки и саму строку", &[
        ("text", "string", "Что искать, регистр не учитывается", true),
        ("module", "string", "Слова из названия или пути модуля, например «Документ Заказ»", false),
        ("word", "boolean", "Только слово целиком и не в комментариях: удобно искать вызовы метода", false),
        ("regex", "boolean", "text это регулярное выражение", false),
    ]),
    ("find_by_meaning", "Найти процедуры и функции конфигурации по описанию того, что они делают, когда имя неизвестно. Первый вызов читает все модули и может занять до минуты", &[
        ("question", "string", "Что делает нужный код, обычными словами", true),
        ("module", "string", "Слова из названия или пути модуля", false),
    ]),
    ("read_module", "Прочитать строки модуля или описания из выгрузки, не больше 600 за раз", &[
        ("path", "string", "Путь из результатов поиска", true),
        ("start_line", "integer", "Первая строка, с единицы", false),
        ("end_line", "integer", "Последняя строка", false),
    ]),
    ("find_objects", "Найти объекты конфигурации по имени, синониму или виду", &[
        ("text", "string", "Часть имени, синонима или вида", true),
        ("kind", "string", "Вид: Справочник, Документ, РегистрНакопления, РегистрСведений, ОбщийМодуль и другие", false),
    ]),
    ("object_info", "Состав объекта: реквизиты с типами, табличные части, измерения и ресурсы, движения, таблицы для запросов, методы, подписки, права", &[
        ("kind", "string", "Вид объекта в единственном числе, например Документ", true),
        ("name", "string", "Имя объекта", true),
    ]),
    ("where_used", "Где объект упоминается: модули и описания метаданных", &[("kind", "string", "Вид объекта", true), ("name", "string", "Имя объекта", true)]),
    ("platform_help", "Синтакс-помощник установленной платформы 1С: методы, параметры, типы, доступность на клиенте и сервере", &[("text", "string", "Метод, свойство или тип, например ТаблицаЗначений.Найти", true)]),
    ("check_code", "Проверить код 1С без запуска: несуществующие методы и поля запросов, медленные и опасные места", &[("code", "string", "Текст модуля или метода", true)]),
];

fn listing() -> Value {
    let tools: Vec<Value> = TOOLS.iter().map(|(name, about, fields)| {
        let props: serde_json::Map<String, Value> = fields.iter().map(|(n, t, d, _)| ((*n).into(), json!({"type": t, "description": d}))).collect();
        let must: Vec<&str> = fields.iter().filter(|f| f.3).map(|f| f.0).collect();
        json!({"name": name, "description": about, "inputSchema": {"type": "object", "properties": props, "required": must}, "annotations": {"readOnlyHint": true, "openWorldHint": false}})
    }).collect();
    json!({"tools": tools})
}

#[derive(Default)]
pub struct Server {
    help: Option<Arc<Help>>,
    /// Папка выгрузки для проверок, обычно она берётся из настроек.
    root: Option<PathBuf>,
}

impl Server {
    fn help(&mut self) -> Result<Arc<Help>, String> {
        if self.help.is_none() {
            let exe = crate::onec::platform(None).ok_or(crate::platform::NONE)?;
            self.help = Some(help::load(&exe, &update::local())?);
        }
        Ok(self.help.clone().unwrap())
    }

    fn root(&self) -> Option<PathBuf> {
        // Папку могли сменить в настройках, пока сервер работает.
        self.root.clone().or_else(|| Some(Config::load().0.project_dir.trim().to_owned()).filter(|d| !d.is_empty()).map(PathBuf::from))
    }

    fn tool(&mut self, name: &str, a: &Value) -> Result<String, String> {
        let text = |k: &str| a[k].as_str().unwrap_or("").to_owned();
        let fields = TOOLS.iter().find(|t| t.0 == name).ok_or_else(|| format!("Нет инструмента {name}"))?.2;
        if let Some(f) = fields.iter().find(|f| f.3 && text(f.0).trim().is_empty()) {
            return Err(format!("Не заполнено поле {}", f.0));
        }
        let root = self.root();
        let need = || root.clone().ok_or("В настройках ИИшницы 1С не указана папка с выгрузкой конфигурации, раздел «Конфигурация»".to_owned());
        let ask = |what: &str, arg: Arg| tools::call(what, &arg, Some(&need()?), &Help::default());
        let object = || Arg { kind: text("kind"), name: text("name"), ..Default::default() };
        match name {
            "search_code" => {
                let word = a["word"] == true;
                let f = find::search(&need()?, &text("text"), &text("module"), How { word, code: word, regex: a["regex"] == true, case: false }, 100)?;
                let mut out = format!("Найдено строк: {}, модулей: {}{}\n", f.total, f.modules, if f.partial { ". Поиск не закончен за минуту, уточните запрос" } else { "" });
                f.list.iter().filter(|h| crate::sent::barred_path(&h.path).is_none()).for_each(|h| out.push_str(&format!("{}:{}: {}\n", h.path, h.line + 1, h.text)));
                Ok(out)
            }
            "find_by_meaning" => crate::sense::listing(&need()?, &text("question"), &text("module"), 30),
            "read_module" => {
                let n = |k: &str| a[k].as_u64().unwrap_or(0) as usize;
                project::read_lines(&need()?, &project::ReadInput { path: text("path"), start_line: n("start_line"), end_line: n("end_line") })
            }
            "find_objects" => {
                let v = ask("objects", Arg { text: text("text"), kind: text("kind"), ..Default::default() })?;
                let list = v["list"].as_array().into_iter().flatten().take(100).map(|o| format!("{}.{}: {}", o[0].as_str().unwrap_or(""), o[1].as_str().unwrap_or(""), o[2].as_str().unwrap_or("")));
                Ok(format!("Найдено: {}\n{}", v["total"], list.collect::<Vec<_>>().join("\n")))
            }
            "object_info" => Ok(ask("object", object())?.to_string()),
            "where_used" => {
                let v = ask("usage", object())?;
                let list = v["list"].as_array().into_iter().flatten().filter(|u| crate::sent::barred_path(u[0].as_str().unwrap_or("")).is_none()).map(|u| format!("{}:{}: {}", u[0].as_str().unwrap_or(""), u[1], u[2].as_str().unwrap_or("")));
                Ok(format!("Найдено: {}{}\n{}", v["total"], if v["partial"] == true { ", поиск не закончен" } else { "" }, list.collect::<Vec<_>>().join("\n")))
            }
            "platform_help" => {
                let h = self.help()?;
                let mut v = tools::call("help", &Arg { text: text("text"), ..Default::default() }, None, &h)?;
                if let Some(l) = v["list"].as_array_mut() {
                    l.truncate(15);
                }
                Ok(v.to_string())
            }
            _ => {
                let (code, h) = (text("code").replace('\r', ""), self.help()?);
                let v = tools::call("look", &Arg { text: code.clone(), ..Default::default() }, root.as_deref(), &h)?;
                let mut out: Vec<(u64, String)> = v["slips"].as_array().into_iter().flatten().map(|s| (s[0].as_u64().unwrap_or(0), format!("ошибка: {}", s[3].as_str().unwrap_or("")))).collect();
                out.extend(v["perf"]["list"].as_array().into_iter().flatten().map(|p| (p["line"].as_u64().unwrap_or(0), format!("медленно: {}", p["title"].as_str().unwrap_or("")))));
                out.extend(risk::find(&types::Scope::new(&code, &h, root.as_deref(), "")).into_iter().map(|r| (r.0 as u64, format!("риск: {}", r.2))));
                out.sort();
                Ok(if out.is_empty() { "Замечаний нет".into() } else { out.iter().map(|(l, t)| format!("строка {}: {t}", l + 1)).collect::<Vec<_>>().join("\n") })
            }
        }
    }

    /// Ответ на одну строку. None: это уведомление, отвечать на него нельзя.
    pub fn answer(&mut self, line: &str) -> Option<Value> {
        let fail = |id: Value, code: i32, text: &str| Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": text}}));
        let Ok(m) = serde_json::from_str::<Value>(line) else { return fail(Value::Null, -32700, "Это не JSON") };
        let Some(method) = m["method"].as_str() else {
            return if m.is_object() && m.get("method").is_none() && m.get("id").is_some() { None } else { fail(Value::Null, -32600, "Нужен один запрос JSON-RPC") };
        };
        let id = m.get("id").cloned()?;
        let result = match method {
            "initialize" => {
                let asked = m["params"]["protocolVersion"].as_str().unwrap_or("");
                json!({
                    "protocolVersion": VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]),
                    "capabilities": {"tools": {}}, "serverInfo": {"name": "ai1c", "title": crate::app::TITLE, "version": env!("CARGO_PKG_VERSION")},
                    "instructions": "Инструменты читают выгрузку конфигурации 1С:Предприятие и справку платформы. Перед тем как писать код 1С, проверяйте имена объектов через object_info, методы платформы через platform_help, а готовый код через check_code.",
                })
            }
            "ping" => json!({}),
            "tools/list" => listing(),
            "tools/call" => {
                let (name, none) = (m["params"]["name"].as_str().unwrap_or("").to_owned(), json!({}));
                let args = m["params"].get("arguments").unwrap_or(&none);
                // Код бывает любым: сбой разбора не должен закрыть сервер.
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.tool(&name, args))).unwrap_or_else(|_| Err("Этот код разобрать не удалось".into()));
                let bad = r.is_err();
                let mut text = r.unwrap_or_else(|e| e);
                if let Some((at, _)) = text.char_indices().nth(MAX) {
                    text.truncate(at);
                    text.push_str("\n[Дальше обрезано, уточните запрос]");
                }
                json!({"content": [{"type": "text", "text": text}], "isError": bad})
            }
            _ => return fail(id, -32601, "Такого метода нет"),
        };
        Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }
}

pub fn run() {
    let mut server = Server::default();
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().split(b'\n') {
        let Ok(line) = line else { return };
        let line = String::from_utf8_lossy(&line);
        if line.trim().is_empty() {
            continue;
        }
        if let Some(v) = server.answer(line.trim())
            && (writeln!(out, "{v}").is_err() || out.flush().is_err())
        {
            return;
        }
    }
}

/// Запись для файла настроек другой программы.
pub fn setup() -> String {
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "ai1c.exe".into());
    serde_json::to_string_pretty(&json!({"mcpServers": {"ai1c": {"command": exe, "args": ["--mcp"]}}})).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn talks_mcp() {
        let _alone = crate::meta::tests::alone();
        let root = crate::meta::tests::sample("mcp");
        std::fs::create_dir_all(root.join("CommonModules/Мост/Ext")).unwrap();
        std::fs::write(root.join("CommonModules/Мост/Ext/Module.bsl"), "Процедура ЧерезМост() Экспорт\nКонецПроцедуры\n").unwrap();
        let mut s = Server { help: Some(Arc::new(Help::default())), root: Some(root.clone()) };
        let v = s.answer(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#).unwrap();
        assert_eq!(v["result"]["protocolVersion"], "2025-03-26");
        assert!(s.answer(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let v = s.answer(r#"{"jsonrpc":"2.0","id":"а","method":"tools/list"}"#).unwrap();
        assert_eq!((v["id"].as_str(), v["result"]["tools"].as_array().unwrap().len()), (Some("а"), TOOLS.len()));
        let mut call = |name: &str, args: Value| {
            let v = s.answer(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": name, "arguments": args}}).to_string()).unwrap();
            (v["result"]["content"][0]["text"].as_str().unwrap().to_owned(), v["result"]["isError"] == true)
        };
        let (t, bad) = call("search_code", json!({"text": "черезмост"}));
        assert!(!bad && t.contains("CommonModules/Мост/Ext/Module.bsl:1:"), "{t}");
        assert!(call("read_module", json!({"path": "CommonModules/Мост/Ext/Module.bsl"})).0.contains("ЧерезМост"));
        // Наружу из папки выгрузки не выйти.
        assert!(call("read_module", json!({"path": "../../../Windows/win.ini"})).1);
        assert!(call("check_code", json!({"code": "Процедура А(Т)\n\tВыполнить(Т);\nКонецПроцедуры"})).0.contains("строка 2: риск"));
        assert!(call("search_code", json!({})).1 && call("нет", json!({})).1);
        assert_eq!(s.answer("мусор").unwrap()["error"]["code"], -32700);
        assert_eq!(s.answer(r#"{"jsonrpc":"2.0","id":3,"method":"resources/list"}"#).unwrap()["error"]["code"], -32601);
    }
}
