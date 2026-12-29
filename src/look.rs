//! Внешний вид: палитры, шрифты и свои элементы управления.
use crate::config::Theme;
use eframe::egui::{self, Align, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Response, RichText, Sense, Stroke, TextFormat, Ui, text::LayoutJob};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    /// Карточки, поле ввода.
    pub surface: Color32,
    /// Кнопки и пузырь пользователя.
    pub raised: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub error: Color32,
    pub error_bg: Color32,
    pub ok: Color32,
    pub code_bg: Color32,
    /// Фон строк в правках.
    pub added: Color32,
    pub removed: Color32,
    pub keyword: Color32,
    pub comment: Color32,
    pub string: Color32,
    pub directive: Color32,
    pub name: Color32,
}

const fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const LIGHT: Palette = Palette {
    bg: c(0xF6F6F4),
    surface: c(0xFFFFFF),
    raised: c(0xEAEAE6),
    hover: c(0xDFDFDA),
    line: c(0xDADAD4),
    ink: c(0x22231F),
    muted: c(0x686A63),
    accent: c(0xFFD43B),
    on_accent: c(0x2B2300),
    error: c(0xB3261E),
    error_bg: c(0xFBEAE8),
    ok: c(0x2B7A3D),
    code_bg: c(0xFFFFFF),
    added: c(0xDDF2E1),
    removed: c(0xFBE3E0),
    // Цвета как в редакторе конфигуратора.
    keyword: c(0xC80000),
    comment: c(0x007A00),
    string: c(0x33342F),
    directive: c(0x8A4B00),
    name: c(0x0000C0),
};

const DARK: Palette = Palette {
    bg: c(0x1D1E20),
    surface: c(0x26282B),
    raised: c(0x33363A),
    hover: c(0x3E4247),
    line: c(0x3A3D42),
    ink: c(0xE6E6E3),
    muted: c(0xA0A39F),
    accent: c(0xFFD43B),
    on_accent: c(0x2B2300),
    error: c(0xFF9A90),
    error_bg: c(0x3D2624),
    ok: c(0x86CF95),
    code_bg: c(0x191A1C),
    added: c(0x1E3526),
    removed: c(0x41272A),
    keyword: c(0xE58FB8),
    comment: c(0x83A67C),
    string: c(0xD9C48F),
    directive: c(0xE0A46C),
    name: c(0x8FBFEA),
};

pub fn pal(ui: &Ui) -> Palette {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}

/// Значки шрифта Segoe Fluent Icons (Windows 11) или Segoe MDL2 Assets (Windows 10).
pub mod icon {
    pub const ADD: &str = "\u{E710}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const CLOSE: &str = "\u{E711}";
    pub const UP: &str = "\u{E74A}";
    pub const COPY: &str = "\u{E8C8}";
    pub const INSERT: &str = "\u{E77F}";
    pub const CHECK: &str = "\u{E73E}";
    pub const CODE: &str = "\u{E943}";
    pub const DOCUMENT: &str = "\u{E8A5}";
    pub const SEARCH: &str = "\u{E721}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const HELP: &str = "\u{E897}";
    pub const REPAIR: &str = "\u{E90F}";
    pub const EDIT: &str = "\u{E70F}";
    pub const DATABASE: &str = "\u{EE94}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const DEVICE: &str = "\u{E977}";
    pub const CLOUD: &str = "\u{E753}";
    pub const PALETTE: &str = "\u{E790}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const DOWN: &str = "\u{E70D}";
    pub const FORM: &str = "\u{E8A1}";
    pub const REPORT: &str = "\u{E9F9}";
    pub const UPDATE: &str = "\u{E777}";
    pub const OPEN: &str = "\u{E8E5}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const LIBRARY: &str = "\u{E8F1}";
    pub const WINDOW: &str = "\u{E8A7}";
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}
fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

