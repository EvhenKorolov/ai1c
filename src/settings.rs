//! Окно настроек. Отдельное окно Windows, чтобы не закрывать чат и код.
use crate::app::{App, TITLE};
use crate::config::{Backend, Config, DockMode, Theme};
use crate::look::{self, icon, small};
use crate::{ai, bsl, engine, win};
use eframe::egui::{self, FontId, Frame, Margin, RichText, Ui};
use std::path::Path;

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Model,
    Project,
    View,
    Keys,
}

const TABS: [(Tab, &str, &str); 4] = [
    (Tab::Model, icon::DEVICE, "Модель"),
    (Tab::Project, icon::FOLDER, "Конфигурация"),
    (Tab::View, icon::PALETTE, "Вид"),
    (Tab::Keys, icon::KEYBOARD, "Клавиши"),
];
const SIZE: egui::Vec2 = egui::vec2(640.0, 600.0);

pub struct Window {
    pub open: bool,
    tab: Tab,
    pos: Option<egui::Pos2>,
}

impl Default for Window {
    fn default() -> Self {
        Self { open: false, tab: Tab::Model, pos: None }
    }
}

fn id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("settings")
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(FontId::new(18.0, look::bold())));
    ui.add_space(6.0);
}
fn caption(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).font(FontId::new(13.0, look::bold())));
}

impl App {
    pub fn open_settings(&mut self, ctx: &egui::Context) {
        self.models = engine::models();
        if self.settings.open {
            // Окно могло уйти под конфигуратор.
            ctx.send_viewport_cmd_to(id(), egui::ViewportCommand::Focus);
            return;
        }
        // Слева от панели, над серединой конфигуратора.
        self.settings.pos = win::own_window(TITLE).map(|w| {
            let (k, r, work) = (ctx.pixels_per_point(), w.rect(), win::work_area(w));
            let (left, top) = (work.left as f32 / k, work.top as f32 / k);
            let (right, bottom) = (work.right as f32 / k, work.bottom as f32 / k);
            // 40 точек запаса на заголовок окна.
            egui::pos2(
                (r.left as f32 / k - SIZE.x - 40.0).min(right - SIZE.x).max(left + 20.0),
                (r.top as f32 / k + 90.0).min(bottom - SIZE.y - 40.0).max(top),
            )
        });
        self.settings.open = true;
    }

