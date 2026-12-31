//! Что отладка умеет сверх остановок и шагов: выбор сеансов, выполненные строки, запись хода кода,
//! запросы вместе с временными таблицами и значения переменных в виде кода 1С.
use super::*;

/// Больше стольких проходов одной строки не записываем: дальше цикл обычно повторяется.
const PASSES: u32 = 100;
/// И столько записей на весь запуск.
const RECORDS: usize = 3000;
/// Дольше этого код не замедляем, остаток выполнится без записи.
const LONG: Duration = Duration::from_secs(90);
/// Сколько строк таблицы показываем и переносим в код.
const ROWS: usize = 1000;
const CELLS: usize = 200;

// ---------- запись хода ----------
/// Строка кода, за которой следят.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Watch {
    pub line: u32,
    /// Что вычислить сразу: параметры метода или то, что он возвращает.
    pub now: Vec<String>,
    /// Что изменит эта строка. Значения видны на следующей остановке в том же методе.
    pub set: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub title: String,
    pub lines: Vec<Watch>,
}

struct Wait {
    target: String,
    depth: usize,
    title: String,
    method: String,
    line: u32,
    names: Vec<String>,
}

#[derive(Default)]
pub(super) struct Trace {
    plan: HashMap<(String, u32), Watch>,
    hits: HashMap<(String, u32), u32>,
    waits: Vec<Wait>,
    out: Vec<Value>,
    cut: bool,
    since: Option<Instant>,
}

impl Trace {
    pub(super) fn points(&self) -> impl Iterator<Item = Point> + '_ {
        self.plan.keys().map(|(t, l)| Point { title: t.clone(), line: *l, on: true, ..Default::default() })
    }
}

// ---------- выполненные строки ----------
/// Модуль и его строки: сколько раз выполнились и сколько это заняло, в миллисекундах.
pub(super) type Cover = HashMap<Id, HashMap<u32, (u64, f64)>>;

/// Заголовок модуля по его номеру. Номера ищем в выгрузке, пока не найдём все.
fn titles(want: &[Id], root: &Path) -> HashMap<Id, String> {
    let mut out = HashMap::new();
    let left = |out: &HashMap<Id, String>| want.iter().any(|i| !out.contains_key(i));
    let see = |object: &str, head: &str, tail: Option<&str>, out: &mut HashMap<Id, String>| {
        for i in want.iter().filter(|i| i.object == object) {
            let part = PARTS.iter().chain(&ROOT).find(|p| p.3 == i.property).map(|p| p.1);
            let title = match tail {
                Some(t) => format!("{head}: {t}"),
                None if i.property == COMMON => head.to_owned(),
                None if head.is_empty() => part.unwrap_or("").to_owned(),
                None if i.property == FORM => format!("{head}: Модуль формы"),
                None if i.property == COMMAND => format!("{head}: Модуль команды"),
                None => format!("{head}: {}", part.unwrap_or("Модуль")),
            };
            out.insert(i.clone(), title);
        }
    };
    let files = |d: &Path| -> Vec<PathBuf> { std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("xml"))).collect() };
    // Номер стоит в самом начале описания, весь файл не нужен.
    let first = |p: &Path| -> Option<String> {
        use std::io::Read;
        let mut b = vec![];
        std::fs::File::open(p).ok()?.take(6000).read_to_end(&mut b).ok()?;
        uuid_of(&String::from_utf8_lossy(&b), None)
    };
    let stem = |p: &Path| p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some(u) = first(&root.join("Configuration.xml")) {
        see(&u, "", None, &mut out);
    }
    let mut kinds: Vec<_> = project::kinds().collect();
    kinds.sort_by_key(|k| k.0 != "CommonModules");
    for (dir, kind) in kinds {
        if !left(&out) {
            break;
        }
        for p in files(&root.join(dir)) {
            let head = format!("{} {}", spaced(kind), stem(&p));
            if let Some(u) = first(&p) {
                see(&u, &head, None, &mut out);
            }
            let own = p.with_extension("");
            for f in files(&own.join("Forms")) {
                if let Some(u) = first(&f) {
                    see(&u, &head, Some(&format!("Форма {}", stem(&f))), &mut out);
                }
            }
            for c in std::fs::read_dir(own.join("Commands")).into_iter().flatten().flatten() {
                let name = c.file_name().to_string_lossy().into_owned();
                if let Some(u) = project::read(&p).ok().and_then(|x| uuid_of(&x, Some(&name))) {
                    see(&u, &head, Some(&format!("Команда {name}")), &mut out);
                }
            }
            if !left(&out) {
                break;
            }
        }
    }
    out
}

