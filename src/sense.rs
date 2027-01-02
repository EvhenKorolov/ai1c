//! Поиск методов выгрузки по смыслу: вопрос обычными словами, ответ списком процедур и функций.
//! Модель не нужна: сравниваются основы слов из имён, описаний и кода с учётом близких понятий 1С.
use crate::{audit, project};
use serde_json::{Value, json};
use std::collections::{BinaryHeap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

/// Меняется вместе со строением указателя: старый файл тогда строится заново.
const FORM: u32 = 3;
const SHOW: usize = 60;

/// Близкие понятия: слова одной строки в коде 1С означают примерно одно и то же.
const NEAR: &[&str] = &[
    "остаток остатки наличие запас", "закупка покупка поступление приход приобретение", "продажа реализация отгрузка расход", "создать сформировать новый добавить", "удалить очистить пометка убрать стереть",
    "отправить послать выгрузить передать отправка", "получить загрузить прочитать принять", "почта письмо email mail сообщение", "цена стоимость прайс расценка", "сумма итог всего",
    "клиент покупатель контрагент партнер заказчик", "поставщик контрагент партнер", "товар номенклатура продукция материал", "склад помещение хранение ячейка", "скидка наценка бонус акция", "оплата платеж деньги касса банк", "долг задолженность дебиторская кредиторская взаиморасчеты",
    "проверить контроль проверка валидация корректность", "заполнить заполнение подставить", "рассчитать вычислить пересчитать посчитать расчет", "печать печатная макет табличный бланк", "файл вложение присоединенный документ", "картинка изображение фото", "штрихкод сканер маркировка этикетка",
    "пользователь сотрудник ответственный автор", "права доступ роль разрешение", "сотрудник работник физлицо кадры", "зарплата начисление удержание оклад", "налог ндс ставка", "организация фирма предприятие юрлицо", "курс валюта пересчет", "период дата месяц интервал", "настройка параметр опция константа", "найти поиск искать подобрать", "обмен синхронизация интеграция план узел",
    "ошибка исключение сбой журнал", "фоновое регламентное задание расписание", "записать сохранить запись", "провести проведение движения регистр", "отчет скд компоновка схема", "список таблица динамический", "сравнить отличия различия сверка", "заказ заявка", "возврат отмена сторно", "серия партия характеристика", "производство выпуск изготовление спецификация", "адрес контактная телефон", "договор соглашение контракт", "http сервис запрос rest api json", "сертификат подпись эп криптография", "сжать архив zip", "дубль повтор одинаковый", "транзакция блокировка", "excel таблица табличный xls", "сортировка упорядочить порядок", "округлить округление точность", "строка текст символ", "курьер доставка перевозка маршрут", "инвентаризация пересчет излишки недостача",
];
/// Слова вопроса, которые ничего не говорят о методе.
const STOP: &str = " как где что кто при для или это все его ее их мне нам нужн можн есть быть котор какой кака каки код кода метод процедур функци модул конфигурац програм систем делает делат происходит происход находит находитс место после перед если тогд част вызыва вызов использ работа ли на по из до от за под над без через между в с у к о и а не но же бы ";

/// Основа слова: без окончаний, чтобы «заполнение», «заполнить» и «заполняет» совпали.
pub fn stem(word: &str) -> String {
    let w: String = word.to_lowercase().replace('ё', "е");
    let n = w.chars().count();
    if n < 4 || w.is_ascii() {
        return w;
    }
    const TAILS: &[&str] = &[
        "ированиями", "ированием", "ирования", "ированию", "ировании", "ирование", "ировать", "ирует", "ированный", "ованиями", "ованием", "ования", "ованию", "овании", "ование", "овать", "ениями", "аниями", "ениях", "аниях", "ением", "анием", "ениям", "аниям", "ения", "ания", "ению", "анию", "ении", "ании", "ение", "ание", "ений", "аний", "енный", "анный", "енная", "анная", "енные", "анные", "енных", "анных", "енной", "анной",
        "остями", "ость", "ости", "остей", "остью", "ывать", "ивать", "ывает", "ивает", "ять", "ить", "еть", "ать", "ует", "яет", "ает", "ит", "ет", "ют", "ят", "ут", "им", "ем", "ишь", "ешь", "или", "ила", "ило", "ил", "али", "ала", "ало", "ал", "яли", "яла", "ял", "ого", "его", "ому", "ему", "ыми", "ими", "ый", "ий", "ой", "ая", "яя", "ое", "ее", "ые", "ие", "ых", "их", "ым", "ую", "юю", "ами", "ями", "ов", "ев", "ей", "ом", "ам", "ям", "ах", "ях", "ию", "ия", "ии", "ью", "а", "я", "ы", "и", "у", "ю", "е", "о", "ь", "й",
    ];
    let base = w.strip_suffix("ся").or_else(|| w.strip_suffix("сь")).filter(|b| b.chars().count() > 4).unwrap_or(&w).to_owned();
    let mut b = base.clone();
    let mut best = 0;
    for t in TAILS {
        let (len, tail) = (base.chars().count(), t.chars().count());
        let least = if tail > 1 { 4 } else { 3 };
        if tail > best && len >= least + tail && base.ends_with(t) {
            b = base[..base.len() - t.len()].to_owned();
            best = tail;
        }
    }
    let vowel = |c: char| "аеиоуыэюя".contains(c);
    // «остаток» и «остатки», «выгрузка» и «выгрузить», «печать» и «печатная».
    loop {
        let c: Vec<char> = b.chars().collect();
        let k = c.len();
        if k < 5 {
            break;
        }
        let cut = if vowel(c[k - 1]) || c[k - 1] == 'ь' {
            1
        } else if (c[k - 1] == 'к') && (c[k - 2] == 'о' || c[k - 2] == 'е') && !vowel(c[k - 3]) && k > 5 {
            2
        } else if (c[k - 1] == 'к' || c[k - 1] == 'н') && !vowel(c[k - 2]) {
            1
        } else {
            break;
        };
        b = c[..k - cut].iter().collect();
    }
    b
}

/// Слова текста: имена вида «ОстаткиТоваров» делятся на части.
fn words(text: &str) -> Vec<&str> {
    let (mut out, mut from, mut prev) = (vec![], None::<usize>, ' ');
    let mut it = text.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let cut = !c.is_alphanumeric() || c.is_uppercase() && (prev.is_lowercase() || prev.is_uppercase() && it.peek().is_some_and(|n| n.1.is_lowercase())) || c.is_numeric() != prev.is_numeric() && prev.is_alphanumeric();
        if cut && let Some(a) = from.take() {
            out.push(&text[a..i]);
        }
        if c.is_alphanumeric() && from.is_none() {
            from = Some(i);
        }
        prev = c;
    }
    out.extend(from.map(|a| &text[a..]));
    out
}

