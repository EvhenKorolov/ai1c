//! Поиск окна конфигуратора и стыковка панели к нему.
//!
//! Панель намеренно НЕ делается дочерним или подчинённым окном 1С: такая связь
//! между процессами объединяет очереди ввода, и зависание панели подвесило бы
//! конфигуратор. Вместо этого отдельный поток следит за рамкой конфигуратора.
use crate::screens::{self, Screen};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU8, Ordering::SeqCst};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, IsWindowEnabled, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

/// HWND не Send, поэтому между потоками передаём число.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Win(pub isize);

impl Win {
    pub fn h(self) -> HWND {
        HWND(self.0 as *mut _)
    }
    pub fn of(h: HWND) -> Self {
        Self(h.0 as isize)
    }
    pub fn some(self) -> Option<Self> {
        (self.0 != 0).then_some(self)
    }
    pub fn alive(self) -> bool {
        self.0 != 0 && unsafe { IsWindow(Some(self.h())) }.as_bool()
    }
    pub fn rect(self) -> RECT {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.h(), &mut r) };
        r
    }
    pub fn thread_pid(self) -> (u32, u32) {
        let mut pid = 0;
        let tid = unsafe { GetWindowThreadProcessId(self.h(), Some(&mut pid)) };
        (tid, pid)
    }
    pub fn title(self) -> String {
        let mut b = [0u16; 512];
        // Не GetWindowTextW: та шлёт сообщение окнам своего процесса и может повиснуть.
        let n = unsafe { InternalGetWindowText(self.h(), &mut b) };
        String::from_utf16_lossy(&b[..n.max(0) as usize])
    }
    pub fn class(self) -> String {
        let mut b = [0u16; 128];
        let n = unsafe { GetClassNameW(self.h(), &mut b) };
        String::from_utf16_lossy(&b[..n.max(0) as usize])
    }
}

/// Где стоит панель.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockMode {
    /// Конфигуратор сужается, панель занимает освободившееся место.
    Beside,
    /// Панель лежит поверх правой части рабочей области конфигуратора.
    Inside,
    /// Отдельное окно: человек сам ставит его, хоть на второй монитор.
    Free,
    /// Конфигуратор на одном экране, панель на весь другой. С одним экраном панель стоит рядом.
    Screens,
}

pub fn foreground() -> Win {
    Win::of(unsafe { GetForegroundWindow() })
}

pub fn is_configurator_title(title: &str) -> bool {
    base_title(title).is_some()
}

/// Имя базы из заголовка. Развёрнутое окно ставит своё имя первым:
/// «Общий модуль Цены: Модуль - Конфигуратор - Торговля».
pub fn base_title(title: &str) -> Option<&str> {
    let mut at = 0;
    for part in title.split(" - ") {
        let next = at + part.len() + 3;
        if ["Конфигуратор", "Конфігуратор", "Designer", "Configurator"].iter().any(|p| part == *p || (at == 0 && part.starts_with(p))) {
            return Some(title.get(next..).unwrap_or(""));
        }
        at = next;
    }
    None
}

/// Если задан (`--pid`), помощник работает только с этим процессом 1С.
pub static ONLY_PID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

pub fn is_configurator(w: Win) -> bool {
    ONLY_PID.get().is_none_or(|p| w.thread_pid().1 == *p) && w.class() == "V8TopLevelFrame" && is_configurator_title(&w.title())
}

/// Окна конфигуратора в порядке Z (верхнее первым).
pub fn find_configurators() -> Vec<Win> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let list = unsafe { &mut *(l.0 as *mut Vec<Win>) };
        let w = Win::of(h);
        if unsafe { IsWindowVisible(h) }.as_bool() && is_configurator(w) {
            list.push(w);
        }
        true.into()
    }
    let mut v: Vec<Win> = Vec::new();
    let _ = unsafe { EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize)) };
    v
}

/// Окно помощника, открытое другой его копией.
pub fn panel_window(title: &str) -> Option<Win> {
    windows_where(|w| w.title() == title && w.thread_pid().1 != std::process::id()).into_iter().find(|w| exe(*w).and_then(|p| Some(p.file_name()?.to_ascii_lowercase() == "ai1c.exe")).unwrap_or(false))
}

/// Показать окно, даже если оно свёрнуто.
pub fn bring(w: Win) {
    unsafe {
        if IsIconic(w.h()).as_bool() {
            let _ = ShowWindow(w.h(), SW_RESTORE);
        }
        let _ = SetForegroundWindow(w.h());
    }
}

fn windows_where(f: impl Fn(Win) -> bool) -> Vec<Win> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        unsafe { &mut *(l.0 as *mut Vec<Win>) }.push(Win::of(h));
        true.into()
    }
    let mut v: Vec<Win> = Vec::new();
    let _ = unsafe { EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize)) };
    v.retain(|w| f(*w));
    v
}

