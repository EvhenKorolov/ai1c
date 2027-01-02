//! Связь панели со страницей: что показать и что сделать по кнопкам.
use super::*;
use serde_json::{Value, json};
use window::{Code, From};

/// Кромка окна в точках: за неё тянут мышью, страница её не закрывает.
pub const EDGE: f32 = 5.0;
/// Ширина свёрнутой панели в точках.
const RAIL: f32 = 58.0;

/// Последнее, что видела страница: отправляем только изменения.
#[derive(Default)]
pub struct Shown {
    state: String,
    msgs: Vec<String>,
}

/// Просьба изменить код, а не вопрос о нём.
fn wants_edit(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    if low.ends_with('?') || ["как ", "почему", "зачем", "что ", "где ", "можно ли", "объясни", "расскажи", "найди"].iter().any(|w| low.starts_with(w)) {
        return false;
    }
    let verb = regex::Regex::new(
        r"(^|[\s,.;:])(добав(ь|ить)|исправ(ь|ить)|измени(ть)?|поменя(й|ть)|замени(ть)?|удали(ть)?|убер(и|ать)|убрать|переписать|перепиши|передела(й|ть)|оптимизир(уй|овать)|округли(ть)?|переименуй|переименовать|вынес(и|ти)|сдела(й|ть)|упрости(ть)?|раздели(ть)?|объедини(ть)?|перенес(и|ти)|закомментир(уй|овать)|пропус(ти|кай|тить)|встав(ь|ить)|дополни(ть)?|улучш(и|ить)|опиши|отформатир(уй|овать))($|[\s,.;:!])",
    )
    .unwrap();
    verb.is_match(&low)
}

/// Просьба обо всём модуле, для которой есть отдельный порядок работы.
fn whole_job(text: &str) -> Option<&'static str> {
    let low = text.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| low.contains(w));
    if !wants_edit(text) {
        return None;
    }
    if has(&["описани", "опиши", "комментари"]) && has(&["процедур и функц", "функций и процедур", "всех ", "все ", "всем ", "методов", "методам", "ко всем"]) {
        return Some("describe");
    }
    if has(&["исправ", "убери", "убрать", "устрани"]) && has(&["ошибк", "замечани", "предупрежден"]) && has(&["все", "замечани", "предупрежден"]) {
        return Some("fix");
    }
    if has(&["отформатир"]) {
        return Some("format");
    }
    None
}

fn message(m: &Msg, applying: bool) -> Value {
    match m {
        Msg::User { text, attached, again } => json!({
            "kind": "user", "text": text, "attached": attached,
            // Как повторить вопрос. Название действия правят по его полному тексту.
            "again": again.as_ref().map(|a| a.how), "prompt": again.as_ref().map(|a| &a.prompt).filter(|p| p.trim() != text.trim()),
        }),
        Msg::Bot(t) => json!({"kind": "bot", "text": t}),
        Msg::Tool(t) => json!({"kind": "tool", "text": t}),
        Msg::Check(ok, t) => json!({"kind": "check", "ok": ok, "text": t}),
        Msg::Error(t) => json!({"kind": "error", "text": t}),
        Msg::Made(m) => json!({
            "kind": "made", "title": m.spec.title, "report": m.spec.kind == spec::Kind::Report,
            "file": m.path.as_ref().and_then(|p| p.file_name()).map(|f| f.to_string_lossy()),
            "rows": make::summary(&m.spec), "sources": make::sources(m).iter().map(|s| s.0).collect::<Vec<_>>(),
        }),
        Msg::Review(r) => json!({
            "kind": "review", "title": r.title, "busy": applying,
            "hunks": r.hunks.iter().map(|h| json!({"at": h.at, "old": h.old, "new": h.new, "verdict": match h.verdict { Verdict::Wait => "wait", Verdict::Yes => "yes", Verdict::No => "no" }})).collect::<Vec<_>>(),
        }),
        Msg::Sample(s, found) => json!({
            "kind": "sample", "name": s.name, "about": s.about, "report": s.report, "closed": s.closed, "found": found,
            "methods": s.methods(), "modules": s.modules.iter().map(|m| json!({"title": m.title, "lines": m.text.lines().count()})).collect::<Vec<_>>(),
        }),
    }
}

impl App {
    pub(super) fn tell(&self, v: Value) {
        if let Some(p) = &self.page {
            p.handle.send(v);
        }
    }

    /// Рядом с чатом показан редактор.
    pub(super) fn wide(&self) -> bool {
        self.page.is_some() && self.sh.cfg.lock().unwrap().view != View::Chat
    }

