#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod gpu;
mod grading;
mod media;
mod ui;

use std::path::PathBuf;

use app::LumagradeApp;

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icons/lumagrade_256.png");

fn main() -> eframe::Result {
    env_logger::init();

    let initial_file: Option<PathBuf> = std::env::args_os().nth(1).map(PathBuf::from);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Lumagrade")
        .with_app_id("lumagrade")
        .with_inner_size([1360.0, 840.0])
        .with_min_inner_size([900.0, 580.0])
        .with_drag_and_drop(true);

    if let Ok(icon) = eframe::icon_data::from_png_bytes(APP_ICON_PNG) {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "Lumagrade",
        native_options,
        Box::new(move |cc| {
            let mut app = LumagradeApp::new(cc);
            if let Some(path) = initial_file {
                app.start_import_path(path, &cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    )
}
