//! Какая платформа работает с базами: 1С:Предприятие или BAF. Программы и ключи запуска у них одни
//! и те же, список баз общий, отличается папка установки.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Brand {
    /// По базе и открытому конфигуратору.
    #[default]
    Auto,
    Onec,
    Baf,
}

pub const NONE: &str = "Не найдена платформа 1С:Предприятие или BAF. Установите её и попробуйте снова";

/// Выбор из настроек.
static CHOSEN: Mutex<Brand> = Mutex::new(Brand::Auto);

pub fn choose(b: Brand) {
    *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = b;
}

fn chosen() -> Brand {
    *CHOSEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Чья это программа. BAF узнаём по папке установки.
pub fn brand(exe: &Path) -> Brand {
    if exe.components().any(|c| c.as_os_str().eq_ignore_ascii_case("BAF")) { Brand::Baf } else { Brand::Onec }
}

/// Папки, куда ставятся обе платформы: Program Files\1cv8 и Program Files\BAF.
pub fn homes() -> Vec<PathBuf> {
    // Для живых тестов: платформы из других папок. ProgramFiles подменить нельзя, Windows возвращает её на место.
    #[cfg(debug_assertions)]
    if let Some(h) = std::env::var_os("AI1C_HOMES") {
        return std::env::split_paths(&h).collect();
    }
    ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os).flat_map(|d| ["1cv8", "BAF"].map(|n| PathBuf::from(&d).join(n))).collect()
}

/// Версия по пути ...\8.3.19.1529\bin\1cv8.exe
fn version(exe: &Path) -> Option<Vec<u32>> {
    exe.parent()?.parent()?.file_name()?.to_str()?.split('.').map(|n| n.parse().ok()).collect()
}

/// Имя для папок и файлов, которые зависят от платформы: у одинаковых версий 1С и BAF они разные.
pub fn tag(exe: &Path) -> String {
    let v = exe.components().rev().nth(2).map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
    if brand(exe) == Brand::Baf { format!("BAF {v}") } else { v }
}

/// Толстый клиент рядом с любой программой платформы: им открывают конфигуратор.
fn full(p: PathBuf) -> Option<PathBuf> {
    Some(p.with_file_name("1cv8.exe")).filter(|p| p.is_file())
}

fn installed(homes: &[PathBuf]) -> Vec<PathBuf> {
    homes.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).filter_map(|e| full(e.path().join("bin").join("1cv8.exe"))).filter(|p| version(p).is_some()).collect()
}

/// Стоят ли на компьютере обе платформы: тогда есть из чего выбирать.
pub fn both() -> bool {
    let all = installed(&homes());
    all.iter().any(|p| brand(p) == Brand::Baf) && all.iter().any(|p| brand(p) == Brand::Onec)
}

/// `wanted`: версия, указанная у базы в списке. `host`: программа открытого конфигуратора.
fn select(mut all: Vec<PathBuf>, chosen: Brand, wanted: &str, host: Option<PathBuf>) -> Option<PathBuf> {
    let fixed = chosen != Brand::Auto && all.iter().any(|p| brand(p) == chosen);
    if fixed {
        all.retain(|p| brand(p) == chosen);
    }
    let host = host.filter(|h| !fixed || brand(h) == chosen);
    // «8.3» подходит всем и ничего не говорит, а «8.3.19» уже указывает на платформу.
    let want: Vec<u32> = wanted.split('.').map_while(|n| n.trim().parse().ok()).collect();
    let fits = |p: &PathBuf| want.len() >= 3 && version(p).is_some_and(|v| v.starts_with(&want));
    if let Some(h) = host.clone().filter(|h| fits(h)) {
        return Some(h);
    }
    // Без других примет 1С: так было, пока помощник знал только её.
    let best = |list: Vec<&PathBuf>| list.into_iter().max_by_key(|p| (brand(p) == Brand::Onec, version(p))).cloned();
    best(all.iter().filter(|p| fits(p)).collect()).or(host).or_else(|| best(all.iter().collect()))
}