/// Окно нашего процесса с заданным заголовком.
pub fn own_window(title: &str) -> Option<Win> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let list = unsafe { &mut *(l.0 as *mut Vec<Win>) };
        let w = Win::of(h);
        if w.thread_pid().1 == std::process::id() {
            list.push(w);
        }
        true.into()
    }
    let mut v: Vec<Win> = Vec::new();
    let _ = unsafe { EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize)) };
    v.into_iter().find(|w| w.title() == title)
}

/// Вести окно за мышью, пока нажата левая кнопка. `edge`: какие стороны двигать (левая, верх, правая, низ), без них двигается всё окно.
pub fn follow_mouse(w: Win, edge: [bool; 4], done: impl FnOnce(RECT) + Send + 'static) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    let start = w.rect();
    let mut from = POINT::default();
    let _ = unsafe { GetCursorPos(&mut from) };
    std::thread::spawn(move || {
        let mut last = start;
        while unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0 && w.alive() {
            let mut p = POINT::default();
            let _ = unsafe { GetCursorPos(&mut p) };
            let r = dragged(start, p.x - from.x, p.y - from.y, edge);
            if r != last {
                let _ = unsafe { SetWindowPos(w.h(), None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
                last = r;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        done(last);
    });
}

fn dragged(s: RECT, dx: i32, dy: i32, edge: [bool; 4]) -> RECT {
    if edge == [false; 4] {
        return RECT { left: s.left + dx, top: s.top + dy, right: s.right + dx, bottom: s.bottom + dy };
    }
    let mut r = s;
    if edge[0] {
        r.left = (s.left + dx).min(s.right - 340);
    }
    if edge[1] {
        r.top = (s.top + dy).min(s.bottom - 360);
    }
    if edge[2] {
        r.right = (s.right + dx).max(s.left + 340);
    }
    if edge[3] {
        r.bottom = (s.bottom + dy).max(s.top + 360);
    }
    r
}

/// Скруглить углы свободного окна, у прижатого оставить прямые.
pub fn round_corners(w: Win, on: bool) {
    use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute};
    let v: i32 = if on { 2 } else { 1 };
    let _ = unsafe { DwmSetWindowAttribute(w.h(), DWMWA_WINDOW_CORNER_PREFERENCE, &v as *const _ as *const _, 4) };
}

/// Программа, которой принадлежит окно.
pub fn exe(w: Win) -> Option<std::path::PathBuf> {
    let (_, pid) = w.thread_pid();
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
    }
    Some(String::from_utf16_lossy(&buf[..n as usize]).into())
}

/// Работает ли 1С, которую запустили с этой пометкой в командной строке.
pub fn started_with(mark: &str) -> bool {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return true };
        let mut more = Process32FirstW(all, &mut e).is_ok();
        let mut found = false;
        while more && !found {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase().starts_with("1c") {
                found = command_line(e.th32ProcessID).is_some_and(|l| l.contains(mark));
            }
            more = Process32NextW(all, &mut e).is_ok();
        }
        let _ = CloseHandle(all);
        found
    }
}

/// «Ожидание запуска»: 1С не пустили в базу, и она ждёт, пока станет можно.
pub fn holds(title: &str) -> bool {
    ["Ожидание запуска", "Очікування запуску", "Waiting to start up"].iter().any(|t| title.starts_with(t))
}

/// Закрыть 1С с этой пометкой, если она стоит на окне «Ожидание запуска». В базу она ещё не вошла.
pub fn drop_held(mark: &str) -> bool {
    use windows::Win32::System::Threading::{PROCESS_TERMINATE, TerminateProcess};
    let held = |w: &Win| {
        // Для живых проверок: у файловой базы такого окна не бывает.
        #[cfg(debug_assertions)]
        if std::env::var_os("AI1C_HELD").is_some() && w.class().starts_with("V8") {
            return true;
        }
        holds(&w.title())
    };
    let all = windows_where(|w| unsafe { IsWindowVisible(w.h()) }.as_bool() && held(&w));
    let Some(pid) = all.into_iter().map(|w| w.thread_pid().1).find(|p| command_line(*p).is_some_and(|l| l.contains(mark))) else { return false };
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) else { return false };
        let ok = TerminateProcess(p, 1).is_ok();
        let _ = CloseHandle(p);
        ok
    }
}

/// Показать главное окно 1С, которую запустили с этой пометкой.
pub fn bring_started(mark: &str) {
    let ours = windows_where(|w| unsafe { IsWindowVisible(w.h()) }.as_bool() && w.class().starts_with("V8TopLevelFrame"));
    if let Some(w) = ours.into_iter().find(|w| command_line(w.thread_pid().1).is_some_and(|l| l.contains(mark))) {
        bring(w);
    }
}

