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
    /// Модель по адресу: Ollama, LM Studio, сервер компании или облако.
    Server,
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

/// Облегчённый режим для слабых компьютеров.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lite {
    /// Решает помощник по памяти, процессору и видеокарте.
    Auto,
    On,
    Off,
}

/// Своя команда для поля ввода: /имя.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Command {
    pub name: String,
    pub about: String,
    /// Текст просьбы. {code}: приложить код, {query}: слова после команды, {diagnostics}: замечания проверки.
    pub text: String,
    /// Ответ это правка кода, а не пояснение.
    pub edit: bool,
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
    /// Сочетания клавиш в конфигураторе: дополнить код и перейти в чат.
    pub key_complete: String,
    pub key_chat: String,
    /// О какой замене занятых сочетаний уже сказано.
    pub keys_told: String,
    /// Говорить об ошибках голосом.
    pub voice: bool,
    /// Кнопка запуска 1С в панели.
    pub launch: bool,
    /// Чем открывать базы, когда стоят и 1С, и BAF.
    pub platform: crate::platform::Brand,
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
    pub lite: Lite,
    /// Знакомство с панелью уже показано.
    pub toured: bool,
    /// Сервер модели: адрес, модель и сколько токенов она помещает. Ключ лежит отдельно.
    pub server_url: String,
    pub server_model: String,
    pub server_ctx: u32,
    pub commands: Vec<Command>,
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
            key_complete: crate::popup::COMPLETE[0].into(),
            key_chat: crate::popup::CHAT[0].into(),
            keys_told: String::new(),
            voice: true,
            launch: true,
            platform: Default::default(),
            skipped: String::new(),
            chosen: 0,
            project_dir: String::new(),
            history: true,
            rules: true,
            rules_file: String::new(),
            chat_font: 14,
            code_font: 14,
            accent: Accent::Yellow,
            lite: Lite::Auto,
            toured: false,
            server_url: String::new(),
            server_model: String::new(),
            server_ctx: 8192,
            commands: vec![],
        }
    }
}

/// Что переносят на другой компьютер. Пути, экраны, ключ и выбор, куда уходит код, остаются своими.
const SHARED: [&str; 18] = ["key_complete", "key_chat", "chat_model", "completion_model", "theme", "accent", "check", "mark", "mark_template", "style", "menu", "voice", "launch", "rules", "chat_font", "code_font", "commands", "server_ctx"];
const SERVER: [&str; 2] = ["server_url", "server_model"];

#[derive(Serialize, Deserialize)]
struct Pack {
    /// По этому слову узнаём свой файл.
    ai1c: String,
    /// Текст правил команды.
    #[serde(default)]
    rules_text: String,
    settings: toml::Table,
}

impl Config {
    fn clamp(&mut self) {
        self.panel_width = self.panel_width.clamp(340, 1200);
        self.wide_width = self.wide_width.clamp(640, 3000);
        self.chat_font = self.chat_font.clamp(FONTS.0, FONTS.1);
        self.code_font = self.code_font.clamp(FONTS.0, FONTS.1);
        self.server_ctx = self.server_ctx.clamp(4096, 1_000_000);
    }

    /// Нужен ли облегчённый режим сейчас.
    pub fn lite(&self) -> bool {
        match self.lite {
            Lite::Auto => !crate::hw::weak().is_empty(),
            l => l == Lite::On,
        }
    }

    /// Модель, которая отвечает в чате.
    pub fn model(&self) -> &str {
        match self.backend {
            Backend::Local => &self.local_chat,
            Backend::Claude => &self.chat_model,
            Backend::Server => &self.server_model,
        }
    }

    /// Предел для небольшой модели, пересчитанный на память подключённого сервера.
    pub fn room(&self, n: usize) -> usize {
        if self.backend == Backend::Server { n * self.server_ctx as usize / 8192 } else { n }
    }

    /// Настройки одним файлом, без путей и ключа.
    pub fn export(&self, rules: &str) -> Result<String, String> {
        let mut all = toml::Table::try_from(self).map_err(|e| e.to_string())?;
        all.retain(|k, _| SHARED.contains(&k) || SERVER.contains(&k));
        toml::to_string_pretty(&Pack { ai1c: env!("CARGO_PKG_VERSION").into(), rules_text: rules.into(), settings: all }).map_err(|e| e.to_string())
    }

    /// Прочитать такой файл поверх своих настроек. Второе значение: текст правил из него.
    pub fn import(&self, text: &str) -> Result<(Self, String), String> {
        let p: Pack = toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "Это не файл настроек ИИшницы 1С".to_owned())?;
        let mut all = toml::Table::try_from(self).map_err(|e| e.to_string())?;
        for (k, v) in p.settings {
            // Чужой файл не должен незаметно сменить сервер, на который уже уходит код.
            if SHARED.contains(&k.as_str()) || SERVER.contains(&k.as_str()) && self.backend != Backend::Server {
                all.insert(k, v);
            }
        }
        let mut c: Config = all.try_into().map_err(|e| format!("В файле настроек ошибка: {e}"))?;
        // Свои команды остаются, одноимённые заменяются.
        let kept: Vec<Command> = self.commands.iter().filter(|m| !c.commands.iter().any(|n| n.name == m.name)).cloned().collect();
        c.commands.extend(kept);
        c.clamp();
        Ok((c, p.rules_text))
    }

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
                    c.clamp();
                    crate::platform::choose(c.platform);
                    (c, None)
                }
                Err(e) => (Self::default(), Some(format!("Ошибка в config.toml, взяты настройки по умолчанию: {e}"))),
            },
            Err(_) => (Self::default(), None),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        crate::platform::choose(self.platform);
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
    fn moves_settings() {
        let cmd = |n: &str, t: &str| Command { name: n.into(), text: t.into(), ..Default::default() };
        let from = Config { backend: Backend::Server, server_url: "https://a.example/v1".into(), project_dir: "C:\\Секрет".into(), code_font: 18, commands: vec![cmd("а", "новая"), cmd("б", "б")], ..Default::default() };
        let text = from.export("Правило").unwrap();
        assert!(!text.contains("Секрет") && !text.contains("backend"));
        let mine = Config { project_dir: "D:\\Моя".into(), commands: vec![cmd("а", "прежняя"), cmd("в", "в")], ..Default::default() };
        let (c, rules) = mine.import(&text).unwrap();
        assert_eq!((c.code_font, c.project_dir.as_str(), c.backend, rules.as_str()), (18, "D:\\Моя", Backend::Local, "Правило"));
        assert_eq!(c.server_url, "https://a.example/v1");
        assert_eq!(c.commands.iter().map(|m| (m.name.as_str(), m.text.as_str())).collect::<Vec<_>>(), [("а", "новая"), ("б", "б"), ("в", "в")]);
        // Подключённый сервер чужой файл не меняет.
        let busy = Config { backend: Backend::Server, server_url: "http://localhost:1/v1".into(), ..Default::default() };
        assert_eq!(busy.import(&text).unwrap().0.server_url, "http://localhost:1/v1");
        assert!(mine.import("theme = \"dark\"").is_err());
        let evil = text.replace("[settings]", "[settings]\nproject_dir = \"X\"\nbackend = \"claude\"");
        let c = mine.import(&evil).unwrap().0;
        assert_eq!((c.project_dir.as_str(), c.backend), ("D:\\Моя", Backend::Local));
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
