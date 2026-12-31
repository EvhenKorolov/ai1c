//! Значения, которые человек ввёл на форме обработки или отчёта в подключённой базе.
//!
//! Их видно при наведении на реквизит, и с ними выполняются функции. Держим только в памяти,
//! пока открыт помощник: ни в файлы, ни модели они не попадают.
use crate::types::{K, Part, Scope};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, Mutex, MutexGuard};

#[derive(Clone, Deserialize)]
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

fn held() -> MutexGuard<'static, Held> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

/// Чьи значения: объект и, для внешнего файла, где он прочитан.
fn whose(s: &Scope) -> Option<String> {
    let o = s.subject()?;
    Some(format!("{}.{}|{}", o.kind, o.name, s.outer.as_ref().map_or(String::new(), |x| x.dir.display().to_string())).to_lowercase())
}

/// Запомнить прочитанное с формы. Возвращает, изменилось ли что-нибудь.
pub fn learn(s: &Scope, fields: Vec<Field>) -> bool {
    let Some(key) = whose(s) else { return false };
    let new: HashMap<String, Field> = fields.into_iter().map(|f| (f.path.clone(), f)).collect();
    let mut all = held();
    let same = all.get(&key).is_some_and(|old| old.len() == new.len() && new.iter().all(|(p, f)| old.get(p).is_some_and(|o| o.inner == f.inner)));
    all.insert(key, new);
    !same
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
        assert!(learn(&s, vec![field(&format!("объект.{low}"), "7")]));
        assert!(!learn(&s, vec![field(&format!("объект.{low}"), "7")]));
        assert_eq!(hover(&s, at_(2)), json!({"value": "7"}));
        std::fs::remove_dir_all(at).ok();
    }
}
