//! Состав того, что возвращают функции: колонки таблиц, ключи структур, элементы массивов.
//!
//! Обычно он виден по тексту. Когда нет (внешний источник, динамический запрос), функцию
//! выполняет подключённая база, всегда с откатом. Запоминаем только имена и типы, не данные,
//! и держим их в памяти, пока открыт помощник.
use crate::meta::{self, Attr};
use crate::patch;
use crate::query;
use crate::types::{K, Method, Part, Scope, Ty};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, Mutex, MutexGuard};

const MARK: &str = "ИИ_Состав:";
const TABLES: [&str; 2] = ["ТаблицаЗначений", "ДеревоЗначений"];
/// Значения, о которых без состава сказать нечего.
const BOXES: [&str; 11] = ["ТаблицаЗначений", "ДеревоЗначений", "Структура", "ФиксированнаяСтруктура", "РезультатЗапроса", "ВыборкаИзРезультатаЗапроса", "СтрокаТаблицыЗначений", "СтрокаДереваЗначений", "Массив", "ФиксированныйМассив", "Соответствие"];
/// Методы, которые только читают или меняют значения в памяти. Любой другой ждёт решения человека.
const READS: &str = " выбрать select выгрузить unload выгрузитьколонку unloadcolumn загрузитьколонку loadcolumn пустой isempty следующий next количество count добавить add вставить insert найти find найтистроки findrows найтипокоду findbycode найтипонаименованию findbydescription найтипореквизиту findbyattribute найтипономеру findbynumber найтипоссылке получить get получитьобъект getobject получитьмакет gettemplate свойство property установитьпараметр setparameter сортировать sort свернуть groupby скопировать copy скопироватьколонки copycolumns заполнитьзначения fillvalues очистить clear пустаяссылка emptyref метаданные metadata остатки balance обороты turnovers остаткииобороты balanceandturnovers срезпоследних slicelast срезпервых slicefirst получитьпоследнее getlast получитьпервое getfirst владелец owner индекс indexof граница ubound итог total типы types содержиттип containstype привестизначение adjustvalue уникальныйидентификатор uuid полноеимя fullname найтипотипу findbytype найтипополномуимени findbyfullname уровень level сбросить reset найтиследующий findnext получитьобласть getarea установитьстроку setstring прочитатьстроку readline получитьтекст gettext получитьтекстмодели выбратьпоссылке толькочтение ";
/// Их методы меняют только память, даже «Удалить».
const MEMORY: [&str; 14] = ["ТаблицаЗначений", "ДеревоЗначений", "Массив", "Структура", "Соответствие", "СписокЗначений", "СтрокаТаблицыЗначений", "СтрокаДереваЗначений", "КоллекцияСтрокДереваЗначений", "КоллекцияКолонокТаблицыЗначений", "КоллекцияКолонокДереваЗначений", "Запрос", "РезультатЗапроса", "ВыборкаИзРезультатаЗапроса"];
/// Что можно создать без последствий. Соединения, COM и запись файлов сюда не входят.
const MAKES: &str = " таблицазначений valuetable деревозначений valuetree структура structure фиксированнаяструктура fixedstructure соответствие map фиксированноесоответствие fixedmap массив array фиксированныймассив fixedarray списокзначений valuelist запрос query менеджервременныхтаблиц temptablesmanager описаниетипов typedescription квалификаторычисла numberqualifiers квалификаторыстроки stringqualifiers квалификаторыдаты datequalifiers стандартныйпериод standardperiod граница boundary уникальныйидентификатор uuid чтениеjson jsonreader записьjson jsonwriter параметрызаписиjson jsonwritersettings настройкисериализацииjson jsonserializersettings потоквпамяти memorystream ";
/// Глобальные функции, известные и без справки платформы.
const PLAIN: &str = " сообщить message строка string число number дата date булево boolean тип type типзнч typeof формат format сокрлп trimall сокрл triml сокрп trimr лев left прав right сред mid найти find врег upper нрег lower символ char кодсимвола charcode пустаястрока isblankstring цел int окр round макс max мин min год year месяц month день day час hour минута minute секунда second нстр nstr текущаядата currentdate текущаядатасеанса currentsessiondate значениезаполнено valueisfilled заполнитьзначениясвойств fillpropertyvalues предопределенноезначение predefinedvalue xmlстрока xmlstring xmlзначение xmlvalue прочитатьjson readjson записатьjson writejson описаниеошибки errordescription информацияобошибке errorinfo подробноепредставлениеошибки краткоепредставлениеошибки ";
/// Глобальные функции с такими словами в имени меняют базу, файлы или сеанс.
const HARM: [&str; 44] = ["удал", "delet", "remov", "запис", "write", "сохран", "save", "установ", "set", "перемест", "move", "копир", "copy", "объедин", "merge", "раздел", "split", "созда", "create", "заверш", "terminat", "exit", "запуст", "run", "нача", "begin", "start", "фиксир", "commit", "отмен", "rollback", "выполн", "execut", "вычисл", "eval", "обнов", "update", "блокир", "lock", "подключ", "attach", "com", "отправ", "восстан"];

struct Fact {
    /// Для какого текста функции это узнали.
    key: String,
    name: String,
    ty: Ty,
}

/// По месту функции: модуль и имя строчными буквами.
static FACTS: LazyLock<Mutex<HashMap<String, Fact>>> = LazyLock::new(Default::default);

fn facts() -> MutexGuard<'static, HashMap<String, Fact>> {
    FACTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Функция, состав результата которой по тексту не виден.
pub struct Want {
    pub name: String,
    pub key: String,
    /// Почему её не стоит выполнять без спроса.
    pub risk: Vec<String>,
    /// Над какой строкой показать кнопку запуска.
    line: usize,
    /// Строки вызовов: там кнопка нужнее всего.
    calls: Vec<usize>,
    /// К результату уже обращаются. Пока нет, функция сама не запускается.
    used: bool,
    place: String,
    module: String,
    lines: usize,
    /// Реквизиты формы, от которых зависит результат: прочитанные вместе со значением и незаполненные.
    have: Vec<String>,
    lack: Vec<String>,
    /// Состав уже ясен: выполнять стоит, только чтобы посмотреть сами данные.
    known: bool,
    /// Поля уже читали с формы: пустые человек оставил сам.
    seen: bool,
    values: Vec<(String, String)>,
    /// Форму может открыть сам помощник.
    opens: bool,
}

/// Форма объекта, для которого пишут код: что искать в базе и какой файл открыть.
pub fn form(s: &Scope) -> Result<(Value, Option<std::path::PathBuf>), String> {
    let o = s.subject().ok_or("Выберите обработку или отчёт кнопкой «Контекст»: без этого неизвестно, какую форму открыть")?;
    let (object, own) = crate::held::names(s);
    // Без названной формы откроется основная.
    let form = if s.part() == Part::Form { s.form().map(|f| f.name.clone()) } else { None };
    Ok((json!({"kind": o.kind, "name": o.name, "form": form.unwrap_or_default(), "object": object, "own": own}), s.outer.as_ref().and_then(|x| x.file())))
}

fn opens(kind: &str) -> bool {
    matches!(kind, "ВнешняяОбработка" | "ВнешнийОтчет" | "Обработка" | "Отчет")
}

impl Want {
    pub fn about(&self) -> Value {
        json!({"name": self.name, "key": self.key, "risk": self.risk, "line": self.line, "calls": self.calls, "used": self.used, "have": self.have, "lack": self.lack, "seen": self.seen, "known": self.known, "opens": self.opens})
    }
    pub fn job(&self) -> (String, usize, Vec<(String, String)>) {
        (self.module.clone(), self.lines, self.values.clone())
    }
    /// Запомнить, что ответила база. Возвращает короткий рассказ о составе.
    pub fn learn(&self, said: &str) -> String {
        let ty = read(said);
        let text = tell(&ty);
        facts().insert(self.place.clone(), Fact { key: self.key.clone(), name: self.name.clone(), ty });
        text
    }
}

fn place(s: &Scope, name: &str) -> String {
    let whose = s.subject().map_or(String::new(), |o| format!("{}.{}", o.kind, o.name));
    format!("{whose}|{}|{}", s.title, name.to_lowercase())
}

pub fn known(s: &Scope, m: &Method) -> Option<Ty> {
    if facts().is_empty() {
        return None;
    }
    let place = place(s, &m.name);
    // Функцию правят: до нового запуска прежний состав полезнее, чем никакой.
    facts().get(&place).map(|f| f.ty.clone())
}

fn common(module: &str, name: &str) -> String {
    format!("{}.{}", module.to_lowercase(), name.to_lowercase())
}

pub fn known_common(module: &str, name: &str) -> Option<Ty> {
    facts().get(&common(module, name)).map(|f| f.ty.clone())
}

/// Состав функций, упомянутых в коде: сведения для модели.
pub fn told(code: &str) -> String {
    let words: HashSet<String> = query::tokens(code).into_iter().map(|t| t.low).collect();
    let mut list: Vec<String> = facts().values().filter(|f| words.contains(&f.name.rsplit('.').next().unwrap_or("").to_lowercase())).map(|f| format!("{}() возвращает {}", f.name, tell(&f.ty))).collect();
    list.sort();
    if list.is_empty() { String::new() } else { format!("{}\n\n", list.join("\n")) }
}

fn tell(ty: &Ty) -> String {
    let show = |keys: &[(String, Ty)]| keys.iter().take(60).map(|(n, t)| if t.names.is_empty() { n.clone() } else { format!("{n}: {}", t.names.join("|")) }).collect::<Vec<_>>().join(", ");
    let mut out = if ty.names.is_empty() { "Неопределено".to_owned() } else { ty.text() };
    // Ключи соответствия это уже данные базы: в рассказ, который увидит и модель, они не попадают.
    if !ty.keys.is_empty() && !ty.is("Соответствие") {
        out += &format!(" ({})", show(&ty.keys));
    } else if let Some(i) = &ty.items {
        out += &format!(", внутри {}{}", i.text(), if i.keys.is_empty() { String::new() } else { format!(" ({})", show(&i.keys)) });
    }
    out
}

// ---------- что неясно ----------
fn clear(s: &Scope, ty: &Ty, depth: u8) -> bool {
    if ty.names.is_empty() || ty.is("Произвольный") {
        return false;
    }
    if !ty.names.iter().any(|n| BOXES.contains(&n.as_str())) {
        return true;
    }
    let fields = ty.query.as_ref().is_some_and(|q| !s.query_fields(q).is_empty());
    let inside = !ty.keys.is_empty() || ty.items.is_some() || fields;
    let whole = depth > 2 || !ty.is("Структура") || ty.keys.iter().all(|k| clear(s, &k.1, depth + 1));
    inside && whole
}

/// Текст запроса или имена колонок собирают на ходу: по видимой части всего состава не узнать.
fn pieced(s: &Scope, m: &Method) -> bool {
    (m.body..m.to).any(|i| {
        let query = s.toks[i].k == K::Text && { let low = &s.toks[i].low; low.contains("выбрать") || low.contains("select") };
        let column = s.word(i, &["колонки", "columns"]) && s.word(i + 2, &["добавить", "add"]) || s.word(i, &["вставить", "insert"]) && s.sign(i - 1, ".") && s.chain(i - 2, i - 1, 0).0.is("Структура");
        let open = if s.word(i, &["вставить", "insert"]) { i + 1 } else { i + 3 };
        let made = column && s.sign(open, "(") && s.args(open).first().is_some_and(|a| a.1 != a.0 + 1 || s.toks[a.0].k != K::Text);
        made || query && (s.sign(i + 1, "+") || s.sign(i - 1, "+")) || s.word(i, &["стрзаменить", "strreplace"]) && s.word(i + 4, &["текст", "text"])
    })
}