/// Открытые окна 1С:Предприятия, верхнее первым. Конфигуратор сюда не входит.
pub fn clients() -> Vec<Win> {
    windows_where(|w| {
        unsafe { IsWindowVisible(w.h()) }.as_bool()
            && w.class().starts_with("V8TopLevelFrame")
            && !w.title().is_empty()
            && !is_configurator_title(&w.title())
            && exe(w).and_then(|p| Some(p.file_stem()?.to_string_lossy().to_lowercase())).is_some_and(|n| n.starts_with("1cv8"))
    })
}

/// Работает ли программа этого окна.
pub fn running(pid: u32) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut code = 0;
        let ok = GetExitCodeProcess(p, &mut code).is_ok();
        let _ = CloseHandle(p);
        ok && code == STILL_ACTIVE.0 as u32
    }
}

/// Ждёт ли окно ответа на вопрос или диалог.
pub fn asking(w: Win) -> bool {
    w.alive() && !unsafe { IsWindowEnabled(w.h()) }.as_bool()
}

/// Передать окну файл так, как будто его перетащили мышью. Само окно на передний план не выходит.
pub fn drop_file(w: Win, file: &std::path::Path) -> Result<(), String> {
    use windows::Win32::System::Memory::*;
    if asking(w) {
        return Err("в окне 1С открыт вопрос или диалог. Закройте его и попробуйте ещё раз".into());
    }
    // DROPFILES: смещение списка, точка, признак рамки, признак Юникода. За ним сам список имён.
    let mut b: Vec<u8> = [20u32, 50, 50, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
    b.extend(file.as_os_str().to_string_lossy().encode_utf16().chain([0, 0]).flat_map(u16::to_le_bytes));
    unsafe {
        let g = GlobalAlloc(GHND, b.len()).map_err(|e| e.to_string())?;
        let p = GlobalLock(g);
        if p.is_null() {
            return Err("не хватило памяти".into());
        }
        std::ptr::copy_nonoverlapping(b.as_ptr(), p.cast(), b.len());
        let _ = GlobalUnlock(g);
        // Память дальше принадлежит окну, которое приняло сообщение.
        PostMessageW(Some(w.h()), WM_DROPFILES, WPARAM(g.0 as usize), LPARAM(0)).map_err(|_| "Windows не пропустила обращение к окну 1С. Если 1С запущена от имени администратора, запустите так же и помощника".to_owned())
    }
}

/// С чем запустили программу. Документация Windows: NtQueryInformationProcess, ProcessCommandLineInformation.
pub fn command_line(pid: u32) -> Option<String> {
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationProcess(process: HANDLE, class: u32, info: *mut core::ffi::c_void, size: u32, need: *mut u32) -> i32;
    }
    // Ответ: UNICODE_STRING (длина в байтах, запас, указатель), сразу за ней сам текст.
    let mut buf = vec![0u64; 8200];
    let r = unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let r = NtQueryInformationProcess(p, 60, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut 0);
        let _ = CloseHandle(p);
        r
    };
    if r < 0 {
        return None;
    }
    let units: Vec<u16> = buf.iter().flat_map(|q| q.to_le_bytes()).collect::<Vec<u8>>().chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    let len = units[0] as usize / 2;
    units.get(8..8 + len).map(String::from_utf16_lossy)
}

/// Версия платформы берётся из пути: ...\1cv8\8.3.16.1502\bin\1cv8.exe
pub fn platform_version(w: Win) -> Option<String> {
    version_from_path(&exe(w)?.to_string_lossy())
}

/// Папка документов пользователя, где бы она ни лежала.
pub fn documents() -> std::path::PathBuf {
    use windows::Win32::UI::Shell::{FOLDERID_Documents, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    unsafe {
        SHGetKnownFolderPath(&FOLDERID_Documents, KF_FLAG_DEFAULT, None).ok().and_then(|p| {
            let s = p.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            s.map(Into::into)
        })
    }
    .unwrap_or_else(|| ".".into())
}

/// Показать файл в проводнике.
pub fn reveal(path: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
}

fn version_from_path(path: &str) -> Option<String> {
    path.split(['\\', '/'])
        .find(|s| s.split('.').count() == 4 && s.split('.').all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit())))
        .map(str::to_owned)
}

pub fn work_area(w: Win) -> RECT {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(w.h(), MONITOR_DEFAULTTONEAREST), &mut mi) };
    mi.rcWork
}

/// Меньше этого конфигуратор сжимать нельзя: его окна перестают помещаться.
const HOST_MIN: i32 = 640;

/// Сколько места панель может занять на этом экране.
pub fn fit_width(work: RECT, width: i32, mode: DockMode) -> i32 {
    let all = work.right - work.left;
    if mode == DockMode::Beside { width.min((all - HOST_MIN).max(300)) } else { width.min(all) }
}

