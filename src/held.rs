//! Значения, которые человек ввёл на форме обработки или отчёта в подключённой базе.
//!
//! Их видно при наведении на реквизит, и с ними выполняются функции. Держим только в памяти,
//! пока открыт помощник. В файл попадает только набор, который человек сохранил сам, и без паролей.
use crate::types::{K, Part, Scope};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, Mutex, MutexGuard};

#[derive(Clone, Deserialize, Serialize)]
pub struct Field {
    /// «объект.датаначала» для данных объекта, «датаначала» для реквизита самой формы.
    path: String,
    pub text: String,
    pub empty: bool,
    /// Значение целиком, как его хранит 1С.
    inner: String,
}

type Held = HashMap<String, HashMap<String, Field>>;
static HELD: LazyLock<Mutex<Held>> = LazyLock::new(Default::default);
/// Что в прошлый раз стояло на самой форме: её чтение не должно затирать набор, пока человек на ней ничего не менял.
static FORM: LazyLock<Mutex<Held>> = LazyLock::new(Default::default);
/// Откуда нынешние значения: форма, набор или прошлый запуск.
static FROM: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

fn held() -> MutexGuard<'static, Held> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

/// Чьи значения: объект и, для внешнего файла, где он прочитан.
fn whose(s: &Scope) -> Option<String> {
    let o = s.subject()?;
    Some(format!("{}.{}|{}", o.kind, o.name, s.outer.as_ref().map_or(String::new(), |x| x.dir.display().to_string())).to_lowercase())
}

fn from(key: &str, what: &str) {
    FROM.lock().unwrap_or_else(|e| e.into_inner()).insert(key.to_owned(), what.to_owned());
}

/// Запомнить прочитанное с формы. `asked`: человек сам попросил взять значения, тогда форма важнее всего.
/// Возвращает, изменилось ли что-нибудь.
pub fn learn(s: &Scope, fields: Vec<Field>, asked: bool) -> bool {
    let Some(key) = whose(s) else { return false };
    let new: HashMap<String, Field> = fields.into_iter().map(|f| (f.path.clone(), f)).collect();
    let was = FORM.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone(), new.clone());
    let mut all = held();
    let now = all.entry(key.clone()).or_default();
    let fresh: HashMap<String, Field> = match was.filter(|_| !asked) {
        None => {
            let same = now.len() == new.len() && new.iter().all(|(p, f)| now.get(p).is_some_and(|o| o.inner == f.inner));
            if same {
                return false;
            }
            now.clear();
            new
        }
        // Берём только то, что на форме поменяли.
        Some(w) => new.into_iter().filter(|(p, f)| w.get(p).is_none_or(|o| o.inner != f.inner)).collect(),
    };
    let changed = fresh.iter().any(|(p, f)| now.get(p).is_none_or(|o| o.inner != f.inner));
    if changed {
        now.extend(fresh);
        from(&key, "с формы");
    }
    changed
}

/// Оставить то, что присвоил код. Возвращает имена изменённых реквизитов.
pub fn keep(s: &Scope, fields: Vec<Field>) -> Vec<String> {
    let Some(key) = whose(s) else { return vec![] };
    let (object, own) = names(s);
    let mut all = held();
    let now = all.entry(key.clone()).or_default();
    let mut out = vec![];
    for f in fields {
        // Пустое значение, которого не было и раньше, не новость.
        if now.get(&f.path).map_or(f.empty, |o| o.inner == f.inner) {
            continue;
        }
        let low = f.path.rsplit('.').next().unwrap_or("").to_owned();
        out.push(object.iter().chain(&own).find(|n| n.to_lowercase() == low).cloned().unwrap_or(low));
        now.insert(f.path.clone(), f);
    }
    if !out.is_empty() {
        from(&key, "после запуска");
    }
    out
}

// ---------- наборы на диске ----------
#[derive(Clone, Deserialize, Serialize)]
struct Set {
    name: String,
    when: u64,
    fields: Vec<Field>,
    /// Чего в наборе нет: пароли, ключи и слишком большое.
    skipped: Vec<String>,
}

fn shelf(s: &Scope) -> Option<std::path::PathBuf> {
    let o = s.subject()?;
    let whose = format!("{}.{}|{}", o.kind, o.name, s.outer.as_ref().and_then(|x| x.file()).map_or(String::new(), |f| f.display().to_string())).to_lowercase();
    let hash = whose.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    Some(crate::update::local().join("sets").join(format!("{}-{:08x}.json", o.name, hash as u32)))
}