#[derive(Clone, Debug, PartialEq, Default)]
struct Method {
    module: u32,
    line: u32,
    /// Сколько разных слов в имени: короткое точное имя лучше длинного.
    size: u8,
    export: bool,
    name: String,
    about: String,
}

#[derive(Default, PartialEq, Debug)]
struct Index {
    modules: Vec<String>,
    methods: Vec<Method>,
    terms: HashMap<String, u32>,
    /// Для каждой основы: методы и вес слова в них.
    posts: Vec<Vec<(u32, u8)>>,
}

/// Описание над методом: первая фраза для показа, все слова для поиска.
fn about(notes: &[&str]) -> (String, String) {
    let clean: Vec<&str> = notes.iter().map(|l| l.trim().trim_start_matches('/').trim()).filter(|l| !l.is_empty() && !l.chars().all(|c| !c.is_alphanumeric())).collect();
    let stop = ["параметры", "возвращаемое значение", "parameters", "пример", "returns"];
    let head: Vec<&str> = clean.iter().take_while(|l| !stop.iter().any(|s| l.to_lowercase().starts_with(s))).copied().collect();
    let first = head.join(" ");
    let short = first.split_once(". ").map_or(first.as_str(), |x| x.0).chars().take(180).collect::<String>().trim_end_matches('.').to_owned();
    (short, clean.join(" ").chars().take(1200).collect())
}

