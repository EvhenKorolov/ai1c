//! Страница панели: чат, редактор на Monaco и список замечаний. Всё встроено в программу, интернет не нужен.
//! Показывает её WebView2: он входит в Windows 11 и в обновлённую Windows 10.
use crate::patch::Hunk;
use serde::Deserialize;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::sync::mpsc::{Receiver, Sender, channel};
use wry::raw_window_handle::HasWindowHandle;
use wry::{MemoryUsageLevel, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows, dpi, http};

const ORIGIN: &str = "http://ai1c.localhost/";

/// Код из редактора панели. Строки [from, to) выделены, нули: выделения нет.
#[derive(Clone, Debug, Deserialize)]
pub struct Code {
    pub text: String,
    pub from: usize,
    pub to: usize,
    /// Строка каретки с нуля.
    #[serde(default)]
    pub at: usize,
}

/// Сообщения от страницы.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum From {
    Ready,
    /// Вопрос или просьба из поля ввода.
    Send { text: String, code: Option<Code> },
    /// Чем заняться следующему сообщению: auto, ask, edit, processing, report.
    Intent { v: String },
    /// Быстрое действие с кодом редактора панели, а без него с кодом конфигуратора.
    Action { i: usize, code: Option<Code> },
    /// Команда из поля ввода. `need`: ей нужен код, из редактора или из конфигуратора.
    Order { name: String, text: String, edit: bool, need: bool, code: Option<Code> },
    /// Цвета окна из темы редактора. Без них обычные.
    Skin { v: Option<std::collections::HashMap<String, String>>, dark: bool },
    /// Взять код из конфигуратора: module, auto, selection. `open`: показать в редакторе, иначе приложить к вопросу.
    Grab { what: String, open: bool },
    Detach { i: usize },
    Stop,
    /// Начать новый разговор. Прежний остаётся в истории.
    Clear,
    /// Открыть разговор из истории.
    Chat { id: String },
    /// Удалить разговор: ответ придёт сообщением reply.
    Forget { n: u64, id: String },
    /// Повторить вопрос с номером `i`, можно исправленный. Код нужен, если вопрос был о редакторе.
    Retry { i: usize, text: String, code: Option<Code> },
    /// Какая вкладка редактора сейчас на виду.
    Front { title: String, base: String, writable: bool, draft: bool },
    /// Для чего пишут код в открытой вкладке: объект и прочитанный внешний файл.
    Near { title: String, file: String },
    /// Знакомство с панелью пройдено или пропущено.
    Toured,
    View { v: crate::config::View },
    Compact { on: bool },
    Pin { on: bool },
    /// Включить или выключить режим двух экранов.
    Screens,
    /// Поменять экраны конфигуратора и помощника местами.
    Swap,
    /// Обновить список открытых конфигураторов.
    Hosts,
    Host { id: String },
    Model { name: String },
    Theme,
    Settings,
    Close,
    Samples,
    Study { i: usize },
    /// Кнопка под правкой: set, all, undo, window.
    Review { i: usize, act: String, h: usize, verdict: String },
    /// Открыть в редакторе модуль загруженной или созданной обработки.
    Source { i: usize, k: usize },
    Openfile { i: usize },
    Reveal { i: usize },
    Paste { text: String },
    Copy { text: String },
    /// Открыть ссылку из ответа в браузере.
    Link { url: String },
    /// Вернуть правки, которые не успели записать в модуль.
    Reopen { title: String, base: String, text: String },
    Update,
    Hide,
    /// Ответ на предложение: auto или model.
    Offer { id: String, yes: bool },
    Minimize,
    /// Развернуть на весь экран или вернуть.
    Full { on: bool },
    /// Тянут за заголовок.
    Drag,
    Bsl,
    Lint { text: String, n: u64 },
    /// Правка всего кода: fix, describe, format.
    Tidy { what: String, text: String },
    Save { text: String },
    /// Просьба с номером: ответ придёт сообщением reply.
    Call { n: u64, what: String, arg: Value },
    /// Открыть лист для нового кода.
    Draft,
    /// Ускорить метод под строкой или весь код.
    Faster { text: String, line: Option<usize> },
    /// Исправить одно замечание в методе под строкой.
    Repair {
        text: String,
        line: usize,
        about: String,
        /// Что было при запуске: человек видел этот текст и разрешил отправить.
        #[serde(default)]
        facts: String,
    },
    /// Переделать часть кода по замечанию или сделать шаг задачи. Правки считаются от `base`, строки [from, to) в `text`.
    Rework { text: String, base: String, from: usize, to: usize, about: String, name: String, #[serde(default)] add: bool },
    /// На странице что-то не получилось: об этом можно сказать голосом.
    Trouble { text: String, kind: String },
    /// Поручение модели из редактора запросов: translate, faster, write.
    Query { n: u64, what: String, text: String, about: String, to: crate::query::Dialect },
    Shut,
}

/// Отправка сообщений странице из любого потока.
#[derive(Clone)]
pub struct Handle {
    tx: Sender<Value>,
    wake: eframe::egui::Context,
}

