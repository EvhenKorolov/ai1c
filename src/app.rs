//! Панель: чат, быстрые действия, настройки.
use crate::ai::{self, History, Progress};
use crate::bsl::{self, Checker};
use crate::config::{Backend, Config, DockMode, View};
use crate::engine::{self, Engine, Role};
use crate::local::{self, Turn};
use crate::markup::{self, Part};
use crate::make::{self, Made};
use crate::popup::{Cmd, Key};
use crate::spec;
use crate::update::{self, State};
use crate::look::{self, icon, small};
use crate::win::{self, Dock, Win};
use crate::patch::{self, Review, Stamp, Verdict};
use crate::samples::{self, Sample};
use crate::window;
use crate::{edit, editor, menu, popup, refine, settings, tidy};
use eframe::egui::{self, CornerRadius, FontId, Frame, Margin, RichText, Stroke};
use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use tokio::runtime::Runtime;
use tokio::task::AbortHandle;

pub mod history;
mod studio;
mod view;

const STUDY: &str = "Разбери этот файл: что он делает, как устроен, какие в коде ошибки и риски, что стоит улучшить в первую очередь. Называй методы и строки.";

pub const TITLE: &str = "ИИшница 1С";

enum Ev {
    Host(Option<Win>),
    /// На сервере изменился список Конфигураторов.
    Far,
    Attach(Kind, Grab),
    Ask(Grab, &'static Action),
    /// Команда из поля ввода, которой нужен код конфигуратора: название, просьба, правка ли это.
    Order(Grab, String, String, bool),
    /// Приложить код и ждать, что с ним сделать.
    Edit(Grab),
    Pick(Pick),
    /// Правка готова: исходный текст, новый и пояснение.
    Edited(u64, Result<Box<(Review, String)>, String>),
    /// Правка записана в модуль: номер сообщения и новое состояние.
    Applied(usize, Result<Box<Review>, String>),
    Sample(Result<Box<Sample>, String>),
    Findings(String, Vec<String>),
    /// Открыть код в редакторе панели.
    Open(Grab),
    Page(window::From),
    /// Правка кода в редакторе панели: прежний текст, новый и пояснение.
    Desk(u64, Result<(String, String, String), String>),
    DeskSaved(Result<String, String>),
    /// Запрос готов: текст и пояснение.
    Query(u64, Result<(String, String), String>),
    /// Окно растянули мышью.
    Resized(i32),
    Folder(PathBuf),
    /// Выгрузку конфигурации обновили, и она перечитана.
    Renewed,
    Progress(u64, Progress),
    /// Ответ готов, дальше идёт проверка кода.
    Answered(u64, Memory),
    Done(u64, Result<Memory, String>),
    Made(u64, Result<Box<Made>, String>),
    Machine(crate::hw::Machine),
    Load(crate::fetch::Step),
    Update(State),
    Notice(String),
    FocusInput,
}

/// Код из редактора и как его назвать.
type Grab = Result<Option<(String, String)>, String>;

/// Пункт меню в конфигураторе.
#[derive(Clone, Copy)]
enum Pick {
    Action(&'static Action),
    Edit,
    Ask,
    Complete,
    Window,
    None,
}

/// Код в редакторе панели.
struct Desk {
    title: String,
    /// Что сейчас стоит в модуле.
    base: String,
    /// Код взят из конфигуратора, его можно записать обратно.
    writable: bool,
    /// Новый код: в модуле его ещё нет.
    draft: bool,
}

/// Для чего пишут код: заголовок с объектом и прочитанный внешний файл.
type Near = (String, String);

/// Куда код уходит с этого компьютера. None: никуда, модель здесь.
fn outside(c: &Config) -> Option<String> {
    match c.backend {
        Backend::Claude => Some("Claude API".into()),
        _ => Some(crate::server::place(c)).filter(|p| !p.is_empty()),
    }
}

/// Подсказки у каретки просим у сервера, только если своей модели для них нет.
fn by_chat(c: &Config) -> bool {
    c.backend == Backend::Server && !crate::engine::models().contains(&c.local_completion)
}

/// Чем сейчас занят разговор. Без режима это обычные вопросы о коде.
#[derive(Clone, PartialEq)]
enum Mode {
    /// Только вопросы, даже если просьба похожа на правку.
    Ask,
    Make(spec::Kind),
    Edit,
    Sample(Box<Sample>),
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
            Backend::Local | Backend::Server => Memory::Local(vec![]),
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
    if crate::meta::foreign() {
        return None;
    }
    Some(PathBuf::from(cfg.project_dir.trim())).filter(|p| !p.as_os_str().is_empty() && p.is_dir())
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Selection,
    Module,
    /// Выделение, а без него метод под кареткой или весь модуль.
    Auto,
}

struct Attachment {
    kind: Kind,
    title: String,
    text: String,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum Msg {
    User { text: String, attached: String, #[serde(default)] again: Option<Box<history::Again>> },
    Bot(String),
    Tool(String),
    Check(bool, String),
    Made(Box<Made>),
    Review(Box<Review>),
    Sample(Box<Sample>, Option<Vec<String>>),
    Error(String),
}

/// Какие сочетания оказались заняты и что работает вместо них.
fn swapped(want: &[&str; 2], now: &[String; 2]) -> Option<String> {
    let say = |i: usize, what: &str| match now[i].as_str() {
        k if k == want[i] => None,
        "" => Some(format!("{} занимает другая программа, свободного сочетания для «{what}» не нашлось.", want[i])),
        k => Some(format!("{} занимает другая программа. Чтобы {what}, нажимайте {k}.", want[i])),
    };
    let all: Vec<String> = [say(1, "перейти в чат"), say(0, "дополнить код")].into_iter().flatten().collect();
    (!all.is_empty()).then(|| format!("{} Сочетания меняются в настройках: Клавиши", all.join(" ")))
}

pub struct Shared {
    pub dock: Arc<Dock>,
    /// Конфигуратор на сервере, если выбран он, а не окно на этом компьютере.
    pub far: Mutex<Option<crate::far::Chosen>>,
    pub rt: Runtime,
    tx: Sender<Ev>,
    ctx: egui::Context,
    pub cfg: Mutex<Config>,
    pop: Sender<Cmd>,
    completion: Mutex<Option<AbortHandle>>,
    pub console: crate::console::Console,
    /// Сочетания, которые сейчас работают в конфигураторе: дополнение и чат.
    pub keys: Mutex<[String; 2]>,
    /// Дополнение в редакторе панели.
    ghost: Mutex<Option<AbortHandle>>,
    /// Поручение модели без чата: план задачи, описание доработки.
    errand: Mutex<Option<AbortHandle>>,
    engine: Engine,
    checker: Checker,
    /// Идёт проверка обновлений.
    updating: std::sync::atomic::AtomicBool,
}

impl Shared {
    fn new(dock: Arc<Dock>, tx: Sender<Ev>, ctx: egui::Context, cfg: Config, pop: Sender<Cmd>) -> Self {
        Self {
            dock,
            far: Default::default(),
            rt: tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio"),
            tx,
            ctx,
            cfg: Mutex::new(cfg),
            pop,
            completion: Mutex::new(None),
            console: Default::default(),
            keys: Default::default(),
            ghost: Mutex::new(None),
            errand: Mutex::new(None),
            engine: Engine::new(),
            checker: Checker::default(),
            updating: Default::default(),
        }
    }
    /// Конфигуратор, с которым идёт обмен кодом.
    pub fn host(&self) -> Result<crate::far::Host, String> {
        if let Some(c) = &*self.far.lock().unwrap() {
            return crate::far::Host::far(c);
        }
        self.dock.host().map(crate::far::Host::Near).ok_or_else(|| "Конфигуратор не найден. Запустите 1С в режиме конфигуратора".into())
    }

    /// Ждать серверы по RDP.
    pub fn listen_far(self: &Arc<Self>) {
        let me = self.clone();
        crate::far::listen(move |t| me.send(t.map_or(Ev::Far, Ev::Notice)));
    }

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
                if by_chat(&cfg) {
                    return local::complete_by_chat(me.engine.talk(&cfg, status).await?, win::platform_version(host).as_deref(), ctx).await;
                }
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
            if cfg.backend == Backend::Claude || by_chat(&cfg) {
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
            Key::Keys(now) => {
                let mut c = self.cfg.lock().unwrap();
                let news = swapped(&[&c.key_complete, &c.key_chat], &now);
                let mark = now.join(" ");
                *self.keys.lock().unwrap() = now;
                // О замене говорим один раз, а не при каждом переходе в конфигуратор.
                if let Some(t) = news.filter(|_| c.keys_told != mark) {
                    c.keys_told = mark;
                    let _ = c.save();
                    drop(c);
                    self.send(Ev::Notice(t));
                }
            }
        }
    }

    fn paste(self: &Arc<Self>, text: String) {
        let me = self.clone();
        std::thread::spawn(move || {
            let r = me.host().and_then(|h| h.paste(&text));
            if let Err(e) = r {
                me.send(Ev::Notice(e));
            }
        });
    }

    /// Проверить обновления сейчас.
    /// Оценить компьютер. Занимает доли секунды, но окно на это время не держим.
    pub fn assess(self: &Arc<Self>) {
        let me = self.clone();
        self.rt.spawn_blocking(move || me.send(Ev::Machine(crate::hw::assess(&crate::fetch::folder()))));
    }

    pub fn check_update(self: &Arc<Self>) {
        if self.updating.swap(true, SeqCst) {
            return;
        }
        let me = self.clone();
        self.rt.spawn(async move {
            let r = update::run(update::CURRENT, None, |s| me.send(Ev::Update(s))).await;
            me.updating.store(false, SeqCst);
            me.send(Ev::Update(r));
        });
    }

    fn open_file(self: &Arc<Self>, path: PathBuf) {
        let me = self.clone();
        std::thread::spawn(move || {
            let r = me.host().and_then(|h| h.open_file(&path));
            if let Err(e) = r {
                me.send(Ev::Notice(e));
            }
        });
    }

    /// Записать правку в модуль: сейчас там `before`, нужно состояние `after`.
    fn rewrite(self: &Arc<Self>, i: usize, before: Review, after: Review) {
        let me = self.clone();
        std::thread::spawn(move || {
            let (from, to) = (before.accepted(), after.accepted());
            let r = me.host().and_then(|h| h.rewrite(|m| patch::swap(m, &from, &to)));
            let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(me.dock.panel().h()) };
            me.send(Ev::Applied(i, r.map(|_| Box::new(after))));
        });
    }

