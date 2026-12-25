//! Floppa Files: the same file manager on Windows and Linux.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod fsx;
mod icons;
mod ops;
mod packed;
mod plat;
mod prefs;
mod thumbs;
mod update;

use std::path::{Path, PathBuf};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const NAME: &str = "Floppa Files";
const ICON_PNG: &[u8] = include_bytes!("../assets/icon256.png");

/// What to open: a folder; for a file its folder with the file selected; `--select` the same for folders.
fn wanted(args: &[String]) -> (app::Place, Vec<PathBuf>) {
    let select = args.first().is_some_and(|a| a == "--select");
    let paths: Vec<PathBuf> = args[select as usize..].iter().filter_map(|a| plat::from_arg(a)).map(|p| std::path::absolute(&p).unwrap_or(p)).filter(|p| ops::there(p)).collect();
    match paths.first() {
        None if args.iter().any(|a| a.starts_with("trash:")) => (app::Place::Trash, vec![]),
        None => (app::Place::Dir(plat::home()), vec![]),
        Some(p) if p.is_dir() && !select => (app::Place::Dir(p.clone()), vec![]),
        Some(p) => (app::Place::Dir(p.parent().unwrap_or(Path::new("/")).to_path_buf()), paths.clone()),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version") => return println!("{NAME} {VERSION}"),
        #[cfg(target_os = "linux")]
        Some("--show-in-folder-service") => return plat::show_in_folder_service(),
        _ => {}
    }
    update::clean();
    let (place, pick) = wanted(&args);
    let p = prefs::Prefs::load();
    let mut vp = eframe::egui::ViewportBuilder::default().with_title(NAME).with_app_id("floppa-files").with_inner_size([p.width, p.height]).with_min_inner_size([640.0, 400.0]);
    if let Ok(i) = image::load_from_memory(ICON_PNG) {
        let i = i.to_rgba8();
        vp = vp.with_icon(std::sync::Arc::new(eframe::egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }));
    }
    let options = eframe::NativeOptions { viewport: vp, ..Default::default() };
    if let Err(e) = eframe::run_native(NAME, options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, place, pick))))) {
        eprintln!("{NAME} couldn't start: {e}");
        std::process::exit(1);
    }
}
