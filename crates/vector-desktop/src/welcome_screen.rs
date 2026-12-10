use std::path::PathBuf;

use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};

#[derive(Debug, Clone, Copy)]
pub struct DocumentPreset {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub category: &'static str,
    pub width_mm: f64,
    pub height_mm: f64,
}

pub const PRESETS: &[DocumentPreset] = &[
    DocumentPreset {
        title: "A4",
        subtitle: "210 x 297 mm",
        category: "Print",
        width_mm: 210.0,
        height_mm: 297.0,
    },
    DocumentPreset {
        title: "A3",
        subtitle: "297 x 420 mm",
        category: "Print",
        width_mm: 297.0,
        height_mm: 420.0,
    },
    DocumentPreset {
        title: "F4 (Folio)",
        subtitle: "215 x 330 mm",
        category: "Print",
        width_mm: 215.0,
        height_mm: 330.0,
    },
    DocumentPreset {
        title: "Stiker A3+",
        subtitle: "329 x 483 mm",
        category: "Sticker",
        width_mm: 329.0,
        height_mm: 483.0,
    },
    DocumentPreset {
        title: "Banner 100x50 cm",
        subtitle: "1000 x 500 mm",
        category: "Banner",
        width_mm: 1000.0,
        height_mm: 500.0,
    },
    DocumentPreset {
        title: "Instagram Post",
        subtitle: "1080 x 1080 px",
        category: "Social",
        width_mm: 285.75,
        height_mm: 285.75,
    },
    DocumentPreset {
        title: "Instagram Story",
        subtitle: "1080 x 1920 px",
        category: "Social",
        width_mm: 285.75,
        height_mm: 508.0,
    },
    DocumentPreset {
        title: "Kartu Nama",
        subtitle: "90 x 55 mm",
        category: "Print",
        width_mm: 90.0,
        height_mm: 55.0,
    },
];

pub enum WelcomeAction {
    None,
    CreateNew {
        name: String,
        width_mm: f64,
        height_mm: f64,
    },
    OpenDialog,
    OpenRecent(PathBuf),
    ImportAsset,
    RecoverAutosave,
    DiscardAutosave,
}

pub struct WelcomeScreenState {
    pub open: bool,
    pub custom_name: String,
    pub custom_w_mm: f64,
    pub custom_h_mm: f64,
}

impl Default for WelcomeScreenState {
    fn default() -> Self {
        Self {
            open: true,
            custom_name: "Untitled-1".to_string(),
            custom_w_mm: 210.0,
            custom_h_mm: 297.0,
        }
    }
}