    /// Прочитать внешние обработки: сначала состав, затем замечания проверки.
    pub fn load_samples(self: &Arc<Self>, files: Vec<PathBuf>) {
        let me = self.clone();
        self.rt.spawn(async move {
            for f in files {
                let platform = crate::onec::platform(me.dock.host().and_then(win::exe));
                let r = tokio::task::spawn_blocking(move || samples::add(platform.as_deref(), &update::local().join("build"), &f)).await.unwrap_or_else(|e| Err(e.to_string()));
                let sample = r.as_ref().ok().cloned();
                me.send(Ev::Sample(r.map(Box::new)));
                let Some(s) = sample else { continue };
                let mut found = s.loops();
                if me.cfg.lock().unwrap().check && bsl::installed() {
                    for m in &s.modules {
                        for p in me.checker.check(&m.text).await.map(|x| x.1).unwrap_or_default() {
                            let at = patch::method_at(&m.text, p.line - 1).map(|x| format!(", {}", x.name)).unwrap_or_default();
                            let t = format!("{}{at}, строка {}: {}", m.title, p.line, p.text);
                            // Запрос в цикле обе проверки находят в одной строке.
                            let same = format!("{}{at}, строка {}:", m.title, p.line);
                            if !found.iter().any(|f| f.starts_with(&same)) {
                                found.push(t);
                            }
                        }
                    }
                    let me2 = me.clone();
                    me.rt.spawn(async move { me2.checker.stop_when_idle().await });
                }
                me.send(Ev::Findings(s.name, found));
            }
        });
    }