/// Вызов функции: чья она, где имя и где открывающая скобка.
struct Call {
    module: Option<String>,
    name: usize,
    open: usize,
}

fn called(s: &Scope, i: usize) -> Option<Call> {
    let t = s.toks.get(i).filter(|t| t.k == K::Word)?;
    // После точки метод чужой, а после слова «Функция» стоит заголовок, не вызов.
    if i > 0 && (s.sign(i - 1, ".") || s.word(i - 1, &["функция", "процедура", "function", "procedure"])) {
        return None;
    }
    if s.sign(i + 1, "(") {
        return s.method_named(&t.low).map(|_| Call { module: None, name: i, open: i + 1 });
    }
    if s.sign(i + 1, ".") && s.sign(i + 3, "(") {
        return s.common_module(&t.low).map(|m| Call { module: Some(m), name: i + 2, open: i + 3 });
    }
    None
}

/// Результат положили в переменную: `ТЗ = Получить();`
fn kept(s: &Scope, i: usize) -> bool {
    i >= 2 && s.sign(i - 1, "=") && s.toks[i - 2].k == K::Word && (i == 2 || s.sign(i - 3, ";") || s.word(i - 3, &["тогда", "then", "иначе", "else", "цикл", "do", "попытка", "try"]) || !s.sign(i - 3, ".") && s.toks[i - 3].line != s.toks[i - 2].line)
}

/// Обращаются ли к содержимому результата: через точку, скобки или в цикле.
fn used(s: &Scope, i: usize, open: usize) -> bool {
    let from = |k: usize| k > 0 && s.word(k - 1, &["из", "in"]);
    let next = s.close(open) + 1;
    if s.sign(next, ".") || s.sign(next, "[") || from(i) {
        return true;
    }
    if !kept(s, i) {
        return false;
    }
    let (low, end) = (&s.toks[i - 2].low, s.method_of(i).map_or(s.toks.len(), |m| m.to));
    (next..end.min(s.toks.len())).any(|k| s.toks[k].k == K::Word && s.toks[k].low == *low && !s.sign(k - 1, ".") && (s.sign(k + 1, ".") || s.sign(k + 1, "[") || from(k)))
}

/// Только те, которые нужно выполнить, чтобы узнать состав.
#[cfg(test)]
pub fn wants(s: &Scope) -> Vec<Want> {
    all(s).into_iter().filter(|w| !w.known).take(12).collect()
}

/// Функции этого модуля и общих модулей, чей состав узнают в базе, и те, где он ясен (`known`):
/// содержимое их результата тоже можно посмотреть.
pub fn all(s: &Scope) -> Vec<Want> {
    let mut out: Vec<Want> = vec![];
    let mut seen = HashSet::new();
    for i in 0..s.toks.len() {
        let Some(c) = called(s, i) else { continue };
        let own = c.module.is_none().then(|| s.method_named(&s.toks[c.name].low)).flatten();
        if own.is_some_and(|m| !s.methods[m].function || s.methods[m].directive == "&наклиенте" || s.methods[m].directive == "&atclient") || !used(s, i, c.open) && !(own.is_some() && kept(s, i)) {
            continue;
        }
        let name = match &c.module {
            Some(m) => format!("{m}.{}", s.raw(c.name)),
            None => s.methods[own.unwrap()].name.clone(),
        };
        if !seen.insert(name.to_lowercase()) || out.len() >= 40 {
            continue;
        }
        // Из всех вызовов берём тот, где известно больше значений.
        let same: Vec<(usize, Call)> = (0..s.toks.len()).filter(|k| s.toks[*k].low == s.toks[i].low).filter_map(|k| Some((k, called(s, k)?))).filter(|x| s.toks[x.1.name].low == s.toks[c.name].low).collect();
        let mut calls: Vec<usize> = same.iter().filter(|(k, x)| used(s, *k, x.open) || kept(s, *k)).map(|(k, _)| s.toks[*k].line).collect();
        calls.dedup();
        let used = same.iter().any(|(k, x)| used(s, *k, x.open));
        let (args, before) = same.iter().map(|x| { let mut before = vec![]; (passed(s, x.1.open, &mut before, 0), before) }).min_by_key(|x| x.0.iter().filter(|a| *a == "Неопределено").count()).unwrap_or_default();
        let args = args.join(", ");
        let mut risk = vec![];
        let mut needs = vec![];
        for x in &same {
            crate::held::needs(s, x.1.open, s.close(x.1.open), &mut needs);
        }
        // Функции, чей результат передаётся в эту: они выполнятся вместе с ней, и опасность у них общая.
        let mut first: Vec<&Method> = vec![];
        for b in &before {
            match &b.module {
                Some(m) => common_risks(s, m, s.raw(b.name), &mut HashSet::new(), &mut risk),
                None => first.extend(s.method_named(&s.toks[b.name].low).map(|m| &s.methods[m])),
            }
            crate::held::needs(s, b.open, s.close(b.open), &mut needs);
        }
        if !first.is_empty() {
            risks(s, &trimmed(s, &first), &mut HashSet::new(), &mut risk);
            for (from, to) in first.iter().flat_map(|m| reach(s, m)) {
                crate::held::needs(s, from, to, &mut needs);
            }
        }
        let mut known;
        let boxed = |t: &Ty| t.names.iter().any(|n| BOXES.contains(&n.as_str()));
        let (code, place) = match (&c.module, own) {
            (None, Some(m)) => {
                let m = &s.methods[m];
                let all = s.outcomes(m, 0);
                let same = all.windows(2).all(|w| w[0].names == w[1].names);
                let ty = s.find_returns(m, 0);
                known = same && !pieced(s, m) && clear(s, &ty, 0);
                if known && !boxed(&ty) {
                    continue;
                }
                let code = trimmed(s, &first.iter().copied().chain([m]).collect::<Vec<_>>());
                risks(s, &trimmed(s, &[m]), &mut HashSet::new(), &mut risk);
                for (from, to) in reach(s, m) {
                    crate::held::needs(s, from, to, &mut needs);
                }
                (code, place(s, &m.name))
            }
            (Some(m), _) => {
                let ty = s.chain(i, s.close(c.open) + 1, 0).0;
                known = known_common(m, s.raw(c.name)).is_none() && clear(s, &ty, 0);
                if known && !boxed(&ty) {
                    continue;
                }
                common_risks(s, m, s.raw(c.name), &mut HashSet::new(), &mut risk);
                (if first.is_empty() { String::new() } else { trimmed(s, &first) }, common(m, s.raw(c.name)))
            }
            _ => continue,
        };
        needs.truncate(12);
        let paths: Vec<String> = needs.iter().map(|x| x.1.clone()).collect();
        let values = crate::held::sent(s, &paths);
        let key = {
            let mut h = std::hash::DefaultHasher::new();
            // Комментарии и отступы на результат не влияют.
            let words: Vec<String> = query::tokens(&code).into_iter().filter(|t| t.kind != query::Kind::Comment).map(|t| t.text.to_string()).collect();
            (&words, &place, &risk, crate::held::mark(&values)).hash(&mut h);
            format!("{:x}", h.finish())
        };
        let (mut have, mut lack) = (vec![], vec![]);
        for (n, p) in &needs {
            match crate::held::get(s, p) {
                Some(f) if !f.empty => have.push(format!("{n} = {}", crate::held::shown(n, &f).chars().take(40).collect::<String>())),
                _ => lack.push(n.clone()),
            }
        }
        // С пустыми полями состав мог не выясниться: тогда предложение заполнить форму остаётся.
        if let Some(f) = facts().get(&place).filter(|f| f.key == key && (lack.is_empty() || clear(s, &f.ty, 0))) {
            if !boxed(&f.ty) {
                continue;
            }
            known = true;
        }
        let module = module(s, &code, &format!("{name}({args})"));
        out.push(Want { line: own.map_or(s.toks[i].line, |m| s.methods[m].line), calls, used, name, key, risk, place, module, lines: code.lines().count(), have, lack, known, seen: needs.iter().all(|(_, p)| crate::held::get(s, p).is_some()), values, opens: s.subject().is_some_and(|o| opens(&o.kind)) });
    }
    out
}

// ---------- опасное ----------
fn add(risk: &mut Vec<String>, what: &str) {
    if risk.len() < 6 && !risk.iter().any(|r| r == what) {
        risk.push(what.to_owned());
    }
}

/// То же для готового кода целиком, вместе с методами общих модулей, которые он вызывает.
pub fn danger(s: &Scope, code: &str) -> Vec<String> {
    let (mut seen, mut out) = (HashSet::new(), vec![]);
    risks(s, code, &mut seen, &mut out);
    out
}