    pub fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings.open {
            return;
        }
        let mut b = egui::ViewportBuilder::default()
            .with_title("Настройки AI-помощника")
            .with_inner_size(SIZE)
            .with_min_inner_size([520.0, 400.0])
            .with_maximize_button(false)
            .with_icon(look::window_icon());
        if let Some(p) = self.settings.pos {
            b = b.with_position(p);
        }
        ctx.show_viewport_immediate(id(), b, |ui, _| {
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
        egui::Panel::left("nav").resizable(false).exact_size(168.0).frame(Frame::new().fill(p.surface).inner_margin(Margin::same(10))).show(ui, |ui| {
            for (tab, i, name) in TABS {
                let on = self.settings.tab == tab;
                let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
                if on || r.hovered() || r.has_focus() {
                    ui.painter().rect_filled(rect, 7.0, if on { p.raised } else { p.bg });
                }
                let mut line = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(10.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
                line.add(egui::Label::new(look::glyph(i, 14.0, if on { p.ink } else { p.muted })).selectable(false));
                line.add(egui::Label::new(RichText::new(name).color(if on { p.ink } else { p.muted })).selectable(false));
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                if r.clicked() {
                    self.settings.tab = tab;
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| ui.label(small(format!("Версия {}", env!("CARGO_PKG_VERSION")), &p)));
        });
        egui::CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(Margin::symmetric(22, 18))).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.settings.tab {
                Tab::Model => self.model_tab(ui, &mut c),
                Tab::Project => self.project_tab(ui, &mut c),
                Tab::View => {
                    title(ui, "Вид");
                    caption(ui, "Тема");
                    look::segmented(ui, &mut c.theme, &[(Theme::System, "Как в Windows"), (Theme::Light, "Светлая"), (Theme::Dark, "Тёмная")]);
                    caption(ui, "Положение панели");
                    look::segmented(ui, &mut c.dock, &[(DockMode::Beside, "Рядом с редактором"), (DockMode::Inside, "Поверх окна")]);
                    ui.label(small(
                        match c.dock {
                            DockMode::Beside => "Конфигуратор сужается, панель не закрывает код. При выходе размер вернётся.",
                            DockMode::Inside => "Размер конфигуратора не меняется, панель закрывает его правую часть.",
                        },
                        &p,
                    ));
                    ui.label(small("Ширина меняется мышью за левый край панели.", &p));
                }
                Tab::Keys => {
                    title(ui, "Клавиши");
                    egui::Grid::new("keys").num_columns(2).spacing([24.0, 10.0]).show(ui, |ui| {
                        for (k, what) in [
                            ("Alt + \\", "Дополнить код у каретки"),
                            ("Tab", "Вставить подсказку"),
                            ("Esc", "Закрыть подсказку"),
                            ("Alt + Q", "Перейти в чат"),
                            ("Enter", "Отправить вопрос"),
                            ("Shift + Enter", "Новая строка"),
                            ("Ctrl + Z", "Отменить вставку в модуле"),
                        ] {
                            Frame::new().fill(p.raised).corner_radius(5.0).inner_margin(Margin::symmetric(8, 3)).show(ui, |ui| ui.label(RichText::new(k).monospace().size(12.5)));
                            ui.label(what);
                            ui.end_row();
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(small("Alt + \\, Alt + Q, Tab и Esc действуют, только пока активен конфигуратор.", &p));
                }
            });
        });
        if c != before {
            self.apply(ui.ctx(), c);
        }
    }

    fn model_tab(&mut self, ui: &mut Ui, c: &mut Config) {
        let p = look::pal(ui);
        title(ui, "Модель");
        let idle = self.running.is_none();
        for (b, i, name, text) in [
            (Backend::Local, icon::DEVICE, "На этом компьютере", "Код никуда не отправляется, интернет не нужен. Медленнее и чаще ошибается."),
            (Backend::Claude, icon::CLOUD, "Claude API", "Точнее и быстрее. Приложенный код уходит в интернет, нужен доступ к API."),
        ] {
            if look::row_button(ui, i, name, text, c.backend == b, idle).clicked() {
                c.backend = b;
            }
        }
        if !idle {
            ui.label(small("Переключить можно, когда модель закончит отвечать.", &p));
        }
        let local = c.backend == Backend::Local;
        let fields = if local { [&mut c.local_chat, &mut c.local_completion] } else { [&mut c.chat_model, &mut c.completion_model] };
        for ((name, hint), value) in [("Чат", "Отвечает на вопросы и правит код"), ("Дополнение", "Подсказки по Alt + \\. Важна скорость")].into_iter().zip(fields) {
            caption(ui, name);
            if local {
                egui::ComboBox::from_id_salt(name).width(ui.available_width().min(360.0)).truncate().selected_text(look::model_name(value)).show_ui(ui, |ui| {
                    for m in &self.models {
                        ui.selectable_value(value, m.clone(), look::model_name(m)).on_hover_text(m);
                    }
                    if self.models.is_empty() {
                        ui.label(small("В папке models нет файлов .gguf", &p));
                    }
                });
            } else {
                ui.add(egui::TextEdit::singleline(value).desired_width(360.0).margin(Margin::symmetric(8, 6)));
            }
            ui.label(small(hint, &p));
        }
        caption(ui, "Проверка ответов");
        let there = bsl::installed();
        ui.add_enabled(there, egui::Checkbox::new(&mut c.check, "Проверять код и исправлять ошибки"));
        ui.label(small(
            if there {
                "BSL Language Server ищет ошибки, модель исправляет их сразу после ответа. Занимает до 550 МБ памяти."
            } else {
                "Рядом с программой нет папки bsl-language-server."
            },
            &p,
        ));
        if local {
            ui.add_space(8.0);
            ui.checkbox(&mut c.gpu, "Использовать видеокарту или видеоядро");
            let dir = engine::home().join("models");
            ui.horizontal(|ui| {
                if look::quiet_button(ui, icon::FOLDER, "Открыть папку с моделями").clicked()
                    && let Err(e) = std::process::Command::new("explorer").arg(&dir).spawn()
                {
                    self.notice = Some(format!("Папка не открылась: {e}"));
                }
            });
        } else if let Err(e) = ai::client() {
            ui.add_space(8.0);
            ui.label(RichText::new(e).color(p.error));
        }
    }

    fn project_tab(&mut self, ui: &mut Ui, c: &mut Config) {
        let p = look::pal(ui);
        title(ui, "Конфигурация");
        ui.label("Укажите папку с выгрузкой, и модель будет знать реквизиты ваших объектов и процедуры общих модулей.");
        caption(ui, "Папка с выгрузкой");
        ui.horizontal(|ui| {
            let w = ui.available_width() - 110.0;
            ui.add(egui::TextEdit::singleline(&mut c.project_dir).desired_width(w).margin(Margin::symmetric(8, 6)).hint_text("C:\\Выгрузка\\ERP"));
            if look::pill(ui, icon::FOLDER, "Выбрать", true).clicked() {
                self.pick_folder();
            }
        });
        let dir = c.project_dir.trim();
        if dir.is_empty() {
            ui.label(small("Папка не указана.", &p));
        } else if !Path::new(dir).is_dir() {
            ui.label(RichText::new("Папка не найдена").small().color(p.error));
        } else if !Path::new(dir).join("Configuration.xml").is_file() {
            ui.label(RichText::new("В папке нет Configuration.xml: похоже, это не выгрузка конфигурации").small().color(p.error));
        } else {
            ui.label(RichText::new("Выгрузка найдена").small().color(p.ok));
        }
        caption(ui, "Как выгрузить");
        ui.label("В конфигураторе: меню «Конфигурация», «Выгрузить конфигурацию в файлы».");
        ui.label(small("Помощник только читает файлы. После изменений в конфигурации выгрузку нужно повторить.", &p));
    }
}
