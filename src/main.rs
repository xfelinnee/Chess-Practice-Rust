// Release builds are a plain window with no console behind it.
#![cfg_attr(all(not(debug_assertions), not(feature = "devtools")), windows_subsystem = "windows")]

mod ui;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Chess Practice")
            .with_inner_size([1300.0, 860.0])
            .with_min_inner_size([1000.0, 680.0])
            .with_icon(ui::theme::window_icon()),
        ..Default::default()
    };
    eframe::run_native("Chess Practice", options, Box::new(|cc| Ok(Box::new(ui::App::new(&cc.egui_ctx)))))
}
