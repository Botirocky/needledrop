#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analysis;
mod analyzer;
mod app;
mod audio;
mod censor;
mod deck;
mod dsp;
mod groove;
mod ledger;
mod library;
mod media;
mod midi;
mod playlist;
mod podcast;
mod radio;
mod remote;
mod room;
mod sampler;
mod spectrum;
mod stems;
mod theme;
mod tube;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result {
    let paths = std::env::args_os().skip(1).map(Into::into).collect();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Needledrop")
        .with_app_id("needledrop")
        .with_inner_size([1360.0, 880.0])
        .with_min_inner_size([960.0, 680.0]);
    if let Ok(icon) = image::load_from_memory(include_bytes!("../assets/needledrop.png")) {
        let icon = icon.into_rgba8();
        let (width, height) = icon.dimensions();
        viewport = viewport.with_icon(egui::IconData { rgba: icon.into_raw(), width, height });
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("needledrop", options, Box::new(|cc| Ok(Box::new(app::Needledrop::new(cc, paths)))))
}
