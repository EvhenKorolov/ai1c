//! Панель: чат, быстрые действия, настройки.
use crate::ai::{self, History, Progress};
use crate::bsl::{self, Checker};
use crate::config::{Backend, Config, DockMode};
use crate::engine::{self, Engine, Role};
use crate::local::{self, Turn};
use crate::markup::{self, Part};
use crate::popup::{Cmd, Key};
use crate::look::{self, icon, small};
use crate::win::{self, Dock, Win};
use crate::{editor, popup, refine, settings};
use eframe::egui::{self, CornerRadius, FontId, Frame, Margin, RichText, Stroke};
use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use tokio::runtime::Runtime;
use tokio::task::AbortHandle;

pub const TITLE: &str = "AI-помощник 1С";

enum Ev {
    Host(Option<Win>),
    Attach(Kind, Result<Option<String>, String>),
    Ask(Result<Option<String>, String>, &'static Action),
    Folder(PathBuf),
    Progress(u64, Progress),
    /// Ответ готов, дальше идёт проверка кода.
    Answered(u64, Memory),
    Done(u64, Result<Memory, String>),
    Notice(String),
    FocusInput,
}

/// Память разговора: у каждого движка свой формат.
#[derive(Clone)]
enum Memory {
    Claude(History),
    Local(Vec<Turn>),
}

impl Memory {
    fn new(b: Backend) -> Self {
        match b {
            Backend::Claude => Memory::Claude(vec![]),
            Backend::Local => Memory::Local(vec![]),
        }
    }
}

impl Memory {
    /// Чтобы в следующих вопросах модель видела исправленный код.
    fn correct(&mut self, changes: &[(String, String)]) {
        if changes.is_empty() {
            return;
        }
        match self {
            Memory::Local(h) => {
                if let Some(t) = h.last_mut() {
                    for (old, new) in changes {
                        t.text = t.text.replace(old, new);
                    }
                }
            }
            // Прошлые ответы Claude менять нельзя, исправление дописываем.
            Memory::Claude(h) => {
                let code: String = changes.iter().map(|(_, new)| format!("```bsl\n{new}\n```\n")).collect();
                h.push(anthropic::types::beta::messages::BetaMessageParam::user(format!("Проверка BSL Language Server исправила код из ответа. Теперь он такой:\n{code}")));
            }
        }
    }
}

fn project_dir(cfg: &Config) -> Option<PathBuf> {
    Some(PathBuf::from(cfg.project_dir.trim())).filter(|p| !p.as_os_str().is_empty() && p.is_dir())
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Selection,
    Module,
}

struct Attachment {
    kind: Kind,
    text: String,
}

enum Msg {
    User { text: String, attached: String },
    Bot(String),
    Tool(String),
    Check(bool, String),
    Error(String),
}

pub struct Shared {
    dock: Arc<Dock>,
    rt: Runtime,
    tx: Sender<Ev>,
    ctx: egui::Context,
    pub cfg: Mutex<Config>,
    pop: Sender<Cmd>,
    completion: Mutex<Option<AbortHandle>>,
    engine: Engine,
    checker: Checker,
}

impl Shared {
    fn send(&self, e: Ev) {
        let _ = self.tx.send(e);
        self.ctx.request_repaint();
    }

    fn cancel_completion(&self) {
        if let Some(h) = self.completion.lock().unwrap().take() {
            h.abort();
        }
    }