fn sets(s: &Scope) -> Vec<Set> {
    shelf(s).and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn store(s: &Scope, all: &[Set]) -> Result<(), String> {
    let p = shelf(s).ok_or("Выберите обработку кнопкой «Контекст»")?;
    if all.is_empty() {
        let _ = std::fs::remove_file(p);
        return Ok(());
    }
    std::fs::create_dir_all(p.parent().unwrap()).and_then(|_| std::fs::write(&p, serde_json::to_vec(all).unwrap())).map_err(|e| format!("Набор не сохранён: {e}"))
}

/// Может ли значение попасть на диск. Пароль бывает и внутри: в колонке таблицы или в ключе структуры.
fn safe(s: &Scope, f: &Field) -> bool {
    let last = f.path.rsplit('.').next().unwrap_or("");
    let columns = s.subject().and_then(|o| o.sections.iter().find(|x| x.name.to_lowercase() == last).map(|x| x.attrs.iter().any(|a| secret(&a.name)))).unwrap_or(false);
    let low = f.inner.to_lowercase();
    !secret(last) && !columns && f.inner.len() < 1_000_000 && !["парол", "password", "pwd=", "токен", "token", "secret", "apikey", "api_key", "bearer ", "authorization"].iter().any(|w| low.contains(w))
}

/// Что сейчас с реквизитами и какие есть наборы.
pub fn about(s: &Scope) -> Value {
    let Some(key) = whose(s) else { return json!({"count": 0, "sets": []}) };
    let count = held().get(&key).map_or(0, |f| f.values().filter(|x| !x.empty).count());
    let from = FROM.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned().unwrap_or_default();
    json!({"count": count, "from": from, "sets": sets(s).iter().map(|x| json!({"name": x.name, "when": x.when, "count": x.fields.iter().filter(|f| !f.empty).count(), "skipped": x.skipped})).collect::<Vec<_>>()})
}

/// Сохранить нынешние значения под именем. Возвращает, чего в наборе нет.
pub fn save(s: &Scope, name: &str) -> Result<Vec<String>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Назовите набор".into());
    }
    let fields: Vec<Field> = whose(s).and_then(|k| held().get(&k).map(|f| f.values().cloned().collect())).unwrap_or_default();
    if fields.is_empty() {
        return Err("Значений ещё нет. Заполните форму или выполните код с сохранением реквизитов".into());
    }
    let (good, bad): (Vec<_>, Vec<_>) = fields.into_iter().partition(|f| safe(s, f));
    let (object, own) = names(s);
    let mut skipped: Vec<String> = bad.iter().filter(|f| !f.empty).map(|f| { let low = f.path.rsplit('.').next().unwrap_or(""); object.iter().chain(&own).find(|n| n.to_lowercase() == low).cloned().unwrap_or(low.to_owned()) }).collect();
    skipped.sort();
    let mut all = sets(s);
    all.retain(|x| x.name.to_lowercase() != name.to_lowercase());
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    all.insert(0, Set { name: name.to_owned(), when, fields: good, skipped: skipped.clone() });
    all.truncate(40);
    store(s, &all)?;
    if let Some(k) = whose(s) {
        from(&k, &format!("набор «{name}»"));
    }
    Ok(skipped)
}

/// Взять значения из набора. То, чего в нём нет нарочно, остаётся прежним.
pub fn take(s: &Scope, name: &str) -> Result<Vec<String>, String> {
    let set = sets(s).into_iter().find(|x| x.name == name).ok_or("Такого набора больше нет")?;
    let key = whose(s).ok_or("Выберите обработку кнопкой «Контекст»")?;
    let mut all = held();
    let now = all.entry(key.clone()).or_default();
    now.retain(|_, f| !safe(s, f));
    let lack = set.skipped.iter().filter(|n| { let low = n.to_lowercase(); !now.keys().any(|p| p.rsplit('.').next() == Some(&low)) }).cloned().collect();
    now.extend(set.fields.into_iter().map(|f| (f.path.clone(), f)));
    drop(all);
    from(&key, &format!("набор «{name}»"));
    Ok(lack)
}

