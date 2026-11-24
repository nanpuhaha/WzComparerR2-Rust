//! Binary entry point for the `wz-gui` desktop application.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // Hide console window on Windows in release

use eframe::egui::Vec2;
use wz_gui::WzGuiApp;

fn main() -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size(Vec2::new(1100.0, 720.0))
            .with_min_inner_size(Vec2::new(700.0, 450.0))
            .with_title("WzComparerR2 - MapleStory WZ Explorer"),
        persist_window: true,
        ..Default::default()
    };

    eframe::run_native(
        "WzComparerR2 - MapleStory WZ Explorer",
        native_options,
        Box::new(|cc| Ok(Box::new(WzGuiApp::new(cc)))),
    )
}
