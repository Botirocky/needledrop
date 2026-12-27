#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod dsp;
mod library;
mod spectrum;
mod theme;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result {
    let paths = std::env::args_os().skip(1).map(Into::into).collect();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Zengő")
        .with_app_id("zengo")
        .with_inner_size([1240.0, 800.0])
        .with_min_inner_size([960.0, 680.0]);
    if let Ok(icon) = image::load_from_memory(include_bytes!("../assets/zengo.png")) {
        let icon = icon.into_rgba8();
        let (width, height) = icon.dimensions();
        viewport = viewport.with_icon(egui::IconData { rgba: icon.into_raw(), width, height });
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("zengo", options, Box::new(|cc| Ok(Box::new(app::Zengo::new(cc, paths)))))
}
