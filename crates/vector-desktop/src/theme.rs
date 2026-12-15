use egui::{Color32, Rounding, Stroke, Visuals};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceTheme {
    ModernDark,
    MediumGray,
    ClassicLight,
}

impl WorkspaceTheme {
    pub fn label(self) -> &'static str {
        match self {
            WorkspaceTheme::ModernDark => "Modern Dark (Default)",
            WorkspaceTheme::MediumGray => "Medium Gray (Studio)",
            WorkspaceTheme::ClassicLight => "Classic Light (Corel X7)",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            WorkspaceTheme::ModernDark => "dark",
            WorkspaceTheme::MediumGray => "gray",
            WorkspaceTheme::ClassicLight => "light",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim() {
            "gray" => WorkspaceTheme::MediumGray,
            "light" => WorkspaceTheme::ClassicLight,
            _ => WorkspaceTheme::ModernDark,
        }
    }
}

pub fn apply_workspace_theme(ctx: &egui::Context, theme: WorkspaceTheme) {
    match theme {
        WorkspaceTheme::ModernDark => apply_corel_modern_dark(ctx),
        WorkspaceTheme::MediumGray => {
            let mut visuals = Visuals::dark();
            visuals.window_fill = Color32::from_rgb(76, 79, 85);
            visuals.panel_fill = Color32::from_rgb(84, 87, 94);
            visuals.faint_bg_color = Color32::from_rgb(94, 98, 106);
            visuals.extreme_bg_color = Color32::from_rgb(60, 62, 68);
            visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(84, 87, 94);
            visuals.widgets.noninteractive.bg_stroke =
                Stroke::new(1.0_f32, Color32::from_rgb(108, 112, 120));
            visuals.widgets.inactive.bg_fill = Color32::from_rgb(98, 102, 110);
            visuals.widgets.hovered.bg_fill = Color32::from_rgb(112, 116, 126);
            visuals.widgets.active.bg_fill = Color32::from_rgb(46, 125, 50);
            visuals.selection.bg_fill = Color32::from_rgb(46, 125, 50);
            visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(129, 199, 132));
            visuals.window_rounding = Rounding::same(4.0);
            ctx.set_visuals(visuals);
        }
        WorkspaceTheme::ClassicLight => {
            let mut visuals = Visuals::light();
            visuals.window_fill = Color32::from_rgb(240, 242, 245);
            visuals.panel_fill = Color32::from_rgb(232, 235, 240);
            visuals.faint_bg_color = Color32::from_rgb(220, 224, 232);
            visuals.extreme_bg_color = Color32::from_rgb(255, 255, 255);
            visuals.widgets.active.bg_fill = Color32::from_rgb(46, 125, 50);
            visuals.selection.bg_fill = Color32::from_rgb(46, 125, 50);
            visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(27, 94, 32));
            visuals.window_rounding = Rounding::same(4.0);
            ctx.set_visuals(visuals);
        }
    }
}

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
