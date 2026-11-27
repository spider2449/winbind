#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dock;
mod studio;
mod theme;
mod window_inventory;
mod window_skin;
mod workspace;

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