/// Прямоугольник панели. `host` - видимая рамка конфигуратора.
pub fn panel_rect(host: RECT, work: RECT, width: i32, mode: DockMode, scale: f32) -> RECT {
    match mode {
        DockMode::Beside | DockMode::Screens => {
            // Если справа нет места, панель прижимается к краю экрана.
            let left = host.right.min(work.right - width);
            RECT { left, top: host.top, right: left + width, bottom: host.bottom }
        }
        DockMode::Inside => {
            // Заголовок, меню и строка состояния конфигуратора остаются открыты.
            let top = host.top + (84.0 * scale) as i32;
            let bottom = host.bottom - (28.0 * scale) as i32;
            let right = host.right - (4.0 * scale) as i32;
            RECT { left: (right - width).max(host.left), top, right, bottom: bottom.max(top + 200) }
        }
        // Свободное окно человек ставит сам, здесь только место для первого показа.
        DockMode::Free => {
            let left = (host.right - width - 40).max(work.left);
            RECT { left, top: (host.top + 60).min(work.bottom - 400), right: left + width, bottom: (host.bottom - 60).min(work.bottom) }
        }
    }
}

/// Место окна при первом показе без конфигуратора: по центру, с полями сверху и снизу.
pub fn centered(work: RECT, width: i32, scale: f32) -> RECT {
    let (w, h) = (work.right - work.left, work.bottom - work.top);
    let width = width.min(w);
    let height = ((900.0 * scale) as i32).min(h * 92 / 100);
    let (left, top) = (work.left + (w - width) / 2, work.top + (h - height) / 2);
    RECT { left, top, right: left + width, bottom: top + height }
}

/// Новая ширина свободного окна. У правого края экрана оно растёт влево.
fn widened(now: RECT, work: RECT, width: i32) -> RECT {
    let left = if now.right >= work.right - 2 { work.right - width } else { now.left.min(work.right - width) }.max(work.left);
    RECT { left, right: left + width, ..now }
}

pub fn dpi(w: Win) -> f32 {
    (unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(w.h()) }.max(96)) as f32 / 96.0
}

/// Кнопка на панели задач: нужна, пока окно стоит само по себе.
fn taskbar(w: Win, on: bool) {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Ok(t) = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_ALL)
            && t.HrInit().is_ok()
        {
            let _ = if on { t.AddTab(w.h()) } else { t.DeleteTab(w.h()) };
        }
    }
}

pub fn minimize(w: Win) {
    let _ = unsafe { ShowWindow(w.h(), SW_MINIMIZE) };
}

/// Цвет тонкой каймы окна. В Windows 10 её нет, тогда кайму рисует само окно.
pub fn edge_color(w: Win, [r, g, b]: [u8; 3]) -> bool {
    use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DwmSetWindowAttribute};
    let v = u32::from_le_bytes([r, g, b, 0]);
    unsafe { DwmSetWindowAttribute(w.h(), DWMWA_BORDER_COLOR, &v as *const _ as *const _, 4) }.is_ok()
}

fn is_above(panel: Win, host: Win) -> bool {
    let mut w = host.h();
    for _ in 0..1000 {
        match unsafe { GetWindow(w, GW_HWNDPREV) } {
            Ok(p) if p == panel.h() => return true,
            Ok(p) => w = p,
            Err(_) => return false,
        }
    }
    false
}

/// Насколько видимая рамка уже полной: у окон Windows есть невидимые поля.
fn frame_inset(w: Win) -> i32 {
    let mut p = POINT::default();
    let _ = unsafe { ClientToScreen(w.h(), &mut p) };
    (p.x - w.rect().left).clamp(0, 16)
}

#[derive(Default)]
pub struct Dock {
    pub panel: AtomicIsize,
    pub host: AtomicIsize,
    pub width: AtomicI32,
    mode: AtomicU8,
    /// Конфигуратор, выбранный в списке панели.
    pub wanted: AtomicIsize,
    pub stop: AtomicBool,
    /// Панель на экране: не свёрнута и не спрятана.
    pub seen: AtomicBool,
    /// Конфигуратор, чьи размеры изменены нами, и его исходное положение.
    saved: std::sync::Mutex<Option<(Win, WINDOWPLACEMENT)>>,
    /// Окна сейчас стоят на разных экранах.
    pub split: AtomicBool,
    /// Сколько экранов подключено.
    pub count: AtomicI32,
    /// Выбранные экраны конфигуратора и помощника.
    pub names: std::sync::Mutex<(String, String)>,
    /// Экраны, на которых окна стоят на самом деле.
    pub now: std::sync::Mutex<(String, String)>,
    /// Поставить конфигуратор на его экран ещё раз.
    pub again: AtomicBool,
    /// Панель развёрнута на весь экран. Внутри место, куда её вернуть.
    full: std::sync::Mutex<Option<RECT>>,
}