fn seconds(n: f64, per: f64) -> f64 {
    if per > 0.0 { n / per * 1000.0 } else { 0.0 }
}

/// Первые `n` записей: только у простого запроса, у остальных это изменило бы смысл.
fn limited(text: &str, n: usize) -> String {
    let t = crate::query::tokens(text);
    let word = |i: usize, l: &[&str]| t.get(i).is_some_and(|t| l.contains(&t.low.as_str()));
    let Some(a) = t.iter().position(|t| matches!(t.low.as_str(), "выбрать" | "select")) else { return text.to_owned() };
    if t.iter().any(|t| matches!(t.low.as_str(), "первые" | "top" | "объединить" | "union" | "итоги" | "totals")) {
        return text.to_owned();
    }
    let mut i = a;
    while word(i + 1, &["разрешенные", "allowed", "различные", "distinct"]) {
        i += 1;
    }
    let at = t[i].end();
    format!("{} ПЕРВЫЕ {n}{}", &text[..at], &text[at..])
}

/// Строка 1С в кавычках.
fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\r', "").replace('"', "\"\"").replace('\n', "\n|"))
}

/// Простое значение кодом.
fn plain_code(kind: &str, raw: &Value) -> Option<String> {
    Some(match (kind, raw) {
        ("Неопределено", _) => "Неопределено".into(),
        ("Null", _) => "Null".into(),
        ("Строка", Value::String(s)) => quoted(s),
        ("Булево", Value::Bool(b)) => if *b { "Истина" } else { "Ложь" }.into(),
        ("Число", Value::Number(n)) => n.as_f64().map(|f| format!("{f}"))?,
        ("Дата", d) => format!("'{}'", d["d"].as_str()?.chars().filter(char::is_ascii_digit).collect::<String>()),
        _ => return None,
    })
}

impl Session {
    // ---------- сеансы ----------
    /// Следить ли за этим сеансом. На чужом сервере отладки сами берём только свой.
    pub(super) fn chosen(&self, session: u32) -> bool {
        let s = self.st.lock().unwrap();
        s.picked.get(&session).copied().unwrap_or(!self.shared || s.mine == Some(session))
    }

    /// Номер сеанса, который открыл помощник.
    pub fn mine(self: &Arc<Self>, session: u32) {
        if std::mem::replace(&mut self.st.lock().unwrap().mine, Some(session)) != Some(session) {
            let me = self.clone();
            tokio::spawn(async move { me.attach_all().await });
        }
    }

    async fn attach(&self, target: &str, on: bool) {
        let _ = self.post("attachDetachDbgTargets", &format!("<attach>{on}</attach><id><id xmlns=\"{NS}debugBaseData\">{}</id></id>", esc(target))).await;
    }

    async fn attach_all(&self) {
        let list: Vec<(String, u32)> = self.st.lock().unwrap().targets.iter().map(|t| (t.id.clone(), t.session)).collect();
        for (id, session) in list {
            self.attach(&id, self.chosen(session)).await;
        }
        self.told();
    }

    /// Новый участник отладки: клиент, сервер, фоновое задание.
    pub(super) async fn joined(&self, t: &Node) {
        let id = t.str("id").to_owned();
        let session = t.str("seanceNo").parse().unwrap_or(0);
        self.attach(&id, self.chosen(session)).await;
        let mut s = self.st.lock().unwrap();
        s.targets.retain(|x| x.id != id);
        s.targets.push(Target { id, kind: kind_of(t.str("targetType")).into(), user: t.str("userName").into(), session });
        drop(s);
        self.told();
    }

    /// Кто уже работает на сервере отладки, к которому подключились.
    pub(super) async fn look(&self) -> Result<(), String> {
        let n = self.post("getDbgTargets", "").await?;
        let list: Vec<&Node> = n.get("response").into_iter().flat_map(|r| r.all("id")).collect();
        for t in list {
            self.joined(t).await;
        }
        Ok(())
    }

