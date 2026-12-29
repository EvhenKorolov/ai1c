//! Режим двух экранов: конфигуратор развёрнут на одном, помощник занимает другой.
use crate::win::Win;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

#[derive(Clone, PartialEq, Debug)]
pub struct Screen {
    /// Имя Windows: \\.\DISPLAY1.
    pub name: String,
    pub work: RECT,
    /// Разрешение в точках.
    pub size: (i32, i32),
    pub main: bool,
}

/// Экраны слева направо, при равенстве сверху вниз.
pub fn list() -> Vec<Screen> {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        if let Some(s) = info(m) {
            unsafe { &mut *(l.0 as *mut Vec<Screen>) }.push(s);
        }
        true.into()
    }
    let mut v: Vec<Screen> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize)) };
    v.sort_by_key(|s| (s.work.left, s.work.top));
    v
}

fn info(m: HMONITOR) -> Option<Screen> {
    let mut i = MONITORINFOEXW::default();
    i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    unsafe { GetMonitorInfoW(m, &mut i as *mut _ as *mut MONITORINFO) }.as_bool().then(|| {
        let n = i.szDevice.iter().position(|c| *c == 0).unwrap_or(i.szDevice.len());
        Screen { name: String::from_utf16_lossy(&i.szDevice[..n]), work: i.monitorInfo.rcWork, size: (i.monitorInfo.rcMonitor.right - i.monitorInfo.rcMonitor.left, i.monitorInfo.rcMonitor.bottom - i.monitorInfo.rcMonitor.top), main: i.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0 }
    })
}

/// Номер экрана, на котором стоит окно.
pub fn at(all: &[Screen], w: Win) -> Option<usize> {
    let s = info(unsafe { MonitorFromWindow(w.h(), MONITOR_DEFAULTTONEAREST) })?;
    find(all, &s.name)
}

fn find(all: &[Screen], name: &str) -> Option<usize> {
    all.iter().position(|s| s.name == name)
}

/// Экраны для конфигуратора и помощника. `names`: выбор человека, `now`: где конфигуратор сейчас.
/// `fresh`: конфигуратор ещё не ставили. Потом его экран выбирает человек, а помощник занимает другой.
pub fn split(all: &[Screen], names: &(String, String), now: Option<usize>, fresh: bool) -> Option<(usize, usize)> {
    if all.len() < 2 {
        return None;
    }
    let chosen = find(all, &names.0);
    let main = all.iter().position(|s| s.main).unwrap_or(0);
    let host = if fresh { chosen.or(now) } else { now.or(chosen) }.unwrap_or(main);
    let panel = find(all, &names.1).filter(|p| *p != host).or(chosen.filter(|c| *c != host)).or_else(|| (0..all.len()).find(|i| *i != host))?;
    Some((host, panel))
}

/// Понятные имена: по расположению, а для трёх и больше экранов по номеру слева направо.
pub fn labels(all: &[Screen]) -> Vec<String> {
    match all {
        [a, b] if a.work.right <= b.work.left => vec!["Левый".into(), "Правый".into()],
        [a, b] if a.work.top < b.work.top => vec!["Верхний".into(), "Нижний".into()],
        [_, _] => vec!["Нижний".into(), "Верхний".into()],
        _ => (1..=all.len()).map(|i| i.to_string()).collect(),
    }
}

