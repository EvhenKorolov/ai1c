//! Прошлые разговоры: по файлу на разговор рядом с настройками. Первая строка файла это заголовок,
//! во второй сам разговор: список читается быстро, даже если разговоров много.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

/// Заголовок разговора.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Head {
    pub id: String,
    pub title: String,
    /// Когда продолжали последний раз: миллисекунды с 1970 года.
    pub at: u64,
    /// Сколько задано вопросов.
    pub asked: usize,
    /// Отвечала модель на этом компьютере.
    pub local: bool,
    /// Адрес чужого сервера модели. Пусто: разговор не покидал этот компьютер, если `local`.
    pub place: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Chat {
    #[serde(skip)]
    pub head: Head,
    pub(super) msgs: Vec<Msg>,
    /// Что помнит модель: чья реплика и текст.
    pub(super) memory: Vec<(String, String)>,
}

/// Откуда взялся вопрос: по этому его повторяют.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Again {
    /// Сколько реплик помнила модель до вопроса. None: та память уже недоступна.
    pub at: Option<usize>,
    pub how: How,
    /// Что получила модель. На экране может стоять короткое название действия.
    pub prompt: String,
    /// Приложенный код: название и текст.
    pub codes: Vec<(String, String)>,
    /// Вопрос был об этой внешней обработке.
    pub sample: Option<String>,
    /// Просили изменить уже созданный объект.
    pub prev: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    #[default]
    Ask,
    Edit,
    Processing,
    Report,
    /// Работа с кодом в редакторе панели.
    Desk,
}