/// Что поток стыковки помнит о режиме двух экранов.
#[derive(Default)]
struct Stand {
    screens: Vec<Screen>,
    /// При каком выборе и каких экранах расставлены конфигураторы.
    key: ((String, String), Vec<String>),
    placed: Vec<Win>,
    /// Когда проверить, что конфигуратор развернулся: он может отменить размер, пока перерисовывается.
    check: Option<(Win, u32)>,
    want: Option<RECT>,
}

impl Dock {
    pub fn host(&self) -> Option<Win> {
        Win(self.host.load(SeqCst)).some().filter(|w| w.alive())
    }
    pub fn panel(&self) -> Win {
        Win(self.panel.load(SeqCst))
    }
    pub fn mode(&self) -> DockMode {
        match self.mode.load(SeqCst) {
            1 => DockMode::Inside,
            2 => DockMode::Free,
            3 => DockMode::Screens,
            _ => DockMode::Beside,
        }
    }
    pub fn set_mode(&self, m: DockMode) {
        let n = match m {
            DockMode::Beside => 0,
            DockMode::Inside => 1,
            DockMode::Free => 2,
            DockMode::Screens => 3,
        };
        self.mode.store(n, SeqCst);
    }

    /// Окно двигает человек: отдельный режим или конфигуратора ещё нет.
    pub fn loose(&self) -> bool {
        !self.split() && (self.mode() == DockMode::Free || self.host().is_none())
    }

    pub fn full(&self) -> bool {
        self.full.lock().unwrap().is_some()
    }

