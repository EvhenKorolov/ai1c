//! Загруженные внешние обработки и отчёты: разбор их кода и образцы стиля.
//!
//! Модель на них не дообучается. К каждому вопросу подбираются похожие методы
//! и несколько точно посчитанных привычек автора: модель пишет по этому образцу.
use crate::lint;
use crate::patch::{self, lines_of};
use crate::project;
use crate::recall::Index;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Module {
    /// «Модуль объекта», «Форма Основная».
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Sample {
    pub name: String,
    pub dir: PathBuf,
    pub report: bool,
    /// Реквизиты и табличные части.
    pub about: String,
    pub forms: Vec<String>,
    pub templates: Vec<String>,
    pub modules: Vec<Module>,
    /// Модули, текст которых недоступен.
    pub closed: Vec<String>,
}

struct Fragment {
    from: String,
    text: String,
}

#[derive(Default)]
pub struct Library {
    pub list: Vec<Sample>,
    fragments: Vec<Fragment>,
    index: Option<Index>,
    habits: String,
}

static CACHE: Mutex<Option<Arc<Library>>> = Mutex::new(None);

pub fn folder() -> PathBuf {
    crate::config::Config::path().with_file_name("samples")
}

/// Загруженные образцы. Читаются с диска один раз.
pub fn library() -> Arc<Library> {
    CACHE.lock().unwrap().get_or_insert_with(|| Arc::new(Library::load(&folder()))).clone()
}

fn reset() {
    *CACHE.lock().unwrap() = None;
}

pub fn remove(name: &str) -> Result<(), String> {
    let dir = library().list.iter().find(|s| s.name == name).map(|s| s.dir.clone()).ok_or("Образец не найден")?;
    let r = std::fs::remove_dir_all(dir).map_err(|e| e.to_string());
    reset();
    r
}

/// Загрузить .epf или .erf: 1С раскладывает файл на модули в своей пустой базе.
pub fn add(platform: Option<&Path>, work: &Path, file: &Path) -> Result<Sample, String> {
    let name = file.file_stem().ok_or("Неверное имя файла")?.to_string_lossy().into_owned();
    let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let to = folder().join(&name);
    let tmp = folder().join(format!(".{name}"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let r = match ext.as_str() {
        "epf" | "erf" => match platform {
            Some(exe) => crate::onec::dump(exe, work, file, &tmp.join(format!("{name}.xml"))),
            None => Err("Не найдена установленная 1С, а без неё файл не прочитать".into()),
        },
        "bsl" | "txt" => std::fs::copy(file, tmp.join("Module.bsl")).map(drop).map_err(|e| e.to_string()),
        _ => Err("Подходят файлы .epf, .erf и .bsl".into()),
    };
    let r = r.and_then(|_| {
        let s = Sample::read(&tmp).ok_or("В файле не нашлось ни одного модуля")?;
        // Прежнюю версию заменяем только после удачного чтения новой.
        if to.exists() {
            std::fs::remove_dir_all(&to).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, &to).map_err(|e| e.to_string())?;
        Ok(Sample { dir: to.clone(), name: name.clone(), ..s })
    });
    let _ = std::fs::remove_dir_all(&tmp);
    reset();
    r
}

fn text_of(p: &Path) -> Option<String> {
    let b = std::fs::read(p).ok()?;
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b);
    Some(String::from_utf8(b.to_vec()).unwrap_or_else(|_| crate::onec::decode(b)).replace("\r\n", "\n"))
}

impl Sample {
    fn read(dir: &Path) -> Option<Self> {
        let mut s = Sample { name: dir.file_name()?.to_string_lossy().into_owned(), dir: dir.to_owned(), ..Default::default() };
        for e in walkdir::WalkDir::new(dir).sort_by_file_name().into_iter().flatten().filter(|e| e.file_type().is_file()) {
            let rel: Vec<String> = e.path().strip_prefix(dir).ok()?.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            let after = |k: &str| rel.iter().position(|x| x == k).and_then(|i| rel.get(i + 1)).map(|x| x.trim_end_matches(".xml").to_owned());
            let file = rel.last()?.as_str();
            let title = match after("Forms") {
                Some(f) => format!("Форма {f}"),
                None => "Модуль объекта".into(),
            };
            if file.ends_with(".bsl") {
                if let Some(text) = text_of(e.path()).filter(|t| !t.trim().is_empty()) {
                    s.modules.push(Module { title, text });
                }
            } else if file.ends_with("Module.bin") {
                s.closed.push(format!("{title}: закрыт паролем"));
            } else if file == "Form.bin" {
                s.closed.push(format!("{title}: обычная форма, её модуль 1С в файлы не выгружает"));
            } else if rel.len() == 1 && file.ends_with(".xml") {
                let xml = text_of(e.path())?;
                s.report = xml.contains("<ExternalReport ");
                s.about = project::composition(&xml);
            } else if rel.len() == 3 && file.ends_with(".xml") {
                if let Some(f) = after("Forms") {
                    s.forms.push(f);
                } else if let Some(t) = after("Templates") {
                    s.templates.push(t);
                }
            }
        }
        (!s.modules.is_empty() || !s.closed.is_empty() || !s.about.is_empty()).then_some(s)
    }

    pub fn methods(&self) -> usize {
        self.modules.iter().map(|m| patch::methods(&m.text).len()).sum()
    }

    /// Всё содержимое коротко: состав и заголовки методов.
    pub fn outline(&self, limit: usize) -> String {
        let mut out = format!("{} {}\n", if self.report { "Внешний отчёт" } else { "Внешняя обработка" }, self.name);
        for (k, v) in [("Состав", self.about.clone()), ("Формы", self.forms.join(", ")), ("Макеты", self.templates.join(", ")), ("Недоступно", self.closed.join("; "))] {
            if !v.is_empty() {
                out.push_str(&format!("{k}: {v}\n"));
            }
        }
        for m in &self.modules {
            out.push_str(&format!("{}, строк {}:\n", m.title, m.text.lines().count()));
            for x in patch::methods(&m.text) {
                out.push_str(&format!("  {}\n", x.head));
            }
        }
        if out.chars().count() > limit {
            out = out.chars().take(limit).collect::<String>() + "\n[дальше не поместилось]";
        }
        out
    }

    /// Состав и методы, которые относятся к вопросу.
    pub fn context(&self, question: &str, limit: usize) -> String {
        let mut out = self.outline(limit / 3);
        let mut found = vec![];
        for m in &self.modules {
            for x in patch::methods(&m.text) {
                found.push(format!("// {}\n{}", m.title, lines_of(&m.text, x.from, x.to)));
            }
        }
        for i in Index::new(found.iter().map(String::as_str)).best(question) {
            if out.chars().count() + found[i].chars().count() < limit {
                out.push_str(&format!("\n{}\n", found[i]));
            }
        }
        out
    }

    /// Замечания, которые находятся без модели: модуль, строка, текст.
    pub fn loops(&self) -> Vec<String> {
        self.modules
            .iter()
            .flat_map(|m| {
                lint::queries_in_loops(&m.text).into_iter().map(|n| {
                    let at = patch::method_at(&m.text, n - 1).map(|x| format!(", {}", x.name)).unwrap_or_default();
                    format!("{}{at}, строка {n}: запрос выполняется в цикле", m.title)
                })
            })
            .collect()
    }
}

/// Привычки автора, которые можно посчитать.
fn habits(list: &[Sample]) -> String {
    let all: String = list.iter().flat_map(|s| s.modules.iter().map(|m| m.text.as_str())).collect::<Vec<_>>().join("\n");
    let low = all.to_lowercase();
    let n = |s: &str| low.matches(s).count();
    let ms = patch::methods(&all);
    if ms.len() < 3 {
        return String::new();
    }
    let lines: Vec<&str> = all.lines().collect();
    let mut out = vec![];
    let about = ms.iter().filter(|m| lines[m.from].trim_start().starts_with("//")).count();
    out.push(if about * 2 > ms.len() { "перед методами стоит комментарий с описанием".to_owned() } else { "описания перед методами обычно нет".to_owned() });
    if n("#область") > 0 {
        let re = regex::Regex::new(r"(?im)^\s*#область\s+(\S+)").unwrap();
        let mut names: Vec<String> = re.captures_iter(&all).map(|c| c[1].to_owned()).collect();
        names.sort();
        names.dedup();
        names.truncate(6);
        out.push(format!("код разделён на области: {}", names.join(", ")));
    }
    let ways = [("сообщитьпользователю(", "ОбщегоНазначения.СообщитьПользователю"), ("новый сообщениепользователю", "Новый СообщениеПользователю"), ("сообщить(", "Сообщить()")];
    if let Some(w) = ways.iter().max_by_key(|w| n(w.0)).filter(|w| n(w.0) > 0) {
        out.push(format!("сообщения выводятся через {}", w.1));
    }
    if n("новый запрос(") > n("запрос.текст =") {
        out.push("текст запроса передаётся сразу в Новый Запрос(...)".into());
    } else if n("запрос.текст =") > 0 {
        out.push("текст запроса присваивается свойству Запрос.Текст".into());
    }
    let spaces = lines.iter().filter(|l| l.starts_with("    ")).count();
    if spaces > lines.iter().filter(|l| l.starts_with('\t')).count() {
        out.push("отступ четырьмя пробелами".into());
    }
    if n("структурабыстрогодоступа") + n("новый структура") > ms.len() / 2 {
        out.push("параметры часто передаются структурой".into());
    }
    let pre = regex::Regex::new(r"(?i)^(стр|массив|мсв|тз|структура|вр|м|п)[\p{Lu}]").unwrap();
    let vars = regex::Regex::new(r"(?m)^\s*([\p{L}_][\p{L}\p{N}_]*)\s*=").unwrap();
    let mut seen: Vec<String> = vars.captures_iter(&all).map(|c| c[1].to_owned()).filter(|v| pre.is_match(v)).collect();
    seen.sort();
    seen.dedup();
    if seen.len() > 5 {
        seen.truncate(8);
        out.push(format!("имена переменных вида {}", seen.join(", ")));
    }
    out.join("; ")
}

impl Library {
    pub fn load(dir: &Path) -> Self {
        let mut list: Vec<Sample> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.')).filter_map(|e| Sample::read(&e.path())).collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        let fragments: Vec<Fragment> = list
            .iter()
            .flat_map(|s| {
                s.modules.iter().flat_map(move |m| {
                    patch::methods(&m.text)
                        .into_iter()
                        .filter(|x| x.to - x.from > 4)
                        .map(move |x| Fragment { from: format!("{}, {}", s.name, x.name), text: lines_of(&m.text, x.from, x.to) })
                })
            })
            .collect();
        let index = (!fragments.is_empty()).then(|| Index::new(fragments.iter().map(|f| f.text.as_str())));
        Self { habits: habits(&list), list, fragments, index }
    }

    /// Образцы для вопроса: откуда взяты и текст для модели.
    pub fn style(&self, query: &str, limit: usize) -> (String, String) {
        let Some(index) = &self.index else { return Default::default() };
        let (mut names, mut out) = (vec![], String::new());
        for i in index.best(query) {
            let f = &self.fragments[i];
            // Длинный метод сокращаем: для стиля хватает начала.
            let text = if f.text.chars().count() > limit * 2 / 3 { f.text.lines().take(40).collect::<Vec<_>>().join("\n") + "\n\t// ..." } else { f.text.clone() };
            if out.chars().count() + text.chars().count() < limit {
                out.push_str(&text);
                out.push_str("\n\n");
                names.push(f.from.clone());
            }
            if names.len() == 3 {
                break;
            }
        }
        if names.is_empty() && self.habits.is_empty() {
            return Default::default();
        }
        let habits = if self.habits.is_empty() { String::new() } else { format!("Привычки автора: {}.\n", self.habits) };
        let code = if out.is_empty() { String::new() } else { format!("```bsl\n{}\n```\n", out.trim_end()) };
        (names.join("; "), format!("Пиши в стиле этого разработчика: так же называй переменные, оформляй запросы, комментарии и сообщения. Из образцов бери только стиль, а не имена объектов.\n{habits}{code}\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_from_files() {
        let dir = std::env::temp_dir().join(format!("ai1c-samples-{}", std::process::id()));
        let put = |p: &str, t: &str| {
            let p = dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        let m = "// Пишет цены\nПроцедура ЗаписатьЦены()\n\tДля Каждого Стр Из Т Цикл\n\t\tЗапрос.Выполнить();\n\tКонецЦикла;\n\tСообщить(\"а\");\nКонецПроцедуры\n// Б\nФункция ОстаткиСклада()\n\tЗапрос = Новый Запрос;\n\tЗапрос.Текст = \"1\";\n\n\tВозврат 1;\nКонецФункции\n// В\nПроцедура В()\nКонецПроцедуры\n";
        put("Цены/Цены.xml", "<ExternalDataProcessor uuid=\"1\"><Attribute uuid=\"2\"><Name>Склад</Name></Attribute>");
        put("Цены/Цены/Ext/ObjectModule.bsl", &format!("\u{feff}{m}"));
        put("Цены/Цены/Forms/Форма.xml", "<a/>");
        put("Цены/Цены/Forms/Старая/Ext/Form.bin", "");
        put("Цены/Цены/Forms/Форма/Ext/Form/Module.bsl", "Процедура Г()\nКонецПроцедуры");
        let l = Library::load(&dir);
        let s = &l.list[0];
        assert_eq!((s.modules.len(), s.forms.len(), s.closed.len(), s.methods()), (2, 1, 1, 4), "{s:#?}");
        assert!(s.about.contains("Склад") && s.outline(5000).contains("Функция ОстаткиСклада()"));
        assert!(s.loops()[0].contains("ЗаписатьЦены, строка 4"));
        assert!(s.context("запись цен", 900).contains("Сообщить(\"а\")"));
        let (names, text) = l.style("получить остатки по складу", 400);
        assert!(names.starts_with("Цены, ОстаткиСклада") && text.contains("Сообщить()") && text.contains("Запрос.Текст"), "{names}\n{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// Настоящая 1С: AI1C_FILE=файл .epf или .erf, APPDATA и AI1C_OUT=папки для проверки.
    #[test]
    #[ignore]
    fn real_dump() {
        let work = PathBuf::from(std::env::var("AI1C_OUT").unwrap()).join("work");
        let s = add(crate::onec::platform(None).as_deref(), &work, Path::new(&std::env::var("AI1C_FILE").unwrap())).unwrap();
        println!("{}\n{:?}", s.outline(4000), s.loops());
        assert!(!s.modules.is_empty() && !s.about.is_empty());
    }
}