    /// Следить за сеансом или отпустить его.
    pub async fn choose(&self, session: u32, on: bool) -> Result<(), String> {
        let stops: Vec<String> = {
            let mut s = self.st.lock().unwrap();
            s.picked.insert(session, on);
            let ids: Vec<String> = s.targets.iter().filter(|t| t.session == session).map(|t| t.id.clone()).collect();
            if on {
                vec![]
            } else {
                let (go, stay) = std::mem::take(&mut s.stops).into_iter().partition::<Vec<_>, _>(|x| ids.contains(&x.target));
                s.stops = stay;
                go.into_iter().map(|x| x.target).collect()
            }
        };
        for t in stops {
            self.step_raw(&t, "Continue").await?;
        }
        self.attach_all().await;
        Ok(())
    }

    /// Показать другую остановку, если стоит несколько сеансов.
    pub fn turn(&self, n: u64) {
        let mut s = self.st.lock().unwrap();
        if let Some(i) = s.stops.iter().position(|x| x.n == n) {
            let x = s.stops.remove(i);
            s.stops.insert(0, x);
        }
        drop(s);
        self.told();
    }

    // ---------- выполненные строки ----------
    pub async fn measure(&self, on: bool) -> Result<(), String> {
        if on {
            self.st.lock().unwrap().cover.clear();
        }
        let body = if on { format!("<measureModeSeanceID>{}</measureModeSeanceID>", onec::uuid()) } else { String::new() };
        self.post("setMeasureMode", &body).await?;
        self.st.lock().unwrap().measuring = on;
        self.told();
        if !on {
            // Итоги 1С присылает отдельно, по одному на каждого участника.
            let t = Instant::now();
            let count = || self.st.lock().unwrap().measured;
            let mut was = count();
            let mut quiet = Instant::now();
            while t.elapsed() < Duration::from_secs(4) && (count() == 0 && t.elapsed() < Duration::from_secs(3) || quiet.elapsed() < Duration::from_millis(600)) {
                tokio::time::sleep(Duration::from_millis(60)).await;
                if count() != was {
                    was = count();
                    quiet = Instant::now();
                }
            }
        }
        self.st.lock().unwrap().measured = 0;
        Ok(())
    }

    pub(super) fn measured(&self, e: &Node) {
        let Some(m) = e.get("measure") else { return };
        let per = m.str("performanceFrequency").parse::<f64>().unwrap_or(0.0);
        let mut s = self.st.lock().unwrap();
        s.measured += 1;
        for d in m.all("moduleData") {
            let Some(i) = d.get("moduleID") else { continue };
            // Адрес обработки меняется от запуска к запуску, номер остаётся.
            let id = Id { url: String::new(), extension: i.str("extensionName").into(), object: i.str("objectID").to_lowercase(), property: i.str("propertyID").to_lowercase() };
            let lines = s.cover.entry(id).or_default();
            for l in d.all("lineInfo") {
                let n = |k: &str| l.str(k).parse::<f64>().unwrap_or(0.0);
                let x = lines.entry((n("lineNo") as u32).saturating_sub(1)).or_default();
                x.0 += n("frequency") as u64;
                x.1 += seconds(n("durability"), per);
            }
        }
    }

    /// Выполненные строки по модулям. Пустой заголовок у кода из редактора.
    pub async fn covered(&self) -> Result<Value, String> {
        let (cover, own, known, root) = {
            let s = self.st.lock().unwrap();
            let known: HashMap<Id, String> = s.known.iter().filter_map(|(t, i)| Some((i.as_ref().ok()?.clone(), t.clone()))).collect();
            (s.cover.clone(), s.last.clone(), known, s.root.clone())
        };
        let mine = |i: &Id| own.as_ref().is_some_and(|o| o.0 == i.object && o.1 == i.property);
        let service = self.st.lock().unwrap().placed.keys().map(|k| k.to_lowercase()).collect::<Vec<_>>();
        let mut names: HashMap<Id, String> = cover.keys().filter_map(|i| Some((i.clone(), known.get(i)?.clone()))).collect();
        let want: Vec<Id> = cover.keys().filter(|i| !names.contains_key(i) && !mine(i) && !service.contains(&i.object) && i.extension.is_empty()).cloned().collect();
        if let (false, Some(r)) = (want.is_empty(), root) {
            names.extend(tokio::task::spawn_blocking(move || titles(&want, &r)).await.map_err(|e| e.to_string())?);
        }
        let total = own.as_ref().map_or(0, |o| o.2);
        let mut out: Vec<Value> = cover
            .iter()
            .filter_map(|(i, l)| {
                let title = if mine(i) { String::new() } else { names.get(i)?.clone() };
                let mut l: Vec<(&u32, &(u64, f64))> = l.iter().filter(|x| !mine(i) || *x.0 < total).collect();
                l.sort_by_key(|x| x.0);
                (!l.is_empty()).then(|| json!({"title": title, "lines": l.iter().map(|(n, (c, ms))| json!([n, c, (ms * 1000.0).round() / 1000.0])).collect::<Vec<_>>()}))
            })
            .collect();
        out.sort_by(|a, b| a["title"].as_str().cmp(&b["title"].as_str()));
        Ok(out.into())
    }