impl Handle {
    pub fn send(&self, v: Value) {
        let _ = self.tx.send(v);
        self.wake.request_repaint();
    }
}

pub fn hunks(h: &[Hunk]) -> Value {
    h.iter().map(|h| json!({"at": h.at, "old": h.old, "new": h.new})).collect()
}

pub fn file(path: &str) -> Option<(&'static str, &'static [u8])> {
    macro_rules! f {
        ($t:literal, $p:literal) => {
            ($t, include_bytes!(concat!("../assets/", $p)).as_slice())
        };
    }
    Some(match path {
        "/" => f!("text/html; charset=utf-8", "editor/index.html"),
        "/past.js" => f!("text/javascript; charset=utf-8", "editor/past.js"),
        "/keep.js" => f!("text/javascript; charset=utf-8", "editor/keep.js"),
        "/steps.js" => f!("text/javascript; charset=utf-8", "editor/steps.js"),
        "/reach.js" => f!("text/javascript; charset=utf-8", "editor/reach.js"),
        "/twin.js" => f!("text/javascript; charset=utf-8", "editor/twin.js"),
        "/hand.js" => f!("text/javascript; charset=utf-8", "editor/hand.js"),
        "/merge.js" => f!("text/javascript; charset=utf-8", "editor/merge.js"),
        "/journal.js" => f!("text/javascript; charset=utf-8", "editor/journal.js"),
        "/audit.js" => f!("text/javascript; charset=utf-8", "editor/audit.js"),
        "/find.js" => f!("text/javascript; charset=utf-8", "editor/find.js"),
        "/slash.js" => f!("text/javascript; charset=utf-8", "editor/slash.js"),
        "/debug.js" => f!("text/javascript; charset=utf-8", "editor/debug.js"),
        "/trace.js" => f!("text/javascript; charset=utf-8", "editor/trace.js"),
        "/probe.js" => f!("text/javascript; charset=utf-8", "editor/probe.js"),
        "/near.js" => f!("text/javascript; charset=utf-8", "editor/near.js"),
        "/shape.js" => f!("text/javascript; charset=utf-8", "editor/shape.js"),
        "/craft.js" => f!("text/javascript; charset=utf-8", "editor/craft.js"),
        "/regex.js" => f!("text/javascript; charset=utf-8", "editor/regex.js"),
        "/fill.js" => f!("text/javascript; charset=utf-8", "editor/fill.js"),
        "/palette.js" => f!("text/javascript; charset=utf-8", "editor/palette.js"),
        "/style.css" => f!("text/css; charset=utf-8", "editor/style.css"),
        "/icons.js" => f!("text/javascript; charset=utf-8", "editor/icons.js"),
        "/chat.js" => f!("text/javascript; charset=utf-8", "editor/chat.js"),
        "/code.js" => f!("text/javascript; charset=utf-8", "editor/code.js"),
        "/bsl.js" => f!("text/javascript; charset=utf-8", "editor/bsl.js"),
        "/blocks.js" => f!("text/javascript; charset=utf-8", "editor/blocks.js"),
        "/writing.js" => f!("text/javascript; charset=utf-8", "editor/writing.js"),
        "/console.js" => f!("text/javascript; charset=utf-8", "editor/console.js"),
        "/themes.js" => f!("text/javascript; charset=utf-8", "editor/themes.js"),
        "/query.js" => f!("text/javascript; charset=utf-8", "editor/query.js"),
        "/scheme.js" => f!("text/javascript; charset=utf-8", "editor/scheme.js"),
        "/tools.js" => f!("text/javascript; charset=utf-8", "editor/tools.js"),
        "/vs/loader.js" => f!("text/javascript; charset=utf-8", "monaco/vs/loader.js"),
        "/vs/nls.messages.ru.js" => f!("text/javascript; charset=utf-8", "monaco/vs/nls.messages.ru.js"),
        "/vs/editor/editor.main.js" => f!("text/javascript; charset=utf-8", "monaco/vs/editor/editor.main.js"),
        "/vs/editor/editor.main.css" => f!("text/css; charset=utf-8", "monaco/vs/editor/editor.main.css"),
        "/vs/base/worker/workerMain.js" => f!("text/javascript; charset=utf-8", "monaco/vs/base/worker/workerMain.js"),
        "/vs/base/browser/ui/codicons/codicon/codicon.ttf" => f!("font/ttf", "monaco/vs/base/browser/ui/codicons/codicon/codicon.ttf"),
        _ => return None,
    })
}

/// Страница внутри окна панели. Живёт в потоке окна.
pub struct Page {
    pub ready: bool,
    pub born: std::time::Instant,
    pub handle: Handle,
    rx: Receiver<Value>,
    bounds: Option<[i32; 4]>,
    seen: bool,
    // Порядок важен: сначала закрывается вид, потом его данные.
    view: WebView,
    _context: WebContext,
}