    /// Забрать текст из редактора и вернуть фокус панели.
    fn grab(self: &Arc<Self>, kind: Kind, then: impl FnOnce(Grab) -> Ev + Send + 'static) {
        let me = self.clone();
        std::thread::spawn(move || {
            let r = match me.host() {
                Err(e) => Err(e),
                Ok(h) => match kind {
                    Kind::Selection => h.selection().map(|t| t.map(|t| (t, "выделение".into()))),
                    Kind::Module => h.context().map(|c| Some((c.prefix + &c.suffix, "модуль".into())).filter(|t| !t.0.trim().is_empty())),
                    Kind::Auto => h.auto(),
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
    /// Выбранный сервер на связи.
    far_on: bool,
    /// Агенты, от Конфигураторов которых человек отказался.
    far_no: Vec<String>,
    next_id: u64,
    pub notice: Option<String>,
    /// О чём уже сказано голосом: сообщение внизу и сколько ошибок в истории.
    voiced: (Option<String>, usize),
    pub settings: settings::Window,
    focus: bool,
    /// Что создаём следующим сообщением. None: обычный разговор.
    mode: Option<Mode>,
    /// Последний созданный объект: следующее сообщение его меняет.
    made: Option<Box<Made>>,
    pub update: State,
    desk: Option<Desk>,
    near: Option<Near>,
    /// Номер просьбы страницы, на которую отвечает модель.
    waiting: Option<u64>,
    /// Страница панели. None: WebView2 нет, рисуем сами.
    page: Option<window::Page>,
    /// Что странице уже отправлено.
    shown: view::Shown,
    /// Панель свёрнута в узкую полоску.
    compact: bool,
    hosts: Vec<Win>,
    /// Что уже сделано в долгой правке модуля: при остановке показываем это.
    partial: Arc<Mutex<Option<(String, String)>>>,
    /// Правка записывается в модуль.
    applying: bool,
    /// Читаются внешние обработки.
    pub loading: usize,
    host_title: Option<String>,
    version: Option<String>,
    dragging: bool,
    /// Ширина без конфигуратора: чат и вид с кодом.
    solo: [Option<i32>; 2],
    /// Масштаб, для которого посчитано место окна.
    scale: f32,
    pub machine: Option<Arc<crate::hw::Machine>>,
    pub assessing: bool,
    /// Скачиваемая модель и куда она нужна: в чат или в дополнение.
    pub load: Option<(&'static crate::hw::Model, bool, crate::fetch::Step)>,
    load_task: Option<tokio::task::AbortHandle>,
    input_focused: bool,
    dock_thread: Option<std::thread::JoinHandle<()>>,
    /// Имя разговора в истории и папка с ними.
    chat: String,
    chats: PathBuf,
    /// Отпечаток записанного разговора.
    kept: u64,
    /// Сервер, с которым идёт разговор. Пусто: этот компьютер или Claude.
    place: String,
}

struct Action {
    icon: &'static str,
    name: &'static str,
    about: &'static str,
    prompt: &'static str,
    /// Ответ это правка кода, а не пояснение.
    edit: bool,
}

static ACTIONS: [Action; 5] = [
    Action { icon: icon::HELP, name: "Объяснить", about: "Что делает выделенный код", prompt: "Объясни, что делает этот код.", edit: false },
    Action {
        icon: icon::SEARCH,
        name: "Ошибки",
        about: "Логика, блокировки, запросы в цикле",
        prompt: "Найди ошибки и риски в этом коде: логика, блокировки, запросы в цикле, клиент-серверные вызовы. Для каждой дай исправление.",
        edit: false,
    },
    Action {
        icon: icon::REPAIR,
        name: "Улучшить",
        about: "Понятнее и быстрее, поведение то же",
        prompt: "Сделай этот код понятнее и быстрее, не меняя поведения.",
        edit: true,
    },
    Action {
        icon: icon::EDIT,
        name: "Описание",
        about: "Комментарий к процедуре по стандарту 1С",
        prompt: "Напиши к этой процедуре или функции комментарий-описание по стандарту 1С: назначение, Параметры, Возвращаемое значение. Сам код не меняй.",
        edit: true,
    },
    Action {
        icon: icon::DATABASE,
        name: "Запрос",
        about: "Соединения, индексы, виртуальные таблицы",
        prompt: "Проверь и оптимизируй запрос 1С в этом коде: соединения, индексы, виртуальные таблицы и их параметры, обращения через точку. Исправь то, что найдёшь.",
        edit: true,
    },
];

/// Кнопки под списком правок.
#[derive(Clone, Copy)]
enum Act {
    Set(usize, Verdict),
    All,
    Undo,
    Window,
}

/// Отдельные поручения модели с показом хода работы.
#[derive(Clone)]
pub struct Asker {
    sh: Arc<Shared>,
    cfg: Config,
    client: Option<anthropic::Client>,
    id: u64,
    status: Arc<Mutex<String>>,
    /// Код, который правит модель, и номер его первой строки в редакторе.
    code: Arc<Mutex<(String, usize)>>,
    /// Объект, для которого пишут этот код.
    near: Option<Near>,
}

impl Asker {
    fn progress(&self, p: Progress) {
        if let Progress::Status(s) = &p {
            *self.status.lock().unwrap() = s.clone();
        }
        self.show(p);
    }

    fn show(&self, p: Progress) {
        self.sh.send(Ev::Progress(self.id, p));
    }

    async fn ask(self, mut q: make::Query) -> Result<String, String> {
        q.system.push_str(&crate::rules::system(&crate::rules::text(&self.cfg, self.client.is_none())));
        let last = std::sync::atomic::AtomicUsize::new(0);
        let place = Mutex::new(None);
        // Локальная модель пишет долго: по счётчику знаков видно, что она работает.
        let on = |said: &str| {
            let n = said.chars().count();
            if n / 40 != last.swap(n / 40, SeqCst) {
                let code = self.code.lock().unwrap();
                if let Some((a, b)) = crate::patch::working(&code.0, said)
                    && place.lock().unwrap().replace((a, b)) != Some((a, b))
                {
                    self.show(Progress::Place(a + code.1, b + code.1));
                }
                drop(code);
                let s = self.status.lock().unwrap().clone();
                self.show(Progress::Status(format!("{s}, знаков: {n}")));
            }
        };
        match &self.client {
            Some(c) => ai::once(c.clone(), self.cfg.chat_model.clone(), q, on).await,
            None => {
                let link = self.sh.engine.talk(&self.cfg, |s| self.show(Progress::Status(s))).await?;
                local::once(link, q, on).await
            }
        }
    }

    /// Состав объекта, для которого пишут код.
    async fn about(&self, local: bool) -> String {
        let Some((title, file)) = self.near.clone() else { return String::new() };
        let (root, limit) = (project_dir(&self.cfg), if local { self.cfg.room(2000) } else { 15_000 });
        tokio::task::spawn_blocking(move || crate::around::facts(&title, &file, root.as_deref(), limit)).await.unwrap_or_default()
    }

    /// Правка кода по просьбе: новый текст и пояснение.
    async fn edit(&self, code: &str, request: &str, others: &[crate::patch::Method], add: bool) -> Result<(String, String), String> {
        let sh = &self.sh;
        let check = self.cfg.check && bsl::installed();
        if check {
            let s = sh.clone();
            sh.rt.spawn(async move { s.checker.warm().await });
        }
        let local = self.client.is_none();
        let all = code;
        // Для нового метода хватит похожих методов рядом: чем короче вопрос, тем быстрее ответ.
        let near = if add { crate::patch::nearby(all, request, if local { self.cfg.room(1000) } else { 60_000 }) } else { String::new() };
        let code = if add { near.as_str() } else { all };
        let mut background = self.about(local).await + &crate::shape::told(code);
        if let Some(root) = project_dir(&self.cfg) {
            let (q, limit) = (format!("{request}\n{code}"), if local { self.cfg.room(2500) } else { 20_000 });
            let (names, facts) = tokio::task::spawn_blocking(move || crate::project::related(&root, &q, limit)).await.unwrap_or_default();
            if !facts.is_empty() {
                background += &format!("Сведения из конфигурации, имена бери отсюда:\n{facts}\n\n");
            }
            if !names.is_empty() {
                self.progress(Progress::Tool(format!("Из выгрузки: {names}")));
            }
        }
        if self.cfg.style {
            background.push_str(&samples::library().style(&format!("{request}\n{code}"), if local { self.cfg.room(1500) } else { 12_000 }).1);
        }
        let root = project_dir(&self.cfg).and_then(|r| crate::project::resolve(&r, "").ok());
        let task = edit::Task { text: if add { "" } else { code }, add: add.then_some(code), request, background: &background, limit: if local { self.cfg.room(7500) } else { 200_000 }, others, root: root.as_deref() };
        let r = edit::run(task, check.then_some(&sh.checker), |p| self.progress(p), |q| self.clone().ask(q)).await;
        if check {
            let s = sh.clone();
            sh.rt.spawn(async move { s.checker.stop_when_idle().await });
        }
        r.map(|(new, note)| {
            let new = if !add { new } else if new.is_empty() { all.to_owned() } else { crate::patch::insert(all, &new) };
            self.settle(&new, all, note)
        })
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        look::install(&cc.egui_ctx);
        let (mut cfg, warn) = Config::load();
        if crate::hw::settle(&mut cfg) {
            let _ = cfg.save();
        }
        look::set_theme(&cc.egui_ctx, cfg.theme);
        look::set_accent(cfg.accent);
        let (backend, place) = (cfg.backend, crate::server::place(&cfg));
        let dock = Arc::new(Dock::default());
        dock.seen.store(true, SeqCst);
        dock.width.store(if cfg.view == View::Chat { cfg.panel_width } else { cfg.wide_width }, SeqCst);
        *dock.names.lock().unwrap() = (cfg.host_screen.clone(), cfg.panel_screen.clone());
        dock.set_mode(cfg.dock);
        let (tx, rx) = channel();
        let (ptx, prx) = channel();
        let sh = Arc::new(Shared::new(dock.clone(), tx, cc.egui_ctx.clone(), cfg, ptx));
        let me = sh.clone();
        let _ = crate::project::RENEWED.set(Box::new(move || me.send(Ev::Renewed)));
        let ctx = cc.egui_ctx.clone();
        let _ = sh.checker.on_state.set(Box::new(move || ctx.request_repaint()));
        // Проверочная копия с --pid автозапуск человека не трогает.
        if win::ONLY_PID.get().is_none() {
            crate::start::keep(sh.cfg.lock().unwrap().auto);
        }
        let events = sh.clone();
        let dark = cc.egui_ctx.global_style().visuals.dark_mode;
        let page = window::Page::new(cc, cc.egui_ctx.clone(), dark, move |m| events.send(Ev::Page(m)));
        let no_page = page.as_ref().err().map(|e| format!("Показан упрощённый вид без редактора: {e}. Установите Microsoft Edge WebView2 и перезапустите помощника."));
        let page = page.ok();
        if update::installed() {
            let s = sh.clone();
            sh.rt.spawn(async move {
                // Запуск не замедляем: сначала движок, потом сеть.
                tokio::time::sleep(std::time::Duration::from_secs(20)).await;
                loop {
                    if s.cfg.lock().unwrap().update {
                        s.check_update();
                    }
                    tokio::time::sleep(update::EVERY).await;
                }
            });
        }
        sh.assess();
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
        let (k, e, w) = (sh.clone(), sh.clone(), sh.clone());
        let wanted = move || { let c = w.cfg.lock().unwrap(); [c.key_complete.clone(), c.key_chat.clone()] };
        std::thread::spawn(move || popup::run(dock, prx, wanted, move |x| k.on_key(x), move |x| e.send(Ev::Notice(x))));
        let (m, d) = (sh.clone(), sh.dock.clone());
        std::thread::spawn(move || {
            let items: Vec<(&str, Pick)> = vec![
                ("Объяснить", Pick::Action(&ACTIONS[0])),
                ("Найти ошибки", Pick::Action(&ACTIONS[1])),
                ("Улучшить", Pick::Action(&ACTIONS[2])),
                ("Написать описание", Pick::Action(&ACTIONS[3])),
                ("Оптимизировать запрос", Pick::Action(&ACTIONS[4])),
                ("", Pick::None),
                ("Изменить по просьбе...", Pick::Edit),
                ("Спросить о коде...", Pick::Ask),
                ("Открыть в редакторе", Pick::Window),
                ("Дополнить у каретки", Pick::Complete),
            ];
            menu::run(d, items.iter().map(|i| i.0).collect(), || m.cfg.lock().unwrap().menu, |i| m.send(Ev::Pick(items[i].1)));
        });
        if sh.cfg.lock().unwrap().rdp {
            sh.listen_far();
            // После обновления помощника клиенту RDP нужен новый модуль.
            std::thread::spawn(|| drop(crate::far::set_client(true)));
        }
        let notice = warn.or(no_page).or_else(|| if backend == Backend::Claude { ai::client().err() } else { None });
        Self {
            sh,
            rx,
            msgs: vec![],
            place,
            history: Memory::new(backend),
            status: String::new(),
            models: engine::models(),
            input: String::new(),
            attached: vec![],
            running: None,
            answered: false,
            next_id: 0,
            notice,
            voiced: (None, 0),
            settings: Default::default(),
            focus: false,
            mode: None,
            made: None,
            update: State::Idle,
            desk: None,
            near: None,
            waiting: None,
            page,
            shown: Default::default(),
            compact: false,
            far_on: true,
            far_no: vec![],
            hosts: vec![],
            partial: Default::default(),
            applying: false,
            loading: 0,
            host_title: None,
            version: None,
            dragging: false,
            solo: [None; 2],
            scale: 0.0,
            machine: None,
            assessing: true,
            load: None,
            load_task: None,
            input_focused: false,
            dock_thread: Some(dock_thread),
            chat: history::new_id(),
            chats: history::folder(),
            kept: 0,
        }
    }

    fn attach(&mut self, kind: Kind, (text, title): (String, String)) {
        // Метод и модуль, взятые сами, заменяют прежнее вложение.
        self.attached.retain(|a| a.kind != kind && kind != Kind::Auto && a.kind != Kind::Auto);
        self.attached.push(Attachment { kind, title, text });
    }

    fn voice(&self, p: Option<crate::voice::Phrase>) {
        if let Some(p) = p.filter(|_| self.sh.cfg.lock().unwrap().voice) {
            crate::voice::say(p);
        }
    }

    /// Сказать о том, что появилось с прошлого раза.
    fn voice_new(&mut self) {
        let bad = |m: &&Msg| matches!(m, Msg::Error(_) | Msg::Check(false, _));
        let count = self.msgs.iter().filter(bad).count();
        if count > self.voiced.1 {
            let kind = match self.msgs.iter().rev().find(bad) {
                Some(Msg::Error(t)) => crate::voice::phrase(t),
                _ => Some(crate::voice::Phrase::Code),
            };
            self.voice(kind);
        }
        self.voiced.1 = count;
        if self.notice != self.voiced.0 {
            self.voice(self.notice.as_deref().and_then(crate::voice::phrase));
            self.voiced.0 = self.notice.clone();
        }
    }

    /// Ложь: ничего не произошло.
    fn events(&mut self) -> bool {
        let mut any = false;
        while let Ok(e) = self.rx.try_recv() {
            any = true;
            match e {
                Ev::Host(h) => {
                    self.host_title = h.map(|w| w.title());
                    self.version = h.and_then(win::platform_version);
                    self.compact &= !self.sh.dock.split();
                    self.lay_out();
                    if h.is_some() {
                        if let Some(p) = self.page.as_ref().filter(|p| p.ready) {
                            self.sh.load_help(p.handle.clone());
                        }
                        self.sh.warm_up();
                    }
                }
                Ev::Attach(kind, Ok(Some(t))) => {
                    self.attach(kind, t);
                    self.notice = None;
                    self.focus = true;
                }
                Ev::Far => {
                    let far = self.sh.far.lock().unwrap().clone();
                    let on = far.as_ref().is_none_or(|c| c.on());
                    if !on && self.far_on {
                        self.notice = far.map(|c| c.lost());
                    } else if on && !self.far_on {
                        self.notice = None;
                    }
                    self.far_on = on;
                }
                Ev::Renewed => self.tell_names(),
                Ev::Folder(p) => {
                    let mut c = self.sh.cfg.lock().unwrap().clone();
                    c.project_dir = p.to_string_lossy().into_owned();
                    let ctx = self.sh.ctx.clone();
                    self.apply(&ctx, c);
                }
                Ev::Ask(Ok(Some(t)), a) => {
                    self.notice = None;
                    // Действие работает со своим кодом, прежний режим ему мешает.
                    if self.running.is_none() && a.edit && self.wide() {
                        self.mode = None;
                        self.open_editor(t.1, t.0.clone(), &t.0);
                        self.desk_edit(a.prompt.to_owned(), Some(a.name), window::Code { text: t.0, from: 0, to: 0, at: 0 });
                        self.from_desk(a.prompt);
                    } else if self.running.is_none() {
                        self.mode = None;
                        self.attached.clear();
                        self.attach(Kind::Auto, t);
                        if a.edit { self.edit(a.prompt.to_owned(), Some(a.name)) } else { self.ask(a.prompt.to_owned(), Some(a.name)) }
                    }
                }
                Ev::Order(Ok(Some(t)), name, prompt, edit) if self.running.is_none() => {
                    self.notice = None;
                    self.mode = None;
                    if edit && self.wide() {
                        self.open_editor(t.1, t.0.clone(), &t.0);
                        self.desk_edit(prompt.clone(), Some(&name), window::Code { text: t.0, from: 0, to: 0, at: 0 });
                        self.from_desk(&prompt);
                    } else {
                        self.attached.clear();
                        self.attach(Kind::Auto, t);
                        if edit { self.edit(prompt, Some(&name)) } else { self.ask(prompt, Some(&name)) }
                    }
                }
                Ev::Order(Ok(Some(_)), ..) => {}
                Ev::Edit(Ok(Some(t))) => {
                    self.notice = None;
                    self.attached.clear();
                    self.attach(Kind::Auto, t);
                    self.mode = Some(Mode::Edit);
                    self.focus = true;
                }
                Ev::Pick(p) => match p {
                    Pick::Action(a) => self.sh.grab(Kind::Auto, move |r| Ev::Ask(r, a)),
                    Pick::Edit => self.sh.grab(Kind::Auto, Ev::Edit),
                    Pick::Ask => {
                        self.mode = None;
                        self.sh.grab(Kind::Auto, |r| Ev::Attach(Kind::Auto, r));
                    }
                    Pick::Complete => self.sh.start_completion(),
                    Pick::Window => self.sh.grab(Kind::Auto, Ev::Open),
                    Pick::None => {}
                },
                Ev::Edited(id, r) if self.running.as_ref().is_some_and(|r| r.0 == id) => {
                    self.running = None;
                    match r {
                        Ok(b) => {
                            let (review, note) = *b;
                            let at = if matches!(self.msgs.last(), Some(Msg::Check(..))) { self.msgs.len() - 1 } else { self.msgs.len() };
                            if !note.is_empty() {
                                self.msgs.insert(at, Msg::Bot(note));
                            }
                            if !review.hunks.is_empty() && self.wide() {
                                self.msgs.push(Msg::Tool(format!("Правок: {}. Они отмечены в редакторе справа", review.hunks.len())));
                                self.open_editor(review.title.clone(), review.original.clone(), &review.offered());
                            } else if !review.hunks.is_empty() {
                                self.msgs.insert(at + !matches!(self.msgs.get(at), None | Some(Msg::Check(..))) as usize, Msg::Review(Box::new(review)));
                            }
                        }
                        Err(e) => self.msgs.push(Msg::Error(e)),
                    }
                }
                Ev::Applied(i, r) => {
                    self.applying = false;
                    match r {
                        Ok(new) => {
                            if let Some(Msg::Review(old)) = self.msgs.get_mut(i).filter(|m| matches!(m, Msg::Review(o) if o.original == new.original)) {
                                *old = new;
                            }
                        }
                        Err(e) => self.notice = Some(e),
                    }
                }
                Ev::Sample(r) => {
                    self.loading = self.loading.saturating_sub(1);
                    match r {
                        Ok(s) => {
                            self.msgs.push(Msg::Sample(s.clone(), None));
                            if self.running.is_none() {
                                self.mode = Some(Mode::Sample(s));
                                self.focus = true;
                            }
                        }
                        Err(e) => self.notice = Some(e),
                    }
                }
                Ev::Findings(name, list) => {
                    for m in &mut self.msgs {
                        if let Msg::Sample(s, f @ None) = m
                            && s.name == name
                        {
                            *f = Some(list.clone());
                        }
                    }
                }
                Ev::Open(Ok(Some((text, title)))) => {
                    self.notice = None;
                    self.open_editor(title, text.clone(), &text);
                }
                Ev::Page(m) => self.page_event(m),
                Ev::Desk(id, r) if self.running.as_ref().is_some_and(|r| r.0 == id) => {
                    self.running = None;
                    self.desk_done(r);
                }
                Ev::Query(id, r) if self.running.as_ref().is_some_and(|r| r.0 == id) => {
                    self.running = None;
                    self.query_done(r);
                }
                Ev::DeskSaved(r) => {
                    self.applying = false;
                    self.tell(serde_json::json!({"type": "saved", "text": r.as_ref().ok(), "error": r.as_ref().err()}));
                    if let (Ok(t), Some(d)) = (r, &mut self.desk) {
                        d.base = t;
                    }
                }
                Ev::Resized(w) => {
                    self.sh.dock.width.store(w, SeqCst);
                    self.keep_width();
                }
                Ev::Attach(_, Ok(None)) | Ev::Ask(Ok(None), _) | Ev::Order(Ok(None), ..) | Ev::Edit(Ok(None)) | Ev::Open(Ok(None)) => {
                    self.notice = Some("Текст не получен. Откройте модуль и выделите в нём код".into());
                }
                Ev::Attach(_, Err(e)) | Ev::Ask(Err(e), _) | Ev::Order(Err(e), ..) | Ev::Edit(Err(e)) | Ev::Open(Err(e)) | Ev::Notice(e) => self.notice = Some(e),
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
                    Progress::Place(from, to) => self.tell(serde_json::json!({"type": "place", "from": from, "to": to})),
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
                Ev::Made(id, r) if self.running.as_ref().is_some_and(|r| r.0 == id) => {
                    self.running = None;
                    match r {
                        Ok(m) => {
                            self.made = Some(m.clone());
                            // Итог проверки пришёл раньше карточки, а читать его удобнее под ней.
                            let at = if matches!(self.msgs.last(), Some(Msg::Check(..))) { self.msgs.len() - 1 } else { self.msgs.len() };
                            self.msgs.insert(at, Msg::Made(m));
                        }
                        Err(e) => self.msgs.push(Msg::Error(e)),
                    }
                }
                // Готовое обновление не заслоняем неудачной повторной проверкой.
                Ev::Update(s) => {
                    if !(matches!(self.update, State::Ready(_)) && matches!(s, State::Checking | State::Failed(_))) {
                        self.update = s;
                    }
                }
                Ev::Progress(..) | Ev::Done(..) | Ev::Answered(..) | Ev::Made(..) | Ev::Edited(..) | Ev::Desk(..) | Ev::Query(..) => {}
                Ev::FocusInput => self.focus = true,
                Ev::Machine(m) => {
                    self.machine = Some(Arc::new(m));
                    self.assessing = false;
                }
                Ev::Load(step) => {
                    let Some(l) = &mut self.load else { continue };
                    l.2 = step;
                    if l.2 == crate::fetch::Step::Done {
                        let (m, chat, _) = self.load.take().unwrap();
                        self.use_model(m.file, chat);
                        self.sh.assess();
                    } else if let crate::fetch::Step::Failed(e) = &l.2 {
                        self.notice = Some(format!("{}: {e}", l.0.name));
                    }
                }
            }
        }
        any
    }

    fn ask(&mut self, text: String, title: Option<&str>) {
        let text = text.trim().to_owned();
        if text.is_empty() || self.running.is_some() {
            return;
        }
        let cfg = self.sh.cfg.lock().unwrap().clone();
        let client = match cfg.backend {
            Backend::Local | Backend::Server => None,
            Backend::Claude => match ai::client() {
                Ok(c) => Some(c),
                Err(e) => {
                    self.notice = Some(e);
                    return;
                }
            },
        };
        if let Some(why) = self.withheld(&self.attached.iter().map(|a| a.title.as_str()).collect::<Vec<_>>()) {
            self.notice = Some(why);
            return;
        }
        crate::sent::doing(title.unwrap_or(&text));
        let mut question = String::new();
        let mut names = vec![];
        let rules = crate::rules::text(&cfg, client.is_none());
        let again = history::Again {
            at: Some(self.history.len()),
            prompt: text.clone(),
            codes: self.attached.iter().map(|a| (a.title.clone(), a.text.clone())).collect(),
            sample: if let Some(Mode::Sample(s)) = &self.mode { Some(s.name.clone()) } else { None },
            ..Default::default()
        };
        for a in self.attached.drain(..) {
            let tag = if a.title == "выделение" { "выделенный_код" } else { "модуль" };
            // Большой модуль в память локальной модели не помещается: берём то, что относится к вопросу.
            let code = if client.is_none() { patch::focus(&a.text, &text, cfg.room(9000)) } else { a.text.clone() };
            question.push_str(&format!("<{tag}>\n{code}\n</{tag}>\n\n"));
            names.push(format!("{}, строк: {}", a.title, a.text.lines().count()));
        }
        let mut extra = String::new();
        if let Some(Mode::Sample(s)) = &self.mode {
            let found = self.msgs.iter().rev().find_map(|m| if let Msg::Sample(x, Some(f)) = m && x.name == s.name { Some(f.join("\n")) } else { None }).unwrap_or_default();
            let limit = if client.is_none() { cfg.room(6500) } else { 120_000 };
            extra = format!("Вопрос о внешнем файле, который загрузил разработчик:\n<файл>\n{}\n</файл>\n{}", s.context(&text, limit), if found.is_empty() { String::new() } else { format!("Замечания автоматической проверки:\n{}\n", found.chars().take(1500).collect::<String>()) });
            names.push(s.name.clone());
        } else if cfg.style {
            let limit = if client.is_none() { cfg.room(2000) } else { 12_000 };
            extra = samples::library().style(&question, limit).1;
        }
        // Вопрос о коде из редактора: модель должна знать реквизиты его объекта.
        let own = self.desk.as_ref().is_some_and(|d| names.iter().any(|n| n.starts_with(&format!("{}, строк", d.title))));
        let near = self.near.clone().filter(|_| own && !matches!(self.mode, Some(Mode::Sample(_))));
        let room = if client.is_none() { cfg.room(2000) } else { 15_000 };
        question.push_str(&text);
        self.msgs.push(Msg::User { text: title.map_or(text, str::to_owned), attached: names.join("; "), again: Some(Box::new(again)) });
        let project = project_dir(&cfg);
        self.status = "Думаю".into();
        self.answered = false;
        self.next_id += 1;
        let id = self.next_id;
        let (sh, p) = (self.sh.clone(), self.sh.clone());
        let (history, version) = (self.history.clone(), self.version.clone());
        let task = self.sh.rt.spawn(async move {
            if let Some((title, file)) = near {
                let root = project.clone();
                extra += &tokio::task::spawn_blocking(move || crate::around::facts(&title, &file, root.as_deref(), room)).await.unwrap_or_default();
            }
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
                    let question = if extra.is_empty() { question } else { format!("{extra}\n{question}") };
                    let question = crate::rules::before(&rules, history::rules_seen(&h).as_deref()) + &question;
                    ai::chat(c, cfg.chat_model.clone(), version, project, h, question, progress).await.map(Memory::Claude)
                }
                (None, h) => {
                    let h = if let Memory::Local(h) = h { h } else { vec![] };
                    match sh.engine.talk(&cfg, |s| progress(Progress::Status(s))).await {
                        Ok(link) => local::chat(link, version, &rules, project.as_deref(), h, question, extra, progress).await.map(Memory::Local),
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
                                let link = sh.engine.talk(&cfg, |_| ()).await?;
                                local::chat(link, version, "", None, vec![], q, String::new(), keep).await?;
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

    /// Создать обработку или отчёт либо изменить последний созданный.
    fn create(&mut self, kind: spec::Kind, text: String) {
        let text = text.trim().to_owned();
        if text.is_empty() || self.running.is_some() {
            return;
        }
        let cfg = self.sh.cfg.lock().unwrap().clone();
        let client = match cfg.backend {
            Backend::Local | Backend::Server => None,
            Backend::Claude => match ai::client() {
                Ok(c) => Some(c),
                Err(e) => {
                    self.notice = Some(e);
                    return;
                }
            },
        };
        if let Some(why) = self.withheld(&self.attached.iter().map(|a| a.title.as_str()).collect::<Vec<_>>()) {
            self.notice = Some(why);
            return;
        }
        crate::sent::doing(&text);
        let (mut request, mut names) = (text.clone(), vec![]);
        let again = history::Again {
            at: Some(self.history.len()),
            how: if kind == spec::Kind::Report { history::How::Report } else { history::How::Processing },
            prompt: text.clone(),
            codes: self.attached.iter().map(|a| (a.title.clone(), a.text.clone())).collect(),
            prev: self.made.as_ref().is_some_and(|m| m.spec.kind == kind),
            ..Default::default()
        };
        for a in self.attached.drain(..) {
            request.push_str(&format!("\n\nПриложенный код для образца:\n{}", a.text));
            names.push(format!("код, строк: {}", a.text.lines().count()));
        }
        self.msgs.push(Msg::User { text, attached: names.join("; "), again: Some(Box::new(again)) });
        self.status = "Думаю".into();
        self.answered = false;
        self.next_id += 1;
        let id = self.next_id;
        let sh = self.sh.clone();
        let job = make::Job {
            kind,
            request,
            prev: self.made.as_deref().filter(|m| m.spec.kind == kind).cloned(),
            project: project_dir(&cfg),
            platform: crate::onec::platform(sh.dock.host().and_then(win::exe)),
            work: update::local().join("build"),
            out: win::documents().join(TITLE),
            style: cfg.style,
        };
        let task = self.sh.rt.spawn(async move {
            let check = cfg.check && bsl::installed();
            if check {
                let s = sh.clone();
                sh.rt.spawn(async move { s.checker.warm().await });
            }
            let asker = Asker { sh: sh.clone(), cfg: cfg.clone(), client, id, status: Default::default(), code: Default::default(), near: None };
            let progress = |p: Progress| asker.progress(p);
            let ask = |q: make::Query| asker.clone().ask(q);
            let r = make::run(job, check.then_some(&sh.checker), progress, ask).await;
            if check {
                let s = sh.clone();
                sh.rt.spawn(async move { s.checker.stop_when_idle().await });
            }
            sh.send(Ev::Made(id, r.map(Box::new)));
        });
        self.running = Some((id, task.abort_handle()));
    }

    /// Изменить приложенный код: ответ показываем как список правок «до/после».
    fn edit(&mut self, text: String, title: Option<&str>) {
        let text = text.trim().to_owned();
        if text.is_empty() || self.running.is_some() {
            return;
        }
        let Some(code) = self.attached.pop() else {
            // Код ещё не взят: берём его сейчас, просьба остаётся в поле ввода.
            self.notice = Some("Выберите в модуле метод или фрагмент и нажмите «Изменить»".into());
            return;
        };
        self.attached.clear();
        let cfg = self.sh.cfg.lock().unwrap().clone();
        let client = match cfg.backend {
            Backend::Local | Backend::Server => None,
            Backend::Claude => match ai::client() {
                Ok(c) => Some(c),
                Err(e) => {
                    self.notice = Some(e);
                    self.attached.push(code);
                    return;
                }
            },
        };
        if let Some(why) = self.withheld(&[&code.title]) {
            self.notice = Some(why);
            self.attached.push(code);
            return;
        }
        crate::sent::doing(title.unwrap_or(&text));
        let again = history::Again { at: Some(self.history.len()), how: history::How::Edit, prompt: text.clone(), codes: vec![(code.title.clone(), code.text.clone())], ..Default::default() };
        self.msgs.push(Msg::User { text: title.map_or(text.clone(), str::to_owned), attached: format!("{}, строк: {}", code.title, code.text.lines().count()), again: Some(Box::new(again)) });
        self.status = "Думаю".into();
        self.answered = false;
        self.next_id += 1;
        let id = self.next_id;
        let near = self.near.clone().filter(|_| self.desk.as_ref().is_some_and(|d| d.title == code.title));
        let sh = self.sh.clone();
        let task = self.sh.rt.spawn(async move {
            let asker = Asker { sh: sh.clone(), cfg: cfg.clone(), client, id, status: Default::default(), code: Default::default(), near };
            let r = asker.edit(&code.text, &text, &[], false).await;
            let mark = cfg.mark.then(|| (cfg.mark_template.clone(), Stamp::now()));
            sh.send(Ev::Edited(id, r.map(|(new, note)| Box::new((Review::new(code.title, code.text, &new, mark), note)))));
        });
        self.running = Some((id, task.abort_handle()));
    }

    /// Выполнить кнопку под правкой.
    fn review(&mut self, i: usize, act: Act) {
        let Some(Msg::Review(r)) = self.msgs.get_mut(i) else { return };
        let before = (**r).clone();
        if matches!(act, Act::Window) {
            return self.open_editor(before.title.clone(), before.accepted(), &before.offered());
        }
        let mut after = before.clone();
        match act {
            Act::Set(h, v) => after.hunks[h].verdict = v,
            Act::All => after.set_all(Verdict::Wait, Verdict::Yes),
            Act::Undo => {
                after.set_all(Verdict::Yes, Verdict::No);
                after.set_all(Verdict::Wait, Verdict::No);
            }
            Act::Window => {}
        }
        if before.accepted() == after.accepted() {
            **r = after;
        } else {
            self.applying = true;
            self.sh.rewrite(i, before, after);
        }
    }

    /// Выбрать внешние обработки и отчёты для разбора.
    pub fn pick_samples(&mut self) {
        let files = rfd::FileDialog::new().set_title("Внешние обработки и отчёты").add_filter("Обработки, отчёты, модули", &["epf", "erf", "bsl"]).pick_files().unwrap_or_default();
        if !files.is_empty() {
            self.loading += files.len();
            self.sh.load_samples(files);
        }
    }

    /// Начать новую обработку или отчёт.
    fn start_making(&mut self, kind: spec::Kind) {
        self.mode = Some(Mode::Make(kind));
        self.made = None;
        self.focus = true;
    }

    /// Поставить скачанное обновление. Панель закроет себя сама и вернётся новой.
    pub fn install_update(&mut self, ctx: &egui::Context) {
        let State::Ready(s) = &self.update else { return };
        match s.install(true) {
            Ok(()) => {
                self.update = State::Idle;
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
            Err(e) => {
                self.notice = Some(e);
                self.update = State::Idle;
            }
        }
    }

    /// Взять модель в работу.
    pub fn use_model(&mut self, file: &str, chat: bool) {
        self.models = engine::models();
        let mut c = self.sh.cfg.lock().unwrap().clone();
        *(if chat { &mut c.local_chat } else { &mut c.local_completion }) = file.to_owned();
        let ctx = self.sh.ctx.clone();
        self.apply(&ctx, c);
        if !chat {
            self.sh.warm_up();
        }
    }

    pub fn download(&mut self, m: &'static crate::hw::Model, chat: bool) {
        if self.models.iter().any(|x| x == m.file) {
            return self.use_model(m.file, chat);
        }
        if matches!(&self.load, Some((.., s)) if !matches!(s, crate::fetch::Step::Failed(_))) {
            return;
        }
        self.notice = None;
        self.load = Some((m, chat, crate::fetch::Step::Loading(0, m.size)));
        let sh = self.sh.clone();
        self.load_task = Some(self.sh.rt.spawn(async move {
            let last = crate::fetch::run(m, |s| sh.send(Ev::Load(s))).await;
            sh.send(Ev::Load(last));
        }).abort_handle());
    }

    /// Остановить загрузку. Скачанная часть остаётся, потом загрузка продолжится.
    pub fn stop_download(&mut self) {
        if let Some(t) = self.load_task.take() {
            t.abort();
        }
        self.load = None;
    }

    /// Конфигуратор на сервере, о котором ещё не спрашивали.
    fn far_offer(&self) -> Option<(String, String, crate::far::Window)> {
        if self.sh.far.lock().unwrap().is_some() {
            return None;
        }
        crate::far::all().into_iter().find(|x| !self.far_no.contains(&x.0))
    }

    /// Что предложить человеку: номер, текст, кнопка.
    fn offer(&self) -> Option<(&'static str, String, &'static str)> {
        if let Some((_, pc, w)) = self.far_offer() {
            return Some(("far", format!("На сервере {pc} открыт Конфигуратор «{}». Работать с ним отсюда?", win::base_title(&w.title).unwrap_or(&w.title)), "Выбрать"));
        }
        let c = self.sh.cfg.lock().unwrap();
        if let Some(m) = self.machine.as_ref().filter(|_| c.backend == Backend::Local && self.load.is_none() && !self.assessing) {
            let best = m.best().0;
            let rank = |f: &str| crate::hw::MODELS.iter().position(|x| x.file == f);
            let missing = !self.models.iter().any(|x| *x == c.local_chat);
            let weak = rank(&c.local_chat).is_some_and(|r| r < rank(best.file).unwrap_or(0));
            let heavy = crate::hw::model(&c.local_chat).is_some_and(|x| m.fit(x) == crate::hw::Fit::No);
            if c.local_chat != best.file && c.skipped != best.file && (missing || weak || heavy) {
                let have = self.models.iter().any(|x| x == best.file);
                let size = if have { String::new() } else { format!(", {}", crate::hw::size(best.size)) };
                let why = if missing { "Модели для чата нет. Для этого компьютера подойдёт" } else if heavy { "Выбранной модели не хватит памяти. Подойдёт" } else { "Этот компьютер справится с моделью сильнее:" };
                return Some(("model", format!("{why} {}{size}", best.name), if have { "Выбрать" } else { "Скачать" }));
            }
        }
        let own = win::ONLY_PID.get().is_none();
        if own && !c.screens_asked && c.dock != DockMode::Screens && self.host_title.is_some() && self.sh.dock.count.load(SeqCst) > 1 {
            return Some(("screens", "Подключено несколько экранов. Развернуть конфигуратор на одном, а помощника на другом?".into(), "Разнести"));
        }
        (!c.auto_asked && win::ONLY_PID.get().is_none() && !crate::start::registered()).then(|| ("auto", "Открывать помощника вместе с конфигуратором 1С?".into(), "Включить"))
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
        let (backend, place) = (c.backend, crate::server::place(&c));
        let switched = backend != self.sh.cfg.lock().unwrap().backend || place != self.place;
        look::set_theme(ctx, c.theme);
        look::set_accent(c.accent);
        if let Err(e) = c.save() {
            self.notice = Some(format!("Настройки не сохранены: {e}"));
        }
        *self.sh.cfg.lock().unwrap() = c;
        self.lay_out();
        if switched {
            (self.place, self.history) = (place, Memory::new(backend));
            self.forget_memory();
            self.notice = if backend == Backend::Claude { ai::client().err() } else { None };
            if !self.msgs.is_empty() {
                self.msgs.push(Msg::Tool("Модель сменилась, прежний разговор она не видит".into()));
            }
            let sh = self.sh.clone();
            self.sh.rt.spawn(async move {
                sh.engine.stop().await;
                sh.warm_up();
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
                    self.clear();
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new(TITLE).font(FontId::new(14.5, look::bold())));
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
        if let State::Ready(s) = &self.update {
            let version = s.version.clone();
            look::card(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(look::glyph(icon::UPDATE, 14.0, p.muted));
                    ui.label(format!("Готова версия {version}")).on_hover_text("Поставится сама, когда вы закроете панель");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if look::primary(ui, icon::UPDATE, "Обновить", idle).clicked() {
                            let ctx = ui.ctx().clone();
                            self.install_update(&ctx);
                        }
                    });
                });
            });
        }
        if self.loading > 0 {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(p.muted));
                ui.label(small("1С раскладывает обработку на модули", &p));
            });
        }
        if !self.msgs.is_empty() && self.mode.is_none() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for (k, ic, name, tip) in [(spec::Kind::Processing, icon::FORM, "Обработка", "Создать обработку с формой"), (spec::Kind::Report, icon::REPORT, "Отчёт", "Создать отчёт на СКД")] {
                    if look::pill(ui, ic, name, idle).on_hover_text(tip).clicked() {
                        self.start_making(k);
                    }
                }
                if look::pill(ui, icon::SEARCH, "Разбор", idle && self.loading == 0).on_hover_text("Загрузить внешнюю обработку или отчёт и разобрать код").clicked() {
                    self.pick_samples();
                }
                if look::pill(ui, icon::EDIT, "Изменить", idle).on_hover_text("Изменить выделенный код или метод под кареткой по вашей просьбе").clicked() {
                    self.sh.grab(Kind::Auto, Ev::Edit);
                }
                for a in &ACTIONS {
                    if look::pill(ui, a.icon, a.name, idle).on_hover_text(a.about).clicked() {
                        self.sh.grab(Kind::Auto, move |r| Ev::Ask(r, a));
                    }
                }
            });
        }
        let stroke = if self.input_focused { Stroke::new(1.5, p.accent) } else { Stroke::new(1.0, p.line) };
        let mut send = false;
        look::card(&p).stroke(stroke).corner_radius(CornerRadius::same(12)).show(ui, |ui| {
            self.mode_chip(ui);
            self.attachments(ui);
            // consume_key не различает Enter и Shift+Enter, проверяем Shift сами.
            send = self.input_focused && ui.input_mut(|i| !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            let edit = egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.input)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .frame(Frame::NONE)
                        .hint_text(match (&self.mode, &self.made) {
                            (None | Some(Mode::Ask), _) => "Спросите о коде или опишите, что написать",
                            (Some(Mode::Sample(_)), _) => "Спросите об этой обработке",
                            (Some(Mode::Edit), _) | (_, Some(_)) => "Что изменить?",
                            (Some(Mode::Make(spec::Kind::Processing)), _) => "Что делает обработка, какие поля и кнопки на форме",
                            (Some(Mode::Make(spec::Kind::Report)), _) => "Какие данные, из каких регистров или документов, группировки и отборы",
                        }),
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
                            self.stopped();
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
            match self.mode {
                Some(Mode::Make(k)) => self.create(k, text),
                Some(Mode::Edit) => self.edit(text, None),
                Some(Mode::Sample(_) | Mode::Ask) | None => self.ask(text, None),
            }
            if self.running.is_some() {
                self.input.clear();
            }
        }
    }

    /// Что будет создано или изменено следующим сообщением.
    fn mode_chip(&mut self, ui: &mut egui::Ui) {
        let Some(mode) = &self.mode else { return };
        let p = look::pal(ui);
        let (ic, name) = match (mode, &self.made) {
            (Mode::Edit, _) => (icon::EDIT, "Изменить код".to_owned()),
            (Mode::Ask, _) => (icon::HELP, "Только вопрос".to_owned()),
            (Mode::Sample(s), _) => (icon::SEARCH, format!("Разбор: {}", s.name)),
            (Mode::Make(k), Some(m)) => (if *k == spec::Kind::Report { icon::REPORT } else { icon::FORM }, format!("Правка: {}", m.spec.title)),
            (Mode::Make(spec::Kind::Report), None) => (icon::REPORT, "Новый отчёт на СКД".into()),
            (Mode::Make(spec::Kind::Processing), None) => (icon::FORM, "Новая обработка".into()),
        };
        let idle = self.running.is_none();
        Frame::new().fill(p.raised).corner_radius(CornerRadius::same(7)).inner_margin(Margin { left: 8, right: 2, top: 0, bottom: 0 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(look::glyph(ic, 12.5, p.muted));
                let w = ui.available_width() - 34.0;
                ui.scope(|ui| {
                    ui.set_max_width(w);
                    ui.add(egui::Label::new(RichText::new(name).size(12.5)).truncate());
                });
                if look::icon_button(ui, icon::CLOSE, "Вернуться к вопросам о коде", idle).clicked() {
                    self.mode = None;
                    self.made = None;
                }
            });
        });
    }

    fn attachments(&mut self, ui: &mut egui::Ui) {
        if self.attached.is_empty() {
            return;
        }
        let p = look::pal(ui);
        let mut drop = None;
        ui.horizontal_wrapped(|ui| {
            for (i, a) in self.attached.iter().enumerate() {
                let ic = if a.title == "модуль" { icon::DOCUMENT } else { icon::CODE };
                let mut name = a.title.clone();
                if let Some(c) = name.get(..2) {
                    name = c.to_uppercase() + &name[2..];
                }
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
        let name = look::model_name(cfg.model());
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
        ui.label(RichText::new("Создать").font(FontId::new(20.0, look::bold())));
        ui.add_space(4.0);
        for (k, ic, name, about) in [
            (spec::Kind::Processing, icon::FORM, "Обработку", "Форма, реквизиты, таблицы, кнопки и модули"),
            (spec::Kind::Report, icon::REPORT, "Отчёт", "Запрос, схема компоновки, группировки и отборы"),
        ] {
            if look::row_button(ui, ic, name, about, self.mode == Some(Mode::Make(k)), true).clicked() {
                self.start_making(k);
            }
        }
        if look::row_button(ui, icon::SEARCH, "Разобрать готовую", "Код внешней обработки или отчёта, .epf и .erf", false, self.loading == 0).clicked() {
            self.pick_samples();
        }
        ui.add_space(14.0);
        ui.label(RichText::new("Что сделать с кодом?").font(FontId::new(20.0, look::bold())));
        ui.label(RichText::new("Поставьте каретку в метод или выделите фрагмент и выберите действие. То же меню в конфигураторе: Ctrl и правая кнопка мыши.").color(p.muted));
        ui.add_space(8.0);
        if look::row_button(ui, icon::EDIT, "Изменить", "По вашей просьбе, со списком правок", false, true).clicked() {
            self.sh.grab(Kind::Auto, Ev::Edit);
        }
        for a in &ACTIONS {
            if look::row_button(ui, a.icon, a.name, a.about, false, true).clicked() {
                self.sh.grab(Kind::Auto, move |r| Ev::Ask(r, a));
            }
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            let keys = self.sh.keys.lock().unwrap().clone();
            let or = |i: usize, k: &str| if keys[i].is_empty() { k.to_owned() } else { keys[i].replace('+', " + ") };
            for (k, t) in [(or(0, "Alt + \\"), "дополнить код"), (or(1, "Alt + Q"), "перейти сюда")] {
                Frame::new().fill(p.raised).corner_radius(5.0).inner_margin(Margin::symmetric(6, 2)).show(ui, |ui| ui.label(RichText::new(k).monospace().size(12.0)));
                ui.label(small(t, &p));
                ui.add_space(8.0);
            }
        });
        let note = match self.sh.cfg.lock().unwrap().backend {
            Backend::Local => "Модель работает на этом компьютере, код никуда не отправляется. Проверяйте её ответы.",
            Backend::Server => "Приложенный код отправляется на сервер модели из настроек. Проверяйте её ответы.",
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
        let mut act = None;
        let mut study = None;
        for (i, m) in self.msgs.iter().enumerate() {
            ui.push_id(i, |ui| match m {
                Msg::User { text, attached, .. } => {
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
                Msg::Made(m) => self.made_card(ui, m),
                Msg::Review(r) => {
                    if let Some(a) = self.review_card(ui, r) {
                        act = Some((i, a));
                    }
                }
                Msg::Sample(s, found) => {
                    if self.sample_card(ui, s, found.as_deref()) {
                        study = Some(s.clone());
                    }
                }
                Msg::Bot(t) => {
                    for (j, part) in markup::split(t).into_iter().enumerate() {
                        ui.push_id(j, |ui| self.part(ui, part));
                    }
                }
            });
        }
        if let Some((i, a)) = act {
            self.review(i, a);
        }
        if let Some(s) = study {
            self.mode = Some(Mode::Sample(s));
            self.ask(STUDY.into(), Some("Разобрать"));
        }
        if self.running.is_some() {
            ui.horizontal_top(|ui| {
                ui.add(egui::Spinner::new().size(15.0).color(p.muted));
                ui.add(egui::Label::new(RichText::new(&self.status).size(13.0).color(p.muted)).wrap());
            });
        }
    }

    /// Правки «до/после» с кнопками. Возвращает нажатую.
    fn review_card(&self, ui: &mut egui::Ui, r: &Review) -> Option<Act> {
        let p = look::pal(ui);
        let mut act = None;
        let free = !self.applying && self.running.is_none();
        let (wait, yes) = (r.count(Verdict::Wait), r.count(Verdict::Yes));
        look::card(&p).corner_radius(CornerRadius::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(look::glyph(icon::EDIT, 14.0, p.muted));
                ui.label(RichText::new(format!("Правки: {}", r.hunks.len())).font(FontId::new(14.0, look::bold())));
                ui.label(small(&r.title, &p));
            });
            ui.horizontal_wrapped(|ui| {
                if wait > 0 && look::primary(ui, icon::CHECK, if wait == r.hunks.len() { "Принять всё" } else { "Принять остальные" }, free).on_hover_text("Записать в модуль. Отмена: Ctrl+Z").clicked() {
                    act = Some(Act::All);
                }
                if yes > 0 && look::pill(ui, icon::UNDO, "Вернуть исходный", free).clicked() {
                    act = Some(Act::Undo);
                } else if yes == 0 && wait > 0 && look::pill(ui, icon::CLOSE, "Отклонить всё", free).clicked() {
                    act = Some(Act::Undo);
                }
                if look::pill(ui, icon::WINDOW, "В редакторе", free).on_hover_text("Открыть код и правки в большом окне").clicked() {
                    act = Some(Act::Window);
                }
            });
        });
        for (i, h) in r.hunks.iter().enumerate() {
            let on = h.verdict != Verdict::No;
            Frame::new().fill(p.code_bg).stroke(Stroke::new(1.0, p.line)).corner_radius(CornerRadius::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                Frame::new().inner_margin(Margin { left: 12, right: 6, top: 5, bottom: 5 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(small(format!("строка {}", h.at + 1), &p));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            match h.verdict {
                                Verdict::Wait => {
                                    if look::pill(ui, icon::CHECK, "Принять", free).clicked() {
                                        act = Some(Act::Set(i, Verdict::Yes));
                                    }
                                    if look::pill(ui, icon::CLOSE, "Отклонить", free).clicked() {
                                        act = Some(Act::Set(i, Verdict::No));
                                    }
                                }
                                Verdict::Yes => {
                                    if look::pill(ui, icon::UNDO, "Отменить", free).clicked() {
                                        act = Some(Act::Set(i, Verdict::No));
                                    }
                                    ui.label(RichText::new("Принято").size(12.5).color(p.ok));
                                }
                                Verdict::No => {
                                    if look::pill(ui, icon::UNDO, "Вернуть", free).clicked() {
                                        act = Some(Act::Set(i, Verdict::Wait));
                                    }
                                    ui.label(small("Отклонено", &p));
                                }
                            }
                        });
                    });
                });
                egui::ScrollArea::horizontal().id_salt(i).show(ui, |ui| {
                    let mut wide = ui.available_width();
                    let rows: Vec<(bool, Arc<egui::Galley>)> = h
                        .old
                        .iter()
                        .map(|l| (false, l))
                        .chain(h.new.iter().map(|l| (true, l)))
                        .map(|(new, l)| (new, ui.painter().layout_job(markup::highlight(&format!("{} {l}", if new { '+' } else { '\u{2212}' }), 13.0, &p))))
                        .collect();
                    wide = rows.iter().map(|r| r.1.size().x + 24.0).fold(wide, f32::max);
                    for (new, g) in rows {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(wide, g.size().y + 2.0), egui::Sense::hover());
                        let tint = if new { p.added } else { p.removed };
                        ui.painter().rect_filled(rect, 0.0, if on { tint } else { tint.gamma_multiply(0.35) });
                        ui.painter().galley(rect.min + egui::vec2(12.0, 1.0), g, p.ink);
                    }
                    ui.add_space(8.0);
                });
            });
        }
        act
    }

    /// Загруженная обработка: состав и замечания. Возвращает true, если просят разобрать.
    fn sample_card(&self, ui: &mut egui::Ui, s: &Sample, found: Option<&[String]>) -> bool {
        let p = look::pal(ui);
        let mut go = false;
        look::card(&p).corner_radius(CornerRadius::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(look::glyph(if s.report { icon::REPORT } else { icon::FORM }, 17.0, p.muted));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.add(egui::Label::new(RichText::new(&s.name).font(FontId::new(15.0, look::bold()))).wrap());
                    let lines: usize = s.modules.iter().map(|m| m.text.lines().count()).sum();
                    ui.label(small(format!("{}, модулей: {}, методов: {}, строк: {lines}", if s.report { "Внешний отчёт" } else { "Внешняя обработка" }, s.modules.len(), s.methods()), &p));
                });
            });
            if !s.about.is_empty() {
                ui.add(egui::Label::new(RichText::new(&s.about).size(13.0)).wrap());
            }
            for c in &s.closed {
                ui.add(egui::Label::new(RichText::new(c).size(13.0).color(p.error)).wrap());
            }
            match found {
                None => drop(ui.label(small("Проверяю код", &p))),
                Some([]) => drop(ui.label(RichText::new("Проверка не нашла ошибок").size(13.0).color(p.ok))),
                Some(f) => {
                    egui::CollapsingHeader::new(RichText::new(format!("Замечания проверки: {}", f.len())).size(13.0)).id_salt("found").default_open(f.len() < 6).show(ui, |ui| {
                        for t in f.iter().take(40) {
                            ui.add(egui::Label::new(RichText::new(t).size(13.0)).wrap());
                        }
                    });
                }
            }
            ui.horizontal(|ui| go = look::primary(ui, icon::SEARCH, "Разобрать", self.running.is_none()).clicked());
        });
        for (i, m) in s.modules.iter().enumerate() {
            egui::CollapsingHeader::new(RichText::new(&m.title).size(13.0)).id_salt(i).show(ui, |ui| {
                // Очень длинный модуль целиком в панели только тормозит.
                let code = m.text.lines().take(1500).collect::<Vec<_>>().join("\n");
                self.part(ui, Part::Code { lang: "bsl".into(), code })
            });
        }
        go
    }

    /// Созданный объект: состав, файл и тексты модулей.
    fn made_card(&self, ui: &mut egui::Ui, m: &Made) {
        let p = look::pal(ui);
        let report = m.spec.kind == spec::Kind::Report;
        look::card(&p).corner_radius(CornerRadius::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(look::glyph(if report { icon::REPORT } else { icon::FORM }, 17.0, p.muted));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.add(egui::Label::new(RichText::new(&m.spec.title).font(FontId::new(15.0, look::bold()))).wrap());
                    let file = m.path.as_ref().and_then(|p| p.file_name()).map_or("Файл не собран".into(), |f| f.to_string_lossy().into_owned());
                    ui.label(small(file, &p));
                });
            });
            for (name, text) in make::summary(&m.spec) {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(egui::vec2(84.0, 16.0), egui::Layout::left_to_right(egui::Align::Min), |ui| {
                        ui.set_min_width(84.0);
                        ui.label(RichText::new(name).size(13.0).color(p.muted));
                    });
                    ui.add(egui::Label::new(RichText::new(text).size(13.0)).wrap());
                });
            }
            if let Some(path) = &m.path {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    if look::primary(ui, icon::OPEN, "Открыть в конфигураторе", self.host_title.is_some()).clicked() {
                        self.sh.open_file(path.clone());
                    }
                    if look::quiet_button(ui, icon::FOLDER, "Показать файл").clicked() {
                        win::reveal(path);
                    }
                });
            }
        });
        for (name, code) in make::sources(m) {
            egui::CollapsingHeader::new(RichText::new(name).size(13.0)).id_salt(name).show(ui, |ui| self.part(ui, Part::Code { lang: "bsl".into(), code }));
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
            Msg::User { text: "Ошибки".into(), attached: "выделение, строк: 7".into(), again: None },
            Msg::Tool("Проверка кода: запрос выполняется в цикле".into()),
            Msg::Bot("**Ошибка:** запрос выполняется внутри цикла, `Выборка.Цена` читается без проверки.\n\n```bsl\n// Цены одним запросом\nМассив = Товары.ВыгрузитьКолонку(\"Номенклатура\");\nДля Каждого Стр Из Товары Цикл\n\tНайденная = Таблица.Найти(Стр.Номенклатура, \"Номенклатура\");\n\tЕсли Найденная <> Неопределено Тогда\n\t\tСтр.Цена = Найденная.Цена;\n\tКонецЕсли;\nКонецЦикла;\n```\nТеперь обращение к базе одно.".into()),
            Msg::Check(true, "Исправлено ошибок: 2. Проверка кода пройдена".into()),
            Msg::Check(false, "Проверьте вручную: строка 3: Не следует использовать виртуальные таблицы без параметров".into()),
            Msg::User { text: "А если цены нет на дату документа? Напиши вариант с ценой по умолчанию из справочника".into(), attached: String::new(), again: None },
            Msg::Error("Приложенный код не помещается в память локальной модели. Выделите одну процедуру вместо всего модуля.".into()),
        ];
        let mut spec: spec::Spec = serde_json::from_str(r#"{"имя":"ЗагрузкаЦен","заголовок":"Загрузка цен из Excel","реквизиты":[{"имя":"ИмяФайла","заголовок":"Файл","тип":"Файл"},{"имя":"ВидЦен","тип":"СправочникСсылка.ВидыЦен"},{"имя":"Дата","тип":"Дата"}],"табличные_части":[{"имя":"Товары","колонки":[{"имя":"Номенклатура","тип":"СправочникСсылка.Номенклатура"},{"имя":"Количество","тип":"Число(15,3)"},{"имя":"Цена","тип":"Число(15,2)"},{"имя":"Сумма","тип":"Число(15,2)"}]}],"команды":[{"имя":"Загрузить","что_делает":"а","читает_файл":true},{"имя":"ЗаписатьЦены","что_делает":"б"}],"при_изменении":[{"поле":"Товары.Цена","что_делает":"в"}]}"#).unwrap();
        spec.normalize();
        let made = Box::new(Made { spec, code: Default::default(), path: Some("C:\\ЗагрузкаЦен.epf".into()) });
        self.msgs.push(Msg::User { text: "Обработка: загрузить цены из Excel и записать в регистр".into(), attached: String::new(), again: None });
        self.msgs.push(Msg::Made(made.clone()));
        self.msgs.push(Msg::Check(true, "Проверка кода пройдена".into()));
        self.made = Some(made);
        let old = "Процедура Заполнить()\n\tДля Каждого Стр Из Товары Цикл\n\t\tСтр.Сумма = Стр.Цена * Стр.Количество;\n\tКонецЦикла;\nКонецПроцедуры";
        let new = old.replace("\tДля", "\tЕсли Товары.Количество() = 0 Тогда\n\t\tВозврат;\n\tКонецЕсли;\n\tДля").replace("Стр.Цена * Стр.Количество", "Окр(Стр.Цена * Стр.Количество, 2)");
        let mut review = Review::new("метод Заполнить".into(), old.into(), &new, None);
        review.hunks[0].verdict = Verdict::Yes;
        self.msgs.push(Msg::User { text: "Округли сумму и не считай пустую таблицу".into(), attached: "метод Заполнить, строк: 5".into(), again: None });
        self.msgs.push(Msg::Review(Box::new(review)));
        self.mode = Some(Mode::Edit);
        self.attached.push(Attachment { kind: Kind::Auto, title: "метод Заполнить".into(), text: "А\nБ\nВ".into() });
    }

    /// Кромки окна меняют его размер: у прижатой панели левая, у свободного окна все.
    fn edges(&mut self, ui: &mut egui::Ui) {
        if self.compact || self.sh.dock.split() || self.sh.dock.full() {
            return;
        }
        let r = ui.max_rect();
        let e = view::EDGE;
        let free = self.sh.dock.loose();
        ui.painter().rect_filled(egui::Rect::from_min_size(r.min, egui::vec2(1.0, r.height())), 0.0, look::pal(ui).line);
        let resp = ui.interact(r, ui.scope_id().with("edge"), egui::Sense::drag());
        let Some(p) = ui.input(|i| i.pointer.interact_pos()) else { return };
        let corner = if free { 14.0 } else { 0.0 };
        let near = |d: f32, other: f32| d <= e || (other <= e && d <= corner);
        let (l, t, rt, b) = (p.x - r.min.x, p.y - r.min.y, r.max.x - p.x, r.max.y - p.y);
        let side = [near(l, t.min(b)), free && near(t, l.min(rt)), free && near(rt, t.min(b)), free && near(b, l.min(rt))];
        if side == [false; 4] && !self.dragging || !resp.hovered() && !resp.dragged() {
            return;
        }
        use egui::CursorIcon as C;
        ui.ctx().set_cursor_icon(match side {
            [true, true, ..] | [.., true, true] => C::ResizeNwSe,
            [true, _, _, true] | [_, true, true, _] => C::ResizeNeSw,
            [_, true, ..] | [.., true] => C::ResizeVertical,
            _ => C::ResizeHorizontal,
        });
        if free {
            if resp.drag_started() {
                let sh = self.sh.clone();
                win::follow_mouse(sh.dock.panel(), side, move |r| sh.send(Ev::Resized(r.right - r.left)));
            }
        } else if resp.dragged() {
            self.dragging = true;
            let mut p = windows::Win32::Foundation::POINT::default();
            if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) }.is_ok() {
                let min = if self.wide() { 640 } else { 340 };
                self.sh.dock.width.store((self.sh.dock.panel().rect().right - p.x).max(min), SeqCst);
            }
        } else if std::mem::take(&mut self.dragging) {
            self.keep_width();
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        let changed = self.events();
        self.voice_new();
        if self.scale != ctx.pixels_per_point() {
            self.scale = ctx.pixels_per_point();
            self.lay_out();
        }
        if changed && self.running.is_none() && !self.applying {
            self.keep_chat();
        }
        if let Some(p) = &mut self.page {
            p.show(self.sh.dock.seen.load(SeqCst));
        }
        self.push(ctx, changed);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _f: &mut eframe::Frame) {
        let p = look::pal(ui);
        let ctx = ui.ctx().clone();
        if self.page.is_some() {
            ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg);
            self.edges(ui);
            self.place_page(ui.max_rect(), &ctx);
        } else {
            let frame = Frame::new().fill(p.bg).inner_margin(Margin::symmetric(12, 8));
            egui::Panel::top("head").frame(frame).show(ui, |ui| self.header(ui));
            egui::Panel::bottom("foot").show_separator_line(false).frame(frame).show(ui, |ui| self.footer(ui));
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| self.messages(ui));
            });
            self.edges(ui);
        }
        self.settings_window(&ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.keep_chat();
        self.sh.console.close();
        self.sh.console.quit();
        if let State::Ready(s) = &self.update
            && self.sh.cfg.lock().unwrap().update
        {
            let _ = s.install(false);
        }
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
