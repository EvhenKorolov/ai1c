//! Окно настроек. Отдельное окно Windows, чтобы не закрывать чат и код.
use crate::app::{App, TITLE};
use crate::config::{Backend, Config, DockMode, Theme};
use crate::fetch::Step;
use crate::hw::{self, Fit};
use crate::look::{self, FIELD, icon, small};
use crate::update::{self, State};
use crate::{ai, bsl, config, engine, patch, project, rules, samples, start, win};
use eframe::egui::{self, FontId, Frame, Margin, RichText, Sense, Ui};
use std::path::Path;

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Model,
    Start,
    Project,
    Samples,
    Rules,
    Edits,
    View,
    Keys,
    Update,
}

const TABS: [(Tab, &str, &str, &str); 9] = [
    (Tab::Model, icon::DEVICE, "Модели", "Кто отвечает на вопросы и что потянет этот компьютер"),
    (Tab::Start, icon::PLAY, "Запуск", "Как открываются помощник и конфигуратор 1С"),
    (Tab::Project, icon::FOLDER, "Конфигурация", "Объекты, реквизиты и методы вашей базы для подсказок и ответов"),
    (Tab::Samples, icon::LIBRARY, "Образцы", "Ваши обработки и отчёты как пример стиля"),
    (Tab::Rules, icon::DOCUMENT, "Правила", "Стандарты команды: модель соблюдает их в каждом ответе и правке"),
    (Tab::Edits, icon::EDIT, "Правки", "Комментарии у изменённого кода"),
    (Tab::View, icon::PALETTE, "Вид", "Оформление и место панели"),
    (Tab::Keys, icon::KEYBOARD, "Клавиши", "Сочетания в конфигураторе и в панели"),
    (Tab::Update, icon::UPDATE, "Обновления", "Новые версии помощника"),
];
const SIZE: egui::Vec2 = egui::vec2(900.0, 680.0);
const NAME: &str = "Настройки ИИшницы 1С";

pub struct Window {
    pub open: bool,
    tab: Tab,
    pos: Option<egui::Pos2>,
    /// Для какой темы уже перекрашен заголовок окна.
    title: Option<bool>,
    /// Стоит ли наблюдатель в автозапуске Windows.
    auto: bool,
    /// Файл правил на экране: откуда он, что в нём и что записано на диске.
    rules: Option<Sheet>,
}

struct Sheet {
    path: std::path::PathBuf,
    text: String,
    saved: String,
    error: Option<String>,
}

impl Default for Window {
    fn default() -> Self {
        Self { open: false, tab: Tab::Model, pos: None, title: None, auto: false, rules: None }
    }
}

fn id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("settings")
}

/// Ход загрузки модели словами.
pub fn step(s: &Step) -> String {
    match s {
        Step::Loading(got, all) => format!("{}%, {} из {}", got * 100 / all.max(&1), hw::size(*got), hw::size(*all)),
        Step::Checking => "проверяю файл".into(),
        Step::Done => "готово".into(),
        Step::Failed(e) => e.clone(),
    }
}

/// Маркировка принятых правок комментариями.
fn edits_tab(ui: &mut Ui, c: &mut Config) {
    let p = look::pal(ui);
    look::group(ui, "", |ui| {
        look::switch(ui, "Отмечать принятые правки", "Перед изменённым кодом появится комментарий по шаблону", &mut c.mark, true);
        look::full(ui, |ui| {
            ui.label("Шаблон комментария");
            ui.add_enabled(c.mark, egui::TextEdit::multiline(&mut c.mark_template).code_editor().desired_rows(4).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8)).background_color(p.bg));
            ui.horizontal_wrapped(|ui| {
                for (v, what) in [("{date}", "дата"), ("{datetime}", "дата и время"), ("{oldCode}", "прежний код в комментарии"), ("{newCode}", "новый код")] {
                    if look::pill(ui, "", v, c.mark).on_hover_text(format!("{what}, добавить в конец шаблона")).clicked() {
                        c.mark_template.push_str(&format!("\n{v}"));
                    }
                }
                if c.mark_template != patch::TEMPLATE && look::quiet_button(ui, icon::UNDO, "Вернуть обычный").clicked() {
                    c.mark_template = patch::TEMPLATE.into();
                }
            });
            ui.label(small("{oldCode} и {newCode} пишите на отдельных строках. Без {newCode} новый код встанет после шаблона.", &p));
        });
    });
    if c.mark {
        let v = |s: &str| vec![s.to_owned()];
        let sample = patch::mark(&c.mark_template, &patch::Stamp::now(), &v("Сумма = Цена * Количество;"), &v("Сумма = Окр(Цена * Количество, 2);")).join("\n");
        look::group(ui, "Как это будет в модуле", |ui| look::full(ui, |ui| ui.add(egui::Label::new(crate::markup::highlight(&sample, 13.0, &p)).wrap())));
    }
}