/// Методы одного модуля: описание, имя и слова с весами.
fn scan(text: &str, title: &str, mut term: impl FnMut(&str, &mut Vec<u32>)) -> Vec<(Method, Vec<(u32, u8)>)> {
    static HEAD: OnceLock<regex::Regex> = OnceLock::new();
    let head = HEAD.get_or_init(|| regex::Regex::new(r"(?i)^\s*(?:асинх\s+|async\s+)?(?:процедура|функция|procedure|function)\s+([\p{L}\p{N}_]+)\s*\(").unwrap());
    let mut out: Vec<(Method, Vec<(u32, u8)>)> = vec![];
    let (mut notes, mut weights): (Vec<&str>, HashMap<u32, u16>) = (vec![], HashMap::new());
    let mut open: Option<Method> = None;
    let mut ids = vec![];
    let mut place = vec![];
    term(title, &mut place);
    for (i, line) in text.lines().enumerate() {
        let t = line.trim_start();
        let first = t.chars().next().unwrap_or(' ');
        if open.is_none() {
            if t.starts_with("//") {
                notes.push(t);
                continue;
            }
            if first == '&' {
                continue;
            }
            if matches!(first, 'П' | 'п' | 'Ф' | 'ф' | 'А' | 'а' | 'P' | 'p' | 'F' | 'f') && let Some(c) = head.captures(line) {
                let (short, full) = about(&notes);
                weights.clear();
                let mut add = |t: &str, w: u16, most: u16, ids: &mut Vec<u32>| {
                    ids.clear();
                    term(t, ids);
                    ids.iter().for_each(|id| { let v = weights.entry(*id).or_default(); if *v < most { *v = (*v + w).min(most) } });
                };
                add(&full, 14, 34, &mut ids);
                add(&c[1], 40, 74, &mut ids);
                ids.sort_unstable();
                ids.dedup();
                open = Some(Method { module: 0, line: i as u32, size: ids.len().min(255) as u8, export: false, name: c[1].to_owned(), about: short });
                place.iter().for_each(|id| *weights.entry(*id).or_default() += 9);
            }
            notes.clear();
            if open.is_none() {
                continue;
            }
        }
        let m = open.as_mut().unwrap();
        if matches!(first, 'К' | 'к' | 'E' | 'e') {
            let low = t.chars().take(16).collect::<String>().to_lowercase();
            if ["конецпроцедуры", "конецфункции", "endprocedure", "endfunction"].iter().any(|e| low.starts_with(e)) {
                let mut m = open.take().unwrap();
                // Слово, которое встречается в теле много раз, говорит о методе больше, но не бесконечно.
                let mut v: Vec<(u32, u8)> = weights.iter().map(|(k, w)| (*k, (*w).min(120) as u8)).collect();
                v.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                v.truncate(70);
                m.about.shrink_to_fit();
                out.push((m, v));
                continue;
            }
        }
        if i as u32 <= m.line + 12 && !m.export {
            let low = line.to_lowercase();
            m.export = low.contains("экспорт") || low.contains(" export");
        }
        if i as u32 > m.line {
            ids.clear();
            term(line, &mut ids);
            ids.iter().for_each(|id| { let v = weights.entry(*id).or_default(); if *v < 30 { *v += if *v >= 16 { 1 } else { 3 } } });
        }
    }
    out
}

static DONE: AtomicUsize = AtomicUsize::new(0);
static ALL: AtomicUsize = AtomicUsize::new(0);
static STOP_IT: AtomicBool = AtomicBool::new(false);
static SLOT: Mutex<Option<(String, Arc<Index>)>> = Mutex::new(None);

pub fn progress() -> Value {
    json!([DONE.load(SeqCst), ALL.load(SeqCst)])
}

pub fn stop() {
    STOP_IT.store(true, SeqCst);
}

