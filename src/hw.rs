//! Оценка компьютера и подбор локальных моделей, которые на нём будут работать.
use crate::engine;
use std::time::Instant;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::*;
use windows::core::{HSTRING, PCWSTR, w};

const GB: f64 = 1e9;

/// Модель, которую умеет скачать помощник. Размер и сумма взяты со страницы модели на Hugging Face.
#[derive(Debug, PartialEq)]
pub struct Model {
    pub file: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha: &'static str,
    pub chat: bool,
    pub fim: bool,
    /// Сколько памяти модель читает на каждое слово ответа. У модели из экспертов это малая часть файла.
    reads: f64,
}

/// От слабой к сильной.
pub static MODELS: [Model; 6] = [
    Model {
        file: "qwen2.5-coder-0.5b-instruct-q4_k_m.gguf",
        name: "Qwen2.5-Coder 0.5B",
        about: "Самая маленькая, только для подсказок",
        url: "https://huggingface.co/Qwen/Qwen2.5-Coder-0.5B-Instruct-GGUF/resolve/ebb2015119c907b064c512bf053e945850b5875f/",
        size: 491_400_064,
        sha: "1d9614638d18024d0fbb36575a15f1302a3adf044df10345688ec4f6e1c4ff32",
        chat: false,
        fim: true,
        reads: 0.49,
    },
    Model {
        file: "qwen2.5-coder-1.5b-instruct-q4_k_m.gguf",
        name: "Qwen2.5-Coder 1.5B",
        about: "Быстрые подсказки. В чате ошибается часто",
        url: "https://huggingface.co/Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF/resolve/f86cb2c1fa58255f8052cc32aeede1b7482d4361/",
        size: 1_117_320_768,
        sha: "cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046",
        chat: true,
        fim: true,
        reads: 1.12,
    },
    Model {
        file: "qwen2.5-coder-7b-instruct-q4_k_m.gguf",
        name: "Qwen2.5-Coder 7B",
        about: "Пишет и правит код на обычном компьютере",
        url: "https://huggingface.co/Qwen/Qwen2.5-Coder-7B-Instruct-GGUF/resolve/13fb94bfda8c8cf22497dc57b78f391a9acb426a/",
        size: 4_683_073_536,
        sha: "509287f78cb4d4cf6b3843734733b914b2c158e43e22a7f4bf5e963800894d3c",
        chat: true,
        fim: true,
        reads: 4.68,
    },
    Model {
        file: "qwen2.5-coder-14b-instruct-q4_k_m.gguf",
        name: "Qwen2.5-Coder 14B",
        about: "Точнее 7B, нужна хорошая видеокарта",
        url: "https://huggingface.co/Qwen/Qwen2.5-Coder-14B-Instruct-GGUF/resolve/d0a692ef765eefbf2fabb130b3cb2e8917e3d225/",
        size: 8_988_110_272,
        sha: "c1e659736d89ac1065fb495330fb824d94001974a4bfa78e7270e43476a8d940",
        chat: true,
        fim: false,
        reads: 8.99,
    },
    Model {
        file: "qwen2.5-coder-32b-instruct-q4_k_m.gguf",
        name: "Qwen2.5-Coder 32B",
        about: "Для видеокарт с памятью от 24 ГБ",
        url: "https://huggingface.co/Qwen/Qwen2.5-Coder-32B-Instruct-GGUF/resolve/9d3053fce650fe1cdbdb75998c2a87add9d178ef/",
        size: 19_851_335_872,
        sha: "4d64b316b5e6319d9613e0d97935d9ebd631fc7e334da400d00085eca749d085",
        chat: true,
        fim: false,
        reads: 19.85,
    },
    Model {
        file: "Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf",
        name: "Qwen3-Coder 30B",
        about: "Самая сильная и быстрая для своего размера, нужно от 32 ГБ памяти",
        url: "https://huggingface.co/unsloth/Qwen3-Coder-30B-A3B-Instruct-GGUF/resolve/b17cb02dd882d5b6ab62fc777ad2995f19668350/",
        size: 18_556_689_568,
        sha: "fadc3e5f8d42bf7e894a785b05082e47daee4df26680389817e2093056f088ad",
        chat: true,
        fim: false,
        reads: 2.6,
    },
];

pub fn model(file: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.file == file)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    pub os: String,
    pub server: bool,
    pub cpu: String,
    pub cores: usize,
    pub ram: f64,
    pub free: f64,
    pub gpu: String,
    /// Своя память видеокарты. У встроенного видеоядра её почти нет.
    pub vram: f64,
    /// Измеренная скорость чтения памяти, ГБ/с.
    pub speed: f64,
    pub disk: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    Good,
    Slow,
    /// Не хватит памяти.
    No,
}

