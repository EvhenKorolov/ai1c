//! Сервер модели по адресу: Ollama, LM Studio, vLLM, корпоративный шлюз или облако с тем же протоколом чата.
use crate::config::Config;
use serde_json::{Value, json};
use std::time::Duration;

/// Готовые адреса: название, адрес, нужен ли обычно ключ.
pub const PRESETS: [(&str, &str); 2] = [("Ollama", "http://localhost:11434/v1"), ("LM Studio", "http://localhost:1234/v1")];

/// Привести адрес к виду, к которому дописывают /chat/completions.
pub fn tidy(url: &str) -> Result<String, String> {
    let t = url.trim().trim_end_matches('/');
    let t = t.strip_suffix("/chat/completions").unwrap_or(t);
    let full = if t.contains("://") { t.to_owned() } else { format!("http://{t}") };
    let u = reqwest::Url::parse(&full).map_err(|_| "Адрес написан с ошибкой. Пример: http://localhost:11434/v1".to_owned())?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err("Адрес начинается с http:// или https://".into());
    }
    if !u.username().is_empty() || u.password().is_some() || u.query().is_some() {
        return Err("Ключ в адрес не пишите, для него есть отдельное поле".into());
    }
    // У Ollama и LM Studio без пути отвечает не тот протокол.
    Ok(if u.path() == "/" { format!("{}/v1", full.trim_end_matches('/')) } else { full })
}

/// Протокол, имя и порт: к ним привязан ключ и память разговора.
pub fn origin(url: &str) -> String {
    reqwest::Url::parse(url).map(|u| u.origin().ascii_serialization()).unwrap_or_default()
}

/// Сервер стоит на этом же компьютере.
pub fn near(url: &str) -> bool {
    let host = reqwest::Url::parse(url).ok().and_then(|u| u.host_str().map(|h| h.trim_matches(['[', ']']).to_owned())).unwrap_or_default();
    host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback())
}

pub fn client(url: &str) -> Result<reqwest::Client, String> {
    let mut b = reqwest::Client::builder().user_agent(concat!("ai1c/", env!("CARGO_PKG_VERSION"))).connect_timeout(Duration::from_secs(15))
        // Большую модель сервер загружает минутами, и всё это время молчит.
        .read_timeout(Duration::from_secs(600))
        // Код и ключ идут только туда, куда указал человек.
        .redirect(reqwest::redirect::Policy::none());
    if near(url) {
        b = b.no_proxy();
    }
    b.build().map_err(|e| e.to_string())
}

/// Ошибка словами. Ключ в неё попасть не может, а ответ сервера бывает целой страницей.
pub fn explain(code: u16, said: &str, model: &str) -> String {
    let v: Value = serde_json::from_str(said).unwrap_or(Value::Null);
    let text = v["error"]["message"].as_str().or(v["error"].as_str()).or(v["message"].as_str()).unwrap_or("").chars().take(300).collect::<String>();
    let head = match code {
        401 | 403 => "Сервер модели не принял ключ".into(),
        404 => format!("На сервере нет модели «{model}» или адрес указан неверно"),
        429 => "Сервер модели просит подождать: слишком много запросов или закончился баланс".into(),
        300..=399 => "Сервер модели перенаправляет на другой адрес. Укажите в настройках конечный".into(),
        _ => format!("Сервер модели вернул ошибку {code}"),
    };
    if text.is_empty() { head } else { format!("{head}: {text}") }
}

pub fn lost(url: &str, e: reqwest::Error) -> String {
    // Единственное, что не собирается в запрос, это ключ с посторонними знаками.
    if e.is_builder() {
        return "В ключе доступа есть лишние знаки: русские буквы или перенос строки. Введите его ещё раз".into();
    }
    let why = if e.is_timeout() { "не ответил вовремя" } else { "не отвечает" };
    format!("Сервер модели {} {why}. Проверьте, что он запущен, и адрес в настройках, раздел «Модели»", origin(url))
}

