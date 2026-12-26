#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod exif_reader;
mod exif_stripper;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("EXIF Cleaner")
            .with_inner_size([720.0, 560.0])
            .with_min_inner_size([520.0, 420.0]),
        ..Default::default()
    };

    eframe::run_native(
        "EXIF Cleaner",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(app::ExifCleanerApp::default()))
        }),
    )
}