    // ---------- запись хода ----------
    /// Приготовиться записать следующий запуск. Возвращает модули, которых нет в выгрузке.
    pub async fn trace(&self, plan: Vec<Plan>, root: Option<PathBuf>, outer: Option<PathBuf>) -> Result<(), String> {
        let mut t = Trace::default();
        for p in &plan {
            t.plan.extend(p.lines.iter().map(|l| ((p.title.clone(), l.line), l.clone())));
        }
        let mut s = self.st.lock().unwrap();
        if !s.stops.is_empty() {
            return Err("Сначала закончите текущую остановку: Shift+F5".into());
        }
        for p in plan.iter().filter(|p| !p.title.is_empty()) {
            s.known.entry(p.title.clone()).or_insert_with(|| id_of(&p.title, root.as_deref(), outer.as_deref()));
        }
        s.muted = false;
        s.trace = Some(t);
        Ok(())
    }

    /// Забрать записанное.
    pub async fn traced(&self) -> Value {
        let t = self.st.lock().unwrap().trace.take();
        let _ = self.push().await;
        t.map_or(Value::Null, |t| json!({"cut": t.cut, "list": t.out}))
    }

    /// Остановка во время записи: запомнить значения и сразу идти дальше.
    pub(super) async fn note_down(&self, target: &str, frames: &[Frame], error: &str) {
        let top = &frames[0];
        let depth = frames.len();
        let title = if top.own { String::new() } else { top.title.clone() };
        let key = (title.clone(), top.line - 1);
        let (ready, watch, dropped) = {
            let mut s = self.st.lock().unwrap();
            let Some(t) = &mut s.trace else { return };
            // Из более глубоких методов уже вышли.
            t.waits.retain(|w| w.target != target || w.depth <= depth);
            let mut ready = vec![];
            let mut i = 0;
            while i < t.waits.len() {
                let w = &t.waits[i];
                if w.target == target && w.depth == depth && w.title == title && w.method == top.method { ready.push(t.waits.remove(i)) } else { i += 1 }
            }
            let mut dropped = false;
            let watch = t.plan.get(&key).cloned();
            if watch.is_some() {
                let n = t.hits.entry(key.clone()).or_default();
                *n += 1;
                if *n >= PASSES {
                    t.plan.remove(&key);
                    dropped = true;
                }
            }
            let old = t.since.get_or_insert_with(Instant::now).elapsed() > LONG;
            if (t.out.len() >= RECORDS || old) && !t.plan.is_empty() {
                t.plan.clear();
                dropped = true;
            }
            t.cut |= dropped;
            if let Some(w) = watch.as_ref().filter(|w| !dropped && error.is_empty() && !w.set.is_empty())
            {
                t.waits.push(Wait { target: target.to_owned(), depth, title: title.clone(), method: top.method.clone(), line: top.line - 1, names: w.set.clone() });
            }
            (ready, watch, dropped)
        };
        let mut out = vec![];
        for w in ready {
            out.push(json!({"t": title, "m": top.method, "d": depth, "l": w.line, "v": self.brief(target, &w.names).await}));
        }
        if let Some(w) = watch
            && !w.now.is_empty()
        {
            out.push(json!({"t": title, "m": top.method, "d": depth, "l": top.line - 1, "now": true, "v": self.brief(target, &w.now).await}));
        }
        if !error.is_empty() {
            out.push(json!({"t": title, "m": top.method, "d": depth, "l": top.line - 1, "error": error, "v": []}));
        }
        if let Some(t) = &mut self.st.lock().unwrap().trace {
            t.out.extend(out);
        }
        if dropped {
            let _ = self.push().await;
        }
    }