/// Убрать из просьбы то, чего этот сервер не понимает. false: менять больше нечего.
pub fn relax(body: &mut Value, said: &str) -> bool {
    let said = said.to_lowercase();
    let Some(o) = body.as_object_mut() else { return false };
    if said.contains("max_tokens") && !o.contains_key("max_completion_tokens")
        && let Some(n) = o.remove("max_tokens")
    {
        o.insert("max_completion_tokens".into(), n);
        return true;
    }
    for k in ["temperature", "top_p"] {
        if said.contains(k) && o.remove(k).is_some() {
            return true;
        }
    }
    // Ответ по схеме умеют не все: тогда просим о том же словами.
    if ["response_format", "json_schema", "schema", "grammar"].iter().any(|w| said.contains(w))
        && let Some(f) = o.remove("response_format")
    {
        if let Some(t) = o.get_mut("messages").and_then(|m| m[0].get_mut("content")) {
            *t = json!(format!("{}\n\nОтвет: один объект JSON по этой схеме, без пояснений и без ```:\n{}", t.as_str().unwrap_or(""), f["json_schema"]["schema"]));
        }
        return true;
    }
    false
}

/// Убирает рассуждения <think>, которые некоторые модели пишут прямо в ответ.
#[derive(Default)]
pub struct Quiet {
    inside: bool,
    begun: bool,
    after: bool,
    held: String,
}

impl Quiet {
    pub fn feed(&mut self, t: &str) -> String {
        self.held.push_str(t);
        if !self.begun {
            let s = self.held.trim_start();
            if s.is_empty() || s.len() < 7 && "<think>".starts_with(s) {
                return String::new();
            }
            self.begun = true;
            self.inside = s.starts_with("<think>");
        }
        if self.inside {
            let Some(i) = self.held.find("</think>") else { return String::new() };
            self.held.drain(..i + 8);
            (self.inside, self.after) = (false, true);
        }
        if self.after {
            // Пустые строки между рассуждениями и ответом могут прийти отдельными кусками.
            self.held = self.held.trim_start().to_owned();
            self.after = self.held.is_empty();
        }
        std::mem::take(&mut self.held)
    }
    /// Ответ кончился раньше, чем стало ясно, рассуждение ли это.
    pub fn rest(&mut self) -> String {
        if self.inside { String::new() } else { std::mem::take(&mut self.held) }
    }
}

/// Список моделей сервера: заодно проверка связи и ключа.
pub async fn models(url: &str, key: &str) -> Result<Vec<String>, String> {
    let mut q = client(url)?.get(format!("{url}/models")).timeout(Duration::from_secs(20));
    if !key.is_empty() {
        q = q.bearer_auth(key);
    }
    let r = q.send().await.map_err(|e| lost(url, e))?;
    let code = r.status();
    let text = r.text().await.map_err(|e| lost(url, e))?;
    if !code.is_success() {
        return Err(explain(code.as_u16(), &text, ""));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| "По этому адресу отвечает не сервер модели. Обычно адрес заканчивается на /v1".to_owned())?;
    let mut list: Vec<String> = v["data"].as_array().ok_or("По этому адресу отвечает не сервер модели. Обычно адрес заканчивается на /v1")?.iter().filter_map(|m| m["id"].as_str().map(str::to_owned)).collect();
    list.sort();
    Ok(list)
}