    /// Развернуть панель на весь экран или вернуть прежний размер. Прижатую панель вернёт на место поток слежения.
    pub fn set_full(&self, on: bool) {
        let panel = self.panel();
        if on {
            if !self.split() {
                self.full.lock().unwrap().get_or_insert(panel.rect());
            }
            return;
        }
        // Замок отпускаем до смены размера: её ждёт поток окна, а он сам спрашивает full().
        let back = self.full.lock().unwrap().take();
        if let Some(r) = back
            && self.loose()
        {
            let _ = unsafe { SetWindowPos(panel.h(), None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
        }
    }

    pub fn split(&self) -> bool {
        self.split.load(SeqCst)
    }

    /// Показать панель поверх окон её экрана, не отбирая ввод. `front`: с чем работал человек.
    fn lift(&self, front: Win) {
        let panel = self.panel();
        unsafe {
            if IsIconic(panel.h()).as_bool() {
                let _ = ShowWindow(panel.h(), SW_SHOWNOACTIVATE);
            }
            // Окно настроек остаётся над панелью, даже если они оказались на одном экране.
            let ours = (front != panel && front.alive() && front.thread_pid().1 == std::process::id()).then(|| front.h());
            if let Some(f) = ours {
                let _ = SetWindowPos(f, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            let above = ours.or_else(|| self.host().and_then(|h| GetWindow(h.h(), GW_HWNDPREV).ok())).filter(|a| *a != panel.h());
            let _ = SetWindowPos(panel.h(), Some(above.unwrap_or(HWND_TOP)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Расставить окна по экранам. Ложь: режим выключен или экран один.
    fn stand(&self, s: &mut Stand, panel: Win, host: Option<Win>, tick: u32) -> bool {
        let on = self.mode() == DockMode::Screens;
        if s.screens.is_empty() || tick % if on { 20 } else { 130 } == 0 {
            s.screens = screens::list();
            self.count.store(s.screens.len() as i32, SeqCst);
        }
        if !on || s.screens.len() < 2 {
            *s = Stand { screens: std::mem::take(&mut s.screens), ..Default::default() };
            return false;
        }
        // Человек тащит окно или выделяет текст: ждём, пока отпустит кнопку.
        if unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) } < 0 {
            return true;
        }
        let front = foreground();
        // Размеры прежнего режима возвращаем до переноса.
        self.restore_host();
        let key = (self.names.lock().unwrap().clone(), s.screens.iter().map(|x| x.name.clone()).collect());
        if self.again.swap(false, SeqCst) || s.key != key {
            s.key = key;
            s.placed.clear();
        }
        s.placed.retain(|w| w.alive());
        let open = host.filter(|h| !unsafe { IsIconic(h.h()) }.as_bool());
        let fresh = open.is_none_or(|h| !s.placed.contains(&h));
        let at = open.and_then(|h| screens::at(&s.screens, h));
        // Свёрнутый конфигуратор своего экрана не меняет, помощник остаётся на месте.
        if host.is_some() && open.is_none() && s.want.is_some() {
            return true;
        }
        let Some((h, p)) = screens::split(&s.screens, &s.key.0, at, fresh) else { return false };
        if let Some(w) = open.filter(|_| fresh) {
            screens::maximize(w, at == Some(h), &s.screens[h]);
            s.placed.push(w);
            s.check = Some((w, tick.wrapping_add(20)));
        } else if let Some((w, _)) = s.check.filter(|c| tick >= c.1) {
            s.check = None;
            if open == Some(w) {
                screens::maximize(w, at == Some(h), &s.screens[h]);
            }
        }
        *self.now.lock().unwrap() = (s.screens[h].name.clone(), s.screens[p].name.clone());
        let r = s.screens[p].work;
        unsafe {
            if !IsWindowVisible(panel.h()).as_bool() {
                let _ = ShowWindow(panel.h(), SW_SHOWNOACTIVATE);
            }
            if IsIconic(panel.h()).as_bool() {
                return true;
            }
            let moved = s.want != Some(r);
            // На экране с другим масштабом окно само меняет размер после переноса.
            if moved || tick % 10 == 0 && panel.rect() != r {
                let _ = SetWindowPos(panel.h(), None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                s.want = Some(r);
            }
            if moved {
                self.lift(front);
            }
        }
        true
    }

    /// Поставить свободное окно. `width`: прошлая ширина, None при первом показе.
    fn place_alone(&self, panel: Win, before: Option<i32>, width: i32) {
        if before == Some(width) {
            return;
        }
        let work = work_area(panel);
        let r = if before.is_none() { centered(work, width, dpi(panel)) } else { widened(panel.rect(), work, width) };
        let _ = unsafe { SetWindowPos(panel.h(), None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
    }

    /// Вернуть конфигуратору размеры, которые были до стыковки.
    fn restore_host(&self) {
        if let Some((w, p)) = self.saved.lock().unwrap().take()
            && w.alive()
        {
            let _ = unsafe { SetWindowPlacement(w.h(), &p) };
        }
    }

    fn make_room(&self, host: Win, width: i32) {
        let work = work_area(host);
        let inset = frame_inset(host);
        let r = host.rect();
        let ours = self.saved.lock().unwrap().as_ref().is_some_and(|(w, _)| *w == host);
        if !ours && r.right - inset <= work.right - width {
            return;
        }
        {
            let mut saved = self.saved.lock().unwrap();
            if saved.as_ref().is_none_or(|(w, _)| *w != host) {
                let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                if unsafe { GetWindowPlacement(host.h(), &mut p) }.is_ok() {
                    *saved = Some((host, p));
                }
            }
        }
        unsafe {
            let (left, top, bottom) = if IsZoomed(host.h()).as_bool() {
                let _ = ShowWindow(host.h(), SW_SHOWNOACTIVATE);
                (work.left - inset, work.top, work.bottom + inset)
            } else {
                (r.left, r.top, r.bottom)
            };
            let right = work.right - width + inset;
            let left = left.min(right - HOST_MIN);
            let _ = SetWindowPos(host.h(), None, left, top, right - left, bottom - top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// Поток слежения. `changed` вызывается при смене конфигуратора.
    pub fn run(&self, changed: impl Fn(Option<Win>)) {
        let mut last_fg = Win::default();
        let mut last: Option<(RECT, RECT)> = None;
        let mut room_for: Option<(Win, i32, DockMode)> = None;
        let mut free_width = None;
        let mut alone: Option<i32> = None;
        let mut on_taskbar = None;
        let mut stand = Stand::default();
        let mut tick = 0u32;
        let mut busy = std::time::Instant::now();
        while !self.stop.load(SeqCst) {
            // Окна двигают мышью или сразу после переключения. В остальное время смотрим реже и не будим процессор.
            let held = [VK_LBUTTON, VK_RBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0);
            if held || foreground() != last_fg {
                busy = std::time::Instant::now();
            }
            let rounds = if busy.elapsed() < Duration::from_secs(2) { 1 } else { 4 };
            std::thread::sleep(Duration::from_millis(15 * rounds));
            // Счёт ведёт время, поэтому после долгого сна он догоняет.
            let past = tick;
            tick = if rounds == 1 { tick.wrapping_add(1) } else { (tick / 4).wrapping_add(1).wrapping_mul(4) };
            let every = |n: u32| past / n != tick / n;
            let panel = self.panel();
            if !panel.alive() {
                continue;
            }
            let fg = foreground();
            let seen = unsafe { IsWindowVisible(panel.h()).as_bool() && !IsIconic(panel.h()).as_bool() };
            if self.seen.swap(seen, SeqCst) != seen {
                changed(self.host());
            }
            let mut host = self.host();
            // Прикрепляемся к тому конфигуратору, с которым работает человек.
            let wanted = Win(self.wanted.swap(0, SeqCst)).some().filter(|w| w.alive() && is_configurator(*w));
            let candidate = if wanted.is_some() {
                wanted
            } else if fg != last_fg && is_configurator(fg) {
                Some(fg)
            } else if host.is_none() && every(20) {
                find_configurators().first().copied()
            } else {
                None
            };
            if let Some(c) = candidate
                && host != Some(c)
            {
                self.restore_host();
                self.host.store(c.0, SeqCst);
                host = Some(c);
                room_for = None;
                last = None;
                changed(host);
            }
            let count = self.count.load(SeqCst);
            let split = self.stand(&mut stand, panel, host, tick);
            let flipped = self.split.swap(split, SeqCst) != split;
            if flipped {
                room_for = None;
                last = None;
                alone = None;
                // Откреплённое окно остаётся там, где стояло.
                free_width = Some(self.width.load(SeqCst));
            }
            if split {
                *self.full.lock().unwrap() = None;
            }
            if flipped || self.count.load(SeqCst) != count {
                changed(host);
            }
            if self.full() {
                if host.is_none() && self.host.swap(0, SeqCst) != 0 {
                    changed(None);
                }
                if on_taskbar != Some(true) {
                    taskbar(panel, true);
                    on_taskbar = Some(true);
                }
                let (minimized, work) = (unsafe { IsIconic(panel.h()) }.as_bool(), work_area(panel));
                // Вернулись в конфигуратор: развёрнутая панель закрывала бы его.
                if !minimized && host.is_some_and(|h| fg == h && last_fg != h) {
                    self.set_full(false);
                    changed(host);
                } else if !minimized && panel.rect() != work {
                    let _ = unsafe { SetWindowPos(panel.h(), None, work.left, work.top, work.right - work.left, work.bottom - work.top, SWP_NOZORDER | SWP_NOACTIVATE) };
                }
                last = None;
                last_fg = fg;
                continue;
            }
            if split {
                if host.is_none() && self.host.swap(0, SeqCst) != 0 {
                    changed(None);
                }
                if on_taskbar != Some(true) {
                    taskbar(panel, true);
                    on_taskbar = Some(true);
                }
                // Вместе с конфигуратором показываем и панель, если её закрыли другие окна.
                if let Some(h) = host
                    && fg == h
                    && last_fg != h
                    && !unsafe { IsIconic(panel.h()) }.as_bool()
                    && !is_above(panel, h)
                {
                    self.lift(fg);
                }
                last_fg = fg;
                continue;
            }
            let Some(h) = host else {
                if self.host.swap(0, SeqCst) != 0 {
                    changed(None);
                }
                // Конфигуратор закрыли свёрнутым: панель была спрятана вместе с ним.
                if !unsafe { IsWindowVisible(panel.h()) }.as_bool() {
                    let _ = unsafe { ShowWindow(panel.h(), SW_SHOWNOACTIVATE) };
                }
                let minimized = unsafe { IsIconic(panel.h()) }.as_bool();
                if tick > 1 && !minimized {
                    let width = self.width.load(SeqCst).min(work_area(panel).right - work_area(panel).left);
                    self.place_alone(panel, alone, width);
                    alone = Some(width);
                    free_width = Some(width);
                }
                if on_taskbar != Some(true) {
                    taskbar(panel, true);
                    on_taskbar = Some(true);
                }
                last_fg = fg;
                continue;
            };
            alone = Some(self.width.load(SeqCst));
            unsafe {
                if IsIconic(h.h()).as_bool() {
                    if IsWindowVisible(panel.h()).as_bool() {
                        let _ = ShowWindow(panel.h(), SW_HIDE);
                    }
                    last = None;
                    last_fg = fg;
                    continue;
                }
                let mode = if self.mode() == DockMode::Screens { DockMode::Beside } else { self.mode() };
                if on_taskbar != Some(mode == DockMode::Free) {
                    on_taskbar = Some(mode == DockMode::Free);
                    taskbar(panel, mode == DockMode::Free);
                }
                // Свёрнутое свободное окно ждёт человека, прижатое возвращаем к конфигуратору.
                if IsIconic(panel.h()).as_bool() {
                    if mode == DockMode::Free {
                        last_fg = fg;
                        continue;
                    }
                    let _ = ShowWindow(panel.h(), SW_SHOWNOACTIVATE);
                }
                let width = fit_width(work_area(h), self.width.load(SeqCst), mode);
                let zoomed = IsZoomed(h.h()).as_bool();
                let key = (h, width, mode);
                if mode != DockMode::Beside {
                    if room_for != Some(key) {
                        self.restore_host();
                        room_for = Some(key);
                    }
                } else if room_for != Some(key) || zoomed {
                    self.make_room(h, width);
                    room_for = Some(key);
                }
                let inset = frame_inset(h);
                let mut r = h.rect();
                r.left += inset;
                r.right -= inset;
                r.bottom -= inset;
                let scale = windows::Win32::UI::HiDpi::GetDpiForWindow(h.h()) as f32 / 96.0;
                let mut hold = SET_WINDOW_POS_FLAGS(0);
                let mut want = panel_rect(r, work_area(h), width, mode, scale);
                if mode == DockMode::Free {
                    let now = panel.rect();
                    // Место и высоту выбирает человек. Ширину меняем, только когда сменился вид панели.
                    want = match free_width {
                        None => want,
                        Some(w) if w == width => {
                            hold = SWP_NOMOVE | SWP_NOSIZE;
                            now
                        }
                        Some(_) => widened(now, work_area(panel), width),
                    };
                    free_width = Some(width);
                } else {
                    free_width = None;
                }
                if !IsWindowVisible(panel.h()).as_bool() {
                    let _ = ShowWindow(panel.h(), SW_SHOWNOACTIVATE);
                    last = None;
                }
                // Панель всегда держится над конфигуратором. Порядок окон проверяем
                // каждый раз: Windows меняет его позже, чем активное окно.
                let raise = !is_above(panel, h);
                if raise || last != Some((r, want)) {
                    let above = GetWindow(h.h(), GW_HWNDPREV).ok().filter(|a| *a != panel.h());
                    let flags = SWP_NOACTIVATE | hold | if raise { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOZORDER };
                    let _ = SetWindowPos(
                        panel.h(),
                        Some(above.unwrap_or(HWND_TOP)),
                        want.left,
                        want.top,
                        want.right - want.left,
                        want.bottom - want.top,
                        flags,
                    );
                    last = Some((r, want));
                }
            }
            last_fg = fg;
        }
        // Восстанавливает сам поток, иначе его последний проход сузил бы окно снова.
        self.restore_host();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }
    #[test]
    fn version() {
        assert_eq!(version_from_path(r"C:\Program Files\1cv8\8.3.16.1502\bin\1cv8.exe").as_deref(), Some("8.3.16.1502"));
        assert_eq!(version_from_path(r"C:\x\1cv8.exe"), None);
    }
    #[test]
    fn beside_glues_and_clamps() {
        let work = r(0, 0, 1920, 1040);
        assert_eq!(panel_rect(r(0, 0, 1000, 900), work, 440, DockMode::Beside, 1.0), r(1000, 0, 1440, 900));
        assert_eq!(panel_rect(r(0, 0, 1920, 1040), work, 440, DockMode::Beside, 1.0), r(1480, 0, 1920, 1040));
    }
    #[test]
    fn mouse_moves_and_resizes() {
        let s = r(100, 100, 600, 800);
        assert_eq!(dragged(s, 10, -5, [false; 4]), r(110, 95, 610, 795));
        assert_eq!(dragged(s, 400, 0, [true, false, false, false]), r(260, 100, 600, 800));
        assert_eq!(dragged(s, 50, 20, [false, false, true, true]), r(100, 100, 650, 820));
    }
    #[test]
    fn inside_stays_in_host() {
        let p = panel_rect(r(0, 0, 1920, 1040), r(0, 0, 1920, 1040), 440, DockMode::Inside, 1.0);
        assert!(p.left >= 0 && p.right <= 1920 && p.top > 0 && p.bottom < 1040);
    }
    #[test]
    fn width_leaves_room_for_host() {
        let work = r(0, 0, 1920, 1040);
        assert_eq!(fit_width(work, 1500, DockMode::Beside), 1280);
        assert_eq!(fit_width(work, 1500, DockMode::Free), 1500);
        assert_eq!(fit_width(r(0, 0, 800, 600), 440, DockMode::Beside), 300);
    }
    #[test]
    fn stands_alone() {
        let work = r(0, 0, 1920, 1040);
        assert_eq!(centered(work, 1100, 1.0), r(410, 70, 1510, 970));
        assert_eq!(centered(r(0, 0, 1024, 700), 1100, 1.0), r(0, 28, 1024, 672));
        assert_eq!(widened(r(1480, 0, 1920, 1040), work, 1100), r(820, 0, 1920, 1040));
        assert_eq!(widened(r(100, 50, 600, 900), work, 1100), r(100, 50, 1200, 900));
    }
    #[test]
    fn titles() {
        assert!(is_configurator_title("Конфигуратор - ERP"));
        assert!(!is_configurator_title("1С:Предприятие"));
        assert_eq!(base_title("Общий модуль Цены: Модуль - Конфигуратор - ERP - тест"), Some("ERP - тест"));
        assert_eq!(base_title("Конфигуратор"), Some(""));
        assert_eq!(base_title("Торговля - 1С:Предприятие"), None);
    }
}