    /// Задать ширину и место окна по настройкам.
    pub(super) fn lay_out(&self) {
        let c = self.sh.cfg.lock().unwrap().clone();
        let dock = &self.sh.dock;
        let k = self.sh.ctx.pixels_per_point();
        let wide = self.page.is_some() && c.view != View::Chat;
        // Ширина хранится в точках экрана: на крупном масштабе прежней может не хватать.
        let least = |v: f32| (v * k) as i32;
        let width = if self.compact {
            least(RAIL)
        } else if self.host_title.is_none() && c.dock != DockMode::Free {
            self.solo[wide as usize].unwrap_or(if wide { c.wide_width.max(least(1100.0)) } else { c.panel_width.max(least(560.0)) })
        } else if wide {
            c.wide_width.max(least(700.0))
        } else {
            c.panel_width.max(least(360.0))
        };
        dock.width.store(width, SeqCst);
        *dock.names.lock().unwrap() = (c.host_screen, c.panel_screen);
        dock.set_mode(c.dock);
        win::round_corners(dock.panel(), !dock.split() && !dock.full() && (c.dock == DockMode::Free || self.host_title.is_none()));
    }

    /// Запомнить ширину, которую выбрали мышью.
    pub(super) fn keep_width(&mut self) {
        // На своём мониторе панель занимает его весь, прижатой эта ширина не нужна.
        if self.compact || self.sh.dock.split() || self.sh.dock.full() {
            return;
        }
        let (wide, w) = (self.wide(), self.sh.dock.width.load(SeqCst));
        // Размер без конфигуратора живёт до закрытия и ширину панели не меняет.
        if self.host_title.is_none() && self.sh.dock.mode() != DockMode::Free {
            self.solo[wide as usize] = Some(w);
            return;
        }
        let mut c = self.sh.cfg.lock().unwrap();
        if wide { c.wide_width = w.clamp(640, 3000) } else { c.panel_width = w.clamp(340, 1200) }
        let _ = c.save();
    }

    pub(super) fn set_view(&mut self, v: View) {
        {
            let mut c = self.sh.cfg.lock().unwrap();
            c.view = v;
            let _ = c.save();
        }
        self.compact = false;
        self.lay_out();
    }

    pub(super) fn clear(&mut self) {
        (self.chat, self.kept) = (history::new_id(), 0);
        self.msgs.clear();
        self.voiced.1 = 0;
        self.mode = None;
        self.made = None;
        self.attached.clear();
        self.history = Memory::new(self.sh.cfg.lock().unwrap().backend);
    }

    /// Работа остановлена человеком.
    pub(super) fn stopped(&mut self) {
        self.running = None;
        if let Some(n) = self.waiting.take() {
            self.tell(json!({"type": "reply", "n": n, "error": "Остановлено"}));
        }
        let part = self.partial.lock().unwrap().take();
        if let Some((old, new)) = part {
            self.desk_done(Ok((old, new, "Остановлено. Показано то, что успело получиться.".into())));
            return;
        }
        self.tell(json!({"type": "answer", "hunks": []}));
        self.msgs.push(Msg::Tool(if self.answered { "Проверка кода остановлена" } else { "Остановлено. Этот вопрос и ответ не войдут в контекст следующих" }.into()));
    }