    /// Имя, тип, значение словами и отпечаток содержимого.
    async fn brief(&self, target: &str, names: &[String]) -> Vec<Value> {
        let mut out = vec![];
        for n in names {
            let Ok(v) = self.calc(target, 0, &[n.as_str().into()], "context").await else { continue };
            if let Some(e) = v["error"].as_str() {
                out.push(json!([n, "", format!("‹{e}›"), ""]));
                continue;
            }
            let kind = v["type"].as_str().unwrap_or("").to_owned();
            let mut text: String = v["text"].as_str().unwrap_or("").chars().take(300).collect();
            let mut mark = String::new();
            if v["more"] == true {
                let count = self.calc(target, 0, &[format!("{n}.Количество()").into()], "context").await.ok().and_then(|c| c["raw"].as_f64());
                if let Some(c) = count {
                    text = format!("{kind}, элементов: {c}");
                }
                if count.is_none_or(|c| c <= 300.0)
                    && let Ok(x) = self.calc(target, 0, &[format!("ЗначениеВСтрокуВнутр({n})").into()], "context").await
                    && let Some(x) = x["raw"].as_str()
                {
                    use sha2::{Digest, Sha256};
                    mark = Sha256::digest(x.as_bytes()).iter().take(6).map(|b| format!("{b:02x}")).collect();
                }
            } else if text.is_empty() {
                text = kind.clone();
            }
            out.push(json!([n, kind, text, mark]));
        }
        out
    }

    // ---------- запрос ----------
    /// Выполнить запрос из переменной и показать его временные таблицы. Сам запрос остаётся прежним.
    pub async fn query(&self, level: usize, path: &[Value]) -> Result<Value, String> {
        if !path.iter().all(Value::is_string) {
            return Err("Запрос из строки коллекции сначала присвойте переменной".into());
        }
        let sub = |n: &str| path.iter().cloned().chain([Value::from(n)]).collect::<Vec<_>>();
        let text = self.eval(level, &sub("Текст"), "context").await?;
        let text = text["raw"].as_str().filter(|t| !t.trim().is_empty()).ok_or("В запросе ещё нет текста")?.to_owned();
        let parts = crate::console::split(&text);
        let manager = self.eval(level, &sub("МенеджерВременныхТаблиц"), "context").await?;
        let had = manager["type"] != "Неопределено";
        if let Some(e) = manager["error"].as_str() {
            return Err(e.to_owned());
        }
        let there = if had { self.temps(level, &sub("МенеджерВременныхТаблиц")).await? } else { vec![] };
        let is = |l: &[String], n: &str| l.iter().any(|x| x.to_lowercase() == n.to_lowercase());
        let mut made: Vec<String> = vec![];
        let mut out: Vec<Value> = vec![];
        if !had {
            self.set(level, &sub("МенеджерВременныхТаблиц"), "Новый МенеджерВременныхТаблиц").await?;
        }
        let run = async |t: &str, rows: bool| -> Result<Value, String> {
            self.set(level, &sub("Текст"), &format!("\"{}\"", t.replace('"', "\"\""))).await?;
            let mut p = path.to_vec();
            // Имена в пути вычисляет сама 1С, поэтому вызов дописываем к последнему.
            let last = p.pop().and_then(|x| x.as_str().map(str::to_owned)).ok_or("Запрос нужно выбрать по имени")?;
            p.push(format!("{last}.Выполнить(){}", if rows { ".Выгрузить()" } else { "" }).into());
            if p.len() > 1 {
                p = vec![p.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(".").into()];
            }
            let v = self.eval(level, &p, if rows { "collection" } else { "context" }).await?;
            match v["error"].as_str() {
                Some(e) => Err(e.to_owned()),
                None => Ok(v["items"].clone()),
            }
        };
        for p in &parts {
            let (t, temp) = (p["text"].as_str().unwrap_or(""), p["temp"].as_str().unwrap_or(""));
            let first = crate::query::tokens(t).into_iter().find(|t| t.kind != crate::query::Kind::Comment).map(|t| t.low).unwrap_or_default();
            // Таблицы, которые код уже создал, не трогаем и не удаляем.
            if matches!(first.as_str(), "уничтожить" | "drop") {
                continue;
            }
            let r = if temp.is_empty() {
                run(&limited(t, ROWS), true).await
            } else {
                let ready = is(&there, temp) || is(&made, temp);
                let r = if ready { Ok(Value::Null) } else { run(t, false).await };
                match r {
                    Ok(_) => {
                        if !ready {
                            made.push(temp.to_owned());
                        }
                        run(&format!("ВЫБРАТЬ ПЕРВЫЕ {ROWS} * ИЗ {temp}"), true).await
                    }
                    e => e,
                }
            };
            let failed = r.is_err();
            out.push(match r {
                Ok(items) => json!({"name": temp, "line": p["line"], "items": items, "was": is(&there, temp)}),
                Err(e) => json!({"name": temp, "line": p["line"], "error": e}),
            });
            if failed {
                break;
            }
        }
        // Возвращаем всё, как было, даже если запрос не выполнился.
        let mut left = vec![];
        if had {
            for t in made.iter().rev() {
                if let Err(e) = run(&format!("УНИЧТОЖИТЬ {t}"), false).await {
                    left.push(format!("временная таблица {t} осталась ({e})"));
                }
            }
        } else if let Err(e) = self.set(level, &sub("МенеджерВременныхТаблиц"), "Неопределено").await {
            left.push(format!("менеджер временных таблиц остался ({e})"));
        }
        if let Err(e) = self.set(level, &sub("Текст"), &format!("\"{}\"", text.replace('"', "\"\""))).await {
            left.push(format!("текст запроса не вернулся ({e})"));
        }
        // Таблицы менеджера, которых в самом запросе нет.
        let shown: Vec<String> = out.iter().filter_map(|x| Some(x["name"].as_str()?.to_owned())).collect();
        if had {
            for (i, n) in there.iter().enumerate().filter(|x| !is(&shown, x.1)) {
                out.push(json!({"name": n, "was": true, "items": self.temp(level, &sub("МенеджерВременныхТаблиц"), i).await?}));
            }
        }
        Ok(json!({"parts": out, "left": left.join("; ")}))
    }