impl App {
    pub fn open_settings(&mut self, ctx: &egui::Context) {
        self.models = engine::models();
        self.settings.auto = start::registered();
        if self.settings.open {
            // Окно могло уйти под конфигуратор.
            ctx.send_viewport_cmd_to(id(), egui::ViewportCommand::Focus);
            return;
        }
        // По середине экрана, на котором стоит панель.
        self.settings.pos = win::own_window(TITLE).map(|w| {
            let (k, work) = (ctx.pixels_per_point(), win::work_area(w));
            let (left, top) = (work.left as f32 / k, work.top as f32 / k);
            let (w, h) = ((work.right - work.left) as f32 / k, (work.bottom - work.top) as f32 / k);
            egui::pos2(left + ((w - SIZE.x) / 2.0).max(0.0), top + ((h - SIZE.y - 40.0) / 2.0).max(0.0))
        });
        self.settings.title = None;
        self.settings.rules = None;
        self.settings.open = true;
    }

    pub fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings.open {
            return;
        }
        let mut b = egui::ViewportBuilder::default()
            .with_title(NAME)
            .with_inner_size(SIZE)
            .with_min_inner_size([720.0, 480.0])
            .with_maximize_button(false)
            .with_icon(look::window_icon());
        if let Some(p) = self.settings.pos {
            b = b.with_position(p);
        }
        ctx.show_viewport_immediate(id(), b, |ui, _| {
            let dark = ui.visuals().dark_mode;
            if self.settings.title != Some(dark)
                && let Some(w) = win::own_window(NAME)
            {
                win::dark_title(w, dark);
                self.settings.title = Some(dark);
            }
            self.settings_ui(ui);
            if ui.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                self.settings.open = false;
            }
        });
    }

    fn settings_ui(&mut self, ui: &mut Ui) {
        let p = look::pal(ui);
        let before = self.sh.cfg.lock().unwrap().clone();
        let mut c = before.clone();
        egui::Panel::left("nav").resizable(false).show_separator_line(false).exact_size(212.0).frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 12, right: 6, top: 14, bottom: 12 })).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for (tab, i, name, _) in TABS {
                let on = self.settings.tab == tab;
                let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::click());
                if on || r.hovered() || r.has_focus() {
                    ui.painter().rect_filled(rect, 8.0, if on { p.raised } else { p.raised.gamma_multiply(0.55) });
                }
                if on {
                    let mark = egui::Rect::from_center_size(egui::pos2(rect.min.x + 1.5, rect.center().y), egui::vec2(3.0, 18.0));
                    ui.painter().rect_filled(mark, 1.5, p.accent);
                }
                let ink = if on || r.hovered() { p.ink } else { p.muted };
                let mut line = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(12.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
                line.spacing_mut().item_spacing.x = 11.0;
                line.add(egui::Label::new(look::glyph(i, 15.0, ink)).selectable(false));
                line.add(egui::Label::new(RichText::new(name).color(ink)).selectable(false));
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                if r.clicked() {
                    self.settings.tab = tab;
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| ui.label(small(format!("   Версия {}", env!("CARGO_PKG_VERSION")), &p)));
        });
        egui::CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 18, right: 8, top: 16, bottom: 0 })).show(ui, |ui| {
            let (.., name, about) = TABS.into_iter().find(|t| t.0 == self.settings.tab).unwrap();
            ui.label(RichText::new(name).font(FontId::new(23.0, look::bold())));
            ui.label(RichText::new(about).color(p.muted));
            ui.add_space(8.0);
            egui::ScrollArea::vertical().id_salt(name).auto_shrink(false).show(ui, |ui| {
                // Справа остаётся место для полосы прокрутки.
                Frame::new().inner_margin(Margin { left: 1, right: 14, top: 1, bottom: 20 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match self.settings.tab {
                        Tab::Model => self.model_tab(ui, &mut c),
                        Tab::Start => self.start_tab(ui, &mut c),
                        Tab::Project => self.project_tab(ui, &mut c),
                        Tab::View => view_tab(ui, &mut c),
                        Tab::Samples => self.samples_tab(ui, &mut c),
                        Tab::Rules => self.rules_tab(ui, &mut c),
                        Tab::Edits => edits_tab(ui, &mut c),
                        Tab::Update => self.update_tab(ui, &mut c),
                        Tab::Keys => keys_tab(ui, &mut c),
                    }
                });
            });
        });
        if c != before {
            self.apply(ui.ctx(), c);
        }
    }

    fn start_tab(&mut self, ui: &mut Ui, c: &mut Config) {
        look::group(ui, "", |ui| {
            let mut on = self.settings.auto && c.auto;
            if look::switch(ui, "Открывать помощника вместе с конфигуратором", "Маленькая служебная копия без окна стартует при входе в Windows и ждёт запуска конфигуратора 1С", &mut on, true) {
                (c.auto, c.auto_asked) = (on, true);
                self.notice = start::set_auto(on).err();
                self.settings.auto = start::registered();
            }
            look::switch(ui, "Кнопка запуска конфигуратора", "Показывать в панели кнопку со списком баз 1С, пока конфигуратор не открыт", &mut c.launch, true);
        });
        look::group(ui, "", |ui| {
            look::setting(ui, "Открыть 1С сейчас", "Обычное окно запуска со списком баз", |ui| {
                if look::pill(ui, icon::PLAY, "Окно запуска 1С", true).clicked() {
                    self.notice = start::launcher().err();
                }
            });
        });
    }

    fn model_tab(&mut self, ui: &mut Ui, c: &mut Config) {
        let p = look::pal(ui);
        let idle = self.running.is_none();
        let local = c.backend == Backend::Local;
        look::group(ui, "", |ui| {
            let hint = if !idle {
                "Переключить можно, когда модель закончит отвечать"
            } else if local {
                "Код никуда не отправляется, интернет не нужен"
            } else {
                "Точнее и быстрее. Приложенный код уходит в интернет, нужен доступ к API"
            };
            look::setting(ui, "Где работает модель", hint, |ui| {
                ui.add_enabled_ui(idle, |ui| look::segmented(ui, &mut c.backend, &[(Backend::Local, "Этот компьютер"), (Backend::Claude, "Claude API")]));
            });
            let fields = if local { [&mut c.local_chat, &mut c.local_completion] } else { [&mut c.chat_model, &mut c.completion_model] };
            for ((name, hint), value) in [("Модель для чата", "Отвечает на вопросы и правит код"), ("Модель для подсказок", "Дополняет код у каретки, важна скорость")].into_iter().zip(fields) {
                look::setting(ui, name, hint, |ui| {
                    if !local {
                        look::field(ui, value, "");
                        return;
                    }
                    ui.spacing_mut().interact_size.y = 32.0;
                    let there = self.models.iter().any(|m| m == value);
                    let shown = if there { look::model_name(value) } else { "Не скачана".into() };
                    egui::ComboBox::from_id_salt(name).width(FIELD - 8.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                        for m in &self.models {
                            ui.selectable_value(value, m.clone(), look::model_name(m)).on_hover_text(m);
                        }
                        if self.models.is_empty() {
                            ui.label(small("Скачанных моделей пока нет", &p));
                        }
                    });
                });
            }
            if local {
                look::switch(ui, "Использовать видеокарту", "Или встроенное видеоядро. Если оно не подойдёт, модель сама перейдёт на процессор", &mut c.gpu, true);
            } else if let Err(e) = ai::client() {
                look::full(ui, |ui| ui.label(RichText::new(e).color(p.error)));
            }
            let there = bsl::installed();
            let hint = if there { "BSL Language Server ищет ошибки, модель исправляет их сразу после ответа. До 550 МБ памяти" } else { "Рядом с программой нет папки bsl-language-server" };
            look::switch(ui, "Проверять код и исправлять ошибки", hint, &mut c.check, there);
        });
        look::group(ui, "Этот компьютер", |ui| {
            look::full(ui, |ui| match &self.machine {
                Some(m) => {
                    egui::Grid::new("pc").num_columns(2).spacing([22.0, 7.0]).show(ui, |ui| {
                        for (name, value) in m.lines() {
                            ui.label(RichText::new(name).color(p.muted));
                            ui.label(value);
                            ui.end_row();
                        }
                    });
                }
                None => drop(ui.label(small("Оцениваю компьютер", &p))),
            });
            look::setting(ui, "Оценка железа", "Повторите после замены памяти или видеокарты", |ui| {
                if look::pill(ui, icon::UPDATE, if self.assessing { "Оцениваю" } else { "Оценить заново" }, !self.assessing).clicked() {
                    self.assessing = true;
                    // Просят оценить заново, значит и предложение уместно снова.
                    c.skipped.clear();
                    self.models = engine::models();
                    self.sh.assess();
                }
            });
        });
        let Some(m) = self.machine.clone() else { return };
        let best = m.best();
        let (mut get, mut stop) = (None, false);
        look::group(ui, "Подходящие модели", |ui| {
            for x in &hw::MODELS {
                let have = self.models.iter().any(|f| f == x.file);
                let advised = x == best.0 || x == best.1;
                let loading = self.load.as_ref().filter(|l| l.0 == x);
                let pace = m.pace(x, 0.0).map_or(String::new(), |s| format!(", примерно {} слов в секунду", (s * 0.6).max(1.0).round()));
                let hint = match loading {
                    Some((.., s)) => step(s),
                    None => format!("{}. {}{pace}", x.about, hw::size(x.size)),
                };
                look::setting(ui, x.name, &hint, |ui| {
                    if let Some((.., s)) = loading
                        && !matches!(s, Step::Failed(_))
                    {
                        stop |= look::pill(ui, icon::CLOSE, "Остановить", true).clicked();
                        if let Step::Loading(got, all) = s {
                            ui.add(egui::ProgressBar::new(*got as f32 / *all as f32).desired_width(130.0).desired_height(8.0).fill(p.accent));
                        }
                        return;
                    }
                    let fit = m.fit(x);
                    if have {
                        look::tag(ui, "Скачана", p.ok);
                    } else {
                        let on = fit != Fit::No && self.load.as_ref().is_none_or(|l| matches!(l.2, Step::Failed(_)));
                        let hit = if advised { look::primary(ui, icon::DOWNLOAD, "Скачать", on) } else { look::pill(ui, icon::DOWNLOAD, "Скачать", on) };
                        if hit.clicked() {
                            get = Some(x);
                        }
                    }
                    match (fit, advised) {
                        (Fit::No, _) => look::tag(ui, "Не хватит памяти", p.error),
                        (_, true) => look::tag(ui, if x == best.0 { "Лучше для чата" } else { "Лучше для подсказок" }, p.ok),
                        (Fit::Slow, _) => look::tag(ui, "Медленно", p.muted),
                        _ => {}
                    }
                });
            }
            look::setting(ui, "Папка с моделями", "Сюда можно положить и свою модель в формате .gguf", |ui| {
                if look::pill(ui, icon::FOLDER, "Открыть папку", true).clicked() {
                    let dir = crate::fetch::folder();
                    let _ = std::fs::create_dir_all(&dir);
                    if let Err(e) = std::process::Command::new("explorer").arg(&dir).spawn() {
                        self.notice = Some(format!("Папка не открылась: {e}"));
                    }
                }
            });
        });
        ui.add_space(4.0);
        ui.label(small("Скорость это оценка по памяти и видеокарте. Настоящая зависит от длины кода и от того, чем ещё занят компьютер.", &p));
        if stop {
            self.stop_download();
        }
        if let Some(x) = get {
            self.download(x, x.chat && x != best.1);
        }
    }

    fn update_tab(&mut self, ui: &mut Ui, c: &mut Config) {
        let p = look::pal(ui);
        look::group(ui, "", |ui| {
            if !update::installed() {
                let hint = if update::shared() { "Помощник установлен для всех пользователей, новую версию ставит администратор" } else { "Эта копия запущена без установщика и сама не обновляется" };
                look::setting(ui, &format!("Установлена версия {}", update::CURRENT), hint, |_| ());
            } else {
                let busy = matches!(self.update, State::Checking | State::Loading(..));
                let hint = match &self.update {
                    State::Idle => String::new(),
                    State::Ready(s) => format!("Версия {} скачана и проверена", s.version),
                    State::Checking => "Проверяю".into(),
                    State::Loading(v, n) => format!("Скачиваю версию {v}: {n}%"),
                    State::Latest => "Это последняя версия".into(),
                    State::Failed(e) => format!("Не получилось: {e}"),
                };
                let ready = if let State::Ready(s) = &self.update { Some(s.version.clone()) } else { None };
                look::setting(ui, &format!("Установлена версия {}", update::CURRENT), &hint, |ui| {
                    if let Some(v) = ready {
                        if look::primary(ui, icon::UPDATE, &format!("Обновить до {v}"), self.running.is_none()).clicked() {
                            let ctx = ui.ctx().clone();
                            self.install_update(&ctx);
                        }
                    } else if look::pill(ui, icon::UPDATE, "Проверить сейчас", !busy).clicked() {
                        self.sh.check_update();
                    }
                });
                look::switch(ui, "Обновлять автоматически", "Новая версия скачивается с GitHub в фоне и ставится, когда вы закроете панель. Модели остаются", &mut c.update, true);
            }
            look::setting(ui, "Что нового", "Список версий на GitHub", |ui| {
                if look::pill(ui, icon::CLOUD, "Открыть страницу", true).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(update::PAGE));
                }
            });
        });
        let _ = p;
    }

    fn samples_tab(&mut self, ui: &mut Ui, c: &mut Config) {
        let p = look::pal(ui);
        look::group(ui, "", |ui| {
            look::switch(ui, "Писать в стиле образцов", "Помощник находит в них похожие методы и показывает модели", &mut c.style, true);
            look::setting(ui, "Добавить образец", "Внешняя обработка или отчёт", |ui| {
                if look::pill(ui, icon::ADD, if self.loading > 0 { "Читаю" } else { "Загрузить .epf, .erf" }, self.loading == 0).clicked() {
                    self.pick_samples();
                }
            });
        });
        let lib = samples::library();
        look::group(ui, "Загружено", |ui| {
            for s in &lib.list {
                look::setting(ui, &s.name, &format!("{}, методов: {}", if s.report { "Отчёт" } else { "Обработка" }, s.methods()), |ui| {
                    if look::icon_button(ui, icon::CLOSE, "Убрать из образцов. Сам файл обработки останется", true).clicked()
                        && let Err(e) = samples::remove(&s.name)
                    {
                        self.notice = Some(format!("Образец не удалён: {e}"));
                    }
                });
            }
            if lib.list.is_empty() {
                look::full(ui, |ui| ui.label(small("Пока ничего не загружено", &p)));
            }
        });
        ui.add_space(4.0);
        ui.label(small("Сама модель при этом не переобучается. С локальной моделью код образцов не покидает компьютер, с Claude API похожие методы уходят вместе с вопросом. Для чтения файлов нужна установленная 1С.", &p));
    }

    fn rules_tab(&mut self, ui: &mut Ui, c: &mut Config) {
        let p = look::pal(ui);
        look::group(ui, "", |ui| {
            look::switch(ui, "Учитывать правила команды", "Они уходят модели вместе с вопросом. На дополнение кода у каретки не влияют", &mut c.rules, true);
            look::full(ui, |ui| {
                ui.label("Файл правил");
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if look::pill(ui, icon::FOLDER, "Выбрать", true).clicked()
                            && let Some(f) = rfd::FileDialog::new().set_title("Файл с правилами команды").add_filter("Текст", &["md", "txt"]).pick_file()
                        {
                            c.rules_file = f.to_string_lossy().into_owned();
                        }
                        look::field(ui, &mut c.rules_file, "Свой файл на этом компьютере");
                    });
                });
                ui.label(small("Чтобы правила были общими, положите файл в сетевую папку и укажите его у каждого разработчика.", &p));
            });
        });
        let path = rules::path(c);
        if self.settings.rules.as_ref().is_none_or(|s| s.path != path) {
            let (text, error) = match rules::read(c) {
                Ok(t) => (t.unwrap_or_default(), None),
                Err(e) => (String::new(), Some(e)),
            };
            self.settings.rules = Some(Sheet { path, saved: text.clone(), text, error });
        }
        let Some(s) = &mut self.settings.rules else { return };
        look::group(ui, "Текст правил", |ui| {
            look::full(ui, |ui| {
                if let Some(e) = &s.error {
                    ui.label(RichText::new(e).color(p.error));
                }
                ui.add_enabled(c.rules, egui::TextEdit::multiline(&mut s.text).desired_rows(12).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8)).background_color(p.bg).hint_text(RichText::new("Пишите обычными словами: префиксы имён, что запрещено, как оформлять код").color(p.muted)));
                ui.horizontal(|ui| {
                    let changed = s.text != s.saved;
                    if look::primary(ui, icon::CHECK, if changed { "Сохранить" } else { "Сохранено" }, changed).clicked() {
                        match rules::write(c, &s.text) {
                            Ok(()) => (s.saved, s.error) = (s.text.clone(), None),
                            Err(e) => s.error = Some(e),
                        }
                    }
                    if s.text.trim().is_empty() && look::pill(ui, icon::EDIT, "Начать с образца", true).clicked() {
                        s.text = rules::SAMPLE.into();
                    }
                    if changed && !s.saved.is_empty() && look::quiet_button(ui, icon::UNDO, "Вернуть сохранённое").clicked() {
                        s.text = s.saved.clone();
                    }
                });
                let n = s.text.trim().chars().count();
                if c.backend == Backend::Local && n > rules::LOCAL {
                    ui.label(RichText::new(format!("Локальная модель увидит первые {} знаков из {n}. Самое важное поставьте в начало.", rules::LOCAL)).color(p.error));
                } else if n > 0 {
                    ui.label(small(format!("Знаков: {n}"), &p));
                }
            });
        });
    }

    fn project_tab(&mut self, ui: &mut Ui, c: &mut Config) {
        let p = look::pal(ui);
        look::group(ui, "", |ui| {
            look::full(ui, |ui| {
                ui.label("Папка с выгрузкой конфигурации");
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if look::pill(ui, icon::FOLDER, "Выбрать", true).clicked() {
                            self.pick_folder();
                        }
                        look::field(ui, &mut c.project_dir, "C:\\Выгрузка\\ERP");
                    });
                });
            });
            let dir = c.project_dir.trim();
            let bad = |ui: &mut Ui, t: &str| look::full(ui, |ui| drop(ui.label(RichText::new(t).color(p.error))));
            if dir.is_empty() {
                look::full(ui, |ui| ui.label(small("Папка не указана. С ней модель будет знать реквизиты ваших объектов и процедуры общих модулей.", &p)));
            } else if !Path::new(dir).is_dir() {
                bad(ui, "Папка не найдена");
            } else if !Path::new(dir).join("Configuration.xml").is_file() {
                bad(ui, "В папке нет Configuration.xml: похоже, это не выгрузка конфигурации");
            } else {
                // Указатель большой конфигурации строится несколько секунд, поэтому не в этом потоке.
                match project::ready(Path::new(dir)) {
                    Some(i) => look::setting(ui, &format!("{}, объектов: {}", i.config, i.objects.len()), &i.counts(), |ui| {
                        if look::pill(ui, icon::UPDATE, "Прочитать заново", true).clicked() {
                            project::forget();
                        }
                    }),
                    None => {
                        look::full(ui, |ui| ui.label(small("Читаю состав конфигурации", &p)));
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
                    }
                }
            }
        });
        look::group(ui, "Как выгрузить", |ui| look::full(ui, |ui| {
            ui.label("В конфигураторе: меню «Конфигурация», «Выгрузить конфигурацию в файлы».");
            ui.label(small("Помощник только читает файлы. После изменений в конфигурации выгрузку нужно повторить.", &p));
        }));
    }
}