pub fn remove(s: &Scope, name: &str) -> Result<(), String> {
    let mut all = sets(s);
    all.retain(|x| x.name != name);
    store(s, &all)
}

/// Забыть значения: реквизиты снова пустые.
pub fn clear(s: &Scope) {
    if let Some(k) = whose(s) {
        held().remove(&k);
        FORM.lock().unwrap_or_else(|e| e.into_inner()).remove(&k);
        FROM.lock().unwrap_or_else(|e| e.into_inner()).remove(&k);
    }
}

pub fn get(s: &Scope, path: &str) -> Option<Field> {
    let key = whose(s)?;
    held().get(&key)?.get(path).cloned()
}

/// Значения для запуска: путь и само значение.
pub fn sent(s: &Scope, paths: &[String]) -> Vec<(String, String)> {
    paths.iter().filter_map(|p| Some((p.clone(), get(s, p)?.inner))).collect()
}

pub fn mark(values: &[(String, String)]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    values.hash(&mut h);
    h.finish()
}

/// Пароли и ключи не показываем даже их владельцу: на экран могут смотреть другие.
fn secret(name: &str) -> bool {
    let low = name.to_lowercase();
    ["парол", "секрет", "токен", "ключ", "password", "secret", "token", "apikey"].iter().any(|w| low.contains(w))
}