/// Где на самом деле отвечает модель. Пусто: на этом компьютере.
pub fn place(c: &Config) -> String {
    match c.backend {
        crate::config::Backend::Server if !near(&c.server_url) => origin(&c.server_url),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Engine;
    use std::io::{Read, Write};

    #[test]
    fn tidies_addresses() {
        assert_eq!(tidy(" localhost:11434/ ").unwrap(), "http://localhost:11434/v1");
        assert_eq!(tidy("https://a.example/api/v1/chat/completions").unwrap(), "https://a.example/api/v1");
        assert!(tidy("ftp://a").is_err() && tidy("https://user:pass@a/v1").is_err() && tidy("https://a/v1?key=1").is_err() && tidy("").is_err());
        assert!(near("http://localhost:1/v1") && near("http://127.0.0.1/v1") && near("http://[::1]:5/v1"));
        assert!(!near("http://localhost.evil.example/v1") && !near("http://192.168.0.5/v1") && !near(""));
        assert_eq!(origin("https://a.example/v1"), "https://a.example");
    }
    #[test]
    fn hides_thinking() {
        let go = |parts: &[&str]| { let mut q = Quiet::default(); parts.iter().map(|p| q.feed(p)).collect::<String>() + &q.rest() };
        assert_eq!(go(&["<th", "ink>ду", "маю</thi", "nk>\n", "\nОтвет", " <think>"]), "Ответ <think>");
        assert_eq!(go(&["Отв", "ет"]), "Ответ");
        assert_eq!(go(&["<"]), "<");
        assert_eq!(go(&["<think>не кончил"]), "");
    }
    #[test]
    fn relaxes_request() {
        let mut b = json!({"messages": [{"role": "system", "content": "С"}], "max_tokens": 5, "temperature": 0.1, "response_format": {"json_schema": {"schema": {"type": "object"}}}});
        assert!(relax(&mut b, "Unsupported parameter: 'max_tokens'"));
        assert_eq!(b["max_completion_tokens"], 5);
        assert!(relax(&mut b, "temperature must be 1") && b.get("temperature").is_none());
        assert!(relax(&mut b, "This response_format type is unavailable now"));
        assert!(b["messages"][0]["content"].as_str().unwrap().contains("\"type\":\"object\""));
        assert!(!relax(&mut b, "response_format") && !relax(&mut b, "что-то ещё"));
    }

    /// Сервер, который отвечает на запросы по очереди заготовками и возвращает сами запросы.
    fn fake(replies: Vec<(u16, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", l.local_addr().unwrap());
        (url, std::thread::spawn(move || {
            replies.into_iter().map(|(code, body)| {
                let (mut s, _) = l.accept().unwrap();
                let (mut got, mut b) = (vec![], [0u8; 4096]);
                loop {
                    let n = s.read(&mut b).unwrap();
                    got.extend_from_slice(&b[..n]);
                    let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let (head, rest) = (String::from_utf8_lossy(&got[..at]).into_owned(), &got[at + 4..]);
                    let need: usize = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|n| n.trim().parse().unwrap())).unwrap_or(0);
                    if rest.len() >= need || n == 0 {
                        break;
                    }
                }
                write!(s, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                String::from_utf8_lossy(&got).into_owned()
            }).collect()
        }))
    }

    #[tokio::test]
    async fn asks_server() {
        let say = |t: &str, f: Value| format!("data: {}\n\n", json!({"choices": [{"delta": {"content": t}, "finish_reason": f}]}));
        let stream = format!("{}{}{}data: [DONE]\n\n", say("<think>а</think>", Value::Null), say("При", Value::Null), say("вет", json!("stop")));
        let (url, h) = fake(vec![(400, json!({"error": {"message": "temperature is not supported"}}).to_string()), (200, stream)]);
        let cfg = Config { backend: crate::config::Backend::Server, server_url: url, server_model: "м".into(), ..Default::default() };
        let link = Engine::new().talk(&cfg, |_| ()).await.unwrap();
        let q = crate::make::Query { system: "С".into(), prompt: "П".into(), schema: None, one_block: false };
        assert_eq!(crate::local::once(link, q, |_| ()).await.unwrap(), "Привет");
        let asked = h.join().unwrap();
        assert!(asked[0].starts_with("POST /v1/chat/completions ") && asked[0].contains("\"model\":\"м\"") && asked[0].contains("temperature"));
        // Своих настроек llama.cpp чужому серверу не шлём.
        assert!(!asked[0].contains("repeat_penalty") && !asked[0].contains("cache_prompt") && !asked[1].contains("temperature"));

        let (url, h) = fake(vec![(200, json!({"data": [{"id": "б"}, {"id": "а"}]}).to_string()), (401, "нет".into())]);
        assert_eq!(models(&url, "k1").await.unwrap(), ["а", "б"]);
        assert!(models(&url, "ключ").await.unwrap_err().contains("лишние знаки"));
        assert!(models(&url, "").await.unwrap_err().contains("ключ"));
        let asked = h.join().unwrap();
        assert!(asked[0].to_lowercase().contains("authorization: bearer") && !asked[1].to_lowercase().contains("authorization"));
    }
}