    /// Временные таблицы менеджера.
    pub async fn tables(&self, level: usize, path: &[Value]) -> Result<Value, String> {
        let mut out = vec![];
        for (i, n) in self.temps(level, path).await?.iter().enumerate() {
            out.push(json!({"name": n, "was": true, "items": self.temp(level, path, i).await?}));
        }
        Ok(json!({"parts": out, "left": ""}))
    }

    async fn temps(&self, level: usize, path: &[Value]) -> Result<Vec<String>, String> {
        let p: Vec<Value> = path.iter().cloned().chain(["Таблицы".into()]).collect();
        let v = self.eval(level, &p, "collection").await?;
        if let Some(e) = v["error"].as_str() {
            return Err(e.to_owned());
        }
        let at = v["items"]["columns"].as_array().and_then(|c| c.iter().position(|c| c["name"] == "ПолноеИмя")).unwrap_or(0);
        Ok(v["items"]["rows"].as_array().into_iter().flatten().filter_map(|r| r[at].as_str().map(str::to_owned)).collect())
    }

    async fn temp(&self, level: usize, path: &[Value], i: usize) -> Result<Value, String> {
        let base = path.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(".");
        let v = self.eval(level, &[format!("{base}.Таблицы[{i}].ПолучитьДанные().Выгрузить()").into()], "collection").await?;
        Ok(match v["error"].as_str() {
            Some(e) => return Err(e.to_owned()),
            None => v["items"].clone(),
        })
    }

    // ---------- значения кодом ----------
    /// Код 1С, который снова создаст такое же значение в переменной `name`.
    pub async fn code(&self, level: usize, name: &str) -> Result<Vec<String>, String> {
        let t = self.target()?;
        let mut out = vec![];
        let e = self.build(&t, level, name.to_owned(), name.to_owned(), 0, &mut out).await?;
        if e != name {
            out.push(format!("{name} = {e};"));
        }
        Ok(out)
    }

    async fn one(&self, t: &str, level: usize, expr: &str) -> Result<String, String> {
        let v = self.calc(t, level, &[expr.into()], "context").await?;
        match (v["error"].as_str(), v["raw"].as_str()) {
            (Some(e), _) => Err(e.to_owned()),
            (_, Some(s)) => Ok(s.to_owned()),
            _ => Ok(v["text"].as_str().unwrap_or("").to_owned()),
        }
    }

