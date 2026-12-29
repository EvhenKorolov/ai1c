//! Озвучка ошибок и проблем: короткие записанные фразы.
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::core::PCWSTR;

macro_rules! phrases {
    ($($id:ident $file:literal $text:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Phrase { $($id),* }

        impl Phrase {
            #[cfg(test)]
            const ALL: &[(Phrase, &str, &str)] = &[$((Phrase::$id, $file, $text)),*];

            fn sound(self) -> &'static [u8] {
                match self { $(Phrase::$id => include_bytes!(concat!("../assets/voice/", $file, ".wav"))),* }
            }
        }
    };
}

phrases! {
    Other "other" "Что-то пошло не так. Подробности на экране.",
    Code "code" "В коде есть ошибки. Посмотрите замечания.",
    Run "run" "Код остановился с ошибкой.",
    Query "query" "Запрос не выполнен. В нём ошибка.",
    Model "model" "Модель не справилась. Попробуйте ещё раз.",
    Big "big" "Задача слишком большая. Разбейте её на части.",
    Host "host" "Не вижу конфигуратор. Откройте его и повторите.",
    Dump "dump" "Укажите в настройках папку с выгрузкой конфигурации.",
    Base "base" "Нет связи с базой.",
    File "file" "Не получилось открыть или записать файл.",
    Net "net" "Загрузка не удалась. Проверьте интернет.",
    Missing "missing" "Определение не найдено.",
    Insert "insert" "Код в модуль не вставлен.",
}

/// Не проблемы, а подсказки, что сделать дальше. О них молчим.
const HINTS: &[&str] = &["нечего", "сначала ", "модель занята", "поставьте курсор", "выделите в нём", "выберите в модуле", "только для просмотра", "запрос пуст", "ещё не закончился", "отпустите ctrl", "описание: ctrl", "ожидание остановлено"];

/// Порядок важен: сверху более точные признаки.
const RULES: &[(Phrase, &[&str])] = &[
    (Phrase::Dump, &["папку с выгрузкой", "папка выгрузки недоступна"]),
    (Phrase::Big, &["не помещается", "не поместил", "слишком много шагов"]),
    (Phrase::Missing, &["определение для", "нет метода", "нет текста модуля"]),
    (Phrase::Insert, &["исходный фрагмент", "он не изменён", "встречается в модуле несколько раз", "место правки", "потеряло фокус"]),
    (Phrase::Host, &["конфигуратор"]),
    (Phrase::Base, &["база не подключена", "базу закрыли"]),
    (Phrase::Net, &["загрузка прервалась", "скачан с ошибкой", "сайт с моделями", "обновлен", "нет связи", "интернет"]),
    (Phrase::Model, &["модель", "ответ прервался", "движок", "движка", "ответ не заверш"]),
    (Phrase::File, &["файл", "папка", "не сохранен"]),
];

/// Что сказать об этом сообщении. None: это подсказка, а не проблема.
pub fn phrase(text: &str) -> Option<Phrase> {
    let t = text.to_lowercase();
    if HINTS.iter().any(|h| t.contains(h)) {
        return None;
    }
    Some(RULES.iter().find(|r| r.1.iter().any(|k| t.contains(k))).map_or(Phrase::Other, |r| r.0))
}

/// О проблеме на странице. `kind` говорит, чем там занимались.
pub fn about(kind: &str, text: &str) -> Option<Phrase> {
    // Текст ошибки из базы может быть любым, поэтому в нём ищем только потерю связи и остановку.
    let p = phrase(text);
    let kept = |allow: &[Phrase], other| if p.is_none() || p.is_some_and(|p| allow.contains(&p)) { p } else { Some(other) };
    match kind {
        "code" => Some(Phrase::Code),
        "run" => kept(&[Phrase::Base], Phrase::Run),
        "query" => kept(&[Phrase::Base], Phrase::Query),
        "find" => kept(&[Phrase::Dump], Phrase::Missing),
        _ => p,
    }
}

/// Фразы не перебивают друг друга, а одна и та же не звучит подряд.
fn allowed(last: Option<(Phrase, Duration)>, p: Phrase) -> bool {
    last.is_none_or(|(old, ago)| ago >= Duration::from_secs(if old == p { 15 } else { 4 }))
}

pub fn say(p: Phrase) {
    static LAST: Mutex<Option<(Phrase, Instant)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if allowed(last.map(|(p, at)| (p, at.elapsed())), p) {
        *last = Some((p, Instant::now()));
        play(p);
    }
}

/// Сразу, без пауз: кнопка «Прослушать».
pub fn play(p: Phrase) -> bool {
    // Запись лежит в самой программе, поэтому живёт дольше воспроизведения.
    unsafe { PlaySoundW(PCWSTR(p.sound().as_ptr().cast()), None, SND_ASYNC | SND_MEMORY | SND_NODEFAULT).as_bool() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_phrases() {
        for (text, want) in [
            ("Чтобы переходить в другие модули, укажите папку с выгрузкой: Настройки, Конфигурация", Some(Phrase::Dump)),
            ("Определение для «Сохранить» не найдено", Some(Phrase::Missing)),
            ("Приложенный код не помещается в память локальной модели", Some(Phrase::Big)),
            ("Локальная модель не отвечает: timeout", Some(Phrase::Model)),
            ("Конфигуратор не найден. Запустите 1С в режиме конфигуратора", Some(Phrase::Host)),
            ("Не удалось точно выделить код в модуле, он не изменён", Some(Phrase::Insert)),
            ("Загрузка прервалась. Нажмите «Скачать» ещё раз", Some(Phrase::Net)),
            ("Файл не записан: отказано в доступе", Some(Phrase::File)),
            ("Базу закрыли, ответа нет", Some(Phrase::Base)),
            ("Буфер обмена занят", Some(Phrase::Other)),
            ("Сначала примите или отклоните прошлые правки", None),
            ("Здесь нечего ускорять: медленных мест не найдено", None),
            ("Модель занята", None),
        ] {
            assert_eq!(phrase(text), want, "{text}");
        }
    }

    #[test]
    fn page_troubles() {
        assert_eq!(about("run", ""), Some(Phrase::Run));
        assert_eq!(about("run", "{(3,1)}: Файл не обнаружен"), Some(Phrase::Run));
        assert_eq!(about("query", "Базу закрыли, ответа нет"), Some(Phrase::Base));
        assert_eq!(about("run", "Ожидание остановлено. В самой 1С код может ещё выполняться"), None);
        assert_eq!(about("find", "В модуле нет такого метода"), Some(Phrase::Missing));
        assert_eq!(about("find", "Метод встроен в платформу. Описание: Ctrl+F1"), None);
        assert_eq!(about("", "Модель занята"), None);
    }

    #[test]
    fn keeps_pauses() {
        let s = Duration::from_secs;
        assert!(allowed(None, Phrase::Run));
        assert!(!allowed(Some((Phrase::Run, s(10))), Phrase::Run));
        assert!(!allowed(Some((Phrase::Run, s(2))), Phrase::Base));
        assert!(allowed(Some((Phrase::Run, s(5))), Phrase::Base));
    }

    #[test]
    fn sounds_are_wav() {
        for (p, file, _) in Phrase::ALL {
            let b = p.sound();
            assert!(b.starts_with(b"RIFF") && &b[8..12] == b"WAVE", "{file}");
            assert!((40_000..400_000).contains(&b.len()), "{file}: {}", b.len());
        }
    }

    #[test]
    #[ignore = "звучит вслух"]
    fn real_sound() {
        assert!(play(Phrase::Code));
        std::thread::sleep(Duration::from_secs(3));
    }
}