impl WelcomeScreenState {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        recent_files: &[PathBuf],
        has_autosave: bool,
    ) -> WelcomeAction {
        if !self.open {
            return WelcomeAction::None;
        }

        let mut action = WelcomeAction::None;
        let mut keep_open = true;

        egui::Window::new("Welcome to Vector Dekorin")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(780.0, 495.0))
            .show(ctx, |ui| {
                // Header
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Vector Dekorin")
                            .size(18.0)
                            .strong()
                            .color(Color32::from_rgb(76, 175, 80)),
                    );
                    ui.label(
                        egui::RichText::new("  Vector Graphics & Print Studio")
                            .weak()
                            .small(),
                    );
                });
                ui.separator();
                ui.add_space(4.0);

                // Autosave recovery banner if present
                if has_autosave {
                    egui::Frame::none()
                        .fill(Color32::from_rgb(48, 42, 26))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(215, 165, 45)))
                        .rounding(4.0)
                        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(
                                        "Autosave backup found from a previous session.",
                                    )
                                    .color(Color32::from_rgb(250, 220, 130))
                                    .strong(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("Discard").clicked() {
                                            action = WelcomeAction::DiscardAutosave;
                                        }
                                        if ui.small_button("Recover Backup").clicked() {
                                            action = WelcomeAction::RecoverAutosave;
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(6.0);
                }

                // Two-column body (no vertical separator inside horizontal_top to avoid egui stretching)
                ui.horizontal_top(|ui| {
                    // LEFT COLUMN: New Document Presets + Custom Size
                    ui.vertical(|ui| {
                        ui.set_width(500.0);
                        ui.label(egui::RichText::new("New Document Presets").strong());
                        ui.add_space(4.0);

                        egui::Grid::new("welcome_presets_grid")
                            .spacing(Vec2::new(8.0, 8.0))
                            .show(ui, |ui| {
                                for (idx, preset) in PRESETS.iter().enumerate() {
                                    if draw_preset_card(ui, preset).clicked() {
                                        action = WelcomeAction::CreateNew {
                                            name: format!("{}", preset.title),
                                            width_mm: preset.width_mm,
                                            height_mm: preset.height_mm,
                                        };
                                    }
                                    if idx % 4 == 3 {
                                        ui.end_row();
                                    }
                                }
                            });

                        ui.add_space(10.0);
                        ui.label(egui::RichText::new("Custom Size").strong());
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label("Name:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.custom_name)
                                    .desired_width(110.0),
                            );
                            ui.label("W:");
                            ui.add(
                                egui::DragValue::new(&mut self.custom_w_mm)
                                    .speed(1.0)
                                    .range(10.0..=5000.0)
                                    .suffix(" mm"),
                            );
                            ui.label("H:");
                            ui.add(
                                egui::DragValue::new(&mut self.custom_h_mm)
                                    .speed(1.0)
                                    .range(10.0..=5000.0)
                                    .suffix(" mm"),
                            );
                            if ui
                                .small_button("Swap")
                                .on_hover_text("Swap Width / Height (Portrait / Landscape)")
                                .clicked()
                            {
                                std::mem::swap(&mut self.custom_w_mm, &mut self.custom_h_mm);
                            }
                            if ui.button("Create").clicked() {
                                let name = if self.custom_name.trim().is_empty() {
                                    "Untitled-1".to_string()
                                } else {
                                    self.custom_name.trim().to_string()
                                };
                                action = WelcomeAction::CreateNew {
                                    name,
                                    width_mm: self.custom_w_mm,
                                    height_mm: self.custom_h_mm,
                                };
                            }
                        });
                    });

                    ui.add_space(14.0);

                    // RIGHT COLUMN: Quick Actions & Recent Files
                    ui.vertical(|ui| {
                        ui.set_width(240.0);
                        ui.label(egui::RichText::new("Open & Import").strong());
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_sized(Vec2::new(114.0, 26.0), egui::Button::new("Open File..."))
                                .clicked()
                            {
                                action = WelcomeAction::OpenDialog;
                            }
                            if ui
                                .add_sized(
                                    Vec2::new(118.0, 26.0),
                                    egui::Button::new("Import CDR/SVG"),
                                )
                                .clicked()
                            {
                                action = WelcomeAction::ImportAsset;
                            }
                        });

                        ui.add_space(10.0);
                        ui.label(egui::RichText::new("Recent Files").strong());
                        ui.add_space(4.0);

                        egui::Frame::none()
                            .fill(Color32::from_rgb(28, 29, 34))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 58, 66)))
                            .rounding(4.0)
                            .inner_margin(egui::Margin::same(6.0))
                            .show(ui, |ui| {
                                ui.set_min_size(Vec2::new(224.0, 260.0));
                                if recent_files.is_empty() {
                                    ui.label(
                                        egui::RichText::new(
                                            "No recent projects yet.\nSaved .vdek files will appear here.",
                                        )
                                        .weak()
                                        .small(),
                                    );
                                } else {
                                    egui::ScrollArea::vertical().max_height(255.0).show(ui, |ui| {
                                        for p in recent_files {
                                            let fname = p
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("Untitled.vdek");
                                            let resp = ui
                                                .add(
                                                    egui::Button::new(fname)
                                                        .min_size(Vec2::new(212.0, 24.0)),
                                                )
                                                .on_hover_text(p.to_string_lossy().as_ref());
                                            if resp.clicked() {
                                                action = WelcomeAction::OpenRecent(p.clone());
                                            }
                                            ui.add_space(2.0);
                                        }
                                    });
                                }
                            });
                    });
                });
            });

        if !keep_open || !matches!(action, WelcomeAction::None | WelcomeAction::DiscardAutosave) {
            self.open = false;
        }
        action
    }
}

fn draw_preset_card(ui: &mut egui::Ui, preset: &DocumentPreset) -> egui::Response {
    let card_size = Vec2::new(118.0, 112.0);
    let (rect, response) = ui.allocate_exact_size(card_size, Sense::click());

    let bg = if response.hovered() {
        Color32::from_rgb(52, 56, 66)
    } else {
        Color32::from_rgb(36, 38, 44)
    };
    let border = if response.hovered() {
        Color32::from_rgb(76, 175, 80)
    } else {
        Color32::from_rgb(62, 65, 74)
    };

    let p = ui.painter();
    p.rect_filled(rect, 5.0, bg);
    p.rect_stroke(rect, 5.0, Stroke::new(1.0_f32, border));

    // Proportional miniature page preview
    let box_center = Pos2::new(rect.center().x, rect.min.y + 34.0);
    let max_w = 46.0_f32;
    let max_h = 42.0_f32;
    let aspect = (preset.width_mm / preset.height_mm.max(1.0)) as f32;
    let (pw, ph) = if aspect >= max_w / max_h {
        (max_w, (max_w / aspect).max(12.0))
    } else {
        ((max_h * aspect).max(12.0), max_h)
    };
    let page_rect = Rect::from_center_size(box_center, Vec2::new(pw, ph));
    p.rect_filled(
        page_rect.translate(Vec2::new(2.0, 2.0)),
        1.5,
        Color32::from_rgba_unmultiplied(0, 0, 0, 90),
    );
    p.rect_filled(page_rect, 1.5, Color32::from_rgb(240, 242, 246));
    p.rect_stroke(
        page_rect,
        1.5,
        Stroke::new(1.0_f32, Color32::from_rgb(120, 125, 136)),
    );

    // Category tag inside miniature
    p.text(
        page_rect.center(),
        egui::Align2::CENTER_CENTER,
        preset.category,
        egui::FontId::proportional(8.5),
        Color32::from_rgb(80, 86, 98),
    );

    // Title & dimensions
    p.text(
        Pos2::new(rect.center().x, rect.min.y + 74.0),
        egui::Align2::CENTER_CENTER,
        preset.title,
        egui::FontId::proportional(11.5),
        Color32::from_rgb(235, 238, 244),
    );
    p.text(
        Pos2::new(rect.center().x, rect.min.y + 92.0),
        egui::Align2::CENTER_CENTER,
        preset.subtitle,
        egui::FontId::proportional(9.5),
        Color32::from_rgb(155, 160, 172),
    );

    response
}
