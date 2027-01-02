//! Копии файлов обработок и замена файла целиком. Общий для помощника и агента на сервере.
use std::path::{Path, PathBuf};

/// Сколько прежних файлов хранить для каждой обработки.
const KEEP: usize = 20;

/// Номер строки, одинаковый во всех версиях программы.
pub fn hash(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

/// Папка копий этого файла. `root`: где лежат все копии.
pub fn shelf(root: &Path, file: &Path) -> PathBuf {
    root.join(format!("{}-{:08x}", file.file_stem().unwrap_or_default().to_string_lossy(), hash(file.to_string_lossy().to_lowercase().as_bytes()) as u32))
}

/// Прежние файлы, последний сверху.
pub fn copies(root: &Path, file: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(shelf(root, file)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "epf" || x == "erf")).collect();
    all.sort();
    all.reverse();
    all
}

pub fn store(root: &Path, file: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = shelf(root, file);
    let ext = file.extension().map_or("epf".into(), |e| e.to_string_lossy().to_lowercase());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(format!("{now}.{ext}")), bytes)).map_err(|e| format!("Копия прежнего файла не сохранилась, поэтому файл не изменён: {e}"))?;
    for old in copies(root, file).into_iter().skip(KEEP) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// Файл меняется целиком: рядом пишется новый и встаёт на место прежнего.
pub fn place(file: &Path, was: &[u8], new: &[u8]) -> Result<(), String> {
    let near = file.with_file_name(format!(".{}.{}.tmp", file.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    let run = || -> Result<(), String> {
        std::fs::write(&near, new).map_err(|e| format!("В папку файла не записать: {e}"))?;
        if std::fs::read(file).map_err(|e| e.to_string())? != was {
            return Err("Файл только что изменили в другой программе. Посмотрите на изменения и сохраните ещё раз".into());
        }
        std::fs::rename(&near, file).map_err(|e| format!("Файл занят: закройте его в конфигураторе и повторите. {e}"))
    };
    let r = run();
    let _ = std::fs::remove_file(&near);
    r
}

/// Вернуть последнюю копию. Нынешний файл тоже остаётся копией, поэтому возврат можно отменить.
pub fn undo(root: &Path, file: &Path) -> Result<(), String> {
    let now = std::fs::read(file).map_err(|e| format!("Файл не прочитан: {e}"))?;
    let last = copies(root, file).into_iter().find(|p| std::fs::read(p).is_ok_and(|b| b != now)).ok_or("Прежних копий этого файла нет")?;
    let was = std::fs::read(&last).map_err(|e| e.to_string())?;
    store(root, file, &now)?;
    place(file, &now, &was)?;
    let _ = std::fs::remove_file(&last);
    Ok(())
}