/// По словам языка и самым частым основам искать бесполезно.
fn noise(w: &str) -> bool {
    const LANG: &str = " если тогда иначе иначеесли конец для каждого цикл конеццикла пока процедура функция конецпроцедуры конецфункции возврат попытка исключение новый экспорт знач или истина ложь неопределено перем выбрать как где из по есть null ";
    w.chars().count() < 3 && !w.eq_ignore_ascii_case("эп") || LANG.contains(&format!(" {} ", w.to_lowercase())) || w.starts_with(|c: char| c.is_numeric())
}

impl Index {
    fn build(root: &Path) -> Result<Self, String> {
        let mut files: Vec<String> = walkdir::WalkDir::new(root).into_iter().flatten().filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "bsl")).map(|e| e.path().strip_prefix(root).unwrap_or(e.path()).to_string_lossy().replace('\\', "/")).collect();
        files.sort();
        ALL.store(files.len(), SeqCst);
        DONE.store(0, SeqCst);
        let next = AtomicUsize::new(0);
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2)).min(8);
        type Part = (HashMap<String, u32>, Vec<(u32, Vec<(Method, Vec<(u32, u8)>)>)>);
        let parts: Vec<Part> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..workers).map(|_| s.spawn(|| {
                let (mut terms, mut known): (HashMap<String, u32>, HashMap<String, Option<u32>>) = Default::default();
                let mut found = vec![];
                while !STOP_IT.load(SeqCst) {
                    let n = next.fetch_add(1, SeqCst);
                    let Some(rel) = files.get(n) else { break };
                    DONE.fetch_add(1, SeqCst);
                    let Ok(text) = project::read(&root.join(rel)) else { continue };
                    let term = |t: &str, out: &mut Vec<u32>| {
                        for w in words(t) {
                            let id = match known.get(w) {
                                Some(id) => *id,
                                None => {
                                    let id = (!noise(w)).then(|| { let next = terms.len() as u32; *terms.entry(stem(w)).or_insert(next) });
                                    known.insert(w.to_owned(), id);
                                    id
                                }
                            };
                            out.extend(id);
                        }
                    };
                    let list = scan(&text, &audit::title(rel), term);
                    if !list.is_empty() {
                        found.push((n as u32, list));
                    }
                }
                (terms, found)
            })).collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).collect()
        });
        if STOP_IT.load(SeqCst) {
            return Err("Чтение модулей остановлено".into());
        }
        let mut me = Self { modules: files, ..Default::default() };
        let mut all = vec![];
        for (terms, found) in parts {
            let mut map = vec![0u32; terms.len()];
            for (t, id) in terms {
                let next = me.terms.len() as u32;
                map[id as usize] = *me.terms.entry(t).or_insert(next);
            }
            all.extend(found.into_iter().map(|(n, list)| (n, list.into_iter().map(|(m, v)| (m, v.into_iter().map(|(t, w)| (map[t as usize], w)).collect::<Vec<_>>())).collect::<Vec<_>>())));
        }
        all.sort_by_key(|x| x.0);
        me.posts = vec![vec![]; me.terms.len()];
        for (n, list) in all {
            for (mut m, v) in list {
                m.module = n;
                let id = me.methods.len() as u32;
                v.into_iter().for_each(|(t, w)| me.posts[t as usize].push((id, w)));
                me.methods.push(m);
            }
        }
        me.posts.iter_mut().for_each(Vec::shrink_to_fit);
        Ok(me)
    }

    /// Основы вопроса: каждое слово со своими близкими понятиями и весом каждого.
    fn meaning(&self, question: &str) -> Vec<Vec<(u32, f32)>> {
        static GROUPS: OnceLock<Vec<Vec<String>>> = OnceLock::new();
        let groups = GROUPS.get_or_init(|| NEAR.iter().map(|g| g.split(' ').map(stem).collect()).collect());
        let mut seen = std::collections::HashSet::new();
        let mut out = vec![];
        for w in words(question) {
            let low = w.to_lowercase();
            let s = stem(w);
            if low.chars().count() < 2 || STOP.contains(&format!(" {low} ")) || STOP.contains(&format!(" {s} ")) || !seen.insert(s.clone()) {
                continue;
            }
            let mut set: HashMap<u32, f32> = HashMap::new();
            match self.terms.get(&s) {
                Some(id) => drop(set.insert(*id, 1.0)),
                // Опечатка или редкая форма: берём похожие слова самой конфигурации.
                None => for (t, id) in self.terms.iter().filter(|(t, _)| close(t, &s)) { set.insert(*id, if t.starts_with(&s) || s.starts_with(t.as_str()) { 0.8 } else { 0.6 }); },
            }
            for g in groups.iter().filter(|g| g.contains(&s)) {
                g.iter().filter_map(|t| self.terms.get(t)).for_each(|id| { set.entry(*id).or_insert(0.5); });
            }
            // Слово, которого в конфигурации нет, тоже остаётся: без него ответ неполный.
            out.push(set.into_iter().collect());
        }
        out
    }

    fn best(&self, question: &str, only: &[&str], max: usize) -> Vec<(u32, f32)> {
        let want = self.meaning(question);
        let count = want.len();
        if count == 0 {
            return vec![];
        }
        let total = self.methods.len() as f32;
        // Счёт, сколько слов вопроса нашлось и сколько из них в имени.
        let mut score: HashMap<u32, (f32, u16, u16)> = HashMap::new();
        let mut one: HashMap<u32, (f32, bool)> = HashMap::new();
        for set in &want {
            one.clear();
            for (t, k) in set {
                let list = &self.posts[*t as usize];
                let rare = (1.0 + total / (list.len() as f32 + 1.0)).ln();
                for (m, w) in list {
                    let w = *w as f32;
                    let v = rare * k * (w * 2.4 / (w + 26.0));
                    let e = one.entry(*m).or_insert((0.0, false));
                    if v > e.0 {
                        *e = (v, w >= 40.0);
                    }
                }
            }
            for (m, (v, name)) in &one {
                let e = score.entry(*m).or_insert((0.0, 0, 0));
                e.0 += v;
                e.1 += 1;
                e.2 += *name as u16;
            }
        }
        let mut heap = BinaryHeap::new();
        for (m, (v, hits, named)) in score {
            let x = &self.methods[m as usize];
            if !only.is_empty() {
                let rel = &self.modules[x.module as usize];
                let name = format!("{} {rel}", audit::title(rel)).to_lowercase();
                if !only.iter().all(|w| name.contains(w)) {
                    continue;
                }
            }
            let cover = (hits as f32 / count as f32).powf(1.4);
            // Имя, состоящее почти целиком из слов вопроса, точнее длинного.
            let exact = 1.0 + 0.7 * named as f32 / (x.size.max(1) as f32 + 1.0);
            let v = v * cover * exact * if x.export { 1.12 } else { 1.0 } * if x.about.is_empty() { 0.95 } else { 1.0 };
            heap.push(((v * 10_000.0) as u64, std::cmp::Reverse(m)));
        }
        // Одинаковые обработчики есть в сотнях модулей: показываем не больше двух.
        let mut same: HashMap<String, usize> = HashMap::new();
        let mut out = vec![];
        while out.len() < max && let Some((v, std::cmp::Reverse(m))) = heap.pop() {
            let n = same.entry(self.methods[m as usize].name.to_lowercase()).or_default();
            *n += 1;
            if *n <= 2 {
                out.push((m, v as f32 / 10_000.0));
            }
        }
        out
    }

    fn write(&self, p: &Path, key: &str) -> std::io::Result<()> {
        let mut b: Vec<u8> = vec![];
        let n = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
        let t = |b: &mut Vec<u8>, s: &str| { b.extend_from_slice(&(s.len() as u32).to_le_bytes()); b.extend_from_slice(s.as_bytes()); };
        n(&mut b, FORM);
        t(&mut b, key);
        n(&mut b, self.modules.len() as u32);
        self.modules.iter().for_each(|m| t(&mut b, m));
        n(&mut b, self.methods.len() as u32);
        for m in &self.methods {
            n(&mut b, m.module);
            n(&mut b, m.line);
            b.extend([m.size, m.export as u8]);
            t(&mut b, &m.name);
            t(&mut b, &m.about);
        }
        n(&mut b, self.terms.len() as u32);
        for (w, id) in &self.terms {
            t(&mut b, w);
            n(&mut b, *id);
        }
        for list in &self.posts {
            n(&mut b, list.len() as u32);
            for (m, w) in list {
                n(&mut b, *m);
                b.push(*w);
            }
        }
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        // Недописанный файл не должен сойти за готовый.
        let part = p.with_extension("part");
        std::fs::write(&part, b)?;
        std::fs::rename(part, p)
    }

    fn read(p: &Path, key: &str) -> Option<Self> {
        let b = std::fs::read(p).ok()?;
        let mut at = 0usize;
        let mut take = |k: usize| { let s = b.get(at..at.checked_add(k)?)?; at += k; Some(s) };
        macro_rules! n { () => { u32::from_le_bytes(take(4)?.try_into().ok()?) }; }
        macro_rules! t { () => {{ let k = n!() as usize; String::from_utf8(take(k)?.to_vec()).ok()? }}; }
        if n!() != FORM || t!() != key {
            return None;
        }
        let mut me = Self::default();
        for _ in 0..n!() {
            me.modules.push(t!());
        }
        for _ in 0..n!() {
            let (module, line) = (n!(), n!());
            let f = take(2)?;
            let (size, export) = (f[0], f[1] == 1);
            if module as usize >= me.modules.len() {
                return None;
            }
            me.methods.push(Method { module, line, size, export, name: t!(), about: t!() });
        }
        let terms = n!();
        for _ in 0..terms {
            let (w, id) = (t!(), n!());
            if id >= terms {
                return None;
            }
            me.terms.insert(w, id);
        }
        for _ in 0..terms {
            let k = n!() as usize;
            let raw = take(k.checked_mul(5)?)?;
            let list: Vec<(u32, u8)> = raw.chunks_exact(5).map(|c| (u32::from_le_bytes([c[0], c[1], c[2], c[3]]), c[4])).collect();
            if list.iter().any(|x| x.0 as usize >= me.methods.len()) {
                return None;
            }
            me.posts.push(list);
        }
        Some(me)
    }
}