/// Мониторы в том порядке, в каком они стоят на столе. `now`: где конфигуратор и где помощник.
fn screen_map(ui: &mut Ui, c: &mut Config, list: &[crate::win::Screen], now: (usize, usize)) {
    let p = look::pal(ui);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 112.0), egui::Sense::hover());
    let edge = |f: fn(&crate::win::Screen) -> i32| (list.iter().map(f).min().unwrap_or(0) as f32, list.iter().map(f).max().unwrap_or(1) as f32);
    let (left, right, top, bottom) = (edge(|s| s.all.left).0, edge(|s| s.all.right).1, edge(|s| s.all.top).0, edge(|s| s.all.bottom).1);
    let k = (rect.width() / (right - left)).min(rect.height() / (bottom - top));
    let from = egui::pos2(rect.left(), rect.center().y - (bottom - top) * k / 2.0);
    for (i, s) in list.iter().enumerate() {
        let at = |x: i32, y: i32| from + egui::vec2((x as f32 - left) * k, (y as f32 - top) * k);
        let r = egui::Rect::from_min_max(at(s.all.left, s.all.top), at(s.all.right, s.all.bottom)).shrink(2.0);
        let (what, mine) = if i == now.0 { ("1С", false) } else if i == now.1 { ("Помощник", true) } else { ("Свободен", false) };
        let hit = ui.interact(r, ui.scope_id().with(("screen", i)), egui::Sense::click());
        let (fill, ink) = look::accent(c.accent);
        let line = if hit.hovered() || hit.has_focus() { p.ink } else { p.line };
        ui.painter().rect(r, 6.0, if mine { fill } else { p.raised }, egui::Stroke::new(1.0, line), egui::StrokeKind::Inside);
        let ink = if mine { ink } else if i == now.0 { p.ink } else { p.muted };
        ui.painter().text(r.center() - egui::vec2(0.0, 7.0), egui::Align2::CENTER_CENTER, what, FontId::proportional(13.0), ink);
        ui.painter().text(r.center() + egui::vec2(0.0, 9.0), egui::Align2::CENTER_CENTER, format!("{}×{}", s.all.right - s.all.left, s.all.bottom - s.all.top), FontId::proportional(11.0), ink);
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Монитор {}: {what}", i + 1)));
        if hit.on_hover_text(if s.main { "Основной монитор Windows" } else { "Дополнительный монитор" }).clicked() {
            let (h, a) = if i == now.0 || i == now.1 { (now.1, now.0) } else { (now.0, i) };
            (c.host_screen, c.panel_screen) = (list[h].name.clone(), list[a].name.clone());
        }
    }
}