pub fn set_theme(ctx: &egui::Context, t: Theme) {
    ctx.set_theme(match t {
        Theme::System => egui::ThemePreference::System,
        Theme::Light => egui::ThemePreference::Light,
        Theme::Dark => egui::ThemePreference::Dark,
    });
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let base = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(bold(), base.clone());
    fonts.families.insert(icons(), base);
    let sets: [(FontFamily, &[&str]); 4] = [
        (FontFamily::Proportional, &["segoeui.ttf"]),
        (FontFamily::Monospace, &["consola.ttf"]),
        (bold(), &["seguisb.ttf", "segoeuib.ttf"]),
        (icons(), &["SegoeIcons.ttf", "segmdl2.ttf"]),
    ];
    for (family, files) in sets {
        if let Some((name, data)) = files.iter().find_map(|f| std::fs::read(dir.join(f)).ok().map(|b| (*f, b))) {
            fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(data)));
            fonts.families.get_mut(&family).unwrap().insert(0, name.into());
        }
    }
    ctx.set_fonts(fonts);
    for (theme, p) in [(egui::Theme::Light, LIGHT), (egui::Theme::Dark, DARK)] {
        ctx.style_mut_of(theme, |s| {
            let v = &mut s.visuals;
            v.panel_fill = p.bg;
            v.window_fill = p.surface;
            v.window_stroke = Stroke::new(1.0, p.line);
            v.window_corner_radius = CornerRadius::same(10);
            v.menu_corner_radius = CornerRadius::same(10);
            v.extreme_bg_color = p.surface;
            v.text_edit_bg_color = Some(p.surface);
            v.override_text_color = Some(p.ink);
            v.selection.bg_fill = p.accent.gamma_multiply(0.4);
            v.selection.stroke = Stroke::new(1.5, p.accent);
            for (w, fill) in [
                (&mut v.widgets.inactive, p.raised),
                (&mut v.widgets.hovered, p.hover),
                (&mut v.widgets.active, p.hover),
                (&mut v.widgets.open, p.hover),
            ] {
                w.bg_fill = fill;
                w.weak_bg_fill = fill;
                w.bg_stroke = Stroke::NONE;
                w.corner_radius = CornerRadius::same(7);
                w.expansion = 0.0;
                w.fg_stroke = Stroke::new(1.0, p.ink);
            }
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
            s.spacing.item_spacing = egui::vec2(6.0, 6.0);
            s.spacing.button_padding = egui::vec2(9.0, 5.0);
            s.spacing.scroll = egui::style::ScrollStyle::thin();
            s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
            s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.0));
            s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.0));
        });
    }
}

pub fn glyph(i: &str, size: f32, color: Color32) -> RichText {
    RichText::new(i).font(FontId::new(size, icons())).color(color)
}

pub fn small(t: impl Into<String>, p: &Palette) -> RichText {
    RichText::new(t).small().color(p.muted)
}

/// Значок и подпись одной строкой.
fn icon_text(i: &str, text: &str, size: f32, icon: Color32, ink: Color32) -> LayoutJob {
    let mut j = LayoutJob::default();
    let f = |font_id, color| TextFormat { font_id, color, valign: Align::Center, ..Default::default() };
    if !i.is_empty() {
        j.append(i, 0.0, f(FontId::new(size, icons()), icon));
    }
    j.append(text, if i.is_empty() { 0.0 } else { 6.0 }, f(FontId::proportional(size), ink));
    j
}

/// Кнопка-значок с подсказкой. Имя нужно и экранному диктору.
pub fn icon_button(ui: &mut Ui, i: &str, tip: &str, enabled: bool) -> Response {
    let p = pal(ui);
    let r = ui.add_enabled_ui(enabled, |ui| {
        let (rect, r) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), Sense::click());
        if r.hovered() || r.has_focus() {
            ui.painter().rect_filled(rect, 7.0, p.raised);
        }
        let ink = if !enabled { p.muted.gamma_multiply(0.45) } else if r.hovered() { p.ink } else { p.muted };
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, i, FontId::new(14.0, icons()), ink);
        r
    });
    r.inner.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    r.inner.on_hover_text(tip)
}

/// Кнопка со значком и подписью. Без рамки, пока на неё не навели.
pub fn quiet_button(ui: &mut Ui, i: &str, text: &str) -> Response {
    let p = pal(ui);
    ui.add(egui::Button::new(icon_text(i, text, 12.5, p.muted, p.ink)).frame_when_inactive(false))
}

pub fn pill(ui: &mut Ui, i: &str, text: &str, enabled: bool) -> Response {
    let p = pal(ui);
    ui.add_enabled(
        enabled,
        egui::Button::new(icon_text(i, text, 12.5, p.muted, p.ink)).fill(p.surface).stroke(Stroke::new(1.0, p.line)).corner_radius(CornerRadius::same(13)),
    )
}

pub fn primary(ui: &mut Ui, i: &str, text: &str, enabled: bool) -> Response {
    let p = pal(ui);
    ui.add_enabled(enabled, egui::Button::new(icon_text(i, text, 12.5, p.on_accent, p.on_accent)).fill(p.accent))
}

/// Круглая кнопка: отправить или остановить.
pub fn round_button(ui: &mut Ui, stop: bool, enabled: bool) -> Response {
    let p = pal(ui);
    let name = if stop { "Остановить" } else { "Отправить (Enter)" };
    let (rect, r) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if !enabled { p.raised } else if stop { p.ink } else { p.accent };
    ui.painter().circle_filled(rect.center(), if r.hovered() && enabled { 15.0 } else { 14.0 }, fill);
    if stop {
        ui.painter().rect_filled(egui::Rect::from_center_size(rect.center(), egui::vec2(9.0, 9.0)), 2.0, p.surface);
    } else {
        let ink = if enabled { p.on_accent } else { p.muted };
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon::UP, FontId::new(14.0, icons()), ink);
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    r.on_hover_text(name)
}