    /// Поставить страницу в окно.
    pub(super) fn place_page(&mut self, r: egui::Rect, ctx: &egui::Context) {
        let free = self.sh.dock.loose();
        let e = if self.sh.dock.split() || self.sh.dock.full() { 0.0 } else if self.compact { 1.0 } else { EDGE };
        let r = if free && !self.compact { r.shrink(e) } else { egui::Rect::from_min_max(egui::pos2(r.min.x + e, r.min.y), r.max) };
        let k = ctx.pixels_per_point();
        let px = |v: f32| (v * k).round() as i32;
        let focus = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true))));
        let Some(p) = &mut self.page else { return };
        p.place([px(r.min.x), px(r.min.y), px(r.width()), px(r.height())]);
        if focus && p.ready {
            p.focus();
        }
        if !p.ready {
            if p.born.elapsed().as_secs() > 40 {
                self.page = None;
                self.notice = Some("Показан упрощённый вид без редактора: страница панели не открылась. Обновите Microsoft Edge WebView2 и перезапустите помощника.".into());
                self.lay_out();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
    }

    /// Отправить странице то, что изменилось.
    pub(super) fn push(&mut self, ctx: &egui::Context, changed: bool) {
        if !self.page.as_ref().is_some_and(|p| p.ready) {
            return;
        }
        let state = self.state(ctx);
        let text = state.to_string();
        if text != self.shown.state {
            self.shown.state = text;
            self.tell(state);
        }
        if changed || self.msgs.len() != self.shown.msgs.len() {
            let mut set = vec![];
            for (i, m) in self.msgs.iter().enumerate() {
                let v = message(m, self.applying);
                let text = v.to_string();
                if self.shown.msgs.get(i) != Some(&text) {
                    set.push(json!([i, v]));
                    if i < self.shown.msgs.len() { self.shown.msgs[i] = text } else { self.shown.msgs.push(text) }
                }
            }
            self.shown.msgs.truncate(self.msgs.len());
            if !set.is_empty() || changed {
                self.tell(json!({"type": "msgs", "len": self.msgs.len(), "set": set}));
            }
        }
        if std::mem::take(&mut self.focus) {
            if let Some(p) = &self.page {
                p.focus();
            }
            self.tell(json!({"type": "focus"}));
        }
        if let Some(p) = &self.page {
            p.flush();
        }
    }

    fn state(&self, ctx: &egui::Context) -> Value {
        let c = self.sh.cfg.lock().unwrap().clone();
        let local = c.backend == Backend::Local;
        let id = c.model();
        let short = |t: &str| win::base_title(t).unwrap_or(t).to_owned();
        let far = self.sh.far.lock().unwrap().clone().map(|c| c.now().unwrap_or(c));
        let bsl = match self.sh.checker.state() {
            _ if !bsl::installed() => "none",
            _ if !c.check => "disabled",
            bsl::State::Off => "off",
            bsl::State::Starting => "starting",
            bsl::State::Ready => "ready",
            bsl::State::Busy => "busy",
        };
        let intent = match (&self.mode, &self.made) {
            (None, _) => json!({"v": "auto"}),
            (Some(Mode::Ask), _) => json!({"v": "ask"}),
            (Some(Mode::Edit), _) => json!({"v": "edit"}),
            (Some(Mode::Sample(s)), _) => json!({"v": "sample", "name": s.name}),
            (Some(Mode::Make(k)), m) => json!({"v": if *k == spec::Kind::Report { "report" } else { "processing" }, "name": m.as_ref().map(|m| m.spec.title.clone())}),
        };
        json!({
            "type": "state",
            "dark": ctx.global_style().visuals.dark_mode,
            "view": c.view, "compact": self.compact, "free": c.dock == DockMode::Free, "loose": !self.sh.dock.split() && (c.dock == DockMode::Free || self.host_title.is_none()), "screens": self.sh.dock.split(), "full": self.sh.dock.full(), "monitors": self.sh.dock.count.load(SeqCst) > 1, "launch": c.launch,
            "bsl": bsl, "local": c.backend != Backend::Claude, "limit": c.room(9000), "server": (c.backend == Backend::Server).then(|| if crate::server::near(&c.server_url) { "на этом компьютере".to_owned() } else { crate::server::origin(&c.server_url) }), "model": look::model_name(id), "modelId": id,
            "models": if local { self.models.iter().map(|m| json!([m, look::model_name(m)])).collect::<Vec<_>>() } else { vec![] },
            "host": far.as_ref().map(|c| format!("{} · {}", short(&c.window.title), c.computer)).or_else(|| self.host_title.as_deref().map(|t| short(t))),
            "hostId": far.as_ref().map(|c| format!("{}:{}", c.run, c.window.id)).or_else(|| self.sh.dock.host().map(|h| h.0.to_string())),
            "platform": far.as_ref().map(|c| c.window.version.clone()).or_else(|| self.version.clone()), "far": far.as_ref().map(|c| json!({"name": c.computer, "on": c.now().is_some()})), "rdp": c.rdp.then(crate::far::links),
            "hosts": self.hosts.iter().map(|h| json!([h.0.to_string(), short(&h.title()), ""])).chain(crate::far::all().into_iter().map(|(l, pc, w)| json!([format!("{l}:{}", w.id), short(&w.title), pc]))).collect::<Vec<_>>(),
            "running": self.running.is_some(), "status": self.status, "applying": self.applying, "loading": self.loading,
            "notice": self.notice, "update": if let State::Ready(s) = &self.update { Some(&s.version) } else { None },
            "offer": self.offer().map(|(id, text, yes)| json!({"id": id, "text": text, "yes": yes})),
            "load": self.load.as_ref().map(|(m, _, s)| json!({"name": m.name, "text": crate::settings::step(s)})),
            "chat": self.chat, "history": c.history,
            "fonts": [c.chat_font, c.code_font], "accent": c.accent, "lite": c.lite(), "tour": !c.toured, "keys": *self.sh.keys.lock().unwrap(),
            "commands": c.commands,
            "intent": intent, "version": env!("CARGO_PKG_VERSION"),
            "attached": self.attached.iter().map(|a| json!({"title": a.title, "lines": a.text.lines().count(), "chars": a.text.chars().count()})).collect::<Vec<_>>(),
            "actions": ACTIONS.iter().map(|a| json!([a.name, a.about, a.prompt, a.edit])).collect::<Vec<_>>(),
        })
    }

    /// Показать код в редакторе панели. `base` стоит в модуле, `offer`: он же с предложенными правками.
    pub(super) fn open_editor(&mut self, title: String, base: String, offer: &str) {
        self.open(title, base, offer, true);
    }

    fn open(&mut self, title: String, base: String, offer: &str, writable: bool) {
        if self.page.is_none() {
            self.notice = Some("Для редактора нужен Microsoft Edge WebView2".into());
            return;
        }
        // Страница хранит строки с \n, с ним же сравниваем правки.
        let (base, offer) = (base.replace('\r', ""), offer.replace('\r', ""));
        self.tell(json!({"type": "open", "title": title, "text": base, "writable": writable, "hunks": window::hunks(&patch::diff(&base, &offer))}));
        // Занятый редактор покажет новую вкладку позже и сам скажет об этом.
        if self.running.is_none() && !self.applying {
            self.desk = Some(Desk { title, base, writable, draft: false });
        }
        if !self.wide() {
            self.set_view(View::Split);
        } else if self.compact {
            self.compact = false;
            self.lay_out();
        }
        self.tell_names();
    }

    /// Имена объектов конфигурации для подсказок редактора.
    pub(super) fn tell_names(&self) {
        if let Some(root) = project_dir(&self.sh.cfg.lock().unwrap())
            && let Some(h) = self.page.as_ref().map(|p| p.handle.clone())
        {
            self.sh.rt.spawn_blocking(move || h.send(json!({"type": "names", "names": crate::project::index(&root).managers()})));
        }
    }

    /// Начать работу над кодом редактора: сообщение в чате, номер и помощник для модели.
    pub(super) fn begin(&mut self, text: String, attached: String) -> Option<(u64, Asker)> {
        if self.running.is_some() {
            return None;
        }
        let open = [self.desk.as_ref().map(|d| d.title.as_str()), self.near.as_ref().map(|n| n.0.as_str())];
        if let Some(why) = self.withheld(&open.into_iter().flatten().collect::<Vec<_>>()) {
            self.notice = Some(why);
            self.tell(json!({"type": "answer", "hunks": []}));
            return None;
        }
        self.start(text, attached)
    }

    /// Запрещено ли отправлять открытый код или приложенный. Модель на этом компьютере видит всё.
    pub(super) fn withheld(&self, titles: &[&str]) -> Option<String> {
        outside(&self.sh.cfg.lock().unwrap())?;
        titles.iter().find_map(|t| crate::sent::barred(t)).map(|n| crate::sent::refusal(&n))
    }

    fn start(&mut self, text: String, attached: String) -> Option<(u64, Asker)> {
        crate::sent::doing(&text);
        let cfg = self.sh.cfg.lock().unwrap().clone();
        let client = match cfg.backend {
            Backend::Local | Backend::Server => None,
            Backend::Claude => match ai::client() {
                Ok(c) => Some(c),
                Err(e) => {
                    self.notice = Some(e);
                    self.tell(json!({"type": "answer", "hunks": []}));
                    return None;
                }
            },
        };
        self.msgs.push(Msg::User { text, attached, again: None });
        self.status = "Думаю".into();
        self.answered = false;
        self.next_id += 1;
        self.tell(json!({"type": "lock"}));
        Some((self.next_id, Asker { sh: self.sh.clone(), cfg, client, id: self.next_id, status: Default::default(), code: Default::default(), near: self.near.clone() }))
    }

    pub(super) fn desk_title(&self) -> String {
        self.desk.as_ref().map_or("код".into(), |d| d.title.clone())
    }

    /// Изменить код редактора по просьбе: выделенные строки или весь текст.
    pub(super) fn desk_edit(&mut self, request: String, title: Option<&str>, code: Code) {
        self.desk_rework(request, title, code, None, false);
    }

    /// То же, но правки показать относительно другого текста: в нём ещё нет прошлых предложений.
    /// `add`: нужен новый метод, остальной модуль не меняется.
    pub(super) fn desk_rework(&mut self, request: String, title: Option<&str>, code: Code, base: Option<String>, add: bool) {
        let whole = code.to <= code.from;
        let lines = if whole { code.text.lines().count() } else { code.to - code.from };
        let about = format!("{}, строк: {lines}", if whole { self.desk_title() } else { "выделение".into() });
        let Some((id, asker)) = self.begin(title.map_or(request.clone(), str::to_owned), about) else { return };
        let sh = self.sh.clone();
        let task = self.sh.rt.spawn(async move {
            let Code { text, from, to, .. } = code;
            let part = if whole { text.clone() } else { patch::lines_of(&text, from, to) };
            if !whole {
                asker.show(Progress::Place(from, to));
            }
            *asker.code.lock().unwrap() = (part.clone(), if whole { 0 } else { from });
            let r = asker.edit(&part, &request, &if add { patch::methods(&text) } else if whole { vec![] } else { patch::others(&text, from, to) }, add && whole).await.map(|(new, note)| {
                let new = if whole {
                    new
                } else {
                    let all: Vec<&str> = text.split('\n').collect();
                    [&all[..from], &new.split('\n').collect::<Vec<_>>(), &all[to.min(all.len())..]].concat().join("\n")
                };
                (base.unwrap_or(text), new, note)
            });
            sh.send(Ev::Desk(id, r));
        });
        self.running = Some((id, task.abort_handle()));
    }

    /// Описания, замечания или форматирование сразу во всём коде.
    fn desk_job(&mut self, what: &str, request: String, text: String) {
        let about = format!("{}, строк: {}", self.desk_title(), text.lines().count());
        let needs = what != "describe";
        if needs && !bsl::installed() {
            self.notice = Some("Рядом с программой нет BSL Language Server, без него это не сделать".into());
            return;
        }
        // Форматирует сервер проверки на этом компьютере, модели код не нужен.
        let Some((id, asker)) = (if what == "format" { self.start(request, about) } else { self.begin(request, about) }) else { return };
        let (sh, partial, what) = (self.sh.clone(), self.partial.clone(), what.to_owned());
        *partial.lock().unwrap() = None;
        let task = self.sh.rt.spawn(async move {
            let limit = if asker.client.is_none() { asker.cfg.room(6500) } else { 100_000 };
            let progress = |p: Progress| asker.progress(p);
            let ready = |new: String| *partial.lock().unwrap() = Some((text.clone(), new));
            let ask = |q: make::Query| asker.clone().ask(q);
            let r = match what.as_str() {
                "describe" => tidy::describe(&text, limit, progress, ready, ask).await,
                "fix" => tidy::fix(&text, limit, &sh.checker, progress, ready, ask).await,
                _ => {
                    progress(Progress::Status("Выравниваю код".into()));
                    sh.checker.format(&text).await.map(|new| {
                        let same = new.trim_end() == text.trim_end();
                        (new, if same { "Код уже отформатирован." } else { "Отступы и пробелы выровнены." }.to_owned())
                    })
                }
            };
            sh.send(Ev::Desk(id, r.map(|(new, note)| (text.clone(), new, note))));
            if needs {
                let s = sh.clone();
                sh.rt.spawn(async move { s.checker.stop_when_idle().await });
            }
        });
        self.running = Some((id, task.abort_handle()));
    }

    /// Правка редактора готова или не удалась.
    pub(super) fn desk_done(&mut self, r: Result<(String, String, String), String>) {
        *self.partial.lock().unwrap() = None;
        match r {
            Ok((old, new, note)) => {
                let h = patch::diff(&old, &new);
                // Итог проверки пришёл раньше пояснения, а читать его удобнее после.
                let at = if matches!(self.msgs.last(), Some(Msg::Check(..))) { self.msgs.len() - 1 } else { self.msgs.len() };
                let marks = if h.is_empty() { String::new() } else { format!("Правок в редакторе: {}. Примите их по одной или все сразу.", h.len()) };
                self.msgs.insert(at, Msg::Bot([note, marks].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("\n\n")));
                self.tell(json!({"type": "answer", "hunks": window::hunks(&h), "ok": true}));
                if !h.is_empty() && !self.wide() {
                    self.set_view(View::Split);
                }
            }
            Err(e) => {
                self.msgs.push(Msg::Error(e));
                self.tell(json!({"type": "answer", "hunks": []}));
            }
        }
    }

    /// Сообщение из поля ввода: сами решаем, вопрос это или правка.
    fn submit(&mut self, text: String, code: Option<Code>) {
        if text.trim().is_empty() || self.running.is_some() {
            return;
        }
        let edit = matches!(self.mode, Some(Mode::Edit)) || self.mode.is_none() && wants_edit(&text);
        match (&self.mode, code) {
            (Some(Mode::Make(k)), _) => self.create(*k, text),
            (Some(Mode::Sample(_)), _) => self.ask(text, None),
            (m, Some(c)) if self.attached.is_empty() && (edit || !matches!(m, Some(Mode::Ask)) && self.drafts(&text, &c)) => self.desk_ask(text, None, c),
            (_, None) if edit && !self.attached.is_empty() => self.edit(text, None),
            (Some(Mode::Edit), None) => {
                self.notice = Some("Сначала возьмите код: кнопка «Получить код»".into());
                return;
            }
            (_, code) => {
                if let Some(c) = code {
                    self.attach_code(c);
                }
                self.ask(text, None);
            }
        }
        if self.running.is_some() {
            self.tell(json!({"type": "sent"}));
        }
    }

    /// Просьба изменить код редактора: написать новый, пройти весь модуль или поправить место.
    pub(super) fn desk_ask(&mut self, text: String, title: Option<&str>, c: Code) {
        let job = whole_job(&text).filter(|_| c.to <= c.from && title.is_none());
        let prompt = text.clone();
        if title.is_none() && !matches!(self.mode, Some(Mode::Ask)) && self.drafts(&text, &c) {
            self.desk_write(text, c);
        } else if let Some(job) = job {
            self.desk_job(job, text, c.text);
        } else {
            self.desk_edit(text, title, c);
        }
        self.from_desk(&prompt);
    }

    fn attach_code(&mut self, c: Code) {
        let (title, text) = if c.to > c.from { ("выделение".into(), patch::lines_of(&c.text, c.from, c.to)) } else { (self.desk_title(), c.text) };
        self.attached.push(Attachment { kind: Kind::Module, title, text });
    }

    fn source(&self, i: usize, k: usize) -> Option<(String, String)> {
        match self.msgs.get(i)? {
            Msg::Made(m) => make::sources(m).into_iter().nth(k).map(|(n, t)| (format!("{}: {n}", m.spec.title), t)),
            Msg::Sample(s, _) => s.modules.get(k).map(|m| (format!("{}: {}", s.name, m.title), m.text.clone())),
            _ => None,
        }
    }

    pub(super) fn page_event(&mut self, m: From) {
        let ctx = self.sh.ctx.clone();
        let sh = self.sh.clone();
        match m {
            From::Ready => {
                if let Some(p) = &mut self.page {
                    p.ready = true;
                }
                // Страница могла перезагрузиться: показываем всё заново.
                self.shown = Default::default();
                if let Some(p) = &self.page {
                    sh.load_help(p.handle.clone());
                }
                if self.desk.as_ref().is_some_and(|d| d.draft) {
                    self.tell(json!({"type": "draft"}));
                } else if let Some(d) = &self.desk {
                    self.tell(json!({"type": "open", "title": d.title, "text": d.base, "writable": d.writable, "hunks": []}));
                }
                if self.sh.cfg.lock().unwrap().check && bsl::installed() && self.wide() {
                    sh.wake_checker();
                }
            }
            From::Send { text, code } => self.submit(text, code),
            From::Intent { v } => {
                if self.running.is_some() {
                    return;
                }
                self.focus = true;
                match v.as_str() {
                    "ask" => self.mode = Some(Mode::Ask),
                    "edit" => self.mode = Some(Mode::Edit),
                    "processing" => self.start_making(spec::Kind::Processing),
                    "report" => self.start_making(spec::Kind::Report),
                    _ => (self.mode, self.made) = (None, None),
                }
            }
            From::Action { i, code } => {
                let Some(a) = ACTIONS.get(i).filter(|_| self.running.is_none()) else { return };
                match code {
                    None => self.sh.grab(Kind::Auto, move |r| Ev::Ask(r, a)),
                    Some(c) if a.edit => self.desk_ask(a.prompt.to_owned(), Some(a.name), c),
                    Some(c) => {
                        self.mode = None;
                        self.attached.clear();
                        self.attach_code(c);
                        self.ask(a.prompt.to_owned(), Some(a.name));
                    }
                }
            }
            From::Order { name, text, edit, need, code } => {
                if self.running.is_some() || text.trim().is_empty() {
                    return;
                }
                match code.filter(|_| need) {
                    Some(c) if edit => self.desk_ask(text, Some(&name), c),
                    None if need => self.sh.grab(Kind::Auto, move |r| Ev::Order(r, name, text, edit)),
                    code => {
                        self.mode = None;
                        self.attached.clear();
                        if let Some(c) = code {
                            self.attach_code(c);
                        }
                        self.ask(text, Some(&name));
                    }
                }
                self.tell(json!({"type": "sent"}));
            }
            From::Grab { what, open } => {
                let kind = match what.as_str() {
                    "module" => Kind::Module,
                    "selection" => Kind::Selection,
                    _ => Kind::Auto,
                };
                self.sh.grab(kind, move |r| if open { Ev::Open(r) } else { Ev::Attach(kind, r) });
            }
            From::Detach { i } if i < self.attached.len() => drop(self.attached.remove(i)),
            From::Stop => {
                if let Some((_, h)) = &self.running {
                    h.abort();
                    self.stopped();
                }
            }
            From::Clear if self.running.is_none() => {
                self.keep_chat();
                self.clear();
                self.focus = true;
            }
            From::Chat { id } => self.open_chat(&id),
            From::Forget { n, id } => {
                let r = if self.running.is_some() { Err("Дождитесь ответа модели".into()) } else { self.forget_chat(&id) };
                self.tell(match r {
                    Ok(()) => json!({"type": "reply", "n": n, "value": null}),
                    Err(e) => json!({"type": "reply", "n": n, "error": e}),
                });
            }
            From::Retry { i, text, code } => self.retry(i, &text, code),
            From::Front { title, base, writable, draft } => {
                // Пока правка записывается, её итог ждёт прежняя вкладка.
                if !self.applying {
                    self.desk = Some(Desk { title, base, writable, draft });
                }
            }
            From::Near { title, file } => self.near = Some((title, file)),
            From::Toured => {
                let mut c = self.sh.cfg.lock().unwrap();
                c.toured = true;
                let _ = c.save();
            }
            From::View { v } => self.set_view(v),
            From::Compact { on } => {
                // На отдельном экране полоска не нужна.
                self.compact = on && !self.sh.dock.split();
                self.sh.dock.set_full(false);
                self.lay_out();
            }
            From::Pin { on } => {
                let mut c = self.sh.cfg.lock().unwrap().clone();
                c.dock = if on { DockMode::Beside } else { DockMode::Free };
                self.sh.dock.set_full(false);
                self.apply(&ctx, c);
            }
            From::Screens => {
                let mut c = self.sh.cfg.lock().unwrap().clone();
                if c.dock == DockMode::Screens { c.dock = DockMode::Beside } else { c.use_screens() }
                self.apply(&ctx, c);
            }
            From::Swap if self.sh.dock.split() => {
                let mut c = self.sh.cfg.lock().unwrap().clone();
                (c.panel_screen, c.host_screen) = self.sh.dock.now.lock().unwrap().clone();
                self.apply(&ctx, c);
                self.sh.dock.again.store(true, SeqCst);
            }
            From::Hosts => self.hosts = win::find_configurators(),
            // «связь:окно»: Конфигуратор на сервере.
            From::Host { id } if id.contains(':') => {
                let far = id.split_once(':').and_then(|(l, w)| crate::far::Chosen::find(l, w.parse().ok()?));
                if far.is_none() {
                    self.notice = Some("Этот Конфигуратор на сервере уже закрыт".into());
                }
                self.far_on = true;
                *self.sh.far.lock().unwrap() = far;
            }
            From::Host { id } => {
                let Ok(id) = id.parse() else { return };
                *self.sh.far.lock().unwrap() = None;
                self.sh.dock.wanted.store(id, SeqCst);
                let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(Win(id).h()) };
            }
            From::Model { name } if self.running.is_none() && self.models.contains(&name) => {
                let c = Config { local_chat: name, ..self.sh.cfg.lock().unwrap().clone() };
                self.apply(&ctx, c);
            }
            From::Skin { v, dark } => crate::look::set_skin(&ctx, dark, v.as_ref()),
            From::Theme => {
                let dark = ctx.global_style().visuals.dark_mode;
                let theme = if dark { crate::config::Theme::Light } else { crate::config::Theme::Dark };
                let c = Config { theme, ..self.sh.cfg.lock().unwrap().clone() };
                self.apply(&ctx, c);
            }
            From::Settings => self.open_settings(&ctx),
            From::Close => ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close),
            From::Samples => self.pick_samples(),
            From::Study { i } => {
                if let Some(Msg::Sample(s, _)) = self.msgs.get(i).filter(|_| self.running.is_none()) {
                    self.mode = Some(Mode::Sample(s.clone()));
                    self.ask(super::STUDY.into(), Some("Разобрать"));
                }
            }
            From::Review { i, act, h, verdict } => {
                let Some(Msg::Review(r)) = self.msgs.get(i).filter(|_| self.running.is_none() && !self.applying) else { return };
                let act = match (act.as_str(), verdict.as_str()) {
                    ("all", _) => Act::All,
                    ("undo", _) => Act::Undo,
                    ("window", _) => Act::Window,
                    _ if h >= r.hunks.len() => return,
                    (_, "yes") => Act::Set(h, Verdict::Yes),
                    (_, "no") => Act::Set(h, Verdict::No),
                    _ => Act::Set(h, Verdict::Wait),
                };
                self.review(i, act);
            }
            From::Source { i, k } => {
                if let Some((title, text)) = self.source(i, k) {
                    self.open(title, text.clone(), &text, false);
                }
            }
            From::Openfile { i } => {
                if let Some(Msg::Made(m)) = self.msgs.get(i)
                    && let Some(p) = &m.path
                {
                    self.sh.open_file(p.clone());
                }
            }
            From::Reveal { i } => {
                if let Some(Msg::Made(m)) = self.msgs.get(i)
                    && let Some(p) = &m.path
                {
                    win::reveal(p);
                }
            }
            From::Paste { text } => self.sh.paste(text),
            From::Copy { text } => {
                if let Err(e) = arboard::Clipboard::new().and_then(|mut c| c.set_text(text)) {
                    self.notice = Some(format!("Не скопировано: {e}"));
                }
            }
            From::Link { url } => {
                if url.starts_with("https://") || url.starts_with("http://") {
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                }
            }
            From::Reopen { title, base, text } if self.running.is_none() && !self.applying => self.open_editor(title, base, &text),
            From::Update if self.running.is_none() => self.install_update(&ctx),
            From::Offer { id, yes } if id == "far" => {
                if let Some((run, _, w)) = self.far_offer() {
                    // Спросили один раз. Потом окно всегда есть в списке Конфигураторов.
                    self.far_no.push(run.clone());
                    if yes {
                        *self.sh.far.lock().unwrap() = crate::far::Chosen::find(&run, w.id);
                        self.far_on = true;
                    }
                }
            }
            From::Offer { id, yes } => {
                let best = self.machine.as_ref().map(|m| m.best().0);
                {
                    let mut c = self.sh.cfg.lock().unwrap();
                    match id.as_str() {
                        "auto" => (c.auto_asked, c.auto) = (true, yes),
                        "screens" => c.screens_asked = true,
                        _ if !yes => c.skipped = best.map_or(String::new(), |b| b.file.into()),
                        _ => {}
                    }
                    let _ = c.save();
                }
                match (id.as_str(), yes, best) {
                    ("screens", true, _) => {
                        let mut c = self.sh.cfg.lock().unwrap().clone();
                        c.use_screens();
                        self.apply(&ctx, c);
                    }
                    ("auto", true, _) => self.notice = crate::start::set_auto(true).err(),
                    ("model", true, Some(b)) => self.download(b, true),
                    _ => {}
                }
            }
            From::Trouble { text, kind } => self.voice(crate::voice::about(&kind, &text)),
            From::Hide => self.notice = None,
            From::Full { on } => {
                if on && self.compact {
                    self.compact = false;
                }
                self.sh.dock.set_full(on);
                self.lay_out();
            }
            From::Minimize => win::minimize(self.sh.dock.panel()),
            From::Drag if self.sh.dock.loose() && !self.sh.dock.full() => win::follow_mouse(self.sh.dock.panel(), [false; 4], |_| ()),
            From::Bsl => {
                if self.sh.checker.state() == bsl::State::Off {
                    sh.wake_checker();
                }
            }
            From::Lint { text, n } => {
                let Some(h) = self.page.as_ref().map(|p| p.handle.clone()) else { return };
                if !self.sh.cfg.lock().unwrap().check || !bsl::installed() {
                    return;
                }
                sh.clone().rt.spawn(async move {
                    let found = sh.checker.look(&text).await;
                    h.send(json!({"type": "markers", "n": n, "list": found.as_ref().ok(), "error": found.as_ref().err()}));
                    sh.checker.stop_when_idle().await;
                });
            }
            From::Tidy { what, text } => {
                let name = match what.as_str() {
                    "describe" => "Описать процедуры и функции",
                    "fix" => "Исправить замечания",
                    _ => "Форматировать",
                };
                self.desk_job(&what, name.into(), text);
            }
            From::Save { text } => {
                let Some(d) = self.desk.as_ref().filter(|d| d.writable) else { return };
                let cfg = self.sh.cfg.lock().unwrap().clone();
                let mark = cfg.mark.then(|| (cfg.mark_template.clone(), Stamp::now()));
                let mut review = Review::new(d.title.clone(), d.base.clone(), &text, mark);
                review.set_all(Verdict::Wait, Verdict::Yes);
                let (from, to) = (d.base.clone(), review.accepted());
                self.applying = true;
                std::thread::spawn(move || {
                    let r = sh.host().and_then(|h| h.rewrite(|m| patch::swap(m, &from, &to)));
                    sh.send(Ev::DeskSaved(r.map(|_| to)));
                });
            }
            From::Shut => self.desk = None,
            From::Call { n, what, arg } => {
                if let Some(p) = &self.page {
                    sh.page_call(p.handle.clone(), n, what, arg);
                }
            }
            From::Draft => self.open_draft(),
            From::Rework { text, base, from, to, about, name, add } => {
                if self.running.is_some() {
                    return self.tell(json!({"type": "answer", "hunks": []}));
                }
                // В пустом листе править нечего: пишем новый код по той же просьбе.
                if text.trim().is_empty() {
                    return self.desk_fresh(about, &name);
                }
                self.desk_rework(about, Some(&name), Code { text, from, to, at: 0 }, Some(base), add);
            }
            From::Faster { text, line } => self.desk_faster(text, line),
            From::Repair { text, line, about, facts } => self.desk_repair(text, line, about, facts),
            From::Query { n, what, text, about, to } => self.query_job(n, what, text, about, to),
            From::Detach { .. } | From::Reopen { .. } | From::Clear | From::Model { .. } | From::Update | From::Drag | From::Swap => {}
        }
    }
}

impl Shared {
    /// Разбудить сервер проверки заранее.
    fn wake_checker(self: &Arc<Self>) {
        let me = self.clone();
        self.rt.spawn(async move {
            me.checker.warm().await;
            me.checker.stop_when_idle().await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tells_edits_from_questions() {
        for t in ["Добавь описание процедур и функций", "исправь все ошибки и предупреждения", "Округли сумму до двух знаков", "Нужно убрать запрос из цикла"] {
            assert!(wants_edit(t), "{t}");
        }
        for t in ["Как добавить строку в таблицу?", "Что делает этот код", "Почему ошибка при записи", "Можно ли убрать запрос из цикла", "Напиши функцию для расчёта скидки"] {
            assert!(!wants_edit(t), "{t}");
        }
    }
    #[test]
    fn finds_whole_module_jobs() {
        assert_eq!(whole_job("Добавь описание процедур и функций"), Some("describe"));
        assert_eq!(whole_job("Исправь все ошибки и критические и предупреждения"), Some("fix"));
        assert_eq!(whole_job("Исправь ошибку в расчёте суммы"), None);
        assert_eq!(whole_job("Добавь параметр Склад"), None);
    }
}