pub fn folder() -> PathBuf {
    Config::path().with_file_name("chats")
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn new_id() -> String {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    format!("{}-{}-{}", now(), std::process::id(), N.fetch_add(1, SeqCst))
}

/// Имя файла берём только из своих знаков: оно приходит со страницы.
fn file(dir: &Path, id: &str) -> Option<PathBuf> {
    (!id.is_empty() && id.len() < 80 && id.chars().all(|c| c.is_ascii_digit() || c == '-')).then(|| dir.join(format!("{id}.json")))
}

fn title(msgs: &[Msg]) -> String {
    let Some(Msg::User { text, attached, again }) = msgs.iter().find(|m| matches!(m, Msg::User { .. })) else { return String::new() };
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    // Название действия само по себе ни о чём не говорит: добавляем, с каким кодом работали.
    let action = again.as_ref().is_some_and(|a| !a.prompt.is_empty() && a.prompt.trim() != text.trim());
    let full = if action && !attached.is_empty() { format!("{line}: {attached}") } else { line.to_owned() };
    if full.chars().count() > 90 { full.chars().take(88).collect::<String>().trim_end().to_owned() + "…" } else { full }
}

/// Плоская память: у Claude в ней ещё рассуждения и вызовы поиска, на другой день они бесполезны.
fn flat(m: &[anthropic::types::beta::messages::BetaMessageParam]) -> Vec<(String, String)> {
    m.iter()
        .filter_map(|p| {
            let v = serde_json::to_value(p).ok()?;
            let text = match &v["content"] {
                Value::String(s) => s.clone(),
                Value::Array(a) => a.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n\n"),
                _ => String::new(),
            };
            (!text.trim().is_empty()).then(|| (v["role"].as_str().unwrap_or("user").to_owned(), text))
        })
        .collect()
}

/// Реплика, в которой модель последний раз видела правила команды.
pub fn rules_seen(m: &[anthropic::types::beta::messages::BetaMessageParam]) -> Option<String> {
    flat(m).into_iter().rev().find(|(r, t)| r == "user" && t.contains("<правила_команды>")).map(|x| x.1)
}

impl Memory {
    pub(super) fn len(&self) -> usize {
        match self {
            Memory::Claude(h) => h.len(),
            Memory::Local(h) => h.len(),
        }
    }

    pub(super) fn truncate(&mut self, n: usize) {
        match self {
            Memory::Claude(h) => h.truncate(n),
            Memory::Local(h) => h.truncate(n),
        }
    }

    fn plain(&self) -> Vec<(String, String)> {
        match self {
            Memory::Claude(h) => flat(h),
            Memory::Local(h) => h.iter().map(|t| (t.role.to_owned(), t.text.clone())).collect(),
        }
    }

    /// Номер реплики в плоской памяти.
    fn place(&self, at: usize) -> usize {
        match self {
            Memory::Claude(h) => flat(&h[..at.min(h.len())]).len(),
            Memory::Local(h) => at.min(h.len()),
        }
    }

    fn restore(b: Backend, list: Vec<(String, String)>) -> Self {
        use anthropic::types::beta::messages::BetaMessageParam as P;
        match b {
            Backend::Claude => Memory::Claude(list.into_iter().map(|(r, t)| if r == "assistant" { P::assistant(t) } else { P::user(t) }).collect()),
            Backend::Local | Backend::Server => Memory::Local(list.into_iter().map(|(r, text)| Turn { role: if r == "assistant" { "assistant" } else { "user" }, text }).collect()),
        }
    }
}

pub fn save(dir: &Path, c: &Chat) -> Result<(), String> {
    let to = file(dir, &c.head.id).ok_or("Неверное имя разговора")?;
    let say = |e: std::io::Error| format!("Разговор не сохранён: {e}");
    std::fs::create_dir_all(dir).map_err(say)?;
    let text = format!("{}\n{}", serde_json::to_string(&c.head).map_err(|e| e.to_string())?, serde_json::to_string(c).map_err(|e| e.to_string())?);
    // Сначала рядом, потом на место: оборванная запись не испортит прежний файл.
    let temp = to.with_extension("tmp");
    std::fs::write(&temp, text).map_err(say)?;
    std::fs::rename(&temp, &to).map_err(say)
}

pub fn load(dir: &Path, id: &str) -> Result<Chat, String> {
    let text = std::fs::read_to_string(file(dir, id).ok_or("Неверное имя разговора")?).map_err(|e| format!("Разговор не открылся: {e}"))?;
    let (head, body) = text.split_once('\n').ok_or("Файл разговора повреждён")?;
    let mut c: Chat = serde_json::from_str(body).map_err(|e| format!("Файл разговора повреждён: {e}"))?;
    c.head = serde_json::from_str(head).map_err(|e| format!("Файл разговора повреждён: {e}"))?;
    Ok(c)
}

pub fn remove(dir: &Path, id: &str) -> Result<(), String> {
    std::fs::remove_file(file(dir, id).ok_or("Неверное имя разговора")?).map_err(|e| format!("Разговор не удалён: {e}"))
}

/// Разговоры от новых к старым. С `find` только те, где все слова есть в вопросах или ответах.
pub fn list(dir: &Path, find: &str, limit: usize) -> Value {
    let words: Vec<String> = find.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let mut out: Vec<(Head, String)> = vec![];
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
        use std::io::{BufRead, Read};
        let Ok(f) = std::fs::File::open(&p) else { continue };
        let (mut r, mut first, mut rest) = (std::io::BufReader::new(f), String::new(), String::new());
        if r.read_line(&mut first).is_err() {
            continue;
        }
        let Ok(head) = serde_json::from_str::<Head>(&first) else { continue };
        let mut found = String::new();
        if !words.is_empty() {
            let low = head.title.to_lowercase();
            if !words.iter().all(|w| low.contains(w)) {
                let _ = r.read_to_string(&mut rest);
                let raw = rest.to_lowercase();
                // Грубый отбор дешевле разбора: он отсеивает почти всё.
                if !words.iter().all(|w| low.contains(w) || raw.contains(&w.replace('"', "\\\""))) {
                    continue;
                }
                let Ok(c) = serde_json::from_str::<Chat>(&rest) else { continue };
                let said: Vec<&str> = c.msgs.iter().filter_map(|m| match m { Msg::User { text, .. } | Msg::Bot(text) => Some(text.as_str()), _ => None }).collect();
                if !words.iter().all(|w| low.contains(w) || said.iter().any(|t| t.to_lowercase().contains(w))) {
                    continue;
                }
                found = said.iter().flat_map(|t| t.lines()).find(|l| words.iter().any(|w| l.to_lowercase().contains(w))).map(|l| around(l, &words)).unwrap_or_default();
            }
        }
        out.push((head, found));
    }
    out.sort_by(|a, b| b.0.at.cmp(&a.0.at));
    json!({"total": out.len(), "list": out.iter().take(limit).map(|(h, f)| json!({"id": h.id, "title": h.title, "at": h.at, "asked": h.asked, "local": h.local, "place": h.place, "found": f})).collect::<Vec<_>>()})
}

