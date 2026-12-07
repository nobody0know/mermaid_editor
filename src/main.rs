#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas;
mod document;
mod dynamic;
mod dynamic_canvas;
mod flow;
mod layout_file;
mod locale;
mod preview;
mod sequence_layout;
mod settings;
mod state_layout;

use eframe::egui::{ViewportBuilder, vec2};

fn main() -> eframe::Result<()> {
    let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/mermaid-editor.png"))
        .expect("invalid Mermaid Editor icon");
    eframe::run_native(
        "Mermaid Editor",
        eframe::NativeOptions {
            viewport: ViewportBuilder::default()
                .with_app_id("mermaid-editor")
                .with_icon(icon)
                .with_inner_size(vec2(1280.0, 820.0))
                .with_min_inner_size(vec2(850.0, 560.0)),
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(app::Editor::new(&cc.egui_ctx, path)))),
    )
}