fn view_tab(ui: &mut Ui, c: &mut Config) {
    let p = look::pal(ui);
    look::group(ui, "", |ui| {
        look::setting(ui, "Тема", "Цвета редактора кода выбираются в самом редакторе", |ui| look::segmented(ui, &mut c.theme, &[(Theme::System, "Системная"), (Theme::Light, "Светлая"), (Theme::Dark, "Тёмная")]));
        look::setting(ui, "Цвет кнопок", look::ACCENTS.iter().find(|a| a.0 == c.accent).map_or("", |a| a.1), |ui| {
            for (a, name) in look::ACCENTS.into_iter().rev() {
                let (rect, r) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), Sense::click());
                let (fill, ink) = look::accent(a);
                ui.painter().circle_filled(rect.center(), 11.0, fill);
                if c.accent == a || r.has_focus() {
                    ui.painter().circle_stroke(rect.center(), 14.0, egui::Stroke::new(2.0, if c.accent == a { p.ink } else { p.muted }));
                }
                if c.accent == a {
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon::CHECK, FontId::new(11.0, look::icons()), ink);
                }
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, c.accent == a, name));
                if r.on_hover_text(name).clicked() {
                    c.accent = a;
                }
            }
        });
        for (name, hint, v) in [("Буквы в чате", "Вопросы, ответы и поле ввода", &mut c.chat_font), ("Буквы в коде", "Редактор кода и запросов", &mut c.code_font)] {
            look::setting(ui, name, hint, |ui| {
                if look::icon_button(ui, icon::ADD, "Крупнее", *v < config::FONTS.1).clicked() {
                    *v += 1;
                }
                ui.add_sized([34.0, 28.0], egui::Label::new(v.to_string()));
                if look::icon_button(ui, icon::MINUS, "Мельче", *v > config::FONTS.0).clicked() {
                    *v -= 1;
                }
                if *v != 14 && look::quiet_button(ui, icon::UNDO, "Обычные").clicked() {
                    *v = 14;
                }
            });
        }
        let screens = crate::win::screens();
        let hint = match c.dock {
            DockMode::Beside => "Конфигуратор сужается, панель не закрывает код. При выходе размер вернётся",
            DockMode::Screens if screens.len() > 1 => "Конфигуратор на одном мониторе, помощник на другом. Каждый занимает свой экран целиком",
            DockMode::Screens => "Второй монитор не подключён, пока помощник стоит рядом с конфигуратором",
            DockMode::Free => "Обычное окно: двигайте его за заголовок и меняйте размер за края, в том числе на другом мониторе",
            DockMode::Inside => "Размер конфигуратора не меняется, панель закрывает его правую часть",
        };
        let mut places = vec![(DockMode::Beside, "Рядом"), (DockMode::Inside, "Поверх"), (DockMode::Free, "Отдельно")];
        if screens.len() > 1 || c.dock == DockMode::Screens {
            places.push((DockMode::Screens, "2 экрана"));
        }
        look::setting(ui, "Место панели", hint, |ui| look::segmented(ui, &mut c.dock, &places));
        if c.dock == DockMode::Screens
            && let Some(now) = crate::win::pair(&screens, &c.host_screen, &c.panel_screen)
        {
            let hint = if screens.len() > 2 { "Щелчок по пустому монитору переносит туда помощника, по занятому меняет их местами" } else { "Щёлкните по монитору, чтобы поменять их местами" };
            look::full(ui, |ui| {
                screen_map(ui, c, &screens, now);
                ui.label(small(hint, &p));
            });
        }
    });
    look::group(ui, "", |ui| {
        look::switch(ui, "Говорить об ошибках", "Короткая фраза, когда что-то не получилось: код с ошибкой, модель не ответила, база закрыта", &mut c.voice, true);
        look::setting(ui, "Как это звучит", "Громкость меняется в микшере Windows", |ui| {
            if look::pill(ui, icon::PLAY, "Прослушать", true).clicked() {
                crate::voice::play(crate::voice::Phrase::Code);
            }
        });
    });
    look::group(ui, "История разговоров", |ui| {
        look::switch(ui, "Сохранять разговоры", "Они лежат только на этом компьютере. Открыть прошлый можно кнопкой с часами над чатом", &mut c.history, true);
        look::setting(ui, "Папка с разговорами", "Здесь их можно скопировать или удалить все сразу", |ui| {
            if look::pill(ui, icon::FOLDER, "Открыть папку", true).clicked() {
                let dir = crate::app::history::folder();
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer").arg(&dir).spawn();
            }
        });
    });
    ui.add_space(4.0);
    ui.label(small("Ширина меняется мышью за левый край панели. Пока конфигуратор закрыт, панель всегда стоит отдельным окном.", &p));
}