    fn start_completion(self: &Arc<Self>) {
        self.cancel_completion();
        let Some(host) = self.dock.host() else { return };
        let me = self.clone();
        let task = self.rt.spawn(async move {
            let ctx = tokio::task::spawn_blocking(move || editor::context(host)).await;
            let result = async {
                let ctx = ctx.map_err(|e| e.to_string())??;
                let _ = me.pop.send(Cmd::Status("AI думает...   Esc отмена".into()));
                let cfg = me.cfg.lock().unwrap().clone();
                if cfg.backend == Backend::Claude {
                    return ai::complete(ai::client()?, cfg.completion_model, win::platform_version(host), ctx).await;
                }
                let status = |s: String| {
                    let _ = me.pop.send(Cmd::Status(s));
                };
                let link = me.engine.link(Role::Fim, &cfg.local_completion, cfg.gpu, status).await?;
                let first = std::sync::atomic::AtomicBool::new(true);
                let r = local::complete(link, project_dir(&cfg).as_deref(), ctx, |t| {
                    let _ = me.pop.send(if first.swap(false, SeqCst) { Cmd::Suggest(t) } else { Cmd::Grow(t) });
                })
                .await?;
                // Подсказка уже на экране: дописываем её, закрытую не открываем.
                if first.load(SeqCst) {
                    return Ok(r);
                }
                let _ = me.pop.send(Cmd::Grow(r));
                Err(String::new())
            }
            .await;
            let _ = me.pop.send(match result {
                Ok(t) if t.trim().is_empty() => Cmd::Status("Дополнить нечего".into()),
                Ok(t) => Cmd::Suggest(t),
                Err(e) if e.is_empty() => return,
                Err(e) => {
                    me.send(Ev::Notice(e.clone()));
                    Cmd::Status(e.lines().next().unwrap_or("Ошибка").to_owned())
                }
            });
        });
        *self.completion.lock().unwrap() = Some(task.abort_handle());
    }

    /// Загрузить модель дополнения заранее, когда открыт конфигуратор.
    fn warm_up(self: &Arc<Self>) {
        let me = self.clone();
        self.rt.spawn(async move {
            let cfg = me.cfg.lock().unwrap().clone();
            if cfg.backend != Backend::Local {
                return;
            }
            let r = async { local::warm(me.engine.link(Role::Fim, &cfg.local_completion, cfg.gpu, |_| ()).await?).await }.await;
            if let Err(e) = r {
                me.send(Ev::Notice(e));
            }
        });
    }

    fn on_key(self: &Arc<Self>, k: Key) {
        match k {
            Key::Complete => self.start_completion(),
            Key::Cancel => self.cancel_completion(),
            Key::Accept(t) => {
                self.cancel_completion();
                self.paste(t)
            }
            Key::Focus => {
                let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(self.dock.panel().h()) };
                self.send(Ev::FocusInput);
            }
        }
    }

    fn paste(self: &Arc<Self>, text: String) {
        let me = self.clone();
        std::thread::spawn(move || {
            let r = me.dock.host().ok_or_else(|| "Конфигуратор не найден".to_owned()).and_then(|h| editor::paste(h, &text));
            if let Err(e) = r {
                me.send(Ev::Notice(e));
            }
        });
    }

    /// Забрать текст из редактора и вернуть фокус панели.
    fn grab(self: &Arc<Self>, kind: Kind, then: impl FnOnce(Result<Option<String>, String>) -> Ev + Send + 'static) {
        let me = self.clone();
        std::thread::spawn(move || {
            let r = match me.dock.host() {
                None => Err("Конфигуратор не найден. Запустите 1С в режиме конфигуратора".into()),
                Some(h) => match kind {
                    Kind::Selection => editor::selection(h),
                    Kind::Module => editor::context(h).map(|c| Some(c.prefix + &c.suffix).filter(|t| !t.trim().is_empty())),
                },
            };
            let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(me.dock.panel().h()) };
            me.send(then(r));
        });
    }
}

pub struct App {
    pub sh: Arc<Shared>,
    rx: Receiver<Ev>,
    msgs: Vec<Msg>,
    history: Memory,
    status: String,
    pub models: Vec<String>,
    input: String,
    attached: Vec<Attachment>,
    pub running: Option<(u64, AbortHandle)>,
    /// Ответ уже в истории, идёт проверка его кода.
    answered: bool,
    next_id: u64,
    pub notice: Option<String>,
    pub settings: settings::Window,
    focus: bool,
    host_title: Option<String>,
    version: Option<String>,
    dragging: bool,
    input_focused: bool,
    dock_thread: Option<std::thread::JoinHandle<()>>,
}

struct Action {
    icon: &'static str,
    name: &'static str,
    about: &'static str,
    prompt: &'static str,
}