/// Кусок строки вокруг найденного слова.
fn around(line: &str, words: &[String]) -> String {
    let low = line.to_lowercase();
    let at = words.iter().filter_map(|w| low.find(w.as_str())).min().map_or(0, |b| low[..b].chars().count());
    let all: Vec<char> = line.trim().chars().collect();
    let from = at.saturating_sub(30).min(all.len());
    let to = (from + 100).min(all.len());
    format!("{}{}{}", if from > 0 { "…" } else { "" }, all[from..to].iter().collect::<String>(), if to < all.len() { "…" } else { "" })
}

/// Разговор обычным текстом с разметкой: для почты, задачи или базы знаний.
pub fn markdown(c: &Chat) -> String {
    let mut out = format!("# {}\n", c.head.title);
    for m in &c.msgs {
        match m {
            Msg::User { text, attached, .. } => out.push_str(&format!("\n## Вопрос\n\n{text}\n{}", if attached.is_empty() { String::new() } else { format!("\n*{attached}*\n") })),
            Msg::Bot(t) => out.push_str(&format!("\n## Ответ\n\n{}\n", t.trim())),
            Msg::Check(_, t) => out.push_str(&format!("\n> {t}\n")),
            Msg::Error(t) => out.push_str(&format!("\n> Ошибка: {t}\n")),
            Msg::Made(m) => out.push_str(&format!("\n## Создано: {}\n\n{}\n", m.spec.title, make::sources(m).iter().map(|(n, t)| format!("{n}\n\n```bsl\n{t}\n```\n")).collect::<Vec<_>>().join("\n"))),
            Msg::Review(r) => out.push_str(&format!("\n## Правки: {}\n\n```diff\n{}\n```\n", r.title, r.hunks.iter().flat_map(|h| h.old.iter().map(|l| format!("-{l}")).chain(h.new.iter().map(|l| format!("+{l}")))).collect::<Vec<_>>().join("\n"))),
            Msg::Sample(s, _) => out.push_str(&format!("\n*Загружен файл: {}*\n", s.name)),
            Msg::Tool(_) => {}
        }
    }
    out
}

impl App {
    /// По этому числу видно, изменился ли разговор с последней записи.
    fn mark(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        for m in &self.msgs {
            match m {
                Msg::User { text, .. } | Msg::Bot(text) | Msg::Tool(text) | Msg::Error(text) | Msg::Check(_, text) => text.hash(&mut h),
                Msg::Made(m) => m.spec.title.hash(&mut h),
                Msg::Review(r) => r.hunks.iter().for_each(|x| (x.verdict as u8).hash(&mut h)),
                Msg::Sample(s, f) => (&s.name, f.as_ref().map(Vec::len)).hash(&mut h),
            }
        }
        h.finish()
    }

    /// Записать разговор, если в нём что-то изменилось.
    pub(super) fn keep_chat(&mut self) {
        let asked = self.msgs.iter().filter(|m| matches!(m, Msg::User { .. })).count();
        let mark = self.mark();
        if asked == 0 || mark == self.kept || !self.sh.cfg.lock().unwrap().history {
            return;
        }
        let msgs = self.msgs.iter().map(|m| match m {
            Msg::User { text, attached, again: Some(a) } => {
                let again = Again { at: a.at.map(|n| self.history.place(n)), ..(**a).clone() };
                Msg::User { text: text.clone(), attached: attached.clone(), again: Some(Box::new(again)) }
            }
            m => m.clone(),
        });
        let head = Head { id: self.chat.clone(), title: title(&self.msgs), at: now(), asked, local: matches!(self.history, Memory::Local(_)), place: self.place.clone() };
        let c = Chat { head, msgs: msgs.collect(), memory: self.history.plain() };
        self.kept = mark;
        if let Err(e) = save(&self.chats, &c) {
            self.notice = Some(e);
        }
    }