impl Machine {
    fn discrete(&self) -> bool {
        self.vram >= 3.5
    }

    /// Память, которую модель может занять, не мешая Windows и 1С.
    fn room(&self) -> f64 {
        self.ram - if self.ram < 12.0 { 3.5 } else { 5.5 }
    }

    fn on_card(&self, m: &Model, beside: f64) -> bool {
        self.discrete() && m.size as f64 / GB * 1.06 + 1.0 + beside <= self.vram
    }

    /// Слов в секунду, примерно. None: модель не поместится. `beside`: уже занято другой моделью.
    pub fn pace(&self, m: &Model, beside: f64) -> Option<f64> {
        if self.on_card(m, beside) {
            let card = if self.vram >= 15.0 { 400.0 } else if self.vram >= 7.5 { 250.0 } else { 110.0 };
            return Some(card * 0.6 / m.reads);
        }
        self.in_ram(m, beside)
    }

    fn in_ram(&self, m: &Model, beside: f64) -> Option<f64> {
        (m.size as f64 / GB * 1.03 + 0.6 + beside <= self.room()).then(|| self.speed * 0.65 / m.reads)
    }

    pub fn fit(&self, m: &Model) -> Fit {
        match self.pace(m, 0.0) {
            None => Fit::No,
            Some(p) if p >= 4.5 => Fit::Good,
            Some(_) => Fit::Slow,
        }
    }

    /// Лучшие модели для чата и для дополнения.
    pub fn best(&self) -> (&'static Model, &'static Model) {
        let least = |m: &Model| if m.size > 5_000_000_000 { 8.0 } else { 4.0 };
        let chat = MODELS.iter().rev().filter(|m| m.chat).find(|m| self.pace(m, 0.6).is_some_and(|p| p >= least(m))).unwrap_or(&MODELS[1]);
        let taken = chat.size as f64 / GB * 1.05 + 0.6;
        let fim = MODELS.iter().rev().filter(|m| m.fim && m.size <= chat.size).find(|m| {
            // Подсказка должна появляться сразу. Большую берём, только если обе модели помещаются в видеокарту.
            let big = m.size > 2_000_000_000;
            // Модель чата в видеокарте обычную память почти не занимает.
            let place = if self.on_card(chat, 0.6) && !self.on_card(m, taken) { self.in_ram(m, 0.6) } else { self.pace(m, taken) };
            place.is_some_and(|p| p >= if big { 45.0 } else { 14.0 }) && (!big || self.on_card(m, taken))
        });
        (chat, fim.unwrap_or(&MODELS[0]))
    }

    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let gb = |v: f64| format!("{v:.0} ГБ");
        vec![
            ("Система", self.os.clone()),
            ("Процессор", format!("{}, ядер: {}", self.cpu, self.cores)),
            ("Память", format!("{}, сейчас свободно {:.1} ГБ, скорость {:.0} ГБ/с", gb(self.ram.round()), self.free, self.speed)),
            ("Видео", if self.gpu.is_empty() { "нет, модели работают на процессоре".into() } else if self.discrete() { format!("{}, своей памяти {}", self.gpu, gb(self.vram.round())) } else { format!("{}, использует общую память", self.gpu) }),
            ("Диск", format!("свободно {}", gb(self.disk.floor()))),
        ]
    }
}

fn text(key: PCWSTR, name: PCWSTR) -> String {
    let mut b = [0u16; 256];
    let mut n = size_of_val(&b) as u32;
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n)) };
    if r.is_err() { String::new() } else { String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]).split_whitespace().collect::<Vec<_>>().join(" ") }
}

fn memory() -> (f64, f64) {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // Часть памяти занимает оборудование, поэтому берём то, что стоит на самом деле.
    let mut kb = 0;
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    let _ = unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) };
    let all = if kb > 0 { (kb as f64 / 1024.0 / 1024.0).max(m.ullTotalPhys as f64 / 1024f64.powi(3)) } else { m.ullTotalPhys as f64 / 1024f64.powi(3) };
    (all, m.ullAvailPhys as f64 / GB)
}

/// Самая большая видеокарта. Программный адаптер Windows и удалённый рабочий стол не считаем.
fn card() -> (String, f64) {
    let mut best = (String::new(), 0.0);
    let Ok(f) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return best };
    for i in 0..16 {
        let Ok(a) = (unsafe { f.EnumAdapters1(i) }) else { break };
        let Ok(d) = (unsafe { a.GetDesc1() }) else { continue };
        if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || d.VendorId == 0x1414 {
            continue;
        }
        let name = String::from_utf16_lossy(&d.Description).trim_end_matches('\0').trim().to_owned();
        let mem = d.DedicatedVideoMemory as f64 / 1024f64.powi(3);
        if best.0.is_empty() || mem > best.1 {
            best = (name, mem);
        }
    }
    best
}

