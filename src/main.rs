#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod ai;
mod app;
mod bsl;
mod config;
mod edit;
mod editor;
mod engine;
mod help;
mod lint;
mod local;
mod look;
mod make;
mod markup;
mod menu;
mod meta;
mod onec;
mod optimize;
mod patch;
mod pattern;
mod perf;
mod popup;
mod project;
mod query;
mod recall;
mod refine;
mod samples;
mod settings;
mod skd;
mod spec;
mod tidy;
mod tools;
mod translate;
mod types;
mod update;
mod win;
mod window;

use eframe::egui;

/// Проверка обмена с редактором без панели и ИИ: ai1c --probe selection|context|paste ТЕКСТ
fn probe(args: &[String]) -> Result<String, String> {
    // Окно можно задать явно, иначе берётся активный конфигуратор.
    let host = win::foreground();
    if !win::is_configurator(host) {
        return Err("Активное окно не конфигуратор".into());
    }
    Ok(match args.first().map(String::as_str) {
        Some("selection") => format!("{:?}", editor::selection(host)?),
        Some("context") => format!("{:?}", editor::context(host)?),
        Some("caret") => format!("{:?}", editor::caret(host)),
        Some("paste") => format!("{:?}", editor::paste(host, &args.get(1).cloned().unwrap_or_default())?),
        _ => return Err("selection | context | caret | paste ТЕКСТ".into()),
    })
}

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
    let demo = args.iter().any(|a| a == "--demo");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(app::TITLE)
            .with_icon(look::window_icon())
            .with_decorations(false)
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size([440.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native(app::TITLE, options, Box::new(move |cc| {
        #[allow(unused_mut)]
        let mut app = app::App::new(cc);
        #[cfg(debug_assertions)]
        if demo {
            app.demo();
        }
        let _ = demo;
        Ok(Box::new(app))
    }))
}
