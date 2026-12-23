use std::path::PathBuf;

use egui_dock::TabViewer;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use vector_core::{
    align_objects, apply_bitmap_effect, apply_envelope_preset, apply_transform_repeat,
    break_block_shadow_apart, break_contour_apart, collect_document_colors, distribute_objects,
    ensure_envelope, extract_powerclip, shift_document_color_harmony, trace_bitmap_object, AlignMode,
    ArrowheadStyle, BitmapAdjustOp, BlockShadow, Color, ContourCorner, ContourDirection,
    ContourEffect, CornerStyle, DistributeMode, Document, DropShadow, EllipseMode, EnvelopePreset,
    FillStyle, FontEngine, FountainFill, FountainKind, FountainTransparency, History, Layer,
    LineCap, LineJoin, MeshFill, Node, PatternFill, PatternKind, ShapeKind, StrokeStyle, Style,
    SubPath, TextAlign, TraceMode, TransformRepeatOp, VectorObject, VectorPath,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectStylePreset {
    pub name: String,
    pub style: Style,
}

fn styles_file_path() -> PathBuf {
    symbols_file_path().with_file_name("styles.json")
}

fn default_object_styles() -> Vec<ObjectStylePreset> {
    let mut cut_line = Style::default();
    cut_line.fill = None;
    cut_line.stroke = Some(StrokeStyle::solid(Color::RED, 0.1));

    let mut promo_red = Style::default();
    promo_red.fill = Some(FillStyle::Solid(Color::rgb(229, 57, 53)));
    promo_red.stroke = Some(StrokeStyle::solid(Color::WHITE, 0.6));

    let mut gold_badge = Style::default();
    gold_badge.fill = Some(FillStyle::Fountain(FountainFill {
        kind: FountainKind::Linear,
        start_color: Color::rgb(255, 224, 102),
        end_color: Color::rgb(212, 148, 22),
        angle_deg: 45.0,
        start_pt: None,
        end_pt: None,
        stops: Vec::new(),
    }));
    gold_badge.stroke = Some(StrokeStyle::solid(Color::rgb(138, 90, 10), 0.5));

    let mut fold_line = Style::default();
    fold_line.fill = None;
    let mut fs = StrokeStyle::solid(Color::rgb(0, 150, 214), 0.3);
    fs.dash_pattern = vec![3.0, 2.0];
    fold_line.stroke = Some(fs);

    let mut soft_card = Style::default();
    soft_card.fill = Some(FillStyle::Solid(Color::WHITE));
    soft_card.stroke = Some(StrokeStyle::solid(Color::rgb(210, 215, 224), 0.3));
    soft_card.shadow = Some(DropShadow {
        color: Color::rgba(0, 0, 0, 95),
        offset_x_mm: 2.5,
        offset_y_mm: 3.0,
        blur_mm: 3.5,
    });

    vec![
        ObjectStylePreset { name: "Cutting Line (0.1mm Red)".to_string(), style: cut_line },
        ObjectStylePreset { name: "Promo Red Badge".to_string(), style: promo_red },
        ObjectStylePreset { name: "Gold Gradient Badge".to_string(), style: gold_badge },
        ObjectStylePreset { name: "Dashed Fold Line".to_string(), style: fold_line },
        ObjectStylePreset { name: "Soft Shadow Card".to_string(), style: soft_card },
    ]
}

fn load_object_styles() -> Vec<ObjectStylePreset> {
    if let Ok(raw) = std::fs::read_to_string(styles_file_path()) {
        if let Ok(list) = serde_json::from_str::<Vec<ObjectStylePreset>>(&raw) {
            if !list.is_empty() {
                return list;
            }
        }
    }
    default_object_styles()
}

fn save_object_styles(list: &[ObjectStylePreset]) {
    if let Ok(json) = serde_json::to_string_pretty(list) {
        let _ = std::fs::write(styles_file_path(), json);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolEntry {
    pub name: String,
    pub object: VectorObject,
}

fn symbols_file_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|h| h.join("Library").join("Application Support").join("Vector Dekorin"));
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|a| a.join("Vector Dekorin"));
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|h| h.join(".config").join("vector-dekorin"));
    let dir = base.unwrap_or_else(|| std::env::temp_dir().join("vector_dekorin"));
    let _ = std::fs::create_dir_all(&dir);
    dir.join("symbols.json")
}

fn default_symbols() -> Vec<SymbolEntry> {
    let mut badge = VectorObject::new(
        "Promo Star",
        ShapeKind::Polygon {
            width: 36.0,
            height: 36.0,
            sides: 12,
            inner_ratio: 0.78,
        },
        0.0,
        0.0,
    );
    badge.style.fill = Some(FillStyle::Solid(Color::rgb(255, 200, 0)));

    let mut pill = VectorObject::new(
        "Rounded Badge",
        ShapeKind::Rectangle {
            width: 50.0,
            height: 18.0,
            corner_radius: 9.0,
            corner_style: CornerStyle::Round,
        },
        0.0,
        0.0,
    );
    pill.style.fill = Some(FillStyle::Solid(Color::rgb(0, 174, 239)));

    let arrow_vp = VectorPath {
        subpaths: vec![SubPath {
            nodes: vec![
                Node::corner(-20.0, -5.0),
                Node::corner(6.0, -5.0),
                Node::corner(6.0, -12.0),
                Node::corner(20.0, 0.0),
                Node::corner(6.0, 12.0),
                Node::corner(6.0, 5.0),
                Node::corner(-20.0, 5.0),
            ],
            closed: true,
        }],
    };
    let mut arrow = VectorObject::new("Arrow Right", ShapeKind::Path(arrow_vp), 0.0, 0.0);
    arrow.style.fill = Some(FillStyle::Solid(Color::rgb(76, 175, 80)));

    vec![
        SymbolEntry {
            name: "Promo Star (12pt)".to_string(),
            object: badge,
        },
        SymbolEntry {
            name: "Rounded Badge".to_string(),
            object: pill,
        },
        SymbolEntry {
            name: "Arrow Right".to_string(),
            object: arrow,
        },
    ]
}

fn load_symbols() -> Vec<SymbolEntry> {
    if let Ok(text) = std::fs::read_to_string(symbols_file_path()) {
        if let Ok(list) = serde_json::from_str::<Vec<SymbolEntry>>(&text) {
            if !list.is_empty() {
                return list;
            }
        }
    }
    default_symbols()
}