static ACTIONS: [Action; 5] = [
    Action { icon: icon::HELP, name: "Объяснить", about: "Что делает выделенный код", prompt: "Объясни, что делает этот код." },
    Action {
        icon: icon::SEARCH,
        name: "Ошибки",
        about: "Логика, блокировки, запросы в цикле",
        prompt: "Найди ошибки и риски в этом коде: логика, блокировки, запросы в цикле, клиент-серверные вызовы. Для каждой дай исправление.",
    },
    Action {
        icon: icon::REPAIR,
        name: "Улучшить",
        about: "Понятнее и быстрее, поведение то же",
        prompt: "Перепиши этот код понятнее и быстрее, не меняя поведения. Дай полную замену выделенного фрагмента и коротко объясни изменения.",
    },
    Action {
        icon: icon::EDIT,
        name: "Описание",
        about: "Комментарий к процедуре по стандарту 1С",
        prompt: "Напиши к этой процедуре или функции комментарий-описание по стандарту 1С: назначение, Параметры, Возвращаемое значение. Дай полную замену фрагмента вместе с кодом.",
    },
    Action {
        icon: icon::DATABASE,
        name: "Запрос",
        about: "Соединения, индексы, виртуальные таблицы",
        prompt: "Проверь и оптимизируй запрос 1С в этом коде: соединения, индексы, виртуальные таблицы и их параметры, обращения через точку. Дай полную замену фрагмента.",
    },
];

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        look::install(&cc.egui_ctx);
        let (cfg, warn) = Config::load();
        look::set_theme(&cc.egui_ctx, cfg.theme);
        let backend = cfg.backend;
        let dock = Arc::new(Dock::default());
        dock.width.store(cfg.panel_width, SeqCst);
        dock.inside.store(cfg.dock == DockMode::Inside, SeqCst);
        let (tx, rx) = channel();
        let (ptx, prx) = channel();
        let sh = Arc::new(Shared {
            dock: dock.clone(),
            rt: tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio"),
            tx,
            ctx: cc.egui_ctx.clone(),
            cfg: Mutex::new(cfg),
            pop: ptx,
            completion: Mutex::new(None),
            engine: Engine::new(),
            checker: Checker::default(),
        });
        let s = sh.clone();
        let dock_thread = std::thread::spawn(move || {
            // Окно создаёт eframe, находим его по заголовку в своём процессе.
            while s.dock.panel().some().is_none() && !s.dock.stop.load(SeqCst) {
                if let Some(w) = win::own_window(TITLE) {
                    s.dock.panel.store(w.0, SeqCst);
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            s.dock.run(|h| s.send(Ev::Host(h)));
        });
        let (k, e) = (sh.clone(), sh.clone());
        std::thread::spawn(move || popup::run(dock, prx, move |x| k.on_key(x), move |x| e.send(Ev::Notice(x))));
        let notice = warn.or_else(|| if backend == Backend::Claude { ai::client().err() } else { None });
        Self {
            sh,
            rx,
            msgs: vec![],
            history: Memory::new(backend),
            status: String::new(),
            models: engine::models(),
            input: String::new(),
            attached: vec![],
            running: None,
            answered: false,
            next_id: 0,
            notice,
            settings: Default::default(),
            focus: false,
            host_title: None,
            version: None,
            dragging: false,
            input_focused: false,
            dock_thread: Some(dock_thread),
        }
    }

    fn attach(&mut self, kind: Kind, text: String) {
        self.attached.retain(|a| a.kind != kind);
        self.attached.push(Attachment { kind, text });
    }

    fn events(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Ev::Host(h) => {
                    self.host_title = h.map(|w| w.title());
                    self.version = h.and_then(win::platform_version);
                    if h.is_some() {
                        self.sh.warm_up();
                    }
                }
                Ev::Attach(kind, Ok(Some(t))) => {
                    self.attach(kind, t);
                    self.notice = None;
                    self.focus = true;
                }
                Ev::Folder(p) => {
                    let mut c = self.sh.cfg.lock().unwrap().clone();
                    c.project_dir = p.to_string_lossy().into_owned();
                    let ctx = self.sh.ctx.clone();
                    self.apply(&ctx, c);
                }
                Ev::Ask(Ok(Some(t)), a) => {
                    self.attach(Kind::Selection, t);
                    self.notice = None;
                    self.ask(a.prompt.to_owned(), Some(a.name));
                }
                Ev::Attach(_, Ok(None)) | Ev::Ask(Ok(None), _) => {
                    self.notice = Some("Текст не получен. Откройте модуль и выделите в нём код".into());
                }
                Ev::Attach(_, Err(e)) | Ev::Ask(Err(e), _) | Ev::Notice(e) => self.notice = Some(e),
                Ev::Progress(id, p) if self.running.as_ref().is_some_and(|r| r.0 == id) => match p {
                    Progress::Text(t) => {
                        self.status = "Отвечаю".into();
                        match self.msgs.last_mut() {
                            Some(Msg::Bot(b)) => b.push_str(&t),
                            _ => self.msgs.push(Msg::Bot(t)),
                        }
                    }
                    Progress::Status(t) => self.status = t,
                    Progress::Tool(t) => self.msgs.push(Msg::Tool(t)),
                    Progress::Check(ok, t) => self.msgs.push(Msg::Check(ok, t)),
                    Progress::Replace(old, new) => {
                        let last = self.msgs.iter_mut().rev().find_map(|m| if let Msg::Bot(b) = m { Some(b) } else { None });
                        if let Some(b) = last {
                            *b = b.replace(&old, &new);
                        }
                    }
                },
                Ev::Answered(id, h) if self.running.as_ref().is_some_and(|r| r.0 == id) => {
                    self.history = h;
                    self.answered = true;
                }
                Ev::Done(id, r) if self.running.as_ref().is_some_and(|r| r.0 == id) => {
                    self.running = None;
                    match r {
                        Ok(h) => self.history = h,
                        Err(e) => self.msgs.push(Msg::Error(e)),
                    }
                }
                Ev::Progress(..) | Ev::Done(..) | Ev::Answered(..) => {}
                Ev::FocusInput => self.focus = true,
            }
        }
    }

    fn ask(&mut self, text: String, title: Option<&str>) {
        let text = text.trim().to_owned();
        if text.is_empty() || self.running.is_some() {
            return;
        }
        let cfg = self.sh.cfg.lock().unwrap().clone();
        let client = match cfg.backend {
            Backend::Local => None,
            Backend::Claude => match ai::client() {
                Ok(c) => Some(c),
                Err(e) => {
                    self.notice = Some(e);
                    return;
                }
            },
        };
        let mut question = String::new();
        let mut names = vec![];
        for a in self.attached.drain(..) {
            let (tag, name) = match a.kind {
                Kind::Selection => ("выделенный_код", "выделение"),
                Kind::Module => ("модуль", "модуль"),
            };
            question.push_str(&format!("<{tag}>\n{}\n</{tag}>\n\n", a.text));
            names.push(format!("{name}, строк: {}", a.text.lines().count()));
        }
        question.push_str(&text);
        self.msgs.push(Msg::User { text: title.map_or(text, str::to_owned), attached: names.join("; ") });
        let project = project_dir(&cfg);
        self.status = "Думаю".into();
        self.answered = false;
        self.next_id += 1;
        let id = self.next_id;
        let (sh, p) = (self.sh.clone(), self.sh.clone());
        let (history, version) = (self.history.clone(), self.version.clone());
        let task = self.sh.rt.spawn(async move {
            let check = cfg.check && bsl::installed();
            if check {
                // Сервер проверки запускается, пока модель пишет.
                let s = sh.clone();
                sh.rt.spawn(async move { s.checker.warm().await });
            }
            // Ответ может идти частями между вызовами инструментов, проверяем последнюю.
            let answer = Arc::new(Mutex::new(String::new()));
            let copy = answer.clone();
            let progress = move |x| {
                match &x {
                    Progress::Text(t) => copy.lock().unwrap().push_str(t),
                    Progress::Tool(_) => copy.lock().unwrap().clear(),
                    _ => {}
                }
                p.send(Ev::Progress(id, x))
            };
            let (client2, version2, model) = (client.clone(), version.clone(), cfg.chat_model.clone());
            let mut r = match (client, history) {
                (Some(c), h) => {
                    let h = if let Memory::Claude(h) = h { h } else { vec![] };
                    ai::chat(c, cfg.chat_model.clone(), version, project, h, question, progress).await.map(Memory::Claude)
                }
                (None, h) => {
                    let h = if let Memory::Local(h) = h { h } else { vec![] };
                    match sh.engine.link(Role::Chat, &cfg.local_chat, cfg.gpu, |s| progress(Progress::Status(s))).await {
                        Ok(link) => local::chat(link, version, project.as_deref(), h, question, progress).await.map(Memory::Local),
                        Err(e) => Err(e),
                    }
                }
            };
            if check && let Ok(h) = &mut r {
                sh.send(Ev::Answered(id, h.clone()));
                let text = answer.lock().unwrap().clone();
                let ask = |q: String| {
                    let (sh, cfg, client, version, model) = (sh.clone(), cfg.clone(), client2.clone(), version2.clone(), model.clone());
                    async move {
                        let out = Mutex::new(String::new());
                        let keep = |p| {
                            if let Progress::Text(t) = p {
                                out.lock().unwrap().push_str(&t);
                            }
                        };
                        match client {
                            Some(c) => drop(ai::chat(c, model, version, None, vec![], q, keep).await?),
                            None => {
                                let link = sh.engine.link(Role::Chat, &cfg.local_chat, cfg.gpu, |_| ()).await?;
                                local::chat(link, version, None, vec![], q, keep).await?;
                            }
                        }
                        Ok(out.into_inner().unwrap())
                    }
                };
                let send = |x| sh.send(Ev::Progress(id, x));
                h.correct(&refine::run(&sh.checker, &text, send, ask).await);
                let s = sh.clone();
                sh.rt.spawn(async move { s.checker.stop_when_idle().await });
            }
            sh.send(Ev::Done(id, r));
        });
        self.running = Some((id, task.abort_handle()));
    }

    pub fn pick_folder(&self) {
        let sh = self.sh.clone();
        std::thread::spawn(move || {
            if let Some(p) = rfd::FileDialog::new().set_title("Папка с выгрузкой конфигурации").pick_folder() {
                sh.send(Ev::Folder(p));
            }
        });
    }

    /// Применить и сохранить изменённые настройки.
    pub fn apply(&mut self, ctx: &egui::Context, c: Config) {
        let local = c.backend == Backend::Local;
        let switched = c.backend != self.sh.cfg.lock().unwrap().backend;
        self.sh.dock.inside.store(c.dock == DockMode::Inside, SeqCst);
        look::set_theme(ctx, c.theme);
        if let Err(e) = c.save() {
            self.notice = Some(format!("Настройки не сохранены: {e}"));
        }
        *self.sh.cfg.lock().unwrap() = c;
        if switched {
            self.history = Memory::new(if local { Backend::Local } else { Backend::Claude });
            self.notice = if local { None } else { ai::client().err() };
            if !self.msgs.is_empty() {
                self.msgs.push(Msg::Tool("Модель сменилась, прежний разговор она не видит".into()));
            }
            let sh = self.sh.clone();
            self.sh.rt.spawn(async move {
                sh.engine.stop().await;
                if local {
                    sh.warm_up();
                }
            });
        }
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let p = look::pal(ui);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if look::icon_button(ui, icon::CLOSE, "Закрыть помощника", true).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if look::icon_button(ui, icon::SETTINGS, "Настройки", true).clicked() {
                    let ctx = ui.ctx().clone();
                    self.open_settings(&ctx);
                }
                if look::icon_button(ui, icon::ADD, "Новый чат", self.running.is_none() && !self.msgs.is_empty()).clicked() {
                    self.msgs.clear();
                    self.history = Memory::new(self.sh.cfg.lock().unwrap().backend);
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new("AI-помощник").font(FontId::new(14.5, look::bold())));
                    let state = match (&self.host_title, &self.version) {
                        (Some(t), Some(v)) => format!("{v}  {}", t.trim_start_matches("Конфигуратор").trim_start_matches([' ', '-'])),
                        (Some(t), None) => t.clone(),
                        _ => "Жду запуска конфигуратора".into(),
                    };
                    ui.add(egui::Label::new(small(state, &p)).truncate());
                });
            });
        });
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        let p = look::pal(ui);
        if let Some(n) = self.notice.clone() {
            Frame::new().fill(p.error_bg).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.label(look::glyph(icon::WARNING, 14.0, p.error));
                    let w = ui.available_width() - 36.0;
                    ui.allocate_ui(egui::vec2(w, 0.0), |ui| ui.add(egui::Label::new(RichText::new(n).color(p.error)).wrap()));
                    if look::icon_button(ui, icon::CLOSE, "Скрыть", true).clicked() {
                        self.notice = None;
                    }
                });
            });
        }
        let idle = self.running.is_none();
        if !self.msgs.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for a in &ACTIONS {
                    if look::pill(ui, "", a.name, idle).on_hover_text(a.about).clicked() {
                        self.sh.grab(Kind::Selection, move |r| Ev::Ask(r, a));
                    }
                }
            });
        }
        let stroke = if self.input_focused { Stroke::new(1.5, p.accent) } else { Stroke::new(1.0, p.line) };
        let mut send = false;
        look::card(&p).stroke(stroke).corner_radius(CornerRadius::same(12)).show(ui, |ui| {
            self.attachments(ui);
            // consume_key не различает Enter и Shift+Enter, проверяем Shift сами.
            send = self.input_focused && ui.input_mut(|i| !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            let edit = egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.input)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .frame(Frame::NONE)
                        .hint_text("Спросите о коде или опишите, что написать"),
                )
            });
            if std::mem::take(&mut self.focus) {
                edit.inner.request_focus();
            }
            self.input_focused = edit.inner.has_focus();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if look::quiet_button(ui, icon::CODE, "Выделение").on_hover_text("Приложить выделенный код").clicked() {
                    self.sh.grab(Kind::Selection, |r| Ev::Attach(Kind::Selection, r));
                }
                if look::quiet_button(ui, icon::DOCUMENT, "Модуль").on_hover_text("Приложить весь модуль").clicked() {
                    self.sh.grab(Kind::Module, |r| Ev::Attach(Kind::Module, r));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if let Some((_, h)) = &self.running {
                        if look::round_button(ui, true, true).clicked() {
                            h.abort();
                            self.running = None;
                            self.msgs.push(Msg::Tool(if self.answered { "Проверка кода остановлена" } else { "Остановлено. Этот вопрос и ответ не войдут в контекст следующих" }.into()));
                        }
                    } else {
                        send |= look::round_button(ui, false, !self.input.trim().is_empty()).clicked();
                    }
                    self.model_menu(ui);
                });
            });
        });
        if send && self.running.is_none() && !self.input.trim().is_empty() {
            let text = self.input.clone();
            self.ask(text, None);
            if self.running.is_some() {
                self.input.clear();
            }
        }
    }

    fn attachments(&mut self, ui: &mut egui::Ui) {
        if self.attached.is_empty() {
            return;
        }
        let p = look::pal(ui);
        let mut drop = None;
        ui.horizontal_wrapped(|ui| {
            for (i, a) in self.attached.iter().enumerate() {
                let (ic, name) = if a.kind == Kind::Selection { (icon::CODE, "Выделение") } else { (icon::DOCUMENT, "Модуль") };
                Frame::new().fill(p.raised).corner_radius(CornerRadius::same(7)).inner_margin(Margin { left: 8, right: 2, top: 0, bottom: 0 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(look::glyph(ic, 12.5, p.muted));
                        ui.label(RichText::new(format!("{name}, {} стр.", a.text.lines().count())).size(12.5));
                        if look::icon_button(ui, icon::CLOSE, "Убрать", true).clicked() {
                            drop = Some(i);
                        }
                    });
                });
            }
        });
        if let Some(i) = drop {
            self.attached.remove(i);
        }
    }

    /// Быстрый выбор модели чата.
    fn model_menu(&mut self, ui: &mut egui::Ui) {
        let p = look::pal(ui);
        let cfg = self.sh.cfg.lock().unwrap().clone();
        let local = cfg.backend == Backend::Local;
        let name = look::model_name(if local { &cfg.local_chat } else { &cfg.chat_model });
        let button = egui::Button::new((RichText::new(name).size(12.5).color(p.muted), look::glyph(icon::DOWN, 9.0, p.muted))).frame_when_inactive(false);
        let idle = self.running.is_none();
        ui.add_enabled_ui(idle, |ui| {
            egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                ui.set_min_width(200.0);
                if local {
                    for m in self.models.clone() {
                        if ui.selectable_label(m == cfg.local_chat, look::model_name(&m)).clicked() {
                            let c = Config { local_chat: m, ..cfg.clone() };
                            let ctx = ui.ctx().clone();
                            self.apply(&ctx, c);
                            ui.close();
                        }
                    }
                    ui.separator();
                }
                if ui.selectable_label(false, "Настроить модели").clicked() {
                    let ctx = ui.ctx().clone();
                    self.open_settings(&ctx);
                    ui.close();
                }
            });
        });
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        let p = look::pal(ui);
        ui.add_space(14.0);
        ui.label(RichText::new("Что сделать с кодом?").font(FontId::new(20.0, look::bold())));
        ui.label(RichText::new("Выделите фрагмент в модуле и выберите действие или задайте вопрос внизу.").color(p.muted));
        ui.add_space(8.0);
        for a in &ACTIONS {
            if look::row_button(ui, a.icon, a.name, a.about, false, true).clicked() {
                self.sh.grab(Kind::Selection, move |r| Ev::Ask(r, a));
            }
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for (k, t) in [("Alt + \\", "дополнить код"), ("Alt + Q", "перейти сюда")] {
                Frame::new().fill(p.raised).corner_radius(5.0).inner_margin(Margin::symmetric(6, 2)).show(ui, |ui| ui.label(RichText::new(k).monospace().size(12.0)));
                ui.label(small(t, &p));
                ui.add_space(8.0);
            }
        });
        let note = match self.sh.cfg.lock().unwrap().backend {
            Backend::Local => "Модель работает на этом компьютере, код никуда не отправляется. Проверяйте её ответы.",
            Backend::Claude => "Приложенный код и найденные файлы выгрузки отправляются в Claude API.",
        };
        ui.label(small(note, &p));
    }

    fn messages(&mut self, ui: &mut egui::Ui) {
        if self.msgs.is_empty() {
            return self.welcome(ui);
        }
        let p = look::pal(ui);
        ui.spacing_mut().item_spacing.y = 10.0;
        for (i, m) in self.msgs.iter().enumerate() {
            ui.push_id(i, |ui| match m {
                Msg::User { text, attached } => {
                    ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                        let max = ui.available_width() * 0.88;
                        Frame::new().fill(p.raised).corner_radius(CornerRadius { nw: 12, ne: 12, sw: 12, se: 3 }).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                            ui.set_max_width(max);
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(text);
                                if !attached.is_empty() {
                                    ui.label(small(attached, &p));
                                }
                            });
                        });
                    });
                }
                Msg::Tool(t) => {
                    ui.horizontal_top(|ui| {
                        ui.label(look::glyph(icon::SEARCH, 12.0, p.muted));
                        ui.add(egui::Label::new(small(t, &p)).wrap());
                    });
                }
                Msg::Check(ok, t) => {
                    let (ic, color) = if *ok { (icon::CHECK, p.ok) } else { (icon::WARNING, p.error) };
                    ui.horizontal_top(|ui| {
                        ui.label(look::glyph(ic, 13.0, color));
                        ui.add(egui::Label::new(RichText::new(t).size(13.0).color(color)).wrap());
                    });
                }
                Msg::Error(t) => {
                    Frame::new().fill(p.error_bg).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(t).color(p.error));
                    });
                }
                Msg::Bot(t) => {
                    for (j, part) in markup::split(t).into_iter().enumerate() {
                        ui.push_id(j, |ui| self.part(ui, part));
                    }
                }
            });
        }
        if self.running.is_some() {
            ui.horizontal_top(|ui| {
                ui.add(egui::Spinner::new().size(15.0).color(p.muted));
                ui.add(egui::Label::new(RichText::new(&self.status).size(13.0).color(p.muted)).wrap());
            });
        }
    }

    fn part(&self, ui: &mut egui::Ui, part: Part) {
        let p = look::pal(ui);
        let (lang, code) = match part {
            Part::Text(t) => {
                ui.label(markup::rich(&t, 14.0, &p));
                return;
            }
            Part::Code { lang, code } => (lang, code),
        };
        Frame::new().fill(p.code_bg).stroke(Stroke::new(1.0, p.line)).corner_radius(CornerRadius::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            Frame::new().inner_margin(Margin { left: 12, right: 6, top: 5, bottom: 5 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(small(if matches!(lang.as_str(), "bsl" | "1c" | "") { "1С" } else { &lang }, &p));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let tip = "Заменит выделение или вставит у каретки. Отмена: Ctrl+Z";
                        if look::primary(ui, icon::INSERT, "Вставить", self.running.is_none()).on_hover_text(tip).clicked() {
                            self.sh.paste(code.clone());
                        }
                        // Полторы секунды показываем, что код скопирован.
                        let id = ui.scope_id().with("copied");
                        let now = ui.input(|i| i.time);
                        let copied = ui.data(|d| d.get_temp::<f64>(id)).is_some_and(|t| now - t < 1.5);
                        let (ic, name) = if copied { (icon::CHECK, "Скопировано") } else { (icon::COPY, "Копировать") };
                        if look::quiet_button(ui, ic, name).clicked() {
                            ui.ctx().copy_text(code.clone());
                            ui.data_mut(|d| d.insert_temp(id, now));
                        }
                        if copied {
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
                        }
                    });
                });
            });
            let y = ui.cursor().min.y;
            ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, p.line));
            Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.add(egui::Label::new(markup::highlight(&code, 13.0, &p)).extend());
                });
            });
        });
    }

    /// Пример разговора для проверки вида: ai1c --demo, только в отладочной сборке.
    #[cfg(debug_assertions)]
    pub fn demo(&mut self) {
        self.msgs = vec![
            Msg::User { text: "Ошибки".into(), attached: "выделение, строк: 7".into() },
            Msg::Tool("Проверка кода: запрос выполняется в цикле".into()),
            Msg::Bot("**Ошибка:** запрос выполняется внутри цикла, `Выборка.Цена` читается без проверки.\n\n```bsl\n// Цены одним запросом\nМассив = Товары.ВыгрузитьКолонку(\"Номенклатура\");\nДля Каждого Стр Из Товары Цикл\n\tНайденная = Таблица.Найти(Стр.Номенклатура, \"Номенклатура\");\n\tЕсли Найденная <> Неопределено Тогда\n\t\tСтр.Цена = Найденная.Цена;\n\tКонецЕсли;\nКонецЦикла;\n```\nТеперь обращение к базе одно.".into()),
            Msg::Check(true, "Исправлено ошибок: 2. Проверка кода пройдена".into()),
            Msg::Check(false, "Проверьте вручную: строка 3: Не следует использовать виртуальные таблицы без параметров".into()),
            Msg::User { text: "А если цены нет на дату документа? Напиши вариант с ценой по умолчанию из справочника".into(), attached: String::new() },
            Msg::Error("Приложенный код не помещается в память локальной модели. Выделите одну процедуру вместо всего модуля.".into()),
        ];
        self.attached.push(Attachment { kind: Kind::Selection, text: "А\nБ\nВ".into() });
        self.notice = Some("Текст не получен. Откройте модуль и выделите в нём код".into());
    }

    /// Левая кромка панели меняет её ширину.
    fn resize_edge(&mut self, ui: &mut egui::Ui) {
        let r = ui.max_rect();
        let edge = egui::Rect::from_min_max(r.min, egui::pos2(r.min.x + 5.0, r.max.y));
        let resp = ui.interact(edge, ui.scope_id().with("edge"), egui::Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        ui.painter().rect_filled(egui::Rect::from_min_size(r.min, egui::vec2(1.0, r.height())), 0.0, look::pal(ui).line);
        if resp.dragged() {
            self.dragging = true;
            let mut p = windows::Win32::Foundation::POINT::default();
            if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) }.is_ok() {
                let w = (self.sh.dock.panel().rect().right - p.x).clamp(300, 1200);
                self.sh.dock.width.store(w, SeqCst);
            }
        } else if std::mem::take(&mut self.dragging) {
            let mut c = self.sh.cfg.lock().unwrap();
            c.panel_width = self.sh.dock.width.load(SeqCst);
            let _ = c.save();
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, _ctx: &egui::Context, _f: &mut eframe::Frame) {
        self.events();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _f: &mut eframe::Frame) {
        let p = look::pal(ui);
        let frame = Frame::new().fill(p.bg).inner_margin(Margin::symmetric(12, 8));
        egui::Panel::top("head").frame(frame).show(ui, |ui| self.header(ui));
        egui::Panel::bottom("foot").show_separator_line(false).frame(frame).show(ui, |ui| self.footer(ui));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| self.messages(ui));
        });
        self.resize_edge(ui);
        let ctx = ui.ctx().clone();
        self.settings_window(&ctx);
    }

    fn on_exit(&mut self) {
        self.sh.dock.stop.store(true, SeqCst);
        // Окно панели принадлежит этому потоку: ждём, но не дольше секунды.
        if let Some(t) = self.dock_thread.take() {
            for _ in 0..50 {
                if t.is_finished() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    }
}
