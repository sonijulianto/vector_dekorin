mod app;
mod canvas_view;
mod dockers;
mod icons;
mod print_dialog;
mod theme;
mod tools;
mod welcome_screen;

use std::sync::Arc;

use app::VectorDekorinApp;

fn load_app_icon() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!("../../../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Vector Dekorin")
        .with_inner_size([1360.0, 840.0])
        .with_min_inner_size([900.0, 600.0]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Vector Dekorin",
        options,
        Box::new(|_cc| Ok(Box::new(VectorDekorinApp::default()))),
    )
}