fn save_symbols(list: &[SymbolEntry]) {
    if let Ok(json) = serde_json::to_string_pretty(list) {
        let _ = std::fs::write(symbols_file_path(), json);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformTabMode {
    Position,
    Rotate,
    Scale,
    Grid,
}

pub struct TransformDockerState {
    pub mode: TransformTabMode,
    pub dx_mm: f64,
    pub dy_mm: f64,
    pub pos_copies: usize,
    pub angle_deg: f64,
    pub pivot_dx_mm: f64,
    pub pivot_dy_mm: f64,
    pub rot_copies: usize,
    pub scale_x_pct: f64,
    pub scale_y_pct: f64,
    pub scale_copies: usize,
    pub grid_cols: usize,
    pub grid_rows: usize,
    pub grid_gap_x_mm: f64,
    pub grid_gap_y_mm: f64,
    pub blend_steps: usize,
    pub warp_preset: EnvelopePreset,
    pub warp_strength_pct: f64,
    pub renaming_layer: Option<(usize, String)>,
    pub renaming_object: Option<(Uuid, String)>,
    pub symbols: Vec<SymbolEntry>,
    pub new_symbol_name: String,
    pub bmp_brightness: f32,
    pub bmp_contrast: f32,
    pub bmp_saturation: f32,
    pub bmp_blur_radius: usize,
    pub pending_enter_powerclip: Option<Uuid>,
    pub harmony_hue_deg: f32,
    pub harmony_sat_pct: f32,
    pub harmony_light_pct: f32,
    pub harmony_base_doc: Option<Document>,
    pub object_styles: Vec<ObjectStylePreset>,
    pub new_style_name: String,
    pub object_search: String,
}

impl Default for TransformDockerState {
    fn default() -> Self {
        Self {
            mode: TransformTabMode::Position,
            dx_mm: 20.0,
            dy_mm: 0.0,
            pos_copies: 3,
            angle_deg: 30.0,
            pivot_dx_mm: 0.0,
            pivot_dy_mm: 30.0,
            rot_copies: 11,
            scale_x_pct: 90.0,
            scale_y_pct: 90.0,
            scale_copies: 3,
            grid_cols: 4,
            grid_rows: 3,
            grid_gap_x_mm: 5.0,
            grid_gap_y_mm: 5.0,
            blend_steps: 6,
            warp_preset: EnvelopePreset::ArcUp,
            warp_strength_pct: 55.0,
            renaming_layer: None,
            renaming_object: None,
            symbols: load_symbols(),
            new_symbol_name: String::new(),
            bmp_brightness: 0.0,
            bmp_contrast: 0.0,
            bmp_saturation: 0.0,
            bmp_blur_radius: 3,
            pending_enter_powerclip: None,
            harmony_hue_deg: 0.0,
            harmony_sat_pct: 0.0,
            harmony_light_pct: 0.0,
            harmony_base_doc: None,
            object_styles: load_object_styles(),
            new_style_name: String::new(),
            object_search: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockerTab {
    ObjectManager,
    Properties,
    AlignDistribute,
    Transformations,
    Symbols,
    ColorHarmony,
    Styles,
    History,
}

pub struct DockerContext<'a> {
    pub doc: &'a mut Document,
    pub history: &'a mut History,
    pub selected_ids: &'a mut Vec<Uuid>,
    pub fonts: &'a FontEngine,
    pub contour_dir: &'a mut ContourDirection,
    pub contour_steps: &'a mut usize,
    pub contour_offset_mm: &'a mut f64,
    pub font_preview_backup: &'a mut Option<(&'static str, Uuid, String)>,
    pub font_search: &'a mut String,
    pub transform_state: &'a mut TransformDockerState,
}

impl<'a> TabViewer for DockerContext<'a> {
    type Tab = DockerTab;

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        match tab {
            DockerTab::ObjectManager => "Object Manager".into(),
            DockerTab::Properties => "Object Properties".into(),
            DockerTab::AlignDistribute => "Align & Distribute".into(),
            DockerTab::Transformations => "Transformations".into(),
            DockerTab::Symbols => "Symbols".into(),
            DockerTab::ColorHarmony => "Color Harmony".into(),
            DockerTab::Styles => "Object Styles".into(),
            DockerTab::History => "History".into(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            DockerTab::ObjectManager => self.draw_object_manager(ui),
            DockerTab::Properties => self.draw_properties(ui),
            DockerTab::AlignDistribute => self.draw_align_distribute(ui),
            DockerTab::Transformations => self.draw_transformations(ui),
            DockerTab::Symbols => self.draw_symbols(ui),
            DockerTab::ColorHarmony => self.draw_color_harmony(ui),
            DockerTab::Styles => self.draw_object_styles(ui),
            DockerTab::History => self.draw_history_docker(ui),
        }
    }
}

impl<'a> DockerContext<'a> {
    fn draw_object_manager(&mut self, ui: &mut egui::Ui) {
        let page_name = self.doc.active_page().name.clone();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(page_name).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("+ Layer")
                    .on_hover_text("Add a new Layer on the active page")
                    .clicked()
                {
                    let prev = self.doc.clone();
                    let next_num = self.doc.active_page().layers.len() + 1;
                    self.doc
                        .active_page_mut()
                        .layers
                        .push(Layer::new(format!("Layer {}", next_num)));
                    self.doc.active_layer_index = self.doc.active_page().layers.len() - 1;
                    self.history.push_snapshot("Add Layer", prev);
                }
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.transform_state.object_search)
                    .hint_text("Search objects...")
                    .desired_width(155.0),
            );
            if !self.transform_state.object_search.is_empty() && ui.small_button("x").clicked() {
                self.transform_state.object_search.clear();
            }
        });
        let search_needle = self.transform_state.object_search.trim().to_lowercase();

        let mut toggle_layer_vis: Option<usize> = None;
        let mut toggle_layer_lock: Option<usize> = None;
        let mut set_active_layer: Option<usize> = None;
        let mut move_layer_up: Option<usize> = None;
        let mut move_layer_down: Option<usize> = None;
        let mut delete_layer: Option<usize> = None;
        let mut commit_layer_rename: Option<(usize, String)> = None;

        let mut toggle_visible: Option<(usize, usize)> = None;
        let mut toggle_lock: Option<(usize, usize)> = None;
        let mut select_obj: Option<(Uuid, bool)> = None;
        let mut move_obj_up: Option<(usize, usize)> = None;
        let mut move_obj_down: Option<(usize, usize)> = None;
        let mut move_obj_to_active_layer: Option<(usize, usize)> = None;
        let mut commit_obj_rename: Option<(Uuid, String)> = None;

        let shift = ui.input(|i| i.modifiers.shift);
        let active_layer_idx = self
            .doc
            .active_layer_index
            .min(self.doc.active_page().layers.len().saturating_sub(1));
        let layer_count = self.doc.active_page().layers.len();

        egui::ScrollArea::vertical().show(ui, |ui| {
            let layers = &self.doc.active_page().layers;
            // Render layers top-to-bottom (frontmost layer on top, CorelDRAW style)
            for (li, layer) in layers.iter().enumerate().rev() {
                let is_active_layer = li == active_layer_idx;
                ui.horizontal(|ui| {
                    let lvis = if layer.visible { "V" } else { "-" };
                    if ui
                        .small_button(lvis)
                        .on_hover_text("Toggle Layer Visibility")
                        .clicked()
                    {
                        toggle_layer_vis = Some(li);
                    }
                    let llock = if layer.locked { "L" } else { " " };
                    if ui
                        .small_button(llock)
                        .on_hover_text("Toggle Layer Lock")
                        .clicked()
                    {
                        toggle_layer_lock = Some(li);
                    }

                    let editing_this_layer = matches!(
                        self.transform_state.renaming_layer,
                        Some((idx, _)) if idx == li
                    );
                    if editing_this_layer {
                        if let Some((_, ref mut buf)) = self.transform_state.renaming_layer {
                            let resp = ui.add(
                                egui::TextEdit::singleline(buf).desired_width(110.0),
                            );
                            if resp.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                commit_layer_rename = Some((li, buf.clone()));
                            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                self.transform_state.renaming_layer = None;
                            }
                        }
                    } else {
                        let text = if is_active_layer {
                            egui::RichText::new(&layer.name)
                                .small()
                                .strong()
                                .color(egui::Color32::from_rgb(76, 175, 80))
                        } else {
                            egui::RichText::new(&layer.name).small().strong()
                        };
                        let resp = ui
                            .selectable_label(is_active_layer, text)
                            .on_hover_text("Click to set active layer | Double-click to rename");
                        if resp.double_clicked() {
                            self.transform_state.renaming_layer = Some((li, layer.name.clone()));
                        } else if resp.clicked() {
                            set_active_layer = Some(li);
                        }
                    }

                    if layer_count > 1 {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("X").on_hover_text("Delete Layer").clicked() {
                                delete_layer = Some(li);
                            }
                            if li > 0
                                && ui
                                    .small_button("v")
                                    .on_hover_text("Move Layer Down")
                                    .clicked()
                            {
                                move_layer_down = Some(li);
                            }
                            if li + 1 < layer_count
                                && ui
                                    .small_button("^")
                                    .on_hover_text("Move Layer Up")
                                    .clicked()
                            {
                                move_layer_up = Some(li);
                            }
                        });
                    }
                });

                if layer.objects.is_empty() {
                    ui.label(egui::RichText::new("    (empty)").weak().small());
                }
                let obj_count = layer.objects.len();
                for (oi, obj) in layer.objects.iter().enumerate().rev() {
                    if !search_needle.is_empty()
                        && !obj.name.to_lowercase().contains(&search_needle)
                    {
                        continue;
                    }
                    let is_selected = self.selected_ids.contains(&obj.id);
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        let vis_icon = if obj.visible { "V" } else { "-" };
                        if ui
                            .small_button(vis_icon)
                            .on_hover_text("Toggle Visibility")
                            .clicked()
                        {
                            toggle_visible = Some((li, oi));
                        }
                        let lock_icon = if obj.locked { "L" } else { " " };
                        if ui
                            .small_button(lock_icon)
                            .on_hover_text("Toggle Lock")
                            .clicked()
                        {
                            toggle_lock = Some((li, oi));
                        }
                        let kind_tag = match obj.shape {
                            ShapeKind::Rectangle { .. } => "[Rect]",
                            ShapeKind::Ellipse { .. } => "[Ell]",
                            ShapeKind::Polygon { .. } => "[Poly]",
                            ShapeKind::Path(_) => "[Path]",
                            ShapeKind::Group(_) => "[Grp]",
                            ShapeKind::Text(_) => "[Txt]",
                            ShapeKind::Bitmap(_) => "[Img]",
                        };
                        let pc_badge = if obj.powerclip_contents.is_empty() {
                            String::new()
                        } else {
                            format!(" [PC:{}]", obj.powerclip_contents.len())
                        };

                        let editing_this_obj = matches!(
                            self.transform_state.renaming_object,
                            Some((oid, _)) if oid == obj.id
                        );
                        if editing_this_obj {
                            if let Some((_, ref mut buf)) = self.transform_state.renaming_object {
                                let resp = ui.add(
                                    egui::TextEdit::singleline(buf).desired_width(110.0),
                                );
                                if resp.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    commit_obj_rename = Some((obj.id, buf.clone()));
                                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                    self.transform_state.renaming_object = None;
                                }
                            }
                        } else {
                            let resp = ui
                                .selectable_label(
                                    is_selected,
                                    format!("{} {}{}", kind_tag, obj.name, pc_badge),
                                )
                                .on_hover_text("Click to select | Double-click to rename");
                            if resp.double_clicked() {
                                self.transform_state.renaming_object =
                                    Some((obj.id, obj.name.clone()));
                            } else if resp.clicked() {
                                select_obj = Some((obj.id, shift));
                            }
                        }

                        if is_selected {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if li != active_layer_idx
                                    && ui
                                        .small_button("->")
                                        .on_hover_text("Move Object to Active Layer")
                                        .clicked()
                                {
                                    move_obj_to_active_layer = Some((li, oi));
                                }
                                if oi > 0
                                    && ui
                                        .small_button("v")
                                        .on_hover_text("Send Backward One")
                                        .clicked()
                                {
                                    move_obj_down = Some((li, oi));
                                }
                                if oi + 1 < obj_count
                                    && ui
                                        .small_button("^")
                                        .on_hover_text("Bring Forward One")
                                        .clicked()
                                {
                                    move_obj_up = Some((li, oi));
                                }
                            });
                        }
                    });
                }
                ui.add_space(4.0);
            }
        });

        // Apply Layer actions
        if let Some(li) = set_active_layer {
            self.doc.active_layer_index = li;
        }
        if let Some(li) = toggle_layer_vis {
            let prev = self.doc.clone();
            let l = &mut self.doc.active_page_mut().layers[li];
            l.visible = !l.visible;
            self.history.push_snapshot("Toggle Layer Visibility", prev);
        }
        if let Some(li) = toggle_layer_lock {
            let prev = self.doc.clone();
            let l = &mut self.doc.active_page_mut().layers[li];
            l.locked = !l.locked;
            self.history.push_snapshot("Toggle Layer Lock", prev);
        }
        if let Some((li, new_name)) = commit_layer_rename {
            self.transform_state.renaming_layer = None;
            let trimmed = new_name.trim();
            if !trimmed.is_empty() && self.doc.active_page().layers[li].name != trimmed {
                let prev = self.doc.clone();
                self.doc.active_page_mut().layers[li].name = trimmed.to_string();
                self.history.push_snapshot("Rename Layer", prev);
            }
        }
        if let Some(li) = move_layer_up {
            if li + 1 < self.doc.active_page().layers.len() {
                let prev = self.doc.clone();
                self.doc.active_page_mut().layers.swap(li, li + 1);
                if self.doc.active_layer_index == li {
                    self.doc.active_layer_index = li + 1;
                } else if self.doc.active_layer_index == li + 1 {
                    self.doc.active_layer_index = li;
                }
                self.history.push_snapshot("Reorder Layer", prev);
            }
        }
        if let Some(li) = move_layer_down {
            if li > 0 {
                let prev = self.doc.clone();
                self.doc.active_page_mut().layers.swap(li, li - 1);
                if self.doc.active_layer_index == li {
                    self.doc.active_layer_index = li - 1;
                } else if self.doc.active_layer_index == li - 1 {
                    self.doc.active_layer_index = li;
                }
                self.history.push_snapshot("Reorder Layer", prev);
            }
        }
        if let Some(li) = delete_layer {
            if self.doc.active_page().layers.len() > 1 {
                let prev = self.doc.clone();
                self.doc.active_page_mut().layers.remove(li);
                let max_idx = self.doc.active_page().layers.len() - 1;
                self.doc.active_layer_index = self.doc.active_layer_index.min(max_idx);
                self.selected_ids.clear();
                self.history.push_snapshot("Delete Layer", prev);
            }
        }

        // Apply Object actions
        if let Some((li, oi)) = toggle_visible {
            let prev = self.doc.clone();
            let obj = &mut self.doc.active_page_mut().layers[li].objects[oi];
            obj.visible = !obj.visible;
            self.history.push_snapshot("Toggle Visibility", prev);
        }
        if let Some((li, oi)) = toggle_lock {
            let prev = self.doc.clone();
            let obj = &mut self.doc.active_page_mut().layers[li].objects[oi];
            obj.locked = !obj.locked;
            self.history.push_snapshot("Toggle Lock", prev);
        }
        if let Some((oid, new_name)) = commit_obj_rename {
            self.transform_state.renaming_object = None;
            let trimmed = new_name.trim();
            if !trimmed.is_empty() {
                if let Some(obj) = self.doc.find_object(oid) {
                    if obj.name != trimmed {
                        let prev = self.doc.clone();
                        if let Some(t) = self.doc.find_object_mut(oid) {
                            t.name = trimmed.to_string();
                        }
                        self.history.push_snapshot("Rename Object", prev);
                    }
                }
            }
        }
        if let Some((li, oi)) = move_obj_up {
            let len = self.doc.active_page().layers[li].objects.len();
            if oi + 1 < len {
                let prev = self.doc.clone();
                self.doc.active_page_mut().layers[li].objects.swap(oi, oi + 1);
                self.history.push_snapshot("Bring Forward One", prev);
            }
        }
        if let Some((li, oi)) = move_obj_down {
            if oi > 0 {
                let prev = self.doc.clone();
                self.doc.active_page_mut().layers[li].objects.swap(oi, oi - 1);
                self.history.push_snapshot("Send Backward One", prev);
            }
        }
        if let Some((li, oi)) = move_obj_to_active_layer {
            let target_li = self
                .doc
                .active_layer_index
                .min(self.doc.active_page().layers.len().saturating_sub(1));
            if li != target_li && oi < self.doc.active_page().layers[li].objects.len() {
                let prev = self.doc.clone();
                let obj = self.doc.active_page_mut().layers[li].objects.remove(oi);
                self.doc.active_page_mut().layers[target_li].objects.push(obj);
                self.history.push_snapshot("Move Object to Layer", prev);
            }
        }
        if let Some((id, is_shift)) = select_obj {
            if is_shift {
                if let Some(pos) = self.selected_ids.iter().position(|&x| x == id) {
                    self.selected_ids.remove(pos);
                } else {
                    self.selected_ids.push(id);
                }
            } else {
                *self.selected_ids = vec![id];
            }
        }
    }

    fn draw_properties(&mut self, ui: &mut egui::Ui) {
        let Some(&id) = self.selected_ids.last() else {
            ui.label(egui::RichText::new("Select an object to view its properties.").weak());
            return;
        };

        let Some(obj) = self.doc.find_object(id).cloned() else {
            return;
        };

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(egui::RichText::new(&obj.name).strong());
            ui.separator();

            // Text properties
            if let ShapeKind::Text(mut td) = obj.shape.clone() {
                ui.label(egui::RichText::new("Typography (F8)").strong());
                let mut changed = false;
                ui.label("Text:");
                if ui.text_edit_multiline(&mut td.content).changed() {
                    changed = true;
                }
                ui.horizontal(|ui| {
                    ui.label("Font:");
                    let mut hovered_font: Option<String> = None;
                    let mut clicked_font: Option<String> = None;
                    let combo_resp = egui::ComboBox::from_id_salt("font_family_combo")
                        .selected_text(&td.font_family)
                        .show_ui(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(self.font_search)
                                        .hint_text("Search font...")
                                        .desired_width(140.0),
                                );
                                if !self.font_search.is_empty() && ui.small_button("X").clicked() {
                                    self.font_search.clear();
                                }
                            });
                            ui.separator();
                            let q = self.font_search.trim().to_lowercase();
                            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                                let mut any = false;
                                for fam in self.fonts.families() {
                                    if !q.is_empty() && !fam.to_lowercase().contains(&q) {
                                        continue;
                                    }
                                    any = true;
                                    let resp = ui.selectable_label(&td.font_family == fam, fam);
                                    if resp.clicked() {
                                        clicked_font = Some(fam.clone());
                                    } else if resp.hovered() {
                                        hovered_font = Some(fam.clone());
                                    }
                                }
                                if !any {
                                    ui.label(egui::RichText::new("No matching font").weak().small());
                                }
                            });
                        });

                    if let Some(fam) = clicked_font {
                        let mut prev = self.doc.clone();
                        if let Some((_, bid, bfont)) = self.font_preview_backup.take() {
                            if bid == id {
                                if let Some(po) = prev.find_object_mut(id) {
                                    if let ShapeKind::Text(ref mut ptd) = po.shape {
                                        ptd.font_family = bfont;
                                    }
                                }
                            }
                        }
                        td.font_family = fam;
                        if let Some(t) = self.doc.find_object_mut(id) {
                            t.shape = ShapeKind::Text(td.clone());
                        }
                        self.history.push_snapshot("Change Font", prev);
                    } else if let Some(fam) = hovered_font {
                        if self.font_preview_backup.is_none() {
                            *self.font_preview_backup =
                                Some(("docker", id, td.font_family.clone()));
                        }
                        if td.font_family != fam {
                            td.font_family = fam;
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.shape = ShapeKind::Text(td.clone());
                            }
                        }
                    } else if combo_resp.inner.is_none() {
                        if matches!(self.font_preview_backup, Some(("docker", _, _))) {
                            if let Some((_, bid, bfont)) = self.font_preview_backup.take() {
                                if let Some(t) = self.doc.find_object_mut(bid) {
                                    if let ShapeKind::Text(ref mut ttd) = t.shape {
                                        ttd.font_family = bfont;
                                    }
                                }
                            }
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Size (mm):");
                    if ui
                        .add(egui::DragValue::new(&mut td.font_size_mm).speed(0.5).range(2.0..=200.0))
                        .changed()
                    {
                        changed = true;
                    }
                    if ui.toggle_value(&mut td.bold, "B").changed() {
                        changed = true;
                    }
                    if ui.toggle_value(&mut td.italic, "I").changed() {
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Align:");
                    if ui.selectable_label(td.align == TextAlign::Left, "Left").clicked() {
                        td.align = TextAlign::Left;
                        changed = true;
                    }
                    if ui.selectable_label(td.align == TextAlign::Center, "Center").clicked() {
                        td.align = TextAlign::Center;
                        changed = true;
                    }
                    if ui.selectable_label(td.align == TextAlign::Right, "Right").clicked() {
                        td.align = TextAlign::Right;
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Line:");
                    if ui
                        .add(
                            egui::DragValue::new(&mut td.line_height)
                                .speed(0.05)
                                .range(0.6..=3.0),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    ui.label("Track:");
                    if ui
                        .add(
                            egui::DragValue::new(&mut td.letter_spacing_mm)
                                .speed(0.1)
                                .range(-5.0..=20.0)
                                .suffix(" mm"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Case:");
                    if ui.small_button("UPPER").clicked() {
                        td.content = td.content.to_uppercase();
                        changed = true;
                    }
                    if ui.small_button("lower").clicked() {
                        td.content = td.content.to_lowercase();
                        changed = true;
                    }
                    if ui.small_button("Title").clicked() {
                        td.content = to_title_case(&td.content);
                        changed = true;
                    }
                    if ui
                        .small_button("Bullets")
                        .on_hover_text("Toggle bullet list (•) on every line")
                        .clicked()
                    {
                        let lines: Vec<&str> = td.content.lines().collect();
                        let all_bulleted = !lines.is_empty()
                            && lines.iter().all(|l| l.trim_start().starts_with("• ") || l.trim_start().starts_with("- "));
                        let next_lines: Vec<String> = lines
                            .into_iter()
                            .map(|l| {
                                if all_bulleted {
                                    l.trim_start()
                                        .strip_prefix("• ")
                                        .or_else(|| l.trim_start().strip_prefix("- "))
                                        .unwrap_or(l)
                                        .to_string()
                                } else {
                                    format!("• {}", l.trim_start())
                                }
                            })
                            .collect();
                        td.content = next_lines.join("\n");
                        changed = true;
                    }
                });
                let mut is_para = td.frame_width_mm.is_some();
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut is_para, "Paragraph Wrap").changed() {
                        td.frame_width_mm = if is_para { Some(80.0) } else { None };
                        changed = true;
                    }
                    if let Some(ref mut fw) = td.frame_width_mm {
                        if ui
                            .add(
                                egui::DragValue::new(fw)
                                    .speed(0.5)
                                    .range(10.0..=500.0)
                                    .prefix("W:")
                                    .suffix(" mm"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                    }
                });
                if let Some(ref mut top) = td.on_path {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Text on Path (Live)").small().strong());
                    let mut off_pct = top.offset_ratio * 100.0;
                    ui.horizontal(|ui| {
                        ui.label("Offset:");
                        if ui
                            .add(egui::DragValue::new(&mut off_pct).speed(0.5).range(0.0..=100.0).suffix("%"))
                            .changed()
                        {
                            top.offset_ratio = off_pct / 100.0;
                            changed = true;
                        }
                        ui.label("Dist:");
                        if ui
                            .add(egui::DragValue::new(&mut top.distance_mm).speed(0.2).range(-50.0..=50.0).suffix(" mm"))
                            .changed()
                        {
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Spacing:");
                        if ui
                            .add(egui::DragValue::new(&mut top.letter_spacing_mm).speed(0.1).range(-5.0..=20.0).suffix(" mm"))
                            .changed()
                        {
                            changed = true;
                        }
                        if ui.toggle_value(&mut top.flip_side, "Flip").changed() {
                            changed = true;
                        }
                    });
                    if ui.button("Detach from Path (Ctrl+K)").clicked() {
                        td.on_path = None;
                        changed = true;
                    }
                }
                if changed {
                    let prev = self.doc.clone();
                    if let Some(target) = self.doc.find_object_mut(id) {
                        target.shape = ShapeKind::Text(td);
                    }
                    self.history.push_snapshot("Edit Text", prev);
                }
                ui.separator();
            }

            // Fill & Fountain Fill
            ui.label(egui::RichText::new("Fill").strong());
            ui.horizontal(|ui| {
                let is_none = obj.style.fill.is_none();
                let is_solid = matches!(obj.style.fill, Some(FillStyle::Solid(_)));
                let is_linear = matches!(
                    obj.style.fill,
                    Some(FillStyle::Fountain(FountainFill {
                        kind: FountainKind::Linear,
                        ..
                    }))
                );
                let is_radial = matches!(
                    obj.style.fill,
                    Some(FillStyle::Fountain(FountainFill {
                        kind: FountainKind::Radial,
                        ..
                    }))
                );
                let is_pattern = matches!(obj.style.fill, Some(FillStyle::Pattern(_)));
                let is_mesh = matches!(obj.style.fill, Some(FillStyle::Mesh(_)));

                if ui.selectable_label(is_none, "None").clicked() && !is_none {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        t.style.fill = None;
                    }
                    self.history.push_snapshot("No Fill", prev);
                }
                if ui.selectable_label(is_solid, "Solid").clicked() && !is_solid {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        t.style.fill = Some(FillStyle::Solid(Color::BLUE));
                    }
                    self.history.push_snapshot("Solid Fill", prev);
                }
                if ui.selectable_label(is_linear, "Linear").clicked() && !is_linear {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        let start = t.style.solid_color().unwrap_or(Color::BLUE);
                        t.style.fill = Some(FillStyle::Fountain(FountainFill {
                            kind: FountainKind::Linear,
                            start_color: start,
                            end_color: Color::WHITE,
                            angle_deg: 0.0,
                            start_pt: None,
                            end_pt: None,
                            stops: Vec::new(),
                        }));
                    }
                    self.history.push_snapshot("Linear Fountain Fill", prev);
                }
                if ui.selectable_label(is_radial, "Radial").clicked() && !is_radial {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        let start = t.style.solid_color().unwrap_or(Color::YELLOW);
                        t.style.fill = Some(FillStyle::Fountain(FountainFill {
                            kind: FountainKind::Radial,
                            start_color: start,
                            end_color: Color::RED,
                            angle_deg: 0.0,
                            start_pt: None,
                            end_pt: None,
                            stops: Vec::new(),
                        }));
                    }
                    self.history.push_snapshot("Radial Fountain Fill", prev);
                }
                if ui.selectable_label(is_pattern, "Pattern").clicked() && !is_pattern {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        let fg = t.style.solid_color().unwrap_or(Color::rgb(0, 114, 188));
                        t.style.fill = Some(FillStyle::Pattern(PatternFill {
                            foreground: fg,
                            ..PatternFill::default()
                        }));
                    }
                    self.history.push_snapshot("Pattern Fill", prev);
                }
                if ui.selectable_label(is_mesh, "Mesh").clicked() && !is_mesh {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        let tl = t.style.solid_color().unwrap_or(Color::rgb(0, 174, 239));
                        t.style.fill = Some(FillStyle::Mesh(MeshFill {
                            top_left: tl,
                            ..MeshFill::default()
                        }));
                    }
                    self.history.push_snapshot("Mesh Fill", prev);
                }
            });

            if let Some(FillStyle::Solid(c)) = obj.style.fill {
                let (mut cc, mut cm, mut cy, mut ck) = c.to_cmyk();
                let mut c_pct = (cc * 100.0).round();
                let mut m_pct = (cm * 100.0).round();
                let mut y_pct = (cy * 100.0).round();
                let mut k_pct = (ck * 100.0).round();
                let mut cmyk_changed = false;
                ui.label(egui::RichText::new(format!("CMYK ({})", c.to_hex())).small().weak());
                ui.horizontal(|ui| {
                    if ui.add(egui::DragValue::new(&mut c_pct).speed(1.0).range(0.0..=100.0).prefix("C:")).changed() {
                        cc = c_pct / 100.0;
                        cmyk_changed = true;
                    }
                    if ui.add(egui::DragValue::new(&mut m_pct).speed(1.0).range(0.0..=100.0).prefix("M:")).changed() {
                        cm = m_pct / 100.0;
                        cmyk_changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    if ui.add(egui::DragValue::new(&mut y_pct).speed(1.0).range(0.0..=100.0).prefix("Y:")).changed() {
                        cy = y_pct / 100.0;
                        cmyk_changed = true;
                    }
                    if ui.add(egui::DragValue::new(&mut k_pct).speed(1.0).range(0.0..=100.0).prefix("K:")).changed() {
                        ck = k_pct / 100.0;
                        cmyk_changed = true;
                    }
                });
                if cmyk_changed {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        t.style.fill = Some(FillStyle::Solid(Color::from_cmyk(cc, cm, cy, ck)));
                    }
                    self.history.push_snapshot("Edit CMYK Fill", prev);
                }
            }

            if let ShapeKind::Bitmap(ref bd) = obj.shape {
                ui.add_space(6.0);
                ui.separator();
                ui.label(
                    egui::RichText::new(format!("Bitmap ({} × {} px)", bd.width_px, bd.height_px))
                        .strong(),
                );
                ui.horizontal(|ui| {
                    if ui.button("Trace Color").clicked() {
                        if let Ok(traced) = trace_bitmap_object(&obj, TraceMode::Color) {
                            let tid = traced.id;
                            let prev = self.doc.clone();
                            for l in &mut self.doc.active_page_mut().layers {
                                l.objects.retain(|o| o.id != id);
                            }
                            self.doc.active_layer_mut().objects.push(traced);
                            self.history.push_snapshot("PowerTRACE Color", prev);
                            *self.selected_ids = vec![tid];
                        }
                    }
                    if ui.button("Trace B&W").clicked() {
                        if let Ok(traced) = trace_bitmap_object(&obj, TraceMode::BlackAndWhite) {
                            let tid = traced.id;
                            let prev = self.doc.clone();
                            for l in &mut self.doc.active_page_mut().layers {
                                l.objects.retain(|o| o.id != id);
                            }
                            self.doc.active_layer_mut().objects.push(traced);
                            self.history.push_snapshot("PowerTRACE B&W", prev);
                            *self.selected_ids = vec![tid];
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Bitmap Effects").small().strong());
                let mut run_bmp_op: Option<(&'static str, BitmapAdjustOp)> = None;
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Grayscale").clicked() {
                        run_bmp_op = Some(("Bitmap Grayscale", BitmapAdjustOp::Grayscale));
                    }
                    if ui.small_button("Sepia").clicked() {
                        run_bmp_op = Some(("Bitmap Sepia", BitmapAdjustOp::Sepia));
                    }
                    if ui.small_button("Invert").clicked() {
                        run_bmp_op = Some(("Bitmap Invert", BitmapAdjustOp::Invert));
                    }
                    if ui.small_button("Blur").clicked() {
                        run_bmp_op = Some((
                            "Bitmap Blur",
                            BitmapAdjustOp::Blur {
                                radius: self.transform_state.bmp_blur_radius,
                            },
                        ));
                    }
                    if ui.small_button("Posterize").clicked() {
                        run_bmp_op = Some((
                            "Bitmap Posterize",
                            BitmapAdjustOp::Posterize { levels: 4 },
                        ));
                    }
                    if ui.small_button("Duotone").clicked() {
                        run_bmp_op = Some((
                            "Bitmap Duotone",
                            BitmapAdjustOp::Duotone {
                                dark: Color::rgb(18, 32, 82),
                                light: Color::rgb(255, 224, 130),
                            },
                        ));
                    }
                    if ui.small_button("Vignette").clicked() {
                        run_bmp_op = Some((
                            "Bitmap Vignette",
                            BitmapAdjustOp::Vignette { strength: 0.65 },
                        ));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Blur px:");
                    ui.add(
                        egui::DragValue::new(&mut self.transform_state.bmp_blur_radius)
                            .range(1..=15),
                    );
                });
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Color Adjustments").small().strong());
                ui.horizontal(|ui| {
                    ui.label("Bright:");
                    ui.add(egui::Slider::new(
                        &mut self.transform_state.bmp_brightness,
                        -100.0..=100.0,
                    ));
                });
                ui.horizontal(|ui| {
                    ui.label("Contr:");
                    ui.add(egui::Slider::new(
                        &mut self.transform_state.bmp_contrast,
                        -100.0..=100.0,
                    ));
                });
                ui.horizontal(|ui| {
                    ui.label("Satur:");
                    ui.add(egui::Slider::new(
                        &mut self.transform_state.bmp_saturation,
                        -100.0..=100.0,
                    ));
                });
                ui.horizontal(|ui| {
                    if ui.small_button("Apply Adjustments").clicked() {
                        run_bmp_op = Some((
                            "Bitmap Color Adjust",
                            BitmapAdjustOp::Adjust {
                                brightness: self.transform_state.bmp_brightness,
                                contrast: self.transform_state.bmp_contrast,
                                saturation: self.transform_state.bmp_saturation,
                            },
                        ));
                    }
                    if ui.small_button("Reset").clicked() {
                        self.transform_state.bmp_brightness = 0.0;
                        self.transform_state.bmp_contrast = 0.0;
                        self.transform_state.bmp_saturation = 0.0;
                    }
                });
                if let Some((label, op)) = run_bmp_op {
                    let prev = self.doc.clone();
                    if let Some(target) = self.doc.find_object_mut(id) {
                        if let ShapeKind::Bitmap(ref mut tbd) = target.shape {
                            apply_bitmap_effect(tbd, op);
                        }
                    }
                    self.history.push_snapshot(label, prev);
                    if matches!(op, BitmapAdjustOp::Adjust { .. }) {
                        self.transform_state.bmp_brightness = 0.0;
                        self.transform_state.bmp_contrast = 0.0;
                        self.transform_state.bmp_saturation = 0.0;
                    }
                }
            }

            if let Some(FillStyle::Fountain(mut ff)) = obj.style.fill.clone() {
                let mut changed = false;
                let mut c1 = [ff.start_color.r, ff.start_color.g, ff.start_color.b];
                let mut c2 = [ff.end_color.r, ff.end_color.g, ff.end_color.b];
                ui.horizontal(|ui| {
                    ui.label("From:");
                    if ui.color_edit_button_srgb(&mut c1).changed() {
                        ff.start_color = Color::rgb(c1[0], c1[1], c1[2]);
                        changed = true;
                    }
                    ui.label("To:");
                    if ui.color_edit_button_srgb(&mut c2).changed() {
                        ff.end_color = Color::rgb(c2[0], c2[1], c2[2]);
                        changed = true;
                    }
                });
                if ff.kind == FountainKind::Linear {
                    ui.horizontal(|ui| {
                        ui.label("Angle:");
                        if ui
                            .add(egui::DragValue::new(&mut ff.angle_deg).speed(2.0).suffix("°"))
                            .changed()
                        {
                            changed = true;
                        }
                    });
                }
                if changed {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        ff.ensure_stops();
                        if let Some(first) = ff.stops.first_mut() {
                            first.color = ff.start_color;
                        }
                        if let Some(last) = ff.stops.last_mut() {
                            last.color = ff.end_color;
                        }
                        t.style.fill = Some(FillStyle::Fountain(ff));
                    }
                    self.history.push_snapshot("Edit Fountain Fill", prev);
                }
            }

            if let Some(FillStyle::Pattern(mut pat)) = obj.style.fill.clone() {
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label("Pattern:");
                    egui::ComboBox::from_id_salt("pattern_kind_combo")
                        .selected_text(pat.kind.label())
                        .width(140.0)
                        .show_ui(ui, |ui| {
                            for pk in PatternKind::ALL {
                                if ui.selectable_value(&mut pat.kind, pk, pk.label()).changed() {
                                    changed = true;
                                }
                            }
                        });
                });
                ui.horizontal(|ui| {
                    let mut fg = [pat.foreground.r, pat.foreground.g, pat.foreground.b];
                    let mut bg = [pat.background.r, pat.background.g, pat.background.b];
                    ui.label("FG:");
                    if ui.color_edit_button_srgb(&mut fg).changed() {
                        pat.foreground = Color::rgba(fg[0], fg[1], fg[2], pat.foreground.a);
                        changed = true;
                    }
                    ui.label("BG:");
                    if ui.color_edit_button_srgb(&mut bg).changed() {
                        pat.background = Color::rgba(bg[0], bg[1], bg[2], pat.background.a);
                        changed = true;
                    }
                    if ui.small_button("Swap").clicked() {
                        std::mem::swap(&mut pat.foreground, &mut pat.background);
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Scale:");
                    if ui
                        .add(egui::Slider::new(&mut pat.scale_mm, 1.5..=40.0).suffix(" mm"))
                        .changed()
                    {
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Angle:");
                    if ui
                        .add(egui::Slider::new(&mut pat.angle_deg, -180.0..=180.0).suffix(" deg"))
                        .changed()
                    {
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Weight:");
                    let mut w_pct = (pat.line_weight * 100.0).round();
                    if ui
                        .add(egui::Slider::new(&mut w_pct, 8.0..=45.0).suffix("%"))
                        .changed()
                    {
                        pat.line_weight = (w_pct / 100.0).clamp(0.08, 0.45);
                        changed = true;
                    }
                });
                if changed {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        t.style.fill = Some(FillStyle::Pattern(pat));
                    }
                    self.history.push_snapshot("Edit Pattern Fill", prev);
                }
            }

            if let Some(FillStyle::Mesh(mut mesh)) = obj.style.fill.clone() {
                let mut changed = false;
                ui.label(egui::RichText::new("4-Corner Mesh Fill (M):").small().weak());
                let mut tl = [mesh.top_left.r, mesh.top_left.g, mesh.top_left.b];
                let mut tr = [mesh.top_right.r, mesh.top_right.g, mesh.top_right.b];
                let mut bl = [mesh.bottom_left.r, mesh.bottom_left.g, mesh.bottom_left.b];
                let mut br = [mesh.bottom_right.r, mesh.bottom_right.g, mesh.bottom_right.b];
                ui.horizontal(|ui| {
                    ui.label("TL:");
                    if ui.color_edit_button_srgb(&mut tl).changed() {
                        mesh.top_left = Color::rgb(tl[0], tl[1], tl[2]);
                        changed = true;
                    }
                    ui.label("TR:");
                    if ui.color_edit_button_srgb(&mut tr).changed() {
                        mesh.top_right = Color::rgb(tr[0], tr[1], tr[2]);
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("BL:");
                    if ui.color_edit_button_srgb(&mut bl).changed() {
                        mesh.bottom_left = Color::rgb(bl[0], bl[1], bl[2]);
                        changed = true;
                    }
                    ui.label("BR:");
                    if ui.color_edit_button_srgb(&mut br).changed() {
                        mesh.bottom_right = Color::rgb(br[0], br[1], br[2]);
                        changed = true;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for (name, c_tl, c_tr, c_bl, c_br) in [
                        (
                            "Aurora",
                            Color::rgb(0, 174, 239),
                            Color::rgb(123, 31, 162),
                            Color::rgb(76, 175, 80),
                            Color::rgb(233, 30, 99),
                        ),
                        (
                            "Sunset",
                            Color::rgb(255, 87, 34),
                            Color::rgb(233, 30, 99),
                            Color::rgb(255, 193, 7),
                            Color::rgb(103, 58, 183),
                        ),
                        (
                            "Gold Silk",
                            Color::rgb(255, 243, 176),
                            Color::rgb(212, 148, 22),
                            Color::rgb(180, 115, 12),
                            Color::rgb(255, 224, 102),
                        ),
                        (
                            "Ocean",
                            Color::rgb(0, 229, 255),
                            Color::rgb(21, 101, 192),
                            Color::rgb(0, 150, 136),
                            Color::rgb(13, 71, 161),
                        ),
                    ] {
                        if ui.small_button(name).clicked() {
                            mesh = MeshFill {
                                top_left: c_tl,
                                top_right: c_tr,
                                bottom_left: c_bl,
                                bottom_right: c_br,
                            };
                            changed = true;
                        }
                    }
                });
                if changed {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        t.style.fill = Some(FillStyle::Mesh(mesh));
                    }
                    self.history.push_snapshot("Edit Mesh Fill", prev);
                }
            }

            // Opacity / Transparency
            ui.add_space(6.0);
            let mut opacity_pct = (obj.style.opacity * 100.0).round();
            ui.horizontal(|ui| {
                ui.label("Opacity:");
                if ui
                    .add(egui::Slider::new(&mut opacity_pct, 0.0..=100.0).suffix("%"))
                    .changed()
                {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        t.style.opacity = (opacity_pct / 100.0).clamp(0.0, 1.0);
                    }
                    self.history.push_snapshot("Change Opacity", prev);
                }
            });

            // Fountain Transparency (CorelDRAW Transparency Tool)
            let mut has_fountain_trans = obj.style.transparency.is_some();
            if ui
                .checkbox(&mut has_fountain_trans, "Fountain Transparency")
                .changed()
            {
                let prev = self.doc.clone();
                if let Some(t) = self.doc.find_object_mut(id) {
                    t.style.transparency = if has_fountain_trans {
                        Some(FountainTransparency::default())
                    } else {
                        None
                    };
                }
                self.history.push_snapshot("Toggle Fountain Transparency", prev);
            }
            if let Some(mut ft) = obj.style.transparency.clone() {
                let mut changed = false;
                ui.horizontal(|ui| {
                    if ui.selectable_label(ft.kind == FountainKind::Linear, "Linear").clicked() {
                        ft.kind = FountainKind::Linear;
                        changed = true;
                    }
                    if ui.selectable_label(ft.kind == FountainKind::Radial, "Radial").clicked() {
                        ft.kind = FountainKind::Radial;
                        changed = true;
                    }
                    if ui.small_button("Reverse").clicked() {
                        std::mem::swap(&mut ft.start_opacity, &mut ft.end_opacity);
                        changed = true;
                    }
                });
                let mut s_pct = (ft.start_opacity * 100.0).round();
                let mut e_pct = (ft.end_opacity * 100.0).round();
                ui.horizontal(|ui| {
                    ui.label("Start:");
                    if ui
                        .add(egui::DragValue::new(&mut s_pct).speed(1.0).range(0.0..=100.0).suffix("%"))
                        .changed()
                    {
                        ft.start_opacity = (s_pct / 100.0).clamp(0.0, 1.0);
                        changed = true;
                    }
                    ui.label("End:");
                    if ui
                        .add(egui::DragValue::new(&mut e_pct).speed(1.0).range(0.0..=100.0).suffix("%"))
                        .changed()
                    {
                        ft.end_opacity = (e_pct / 100.0).clamp(0.0, 1.0);
                        changed = true;
                    }
                });
                if ft.kind == FountainKind::Linear && ft.start_pt.is_none() {
                    ui.horizontal(|ui| {
                        ui.label("Angle:");
                        if ui
                            .add(egui::DragValue::new(&mut ft.angle_deg).speed(2.0).suffix("°"))
                            .changed()
                        {
                            changed = true;
                        }
                    });
                }
                if changed {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        t.style.transparency = Some(ft);
                    }
                    self.history.push_snapshot("Edit Fountain Transparency", prev);
                }
            }

            // Drop Shadow
            ui.add_space(6.0);
            let mut has_shadow = obj.style.shadow.is_some();
            if ui.checkbox(&mut has_shadow, "Drop Shadow").changed() {
                let prev = self.doc.clone();
                if let Some(t) = self.doc.find_object_mut(id) {
                    t.style.shadow = if has_shadow {
                        Some(DropShadow {
                            color: Color::rgba(0, 0, 0, 140),
                            offset_x_mm: 3.0,
                            offset_y_mm: 3.0,
                            blur_mm: 2.0,
                        })
                    } else {
                        None
                    };
                }
                self.history.push_snapshot("Toggle Drop Shadow", prev);
            }
            if let Some(mut sh) = obj.style.shadow.clone() {
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label("Offset:");
                    if ui.add(egui::DragValue::new(&mut sh.offset_x_mm).speed(0.2).prefix("X:")).changed() {
                        changed = true;
                    }
                    if ui.add(egui::DragValue::new(&mut sh.offset_y_mm).speed(0.2).prefix("Y:")).changed() {
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Blur (mm):");
                    if ui
                        .add(egui::DragValue::new(&mut sh.blur_mm).speed(0.1).range(0.0..=15.0))
                        .changed()
                    {
                        changed = true;
                    }
                });
                if changed {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        t.style.shadow = Some(sh);
                    }
                    self.history.push_snapshot("Edit Drop Shadow", prev);
                }
            }

            // Block Shadow / 3D Extrude (CorelDRAW)
            if !matches!(obj.shape, ShapeKind::Bitmap(_) | ShapeKind::Group(_)) {
                let mut has_bs = obj.block_shadow.is_some();
                if ui.checkbox(&mut has_bs, "Block Shadow / 3D Extrude").changed() {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        t.block_shadow = if has_bs {
                            Some(BlockShadow::default())
                        } else {
                            None
                        };
                    }
                    self.history.push_snapshot("Toggle Block Shadow", prev);
                }
                if let Some(mut bs) = obj.block_shadow.clone() {
                    let mut changed = false;
                    let mut bsc = [bs.color.r, bs.color.g, bs.color.b];
                    ui.horizontal(|ui| {
                        ui.label("Depth:");
                        if ui
                            .add(egui::DragValue::new(&mut bs.offset_x_mm).speed(0.3).prefix("X:"))
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .add(egui::DragValue::new(&mut bs.offset_y_mm).speed(0.3).prefix("Y:"))
                            .changed()
                        {
                            changed = true;
                        }
                        if ui.color_edit_button_srgb(&mut bsc).changed() {
                            bs.color = Color::rgb(bsc[0], bsc[1], bsc[2]);
                            changed = true;
                        }
                    });
                    if changed {
                        let prev = self.doc.clone();
                        if let Some(t) = self.doc.find_object_mut(id) {
                            t.block_shadow = Some(bs);
                        }
                        self.history.push_snapshot("Edit Block Shadow", prev);
                    }
                    if ui.small_button("Break Block Shadow Apart").clicked() {
                        let prev = self.doc.clone();
                        if let Some(sid) = break_block_shadow_apart(self.doc, id, self.fonts) {
                            self.history.push_snapshot("Break Block Shadow Apart", prev);
                            *self.selected_ids = vec![sid];
                        }
                    }
                }
            }

            // Outline
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Outline").strong());
            if let Some(ref st) = obj.style.stroke {
                let mut width = st.width_mm;
                ui.horizontal(|ui| {
                    let color = egui::Color32::from_rgba_unmultiplied(
                        st.color.r,
                        st.color.g,
                        st.color.b,
                        st.color.a,
                    );
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, color);
                    ui.label(st.color.to_hex());
                });
                ui.horizontal(|ui| {
                    ui.label("Width (mm):");
                    if ui
                        .add(egui::DragValue::new(&mut width).speed(0.05).range(0.0..=50.0))
                        .changed()
                    {
                        let prev = self.doc.clone();
                        if let Some(target) = self.doc.find_object_mut(id) {
                            if let Some(ref mut target_st) = target.style.stroke {
                                target_st.width_mm = width;
                            }
                        }
                        self.history.push_snapshot("Change Outline Width", prev);
                    }
                });
                // Dash Pattern presets (Cut / Fold / Dotted lines)
                let cur_dash = &st.dash_pattern;
                let is_solid = cur_dash.is_empty();
                let is_dashed = cur_dash.len() == 2 && (cur_dash[0] - 4.0).abs() < 0.2;
                let is_long = cur_dash.len() == 2 && (cur_dash[0] - 8.0).abs() < 0.2;
                let is_dotted = cur_dash.len() == 2 && cur_dash[0] < 1.0;
                let is_dash_dot = cur_dash.len() == 4;
                let mut new_dash: Option<(Vec<f64>, Option<LineCap>)> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.label("Style:");
                    if ui.selectable_label(is_solid, "Solid").clicked() && !is_solid {
                        new_dash = Some((Vec::new(), None));
                    }
                    if ui.selectable_label(is_dashed, "Dashed").clicked() && !is_dashed {
                        new_dash = Some((vec![4.0, 2.5], None));
                    }
                    if ui.selectable_label(is_long, "Long").clicked() && !is_long {
                        new_dash = Some((vec![8.0, 3.0], None));
                    }
                    if ui.selectable_label(is_dotted, "Dotted").clicked() && !is_dotted {
                        new_dash = Some((vec![0.4, 2.0], Some(LineCap::Round)));
                    }
                    if ui.selectable_label(is_dash_dot, "Dash-Dot").clicked() && !is_dash_dot {
                        new_dash = Some((vec![6.0, 2.0, 0.8, 2.0], None));
                    }
                });
                if let Some((pattern, auto_cap)) = new_dash {
                    let prev = self.doc.clone();
                    if let Some(target) = self.doc.find_object_mut(id) {
                        if let Some(ref mut target_st) = target.style.stroke {
                            target_st.dash_pattern = pattern;
                            if let Some(c) = auto_cap {
                                target_st.cap = c;
                            }
                        }
                    }
                    self.history.push_snapshot("Change Outline Style", prev);
                }
                // Line Cap (Butt / Round / Square)
                let cur_cap = st.cap;
                let mut new_cap: Option<LineCap> = None;
                ui.horizontal(|ui| {
                    ui.label("Cap:");
                    if ui.selectable_label(cur_cap == LineCap::Butt, "Butt").clicked()
                        && cur_cap != LineCap::Butt
                    {
                        new_cap = Some(LineCap::Butt);
                    }
                    if ui.selectable_label(cur_cap == LineCap::Round, "Round").clicked()
                        && cur_cap != LineCap::Round
                    {
                        new_cap = Some(LineCap::Round);
                    }
                    if ui.selectable_label(cur_cap == LineCap::Square, "Square").clicked()
                        && cur_cap != LineCap::Square
                    {
                        new_cap = Some(LineCap::Square);
                    }
                });
                if let Some(cap) = new_cap {
                    let prev = self.doc.clone();
                    if let Some(target) = self.doc.find_object_mut(id) {
                        if let Some(ref mut target_st) = target.style.stroke {
                            target_st.cap = cap;
                        }
                    }
                    self.history.push_snapshot("Change Line Cap", prev);
                }
                // Line Join (Miter / Round / Bevel)
                let cur_join = st.join;
                let mut new_join: Option<LineJoin> = None;
                ui.horizontal(|ui| {
                    ui.label("Join:");
                    if ui.selectable_label(cur_join == LineJoin::Miter, "Miter").clicked()
                        && cur_join != LineJoin::Miter
                    {
                        new_join = Some(LineJoin::Miter);
                    }
                    if ui.selectable_label(cur_join == LineJoin::Round, "Round").clicked()
                        && cur_join != LineJoin::Round
                    {
                        new_join = Some(LineJoin::Round);
                    }
                    if ui.selectable_label(cur_join == LineJoin::Bevel, "Bevel").clicked()
                        && cur_join != LineJoin::Bevel
                    {
                        new_join = Some(LineJoin::Bevel);
                    }
                });
                if let Some(join) = new_join {
                    let prev = self.doc.clone();
                    if let Some(target) = self.doc.find_object_mut(id) {
                        if let Some(ref mut target_st) = target.style.stroke {
                            target_st.join = join;
                        }
                    }
                    self.history.push_snapshot("Change Line Join", prev);
                }
                // Behind Fill & Scale with Object (CorelDRAW F12)
                let mut behind_fill = st.behind_fill;
                let mut scale_obj = st.scale_with_object;
                let mut flags_changed = false;
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut behind_fill, "Behind Fill").changed() {
                        flags_changed = true;
                    }
                    if ui.checkbox(&mut scale_obj, "Scale w/ Obj").changed() {
                        flags_changed = true;
                    }
                });
                if flags_changed {
                    let prev = self.doc.clone();
                    if let Some(target) = self.doc.find_object_mut(id) {
                        if let Some(ref mut target_st) = target.style.stroke {
                            target_st.behind_fill = behind_fill;
                            target_st.scale_with_object = scale_obj;
                        }
                    }
                    self.history.push_snapshot("Toggle Outline Options", prev);
                }
                // Arrowheads (Start / End)
                let all_arrows = [
                    ArrowheadStyle::None,
                    ArrowheadStyle::Triangle,
                    ArrowheadStyle::OpenV,
                    ArrowheadStyle::Diamond,
                    ArrowheadStyle::Circle,
                ];
                let mut start_arr = st.start_arrow;
                let mut end_arr = st.end_arrow;
                let mut arr_changed = false;
                ui.horizontal(|ui| {
                    ui.label("Arrows:");
                    egui::ComboBox::from_id_salt("docker_start_arrow")
                        .width(68.0)
                        .selected_text(start_arr.label())
                        .show_ui(ui, |ui| {
                            for a in all_arrows {
                                if ui.selectable_value(&mut start_arr, a, a.label()).changed() {
                                    arr_changed = true;
                                }
                            }
                        });
                    egui::ComboBox::from_id_salt("docker_end_arrow")
                        .width(68.0)
                        .selected_text(end_arr.label())
                        .show_ui(ui, |ui| {
                            for a in all_arrows {
                                if ui.selectable_value(&mut end_arr, a, a.label()).changed() {
                                    arr_changed = true;
                                }
                            }
                        });
                });
                if arr_changed {
                    let prev = self.doc.clone();
                    if let Some(target) = self.doc.find_object_mut(id) {
                        if let Some(ref mut target_st) = target.style.stroke {
                            target_st.start_arrow = start_arr;
                            target_st.end_arrow = end_arr;
                        }
                    }
                    self.history.push_snapshot("Change Arrowheads", prev);
                }
            } else {
                ui.label(egui::RichText::new("No Outline (Right-click palette)").weak());
            }

            if let ShapeKind::Rectangle {
                mut corner_radius,
                mut corner_style,
                ..
            } = obj.shape
            {
                ui.add_space(6.0);
                ui.separator();
                ui.label(egui::RichText::new("Rectangle Corners (F10)").strong());
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label("Radius (mm):");
                    if ui
                        .add(egui::DragValue::new(&mut corner_radius).speed(0.2).range(0.0..=200.0))
                        .changed()
                    {
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(corner_style == CornerStyle::Round, "Round")
                        .clicked()
                    {
                        corner_style = CornerStyle::Round;
                        changed = true;
                    }
                    if ui
                        .selectable_label(corner_style == CornerStyle::Scalloped, "Scalloped")
                        .clicked()
                    {
                        corner_style = CornerStyle::Scalloped;
                        changed = true;
                    }
                    if ui
                        .selectable_label(corner_style == CornerStyle::Chamfered, "Chamfered")
                        .clicked()
                    {
                        corner_style = CornerStyle::Chamfered;
                        changed = true;
                    }
                });
                if changed {
                    let prev = self.doc.clone();
                    if let Some(target) = self.doc.find_object_mut(id) {
                        if let ShapeKind::Rectangle {
                            corner_radius: ref mut r,
                            corner_style: ref mut cs,
                            ..
                        } = target.shape
                        {
                            *r = corner_radius;
                            *cs = corner_style;
                        }
                    }
                    self.history.push_snapshot("Edit Rectangle Corners", prev);
                }
            }

            if let ShapeKind::Ellipse {
                mut start_angle_deg,
                mut end_angle_deg,
                mut mode,
                ..
            } = obj.shape
            {
                ui.add_space(6.0);
                ui.separator();
                ui.label(egui::RichText::new("Ellipse / Pie / Arc (F10)").strong());
                let mut changed = false;
                ui.horizontal(|ui| {
                    if ui.selectable_label(mode == EllipseMode::Full, "Full").clicked() {
                        mode = EllipseMode::Full;
                        start_angle_deg = 0.0;
                        end_angle_deg = 360.0;
                        changed = true;
                    }
                    if ui.selectable_label(mode == EllipseMode::Pie, "Pie").clicked() {
                        mode = EllipseMode::Pie;
                        if (end_angle_deg - start_angle_deg).rem_euclid(360.0) < 1.0 {
                            start_angle_deg = 0.0;
                            end_angle_deg = 270.0;
                        }
                        changed = true;
                    }
                    if ui.selectable_label(mode == EllipseMode::Arc, "Arc").clicked() {
                        mode = EllipseMode::Arc;
                        if (end_angle_deg - start_angle_deg).rem_euclid(360.0) < 1.0 {
                            start_angle_deg = 0.0;
                            end_angle_deg = 270.0;
                        }
                        changed = true;
                    }
                });
                if mode != EllipseMode::Full {
                    ui.horizontal(|ui| {
                        ui.label("Start:");
                        if ui
                            .add(egui::DragValue::new(&mut start_angle_deg).speed(1.0).range(0.0..=360.0).suffix("°"))
                            .changed()
                        {
                            changed = true;
                        }
                        ui.label("End:");
                        if ui
                            .add(egui::DragValue::new(&mut end_angle_deg).speed(1.0).range(0.0..=360.0).suffix("°"))
                            .changed()
                        {
                            changed = true;
                        }
                    });
                }
                if changed {
                    let prev = self.doc.clone();
                    if let Some(target) = self.doc.find_object_mut(id) {
                        if let ShapeKind::Ellipse {
                            start_angle_deg: ref mut sa,
                            end_angle_deg: ref mut ea,
                            mode: ref mut m,
                            ..
                        } = target.shape
                        {
                            *sa = start_angle_deg;
                            *ea = end_angle_deg;
                            *m = mode;
                        }
                    }
                    self.history.push_snapshot("Edit Ellipse Mode", prev);
                }
            }

            if !obj.powerclip_contents.is_empty() {
                ui.add_space(6.0);
                ui.separator();
                ui.label(
                    egui::RichText::new(format!(
                        "PowerClip Container ({} items)",
                        obj.powerclip_contents.len()
                    ))
                    .strong(),
                );
                ui.horizontal(|ui| {
                    if ui
                        .button("Edit Contents")
                        .on_hover_text("Edit objek di dalam PowerClip langsung di tempat")
                        .clicked()
                    {
                        self.transform_state.pending_enter_powerclip = Some(id);
                    }
                    if ui.button("Extract Contents").clicked() {
                        let prev = self.doc.clone();
                        let extracted = extract_powerclip(self.doc, id);
                        if !extracted.is_empty() {
                            self.history.push_snapshot("Extract PowerClip", prev);
                            *self.selected_ids = extracted;
                        }
                    }
                });
            }

            if let ShapeKind::Polygon {
                mut sides,
                mut inner_ratio,
                ..
            } = obj.shape
            {
                ui.add_space(6.0);
                ui.separator();
                ui.label(egui::RichText::new("Polygon / Star").strong());
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label("Sides:");
                    if ui.add(egui::DragValue::new(&mut sides).range(3..=24)).changed() {
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Ratio:");
                    if ui.add(egui::Slider::new(&mut inner_ratio, 0.15..=1.0)).changed() {
                        changed = true;
                    }
                });
                if changed {
                    let prev = self.doc.clone();
                    if let Some(target) = self.doc.find_object_mut(id) {
                        if let ShapeKind::Polygon {
                            sides: ref mut s,
                            inner_ratio: ref mut r,
                            ..
                        } = target.shape
                        {
                            *s = sides;
                            *r = inner_ratio;
                        }
                    }
                    self.history.push_snapshot("Edit Polygon", prev);
                }
            }

            if !matches!(obj.shape, ShapeKind::Bitmap(_) | ShapeKind::Group(_)) {
                ui.add_space(6.0);
                ui.separator();
                let mut has_contour = obj.contour.is_some();
                if ui.checkbox(&mut has_contour, "Live Contour").changed() {
                    let prev = self.doc.clone();
                    if let Some(t) = self.doc.find_object_mut(id) {
                        t.contour = if has_contour {
                            Some(ContourEffect {
                                direction: *self.contour_dir,
                                steps: *self.contour_steps,
                                offset_mm: *self.contour_offset_mm,
                                ..Default::default()
                            })
                        } else {
                            None
                        };
                    }
                    self.history.push_snapshot("Toggle Live Contour", prev);
                }

                if let Some(mut ce) = obj.contour.clone() {
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        if ui.selectable_label(ce.direction == ContourDirection::Outside, "Outside").clicked() {
                            ce.direction = ContourDirection::Outside;
                            changed = true;
                        }
                        if ui.selectable_label(ce.direction == ContourDirection::Inside, "Inside").clicked() {
                            ce.direction = ContourDirection::Inside;
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Corner:");
                        if ui.selectable_label(ce.corner == ContourCorner::Round, "Round").clicked() {
                            ce.corner = ContourCorner::Round;
                            changed = true;
                        }
                        if ui.selectable_label(ce.corner == ContourCorner::Miter, "Miter").clicked() {
                            ce.corner = ContourCorner::Miter;
                            changed = true;
                        }
                        if ui.selectable_label(ce.corner == ContourCorner::Bevel, "Bevel").clicked() {
                            ce.corner = ContourCorner::Bevel;
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Steps:");
                        if ui.add(egui::DragValue::new(&mut ce.steps).range(1..=20)).changed() {
                            changed = true;
                        }
                        ui.label("Offset:");
                        if ui
                            .add(
                                egui::DragValue::new(&mut ce.offset_mm)
                                    .speed(0.2)
                                    .range(0.3..=40.0)
                                    .suffix(" mm"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                    });
                    let mut fc = [ce.fill_color.r, ce.fill_color.g, ce.fill_color.b];
                    ui.horizontal(|ui| {
                        ui.label("Fill:");
                        if ui.color_edit_button_srgb(&mut fc).changed() {
                            ce.fill_color = Color::rgb(fc[0], fc[1], fc[2]);
                            changed = true;
                        }
                        let mut has_oc = ce.outline_color.is_some();
                        if ui.checkbox(&mut has_oc, "Outline").changed() {
                            ce.outline_color = if has_oc { Some(Color::BLACK) } else { None };
                            changed = true;
                        }
                        if let Some(oc) = ce.outline_color {
                            let mut oca = [oc.r, oc.g, oc.b];
                            if ui.color_edit_button_srgb(&mut oca).changed() {
                                ce.outline_color = Some(Color::rgb(oca[0], oca[1], oca[2]));
                                changed = true;
                            }
                        }
                    });
                    if changed {
                        let prev = self.doc.clone();
                        if let Some(t) = self.doc.find_object_mut(id) {
                            t.contour = Some(ce);
                        }
                        self.history.push_snapshot("Edit Live Contour", prev);
                    }
                    if ui.button("Break Contour Apart (Ctrl+K)").clicked() {
                        let prev = self.doc.clone();
                        let broken = break_contour_apart(self.doc, id, self.fonts);
                        if !broken.is_empty() {
                            self.history.push_snapshot("Break Contour Apart", prev);
                            *self.selected_ids = broken;
                        }
                    }
                }
            }

            if !matches!(obj.shape, ShapeKind::Bitmap(_)) {
                ui.add_space(6.0);
                ui.separator();
                ui.label(egui::RichText::new("Envelope & Perspective").strong());
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.transform_state.warp_preset, EnvelopePreset::ArcUp, "Arc Up");
                    ui.selectable_value(&mut self.transform_state.warp_preset, EnvelopePreset::ArcDown, "Arc Down");
                    ui.selectable_value(&mut self.transform_state.warp_preset, EnvelopePreset::Wave, "Wave");
                    ui.selectable_value(&mut self.transform_state.warp_preset, EnvelopePreset::Bulge, "Bulge");
                    ui.selectable_value(&mut self.transform_state.warp_preset, EnvelopePreset::Pinch, "Pinch");
                    ui.selectable_value(&mut self.transform_state.warp_preset, EnvelopePreset::PerspectiveTop, "Persp Top");
                    ui.selectable_value(&mut self.transform_state.warp_preset, EnvelopePreset::PerspectiveBottom, "Persp Bot");
                    ui.selectable_value(&mut self.transform_state.warp_preset, EnvelopePreset::PerspectiveRight, "Persp Right");
                    ui.selectable_value(&mut self.transform_state.warp_preset, EnvelopePreset::PerspectiveLeft, "Persp Left");
                });
                ui.horizontal(|ui| {
                    ui.label("Strength:");
                    ui.add(
                        egui::Slider::new(&mut self.transform_state.warp_strength_pct, 10.0..=100.0)
                            .suffix("%"),
                    );
                });
                if ui
                    .button("Apply Envelope / Perspective (editable)")
                    .on_hover_text(
                        "Creates a live 4 × 4 envelope grid. Keep dragging its nodes with the Envelope tool.",
                    )
                    .clicked()
                {
                    let strength = self.transform_state.warp_strength_pct / 100.0;
                    let prev = self.doc.clone();
                    let ok = self
                        .doc
                        .find_object_mut(id)
                        .map(|target| {
                            ensure_envelope(target, self.fonts)
                                && apply_envelope_preset(
                                    target,
                                    self.transform_state.warp_preset,
                                    strength,
                                )
                        })
                        .unwrap_or(false);
                    if ok {
                        self.history.push_snapshot("Envelope / Perspective Warp", prev);
                        *self.selected_ids = vec![id];
                    }
                }
            }
        });
    }

    fn draw_align_distribute(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Align Objects").strong());
        ui.label(
            egui::RichText::new("Aligns to the last selected object (or Page).")
                .weak()
                .small(),
        );
        ui.separator();

        let can_align_multi = self.selected_ids.len() >= 2;
        let can_align_any = !self.selected_ids.is_empty();

        ui.horizontal(|ui| {
            if ui.add_enabled(can_align_multi, egui::Button::new("Left (L)")).clicked() {
                self.run_align(AlignMode::Left, "Align Left");
            }
            if ui.add_enabled(can_align_multi, egui::Button::new("Center H (C)")).clicked() {
                self.run_align(AlignMode::CenterH, "Align Center H");
            }
            if ui.add_enabled(can_align_multi, egui::Button::new("Right (R)")).clicked() {
                self.run_align(AlignMode::Right, "Align Right");
            }
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(can_align_multi, egui::Button::new("Top (T)")).clicked() {
                self.run_align(AlignMode::Top, "Align Top");
            }
            if ui.add_enabled(can_align_multi, egui::Button::new("Center V (E)")).clicked() {
                self.run_align(AlignMode::CenterV, "Align Center V");
            }
            if ui.add_enabled(can_align_multi, egui::Button::new("Bottom (B)")).clicked() {
                self.run_align(AlignMode::Bottom, "Align Bottom");
            }
        });
        ui.add_space(6.0);
        if ui
            .add_enabled(can_align_any, egui::Button::new("Center to Page (P)"))
            .clicked()
        {
            self.run_align(AlignMode::CenterToPage, "Center to Page");
        }

        ui.add_space(12.0);
        ui.label(egui::RichText::new("Distribute Objects").strong());
        ui.label(
            egui::RichText::new("Select 3 or more objects to evenly distribute spacing or centers.")
                .weak()
                .small(),
        );
        ui.separator();

        let can_distribute = self.selected_ids.len() >= 3;
        ui.label(egui::RichText::new("Horizontal").small().strong());
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_distribute, egui::Button::new("Spacing H"))
                .on_hover_text("Equal horizontal gap between objects")
                .clicked()
            {
                self.run_distribute(DistributeMode::SpacingH, "Distribute Spacing H");
            }
            if ui
                .add_enabled(can_distribute, egui::Button::new("Center H"))
                .on_hover_text("Equal horizontal distance between centers")
                .clicked()
            {
                self.run_distribute(DistributeMode::CenterH, "Distribute Centers H");
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_distribute, egui::Button::new("Left"))
                .clicked()
            {
                self.run_distribute(DistributeMode::Left, "Distribute Left");
            }
            if ui
                .add_enabled(can_distribute, egui::Button::new("Right"))
                .clicked()
            {
                self.run_distribute(DistributeMode::Right, "Distribute Right");
            }
        });

        ui.add_space(6.0);
        ui.label(egui::RichText::new("Vertical").small().strong());
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_distribute, egui::Button::new("Spacing V"))
                .on_hover_text("Equal vertical gap between objects")
                .clicked()
            {
                self.run_distribute(DistributeMode::SpacingV, "Distribute Spacing V");
            }
            if ui
                .add_enabled(can_distribute, egui::Button::new("Center V"))
                .on_hover_text("Equal vertical distance between centers")
                .clicked()
            {
                self.run_distribute(DistributeMode::CenterV, "Distribute Centers V");
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_distribute, egui::Button::new("Top"))
                .clicked()
            {
                self.run_distribute(DistributeMode::Top, "Distribute Top");
            }
            if ui
                .add_enabled(can_distribute, egui::Button::new("Bottom"))
                .clicked()
            {
                self.run_distribute(DistributeMode::Bottom, "Distribute Bottom");
            }
        });
    }

    fn run_align(&mut self, mode: AlignMode, label: &str) {
        let prev = self.doc.clone();
        if align_objects(self.doc, self.selected_ids, mode) {
            self.history.push_snapshot(label, prev);
        }
    }

    fn run_distribute(&mut self, mode: DistributeMode, label: &str) {
        let prev = self.doc.clone();
        if distribute_objects(self.doc, self.selected_ids, self.fonts, mode) {
            self.history.push_snapshot(label, prev);
        }
    }

    fn draw_transformations(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Transformations (Step & Repeat)").strong());
        ui.separator();

        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.transform_state.mode, TransformTabMode::Position, "Position");
            ui.selectable_value(&mut self.transform_state.mode, TransformTabMode::Rotate, "Rotate");
            ui.selectable_value(&mut self.transform_state.mode, TransformTabMode::Scale, "Scale");
            ui.selectable_value(&mut self.transform_state.mode, TransformTabMode::Grid, "Grid");
        });
        ui.add_space(6.0);

        let has_sel = !self.selected_ids.is_empty();
        if !has_sel {
            ui.label(egui::RichText::new("Select one or more objects first.").weak().small());
            ui.add_space(4.0);
        }

        let mut run_op: Option<(&'static str, TransformRepeatOp)> = None;

        match self.transform_state.mode {
            TransformTabMode::Position => {
                ui.horizontal(|ui| {
                    ui.label("X Offset:");
                    ui.add(
                        egui::DragValue::new(&mut self.transform_state.dx_mm)
                            .speed(0.5)
                            .suffix(" mm"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Y Offset:");
                    ui.add(
                        egui::DragValue::new(&mut self.transform_state.dy_mm)
                            .speed(0.5)
                            .suffix(" mm"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Copies:");
                    ui.add(egui::DragValue::new(&mut self.transform_state.pos_copies).range(0..=100));
                });
                ui.label(egui::RichText::new("0 copies = move only").weak().small());
                ui.add_space(6.0);
                if ui.add_enabled(has_sel, egui::Button::new("Apply Position")).clicked() {
                    run_op = Some((
                        "Transform Position",
                        TransformRepeatOp::Position {
                            dx_mm: self.transform_state.dx_mm,
                            dy_mm: self.transform_state.dy_mm,
                            copies: self.transform_state.pos_copies,
                        },
                    ));
                }
            }
            TransformTabMode::Rotate => {
                ui.horizontal(|ui| {
                    ui.label("Angle:");
                    ui.add(
                        egui::DragValue::new(&mut self.transform_state.angle_deg)
                            .speed(1.0)
                            .range(-360.0..=360.0)
                            .suffix("°"),
                    );
                    if ui
                        .small_button("360/N")
                        .on_hover_text("Auto angle for full circle (360 / (Copies + 1))")
                        .clicked()
                    {
                        let total = (self.transform_state.rot_copies + 1).max(2) as f64;
                        self.transform_state.angle_deg = 360.0 / total;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Pivot Offset:");
                    ui.add(
                        egui::DragValue::new(&mut self.transform_state.pivot_dx_mm)
                            .speed(0.5)
                            .prefix("X:")
                            .suffix(" mm"),
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.transform_state.pivot_dy_mm)
                            .speed(0.5)
                            .prefix("Y:")
                            .suffix(" mm"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Copies:");
                    ui.add(egui::DragValue::new(&mut self.transform_state.rot_copies).range(0..=120));
                });
                ui.add_space(6.0);
                if ui.add_enabled(has_sel, egui::Button::new("Apply Rotate")).clicked() {
                    run_op = Some((
                        "Transform Rotate",
                        TransformRepeatOp::Rotate {
                            angle_deg: self.transform_state.angle_deg,
                            pivot_offset_x_mm: self.transform_state.pivot_dx_mm,
                            pivot_offset_y_mm: self.transform_state.pivot_dy_mm,
                            copies: self.transform_state.rot_copies,
                        },
                    ));
                }
            }
            TransformTabMode::Scale => {
                ui.horizontal(|ui| {
                    ui.label("Scale X:");
                    ui.add(
                        egui::DragValue::new(&mut self.transform_state.scale_x_pct)
                            .speed(1.0)
                            .range(10.0..=500.0)
                            .suffix("%"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Scale Y:");
                    ui.add(
                        egui::DragValue::new(&mut self.transform_state.scale_y_pct)
                            .speed(1.0)
                            .range(10.0..=500.0)
                            .suffix("%"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Copies:");
                    ui.add(egui::DragValue::new(&mut self.transform_state.scale_copies).range(0..=50));
                });
                ui.add_space(6.0);
                if ui.add_enabled(has_sel, egui::Button::new("Apply Scale")).clicked() {
                    run_op = Some((
                        "Transform Scale",
                        TransformRepeatOp::Scale {
                            scale_x_pct: self.transform_state.scale_x_pct,
                            scale_y_pct: self.transform_state.scale_y_pct,
                            copies: self.transform_state.scale_copies,
                        },
                    ));
                }
            }
            TransformTabMode::Grid => {
                ui.horizontal(|ui| {
                    ui.label("Cols:");
                    ui.add(egui::DragValue::new(&mut self.transform_state.grid_cols).range(1..=30));
                    ui.label("Rows:");
                    ui.add(egui::DragValue::new(&mut self.transform_state.grid_rows).range(1..=30));
                });
                ui.horizontal(|ui| {
                    ui.label("Gap X:");
                    ui.add(
                        egui::DragValue::new(&mut self.transform_state.grid_gap_x_mm)
                            .speed(0.5)
                            .suffix(" mm"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Gap Y:");
                    ui.add(
                        egui::DragValue::new(&mut self.transform_state.grid_gap_y_mm)
                            .speed(0.5)
                            .suffix(" mm"),
                    );
                });
                let total = self.transform_state.grid_cols * self.transform_state.grid_rows;
                ui.label(
                    egui::RichText::new(format!(
                        "Creates {} total items ({} new copies)",
                        total,
                        total.saturating_sub(1)
                    ))
                    .weak()
                    .small(),
                );
                ui.add_space(6.0);
                if ui.add_enabled(has_sel, egui::Button::new("Apply Sticker Grid")).clicked() {
                    run_op = Some((
                        "Transform Grid",
                        TransformRepeatOp::Grid {
                            cols: self.transform_state.grid_cols,
                            rows: self.transform_state.grid_rows,
                            gap_x_mm: self.transform_state.grid_gap_x_mm,
                            gap_y_mm: self.transform_state.grid_gap_y_mm,
                        },
                    ));
                }
            }
        }

        if let Some((label, op)) = run_op {
            let prev = self.doc.clone();
            let new_ids = apply_transform_repeat(self.doc, self.selected_ids, self.fonts, op);
            if !new_ids.is_empty() {
                self.history.push_snapshot(label, prev);
                *self.selected_ids = new_ids;
            }
        }
    }

    fn draw_symbols(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Symbols & Clipart Library").strong());
        ui.label(
            egui::RichText::new("Save logos/ornaments for quick reuse across projects.")
                .weak()
                .small(),
        );
        ui.separator();

        let has_sel = !self.selected_ids.is_empty();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.transform_state.new_symbol_name)
                    .hint_text("Symbol name...")
                    .desired_width(115.0),
            );
            if ui
                .add_enabled(has_sel, egui::Button::new("+ Save"))
                .on_hover_text("Save selected object(s) to Symbols Library")
                .clicked()
            {
                let items: Vec<VectorObject> = self
                    .selected_ids
                    .iter()
                    .filter_map(|&id| self.doc.find_object(id).cloned())
                    .collect();
                if !items.is_empty() {
                    let mut union: Option<kurbo::Rect> = None;
                    for o in &items {
                        let b = self.fonts.object_world_bounds(o);
                        union = Some(match union {
                            Some(u) => u.union(b),
                            None => b,
                        });
                    }
                    let (cx, cy) = union
                        .map(|u| ((u.x0 + u.x1) * 0.5, (u.y0 + u.y1) * 0.5))
                        .unwrap_or((0.0, 0.0));
                    let sym_name = if self.transform_state.new_symbol_name.trim().is_empty() {
                        items[0].name.clone()
                    } else {
                        self.transform_state.new_symbol_name.trim().to_string()
                    };
                    let mut sym_obj = if items.len() == 1 {
                        let mut o = items.into_iter().next().unwrap();
                        o.translate(-cx, -cy);
                        o
                    } else {
                        let centered: Vec<VectorObject> = items
                            .into_iter()
                            .map(|mut o| {
                                o.translate(-cx, -cy);
                                o
                            })
                            .collect();
                        let mut g = VectorObject::new(
                            sym_name.clone(),
                            ShapeKind::Group(centered),
                            0.0,
                            0.0,
                        );
                        g.style.stroke = None;
                        g
                    };
                    sym_obj.name = sym_name.clone();
                    self.transform_state.symbols.insert(
                        0,
                        SymbolEntry {
                            name: sym_name,
                            object: sym_obj,
                        },
                    );
                    self.transform_state.new_symbol_name.clear();
                    save_symbols(&self.transform_state.symbols);
                }
            }
        });
        ui.add_space(6.0);

        let mut insert_idx: Option<usize> = None;
        let mut delete_idx: Option<usize> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            for (idx, sym) in self.transform_state.symbols.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui
                        .button(&sym.name)
                        .on_hover_text("Click to insert onto active page")
                        .clicked()
                    {
                        insert_idx = Some(idx);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("X")
                            .on_hover_text("Remove symbol from library")
                            .clicked()
                        {
                            delete_idx = Some(idx);
                        }
                    });
                });
            }
        });

        if let Some(idx) = insert_idx {
            if let Some(sym) = self.transform_state.symbols.get(idx) {
                let mut obj = sym.object.clone();
                obj.id = Uuid::new_v4();
                let cx = self.doc.active_page().width_mm * 0.5;
                let cy = self.doc.active_page().height_mm * 0.5;
                obj.translate(cx, cy);
                let id = obj.id;
                let prev = self.doc.clone();
                self.doc.active_layer_mut().objects.push(obj);
                self.history.push_snapshot("Insert Symbol", prev);
                *self.selected_ids = vec![id];
            }
        }
        if let Some(idx) = delete_idx {
            if idx < self.transform_state.symbols.len() {
                self.transform_state.symbols.remove(idx);
                save_symbols(&self.transform_state.symbols);
            }
        }
    }

    fn draw_color_harmony(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Color Harmony (Document Theme)").strong());
        ui.label(
            egui::RichText::new("Shift Hue, Saturation & Lightness across all colors on the active page.")
                .small()
                .weak(),
        );
        ui.add_space(6.0);

        let colors = collect_document_colors(self.doc);
        ui.label(
            egui::RichText::new(format!("Active Page Palette ({} colors):", colors.len()))
                .small()
                .weak(),
        );
        ui.horizontal_wrapped(|ui| {
            if colors.is_empty() {
                ui.label(egui::RichText::new("(No colored objects yet)").small().weak());
            } else {
                for c in colors.iter().take(28) {
                    let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(r, 3.0, egui::Color32::from_rgb(c.r, c.g, c.b));
                    ui.painter().rect_stroke(
                        r,
                        3.0,
                        egui::Stroke::new(0.8_f32, egui::Color32::from_rgb(90, 95, 105)),
                    );
                    resp.on_hover_text(c.to_hex());
                }
            }
        });

        ui.add_space(6.0);
        ui.separator();

        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label("Hue:");
            if ui
                .add(
                    egui::Slider::new(&mut self.transform_state.harmony_hue_deg, -180.0..=180.0)
                        .suffix(" deg"),
                )
                .changed()
            {
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Sat:");
            if ui
                .add(
                    egui::Slider::new(&mut self.transform_state.harmony_sat_pct, -100.0..=100.0)
                        .suffix("%"),
                )
                .changed()
            {
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Light:");
            if ui
                .add(
                    egui::Slider::new(&mut self.transform_state.harmony_light_pct, -50.0..=50.0)
                        .suffix("%"),
                )
                .changed()
            {
                changed = true;
            }
        });

        ui.add_space(4.0);
        ui.label(egui::RichText::new("Quick Harmony Presets:").small().weak());
        ui.horizontal_wrapped(|ui| {
            for (label, h, s, l) in [
                ("Complementary", 180.0_f32, 0.0_f32, 0.0_f32),
                ("Warm +35", 35.0, 10.0, 0.0),
                ("Cool -45", -45.0, 5.0, 0.0),
                ("Triadic +120", 120.0, 0.0, 0.0),
                ("Pastel", 0.0, -30.0, 14.0),
                ("Vibrant", 0.0, 35.0, -3.0),
            ] {
                if ui.small_button(label).clicked() {
                    self.transform_state.harmony_hue_deg = h;
                    self.transform_state.harmony_sat_pct = s;
                    self.transform_state.harmony_light_pct = l;
                    changed = true;
                }
            }
        });

        if changed {
            if self.transform_state.harmony_base_doc.is_none() {
                self.transform_state.harmony_base_doc = Some(self.doc.clone());
            }
            if let Some(ref base) = self.transform_state.harmony_base_doc {
                let mut preview = base.clone();
                shift_document_color_harmony(
                    &mut preview,
                    self.transform_state.harmony_hue_deg,
                    self.transform_state.harmony_sat_pct / 100.0,
                    self.transform_state.harmony_light_pct / 100.0,
                );
                *self.doc = preview;
            }
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let has_preview = self.transform_state.harmony_base_doc.is_some();
            if ui
                .add_enabled(has_preview, egui::Button::new("Apply Harmony"))
                .clicked()
            {
                if let Some(base) = self.transform_state.harmony_base_doc.take() {
                    self.history.push_snapshot("Color Harmony Shift", base);
                }
                self.transform_state.harmony_hue_deg = 0.0;
                self.transform_state.harmony_sat_pct = 0.0;
                self.transform_state.harmony_light_pct = 0.0;
            }
            if ui
                .add_enabled(has_preview, egui::Button::new("Reset"))
                .clicked()
            {
                if let Some(base) = self.transform_state.harmony_base_doc.take() {
                    *self.doc = base;
                }
                self.transform_state.harmony_hue_deg = 0.0;
                self.transform_state.harmony_sat_pct = 0.0;
                self.transform_state.harmony_light_pct = 0.0;
            }
        });
    }

    fn draw_object_styles(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Object Styles (Reusable Presets)").strong());
        ui.label(
            egui::RichText::new("Save Fill + Outline + Shadow presets and apply them in 1 click.")
                .small()
                .weak(),
        );
        ui.add_space(6.0);

        let can_save = self.selected_ids.len() == 1;
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.transform_state.new_style_name)
                    .hint_text("Style name...")
                    .desired_width(130.0),
            );
            if ui
                .add_enabled(can_save, egui::Button::new("Save Style"))
                .clicked()
            {
                if let Some(obj) = self.doc.find_object(self.selected_ids[0]).cloned() {
                    let name = if self.transform_state.new_style_name.trim().is_empty() {
                        format!("Style {}", self.transform_state.object_styles.len() + 1)
                    } else {
                        self.transform_state.new_style_name.trim().to_string()
                    };
                    self.transform_state.object_styles.push(ObjectStylePreset {
                        name,
                        style: obj.style,
                    });
                    save_object_styles(&self.transform_state.object_styles);
                    self.transform_state.new_style_name.clear();
                }
            }
        });

        ui.separator();
        let has_sel = !self.selected_ids.is_empty();
        let mut apply_idx: Option<usize> = None;
        let mut delete_idx: Option<usize> = None;

        egui::ScrollArea::vertical()
            .id_salt("object_styles_scroll")
            .show(ui, |ui| {
                for (i, preset) in self.transform_state.object_styles.iter().enumerate() {
                    ui.horizontal(|ui| {
                        // Mini color swatch representing the style
                        let (r, _) =
                            ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::hover());
                        let fill_c = match &preset.style.fill {
                            Some(FillStyle::Solid(c)) => egui::Color32::from_rgb(c.r, c.g, c.b),
                            Some(FillStyle::Fountain(ff)) => egui::Color32::from_rgb(
                                ff.start_color.r,
                                ff.start_color.g,
                                ff.start_color.b,
                            ),
                            Some(FillStyle::Pattern(p)) => egui::Color32::from_rgb(
                                p.foreground.r,
                                p.foreground.g,
                                p.foreground.b,
                            ),
                            Some(FillStyle::Mesh(m)) => egui::Color32::from_rgb(
                                m.top_left.r,
                                m.top_left.g,
                                m.top_left.b,
                            ),
                            None => egui::Color32::from_rgb(40, 42, 48),
                        };
                        let stroke_c = preset
                            .style
                            .stroke
                            .as_ref()
                            .map(|s| egui::Color32::from_rgb(s.color.r, s.color.g, s.color.b))
                            .unwrap_or(egui::Color32::from_rgb(90, 95, 105));
                        ui.painter().rect_filled(r, 3.0, fill_c);
                        ui.painter().rect_stroke(r, 3.0, egui::Stroke::new(1.5_f32, stroke_c));

                        ui.label(&preset.name);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("x").on_hover_text("Delete Style").clicked() {
                                delete_idx = Some(i);
                            }
                            if ui
                                .add_enabled(has_sel, egui::Button::new("Apply").small())
                                .clicked()
                            {
                                apply_idx = Some(i);
                            }
                        });
                    });
                }
            });

        if let Some(idx) = apply_idx {
            if let Some(preset) = self.transform_state.object_styles.get(idx).cloned() {
                let prev = self.doc.clone();
                for &id in self.selected_ids.iter() {
                    if let Some(t) = self.doc.find_object_mut(id) {
                        t.style = preset.style.clone();
                    }
                }
                self.history
                    .push_snapshot(format!("Apply Style '{}'", preset.name), prev);
            }
        }
        if let Some(idx) = delete_idx {
            if idx < self.transform_state.object_styles.len() {
                self.transform_state.object_styles.remove(idx);
                save_object_styles(&self.transform_state.object_styles);
            }
        }
    }

    fn draw_history_docker(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Undo History Timeline").strong());
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.history.can_undo(), egui::Button::new("Undo (Ctrl+Z)"))
                .clicked()
            {
                self.history.undo(self.doc);
                self.selected_ids.clear();
            }
            if ui
                .add_enabled(self.history.can_redo(), egui::Button::new("Redo"))
                .clicked()
            {
                self.history.redo(self.doc);
                self.selected_ids.clear();
            }
        });
        ui.separator();

        let undo_labels: Vec<String> = self
            .history
            .undo_labels()
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        let redo_labels: Vec<String> = self
            .history
            .redo_labels()
            .into_iter()
            .map(|s| s.to_string())
            .collect();

        let mut undo_n: Option<usize> = None;
        let mut redo_n: Option<usize> = None;

        egui::ScrollArea::vertical()
            .id_salt("history_docker_scroll")
            .show(ui, |ui| {
                if undo_labels.is_empty() && redo_labels.is_empty() {
                    ui.label(egui::RichText::new("(No edits recorded yet)").small().weak());
                    return;
                }
                let u_len = undo_labels.len();
                if u_len > 0 {
                    if ui
                        .selectable_label(false, "0. Initial Document State")
                        .on_hover_text("Click to undo all changes")
                        .clicked()
                    {
                        undo_n = Some(u_len);
                    }
                }
                for (i, label) in undo_labels.iter().enumerate() {
                    let is_current = i + 1 == u_len;
                    let text = format!("{}. {}", i + 1, label);
                    let resp = ui.selectable_label(is_current, text);
                    if resp.clicked() && !is_current {
                        // Jumping back to state after action `i` requires undoing `(u_len - 1 - i)` steps
                        undo_n = Some(u_len - 1 - i);
                    }
                }
                for (j, label) in redo_labels.iter().enumerate() {
                    let text = egui::RichText::new(format!("{}. {} (Redo)", u_len + j + 1, label))
                        .color(egui::Color32::from_rgb(135, 140, 150));
                    if ui.selectable_label(false, text).clicked() {
                        redo_n = Some(j + 1);
                    }
                }
            });

        if let Some(n) = undo_n {
            self.history.undo_steps(n, self.doc);
            self.selected_ids.clear();
        } else if let Some(n) = redo_n {
            self.history.redo_steps(n, self.doc);
            self.selected_ids.clear();
        }
    }
}

fn to_title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut cap_next = true;
    for ch in s.chars() {
        if ch.is_whitespace() {
            cap_next = true;
            out.push(ch);
        } else if cap_next {
            for uc in ch.to_uppercase() {
                out.push(uc);
            }
            cap_next = false;
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}