/// Скорость памяти: от неё зависит, как быстро отвечает модель на процессоре и встроенном видеоядре.
fn bandwidth(cores: usize) -> f64 {
    // Больше кэша процессора, но немного: на слабом компьютере замер не должен занять всю память.
    const N: usize = 4 << 20;
    let threads = cores.clamp(1, 8);
    let data: Vec<Vec<u64>> = (0..threads).map(|i| vec![i as u64 + 1; N]).collect();
    let mut best = 0f64;
    for _ in 0..4 {
        let t = Instant::now();
        std::thread::scope(|s| {
            for d in &data {
                s.spawn(move || std::hint::black_box(d.iter().fold(0u64, |a, x| a.wrapping_add(*x))));
            }
        });
        best = best.max((threads * N * 8) as f64 / GB / t.elapsed().as_secs_f64());
    }
    best
}

/// Почему этому компьютеру нужен облегчённый режим. Пусто: он справится и так.
pub fn weak() -> &'static str {
    use std::sync::OnceLock;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};
    // К компьютеру могут подключиться и отключиться, пока программа работает.
    if unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0 {
        return "вы работаете через удалённый рабочий стол";
    }
    static WHY: OnceLock<&str> = OnceLock::new();
    WHY.get_or_init(|| why(physical_cores(), memory().0, !card().0.is_empty()))
}

fn why(cores: usize, ram: f64, gpu: bool) -> &'static str {
    match () {
        _ if ram < 8.5 => "мало оперативной памяти",
        _ if cores <= 2 => "в процессоре мало ядер",
        _ if !gpu => "нет видеокарты, окно рисует процессор",
        _ => "",
    }
}

pub fn disk_free(dir: &std::path::Path) -> f64 {
    // Папки моделей может ещё не быть, берём ближайшую существующую.
    let dir = dir.ancestors().find(|d| d.is_dir()).unwrap_or(dir);
    let mut n = 0;
    let _ = unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&HSTRING::from(dir.as_os_str()), Some(&mut n), None, None) };
    n as f64 / GB
}

