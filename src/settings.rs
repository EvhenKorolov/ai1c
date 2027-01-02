//! Окно настроек. Отдельное окно Windows, чтобы не закрывать чат и код.
use crate::app::{App, TITLE};
use crate::config::{Backend, Config, DockMode, Theme};
use crate::fetch::Step;
use crate::hw::{self, Fit};
use crate::platform::Brand;
use crate::look::{self, FIELD, icon, small};
use crate::update::{self, State};
use crate::{ai, bsl, config, engine, patch, project, rules, samples, screens, secret, server, start, win};
use eframe::egui::{self, FontId, Frame, Margin, RichText, Sense, Ui};
use std::path::Path;

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Model,
    Start,
    Project,
    Samples,
    Rules,
    Commands,
    Edits,
    View,
    Keys,
    Update,
}

const TABS: [(Tab, &str, &str, &str); 10] = [
    (Tab::Model, icon::DEVICE, "Модели", "Кто отвечает на вопросы и что потянет этот компьютер"),
    (Tab::Start, icon::PLAY, "Запуск", "Как открываются помощник и конфигуратор 1С"),
    (Tab::Project, icon::FOLDER, "Конфигурация", "Объекты, реквизиты и методы вашей базы для подсказок и ответов"),
    (Tab::Samples, icon::LIBRARY, "Образцы", "Ваши обработки и отчёты как пример стиля"),
    (Tab::Rules, icon::DOCUMENT, "Правила", "Стандарты команды: модель соблюдает их в каждом ответе и правке"),
    (Tab::Commands, icon::CHAT, "Команды", "Свои команды для поля ввода: наберите / и имя"),
    (Tab::Edits, icon::EDIT, "Правки", "Комментарии у изменённого кода"),
    (Tab::View, icon::PALETTE, "Вид", "Оформление и место панели"),
    (Tab::Keys, icon::KEYBOARD, "Клавиши", "Сочетания в конфигураторе и в панели"),
    (Tab::Update, icon::UPDATE, "Обновления", "Новые версии помощника"),
];
const SIZE: egui::Vec2 = egui::vec2(900.0, 724.0);
/// Высота своей шапки окна.
const HEAD: f32 = 44.0;
const NAME: &str = "Настройки ИИшницы 1С";

pub struct Window {
    pub open: bool,
    /// Когда открыто: первую секунду окно перерисовывается само, иначе на заднем плане оно остаётся белым.
    since: Option<std::time::Instant>,
    tab: Tab,
    pos: Option<egui::Pos2>,
    /// Каким цветом уже покрашена кайма окна и взялась ли за неё Windows.
    edge: Option<(egui::Color32, bool)>,
    /// Значок в шапке.
    logo: Option<egui::TextureHandle>,
    /// Стоит ли наблюдатель в автозапуске Windows.
    auto: bool,
    /// Стоят и 1С, и BAF.
    both: bool,
    /// Файл правил на экране: откуда он, что в нём и что записано на диске.
    rules: Option<Sheet>,
    /// Подключение к серверу модели, пока его не сохранили.
    link: Option<Link>,
    /// Чем кончился перенос настроек: получилось ли и пояснение.
    moved: Option<(bool, String)>,
}

/// Ответ сервера модели: список моделей или ошибка.
type Reply = std::sync::Arc<std::sync::Mutex<Option<Result<Vec<String>, String>>>>;

struct Link {
    url: String,
    key: String,
    /// Для какого адреса ключ уже записан.
    known: String,
    asked: Option<(String, Reply)>,
    found: Vec<String>,
    error: Option<String>,
}

struct Sheet {
    path: std::path::PathBuf,
    text: String,
    saved: String,
    error: Option<String>,
}