    /// Выражение для значения. Составное значение сначала собирается строками в `out`, тогда ответ это имя.
    async fn build(&self, t: &str, level: usize, expr: String, name: String, depth: u8, out: &mut Vec<String>) -> Result<String, String> {
        let v = self.calc(t, level, &[expr.as_str().into()], "context").await?;
        if let Some(e) = v["error"].as_str() {
            return Err(format!("{expr}: {e}"));
        }
        let kind = v["type"].as_str().unwrap_or("").to_owned();
        if matches!(kind.as_str(), "МенеджерВременныхТаблиц" | "Запрос") {
            return Err(format!("«{name}» ({kind}) нельзя записать в тест: такое значение живёт только во время работы кода"));
        }
        if kind == "Число" {
            // Число целиком, без пробелов и округления.
            return self.one(t, level, &format!("XMLСтрока({expr})")).await;
        }
        if let Some(c) = plain_code(&kind, &v["raw"]) {
            return Ok(c);
        }
        let count = async || self.calc(t, level, &[format!("{expr}.Количество()").into()], "context").await.ok().and_then(|c| c["raw"].as_f64()).unwrap_or(0.0) as usize;
        let mut lines = vec![];
        let built = match kind.as_str() {
            "Структура" if depth < 3 && count().await <= 60 => {
                lines.push(format!("{name} = Новый Структура;"));
                for f in v["fields"].as_array().into_iter().flatten().filter_map(|f| f["name"].as_str()) {
                    let x = Box::pin(self.build(t, level, format!("{expr}.{f}"), format!("{name}_{f}"), depth + 1, &mut lines)).await?;
                    lines.push(format!("{name}.Вставить(\"{f}\", {x});"));
                }
                true
            }
            "Массив" if depth < 3 && count().await <= 60 => {
                lines.push(format!("{name} = Новый Массив;"));
                for i in 0..count().await {
                    let x = Box::pin(self.build(t, level, format!("{expr}[{i}]"), format!("{name}_{i}"), depth + 1, &mut lines)).await?;
                    lines.push(format!("{name}.Добавить({x});"));
                }
                true
            }
            "ТаблицаЗначений" if count().await <= CELLS => {
                let v = self.calc(t, level, &[expr.as_str().into()], "collection").await?;
                table_code(&name, &v["items"]).map(|l| lines.extend(l)).is_some()
            }
            _ => false,
        };
        if built {
            out.extend(lines);
            return Ok(name);
        }
        // Ссылка и значение перечисления.
        if let (Ok(full), Ok(id)) = (self.one(t, level, &format!("{expr}.Метаданные().ПолноеИмя()")).await, self.one(t, level, &format!("XMLСтрока({expr})")).await)
            && let Some((k, n)) = full.split_once('.')
            && let Some((many, _)) = crate::meta::MANAGERS.iter().find(|m| m.1 == k)
        {
            if id.len() == 36 && id.bytes().filter(|b| *b == b'-').count() == 4 {
                return Ok(if id.starts_with("00000000-0000-0000-0000-0000") { format!("{many}.{n}.ПустаяСсылка()") } else { format!("{many}.{n}.ПолучитьСсылку(Новый УникальныйИдентификатор(\"{id}\"))") });
            }
            if k == "Перечисление" {
                return Ok(if id.is_empty() { format!("{many}.{n}.ПустаяСсылка()") } else { format!("{many}.{n}.{id}") });
            }
        }
        // Всё остальное 1С умеет записать своей строкой. Длинную сервер отладки обрежет, такую не берём.
        match self.one(t, level, &format!("ЗначениеВСтрокуВнутр({expr})")).await {
            Ok(s) if s.starts_with('{') && s.chars().count() < 19_000 => Ok(format!("ЗначениеИзСтрокиВнутр({})", quoted(&s))),
            Ok(_) => Err(format!("«{name}» слишком большое, чтобы записать его в тест")),
            Err(_) => Err(format!("«{name}» ({kind}) нельзя записать в тест: такое значение живёт только во время работы кода")),
        }
    }
}