/// Одно слово продолжает другое или отличается одной буквой.
fn close(a: &str, b: &str) -> bool {
    let (x, y) = (a.chars().count(), b.chars().count());
    if x < 4 || y < 4 || x.abs_diff(y) > 3 {
        return false;
    }
    if a.starts_with(b) || b.starts_with(a) {
        return true;
    }
    if x.abs_diff(y) > 1 || y < 5 {
        return false;
    }
    let same = a.chars().zip(b.chars()).take_while(|(p, q)| p == q).count();
    let tail = a.chars().rev().zip(b.chars().rev()).take_while(|(p, q)| p == q).count();
    same + tail + 1 >= x.max(y)
}

fn cache(root: &Path) -> (PathBuf, String) {
    let when = ["ConfigDumpInfo.xml", "Configuration.xml"].map(|f| std::fs::metadata(root.join(f)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()));
    let place = root.to_string_lossy().to_lowercase();
    let name = place.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    (crate::update::local().join("index").join(format!("{name:016x}.bin")), format!("{place}|{}|{}", when[0], when[1]))
}

/// Указатель выгрузки: из памяти, с диска или заново. Второй поиск ждёт первого.
fn index(root: &Path, again: bool) -> Result<Arc<Index>, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let root = &project::resolve(root, "")?;
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (file, key) = cache(root);
    if !again {
        if let Some((_, i)) = SLOT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|x| x.0 == key) {
            return Ok(i.clone());
        }
        if let Some(i) = Index::read(&file, &key) {
            let i = Arc::new(i);
            *SLOT.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, i.clone()));
            return Ok(i);
        }
    }
    STOP_IT.store(false, SeqCst);
    let built = Index::build(root);
    ALL.store(0, SeqCst);
    let i = Arc::new(built?);
    if i.methods.is_empty() {
        return Err("В папке с выгрузкой нет ни одного модуля с методами".into());
    }
    // Без файла на диске поиск тоже работает, просто следующий запуск прочитает модули заново.
    let _ = i.write(&file, &key);
    *SLOT.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, i.clone()));
    Ok(i)
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub path: String,
    pub line: usize,
    pub name: String,
    pub about: String,
    /// От 0 до 100 относительно лучшего ответа.
    pub near: usize,
    pub export: bool,
}