/// Края окна: без рамки Windows размер меняем сами. Вызывать последним, чтобы края были поверх остального.
fn edges(ui: &mut Ui) {
    use egui::{CursorIcon as C, ResizeDirection as D, pos2};
    let r = ui.ctx().viewport_rect();
    let (a, b, k, e) = (r.min, r.max, 9.0, 5.0);
    let spots = [
        (D::North, C::ResizeNorth, pos2(a.x + k, a.y), pos2(b.x - k, a.y + e)),
        (D::South, C::ResizeSouth, pos2(a.x + k, b.y - e), pos2(b.x - k, b.y)),
        (D::West, C::ResizeWest, pos2(a.x, a.y + k), pos2(a.x + e, b.y - k)),
        (D::East, C::ResizeEast, pos2(b.x - e, a.y + k), pos2(b.x, b.y - k)),
        (D::NorthWest, C::ResizeNorthWest, a, pos2(a.x + k, a.y + k)),
        (D::NorthEast, C::ResizeNorthEast, pos2(b.x - k, a.y), pos2(b.x, a.y + k)),
        (D::SouthWest, C::ResizeSouthWest, pos2(a.x, b.y - k), pos2(a.x + k, b.y)),
        (D::SouthEast, C::ResizeSouthEast, pos2(b.x - k, b.y - k), b),
    ];
    for (n, (to, cursor, a, b)) in spots.into_iter().enumerate() {
        let s = ui.interact(egui::Rect::from_min_max(a, b), ui.scope_id().with(("edge", n)), Sense::drag()).on_hover_cursor(cursor);
        if s.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(to));
        }
    }
}