/// Таблица с простыми значениями кодом. Остальные ячейки кодом не выразить.
fn table_code(name: &str, items: &Value) -> Option<Vec<String>> {
    let columns: Vec<(&str, &str)> = items["columns"].as_array()?.iter().map(|c| (c["name"].as_str().unwrap_or(""), c["type"].as_str().unwrap_or(""))).collect();
    let rows = items["rows"].as_array()?;
    if rows.is_empty() || columns.is_empty() || rows.len() * columns.len() > CELLS {
        return None;
    }
    let mut out = vec![format!("{name} = Новый ТаблицаЗначений;")];
    out.extend(columns.iter().map(|c| format!("{name}.Колонки.Добавить(\"{}\");", c.0)));
    let row = format!("Строка{name}");
    for r in rows {
        out.push(format!("{row} = {name}.Добавить();"));
        for (c, v) in columns.iter().zip(r.as_array()?) {
            out.push(format!("{row}.{} = {};", c.0, plain_code(c.1, v).filter(|x| x != "Неопределено")?));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_values_as_code() {
        assert_eq!(quoted("а\"б\nв"), "\"а\"\"б\n|в\"");
        assert_eq!(plain_code("Дата", &json!({"d": "2026-01-02 03:04:05"})).unwrap(), "'20260102030405'");
        assert_eq!(plain_code("Число", &json!(2.5)).unwrap(), "2.5");
        assert!(plain_code("СправочникСсылка.Товары", &json!("Стол")).is_none());
        let t = json!({"columns": [{"name": "Цена", "type": "Число"}], "rows": [[5.0]]});
        assert_eq!(table_code("Т", &t).unwrap(), ["Т = Новый ТаблицаЗначений;", "Т.Колонки.Добавить(\"Цена\");", "СтрокаТ = Т.Добавить();", "СтрокаТ.Цена = 5;"]);
        // Пустая ячейка или ссылка: такую таблицу 1С запишет своей строкой.
        assert!(table_code("Т", &json!({"columns": [{"name": "Цена", "type": "Число"}], "rows": [[null]]})).is_none());
        assert!(table_code("Т", &json!({"columns": [{"name": "Товар", "type": "СправочникСсылка"}], "rows": [["Стол"]]})).is_none());
    }

    #[test]
    fn limits_only_simple_queries() {
        assert_eq!(limited("ВЫБРАТЬ РАЗРЕШЕННЫЕ РАЗЛИЧНЫЕ А ИЗ Б", 10), "ВЫБРАТЬ РАЗРЕШЕННЫЕ РАЗЛИЧНЫЕ ПЕРВЫЕ 10 А ИЗ Б");
        for t in ["ВЫБРАТЬ ПЕРВЫЕ 5 А ИЗ Б", "ВЫБРАТЬ А ИЗ Б ОБЪЕДИНИТЬ ВСЕ ВЫБРАТЬ В ИЗ Г", "ВЫБРАТЬ А ИЗ Б ИТОГИ СУММА(А) ПО ОБЩИЕ"] {
            assert_eq!(limited(t, 10), t);
        }
    }

    #[test]
    fn names_covered_modules() {
        let root = crate::meta::tests::sample("cover");
        let u = |n: u8| format!("00000000-0000-0000-0000-0000000001{n:02}");
        let put = |p: &str, t: String| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        put("CommonModules/Скидки.xml", format!("<CommonModule uuid=\"{}\">", u(1)));
        put("Catalogs/Полки.xml", format!("<Catalog uuid=\"{}\">", u(2)));
        put("Catalogs/Полки/Forms/Список.xml", format!("<Form uuid=\"{}\">", u(3)));
        let id = |n: u8, p: &str| Id { object: u(n), property: p.into(), ..Default::default() };
        let want = [id(1, COMMON), id(2, OBJECT), id(2, PARTS[1].3), id(3, FORM), id(9, COMMON)];
        let got = titles(&want, &root);
        let name = |i: usize| got.get(&want[i]).map(String::as_str);
        assert_eq!((name(0), name(1), name(2), name(3), name(4)), (Some("Общий модуль Скидки"), Some("Справочник Полки: Модуль объекта"), Some("Справочник Полки: Модуль менеджера"), Some("Справочник Полки: Форма Список"), None));
        // Заголовок ведёт обратно в тот же модуль.
        for i in 0..4 {
            assert_eq!(id_of(name(i).unwrap(), Some(&root), None).unwrap(), want[i]);
        }
    }
}
