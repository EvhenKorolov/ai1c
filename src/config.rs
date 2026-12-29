//! Настройки: %APPDATA%\ai1c\config.toml
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockMode {
    /// Конфигуратор сужается, панель занимает освободившееся место.
    Beside,
    /// Панель лежит поверх правой части рабочей области конфигуратора.
    Inside,
    /// Отдельное окно: человек сам ставит его, хоть на второй монитор.
    Free,
    /// Конфигуратор на одном экране, панель на весь другой. С одним экраном панель стоит рядом.
    Screens,
}

/// Что показывает панель.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View {
    Chat,
    Split,
    Code,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    /// Модель на этом компьютере, код никуда не отправляется.
    Local,
    /// Claude API через интернет.
    Claude,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

/// Цвет кнопок и выделения.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    Yellow,
    Blue,
    Green,
    Violet,
    Coral,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub backend: Backend,
    /// Файлы моделей в папке models рядом с программой.
    pub local_chat: String,
    pub local_completion: String,
    /// Считать на видеокарте или встроенном видеоядре (Vulkan).
    pub gpu: bool,
    pub chat_model: String,
    pub completion_model: String,
    pub panel_width: i32,
    /// Ширина, когда рядом с чатом открыт код.
    pub wide_width: i32,
    pub view: View,
    pub dock: DockMode,
    /// Имена экранов конфигуратора и помощника для режима двух экранов. Пусто: конфигуратор там, где открыт.
    pub host_screen: String,
    pub panel_screen: String,
    /// Предложение разнести окна по экранам уже показано.
    pub screens_asked: bool,
    pub theme: Theme,
    /// Проверять код ответов и возвращать ошибки модели.
    pub check: bool,
    /// Скачивать новые версии с GitHub и ставить их при закрытии панели.
    pub update: bool,
    /// Отмечать принятые правки комментариями по шаблону.
    pub mark: bool,
    pub mark_template: String,
    /// Подбирать к вопросам похожий код из загруженных обработок.
    pub style: bool,
    /// Меню по Ctrl и правой кнопке мыши в конфигураторе.
    pub menu: bool,
    /// Открывать помощника, когда запускают конфигуратор.
    pub auto: bool,
    /// Предложение включить это уже показано.
    pub auto_asked: bool,
    /// Говорить об ошибках голосом.
    pub voice: bool,
    /// Кнопка запуска 1С в панели.
    pub launch: bool,
    /// Для этих моделей предложение скачать уже отклонено.
    pub skipped: String,
    /// Какой выбор установщика уже учтён.
    pub chosen: u64,
    /// Папка с выгрузкой конфигурации в файлы (для поиска по проекту).
    pub project_dir: String,
    /// Хранить разговоры на этом компьютере.
    pub history: bool,
    /// Давать модели правила команды.
    pub rules: bool,
    /// Файл с правилами. Пусто: rules.md рядом с настройками.
    pub rules_file: String,
    /// Размер букв в чате и в редакторе кода.
    pub chat_font: u8,
    pub code_font: u8,
    pub accent: Accent,
    /// Знакомство с панелью уже показано.
    pub toured: bool,
}

/// Самые мелкие и самые крупные буквы.
pub const FONTS: (u8, u8) = (11, 24);

impl Default for Config {
    fn default() -> Self {
        Self {
            backend: Backend::Local,
            local_chat: "qwen2.5-coder-7b-instruct-q4_k_m.gguf".into(),
            local_completion: "qwen2.5-coder-1.5b-instruct-q4_k_m.gguf".into(),
            gpu: true,
            chat_model: "claude-opus-5-6".into(),
            completion_model: "claude-opus-5-6".into(),
            panel_width: 440,
            wide_width: 1100,
            view: View::Chat,
            dock: DockMode::Beside,
            host_screen: String::new(),
            panel_screen: String::new(),
            screens_asked: false,
            theme: Theme::System,
            check: true,
            update: true,
            mark: true,
            mark_template: crate::patch::TEMPLATE.into(),
            style: true,
            menu: true,
            auto: true,
            auto_asked: false,
            voice: true,
            launch: true,
            skipped: String::new(),
            chosen: 0,
            project_dir: String::new(),
            history: true,
            rules: true,
            rules_file: String::new(),
            chat_font: 14,
            code_font: 14,
            accent: Accent::Yellow,
            toured: false,
        }
    }
}

impl Config {
    /// Разнести окна по экранам. На целом экране место есть и чату, и коду.
    pub fn use_screens(&mut self) {
        self.dock = DockMode::Screens;
        if self.view == View::Chat {
            self.view = View::Split;
        }
    }

    pub fn path() -> PathBuf {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into());
        base.join("ai1c").join("config.toml")
    }

    /// Второе значение: предупреждение, если файл есть, но прочитать его не удалось.
    pub fn load() -> (Self, Option<String>) {
        match std::fs::read_to_string(Self::path()) {
            Ok(text) => match toml::from_str::<Config>(&text) {
                Ok(mut c) => {
                    c.panel_width = c.panel_width.clamp(340, 1200);
                    c.wide_width = c.wide_width.clamp(640, 3000);
                    c.chat_font = c.chat_font.clamp(FONTS.0, FONTS.1);
                    c.code_font = c.code_font.clamp(FONTS.0, FONTS.1);
                    (c, None)
                }
                Err(e) => (Self::default(), Some(format!("Ошибка в config.toml, взяты настройки по умолчанию: {e}"))),
            },
            Err(_) => (Self::default(), None),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_screens() {
        let mut c: Config = toml::from_str("dock = \"beside\"").unwrap();
        assert!(c.host_screen.is_empty() && !c.screens_asked);
        c.use_screens();
        assert_eq!((c.dock, c.view), (DockMode::Screens, View::Split));
        assert!(toml::to_string(&c).unwrap().contains("dock = \"screens\""));
    }
    #[test]
    fn roundtrip_and_partial() {
        let c = Config::default();
        assert_eq!(toml::from_str::<Config>(&toml::to_string(&c).unwrap()).unwrap(), c);
        let p: Config = toml::from_str("dock = \"inside\"").unwrap();
        assert_eq!(p.dock, DockMode::Inside);
        assert_eq!(p.panel_width, 440);
        // Настройки прежней версии: движок по умолчанию локальный.
        assert_eq!(p.backend, Backend::Local);
    }
}