impl Default for Window {
    fn default() -> Self {
        Self { open: false, since: None, tab: Tab::Model, pos: None, edge: None, logo: None, auto: false, both: false, rules: None, link: None, moved: None }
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
                    if look::pill(ui, icon::ADD, v, c.mark).on_hover_text(format!("{what}, добавить в конец шаблона")).clicked() {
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

/// Сохранить настройки в файл. None: передумали.
fn export(c: &Config) -> Option<(bool, String)> {
    let p = rfd::FileDialog::new().set_title("Сохранить настройки").set_file_name("Настройки ИИшницы.toml").add_filter("Настройки", &["toml"]).save_file()?;
    let r = rules::read(c).and_then(|t| c.export(&t.unwrap_or_default())).and_then(|t| std::fs::write(&p, t).map_err(|e| format!("Файл не записан: {e}")));
    Some(match r {
        Ok(()) => (true, "Настройки сохранены".into()),
        Err(e) => (false, e),
    })
}

fn import(c: &mut Config) -> Option<(bool, String)> {
    let p = rfd::FileDialog::new().set_title("Загрузить настройки").add_filter("Настройки", &["toml"]).pick_file()?;
    let r = std::fs::read(&p).map_err(|e| format!("Файл не прочитан: {e}")).and_then(|b| c.import(&crate::onec::decode(&b)));
    Some(match r {
        Ok((new, text)) => {
            *c = new;
            let mine = rules::read(c).ok().flatten().unwrap_or_default();
            // Свои правила не затираем: их могли писать всей командой.
            let note = if text.trim().is_empty() || text.trim() == mine.trim() {
                ""
            } else if !mine.trim().is_empty() || !c.rules_file.trim().is_empty() {
                ". Правила команды из файла не взяты: у вас уже есть свои"
            } else if let Err(e) = rules::write(c, &text) {
                return Some((false, e));
            } else {
                ", правила команды тоже"
            };
            (true, format!("Настройки загружены{note}"))
        }
        Err(e) => (false, e),
    })
}

/// Адрес, ключ и модель своего сервера.
fn server_fields(ui: &mut Ui, c: &mut Config, slot: &mut Option<Link>, rt: &tokio::runtime::Runtime, idle: bool) {
    let p = look::pal(ui);
    let l = slot.get_or_insert_with(|| {
        let o = server::origin(&c.server_url);
        let known = if secret::read(&o).is_some() { o } else { String::new() };
        Link { url: c.server_url.clone(), key: String::new(), known, asked: None, found: vec![], error: None }
    });
    look::setting(ui, "Адрес сервера", "Протокол чата OpenAI, обычно заканчивается на /v1", |ui| look::field(ui, &mut l.url, "http://localhost:11434/v1"));
    look::setting(ui, "Готовые адреса", "Если сервер стоит на этом компьютере", |ui| {
        for (name, url) in server::PRESETS {
            if look::pill(ui, icon::DEVICE, name, idle).clicked() {
                l.url = url.into();
            }
        }
    });
    let url = server::tidy(&l.url);
    let at = url.as_ref().map(|u| server::origin(u)).unwrap_or_default();
    let saved = !at.is_empty() && l.known == at;
    look::setting(ui, "Ключ доступа", "Своему серверу обычно не нужен. Windows хранит его зашифрованным", |ui| {
        ui.add(egui::TextEdit::singleline(&mut l.key).password(true).desired_width(if saved { FIELD - 40.0 } else { FIELD }).margin(Margin::symmetric(10, 7)).background_color(look::pal(ui).bg).hint_text(if saved { "Сохранён" } else { "Без ключа" }));
        if saved && look::icon_button(ui, icon::CLOSE, "Удалить сохранённый ключ", idle).clicked() {
            l.error = secret::write("", "").err();
            l.known.clear();
        }
    });
    let done = l.asked.as_ref().and_then(|(u, r)| Some((u.clone(), r.lock().unwrap().take()?)));
    if let Some((u, r)) = done {
        l.asked = None;
        match r {
            Ok(list) => {
                // Адрес и ключ начинают работать только после удачной проверки.
                let o = server::origin(&u);
                let kept = if l.key.trim().is_empty() { Ok(()) } else { secret::write(&o, l.key.trim()).map(|()| { l.known = o; l.key.clear(); }) };
                l.error = kept.err().or_else(|| list.is_empty().then(|| "Сервер отвечает, но моделей на нём нет".into()));
                if !list.contains(&c.server_model) {
                    c.server_model = list.first().cloned().unwrap_or_default();
                }
                (c.server_url, l.url, l.found) = (u.clone(), u, list);
            }
            Err(e) => l.error = Some(e),
        }
    }
    let busy = l.asked.is_some();
    look::setting(ui, "Подключение", &if c.server_url.is_empty() { "Проверит адрес и ключ и покажет модели".to_owned() } else { format!("Подключено: {}", c.server_url) }, |ui| {
        if look::primary(ui, icon::CHECK, if busy { "Проверяю" } else { "Подключить" }, idle && !busy && !l.url.trim().is_empty()).clicked() {
            match &url {
                Err(e) => l.error = Some(e.clone()),
                Ok(u) => {
                    let (u, reply, ctx) = (u.clone(), Reply::default(), ui.ctx().clone());
                    let key = if l.key.trim().is_empty() { secret::read(&server::origin(&u)).unwrap_or_default() } else { l.key.trim().to_owned() };
                    l.asked = Some((u.clone(), reply.clone()));
                    l.error = None;
                    rt.spawn(async move {
                        let r = server::models(&u, &key).await;
                        *reply.lock().unwrap() = Some(r);
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    });
                }
            }
        }
    });
    if busy {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    if let Some(e) = &l.error {
        look::full(ui, |ui| ui.label(RichText::new(e).color(p.error)));
    }
    let open = url.as_ref().is_ok_and(|u| u.starts_with("http://") && !server::near(u));
    if open {
        look::full(ui, |ui| ui.label(RichText::new("Адрес без https: код и ключ пойдут по сети незашифрованными. Так можно только внутри своей сети.").color(p.error)));
    }
    if c.server_url.is_empty() {
        return;
    }
    look::setting(ui, "Модель для чата", "Отвечает на вопросы и правит код", |ui| {
        ui.spacing_mut().interact_size.y = 32.0;
        ui.add_enabled_ui(idle, |ui| {
            egui::ComboBox::from_id_salt("server model").width(FIELD - 8.0).truncate().selected_text(if c.server_model.is_empty() { "Не выбрана" } else { &c.server_model }).show_ui(ui, |ui| {
                for m in &l.found {
                    ui.selectable_value(&mut c.server_model, m.clone(), m);
                }
                if l.found.is_empty() {
                    ui.label(small("Нажмите «Подключить», чтобы увидеть список", &p));
                }
            });
        });
    });
    look::setting(ui, "Память модели", "Сколько токенов она помещает. Больше, чем настроено на сервере, не ставьте: начало вопроса пропадёт", |ui| {
        look::segmented(ui, &mut c.server_ctx, &[(8192, "8 тыс."), (16_384, "16 тыс."), (32_768, "32 тыс."), (131_072, "128 тыс.")]);
    });
}

/// Свои команды для поля ввода.
fn commands_tab(ui: &mut Ui, c: &mut Config) {
    let p = look::pal(ui);
    let (mut drop, all) = (None, c.commands.iter().map(|m| m.name.to_lowercase()).collect::<Vec<_>>());
    for (i, m) in c.commands.iter_mut().enumerate() {
        ui.push_id(i, |ui| look::group(ui, &if m.name.is_empty() { "Новая команда".to_owned() } else { format!("/{}", m.name) }, |ui| {
            look::setting(ui, "Имя", "Одно слово, его пишут после /", |ui| {
                if look::field(ui, &mut m.name, "тесты").changed() {
                    m.name = m.name.chars().filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-')).take(30).collect::<String>().to_lowercase();
                }
            });
            let low = m.name.to_lowercase();
            let clash = if BUILT_IN.contains(&low.as_str()) { "Такая команда уже есть в помощнике, ваша работать не будет" } else if !low.is_empty() && all[..i].contains(&low) { "Команда с таким именем уже есть выше" } else { "" };
            if !clash.is_empty() {
                look::full(ui, |ui| ui.label(RichText::new(clash).color(p.error)));
            }
            look::setting(ui, "Пояснение", "Видно в списке команд", |ui| look::field(ui, &mut m.about, "Написать тесты к методу"));
            look::full(ui, |ui| {
                ui.label("Что просить у модели");
                ui.add(egui::TextEdit::multiline(&mut m.text).desired_rows(4).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8)).background_color(p.bg).hint_text(RichText::new("Напиши тесты к методу из {code}. Особое внимание: {query}").color(p.muted)));
                ui.horizontal_wrapped(|ui| {
                    for (v, what) in [("{code}", "приложить код из редактора или конфигуратора"), ("{query}", "слова, которые вы напишете после команды"), ("{diagnostics}", "замечания проверки открытого кода")] {
                        if look::pill(ui, icon::ADD, v, true).on_hover_text(what).clicked() {
                            m.text.push_str(&format!("{}{v}", if m.text.is_empty() || m.text.ends_with([' ', '\n']) { "" } else { " " }));
                        }
                    }
                });
            });
            look::switch(ui, "Ответ меняет код", "Предложит правки в редакторе вместо пояснения в чате", &mut m.edit, true);
            look::setting(ui, "", "", |ui| {
                if look::pill(ui, icon::CLOSE, "Удалить команду", true).clicked() {
                    drop = Some(i);
                }
            });
        }));
    }
    if let Some(i) = drop {
        c.commands.remove(i);
    }
    ui.add_space(4.0);
    if look::primary(ui, icon::ADD, "Добавить команду", c.commands.len() < 50).clicked() {
        c.commands.push(config::Command::default());
    }
    ui.add_space(8.0);
    ui.label(small(format!("Уже есть: /{}.", BUILT_IN.join(", /")), &p));
}

/// Имена команд со страницы, их занять нельзя.
const BUILT_IN: [&str; 14] = ["объясни", "ошибки", "улучши", "описание", "запрос", "ревью", "стандарты", "исправь", "найти", "где", "объект", "справка", "проверка", "новый"];

#[cfg(test)]
mod tests {
    #[test]
    fn knows_page_commands() {
        let js = include_str!("../assets/editor/slash.js");
        for n in super::BUILT_IN {
            assert!(js.contains(&format!("'{n}'")), "{n}");
        }
    }
}

impl App {
    pub fn open_settings(&mut self, ctx: &egui::Context) {
        self.models = engine::models();
        self.settings.auto = start::registered();
        self.settings.both = crate::platform::both();
        if self.settings.open {
            // Окно могло уйти под конфигуратор или остаться свёрнутым.
            ctx.send_viewport_cmd_to(id(), egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(id(), egui::ViewportCommand::Focus);
            return;
        }
        // По середине экрана, на котором стоит панель.
        self.settings.pos = win::own_window(TITLE).map(|w| {
            let (k, work) = (ctx.pixels_per_point(), win::work_area(w));
            let (left, top) = (work.left as f32 / k, work.top as f32 / k);
            let (w, h) = ((work.right - work.left) as f32 / k, (work.bottom - work.top) as f32 / k);
            egui::pos2(left + ((w - SIZE.x) / 2.0).max(0.0), top + ((h - SIZE.y) / 2.0).max(0.0))
        });
        self.settings.edge = None;
        (self.settings.rules, self.settings.link, self.settings.moved) = (None, None, None);
        self.settings.since = Some(std::time::Instant::now());
        self.settings.open = true;
    }

    pub fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings.open {
            return;
        }
        if self.settings.since.is_some_and(|t| t.elapsed().as_millis() < 1000) {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        let mut b = egui::ViewportBuilder::default()
            .with_title(NAME)
            .with_inner_size(SIZE)
            .with_min_inner_size([720.0, 500.0])
            // Шапка и края свои, см. head и edges.
            .with_decorations(false)
            .with_icon(look::window_icon());
        if let Some(p) = self.settings.pos {
            b = b.with_position(p);
        }
        ctx.show_viewport_immediate(id(), b, |ui, _| {
            let line = look::pal(ui).line;
            if self.settings.edge.is_none_or(|e| e.0 != line)
                && let Some(w) = win::own_window(NAME)
            {
                win::round_corners(w, true);
                self.settings.edge = Some((line, win::edge_color(w, [line.r(), line.g(), line.b()])));
            }
            self.head(ui);
            self.settings_ui(ui);
            if !ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
                edges(ui);
                if self.settings.edge.is_some_and(|e| !e.1) {
                    ui.painter().rect_stroke(ui.ctx().viewport_rect(), 0.0, egui::Stroke::new(1.0, line), egui::StrokeKind::Inside);
                }
            }
            if ui.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                self.settings.open = false;
            }
        });
    }

    /// Шапка окна: за неё окно перетаскивают, двойной щелчок разворачивает.
    fn head(&mut self, ui: &mut Ui) {
        use egui::ViewportCommand as Cmd;
        let p = look::pal(ui);
        let (big, focused) = ui.input(|i| (i.viewport().maximized.unwrap_or(false), i.viewport().focused.unwrap_or(true)));
        let logo = self.settings.logo.get_or_insert_with(|| {
            let i = look::window_icon();
            ui.ctx().load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba), egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)))
        });
        let logo = egui::Image::new(&*logo).fit_to_exact_size(egui::Vec2::splat(22.0));
        egui::Panel::top("head").resizable(false).show_separator_line(false).exact_size(HEAD).frame(Frame::new().fill(p.surface)).show(ui, |ui| {
            let rect = ui.max_rect();
            let grab = ui.interact(rect, ui.scope_id().with("grab"), Sense::click_and_drag());
            if grab.double_clicked() {
                ui.ctx().send_viewport_cmd(Cmd::Maximized(!big));
            } else if grab.drag_started_by(egui::PointerButton::Primary) {
                ui.ctx().send_viewport_cmd(Cmd::StartDrag);
            }
            ui.painter().hline(rect.x_range(), rect.max.y - 0.5, egui::Stroke::new(1.0, p.line));
            logo.paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.min.x + 26.0, rect.center().y), egui::Vec2::splat(22.0)));
            let ink = if focused { p.ink } else { p.muted };
            ui.painter().text(egui::pos2(rect.min.x + 46.0, rect.center().y), egui::Align2::LEFT_CENTER, NAME, FontId::new(14.0, look::bold()), ink);
            let mut x = rect.max.x;
            for (i, tip, cmd) in [
                (icon::WIN_CLOSE, "Закрыть", Cmd::Close),
                if big { (icon::WIN_BACK, "Вернуть размер", Cmd::Maximized(false)) } else { (icon::WIN_MAX, "Развернуть", Cmd::Maximized(true)) },
                (icon::WIN_MIN, "Свернуть", Cmd::Minimized(true)),
            ] {
                let spot = egui::Rect::from_min_max(egui::pos2(x - 46.0, rect.min.y), egui::pos2(x, rect.max.y - 1.0));
                x -= 46.0;
                let r = ui.interact(spot, ui.scope_id().with(i), Sense::click());
                let close = i == icon::WIN_CLOSE;
                let hot = r.hovered() || r.has_focus();
                if hot {
                    ui.painter().rect_filled(spot, 0.0, if close { egui::Color32::from_rgb(0xC4, 0x2B, 0x1C) } else { p.raised });
                }
                let ink = if hot && close { egui::Color32::WHITE } else if hot { p.ink } else { ink };
                ui.painter().text(spot.center(), egui::Align2::CENTER_CENTER, i, FontId::new(10.0, look::icons()), ink);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                if r.on_hover_text(tip).clicked() {
                    if close {
                        self.settings.open = false;
                    } else {
                        ui.ctx().send_viewport_cmd(cmd);
                    }
                }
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
                        Tab::View => view_tab(ui, &mut c, &self.sh.dock),
                        Tab::Samples => self.samples_tab(ui, &mut c),
                        Tab::Rules => self.rules_tab(ui, &mut c),
                        Tab::Commands => commands_tab(ui, &mut c),
                        Tab::Edits => edits_tab(ui, &mut c),
                        Tab::Update => self.update_tab(ui, &mut c),
                        Tab::Keys => keys_tab(ui, &mut c, &self.sh.keys.lock().unwrap()),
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
            if self.settings.both {
                look::setting(ui, "Чем открывать базы", "На компьютере есть и 1С, и BAF. «Сама» смотрит на версию у базы и на открытый конфигуратор, а без них берёт 1С", |ui| {
                    look::segmented(ui, &mut c.platform, &[(Brand::Auto, "Сама"), (Brand::Onec, "1С"), (Brand::Baf, "BAF")]);
                });
            }
        });
        let p = look::pal(ui);
        look::group(ui, "Конфигуратор на сервере", |ui| {
            let kit = crate::far::kit();
            let mut on = c.rdp;
            if look::switch(ui, "Работать с Конфигуратором через RDP", "Код читается и вставляется в сеансе удалённого рабочего стола, а редактор и модели работают здесь. Действует с нового подключения к серверу", &mut on, kit.is_some() || c.rdp) {
                match crate::far::set_client(on) {
                    Ok(()) if on => self.sh.listen_far(),
                    Ok(()) => {
                        crate::far::stop();
                        *self.sh.far.lock().unwrap() = None;
                    }
                    Err(e) => {
                        self.notice = Some(e);
                        on = c.rdp;
                    }
                }
                c.rdp = on;
            }
            if let Some(d) = kit.filter(|_| c.rdp) {
                look::setting(ui, "Агент для сервера", "Скопируйте ai1c-agent.exe на сервер и запустите там, в своём сеансе. Права администратора не нужны", |ui| {
                    if look::pill(ui, icon::FOLDER, "Показать файл", true).clicked() {
                        win::reveal(&d.join("ai1c-agent.exe"));
                    }
                });
                let (names, bad) = crate::far::state();
                look::full(ui, |ui| match bad {
                    Some(e) => ui.label(RichText::new(format!("Связь не открыта: {e}")).color(p.error)),
                    None if names.is_empty() => ui.label(small("Серверов на связи нет", &p)),
                    None => ui.label(RichText::new(format!("На связи: {}", names.join(", "))).color(p.ok)),
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
            } else if c.rdp {
                look::full(ui, |ui| ui.label(RichText::new("Рядом с помощником нет папки rdp. Переустановите программу").color(p.error)));
            }
        });
        look::group(ui, "Перенос на другой компьютер", |ui| {
            look::setting(ui, "Настройки одним файлом", "Вид, правила, свои команды и адрес сервера модели. Ключи, папки и разговоры в файл не попадают", |ui| {
                if look::pill(ui, icon::DOWNLOAD, "Загрузить", self.running.is_none()).clicked() {
                    self.settings.moved = import(c);
                    self.settings.rules = None;
                }
                if look::pill(ui, icon::DOCUMENT, "Сохранить", true).clicked() {
                    self.settings.moved = export(c);
                }
            });
            if let Some((ok, t)) = &self.settings.moved {
                look::full(ui, |ui| ui.label(RichText::new(t).color(if *ok { p.ok } else { p.error })));
            }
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
        let (local, server) = (c.backend == Backend::Local, c.backend == Backend::Server);
        look::group(ui, "", |ui| {
            let hint = if !idle {
                "Переключить можно, когда модель закончит отвечать"
            } else if local {
                "Код никуда не отправляется, интернет не нужен"
            } else if c.backend == Backend::Server {
                "Ollama, LM Studio, сервер компании или облако. Код уходит по адресу, который вы укажете"
            } else {
                "Точнее и быстрее. Приложенный код уходит в интернет, нужен доступ к API"
            };
            look::setting(ui, "Где работает модель", hint, |ui| {
                ui.add_enabled_ui(idle, |ui| look::segmented(ui, &mut c.backend, &[(Backend::Local, "Компьютер"), (Backend::Claude, "Claude API"), (Backend::Server, "Свой сервер")]));
            });
            if c.backend == Backend::Server {
                server_fields(ui, c, &mut self.settings.link, &self.sh.rt, idle);
            }
            let fields = if c.backend == Backend::Server { [&mut c.server_model, &mut c.local_completion] } else if local { [&mut c.local_chat, &mut c.local_completion] } else { [&mut c.chat_model, &mut c.completion_model] };
            for ((name, hint), value) in [("Модель для чата", "Отвечает на вопросы и правит код"), ("Модель для подсказок", "Дополняет код у каретки, важна скорость")].into_iter().zip(fields) {
                // Подсказки у каретки сервер пишет, только когда своей модели для них нет.
                let own = server && name == "Модель для подсказок";
                if server && !own {
                    continue;
                }
                look::setting(ui, name, if own { "Работает на этом компьютере. Если её нет, подсказки пишет сервер" } else { hint }, |ui| {
                    if !local && !own {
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
            } else if server {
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
                if c.backend != Backend::Claude && n > rules::LOCAL {
                    ui.label(RichText::new(format!("Модель увидит первые {} знаков из {n}. Самое важное поставьте в начало.", rules::LOCAL)).color(p.error));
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
        look::group(ui, "Другие программы с AI", |ui| look::full(ui, |ui| {
            ui.label("Claude Code, Cursor, VS Code и другие могут читать эту выгрузку и справку платформы через ИИшницу по протоколу MCP: искать код, смотреть реквизиты, проверять методы.");
            ui.label(small("Файлы только читаются, сеть не используется. Но та программа отправит найденный код своей модели, поэтому подключайте её осознанно. Скопированное вставьте в её файл настроек MCP.", &p));
            if look::pill(ui, icon::CODE, "Скопировать настройку MCP", true).clicked() {
                ui.ctx().copy_text(crate::mcp::setup());
                self.notice = Some("Настройка MCP скопирована".into());
            }
        }));
        look::group(ui, "Как выгрузить", |ui| look::full(ui, |ui| {
            ui.label("В конфигураторе: меню «Конфигурация», «Выгрузить конфигурацию в файлы».");
            ui.label(small("Помощник только читает файлы. После изменений в конфигурации повторите выгрузку, помощник заметит её сам. Если база на сервере по RDP, нажмите вверху панели «Локально» или «RDP» и выберите «Выгрузить конфигурацию с сервера».", &p));
        }));
    }
}

fn view_tab(ui: &mut Ui, c: &mut Config, dock: &win::Dock) {
    let many = dock.count.load(std::sync::atomic::Ordering::SeqCst) > 1;
    let p = look::pal(ui);
    look::group(ui, "", |ui| {
        look::setting(ui, "Тема", "Готовые темы для кода и всего окна: значок палитры над редактором", |ui| look::segmented(ui, &mut c.theme, &[(Theme::System, "Системная"), (Theme::Light, "Светлая"), (Theme::Dark, "Тёмная")]));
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
        let weak = crate::hw::weak();
        let hint = match c.lite {
            config::Lite::Auto if weak.is_empty() => "Сейчас выключен: компьютер справляется. Без анимаций и теней, с редкими проверками кода".to_owned(),
            config::Lite::Auto => format!("Сейчас включён: {weak}"),
            config::Lite::On => "Без анимаций, теней и карты кода, проверки и подсказки ждут дольше".into(),
            config::Lite::Off => "Все анимации и проверки сразу, даже на слабом компьютере".into(),
        };
        look::setting(ui, "Облегчённый режим", &hint, |ui| look::segmented(ui, &mut c.lite, &[(config::Lite::Auto, "Сам"), (config::Lite::On, "Включён"), (config::Lite::Off, "Выключен")]));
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
        let hint = match c.dock {
            DockMode::Beside => "Конфигуратор сужается, панель не закрывает код. При выходе размер вернётся",
            DockMode::Free => "Обычное окно: двигайте его за заголовок и меняйте размер за края, в том числе на другом мониторе",
            DockMode::Inside => "Размер конфигуратора не меняется, панель закрывает его правую часть",
            DockMode::Screens if many => "Конфигуратор развёрнут на одном экране, помощник занимает другой. Перетащите конфигуратор, и они поменяются местами",
            DockMode::Screens => "Сейчас подключён один экран, поэтому панель стоит рядом. Когда появится второй, окна разойдутся сами",
        };
        let was = c.dock;
        look::setting(ui, "Место панели", hint, |ui| look::segmented(ui, &mut c.dock, &[(DockMode::Beside, "Рядом"), (DockMode::Inside, "Поверх"), (DockMode::Free, "Отдельно"), (DockMode::Screens, "2 экрана")]));
        if c.dock == DockMode::Screens && was != c.dock {
            c.use_screens();
        }
        if dock.split() && c.dock == DockMode::Screens {
            choose_screens(ui, c, dock);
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
    if dock.split() {
        return;
    }
    ui.add_space(4.0);
    ui.label(small("Ширина меняется мышью за левый край панели. Пока конфигуратор закрыт, панель всегда стоит отдельным окном.", &p));
}

/// Какой экран кому. Показывает, где окна стоят сейчас.
fn choose_screens(ui: &mut Ui, c: &mut Config, dock: &win::Dock) {
    let all = screens::list();
    let labels = screens::labels(&all);
    let options: Vec<(usize, &str)> = labels.iter().enumerate().map(|(i, l)| (i, l.as_str())).collect();
    let now = dock.now.lock().unwrap().clone();
    let at = |n: &str| all.iter().position(|s| s.name == n);
    let (Some(host), Some(panel)) = (at(&now.0), at(&now.1)) else { return };
    let about = |i: usize| {
        let s = &all[i];
        let size = format!("{} × {}", s.size.0, s.size.1);
        if s.main { format!("Основной экран Windows, {size}") } else { size }
    };
    let hints = (about(host), about(panel));
    let (mut h, mut p) = (host, panel);
    look::setting(ui, "Экран конфигуратора", &hints.0, |ui| ui.push_id("h", |ui| look::segmented(ui, &mut h, &options)));
    look::setting(ui, "Экран помощника", &hints.1, |ui| ui.push_id("p", |ui| look::segmented(ui, &mut p, &options)));
    if (h, p) == (host, panel) {
        return;
    }
    // Занятый экран отдаём в обмен на прежний.
    if h == p {
        if h != host { p = host } else { h = panel }
    }
    (c.host_screen, c.panel_screen) = (all[h].name.clone(), all[p].name.clone());
    dock.again.store(true, std::sync::atomic::Ordering::SeqCst);
}

fn keys_tab(ui: &mut Ui, c: &mut Config, now: &[String; 2]) {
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
        for (i, (title, value, all)) in [("Дополнить код у каретки", &mut c.key_complete, &crate::popup::COMPLETE[..]), ("Перейти в чат", &mut c.key_chat, &crate::popup::CHAT[..])].into_iter().enumerate() {
            let hint = match now[i].as_str() {
                k if k.is_empty() || k == value => String::new(),
                k => format!("{value} занимает другая программа, сейчас работает {k}"),
            };
            look::setting(ui, title, &hint, |ui| {
                egui::ComboBox::from_id_salt(title).width(150.0).selected_text(value.replace('+', " + ")).show_ui(ui, |ui| {
                    for k in all {
                        ui.selectable_value(value, (*k).to_owned(), k.replace('+', " + "));
                    }
                });
            });
        }
        list(ui, &[("Tab", "Вставить подсказку"), ("Esc", "Закрыть подсказку"), ("Ctrl + Z", "Отменить вставку в модуле")]);
    });
    look::group(ui, "В чате", |ui| {
        list(ui, &[("Enter", "Отправить вопрос"), ("Shift + Enter", "Новая строка"), ("↑", "Вернуть прошлый вопрос в пустое поле"), ("Ctrl + Shift + P", "Найти действие, метод или объект")]);
    });
    look::group(ui, "В редакторе кода", |ui| {
        list(
            ui,
            &[
                ("Ctrl + Enter", "Выполнить код или запрос в базе"),
                ("F12", "Перейти к определению"),
                ("Alt + F12", "Показать определение на месте"),
                ("Shift + F12", "Где используется"),
                ("Alt + ←", "Вернуться назад"),
                ("Ctrl + Alt + P", "Список методов"),
                ("Ctrl + F1", "Справка по слову под курсором"),
                ("Ctrl + I", "Изменить код с помощником"),
                ("Alt + F9", "Посмотреть содержимое переменной"),
                ("F2", "Следующая закладка"),
                ("Alt + F2", "Поставить закладку"),
                ("Shift + F6", "Переименовать"),
                ("Ctrl + PgUp / PgDn", "Соседняя вкладка кода"),
            ],
        );
    });
    look::group(ui, "Отладка", |ui| {
        list(
            ui,
            &[
                ("F5", "Начать отладку или продолжить"),
                ("F9", "Точка останова"),
                ("Ctrl + F9", "Условие, счётчик и запись в журнал"),
                ("F10", "Шагнуть через"),
                ("F11", "Шагнуть в метод"),
                ("Shift + F11", "Шагнуть из метода"),
                ("Shift + F10", "Идти до курсора"),
                ("Shift + F9", "Вычислить выражение"),
                ("Shift + F5", "Закончить отладку"),
            ],
        );
    });
}