    /// Продолжить прошлый разговор.
    pub(super) fn open_chat(&mut self, id: &str) {
        if self.running.is_some() || self.applying || id == self.chat && !self.msgs.is_empty() {
            return;
        }
        self.keep_chat();
        let c = match load(&self.chats, id) {
            Ok(c) => c,
            Err(e) => return self.notice = Some(e),
        };
        self.clear();
        let (backend, place) = { let c = self.sh.cfg.lock().unwrap(); (c.backend, crate::server::place(&c)) };
        (self.chat, self.msgs) = (id.to_owned(), c.msgs);
        self.made = self.msgs.iter().rev().find_map(|m| if let Msg::Made(m) = m { Some(m.clone()) } else { None });
        // Сказанное одной модели другому серверу само не уходит. На этот компьютер вернуть можно всё.
        if c.head.local && backend == Backend::Claude || !place.is_empty() && c.head.place != place {
            self.forget_memory();
            self.msgs.push(Msg::Tool("Этот разговор вели с другой моделью. Нынешняя его не видит: прежние вопросы и код ей не отправлены".into()));
        } else {
            self.history = Memory::restore(backend, c.memory);
        }
        self.kept = self.mark();
        self.voiced.1 = self.msgs.iter().filter(|m| matches!(m, Msg::Error(_) | Msg::Check(false, _))).count();
        self.focus = true;
    }

    /// Удалить разговор. Открытый при этом закрывается.
    pub(super) fn forget_chat(&mut self, id: &str) -> Result<(), String> {
        remove(&self.chats, id)?;
        if id == self.chat {
            self.clear();
        }
        Ok(())
    }

    /// Память модели началась заново: места прежних вопросов в ней не найти.
    pub(super) fn forget_memory(&mut self) {
        for m in &mut self.msgs {
            if let Msg::User { again: Some(a), .. } = m {
                a.at = None;
            }
        }
    }

    /// Задать вопрос заново: тот же или исправленный. Всё после него уходит, прежний вариант остаётся в истории.
    pub(super) fn retry(&mut self, i: usize, text: &str, code: Option<window::Code>) {
        if self.running.is_some() || self.applying {
            return;
        }
        let Some(Msg::User { text: shown, again: Some(a), .. }) = self.msgs.get(i) else { return };
        let (shown, a, text) = (shown.clone(), (**a).clone(), text.trim());
        if text.is_empty() {
            return;
        }
        let same = text == shown.trim() || text == a.prompt.trim();
        let prompt = if same { a.prompt.clone() } else { text.to_owned() };
        let title = (same && a.prompt.trim() != shown.trim()).then_some(shown);
        // Проверяем всё заранее: после удаления ответов отступать некуда.
        if a.how == How::Desk && code.is_none() {
            return self.notice = Some("Откройте код в редакторе: этот вопрос меняет его".into());
        }
        if self.sh.cfg.lock().unwrap().backend == Backend::Claude
            && let Err(e) = ai::client()
        {
            return self.notice = Some(e);
        }
        if self.msgs[i + 1..].iter().any(|m| matches!(m, Msg::User { .. })) {
            self.keep_chat();
            self.chat = new_id();
        }
        self.msgs.truncate(i);
        match a.at {
            Some(n) => self.history.truncate(n),
            None => {
                self.history = Memory::new(self.sh.cfg.lock().unwrap().backend);
                self.forget_memory();
            }
        }
        self.notice = None;
        self.attached.clear();
        let title = title.as_deref();
        if a.how == How::Desk {
            let Some(c) = code else { return };
            self.mode = None;
            return self.desk_ask(prompt, title, c);
        }
        self.attached.extend(a.codes.iter().map(|(t, c)| Attachment { kind: Kind::Module, title: t.clone(), text: c.clone() }));
        match a.how {
            How::Edit => {
                self.mode = None;
                self.edit(prompt, title);
            }
            How::Processing | How::Report => {
                let kind = if a.how == How::Report { spec::Kind::Report } else { spec::Kind::Processing };
                self.made = if a.prev { self.msgs.iter().rev().find_map(|m| if let Msg::Made(m) = m { Some(m.clone()) } else { None }) } else { None };
                self.mode = Some(Mode::Make(kind));
                self.create(kind, prompt);
            }
            _ => {
                let sample = a.sample.and_then(|n| self.msgs.iter().rev().find_map(|m| if let Msg::Sample(s, _) = m && s.name == n { Some(s.clone()) } else { None }));
                self.mode = match sample {
                    Some(s) => Some(Mode::Sample(s)),
                    None => self.mode.take().filter(|m| *m == Mode::Ask),
                };
                self.ask(prompt, title);
            }
        }
    }