fn keys_tab(ui: &mut Ui, c: &mut Config) {
    let p = look::pal(ui);
    let list = |ui: &mut Ui, keys: &[(&str, &str)]| {
        for (k, what) in keys {
            look::setting(ui, what, "", |ui| {
                let g = ui.painter().layout_no_wrap((*k).to_owned(), FontId::monospace(12.5), p.ink);
                let (rect, _) = ui.allocate_exact_size(g.size() + egui::vec2(18.0, 8.0), Sense::hover());
                ui.painter().rect_filled(rect, 6.0, p.raised);
                ui.painter().galley(rect.center() - g.size() / 2.0, g, p.ink);
            });
        }
    };
    look::group(ui, "В конфигураторе", |ui| {
        look::switch(ui, "Меню по Ctrl и правой кнопке мыши", "Меню помощника в редакторе модуля", &mut c.menu, true);
        list(ui, &[("Alt + \\", "Дополнить код у каретки"), ("Tab", "Вставить подсказку"), ("Esc", "Закрыть подсказку"), ("Alt + Q", "Перейти в чат"), ("Ctrl + Z", "Отменить вставку в модуле")]);
    });
    look::group(ui, "В панели", |ui| {
        list(ui, &[("Enter", "Отправить вопрос"), ("Shift + Enter", "Новая строка"), ("↑", "Вернуть прошлый вопрос в пустое поле"), ("Ctrl + Shift + P", "Найти действие, метод или объект"), ("Ctrl + I", "Изменить код с помощником"), ("Ctrl + PgUp / PgDn", "Соседняя вкладка кода"), ("Ctrl + Enter", "Выполнить код или запрос в базе"), ("Ctrl + F1", "Справка по слову под курсором"), ("Ctrl + Alt + P", "Список методов")]);
    });
}