/// Чего в этом коде нельзя выполнять без спроса. Безопасным считается только знакомое чтение:
/// запись, проведение, удаление, файлы, внешние системы и всё непонятное ждут решения человека.
fn risks(s: &Scope, code: &str, seen: &mut HashSet<String>, out: &mut Vec<String>) {
    let c = Scope::new(code, s.help, s.root, s.title).within(s.outer.clone());
    let fields: HashSet<String> = around(&c).into_iter().map(|x| x.0.to_lowercase()).collect();
    let listed = |list: &str, w: &str| list.contains(&format!(" {w} "));
    for i in 0..c.toks.len() {
        if c.toks[i].k != K::Word {
            continue;
        }
        let low = c.toks[i].low.as_str();
        if c.word(i, &["новый", "new"]) {
            // Новый("Имя") и Новый(Переменная)
            let name = if c.sign(i + 1, "(") { c.string(i + 2).unwrap_or_default() } else { c.raw(i + 1).to_owned() };
            if !listed(MAKES, &name.to_lowercase()) {
                add(out, format!("Новый {name}").trim());
            }
            continue;
        }
        if !c.sign(i + 1, "(") || i > 0 && c.word(i - 1, &["новый", "new", "процедура", "функция", "procedure", "function"]) {
            continue;
        }
        if i == 0 || !c.sign(i - 1, ".") {
            let word = matches!(low, "если" | "иначеесли" | "пока" | "и" | "или" | "не" | "из" | "по" | "возврат" | "вызватьисключение" | "if" | "elsif" | "while" | "and" | "or" | "not" | "in" | "to" | "return" | "raise");
            let plain = listed(PLAIN, low) || low.starts_with("стр") && low != "строкасоединения" || s.help.global(low).is_some() && !HARM.iter().any(|h| low.contains(h));
            if !word && !plain && c.method_named(low).is_none() {
                add(out, c.raw(i));
            }
            continue;
        }
        if i >= 2 && c.word(i - 2, &["этотобъект", "thisobject"]) && c.method_named(low).is_some() {
            continue;
        }
        let start = c.chain_start(i - 1);
        if start + 2 == i && let Some(m) = s.common_module(&c.toks[start].low) {
            common_risks(s, &m, c.raw(i), seen, out);
            continue;
        }
        // Имя, которого в коде нет: общий модуль, если выгрузки нет или она ещё читается.
        if start + 2 == i && c.toks[start].k == K::Word {
            let head = &c.toks[start].low;
            let made = (0..start).any(|k| c.toks[k].low == *head && (c.sign(k + 1, "=") || k > 0 && c.word(k - 1, &["каждого", "each"])));
            let given = c.method_of(start).is_some_and(|m| m.params.iter().any(|p| p.0.to_lowercase() == *head));
            let own = s.toks.iter().enumerate().any(|(k, t)| t.low == *head && s.sign(k + 1, "=")) || fields.contains(head);
            if !made && !given && !own && c.chain(start, start + 1, 0).0.names.is_empty() {
                add(out, &format!("{}.{}", c.raw(start), c.raw(i)));
                continue;
            }
        }
        // Справочники.Товары.Найти(): в модуле менеджера может быть свой метод с таким именем.
        if start + 4 == i && let Some((_, kind)) = meta::MANAGERS.iter().find(|m| m.0.to_lowercase() == c.toks[start].low) {
            let file = s.module_of(&format!("{kind}Менеджер.{}", c.raw(i - 2))).map(|x| x.1);
            if file.and_then(|f| meta::exported(&f)).is_some_and(|l| l.iter().any(|e| e.name.to_lowercase() == low)) {
                add(out, &format!("{}.{}", c.raw(i - 2), c.raw(i)));
                continue;
            }
        }
        let ty = c.chain(start, i - 1, 0).0;
        // JSON в строку или в память. Запись в файл и чужой поток ждут решения человека.
        if matches!(&ty.names[..], [n] if matches!(n.as_str(), "ЗаписьJSON" | "ЧтениеJSON" | "ПотокВПамяти")) {
            let stream = matches!(low, "открытьпоток" | "openstream") && c.args(i + 1).first().is_some_and(|a| c.eval(a.0, a.1, 0).is("ПотокВПамяти"));
            let inside = (low.starts_with("записать") || low.starts_with("write")) && !low.contains("файл") && !low.contains("file");
            if stream || inside || matches!(low, "закрыть" | "close" | "закрытьиполучитьдвоичныеданные" | "closeandgetbinarydata" | "установитьстроку" | "setstring" | "прочитать" | "read" | "перейти" | "seek" | "размер" | "size") {
                continue;
            }
            add(out, c.raw(i));
            continue;
        }
        let memory = !ty.names.is_empty() && ty.names.iter().all(|n| MEMORY.contains(&n.as_str()));
        if !memory && !listed(READS, low) {
            add(out, c.raw(i));
        }
    }
}

fn common_risks(s: &Scope, module: &str, name: &str, seen: &mut HashSet<String>, out: &mut Vec<String>) {
    if out.len() >= 6 || !seen.insert(common(module, name)) {
        return;
    }
    let full = format!("{module}.{name}");
    let text = (seen.len() <= 30).then(|| s.module_of(&format!("ОбщийМодуль.{module}"))).flatten().and_then(|x| crate::project::read(&x.1).ok()).map(|t| t.replace('\r', ""));
    // Модуля нет в выгрузке или цепочка вызовов слишком длинная.
    let Some(text) = text else { return add(out, &full) };
    let inner = Scope::new(&text, s.help, s.root, "");
    match inner.method_named(&name.to_lowercase()) {
        Some(m) => risks(s, &trimmed(&inner, &[&inner.methods[m]]), seen, out),
        None => add(out, &full),
    }
}

// ---------- временный модуль ----------
/// Тела методов, до которых доходит функция, начиная с неё самой.
fn reach(s: &Scope, m: &Method) -> Vec<(usize, usize)> {
    let mut todo = vec![m.from];
    let mut done = HashSet::new();
    let mut out = vec![];
    while let Some(from) = todo.pop() {
        if !done.insert(from) {
            continue;
        }
        let Some(m) = s.methods.iter().find(|m| m.from == from) else { continue };
        out.push((m.body, m.to));
        for i in m.body..m.to {
            let own = i > 0 && (!s.sign(i - 1, ".") || i > 1 && s.word(i - 2, &["этотобъект", "thisobject"]));
            if own && s.toks[i].k == K::Word && s.sign(i + 1, "(") && let Some(x) = s.method_named(&s.toks[i].low) {
                todo.push(s.methods[x].from);
            }
        }
    }
    out
}

/// Только нужная функция и те свои методы, до которых она доходит. Номера строк прежние.
/// Остальной модуль могут как раз дописывать, и он не собрался бы.
fn trimmed(s: &Scope, list: &[&Method]) -> String {
    let keep: Vec<(usize, usize)> = list.iter().flat_map(|m| reach(s, m)).collect::<Vec<_>>().iter().filter_map(|r| s.methods.iter().find(|m| m.body == r.0)).map(|m| (m.line, m.end_line)).collect();
    let first = s.methods.first().map_or(usize::MAX, |m| m.line);
    let var = |l: &str| ["перем ", "var "].iter().any(|w| l.trim_start().to_lowercase().starts_with(w));
    let last = keep.iter().map(|k| k.1).max().unwrap_or(0);
    let lines = s.text.lines().take(last + 1).enumerate().map(|(i, l)| if keep.iter().any(|k| k.0 <= i && i <= k.1) || i < first && var(l) { l.trim_end_matches('\r') } else { "" });
    lines.collect::<Vec<_>>().join("\n")
}

/// Аргументы вызова. `before`: функции, которые придётся выполнить, чтобы их получить.
fn passed(s: &Scope, open: usize, before: &mut Vec<Call>, depth: u8) -> Vec<String> {
    s.args(open).iter().map(|a| real(s, a.0, a.1, before, depth).unwrap_or_else(|| given(s, a.0, a.1))).collect()
}

/// Настоящее значение: вызов своей функции или переменная, куда её результат положили. `ТЗ = Получить(); Разобрать(ТЗ)`.
fn real(s: &Scope, a: usize, b: usize, before: &mut Vec<Call>, depth: u8) -> Option<String> {
    if depth > 4 || a >= b || s.toks[a].k != K::Word {
        return None;
    }
    // Дальше допустимо только обращение к содержимому: вызов метода мог бы его изменить.
    let rest = |from: usize| {
        let ok = (from..b).all(|i| s.toks[i].k != K::Sign || matches!(s.toks[i].low.as_str(), "." | "[" | "]")) && (from == b || s.sign(from, ".") || s.sign(from, "["));
        let plain = (from..b).all(|i| s.toks[i].k != K::Word || s.sign(i - 1, "."));
        (ok && plain).then(|| (from..b).map(|i| s.raw(i)).collect::<String>())
    };
    if let Some(c) = called(s, a) {
        let tail = rest(s.close(c.open) + 1)?;
        let client = c.module.is_none() && s.method_named(&s.toks[c.name].low).is_none_or(|m| !s.methods[m].function || matches!(s.methods[m].directive.as_str(), "&наклиенте" | "&atclient"));
        if client {
            return None;
        }
        let name = c.module.as_ref().map_or(String::new(), |m| format!("{m}.")) + s.raw(c.name);
        let args = passed(s, c.open, before, depth + 1).join(", ");
        before.push(c);
        return Some(format!("{name}({args}){tail}"));
    }
    let tail = rest(a + 1)?;
    let from = s.method_of(a).map_or(0, |m| m.body);
    // Последнее присваивание, которое закончилось раньше этого места.
    let set = (from..a).rev().find(|k| s.toks[*k].low == s.toks[a].low && kept(s, k + 2) && s.statement_end(k + 2) <= a)?;
    let end = s.statement_end(set + 2);
    real(s, set + 2, end, before, depth + 1).map(|v| v + &tail)
}

/// Чем заменить аргумент вызова: константа остаётся собой, остальное по типу и имени.
fn given(s: &Scope, a: usize, b: usize) -> String {
    if b == a + 1 {
        let t = &s.toks[a];
        let plain = match t.k {
            K::Text => !s.raw(a).contains('\n'),
            K::Number | K::Date => true,
            _ => matches!(t.low.as_str(), "истина" | "ложь" | "true" | "false"),
        };
        if plain {
            return s.raw(a).to_owned();
        }
    }
    if a >= b {
        return String::new();
    }
    // Реквизит, значение которого прочитали с формы.
    let whole = b == a + 1 || b == a + 3 && s.sign(a + 1, ".");
    if whole && let Some((_, p)) = crate::held::path(s, b - 1) && crate::held::get(s, &p).is_some() {
        return format!("ИИ_П[\"{p}\"]");
    }
    let name = (a..b).rev().find(|i| s.toks[*i].k == K::Word).map_or("", |i| s.raw(i));
    value(&s.eval(a, b, 0), name)
}