/// Платформа для сборки файлов и справки: сперва та, в которой открыт конфигуратор.
pub fn find(host: Option<PathBuf>) -> Option<PathBuf> {
    host.and_then(full).or_else(|| select(installed(&homes()), chosen(), "", None))
}

/// Платформа, которой открывать базу.
pub fn of_base(wanted: &str, host: Option<PathBuf>) -> Option<PathBuf> {
    select(installed(&homes()), chosen(), wanted, host.and_then(full))
}

/// Окно запуска той же платформы: оно само выбирает версию для базы.
pub fn starter(exe: &Path) -> Option<PathBuf> {
    let near = exe.parent()?.parent()?.parent().map(Path::to_path_buf);
    near.into_iter().chain(homes().into_iter().filter(|h| brand(h) == brand(exe))).map(|h| h.join("common").join("1cestart.exe")).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Две платформы в пробной папке.
    fn disk(name: &str) -> (PathBuf, Vec<PathBuf>) {
        let d = std::env::temp_dir().join(format!("ai1c-platform-{name}-{}", std::process::id()));
        for (home, v) in [("1cv8", "8.3.16.1502"), ("1cv8", "8.3.9.2033"), ("BAF", "8.3.19.1529")] {
            let bin = d.join(home).join(v).join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("1cv8.exe"), "").unwrap();
        }
        for junk in ["BAF\\common", "1cv8\\conf\\bin"] {
            std::fs::create_dir_all(d.join(junk)).unwrap();
        }
        std::fs::write(d.join("BAF\\common\\1cestart.exe"), "").unwrap();
        let all = installed(&[d.join("1cv8"), d.join("BAF")]);
        (d, all)
    }

    #[test]
    fn picks_platform() {
        let (d, all) = disk("pick");
        assert_eq!(all.len(), 3);
        let exe = |s: &str| d.join(s).join("bin").join("1cv8.exe");
        let (onec, old, baf) = (exe("1cv8\\8.3.16.1502"), exe("1cv8\\8.3.9.2033"), exe("BAF\\8.3.19.1529"));
        let pick = |b, want: &str, host: Option<&PathBuf>| select(all.clone(), b, want, host.cloned()).unwrap();
        // Выбор в настройках сильнее остального, версия базы сильнее открытого конфигуратора.
        assert_eq!(pick(Brand::Auto, "", None), onec);
        assert_eq!(pick(Brand::Auto, "8.3", None), onec);
        assert_eq!(pick(Brand::Auto, "", Some(&baf)), baf);
        assert_eq!(pick(Brand::Auto, "8.3.19", None), baf);
        assert_eq!(pick(Brand::Auto, "8.3.19.1529", Some(&onec)), baf);
        assert_eq!(pick(Brand::Auto, "8.3.9", Some(&baf)), old);
        assert_eq!(pick(Brand::Auto, "8.3.1", None), onec, "8.3.1 это не 8.3.19");
        assert_eq!(pick(Brand::Baf, "8.3.16", Some(&onec)), baf);
        assert_eq!(pick(Brand::Onec, "", Some(&baf)), onec);
        // Стоит только BAF: работает и без настройки, и с прежним выбором 1С.
        for b in [Brand::Auto, Brand::Onec, Brand::Baf] {
            assert_eq!(select(vec![baf.clone()], b, "", None), Some(baf.clone()));
        }
        assert_eq!(select(vec![], Brand::Auto, "", None), None);
        assert_eq!(starter(&baf), Some(d.join("BAF\\common\\1cestart.exe")));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn tells_brands_apart() {
        let baf = Path::new(r"C:\Program Files\BAF\8.3.19.1529\bin\1cv8.exe");
        assert_eq!((brand(baf), tag(baf)), (Brand::Baf, "BAF 8.3.19.1529".into()));
        let onec = Path::new(r"C:\Program Files\1cv8\8.3.19.1529\bin\1cv8c.exe");
        assert_eq!((brand(onec), tag(onec)), (Brand::Onec, "8.3.19.1529".into()));
        assert!(homes().iter().any(|h| h.ends_with("BAF")));
    }
}