pub fn search(root: &Path, question: &str, only: &str, max: usize) -> Result<Vec<Hit>, String> {
    let question = question.trim();
    if question.chars().count() < 3 {
        return Err("Опишите словами, что делает нужный код".into());
    }
    let i = index(root, false)?;
    let only = only.to_lowercase();
    let found = i.best(question, &only.split_whitespace().collect::<Vec<_>>(), max);
    let top = found.first().map_or(1.0, |x| x.1).max(0.001);
    Ok(found.into_iter().map(|(m, v)| {
        let m = &i.methods[m as usize];
        Hit { path: i.modules[m.module as usize].clone(), line: m.line as usize, name: m.name.clone(), about: m.about.clone(), near: (v / top * 100.0).round() as usize, export: m.export }
    }).collect())
}

/// Ответ странице. `again`: прочитать модули заново.
pub fn page(root: &Path, question: &str, only: &str, again: bool) -> Result<Value, String> {
    if again {
        index(root, true)?;
    }
    let list: Vec<Value> = search(root, question, only, SHOW)?.into_iter().map(|h| json!([audit::title(&h.path), h.path, h.line, h.name, h.about, h.near, h.export])).collect();
    let i = index(root, false)?;
    Ok(json!({"list": list, "methods": i.methods.len(), "modules": i.modules.len()}))
}