pub fn shown(name: &str, f: &Field) -> String {
    if f.empty {
        "не заполнено".into()
    } else if secret(name) {
        "скрыто".into()
    } else {
        f.text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// Имена, значения которых стоит спросить у формы: данные объекта и реквизиты самой формы.
pub fn names(s: &Scope) -> (Vec<String>, Vec<String>) {
    let Some(o) = s.subject() else { return Default::default() };
    let object = o.attrs.iter().map(|a| a.name.clone()).chain(o.sections.iter().map(|x| x.name.clone())).take(80).collect();
    let own = match s.part() {
        Part::Form => s.form().map(|f| f.fields.iter().filter(|x| x.of.is_none()).map(|x| x.attr.name.clone()).take(80).collect()).unwrap_or_default(),
        _ => vec![],
    };
    (object, own)
}

/// Реквизит, к которому обращается лексема: имя и путь. Одноимённый параметр метода его закрывает.
pub fn path(s: &Scope, i: usize) -> Option<(String, String)> {
    let t = s.toks.get(i).filter(|t| t.k == K::Word)?;
    if s.sign(i + 1, "(") {
        return None;
    }
    let (object, own) = names(s);
    let find = |l: &[String]| l.iter().find(|n| n.to_lowercase() == t.low).cloned();
    let form = s.part() == Part::Form;
    let dot = i >= 2 && s.sign(i - 1, ".");
    if dot && i >= 3 && s.sign(i - 3, ".") {
        return None;
    }
    let whole = dot && s.word(i - 2, &["этотобъект", "thisobject", "этаформа", "thisform"]);
    if dot && !whole {
        return s.word(i - 2, &["объект", "отчет", "запись", "object"]).then(|| find(&object)).flatten().map(|n| (n, format!("объект.{}", t.low)));
    }
    if i > 0 && s.sign(i - 1, ".") && !whole {
        return None;
    }
    if !whole && s.method_of(i).is_some_and(|m| m.params.iter().any(|p| p.0.to_lowercase() == t.low)) {
        return None;
    }
    if form { find(&own).map(|n| (n, t.low.clone())) } else { find(&object).map(|n| (n, format!("объект.{}", t.low))) }
}

/// Что показать при наведении: значение или предложение взять его с формы.
pub fn hover(s: &Scope, i: usize) -> Value {
    match path(s, i) {
        Some((name, p)) => match get(s, &p) {
            Some(f) => json!({"value": shown(&name, &f)}),
            None => json!({"ask": true}),
        },
        None => Value::Null,
    }
}

/// Реквизиты, без значений которых эти лексемы работают вслепую. Те, что код сначала заполняет сам, не нужны.
pub fn needs(s: &Scope, a: usize, b: usize, out: &mut Vec<(String, String)>) {
    let mut set: Vec<String> = vec![];
    for i in a..b.min(s.toks.len()) {
        let Some((name, p)) = path(s, i) else { continue };
        if set.contains(&p) || out.iter().any(|x| x.1 == p) {
            continue;
        }
        let first = i == 0 || s.sign(i - 1, ";") || s.sign(i - 1, ".") || s.toks[i - 1].line != s.toks[i].line;
        let fills = s.sign(i + 1, "=") && first || s.sign(i + 1, ".") && s.word(i + 2, &["очистить", "clear", "загрузить", "load", "добавить", "add"]);
        if fills {
            set.push(p);
        } else {
            out.push((name, p));
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn field(path: &str, text: &str) -> Field {
        Field { path: path.into(), text: text.into(), empty: text.is_empty(), inner: format!("{{\"S\",\"{text}\"}}") }
    }

    #[test]
    fn hides() {
        assert_eq!(shown("ПарольСервиса", &field("", "123")), "скрыто");
        assert_eq!(shown("ПарольСервиса", &field("", "")), "не заполнено");
        assert_eq!(shown("Комментарий", &field("", "две\n строки")), "две строки");
    }

    #[test]
    fn finds() {
        let _one = crate::meta::tests::alone();
        let root = crate::meta::tests::sample("held");
        let at = std::env::temp_dir().join(format!("ai1c-held-{}", std::process::id()));
        let id = crate::around::tests::sample(&at, &root);
        let outer = crate::around::get(&at, &id, Some(&root));
        let (attr, part) = { let o = &outer.as_ref().unwrap().object; (o.attrs[0].name.clone(), o.sections[0].name.clone()) };
        let low = attr.to_lowercase();
        let help = crate::help::none();
        let code = format!("Функция Ф({attr})\n\tВозврат {attr};\nКонецФункции\nФункция Г()\n\t{part}.Очистить();\n\tА = {part}.Количество() + ЭтотОбъект.{attr} + Выборка.{attr};\nКонецФункции\n");
        let s = Scope::new(&code, help, Some(&root), "Внешняя обработка: Модуль объекта").within(outer);
        let at_ = |n: usize| (0..s.toks.len()).filter(|i| s.toks[*i].low == low).nth(n).unwrap();
        // Параметр с тем же именем и поле выборки: это не реквизит.
        assert!(path(&s, at_(1)).is_none() && path(&s, at_(3)).is_none());
        assert_eq!(path(&s, at_(2)).unwrap().1, format!("объект.{low}"));
        let mut out = vec![];
        needs(&s, 0, s.toks.len(), &mut out);
        assert_eq!(out, vec![(attr.clone(), format!("объект.{low}"))]);
        assert_eq!(hover(&s, at_(2)), json!({"ask": true}));
        let one = |v: &str| vec![field(&format!("объект.{low}"), v)];
        assert!(learn(&s, one("7"), false));
        assert!(!learn(&s, one("7"), false));
        assert_eq!(hover(&s, at_(2)), json!({"value": "7"}));
        // Код поменял реквизит: пока форму не трогали, её чтение это не затирает.
        assert_eq!(keep(&s, one("8")), vec![attr.clone()]);
        assert!(!learn(&s, one("7"), false));
        assert_eq!(hover(&s, at_(2)), json!({"value": "8"}));
        assert!(learn(&s, one("9"), false) && learn(&s, one("5"), true));
        assert!(!safe(&s, &field("объект.парольсервиса", "1")) && !safe(&s, &field("настройки", "Password=1")) && safe(&s, &field(&low, "1")));
        // Набор хранится без паролей.
        assert!(!learn(&s, vec![], false));
        learn(&s, vec![field(&format!("объект.{low}"), "5"), field("объект.парольсервиса", "1")], true);
        assert_eq!(save(&s, "Март").unwrap(), ["парольсервиса"]);
        assert!(!std::fs::read_to_string(shelf(&s).unwrap()).unwrap().contains("парольсервиса\",\"text"));
        clear(&s);
        assert_eq!((hover(&s, at_(2)), take(&s, "Март").unwrap()), (json!({"ask": true}), vec!["парольсервиса".to_owned()]));
        assert_eq!(hover(&s, at_(2)), json!({"value": "5"}));
        assert_eq!(about(&s)["from"], "набор «Март»");
        remove(&s, "Март").unwrap();
        assert!(!shelf(&s).unwrap().exists() && take(&s, "Март").is_err());
        std::fs::remove_dir_all(at).ok();
    }
}