/// Большая строка-кнопка: значок, название, пояснение.
pub fn row_button(ui: &mut Ui, i: &str, title: &str, text: &str, selected: bool, enabled: bool) -> Response {
    let p = pal(ui);
    let width = ui.available_width();
    let inner = width - 54.0;
    let head = ui.painter().layout(title.to_owned(), FontId::new(13.5, bold()), p.ink, inner);
    let body = ui.painter().layout(text.to_owned(), FontId::proportional(12.5), p.muted, inner);
    let height = head.size().y + body.size().y + 20.0;
    let (rect, r) = ui.allocate_exact_size(egui::vec2(width, height), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if enabled && r.hovered() { p.raised } else { p.surface };
    let stroke = if selected || r.has_focus() { Stroke::new(1.5, p.accent) } else { Stroke::new(1.0, p.line) };
    ui.painter().rect(rect, 9.0, fill, stroke, egui::StrokeKind::Inside);
    ui.painter().text(egui::pos2(rect.min.x + 23.0, rect.center().y), egui::Align2::CENTER_CENTER, i, FontId::new(16.0, icons()), if selected { p.ink } else { p.muted });
    let at = egui::pos2(rect.min.x + 44.0, rect.min.y + 9.0);
    let below = head.size().y + 2.0;
    ui.painter().galley(at, head, p.ink);
    ui.painter().galley(at + egui::vec2(0.0, below), body, p.muted);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, title));
    r
}

/// Переключатель из нескольких вариантов.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) {
    let p = pal(ui);
    Frame::new().fill(p.raised).corner_radius(CornerRadius::same(9)).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (v, name) in options {
                let on = value == v;
                let fill = if on { p.surface } else { Color32::TRANSPARENT };
                let r = ui.add(egui::Button::new(RichText::new(*name).color(if on { p.ink } else { p.muted })).fill(fill));
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, *name));
                if r.clicked() {
                    *value = *v;
                }
            }
        });
    });
}

pub fn card(p: &Palette) -> Frame {
    Frame::new().fill(p.surface).stroke(Stroke::new(1.0, p.line)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(10))
}

/// Короткое имя модели для кнопки выбора.
pub fn model_name(id: &str) -> String {
    let cap = |s: &str| s.chars().take(1).flat_map(char::to_uppercase).chain(s.chars().skip(1)).collect::<String>();
    if let Some(rest) = id.strip_prefix("claude-") {
        let (words, nums): (Vec<&str>, Vec<&str>) = rest.split('-').partition(|s| s.starts_with(|c: char| c.is_alphabetic()));
        return format!("{} {}", words.into_iter().map(cap).collect::<Vec<_>>().join(" "), nums.join("."));
    }
    let id = id.strip_suffix(".gguf").unwrap_or(id);
    let id = id.split("-instruct").next().unwrap_or(id);
    let mut out = String::new();
    for part in id.split('-') {
        let size = part.strip_suffix(['b', 'B']).is_some_and(|n| n.parse::<f32>().is_ok());
        if !out.is_empty() {
            out.push(if size { ' ' } else { '-' });
        }
        out.push_str(&if size { part.to_uppercase() } else { cap(part) });
    }
    out
}

/// Значок окна: жёлтая плитка с кареткой редактора и строками кода.
pub fn window_icon() -> egui::IconData {
    const N: usize = 64;
    let mut rgba = vec![0u8; N * N * 4];
    let inside = |x: usize, y: usize, r: (usize, usize, usize, usize)| x >= r.0 && x < r.2 && y >= r.1 && y < r.3;
    for y in 0..N {
        for x in 0..N {
            let d = |v: usize| if v < 14 { 14 - v } else if v > N - 15 { v + 15 - N } else { 0 };
            if d(x) * d(x) + d(y) * d(y) > 14 * 14 {
                continue;
            }
            let dark = [(14, 18, 40, 24), (14, 30, 32, 36), (14, 42, 40, 48), (46, 14, 51, 50)].into_iter().any(|r| inside(x, y, r));
            let color = if dark { [0x2B, 0x23, 0x00, 255] } else { [0xFF, 0xD4, 0x3B, 255] };
            rgba[(y * N + x) * 4..][..4].copy_from_slice(&color);
        }
    }
    egui::IconData { rgba, width: N as u32, height: N as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_names() {
        assert_eq!(model_name("qwen2.5-coder-7b-instruct-q4_k_m.gguf"), "Qwen2.5-Coder 7B");
        assert_eq!(model_name("claude-opus-5-6"), "Opus 5.6");
        assert_eq!(model_name("Своя.gguf"), "Своя");
    }
}