/// Ответ модели, которая ищет сама.
pub fn listing(root: &Path, question: &str, only: &str, max: usize) -> Result<String, String> {
    let list = search(root, question, only, max)?;
    if list.is_empty() {
        return Ok("Ничего похожего не найдено".into());
    }
    Ok(list.iter().filter(|h| crate::sent::barred_path(&h.path).is_none()).map(|h| format!("{}:{}: {}{}{}", h.path, h.line + 1, h.name, if h.export { " (экспорт)" } else { "" }, if h.about.is_empty() { String::new() } else { format!(": {}", h.about) })).collect::<Vec<_>>().join("\n"))
}

/// Вопрос модели: выбрать из найденного подходящее.
pub fn prompt(question: &str, list: &[(String, String, String)]) -> String {
    let rows: String = list.iter().enumerate().map(|(i, (name, place, about))| format!("{}. {name} ({place}){}{about}\n", i + 1, if about.is_empty() { "" } else { ": " })).collect();
    format!("Разработчик ищет в конфигурации 1С: «{question}».\nНайденные методы:\n{rows}\nВыбери до 8 методов, которые лучше всего подходят по смыслу, самый подходящий первым. Ответь только их номерами через запятую. Если не подходит ни один, ответь 0.")
}

/// Номера из ответа модели, с нуля.
pub fn chosen(answer: &str, len: usize) -> Vec<usize> {
    let mut out = vec![];
    for n in answer.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<usize>().ok()) {
        if (1..=len).contains(&n) && !out.contains(&(n - 1)) {
            out.push(n - 1);
        }
    }
    out.truncate(8);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stems_meet() {
        for same in ["заполнить заполнение заполняет заполнения", "остаток остатки остатков", "выгрузка выгрузить выгрузки", "проверка проверить проверяет", "печать печатная печати", "цена цены", "удаление удалить", "номенклатура номенклатуры номенклатуре"] {
            let s: std::collections::HashSet<String> = same.split(' ').map(stem).collect();
            assert_eq!(s.len(), 1, "{same}: {s:?}");
        }
        assert_ne!(stem("контрагент"), stem("контроль"));
        assert_eq!(words("ОстаткиТоваровНаСкладах, HTTPСервис1"), ["Остатки", "Товаров", "На", "Складах", "HTTP", "Сервис", "1"]);
    }
    #[test]
    fn finds_by_meaning() {
        let _alone = crate::meta::tests::alone();
        let root = crate::meta::tests::sample("sense");
        let dir = root.join("CommonModules/Склады/Ext");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Module.bsl"), "\u{FEFF}// Возвращает свободный остаток товара на складе. Учитывает резервы.\n//\n// Параметры:\n//  Склад - ссылка\n&НаСервере\nФункция ОстатокТовара(Склад) Экспорт\n\tВозврат 1;\nКонецФункции\n\nПроцедура ОтправитьПисьмоКлиенту(Адрес)\n\tПочта = Новый ИнтернетПочта;\nКонецПроцедуры\n\nПроцедура ПересчитатьКурсыВалют()\nКонецПроцедуры\n").unwrap();
        let go = |q: &str, only: &str| search(&root, q, only, 5).unwrap().into_iter().map(|h| h.name).collect::<Vec<_>>();
        assert_eq!(go("сколько товара есть в наличии", "")[0], "ОстатокТовара");
        assert_eq!(go("послать email покупателю", "")[0], "ОтправитьПисьмоКлиенту");
        assert_eq!(go("перерасчёт валюты", "")[0], "ПересчитатьКурсыВалют");
        assert!(go("остаток товара", "документ").is_empty());
        let h = &search(&root, "остаток", "", 5).unwrap()[0];
        assert_eq!((h.line, h.about.as_str(), h.export, h.near), (5, "Возвращает свободный остаток товара на складе", true, 100));
        // С диска читается то же самое, а чужой или испорченный файл не принимается.
        let i = Index::build(&root).unwrap();
        let p = root.join("sense.bin");
        i.write(&p, "ключ").unwrap();
        assert_eq!(Index::read(&p, "ключ").unwrap(), i);
        assert!(Index::read(&p, "другой").is_none());
        std::fs::write(&p, &std::fs::read(&p).unwrap()[..60]).unwrap();
        assert!(Index::read(&p, "ключ").is_none());
    }
    #[test]
    fn reads_choice() {
        assert_eq!(chosen("Подходят 3, 1 и 12. 3", 5), [2, 0]);
        assert!(chosen("0", 5).is_empty());
    }
    /// Большая выгрузка: AI1C_DUMP, запуск с --ignored --nocapture.
    #[test]
    #[ignore]
    fn real_dump() {
        let root = PathBuf::from(std::env::var("AI1C_DUMP").unwrap());
        let t = std::time::Instant::now();
        let i = Index::build(&root).unwrap();
        println!("построен за {:.1?}: методов {}, основ {}, связей {}", t.elapsed(), i.methods.len(), i.terms.len(), i.posts.iter().map(Vec::len).sum::<usize>());
        let p = std::env::temp_dir().join("ai1c-sense.bin");
        let t = std::time::Instant::now();
        i.write(&p, "к").unwrap();
        println!("записан за {:.1?}, {} МБ", t.elapsed(), std::fs::metadata(&p).unwrap().len() / 1_000_000);
        let t = std::time::Instant::now();
        let i = Index::read(&p, "к").unwrap();
        println!("прочитан за {:.1?}", t.elapsed());
        let _ = std::fs::remove_file(&p);
        for q in ["отправка письма клиенту с вложением", "как считается свободный остаток товара", "перевод суммы в другую валюту по курсу", "проверка ИНН контрагента", "сумма прописью", "загрузка данных из excel", "удалить помеченные объекты", "права пользователя на объект", "где формируется печатная форма счета"] {
            let t = std::time::Instant::now();
            let v = i.best(q, &[], 6);
            println!("\n{q} ({:.0?})", t.elapsed());
            for (m, s) in v {
                let m = &i.methods[m as usize];
                println!("  {s:.1} {} [{}] {}", m.name, audit::title(&i.modules[m.module as usize]), m.about.chars().take(80).collect::<String>());
            }
        }
    }
}
