use egui::{Color32, Rounding, Stroke, Visuals};

pub fn apply_corel_modern_dark(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.window_fill = Color32::from_rgb(38, 39, 43);
    visuals.panel_fill = Color32::from_rgb(43, 44, 49);
    visuals.faint_bg_color = Color32::from_rgb(52, 54, 60);
    visuals.extreme_bg_color = Color32::from_rgb(28, 29, 33);

    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(43, 44, 49);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(60, 62, 68));
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(54, 56, 63);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(68, 71, 80);
    visuals.widgets.active.bg_fill = Color32::from_rgb(46, 125, 50);
    visuals.selection.bg_fill = Color32::from_rgb(46, 125, 50);
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(102, 187, 106));
    visuals.window_rounding = Rounding::same(4.0);
    ctx.set_visuals(visuals);
}