fn quoted(keys: &[(String, Ty)]) -> String {
    format!("\"{}\"", keys.iter().map(|k| k.0.as_str()).filter(|k| !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_')).collect::<Vec<_>>().join(","))
}

/// Подходящее значение: пустое, но нужного типа.
fn value(ty: &Ty, name: &str) -> String {
    let guess = match query::value_for(name) {
        "" => "Неопределено",
        v => v,
    };
    let [one] = &ty.names[..] else { return guess.into() };
    let (head, tail) = one.split_once('.').unwrap_or((one, ""));
    match head {
        "Строка" => "\"\"".into(),
        "Число" => "0".into(),
        "Булево" => "Ложь".into(),
        "Дата" => if guess == "Неопределено" { "ТекущаяДатаСеанса()" } else { guess }.into(),
        "СтандартныйПериод" => "Новый СтандартныйПериод(ВариантСтандартногоПериода.ЭтотМесяц)".into(),
        "Массив" | "Соответствие" | "СписокЗначений" => format!("Новый {head}"),
        "ДеревоЗначений" | "ДанныеФормыДерево" => format!("ИИ_Новая(\"ДеревоЗначений\", {})", quoted(&ty.keys)),
        "ТаблицаЗначений" | "ДанныеФормыКоллекция" => format!("ИИ_Новая(\"ТаблицаЗначений\", {})", quoted(&ty.keys)),
        "Структура" | "ДанныеФормыСтруктура" => if ty.keys.is_empty() { "Новый Структура".into() } else { format!("Новый Структура({})", quoted(&ty.keys)) },
        h if h.ends_with("Ссылка") && !tail.is_empty() => format!("ПредопределенноеЗначение(\"{}.{tail}.ПустаяСсылка\")", h.trim_end_matches("Ссылка")),
        _ => guess.into(),
    }
}

/// Реквизиты, к которым модуль обращается без точки, и значения для них.
fn around(s: &Scope) -> Vec<(String, Vec<String>)> {
    // Введённое на форме лучше пустого значения.
    let real = |p: String, v: String| if crate::held::get(s, &p).is_some() { format!("ИИ_П[\"{p}\"]") } else { v };
    let one = |n: &str, v: String| (n.to_owned(), vec![format!("{n} = {v};")]);
    let inside = |main: &str, keys: &[(String, Ty)]| -> Vec<String> { std::iter::once(format!("{main} = Новый Структура;")).chain(keys.iter().filter(|k| !k.0.starts_with('<')).map(|(n, t)| format!("{main}.Вставить(\"{n}\", {});", real(format!("объект.{}", n.to_lowercase()), value(t, n))))).collect() };
    let mut out: Vec<(String, Vec<String>)> = vec![];
    let Some(o) = s.subject() else { return out };
    let mut keys: Vec<(String, Ty)> = o.dims.iter().chain(&o.res).chain(&o.attrs).map(|a| (a.name.clone(), Ty::of(&a.types))).collect();
    keys.extend(o.sections.iter().map(|x| {
        let row = x.attrs.iter().cloned().chain([Attr::new("НомерСтроки", &["Число"])]);
        (x.name.clone(), Ty { keys: row.map(|a| (a.name, Ty::of(&a.types))).collect(), ..Ty::one(TABLES[0]) })
    }));
    if s.part() == Part::Form {
        for (n, t) in s.this().map(|t| t.keys.clone()).unwrap_or_default() {
            if n == "Элементы" {
                continue;
            }
            out.push(if t.is("ДанныеФормыСтруктура") && ["Объект", "Отчет", "Запись"].contains(&n.as_str()) { let l = inside(&n, &t.keys); (n, l) } else { one(&n, real(n.to_lowercase(), value(&t, &n))) });
        }
    } else {
        if !s.title.contains(": ") {
            out.push(("Объект".into(), inside("Объект", &keys)));
        }
        out.extend(keys.iter().map(|(n, t)| one(n, real(format!("объект.{}", n.to_lowercase()), value(t, n)))));
        if !matches!(o.kind.as_str(), "ВнешняяОбработка" | "ВнешнийОтчет" | "Обработка" | "Отчет") {
            let own = Ty::one(format!("{}Ссылка.{}", o.kind, o.name));
            out.extend([("Ссылка", own), ("Дата", Ty::one("Дата")), ("Номер", Ty::one("Строка")), ("Код", Ty::one("Строка")), ("Наименование", Ty::one("Строка"))].iter().map(|(n, t)| one(n, value(t, n))));
        }
    }
    let mut seen = HashSet::new();
    out.retain(|x| seen.insert(x.0.to_lowercase()));
    out
}

/// Значение незаполненного реквизита, если настоящий объект создать не вышло. Ничего не угадываем.
fn blank(ty: &Ty) -> String {
    match &ty.names[..] {
        [n] if n == "Дата" => "'00010101'".into(),
        [n] if n == "ТабличнаяЧасть" || n.contains("ТабличнаяЧасть.") => value(&Ty { names: vec![TABLES[0].into()], ..ty.clone() }, ""),
        [n] if matches!(n.as_str(), "Строка" | "Число" | "Булево") || TABLES.contains(&n.as_str()) || n.contains("Ссылка.") => value(ty, ""),
        _ => "Неопределено".into(),
    }
}

/// Реквизиты объекта, к которым обращается этот код: без них он во временной обработке не соберётся.
/// `line`: строка курсора, по ней видно, какой метод запускают.
pub fn own(s: &Scope, line: usize) -> Option<crate::console::Own> {
    let o = s.subject()?;
    // Слово после точки чужое, а перед скобкой это вызов: Дата(2026, 1, 1).
    let whole = (0..s.toks.len()).any(|i| s.word(i, &["этотобъект", "thisobject"]) && !s.sign(i + 1, "."));
    let words: HashSet<&str> = (0..s.toks.len())
        .filter(|i| s.toks[*i].k == K::Word && !s.sign(i + 1, "(") && (*i == 0 || !s.sign(i - 1, ".") || *i > 1 && s.word(i - 2, &["этотобъект", "thisobject"])))
        .map(|i| s.toks[i].low.as_str())
        .collect();
    let first = s.methods.first().map_or(usize::MAX, |m| m.line);
    let mine: HashSet<String> = s.text.lines().take(first).filter(|l| ["перем ", "var "].iter().any(|w| l.trim_start().to_lowercase().starts_with(w))).flat_map(query::tokens).map(|t| t.low).collect();

    let sections: HashSet<String> = o.sections.iter().map(|x| x.name.to_lowercase()).collect();
    let mut keys: Vec<(String, Ty)> = o.dims.iter().chain(&o.res).chain(&o.attrs).map(|a| (a.name.clone(), Ty::of(&a.types))).collect();
    keys.extend(o.sections.iter().map(|x| (x.name.clone(), Ty { keys: x.attrs.iter().map(|a| (a.name.clone(), Ty::of(&a.types))).collect(), ..Ty::one(TABLES[0]) })));
    let form = s.part() == Part::Form;
    let mut list: Vec<(String, String)> = vec![];
    let fill = |n: &str| {
        let low = n.to_lowercase();
        let put = if sections.contains(&low) { format!("ИИ_О.{n}.Загрузить(ИИ_З);") } else { format!("ИИ_О.{n} = ИИ_З;") };
        format!("ИИ_З = ИИ_Ф[\"объект.{low}\"]; Если ИИ_З <> Неопределено Тогда Попытка {put} Исключение ИИ_З = ИИ_З; КонецПопытки; КонецЕсли;\n")
    };
    if form {
        for (n, t) in s.this().map(|t| t.keys.clone()).unwrap_or_default() {
            if n != "Элементы" && !["Объект", "Отчет", "Запись"].contains(&n.as_str()) {
                let low = n.to_lowercase();
                list.push((n.clone(), format!("{n} = ИИ_Ф[\"{low}\"]; Если {n} = Неопределено Тогда {n} = {}; КонецЕсли;\n", blank(&t))));
            }
        }
    } else {
        let held = |n: &str, t: &Ty| {
            let low = n.to_lowercase();
            // Настоящий реквизит сам приводит значение к своему типу. Без объекта остаётся само значение.
            format!("Попытка {n} = ИИ_О.{n}; Исключение {n} = ИИ_Ф[\"объект.{low}\"]; Если {n} = Неопределено Тогда {n} = {}; КонецЕсли; КонецПопытки;\n", blank(t))
        };
        list.extend(keys.iter().map(|(n, t)| (n.clone(), held(n, t))));
        if !opens(&o.kind) {
            for (n, t) in [("Ссылка", format!("{}Ссылка.{}", o.kind, o.name)), ("Дата", "Дата".into()), ("Номер", "Строка".into()), ("Код", "Строка".into()), ("Наименование", "Строка".into())] {
                list.push((n.into(), held(n, &Ty::one(t))));
            }
        }
    }
    let mut seen = HashSet::new();
    list.retain(|(n, _)| { let low = n.to_lowercase(); !low.starts_with('<') && !mine.contains(&low) && (whole || words.contains(low.as_str())) && seen.insert(low) });
    // Данные формы и код, про который неизвестно, чей он: к реквизитам идут через «Объект».
    let data: Vec<&str> = if form || !s.title.contains(": ") { ["Объект", "Отчет", "Запись"].into_iter().filter(|n| words.contains(n.to_lowercase().as_str()) && !mine.contains(&n.to_lowercase())).collect() } else { vec![] };
    if list.is_empty() && data.is_empty() {
        return None;
    }
    let show = list.iter().map(|x| (x.0.clone(), !form && sections.contains(&x.0.to_lowercase()))).collect();
    let mut set: String = keys.iter().map(|k| fill(&k.0)).collect();
    for n in data.iter().filter(|n| seen.insert(n.to_lowercase())) {
        let parts: String = keys.iter().map(|(k, t)| format!("{n}.Вставить(\"{k}\", ?(ИИ_Ф[\"объект.{0}\"] = Неопределено, {1}, ИИ_Ф[\"объект.{0}\"]));\n", k.to_lowercase(), blank(t))).collect();
        list.push(((*n).into(), format!("{n} = ИИ_О;\nЕсли {n} = Неопределено Тогда\n{n} = Новый Структура;\n{parts}КонецЕсли;\n")));
    }
    set.extend(list.iter().map(|x| x.1.as_str()));

    // Что на самом деле понадобится запуску: метод под курсором либо код после методов.
    let ranges = match s.methods.iter().find(|m| m.line <= line && line <= m.end_line) {
        Some(m) => reach(s, m),
        None => {
            let after = s.methods.iter().map(|m| m.end_line + 1).max().unwrap_or(0);
            let from = s.toks.iter().position(|t| t.line >= after).unwrap_or(s.toks.len());
            let mut all: Vec<(usize, usize)> = (from..s.toks.len()).filter_map(|i| s.method_named(&called(s, i).filter(|c| c.module.is_none()).map(|c| s.toks[c.name].low.clone())?)).flat_map(|m| reach(s, &s.methods[m])).collect();
            if from < s.toks.len() {
                all.insert(0, (from, s.toks.len()));
            } else if let [m] = &s.methods[..] {
                all.extend(reach(s, m));
            }
            all
        }
    };
    let mut needs = vec![];
    for (a, b) in ranges {
        crate::held::needs(s, a, b, &mut needs);
    }
    let lack = needs.iter().filter(|(_, p)| crate::held::get(s, p).is_none()).map(|x| x.0.clone()).collect();
    let (object, extra) = crate::held::names(s);
    let paths: Vec<String> = object.iter().map(|n| format!("объект.{}", n.to_lowercase())).chain(extra.iter().map(|n| n.to_lowercase())).collect();
    let help = HELP.split_inclusive("КонецФункции").next().unwrap_or("");
    // «Ссылка», «Дата» и «Номер» нового документа значениями формы не бывают.
    let after = list.iter().filter_map(|(n, _)| {
        let low = n.to_lowercase();
        let p = if form { low.clone() } else { format!("объект.{low}") };
        paths.contains(&p).then(|| (p, n.clone(), !form && sections.contains(&low)))
    }).collect();
    Some(crate::console::Own {
        after,
        names: list.into_iter().map(|x| x.0).collect(),
        show,
        code: format!("{help}\nПроцедура ИИ_Реквизиты(ИИ_О, ИИ_Ф) Экспорт\n{set}КонецПроцедуры"),
        about: json!({"kind": o.kind, "name": o.name, "values": crate::held::sent(s, &paths)}),
        file: s.outer.as_ref().and_then(|x| x.file()),
        lack,
        opens: opens(&o.kind),
    })
}

fn module(s: &Scope, code: &str, call: &str) -> String {
    let mut lines: Vec<String> = if code.is_empty() { vec![String::new()] } else { code.lines().map(str::to_owned).collect() };
    let mut set = String::new();
    if !code.is_empty() {
        // Свои переменные модуля объявлены в нём самом.
        let mine: HashSet<String> = lines.iter().take_while(|l| patch::methods(l).is_empty()).filter(|l| l.trim_start().to_lowercase().starts_with("перем ")).flat_map(|l| query::tokens(l)).map(|t| t.low).collect();
        let words: HashSet<String> = query::tokens(code).into_iter().map(|t| t.low).collect();
        let whole = words.contains("этотобъект") || words.contains("thisobject");
        let vars: Vec<_> = around(s).into_iter().filter(|v| !mine.contains(&v.0.to_lowercase()) && (whole || words.contains(&v.0.to_lowercase()))).collect();
        if !vars.is_empty() {
            lines[0] = format!("Перем {}; {}", vars.iter().map(|v| format!("{} Экспорт", v.0)).collect::<Vec<_>>().join(", "), lines[0]);
            set = vars.iter().flat_map(|v| &v.1).map(|x| format!("Попытка {x} Исключение КонецПопытки;\n")).collect();
        }
    }
    format!("{}\n{HELP}\nФункция ИИ_Тело(ИИ_П) Экспорт\n{set}ИИ_Рез = {call};\nИИ_Описать(ИИ_Рез, \"\", 0);\nВозврат Новый Структура(\"Результат\", ИИ_Рез);\nКонецФункции\n", lines.join("\n"))
}

const HELP: &str = r#"Функция ИИ_Новая(ИИ_Вид, ИИ_Имена)
	ИИ_Т = Новый(ИИ_Вид);
	Для Каждого ИИ_К Из Новый Структура(ИИ_Имена) Цикл
		ИИ_Т.Колонки.Добавить(ИИ_К.Ключ);
	КонецЦикла;
	Возврат ИИ_Т;
КонецФункции
Функция ИИ_Имя(ИИ_Т)
	ИИ_М = Метаданные.НайтиПоТипу(ИИ_Т);
	Если ИИ_М = Неопределено Тогда
		Возврат Строка(ИИ_Т);
	КонецЕсли;
	ИИ_Х = XMLТип(ИИ_Т);
	Если ИИ_Х <> Неопределено И СтрНайти(ИИ_Х.ИмяТипа, "Ref.") > 0 Тогда
		Возврат "С:" + ИИ_М.ПолноеИмя();
	КонецЕсли;
	Возврат "О:" + ИИ_М.ПолноеИмя();
КонецФункции
Процедура ИИ_Строка(ИИ_Путь, ИИ_Т)
	Сообщить("ИИ_Состав:" + ИИ_Путь + Символы.Таб + ИИ_Т);
КонецПроцедуры
Процедура ИИ_Колонки(ИИ_Все, ИИ_Путь, ИИ_Строки, ИИ_Г)
	Для Каждого ИИ_К Из ИИ_Все Цикл
		ИИ_Типы = ИИ_К.ТипЗначения.Типы();
		ИИ_Есть = Ложь;
		Если ИИ_Типы.Количество() = 0 И ИИ_Строки <> Неопределено Тогда
			ИИ_Н = 0;
			Для Каждого ИИ_С Из ИИ_Строки Цикл
				ИИ_Н = ИИ_Н + 1;
				Если ИИ_С[ИИ_К.Имя] <> Неопределено Тогда
					ИИ_Описать(ИИ_С[ИИ_К.Имя], ИИ_Путь + "/" + ИИ_К.Имя, ИИ_Г + 1);
					ИИ_Есть = Истина;
					Прервать;
				КонецЕсли;
				Если ИИ_Н = 50 Тогда
					Прервать;
				КонецЕсли;
			КонецЦикла;
		КонецЕсли;
		Если Не ИИ_Есть Тогда
			ИИ_Имена = "";
			Если ИИ_Типы.Количество() <= 8 Тогда
				Для Каждого ИИ_Т Из ИИ_Типы Цикл
					ИИ_Имена = ИИ_Имена + ИИ_Имя(ИИ_Т) + ",";
				КонецЦикла;
			КонецЕсли;
			ИИ_Строка(ИИ_Путь + "/" + ИИ_К.Имя, ИИ_Имена);
		КонецЕсли;
	КонецЦикла;
КонецПроцедуры
Процедура ИИ_Описать(ИИ_З, ИИ_Путь, ИИ_Г)
	ИИ_Т = ТипЗнч(ИИ_З);
	ИИ_Строка(ИИ_Путь, ИИ_Имя(ИИ_Т));
	Если ИИ_Г > 3 Тогда
		Возврат;
	КонецЕсли;
	Попытка
		Если ИИ_Т = Тип("ТаблицаЗначений") Тогда
			ИИ_Колонки(ИИ_З.Колонки, ИИ_Путь, ИИ_З, ИИ_Г);
		ИначеЕсли ИИ_Т = Тип("ДеревоЗначений") Тогда
			ИИ_Колонки(ИИ_З.Колонки, ИИ_Путь, ИИ_З.Строки, ИИ_Г);
		ИначеЕсли ИИ_Т = Тип("СтрокаТаблицыЗначений") Или ИИ_Т = Тип("СтрокаДереваЗначений") Тогда
			ИИ_Ряд = Новый Массив;
			ИИ_Ряд.Добавить(ИИ_З);
			ИИ_Колонки(ИИ_З.Владелец().Колонки, ИИ_Путь, ИИ_Ряд, ИИ_Г);
		ИначеЕсли ИИ_Т = Тип("РезультатЗапроса") Тогда
			ИИ_Колонки(ИИ_З.Колонки, ИИ_Путь + "/[]", Неопределено, ИИ_Г);
		ИначеЕсли ИИ_Т = Тип("ВыборкаИзРезультатаЗапроса") Тогда
			ИИ_Колонки(ИИ_З.Владелец().Колонки, ИИ_Путь, Неопределено, ИИ_Г);
		ИначеЕсли ИИ_Т = Тип("Структура") Или ИИ_Т = Тип("ФиксированнаяСтруктура") Тогда
			Для Каждого ИИ_П Из ИИ_З Цикл
				ИИ_Описать(ИИ_П.Значение, ИИ_Путь + "/" + ИИ_П.Ключ, ИИ_Г + 1);
			КонецЦикла;
		ИначеЕсли ИИ_Т = Тип("Соответствие") Тогда
			Для Каждого ИИ_П Из ИИ_З Цикл
				ИИ_Строка(ИИ_Путь + "/[]", "КлючИЗначение");
				ИИ_Описать(ИИ_П.Ключ, ИИ_Путь + "/[]/Ключ", ИИ_Г + 1);
				ИИ_Описать(ИИ_П.Значение, ИИ_Путь + "/[]/Значение", ИИ_Г + 1);
				Прервать;
			КонецЦикла;
			ИИ_Н = 0;
			Для Каждого ИИ_П Из ИИ_З Цикл
				Если ИИ_Н >= ?(ИИ_Г < 2, 60, 5) Тогда
					Прервать;
				КонецЕсли;
				Если ТипЗнч(ИИ_П.Ключ) = Тип("Строка") И СтрДлина(ИИ_П.Ключ) < 100 И Не ПустаяСтрока(ИИ_П.Ключ) И ИИ_П.Ключ <> "[]" И Найти(ИИ_П.Ключ, "/") + Найти(ИИ_П.Ключ, Символы.Таб) + Найти(ИИ_П.Ключ, Символы.ПС) = 0 Тогда
					ИИ_Н = ИИ_Н + 1;
					ИИ_Описать(ИИ_П.Значение, ИИ_Путь + "/" + ИИ_П.Ключ, ИИ_Г + 1);
				КонецЕсли;
			КонецЦикла;
		ИначеЕсли ИИ_Т = Тип("Массив") Или ИИ_Т = Тип("ФиксированныйМассив") Тогда
			Для Каждого ИИ_П Из ИИ_З Цикл
				ИИ_Описать(ИИ_П, ИИ_Путь + "/[]", ИИ_Г + 1);
				Прервать;
			КонецЦикла;
		КонецЕсли;
	Исключение
		// Состав этой части остаётся неизвестным.
		ИИ_Г = ИИ_Г;
	КонецПопытки;
КонецПроцедуры"#;

// ---------- ответ базы ----------
/// «Таблица значений» это ТаблицаЗначений, «С:Справочник.Товары» это СправочникСсылка.Товары.
fn type_name(t: &str) -> Option<String> {
    let t = t.trim();
    if t.is_empty() || matches!(t, "Null" | "Неопределено") {
        return None;
    }
    if let Some((mark, full)) = t.split_once(':').filter(|x| matches!(x.0, "С" | "О")) {
        let (kind, name) = full.split_once('.')?;
        return Some(format!("{kind}{}.{name}", if mark == "С" { "Ссылка" } else { "Объект" }));
    }
    Some(t.split([' ', ':']).filter(|w| !w.is_empty()).map(|w| w[..w.chars().next().unwrap().len_utf8()].to_uppercase() + &w[w.chars().next().unwrap().len_utf8()..]).collect())
}

fn read(said: &str) -> Ty {
    let mut root = Ty::default();
    for l in said.lines().filter_map(|l| l.strip_prefix(MARK)) {
        let Some((path, types)) = l.split_once('\t') else { continue };
        let mut at = &mut root;
        for p in path.split('/').filter(|p| !p.is_empty()) {
            at = if p == "[]" {
                at.items.get_or_insert_with(Default::default)
            } else {
                let i = at.keys.iter().position(|k| k.0 == p).unwrap_or_else(|| {
                    at.keys.push((p.to_owned(), Ty::default()));
                    at.keys.len() - 1
                });
                &mut at.keys[i].1
            };
        }
        at.names = types.split(',').filter_map(type_name).collect();
    }
    root
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const CODE: &str = "Перем Кэш;\nФункция ПолучитьДанные(Начало, Конец)\n\tОтвет = Новый Структура(\"Успех, Данные\");\n\tЕсли Начало > Конец Тогда\n\t\tВозврат Ответ;\n\tКонецЕсли;\n\tВозврат Собрать(\"Код,Товар,Цена\");\nКонецФункции\nФункция Собрать(Имена)\n\tТ = Новый ТаблицаЗначений;\n\tДля Каждого Имя Из СтрРазделить(Имена, \",\") Цикл\n\t\tТ.Колонки.Добавить(Имя);\n\tКонецЦикла;\n\tС = Т.Добавить();\n\tС.Цена = 10;\n\tС.Код = Комментарий + \"1\";\n\tВозврат Т;\nКонецФункции\nФункция Ясная()\n\tТ = Новый ТаблицаЗначений;\n\tТ.Колонки.Добавить(\"Код\");\n\tВозврат Т;\nКонецФункции\nПроцедура Выполнить1() Экспорт\n\tТЗ = ПолучитьДанные(ДатаНачала, ДатаОкончания);\n\tДля Каждого Строка Из ТЗ Цикл\n\t\tНС = Счета.Добавить();\n\t\tНС.Код = Строка.\n\tКонецЦикла;\n\tДля Каждого Х Из Ясная() Цикл\n\t\tХ.Код = 1;\n\tКонецЦикла;\nКонецПроцедуры\n";

    /// Данные можно посмотреть и у функции, чей состав ясен. Имя в скобках подсказывается по виденным ключам.
    #[test]
    fn looks_inside() {
        let help = crate::help::none();
        let code = "Функция Ключи()\n\tО = Новый Соответствие;\n\tДля Каждого Х Из Кэш Цикл\n\t\tО.Вставить(Х.Имя, Х);\n\tКонецЦикла;\n\tВозврат О;\nКонецФункции\nФункция Ясная()\n\tТ = Новый ТаблицаЗначений;\n\tТ.Колонки.Добавить(\"Код\");\n\tВозврат Т;\nКонецФункции\nПроцедура П()\n\tО = Ключи();\n\tА = О[\"\"];\n\tБ = О.;\n\tТ = Ясная();\n\tДля Каждого С Из Т Цикл\n\t\tВ = С[\"\"];\n\tКонецЦикла;\nКонецПроцедуры\n";
        let s = || Scope::new(code, help, None, "проба ключей");
        let v = all(&s());
        assert_eq!(v.iter().map(|w| (w.name.as_str(), w.known)).collect::<Vec<_>>(), [("Ключи", false), ("Ясная", true)]);
        assert_eq!(v[1].calls, [16]);
        let told = v[0].learn("ИИ_Состав:\tСоответствие\nИИ_Состав:/[]\tКлючИЗначение\nИИ_Состав:/[]/Ключ\tСтрока\nИИ_Состав:/[]/Значение\tЧисло\nИИ_Состав:/Клиент 7\tЧисло\n");
        assert!(!told.contains("Клиент 7"), "{told}");
        assert!(wants(&s()).is_empty() && all(&s())[0].known);
        let near = |at: usize| s().complete(at)["items"].as_array().unwrap().iter().filter(|i| i["near"] == true).map(|i| i["label"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(near(code.find("О[\"").unwrap() + "О[\"".len()), ["Клиент 7"]);
        assert_eq!(near(code.find("С[\"").unwrap() + "С[\"".len()), ["Код"]);
        assert!(!near(code.find("О.;").unwrap() + "О.".len()).contains(&"Клиент 7".to_owned()));
    }

    #[test]
    fn asks_only_unclear() {
        let help = crate::help::none();
        let s = Scope::new(CODE, help, None, "проба неясного");
        let w = wants(&s);
        assert_eq!(w.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["ПолучитьДанные"]);
        assert!(w[0].risk.is_empty(), "{:?}", w[0].risk);
        let m = &w[0].module;
        // Недописанная процедура в запуск не попадает, а строки остаются на местах.
        assert!(!m.contains("Строка.\n\tКонецЦикла") && !m.contains("Ясная") && m.contains("Перем Кэш;"), "{m}");
        assert!(m.lines().nth(8).unwrap().starts_with("Функция Собрать") && m.contains("ИИ_Рез = ПолучитьДанные(НачалоМесяца(ТекущаяДатаСеанса()), "), "{m}");
        let told = w[0].learn("ИИ_Состав:\tТаблица значений\nчужое\nИИ_Состав:/Код\tСтрока,\nИИ_Состав:/Товар\tNull,С:Справочник.Товары,\nИИ_Состав:/Цена\tЧисло\n");
        assert_eq!(told, "ТаблицаЗначений (Код: Строка, Товар: СправочникСсылка.Товары, Цена: Число)");
        let s = Scope::new(CODE, help, None, "проба неясного");
        assert!(wants(&s).is_empty());
        let at = CODE.find("Строка.\n").unwrap() + "Строка.".len();
        let v = s.complete(at);
        let got: Vec<&str> = v["items"].as_array().unwrap().iter().filter(|i| i["near"] == true).map(|i| i["label"].as_str().unwrap()).collect();
        assert_eq!(got, ["Код", "Товар", "Цена"]);
        // Текст функции изменился: прежний состав ещё помним, но спросим снова.
        let new = CODE.replace("Цена\");", "Цена,Скидка\");");
        let s = Scope::new(&new, help, None, "проба неясного");
        assert_eq!(wants(&s).len(), 1);
        assert_eq!(s.complete(new.find("Строка.\n").unwrap() + "Строка.".len())["items"].as_array().unwrap().iter().filter(|i| i["near"] == true).count(), 3);
        assert!(super::told("А = ПолучитьДанные(1, 2)").contains("Товар: СправочникСсылка.Товары"));
    }

    /// Часть колонок названа в коде, остальные вычисляются: состав неполный.
    #[test]
    fn partly_known_is_unclear() {
        let text = |c: &str| format!("Функция Х()\n\tТ = Новый ТаблицаЗначений;\n\tТ.Колонки.Добавить(\"Код\");\n\t{c}\n\tВозврат Т;\nКонецФункции\nПроцедура П()\n\tА = Х().Количество();\nКонецПроцедуры");
        for (c, n) in [("", 0), ("Т.Колонки.Добавить(\"А\", Новый ОписаниеТипов(\"Число\"));", 0), ("Т.Колонки.Добавить(\"А\" + 1);", 1), ("Т.Колонки.Добавить(Имя);", 1)] {
            assert_eq!(wants(&Scope::new(&text(c), crate::help::none(), None, "проба частей")).len(), n, "{c}");
        }
    }

    #[test]
    fn takes_call_with_known_arguments() {
        let text = "Функция Х(А)\n\tВозврат А;\nКонецФункции\nФункция У(П)\n\tВозврат Х(П).Поле;\nКонецФункции\nПроцедура Ж()\n\tТ = Х(\"Код,Имя\").Поле;\nКонецПроцедуры";
        let w = wants(&Scope::new(text, crate::help::none(), None, "проба вызовов"));
        assert!(w[0].module.contains("ИИ_Рез = Х(\"Код,Имя\");"), "{}", w[0].module);
        // Имена параметров в заголовке похожи на известные значения, но это не вызов.
        let text = "Функция Х(Начало)\n\tВозврат Начало;\nКонецФункции\nПроцедура Ж()\n\tТ = Х(7).Поле;\nКонецПроцедуры";
        let w = wants(&Scope::new(text, crate::help::none(), None, "проба вызовов"));
        assert!(w[0].module.contains("ИИ_Рез = Х(7);"), "{}", w[0].module);
    }

    /// Результат одной функции передают в другую: выполняются обе, и риск первой не теряется.
    #[test]
    fn passes_result_on() {
        let text = "Функция Дать(А)\n\tВозврат Собрать(А);\nКонецФункции\nФункция Собрать(А)\n\tВозврат А;\nКонецФункции\nФункция Разобрать(М, Н)\n\tВозврат М;\nКонецФункции\nФункция Лишняя()\nКонецФункции\nПроцедура Ж()\n\tТЗ = Дать(7);\n\tТЗ = Разобрать(ТЗ.Счета[\"а\"], Дать(8));\n\tБ = ТЗ.Поле;\nКонецПроцедуры";
        let get = |t: &str| wants(&Scope::new(t, crate::help::none(), None, "проба цепочки")).into_iter().find(|w| w.name == "Разобрать").unwrap();
        let w = get(text);
        assert!(w.module.contains("ИИ_Рез = Разобрать(Дать(7).Счета[\"а\"], Дать(8));") && w.module.contains("Функция Собрать") && !w.module.contains("Лишняя"), "{}", w.module);
        assert!(w.risk.is_empty(), "{:?}", w.risk);
        assert_eq!(get(&text.replace("Возврат Собрать(А)", "А.Записать();\n\tВозврат Собрать(А)")).risk, ["Записать"]);
        // Метод у переменной мог бы её изменить: такое не подставляем.
        assert!(!get(&text.replace("ТЗ.Счета[\"а\"]", "ТЗ.Удалить(0)")).module.contains("Дать(7)"));
    }

    /// Кнопка нужна у вызова, даже если к результату ещё не обращались.
    #[test]
    fn shows_calls() {
        let text = "Функция Х(А)\n\tВозврат А;\nКонецФункции\nПроцедура Ж()\n\tТЗ = Х(1);\n\tЕсли ТЗ = Х(2) Тогда\n\tКонецЕсли;\nКонецПроцедуры";
        let look = |t: &str| wants(&Scope::new(t, crate::help::none(), None, "проба мест")).iter().map(|w| (w.line, w.calls.clone(), w.used)).collect::<Vec<_>>();
        assert_eq!(look(text), [(0, vec![4], false)]);
        assert_eq!(look(&text.replace("КонецЕсли;", "КонецЕсли;\n\tДля Каждого С Из ТЗ Цикл\n\tКонецЦикла;")), [(0, vec![4], true)]);
    }

    #[test]
    fn sees_danger() {
        let help = crate::help::none();
        let text = "Функция Х()\n\tС = Новый COMОбъект(\"ADODB.Connection\");\n\tДок.Записать();\n\tВозврат С.Execute(\"\");\nКонецФункции\nПроцедура П()\n\tА = Х().Fields;\nКонецПроцедуры";
        let w = wants(&Scope::new(text, help, None, "проба опасного"));
        assert_eq!(w[0].risk, ["Новый COMОбъект", "Док.Записать", "Execute"]);
        // К содержимому не обращаются: кнопка есть, но сама функция не запускается. Без переменной нет и кнопки.
        assert!(!wants(&Scope::new(&text.replace("Х().Fields", "Х()"), help, None, "проба опасного"))[0].used);
        assert!(wants(&Scope::new(&text.replace("А = Х().Fields", "Х()"), help, None, "проба опасного")).is_empty());
    }

    /// Введённое на форме доходит до функции, до вложенных вызовов и до аргументов.
    #[test]
    fn takes_values_from_form() {
        let _one = crate::meta::tests::alone();
        let root = meta::tests::sample("fill");
        let at = std::env::temp_dir().join(format!("ai1c-fill-{}", std::process::id()));
        let id = crate::around::tests::sample(&at, &root);
        let outer = crate::around::get(&at, &id, Some(&root));
        let a = outer.as_ref().unwrap().object.attrs[0].name.clone();
        let low = format!("объект.{}", a.to_lowercase());
        let code = format!("Функция Х(П)\n\tВозврат Глубже(П);\nКонецФункции\nФункция Глубже(П)\n\tБ = {a};\n\tВозврат П;\nКонецФункции\nПроцедура Ж()\n\tТ = Х({a}).Поле;\nКонецПроцедуры");
        let look = || wants(&Scope::new(&code, crate::help::none(), Some(&root), "Внешняя обработка: Модуль объекта").within(outer.clone())).remove(0);
        let w = look();
        assert_eq!((w.lack.clone(), w.have.len(), w.values.len(), w.opens), (vec![a.clone()], 0, 0, true));
        let s = Scope::new(&code, crate::help::none(), Some(&root), "Внешняя обработка: Модуль объекта").within(outer.clone());
        crate::held::learn(&s, vec![crate::held::tests::field(&low, "пять")], true);
        let n = look();
        assert_eq!((n.lack.len(), n.have.clone(), n.values.len()), (0, vec![format!("{a} = пять")], 1));
        assert!(n.module.contains(&format!("ИИ_Рез = Х(ИИ_П[\"{low}\"]);")) && n.module.contains(&format!("{a} = ИИ_П[\"{low}\"];")), "{}", n.module);
        // Само значение в текст временной обработки не попадает, но другое значение это новый запуск.
        assert!(!n.module.contains("пять") && w.key != n.key);
        crate::held::learn(&s, vec![crate::held::tests::field(&low, "шесть")], true);
        assert!(look().key != n.key && look().module == n.module);
        std::fs::remove_dir_all(at).ok();
    }

    /// Удаление, проведение и всё незнакомое сами не запускаются, чтение запускается.
    #[test]
    fn dangerous_waits_for_person() {
        let _alone = meta::tests::alone();
        let root = meta::tests::sample("danger");
        std::fs::create_dir_all(root.join("Documents/Заказ/Ext")).unwrap();
        std::fs::write(root.join("Documents/Заказ/Ext/ManagerModule.bsl"), "Функция Найти(А) Экспорт\nКонецФункции\n").unwrap();
        std::fs::write(root.join("CommonModules/Курсы/Ext/Module.bsl"), "Функция Читать() Экспорт\n\tЗ = Новый Запрос(\"ВЫБРАТЬ 1\");\n\tВозврат З.Выполнить().Выгрузить();\nКонецФункции\nФункция Провести(Д) Экспорт\n\tВозврат Глубже(Д);\nКонецФункции\nФункция Глубже(Д)\n\tД.Записать(РежимЗаписиДокумента.Проведение);\nКонецФункции\n").unwrap();
        crate::project::forget();
        crate::project::index(&root);
        let risk = |body: &str| {
            let text = format!("Функция Х(Д)\n\t{body}\n\tВозврат Д.Что;\nКонецФункции\nФункция Свой(О)\n\tО.Удалить();\nКонецФункции\nПроцедура П()\n\tА = Х(1);\n\tБ = А.Поле;\nКонецПроцедуры");
            let w = wants(&Scope::new(&text, crate::help::none(), Some(&root), "проба запрета"));
            assert_eq!((w.len(), w[0].line), (1, 0), "{body}");
            w[0].risk.join("; ")
        };
        for (body, why) in [
            ("Д.ПолучитьОбъект().Удалить();", "Удалить"),
            ("О = Д.ПолучитьОбъект(); О.Записать(РежимЗаписиДокумента.Проведение);", "Записать"),
            ("О.УстановитьПометкуУдаления(Истина);", "О.УстановитьПометкуУдаления"),
            ("Свой(Д);", "Удалить"),
            ("ЭтотОбъект.Свой(Д);", "Удалить"),
            ("Курсы.Провести(Д);", "Записать"),
            ("Курсы.Неизвестный(Д);", "Курсы.Неизвестный"),
            ("М = ОбщегоНазначения.ОбщийМодуль(\"Курсы\"); М.Сделать();", "ОбщегоНазначения.ОбщийМодуль; Сделать"),
            ("Документы.Заказ.Найти(1);", "Заказ.Найти"),
            ("Константы.Курс.Установить(1);", "Установить"),
            ("УдалитьОбъекты(Д);", "УдалитьОбъекты"),
            ("Выполнить(\"Д.Удалить()\");", "Выполнить"),
            ("А = Новый HTTPСоединение(\"х\");", "Новый HTTPСоединение"),
            ("А = Новый(Имя);", "Новый"),
            ("Д.Выполнить();", "Выполнить"),
            ("УдалитьФайлы(\"х\");", "УдалитьФайлы"),
            ("ЗафиксироватьТранзакцию();", "ЗафиксироватьТранзакцию"),
            // JSON в строку и в память безопасен, в файл и в чужой поток нет.
            ("З = Новый ЗаписьJSON; З.УстановитьСтроку(Новый ПараметрыЗаписиJSON()); ЗаписатьJSON(З, Д); Б = З.Закрыть();", ""),
            ("Ж = Новый ПотокВПамяти; З = Новый ЗаписьJSON; З.ОткрытьПоток(Ж); З.Закрыть();", ""),
            ("З = Новый ЗаписьJSON; З.ОткрытьФайл(\"х\"); З.Закрыть();", "ОткрытьФайл"),
            ("З = Новый ЗаписьJSON; З.ОткрытьПоток(Д.Поток); З.Закрыть();", "ОткрытьПоток"),
        ] {
            assert_eq!(risk(body), why, "{body}");
        }
        for body in ["", "Курсы.Читать();", "Т = Новый ТаблицаЗначений; Т.Колонки.Добавить(\"А\"); Т.Удалить(0);", "Если (Д = 1) И (Д = 2) Тогда\n\tСообщить(\"Удалить()\"); // О.Записать();\n\tКонецЕсли;", "А = Справочники.Номенклатура.НайтиПоКоду(\"1\");", "З = Новый Запрос(\"ВЫБРАТЬ 1\"); В = З.Выполнить().Выбрать(); Пока В.Следующий() Цикл КонецЦикла;"] {
            assert_eq!(risk(body), "", "{body}");
        }
    }

    #[test]
    fn reads_nested() {
        let t = read("ИИ_Состав:\tСтруктура\nИИ_Состав:/Строки\tМассив\nИИ_Состав:/Строки/[]\tСтруктура\nИИ_Состав:/Строки/[]/Сумма\tЧисло\nИИ_Состав:/Итог\tРезультат запроса\nИИ_Состав:/Итог/[]/Поле\tСтрока,");
        assert_eq!(t.keys[0].1, Ty::list("Массив", Ty { keys: vec![("Сумма".into(), Ty::one("Число"))], ..Ty::one("Структура") }));
        assert_eq!((t.keys[1].1.names[0].as_str(), t.keys[1].1.items.as_ref().unwrap().keys[0].0.as_str()), ("РезультатЗапроса", "Поле"));
    }

    /// Состав из настоящей базы: реквизиты обработки в аргументах, вложенные значения, ошибка в функции.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "нужны 1С и файловая база в AI1C_BASE"]
    async fn real_shape() {
        let exe = crate::onec::platform(None).unwrap();
        crate::help::load(&exe, &std::env::temp_dir()).unwrap();
        let help = crate::help::ready().unwrap();
        let root = meta::tests::sample("shape");
        let at = std::env::temp_dir().join(format!("ai1c-shape-{}", std::process::id()));
        let id = crate::around::tests::sample(&at, &root);
        let outer = crate::around::get(&at, &id, Some(&root));
        let o = outer.clone().unwrap().object.clone();
        println!("реквизиты: {:?}, таблицы: {:?}", o.attrs.iter().map(|a| (&a.name, &a.types)).collect::<Vec<_>>(), o.sections.iter().map(|s| &s.name).collect::<Vec<_>>());
        let (attr, part) = (&o.attrs[0].name, &o.sections[0].name);
        let code = format!("Функция Данные(П, ДатаС)\n\t{part}.Добавить();\n\tП2 = Объект.{attr};\n\tЗапрос = Новый Запрос;\n\tЗапрос.Текст = \"ВЫБРАТЬ 1 КАК Код, \"\"а\"\" КАК Имя, ДАТАВРЕМЯ(2020,1,1) \" + \"КАК Срок\";\n\tВозврат Запрос.Выполнить().Выгрузить();\nКонецФункции\nФункция Вложенное()\n\tМ = Новый Массив;\n\tС = Новый Структура;\n\tС.Вставить(\"Ставка\" + 1, 5);\n\tС.Вставить(\"Таблица\", Данные(1, '20200101'));\n\tМ.Добавить(С);\n\tВозврат ОбщееЧто(М);\nКонецФункции\nФункция ОбщееЧто(М)\n\tВозврат М;\nКонецФункции\nФункция Плохая()\n\tА = 1 / 0;\n\tВозврат ОбщееЧто(А);\nКонецФункции\nПроцедура Главная()\n\tТЗ = Данные({attr}, ДатаНачала);\n\tДля Каждого Стр Из ТЗ Цикл\n\t\tСтр.\n\tКонецЦикла;\n\tДля Каждого Эл Из Вложенное() Цикл\n\t\tЭл.\n\tКонецЦикла;\n\tБ = Плохая().Поле;\nКонецПроцедуры\n");
        let scope = || Scope::new(&code, &help, Some(&root), "модуль").within(outer.clone());
        let c = crate::console::Console::default();
        c.open(&exe, &std::env::var("AI1C_BASE").unwrap(), None).unwrap();
        let t = std::time::Instant::now();
        while c.state()["state"] != "on" {
            assert!(t.elapsed().as_secs() < 60, "{}", c.state());
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        let list = wants(&scope());
        assert_eq!(list.len(), 3);
        for w in &list {
            let t = std::time::Instant::now();
            let (m, n, v) = w.job();
            match c.shape(m, n, v).await {
                Ok(s) => println!("{} {:?}: {} {:?}", w.name, w.risk, w.learn(&s.0), t.elapsed()),
                Err(e) => println!("{} ошибка: {e}\n{}", w.name, w.module.lines().take(25).collect::<Vec<_>>().join("\n")),
            }
        }
        c.close();
        let near = |w: &str| scope().complete(code.find(w).unwrap() + w.len())["items"].as_array().unwrap().iter().filter(|i| i["near"] == true).map(|i| i["label"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!((near("\tСтр."), near("\tЭл.")), (vec!["Код".to_owned(), "Имя".into(), "Срок".into()], vec!["Ставка1".to_owned(), "Таблица".into()]));
        assert_eq!(wants(&scope()).len(), 1);
    }

    #[test]
    fn gives_own_attributes() {
        let _one = meta::tests::alone();
        let root = meta::tests::sample("own");
        let at = std::env::temp_dir().join(format!("ai1c-own-{}", std::process::id()));
        let id = crate::around::tests::sample(&at, &root);
        let outer = crate::around::get(&at, &id, Some(&root));
        let (attr, part) = { let o = &outer.as_ref().unwrap().object; (o.attrs[0].name.clone(), o.sections[0].name.clone()) };
        let help = crate::help::none();
        let code = format!("Процедура А() Экспорт\n\tН = Новый Соответствие;\n\tН.Вставить(\"Д\", {attr});\nКонецПроцедуры\nПроцедура Б({attr})\n\tВ = {attr};\nКонецПроцедуры\nПроцедура В()\n\tБ(1);\n\t{part}.Выгрузить();\nКонецПроцедуры\n");
        let find = |code: &str, line: usize| own(&Scope::new(code, help, Some(&root), "Внешняя обработка: Модуль объекта").within(outer.clone()), line);
        let o = find(&code, 1).unwrap();
        assert_eq!((o.lack.clone(), o.names.clone()), (vec![attr.clone()], vec![attr.clone(), part.clone()]));
        assert!(o.code.contains(&format!("ИИ_О.{part}.Загрузить(ИИ_З)")) && o.code.contains(&format!("Попытка {attr} = ИИ_О.{attr};")), "{}", o.code);
        // Параметр закрывает реквизит, а нужен только тот, до которого доходит этот метод.
        assert!(find(&code, 5).unwrap().lack.is_empty());
        assert_eq!(find(&code, 8).unwrap().lack, [part.clone()]);
        // Своя переменная модуля, чужое поле и код без реквизитов.
        assert!(find(&format!("Перем {attr};\nВ = {attr} + Выборка.{attr};"), 1).is_none());
        // Несколько выделенных строк метода.
        assert_eq!(find(&format!("В = {attr};\nГ = В;"), 0).unwrap().lack, [attr]);
        std::fs::remove_dir_all(at).ok();
    }

    /// Настоящая форма в базе AI1C_BASE: открыть, прочитать, выполнить цепочку функций с её значениями.
    #[tokio::test]
    #[ignore]
    async fn real_form() {
        use crate::spec::{Field, Section, Spec};
        let exe = crate::onec::platform(None).unwrap();
        crate::help::load(&exe, &std::env::temp_dir()).unwrap();
        let help = crate::help::ready().unwrap();
        let at = std::env::temp_dir().join(format!("ai1c-form-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        let f = |n: &str, k: &str| Field { name: n.into(), title: n.into(), kind: k.into(), required: false };
        let mut spec = Spec { name: "ПробаФормы".into(), title: "Проба формы".into(), attributes: vec![f("ДатаНачала", "Дата"), f("ДатаОкончания", "Дата"), f("Префикс", "Строка")], sections: vec![Section { name: "Счета".into(), title: "Счета".into(), columns: vec![f("Код", "Строка"), f("Сумма", "Число")] }], ..Default::default() };
        spec.normalize();
        let epf = std::env::var("AI1C_EPF").map_or(at.join("проба.epf"), Into::into);
        crate::onec::assemble(&exe, &at.join("build"), &spec.name, &[], &epf, |v| {
            let mut m = crate::onec::files(&spec, &Default::default(), v);
            for (p, t) in m.iter_mut().filter(|x| x.0.ends_with("Ext/Form/Module.bsl")) {
                assert!(p.contains("Form"));
                *t = t.replacen("КонецПроцедуры", "\tОбъект.ДатаНачала = '20260301';\n\tОбъект.Префикс = \"Счёт \"\"1\"\"\";\n\tС = Объект.Счета.Добавить();\n\tС.Код = \"А1\";\n\tС.Сумма = 5;\nКонецПроцедуры", 1);
                // Вместо человека поле меняет сама форма.
                *t += "\n&НаКлиенте\nПроцедура ПриОткрытии(Отказ)\n\tПодключитьОбработчикОжидания(\"Позже\", 4, Истина);\nКонецПроцедуры\n&НаКлиенте\nПроцедура Позже() Экспорт\n\tОбъект.ДатаНачала = '20270501';\n\tОбъект.ДатаОкончания = Конец();\nКонецПроцедуры\n&НаСервере\nФункция Конец()\n\tВозврат '20280101';\nКонецФункции\n";
            }
            for (_, t) in m.iter_mut().filter(|x| x.0.ends_with("Ext/Form.xml")) {
                *t = t.replace("</Events>", "<Event name=\"OnOpen\">ПриОткрытии</Event></Events>");
            }
            m
        })
        .unwrap();
        // С AI1C_OBJECTS обработка останется в списке программы для проверки в окне.
        let objects = std::env::var("AI1C_OBJECTS").map_or(at.join("objects"), Into::into);
        let id = crate::around::add(&objects, &exe, &at.join("build"), &epf).unwrap();
        let outer = crate::around::get(&objects, &id, None);
        let code = "Функция Данные(Начало, Конец)\n\tТ = Новый ТаблицаЗначений;\n\tДля Каждого Имя Из Имена() Цикл\n\t\tТ.Колонки.Добавить(Имя + Формат(Начало, \"ДФ=yyyyMM\"));\n\tКонецЦикла;\n\tДля Каждого С Из Счета Цикл\n\t\tТ.Колонки.Добавить(\"Счет\" + С.Код);\n\tКонецЦикла;\n\tВозврат Т;\nКонецФункции\nФункция Имена()\n\tВозврат СтрРазделить(Собрать(), \",\");\nКонецФункции\nФункция Собрать()\n\tВозврат ?(Префикс = \"\", \"Пусто\", \"Дата,Сумма\");\nКонецФункции\nПроцедура Главная()\n\tТЗ = Данные(ДатаНачала, ДатаОкончания);\n\tДля Каждого Стр Из ТЗ Цикл\n\t\tСтр.\n\tКонецЦикла;\nКонецПроцедуры\n";
        let scope = || Scope::new(code, &help, None, "Внешняя обработка ПробаФормы: Модуль объекта").within(outer.clone());
        let data = || wants(&scope()).into_iter().find(|w| w.name == "Данные").unwrap();
        let c = crate::console::Console::default();
        c.open(&exe, &std::env::var("AI1C_BASE").unwrap(), None).unwrap();
        let t = std::time::Instant::now();
        while c.state()["state"] != "on" {
            assert!(t.elapsed().as_secs() < 60, "{}", c.state());
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        let (about, file) = form(&scope()).unwrap();
        println!("{about} {file:?} нужны: {:?}, опасно: {:?}", data().lack, data().risk);
        assert!(c.form(false, &about, None).await.unwrap().is_none());
        let t = std::time::Instant::now();
        // Прошлый код ещё идёт: форма ждёт его, и ожидание можно отменить.
        let run = crate::console::Run { own: None, text: "К = ТекущаяДата() + 9;\nПока ТекущаяДата() < К Цикл\nКонецЦикла;".into(), at: 0, args: vec![], rollback: true, limit: 1, timed: false, client: None, debug: None, keep: false, watch: false };
        let stop = |ms: u64| { let c = &c; async move { tokio::time::sleep(std::time::Duration::from_millis(ms)).await; c.stop_waiting(); } };
        assert!(tokio::join!(c.code(None, run), stop(1500)).0.is_err());
        assert!(tokio::join!(c.form(true, &about, file.clone()), stop(1500)).0.is_err_and(|e| e.contains("остановлено")));
        let mut steps = vec![];
        let got = {
            let open = c.form(true, &about, file);
            tokio::pin!(open);
            loop {
                tokio::select! {
                    r = &mut open => break r,
                    _ = tokio::time::sleep(std::time::Duration::from_millis(30)) => if steps.last() != Some(&c.step()) { steps.push(c.step()) },
                }
            }
        };
        println!("шаги: {steps:?}");
        assert!(steps[0] == "queue" && steps.len() > 1, "{steps:?}");
        println!("форма: {:?}", t.elapsed());
        let got = got.unwrap_or_else(|e| { c.close(); panic!("{e}") }).unwrap();
        println!("полей: {}", got.len());
        assert!(c.form(false, &about, None).await.unwrap().is_some_and(|l| l.len() == got.len()));
        // Запуск и отладочный модуль видят реквизиты обработки: сначала пустые, потом с формы.
        let text = "Процедура Сохранить() Экспорт\n\tН = Новый Соответствие;\n\tН.Вставить(\"ДатаНачала\", ДатаНачала);\n\tТЗ = Счета.Выгрузить();\n\tПрефикс = Префикс + \"!\" + Формат(Н[\"ДатаНачала\"], \"ДФ=yyyyMMdd\") + \"|\" + ТЗ.Итог(\"Сумма\") + \"|\" + ТипЗнч(Счета) + ЭтотОбъект.ДатаОкончания;\nКонецПроцедуры";
        let go = |text: &'static str, at: usize, timed: bool| {
            let o = own(&Scope::new(text, &help, None, "Внешняя обработка ПробаФормы: Модуль объекта").within(outer.clone()), at);
            c.code(None, crate::console::Run { own: o, text: text.into(), at, args: vec![], rollback: true, limit: 10, timed, client: None, debug: None, keep: false, watch: false })
        };
        let value = |v: &Value, n: &str| v["vars"].as_array().unwrap().iter().find(|x| x["name"] == n).map(|x| x.to_string()).unwrap_or_default();
        let v = go(text, 1, false).await.unwrap();
        println!("пустые: {v}");
        assert!(v["error"].is_null() && value(&v, "Префикс").contains("!|0|Внешняя обработка табличная часть"), "{v}");
        assert!(crate::held::learn(&scope(), got, true));
        for timed in [false, true] {
            let v = go(text, 1, timed).await.unwrap();
            assert!(value(&v, "Счета").contains("columns"), "{v}");
            assert!(v["error"].is_null() && value(&v, "Префикс").contains("!20260301|5|Внешняя обработка табличная часть"), "{v}");
        }
        let v = go("А = ДатаНачала;\nБ = 1 / 0;", 0, false).await.unwrap();
        println!("строки: {v}");
        assert!(v["error"]["line"] == 1 && value(&v, "ДатаНачала").contains("2026"), "{v}");
        let w = data();
        println!("есть: {:?}, нет: {:?}", w.have, w.lack);
        let (m, n, v) = w.job();
        println!("{}", w.learn(&c.shape(m, n, v).await.unwrap().0));
        assert!(!wants(&scope()).iter().any(|w| w.name == "Данные"));
        tokio::time::sleep(std::time::Duration::from_secs(4)).await;
        let new = c.form(false, &about, None).await.unwrap().unwrap();
        assert!(crate::held::learn(&scope(), new, false));
        // Открытая форма после запусков продолжает работать со своим сервером.
        println!("конец: {}", crate::held::get(&scope(), "объект.датаокончания").unwrap().text);
        assert_eq!(crate::held::get(&scope(), "объект.датаокончания").unwrap().text, "01.01.2028");
        // Значение изменилось: функция просится снова и работает уже с ним.
        let (m, n, v) = data().job();
        let said = c.shape(m, n, v).await;
        c.close();
        println!("{}", { let (said, d) = said.unwrap(); println!("данные: {d}"); data().learn(&said) });
        let near = scope().complete(code.find("Стр.").unwrap() + "Стр.".len())["items"].as_array().unwrap().iter().filter(|i| i["near"] == true).map(|i| i["label"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(near, ["Дата202705", "Сумма202705", "СчетА1"]);
        std::fs::remove_dir_all(at).ok();
    }

    /// Живая база: AI1C_BASE. Массив из первой функции доходит до второй, и её колонки узнаются.
    #[tokio::test]
    #[ignore]
    async fn real_chain() {
        let exe = crate::onec::platform(None).unwrap();
        crate::help::load(&exe, &std::env::temp_dir()).unwrap();
        let help = crate::help::ready().unwrap();
        let code = "Функция Дать(А)\n\tМ = Новый Массив;\n\tДля Н = 1 По А Цикл\n\t\tС = Новый Соответствие;\n\t\tС.Вставить(\"code\", Н);\n\t\tС.Вставить(\"sum\", Н * 10);\n\t\tМ.Добавить(С);\n\tКонецЦикла;\n\tВозврат М;\nКонецФункции\nФункция Разобрать(Массив)\n\tТ = Новый ТаблицаЗначений;\n\tДля Каждого Стр Из Массив Цикл\n\t\tЕсли Т.Колонки.Количество() = 0 Тогда\n\t\t\tДля Каждого Э Из Стр Цикл\n\t\t\t\tТ.Колонки.Добавить(Э.Ключ);\n\t\t\tКонецЦикла;\n\t\tКонецЕсли;\n\t\tН = Т.Добавить();\n\t\tДля Каждого Э Из Стр Цикл\n\t\t\tН[Э.Ключ] = Э.Значение;\n\t\tКонецЦикла;\n\tКонецЦикла;\n\tВозврат Т;\nКонецФункции\nПроцедура П()\n\tТЗ = Дать(3);\n\tТЗ_= Разобрать(ТЗ);\n\tДля Каждого Х Из ТЗ_ Цикл\n\t\tХ.\n\tКонецЦикла;\nКонецПроцедуры\n";
        let scope = || Scope::new(code, &help, None, "проба цепочки в базе");
        let w = wants(&scope()).into_iter().find(|w| w.name == "Разобрать").unwrap();
        assert!(w.risk.is_empty(), "{:?}", w.risk);
        let c = crate::console::Console::default();
        c.open(&exe, &std::env::var("AI1C_BASE").unwrap(), None).unwrap();
        let t = std::time::Instant::now();
        while c.state()["state"] != "on" {
            assert!(t.elapsed().as_secs() < 60, "{}", c.state());
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        let (m, n, v) = w.job();
        let said = c.shape(m, n, v).await;
        c.close();
        let (said, data) = said.unwrap();
        println!("{} данные: {data}", w.learn(&said));
        let near = scope().complete(code.find("Х.\n").unwrap() + "Х.".len())["items"].as_array().unwrap().iter().filter(|i| i["near"] == true).map(|i| i["label"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(near, ["code", "sum"]);
    }
}