    /// Запомнить, что последний вопрос был о коде редактора: повторять его нужно с новым кодом.
    pub(super) fn from_desk(&mut self, prompt: &str) {
        let at = Some(self.history.len());
        if self.running.is_some()
            && let Some(Msg::User { again: again @ None, .. }) = self.msgs.iter_mut().rev().find(|m| matches!(m, Msg::User { .. }))
        {
            *again = Some(Box::new(Again { at, how: How::Desk, prompt: prompt.to_owned(), ..Default::default() }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anthropic::types::beta::messages::BetaMessageParam as P;

    fn user(t: &str, prompt: &str, at: usize) -> Msg {
        Msg::User { text: t.into(), attached: "модуль, строк: 3".into(), again: Some(Box::new(Again { at: Some(at), prompt: prompt.into(), codes: vec![("модуль".into(), "А = \"1\";\n".into())], ..Default::default() })) }
    }

    #[test]
    fn keeps_and_finds_chats() {
        let dir = std::env::temp_dir().join(format!("ai1c-chats-{}", new_id()));
        assert_eq!(list(&dir, "", 9)["total"], 0);
        let head = |id: &str, title: &str, at| Head { id: id.into(), title: title.into(), at, asked: 1, local: true, place: String::new() };
        let review = Review::new("метод А".into(), "А\nБ".into(), "А\nВ", None);
        let msgs = vec![user("Ошибки", "Найди ошибки", 0), Msg::Bot("Здесь запрос \"в цикле\" лишний\nвторая строка".into()), Msg::Check(false, "строка 3".into()), Msg::Review(Box::new(review)), Msg::Sample(Box::default(), Some(vec!["а".into()]))];
        assert_eq!(title(&msgs), "Ошибки: модуль, строк: 3");
        save(&dir, &Chat { head: head("1-1", "Первый", 5), msgs, memory: vec![("user".into(), "привет".into())] }).unwrap();
        save(&dir, &Chat { head: head("2-1", "Второй", 9), msgs: vec![], memory: vec![] }).unwrap();
        let v = list(&dir, "", 9);
        assert_eq!((v["total"].as_u64(), v["list"][0]["title"].as_str()), (Some(2), Some("Второй")));
        assert_eq!(list(&dir, "", 1)["list"].as_array().unwrap().len(), 1);
        // Ищем и в заголовке, и в ответах, служебные слова файла не находим.
        assert_eq!(list(&dir, "ПЕРВ", 9)["list"][0]["id"], "1-1");
        let v = list(&dir, "ЗАПРОС \"в", 9);
        assert_eq!((v["total"].as_u64(), v["list"][0]["found"].as_str()), (Some(1), Some("Здесь запрос \"в цикле\" лишний")));
        assert_eq!(list(&dir, "memory", 9)["total"], 0);
        let c = load(&dir, "1-1").unwrap();
        assert_eq!((c.head.at, c.msgs.len(), c.memory[0].1.as_str()), (5, 5, "привет"));
        assert!(matches!(&c.msgs[0], Msg::User { again: Some(a), .. } if a.codes[0].1 == "А = \"1\";\n"));
        assert!(markdown(&c).contains("```diff\n-Б\n+В\n```"));
        for bad in ["../config", "", "1-1.json", "a"] {
            assert!(load(&dir, bad).is_err() && remove(&dir, bad).is_err(), "{bad}");
        }
        remove(&dir, "1-1").unwrap();
        assert_eq!(list(&dir, "", 9)["total"], 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn memory_survives_as_text() {
        let m = Memory::Claude(vec![P::user("вопрос"), P::assistant("ответ"), P::user("второй")]);
        assert_eq!((m.plain().len(), m.place(2), m.plain()[1].clone()), (3, 2, ("assistant".into(), "ответ".into())));
        let Memory::Local(l) = Memory::restore(Backend::Local, m.plain()) else { panic!() };
        assert_eq!((l[1].role, l[2].text.as_str()), ("assistant", "второй"));
        assert_eq!(Memory::restore(Backend::Claude, m.plain()).plain(), m.plain());
        // Вызов инструмента и его результат в плоской памяти не нужны.
        let tool: P = serde_json::from_value(json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "a", "content": "много"}]})).unwrap();
        let m = Memory::Claude(vec![P::user("вопрос"), tool, P::assistant("ответ"), P::user("второй")]);
        assert_eq!((m.plain().len(), m.place(3)), (3, 2));
    }

    #[test]
    fn cuts_long_lines() {
        let l = format!("{}нужное слово{}", "а".repeat(80), "б".repeat(200));
        let s = around(&l, &["нужное".into()]);
        assert!(s.starts_with('…') && s.ends_with('…') && s.contains("нужное слово") && s.chars().count() == 102, "{s}");
    }
}
