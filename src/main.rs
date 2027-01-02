#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![recursion_limit = "256"]
mod ai;
mod app;
mod around;
mod away;
mod audit;
mod bases;
mod bsl;
mod calls;
mod config;
mod console;
mod dbgs;
mod debug;
mod deliver;
// Сам модуль работает в агенте, здесь только его проверки.
#[cfg(test)]
#[allow(dead_code)]
mod desk;
#[cfg(test)]
#[allow(dead_code)]
mod unload;
mod edit;
mod editor;
mod engine;
mod epf;
mod far;
mod fetch;
mod find;
mod held;
mod help;
mod hints;
mod hw;
mod haul;
mod join;
mod keep;
mod journal;
mod lint;
mod local;
mod look;
mod make;
mod markup;
mod mcp;
mod measure;
mod menu;
mod merge;
mod meta;
mod onec;
mod optimize;
mod patch;
mod pattern;
mod perf;
mod plan;
mod platform;
mod popup;
mod project;
mod query;
mod recall;
mod regexp;
mod refine;
mod risk;
mod rules;
mod samples;
mod sense;
mod screens;
mod secret;
mod sent;
mod server;
mod settings;
mod shape;
mod skd;
mod spec;
mod st;
mod start;
mod steps;
mod tidy;
mod tools;
mod translate;
mod types;
mod twin;
mod update;
mod versions;
mod voice;
mod win;
mod window;

use eframe::egui;

/// Проверка обмена с редактором без панели и ИИ: ai1c --probe selection|context|paste ТЕКСТ
fn probe(args: &[String]) -> Result<String, String> {
    // Окно можно задать явно, иначе берётся активный конфигуратор.
    let host = if win::ONLY_PID.get().is_some() { win::find_configurators().first().copied().ok_or("Окна с этим номером нет")? } else { win::foreground() };
    if !win::is_configurator(host) {
        return Err("Активное окно не конфигуратор".into());
    }
    Ok(match args.first().map(String::as_str) {
        Some("selection") => format!("{:?}", editor::selection(host)?),
        Some("context") => format!("{:?}", editor::context(host)?),
        Some("caret") => format!("{:?}", editor::caret(host)),
        Some("open") => format!("{:?}", editor::open_file(host, std::path::Path::new(args.get(1).map_or("", |a| a)))?),
        Some("paste") => format!("{:?}", editor::paste(host, &args.get(1).cloned().unwrap_or_default())?),
        _ => return Err("selection | context | caret | open ФАЙЛ | paste ТЕКСТ".into()),
    })
}

/// Переменная среды второй попытки запуска.
const OLD_GRAPHICS: &str = "AI1C_OLD_GRAPHICS";

fn main() -> eframe::Result {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "--pid") {
        let Some(pid) = args.get(i + 1).and_then(|p| p.parse().ok()) else {
            eprintln!("--pid НОМЕР_ПРОЦЕССА");
            std::process::exit(2);
        };
        let _ = win::ONLY_PID.set(pid);
        args.drain(i..=i + 1);
    }
    if args.first().is_some_and(|a| a == "--probe") {
        match probe(&args[1..]) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    if let [a, out, dir] = args.as_slice()
        && a == "--assess"
    {
        let ok = hw::assess_to(out, dir).is_ok();
        std::process::exit(!ok as i32);
    }
    if args.first().is_some_and(|a| a == "--mcp") {
        mcp::run();
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "--watch") {
        start::watch();
        return Ok(());
    }
    // Вторая копия панели только показывает первую. Проверочные запуски с --pid живут отдельно.
    let _lock = if win::ONLY_PID.get().is_none() {
        let Some(l) = start::panel() else { return Ok(()) };
        Some(l)
    } else {
        None
    };
    // После сбоя могла остаться запись планов запросов.
    if win::ONLY_PID.get().is_none() {
        plan::disable(&console::plans());
    }
    // Место уточнит поток стыковки, а размер сразу близок к нужному.
    let (c, _) = config::Config::load();
    let wide = c.view != config::View::Chat;
    let old = std::env::var_os(OLD_GRAPHICS).is_some();
    let demo = args.iter().any(|a| a == "--demo");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(app::TITLE)
            .with_icon(look::window_icon())
            .with_decorations(false)
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size(if wide { [1100.0, 760.0] } else { [560.0, 760.0] }),
        renderer: if old { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    let r = eframe::run_native(app::TITLE, options, Box::new(move |cc| {
        #[allow(unused_mut)]
        let mut app = app::App::new(cc);
        #[cfg(debug_assertions)]
        if demo {
            app.demo();
        }
        let _ = demo;
        Ok(Box::new(app))
    }));
    plan::disable(&console::plans());
    // На сервере без видеокарты Direct3D может не запуститься: пробуем OpenGL в новой копии.
    if let Err(e) = &r {
        drop(_lock);
        if !old && let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).args(std::env::args_os().skip(1)).env(OLD_GRAPHICS, "1").spawn();
            return Ok(());
        }
        rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title(app::TITLE).set_description(format!("Окно помощника не открылось: система не дала нужную графику.\n\n{e}")).show();
    }
    r
}