/// Развернуть конфигуратор на этом экране.
pub fn maximize(w: Win, here: bool, to: &Screen) {
    unsafe {
        let zoomed = IsZoomed(w.h()).as_bool();
        if here && zoomed {
            return;
        }
        let front = crate::win::foreground();
        if !here {
            // Развёрнутое окно Windows на другой экран не переносит.
            if zoomed {
                let _ = ShowWindow(w.h(), SW_SHOWNOACTIVATE);
            }
            let (x, y) = ((to.work.right - to.work.left) / 10, (to.work.bottom - to.work.top) / 10);
            let _ = SetWindowPos(w.h(), None, to.work.left + x, to.work.top + y, x * 8, y * 8, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        let _ = ShowWindow(w.h(), SW_MAXIMIZE);
        // Разворачивание делает окно активным: возвращаем то, с которым работал человек.
        if front != w && front.alive() {
            let _ = SetForegroundWindow(front.h());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(name: &str, left: i32, top: i32, main: bool) -> Screen {
        Screen { name: name.into(), work: RECT { left, top, right: left + 1920, bottom: top + 1040 }, size: (1920, 1080), main }
    }
    fn n(a: &str, b: &str) -> (String, String) {
        (a.into(), b.into())
    }
    #[test]
    fn one_screen_is_not_enough() {
        assert_eq!(split(&[s("1", 0, 0, true)], &n("", ""), Some(0), true), None);
        assert_eq!(split(&[], &n("", ""), None, true), None);
    }
    #[test]
    fn host_stays_until_chosen() {
        let two = [s("1", 0, 0, true), s("2", 1920, 0, false)];
        assert_eq!(split(&two, &n("", ""), Some(1), true), Some((1, 0)));
        assert_eq!(split(&two, &n("", ""), None, true), Some((0, 1)));
        assert_eq!(split(&two, &n("2", "1"), Some(0), true), Some((1, 0)));
        // Выбранный экран отключили.
        assert_eq!(split(&two, &n("7", "8"), Some(0), true), Some((0, 1)));
    }
    #[test]
    fn panel_gives_way_to_moved_host() {
        let three = [s("1", 0, 0, true), s("2", 1920, 0, false), s("3", 3840, 0, false)];
        assert_eq!(split(&three, &n("1", "3"), Some(2), false), Some((2, 0)));
        assert_eq!(split(&three, &n("1", "3"), Some(1), false), Some((1, 2)));
    }
    /// Живая проверка с окном, похожим на конфигуратор. Нужны два экрана: cargo test -- --ignored real_windows
    #[test]
    #[ignore]
    fn real_windows() {
        use crate::{config::DockMode, win::Dock};
        use std::sync::{Arc, atomic::Ordering::SeqCst, mpsc::channel};
        use windows::core::{PCWSTR, w};
        unsafe extern "system" fn wnd(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, wp, lp) }
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || unsafe {
            let make = |class: PCWSTR, title: PCWSTR, style| {
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wnd), lpszClassName: class, ..Default::default() });
                Win::of(CreateWindowExW(WINDOW_EX_STYLE(0), class, title, style | WS_VISIBLE, 50, 50, 700, 500, None, None, None, None).unwrap())
            };
            let host = make(w!("V8TopLevelFrame"), w!("Конфигуратор - Тест"), WS_OVERLAPPEDWINDOW);
            tx.send((host, make(w!("Ai1cTestPanel"), w!("Панель"), WS_POPUP))).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        });
        let (host, panel) = rx.recv().unwrap();
        let all = list();
        println!("{all:?} {:?}", labels(&all));
        assert_eq!(all.len(), 2, "нужны два экрана");
        // Окно появляется на основном экране, а он бывает и правым.
        let a = all.iter().position(|s| s.main).unwrap();
        let b = 1 - a;
        let dock = Arc::new(Dock::default());
        dock.panel.store(panel.0, SeqCst);
        dock.width.store(440, SeqCst);
        dock.set_mode(DockMode::Screens);
        let d = dock.clone();
        let t = std::thread::spawn(move || d.run(|_| ()));
        let check = |what: &str, h: usize| {
            std::thread::sleep(std::time::Duration::from_millis(1200));
            println!("{what}: 1С {:?}, панель {:?}", host.rect(), panel.rect());
            assert_eq!((at(&all, host), panel.rect()), (Some(h), all[1 - h].work), "{what}");
            assert!(dock.split() && !dock.loose(), "{what}");
        };
        check("первый показ", a);
        assert!(unsafe { IsZoomed(host.h()) }.as_bool());
        *dock.names.lock().unwrap() = (all[b].name.clone(), all[a].name.clone());
        check("обмен", b);
        assert!(unsafe { IsZoomed(host.h()) }.as_bool());
        let to = all[a].work;
        unsafe {
            let _ = ShowWindow(host.h(), SW_RESTORE);
            let _ = SetWindowPos(host.h(), None, to.left + 40, to.top + 40, 600, 400, SWP_NOZORDER);
        }
        check("перетащили", a);
        assert!(!unsafe { IsZoomed(host.h()) }.as_bool(), "перетащенное окно не разворачиваем");
        dock.again.store(true, SeqCst);
        check("ещё раз", b);
        let _ = unsafe { ShowWindow(host.h(), SW_MINIMIZE) };
        std::thread::sleep(std::time::Duration::from_millis(700));
        assert!(unsafe { IsWindowVisible(panel.h()) }.as_bool() && panel.rect() == all[a].work, "конфигуратор свёрнут");
        let _ = unsafe { ShowWindow(host.h(), SW_RESTORE) };
        std::thread::sleep(std::time::Duration::from_millis(500));
        // Wine разворачивает на первом экране, Windows на прежнем. Помощник в любом случае на другом.
        check("развернули", at(&all, host).unwrap());
        let stays = at(&all, host);
        dock.set_mode(DockMode::Beside);
        std::thread::sleep(std::time::Duration::from_millis(1200));
        println!("рядом: 1С {:?}, панель {:?}", host.rect(), panel.rect());
        assert!(!dock.split() && at(&all, panel) == stays && panel.rect().right - panel.rect().left == 440);
        dock.set_mode(DockMode::Screens);
        check("снова два экрана", b);
        dock.set_mode(DockMode::Free);
        std::thread::sleep(std::time::Duration::from_millis(600));
        assert!(dock.loose() && panel.rect() == all[a].work, "откреплённое окно остаётся на месте");
        dock.stop.store(true, SeqCst);
        t.join().unwrap();
    }
    #[test]
    fn names_follow_places() {
        assert_eq!(labels(&[s("2", -1920, 0, false), s("1", 0, 0, true)]), ["Левый", "Правый"]);
        assert_eq!(labels(&[s("1", 0, 0, true), s("2", 200, -1080, false)]), ["Нижний", "Верхний"]);
        assert_eq!(labels(&[s("1", 0, 0, true), s("2", 0, 1080, false)]), ["Верхний", "Нижний"]);
        assert_eq!(labels(&[s("1", 0, 0, true), s("2", 1920, 0, false), s("3", 3840, 0, false)]), ["1", "2", "3"]);
    }
}