impl Page {
    pub fn new(parent: &impl HasWindowHandle, wake: eframe::egui::Context, dark: bool, on: impl Fn(From) + 'static) -> Result<Self, String> {
        let mut context = WebContext::new(Some(crate::update::local().join("webview")));
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_background_color(if dark { (0x16, 0x17, 0x1A, 255) } else { (0xF4, 0xF4, 0xF1, 255) })
            .with_bounds(rect([0, 0, 440, 700]))
            .with_custom_protocol("ai1c".into(), |_, r| {
                let (status, mime, body): (u16, &str, &[u8]) = file(r.uri().path()).map_or((404, "text/plain", b"".as_slice()), |(t, b)| (200, t, b));
                http::Response::builder().status(status).header("Content-Type", mime).header("Access-Control-Allow-Origin", "http://ai1c.localhost").body(Cow::Borrowed(body)).unwrap()
            })
            .with_ipc_handler(move |r| {
                // Принимаем только свою страницу.
                if r.uri().to_string().starts_with(ORIGIN) {
                    match serde_json::from_str::<From>(r.body()) {
                        Ok(m) => on(m),
                        Err(e) => eprintln!("сообщение страницы: {e}"),
                    }
                }
            })
            // F5, Ctrl+R и F12 нужны редактору: браузер перезагрузил бы страницу вместе с кодом.
            .with_browser_accelerator_keys(false)
            .with_navigation_handler(|u| u.starts_with(ORIGIN) || u.starts_with("ai1c://"))
            .with_url("ai1c://localhost/")
            .build_as_child(parent)
            .map_err(|e| e.to_string())?;
        let (tx, rx) = channel();
        Ok(Self { ready: false, born: std::time::Instant::now(), handle: Handle { tx, wake }, rx, bounds: None, seen: true, view, _context: context })
    }

    /// Передать странице накопленные сообщения.
    pub fn flush(&self) {
        if !self.ready {
            return;
        }
        while let Ok(v) = self.rx.try_recv() {
            // JSON это и допустимое выражение JavaScript.
            let _ = self.view.evaluate_script(&format!("window.fromHost({v})"));
        }
    }

    /// Место страницы в окне, в точках экрана: слева, сверху, ширина, высота.
    pub fn place(&mut self, b: [i32; 4]) {
        if self.bounds != Some(b) && self.view.set_bounds(rect(b)).is_ok() {
            self.bounds = Some(b);
        }
    }

    /// Свёрнутую или спрятанную панель браузер не рисует и отдаёт часть её памяти.
    pub fn show(&mut self, on: bool) {
        if self.seen != on && self.view.set_visible(on).is_ok() {
            self.seen = on;
            let _ = self.view.set_memory_usage_level(if on { MemoryUsageLevel::Normal } else { MemoryUsageLevel::Low });
        }
    }

    pub fn focus(&self) {
        let _ = self.view.focus();
    }
}

fn rect([x, y, w, h]: [i32; 4]) -> Rect {
    Rect { position: dpi::PhysicalPosition::new(x, y).into(), size: dpi::PhysicalSize::new(w.max(1) as u32, h.max(1) as u32).into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_files_and_messages() {
        let page = String::from_utf8_lossy(file("/").unwrap().1).into_owned();
        for m in regex::Regex::new(r#"(?:src|href)="(/[^"]+)""#).unwrap().captures_iter(&page) {
            assert!(file(&m[1]).is_some(), "{}", &m[1]);
        }
        assert!(file("/../Cargo.toml").is_none());
        assert!(matches!(serde_json::from_str(r#"{"type":"lint","text":"а","n":2}"#), Ok(From::Lint { n: 2, .. })));
        assert!(matches!(serde_json::from_str(r#"{"type":"send","text":"а","code":null}"#), Ok(From::Send { code: None, .. })));
        assert!(matches!(serde_json::from_str(r#"{"type":"view","v":"split"}"#), Ok(From::View { v: crate::config::View::Split })));
    }

    /// Каждое сообщение, которое шлёт страница, программа должна понимать.
    #[test]
    fn page_sends_known_types() {
        let known = include_str!("window.rs").to_lowercase();
        for js in ["/chat.js", "/code.js", "/bsl.js", "/query.js", "/console.js", "/scheme.js", "/tools.js", "/past.js", "/audit.js", "/merge.js", "/journal.js", "/themes.js", "/palette.js", "/find.js", "/slash.js", "/writing.js", "/near.js", "/shape.js", "/fill.js", "/debug.js", "/trace.js", "/probe.js", "/hand.js", "/craft.js", "/regex.js", "/keep.js", "/steps.js", "/reach.js", "/twin.js"] {
            let text = String::from_utf8_lossy(file(js).unwrap().1).into_owned();
            for m in regex::Regex::new(r"send\(\{ type: '([a-z]+)'").unwrap().captures_iter(&text) {
                assert!(regex::Regex::new(&format!(r"(?m)^    {}(,| \{{)", &m[1])).unwrap().is_match(&known), "{js}: {}", &m[1]);
            }
        }
    }
}
