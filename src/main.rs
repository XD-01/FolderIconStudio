#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod catalog;
mod history;
mod lang;
mod matching;
mod memory;
mod recognize;
mod settings;
mod titlebar;
mod tone;
mod update;
mod windows;

use eframe::egui;
use std::fs;
use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let data_dir = choose_data_dir();
    let _ = fs::create_dir_all(&data_dir);

    let language = settings::load(&data_dir).language;
    let title = match language {
        lang::Language::Zh => "文件夹图标工坊",
        lang::Language::En => "Folder Icon Studio",
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size([1180.0, 800.0])
        .with_min_inner_size([920.0, 620.0]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        title,
        options,
        Box::new(move |cc| Ok(Box::new(app::FolderApp::new(cc, data_dir)))),
    )
}

fn choose_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let portable = parent.join("icon-data");
            if fs::create_dir_all(&portable).is_ok() {
                let probe = portable.join(".write-test");
                if fs::write(&probe, b"ok").is_ok() {
                    let _ = fs::remove_file(probe);
                    return portable;
                }
            }
        }
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("FolderIconStudio")
}

fn load_window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../app.ico");
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}
