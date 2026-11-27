#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_studio;
mod app_windows;
mod caption_skin;
mod list_skin;
mod studio;
mod theme;

use eframe::egui;

fn main() -> eframe::Result {
    eframe::run_native(
        "WinBind",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_decorations(false)
                .with_inner_size([1100.0, 760.0])
                .with_min_inner_size([790.0, 630.0]),
            ..Default::default()
        },
        Box::new(|context| Ok(Box::new(studio::Studio::new(&context.egui_ctx)))),
    )
}