pub fn assess(dir: &std::path::Path) -> Machine {
    const VERSION: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let build = text(VERSION, w!("CurrentBuildNumber")).parse::<u32>().unwrap_or(0);
    let mut os = text(VERSION, w!("ProductName"));
    let server = text(VERSION, w!("InstallationType")).to_lowercase().contains("server");
    if !server && build >= 22000 {
        // В реестре Windows 11 до сих пор названа десятой.
        os = os.replace("Windows 10", "Windows 11");
    }
    let cores = physical_cores();
    let (ram, free) = memory();
    let (gpu, vram) = card();
    Machine { os, server, cpu: text(w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"), w!("ProcessorNameString")), cores, ram, free, gpu, vram, speed: bandwidth(cores), disk: disk_free(dir) }
}

fn physical_cores() -> usize {
    let all = std::thread::available_parallelism().map_or(1, |n| n.get());
    unsafe {
        let mut n = 0;
        let _ = GetLogicalProcessorInformation(None, &mut n);
        let one = size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
        let mut v = vec![SYSTEM_LOGICAL_PROCESSOR_INFORMATION::default(); n as usize / one + 1];
        if GetLogicalProcessorInformation(Some(v.as_mut_ptr()), &mut n).is_err() {
            return all;
        }
        v.iter().take(n as usize / one).filter(|x| x.Relationship == RelationProcessorCore).count().max(1)
    }
}

pub fn size(b: u64) -> String {
    format!("{:.1} ГБ", b as f64 / GB).replace('.', ",")
}

/// Слова об одной модели для списка.
pub fn verdict(m: &Machine, x: &Model) -> &'static str {
    match m.fit(x) {
        Fit::Good => "подойдёт",
        Fit::Slow => "будет медленной",
        Fit::No => "не хватит памяти",
    }
}

/// Итог для установщика: файл .ini, который он читает своими средствами.
pub fn report(m: &Machine) -> String {
    let (chat, fim) = m.best();
    let mut s = String::from("[pc]\r\n");
    for (i, (k, v)) in m.lines().iter().enumerate() {
        s.push_str(&format!("line{i}={k}: {v}\r\n"));
    }
    s.push_str(&format!("[best]\r\nchat={}\r\nfim={}\r\n", chat.file, fim.file));
    for x in &MODELS {
        s.push_str(&format!("[{}]\r\ntext={}, {}: {}\r\n", x.file, x.name, size(x.size), verdict(m, x)));
    }
    s
}

/// Проверка для установщика: ai1c --assess ФАЙЛ ПАПКА
pub fn assess_to(out: &str, dir: &str) -> std::io::Result<()> {
    let text = report(&assess(std::path::Path::new(dir)));
    // Чтение .ini в Windows понимает только эту запись.
    std::fs::write(out, "\u{feff}".encode_utf16().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect::<Vec<u8>>())
}

/// Выбранные модели, которых нет на диске, заменяем имеющимися. Выбор установщика важнее.
pub fn settle(c: &mut crate::config::Config) -> bool {
    let before = (c.local_chat.clone(), c.local_completion.clone());
    let mark = engine::home().join("models").join("chosen.ini");
    if let Ok(t) = std::fs::read_to_string(&mark) {
        // Без прав на папку файл останется: тогда его учитываем один раз по времени изменения.
        let stamp = std::fs::metadata(&mark).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        if c.chosen != stamp {
            c.chosen = stamp;
            for l in t.lines() {
                match l.trim().split_once('=') {
                    Some(("chat", v)) if !v.is_empty() => c.local_chat = v.into(),
                    Some(("fim", v)) if !v.is_empty() => c.local_completion = v.into(),
                    _ => {}
                }
            }
        }
    }
    let have = engine::models();
    let pick = |now: &str, chat: bool| {
        if have.iter().any(|h| h == now) {
            return None;
        }
        let known = MODELS.iter().filter(|m| if chat { m.chat } else { m.fim } && have.iter().any(|h| h == m.file));
        if chat { known.last() } else { known.min_by_key(|m| m.size.abs_diff(1_117_320_768)) }.map(|m| m.file.to_owned())
    };
    if let Some(x) = pick(&c.local_chat, true) {
        c.local_chat = x;
    }
    if let Some(x) = pick(&c.local_completion, false) {
        c.local_completion = x;
    }
    before != (c.local_chat.clone(), c.local_completion.clone())
}

#[cfg(test)]
mod tests {
    #[test]
    fn weak_computers_get_the_light_mode() {
        assert_eq!(super::why(8, 16.0, true), "");
        assert_eq!(super::why(4, 15.9, true), "");
        assert!(super::why(8, 8.0, true).contains("памяти"));
        assert!(super::why(2, 16.0, true).contains("ядер"));
        assert!(super::why(8, 16.0, false).contains("видеокарты"));
    }

    use super::*;
    fn pc(ram: f64, vram: f64, speed: f64) -> (&'static str, &'static str) {
        let (c, f) = Machine { ram, vram, speed, ..Default::default() }.best();
        (c.name, f.name)
    }
    #[test]
    fn picks_by_machine() {
        assert_eq!(pc(4.0, 0.0, 15.0), ("Qwen2.5-Coder 1.5B", "Qwen2.5-Coder 0.5B"));
        assert_eq!(pc(8.0, 0.0, 20.0), ("Qwen2.5-Coder 1.5B", "Qwen2.5-Coder 0.5B"));
        assert_eq!(pc(16.0, 0.1, 45.0), ("Qwen2.5-Coder 7B", "Qwen2.5-Coder 1.5B"));
        // Старый сервер: памяти много, но она медленная. Модель из экспертов на ней всё равно успевает.
        assert_eq!(pc(64.0, 0.0, 35.0), ("Qwen3-Coder 30B", "Qwen2.5-Coder 1.5B"));
        assert_eq!(pc(16.0, 12.0, 45.0), ("Qwen2.5-Coder 14B", "Qwen2.5-Coder 1.5B"));
        assert_eq!(pc(32.0, 24.0, 60.0), ("Qwen3-Coder 30B", "Qwen2.5-Coder 1.5B"));
        assert_eq!(Machine { ram: 8.0, speed: 30.0, ..Default::default() }.fit(&MODELS[4]), Fit::No);
    }
    /// Установщик скачивает те же файлы, что и программа.
    #[test]
    fn installer_has_same_models() {
        let iss = include_str!("../installer/ai1c.iss");
        for m in &MODELS {
            assert!(iss.contains(&format!("{}{}", m.url, m.file)) && iss.contains(m.sha) && iss.contains(&m.size.to_string()), "{}", m.name);
        }
    }
    /// Оценка этого компьютера: запуск с --ignored --nocapture.
    #[test]
    #[ignore]
    fn real_machine() {
        let t = Instant::now();
        let m = assess(std::path::Path::new("C:\\"));
        println!("{:.0?}\n{}", t.elapsed(), report(&m));
        for x in &MODELS {
            println!("{}: {:?}", x.name, m.pace(x, 0.0));
        }
    }
}
