use egui::{Color32, ColorImage, Key, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Vec2};
use kurbo::{Affine, Point, Shape};
use uuid::Uuid;
use vector_core::{
    apply_envelope_to_object, build_calligraphic_stroke_path, build_common_shape_object,
    build_common_shape_path, build_parallel_dimension_object, build_spiral_object,
    build_spiral_path, build_table_object, crop_active_page, ensure_envelope,
    erase_stroke_active_page, envelope_is_current, knife_cut_active_page,
    sculpt_object_with_brush, simplify_freehand_to_path, smart_fill_at,
    virtual_segment_delete_at, Color, ColorStop, CommonShapePreset, ContourDirection, Document,
    DropShadow, EllipseMode, FillStyle, FontEngine, FountainFill, FountainKind,
    FountainTransparency, Guideline, GuidelineOrientation, History, Node, NodeKind, ShapeKind,
    SpiralKind, StrokeStyle, SubPath, TextData, Unit, VectorObject, VectorPath,
};
use vector_render::{HybridRenderer, VectorRenderer, ViewportTransform};

use crate::tools::{
    apply_resize_drag, resize_handle_points, snap_bounds_with_guides, HandleKind, PickMode,
    SmartGuideLine, ToolKind,
};

#[derive(Debug, Clone)]
pub struct PenDraft {
    pub nodes: Vec<Node>,
    pub dragging_handle: bool,
    pub cursor_mm: Point,
}

#[derive(Debug, Clone)]
pub enum NodeDragTarget {
    Anchor { subpath: usize, node: usize },
    HandleIn { subpath: usize, node: usize },
    HandleOut { subpath: usize, node: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeParamHandle {
    RectCorner,
    EllipseStartAngle,
    EllipseEndAngle,
    PolygonInnerVertex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EyedropperMode {
    Sample,
    Apply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleSize {
    One,
    Three,
    Five,
}

impl SampleSize {
    pub fn radius(self) -> i32 {
        match self {
            SampleSize::One => 0,
            SampleSize::Three => 1,
            SampleSize::Five => 2,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            SampleSize::One => "1×1",
            SampleSize::Three => "3×3",
            SampleSize::Five => "5×5",
        }
    }
}

#[derive(Debug, Clone)]
pub enum GradientDragKind {
    Start,
    End,
    MiddleStop(usize),
    NewGradient(Point),
}

#[derive(Debug, Clone)]
pub enum TransparencyDragKind {
    Start,
    End,
    NewFade(Point),
}

#[derive(Debug, Clone)]
pub enum DragAction {
    Pan {
        start_pointer: Pos2,
        start_center_mm: (f64, f64),
    },
    CreateShape {
        kind: ToolKind,
        start_mm: Point,
        current_mm: Point,
    },
    Marquee {
        start_mm: Point,
        current_mm: Point,
    },
    MoveObjects {
        start_mm: Point,
        initial_objs: Vec<VectorObject>,
        snapshot_pushed: bool,
    },
    ResizeHandle {
        id: Uuid,
        handle: HandleKind,
        initial_obj: VectorObject,
        initial_bounds: kurbo::Rect,
        snapshot_pushed: bool,
    },
    RotateObject {
        id: Uuid,
        pivot_mm: Point,
        start_angle_rad: f64,
        initial_obj: VectorObject,
        snapshot_pushed: bool,
    },
    SkewObject {
        id: Uuid,
        edge: u8,
        start_mm: Point,
        initial_obj: VectorObject,
        snapshot_pushed: bool,
    },
    MovePivot {
        id: Uuid,
        initial_obj: VectorObject,
        snapshot_pushed: bool,
    },
    EditNode {
        id: Uuid,
        target: NodeDragTarget,
        initial_obj: VectorObject,
        snapshot_pushed: bool,
    },
    EnvelopeNode {
        id: Uuid,
        node: usize,
        initial_obj: VectorObject,
        snapshot_pushed: bool,
    },
    EditShapeParam {
        id: Uuid,
        param: ShapeParamHandle,
        initial_obj: VectorObject,
        snapshot_pushed: bool,
    },
    CreateGuideline {
        orientation: GuidelineOrientation,
        pos_mm: f64,
    },
    MoveGuideline {
        id: Uuid,
        orientation: GuidelineOrientation,
        initial_pos_mm: f64,
        snapshot_pushed: bool,
    },
    Freehand {
        points: Vec<Point>,
    },
    Calligraphic {
        points: Vec<Point>,
    },
    InteractiveGradient {
        id: Uuid,
        kind: GradientDragKind,
        initial_obj: VectorObject,
        snapshot_pushed: bool,
    },
    InteractiveTransparency {
        id: Uuid,
        kind: TransparencyDragKind,
        initial_obj: VectorObject,
        snapshot_pushed: bool,
    },
    InteractiveContour {
        id: Uuid,
        center_mm: Point,
        start_radius_mm: f64,
        current_mm: Point,
        initial_obj: VectorObject,
        snapshot_pushed: bool,
    },
    CropBox {
        start_mm: Point,
        current_mm: Point,
    },
    KnifeLine {
        start_mm: Point,
        current_mm: Point,
    },
    DimensionLine {
        start_mm: Point,
        current_mm: Point,
    },
    CreateTextFrame {
        start_mm: Point,
        current_mm: Point,
    },
    EraseStroke {
        points: Vec<Point>,
    },
    ResizeMulti {
        handle: HandleKind,
        initial_bounds: kurbo::Rect,
        initial_objs: Vec<VectorObject>,
        snapshot_pushed: bool,
    },
    RotateMulti {
        pivot_mm: Point,
        start_angle_rad: f64,
        initial_objs: Vec<VectorObject>,
        snapshot_pushed: bool,
    },
    DragRulerOrigin {
        current_mm: Point,
    },
    DropShadowDrag {
        id: Uuid,
        center_mm: Point,
        initial_obj: VectorObject,
        snapshot_pushed: bool,
    },
    SculptBrush {
        id: Uuid,
        roughen: bool,
        snapshot_pushed: bool,
    },
    TwoPointLine {
        start_mm: Point,
        current_mm: Point,
    },
    ConnectorLine {
        start_mm: Point,
        current_mm: Point,
        straight: bool,
    },
}

pub struct CanvasState {
    pub viewport: ViewportTransform,
    pub renderer: HybridRenderer,
    pub texture: Option<TextureHandle>,
    pub drag: Option<DragAction>,
    pub pick_mode: PickMode,
    pub cursor_world_mm: Point,
    pub pen_draft: Option<PenDraft>,
    /// Multi-selected Shape-tool nodes as `(subpath, node)` pairs.
    pub selected_nodes: Vec<(usize, usize)>,
    /// Highlighted Envelope-tool grid node (index into `EnvelopeData::grid`).
    pub selected_envelope_node: Option<usize>,
    pub selected_guideline_id: Option<Uuid>,
    pub selected_gradient_stop: Option<usize>,
    pub selected_mesh_corner: Option<u8>,
    pub editing_text_id: Option<Uuid>,
    pub focus_text_editor: bool,
    pub polygon_sides: u32,
    pub polygon_inner_ratio: f64,
    pub spiral_kind: SpiralKind,
    pub spiral_revolutions: usize,
    pub spiral_expansion_pct: f64,
    pub common_shape_preset: CommonShapePreset,
    pub sampled_color: Option<Color>,
    pub sampled_history: Vec<Color>,
    pub eyedropper_mode: EyedropperMode,
    pub eyedropper_sample_size: SampleSize,
    pub hover_local_px: Option<Vec2>,
    pub lock_aspect_ratio: bool,
    pub smart_fill_color: Color,
    pub smart_fill_outline: Option<Color>,
    pub crop_rect_mm: Option<kurbo::Rect>,
    pub eraser_radius_mm: f64,
    pub calligraphy_nib_mm: f64,
    pub calligraphy_angle_deg: f64,
    pub calligraphy_color: Color,
    pub table_cols: usize,
    pub table_rows: usize,
    pub context_menu_pos: Option<Pos2>,
    pub active_smart_guides: Vec<SmartGuideLine>,
    pub powerclip_frame_outline: Option<kurbo::BezPath>,
    pub pending_enter_powerclip: Option<Uuid>,
    pub ruler_origin_mm: Point,
    pub sculpt_radius_mm: f64,
    pub sculpt_strength: f64,
    pub bspline_points: Vec<Point>,
    pub sampled_attr_style: Option<(vector_core::Style, Option<(String, f64, bool, bool)>)>,
    pub last_frame_rgba: Vec<u8>,
    pub last_frame_size: (u32, u32),
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            viewport: ViewportTransform::new(800, 600),
            renderer: HybridRenderer::default(),
            texture: None,
            drag: None,
            pick_mode: PickMode::Resize,
            cursor_world_mm: Point::ZERO,
            pen_draft: None,
            selected_nodes: Vec::new(),
            selected_envelope_node: None,
            selected_guideline_id: None,
            selected_gradient_stop: None,
            selected_mesh_corner: Some(0),
            editing_text_id: None,
            focus_text_editor: false,
            polygon_sides: 5,
            polygon_inner_ratio: 1.0,
            spiral_kind: SpiralKind::Symmetrical,
            spiral_revolutions: 4,
            spiral_expansion_pct: 50.0,
            common_shape_preset: CommonShapePreset::ArrowRight,
            sampled_color: None,
            sampled_history: Vec::new(),
            eyedropper_mode: EyedropperMode::Sample,
            eyedropper_sample_size: SampleSize::One,
            hover_local_px: None,
            lock_aspect_ratio: true,
            smart_fill_color: Color::rgb(0, 174, 239),
            smart_fill_outline: Some(Color::BLACK),
            crop_rect_mm: None,
            eraser_radius_mm: 5.0,
            calligraphy_nib_mm: 6.0,
            calligraphy_angle_deg: 45.0,
            calligraphy_color: Color::BLACK,
            table_cols: 4,
            table_rows: 3,
            context_menu_pos: None,
            active_smart_guides: Vec::new(),
            powerclip_frame_outline: None,
            pending_enter_powerclip: None,
            ruler_origin_mm: Point::ZERO,
            sculpt_radius_mm: 12.0,
            sculpt_strength: 0.45,
            bspline_points: Vec::new(),
            sampled_attr_style: None,
            last_frame_rgba: Vec::new(),
            last_frame_size: (0, 0),
        }
    }
}

impl CanvasState {
    pub fn sample_frame_color(&self, local: Vec2) -> Option<Color> {
        let (w, h) = self.last_frame_size;
        if w == 0 || h == 0 || self.last_frame_rgba.is_empty() {
            return None;
        }
        let cx = local.x.round() as i32;
        let cy = local.y.round() as i32;
        let r = self.eyedropper_sample_size.radius();
        let (mut sr, mut sg, mut sb, mut count) = (0u32, 0u32, 0u32, 0u32);
        for dy in -r..=r {
            for dx in -r..=r {
                let x = (cx + dx).clamp(0, w as i32 - 1) as u32;
                let y = (cy + dy).clamp(0, h as i32 - 1) as u32;
                let idx = ((y * w + x) * 4) as usize;
                if idx + 2 < self.last_frame_rgba.len() {
                    sr += self.last_frame_rgba[idx] as u32;
                    sg += self.last_frame_rgba[idx + 1] as u32;
                    sb += self.last_frame_rgba[idx + 2] as u32;
                    count += 1;
                }
            }
        }
        if count == 0 {
            return None;
        }
        Some(Color::rgb(
            (sr / count) as u8,
            (sg / count) as u8,
            (sb / count) as u8,
        ))
    }

    pub fn zoom_to_page(&mut self, doc: &Document) {
        let page = doc.active_page();
        self.viewport.center_mm = (page.width_mm / 2.0, page.height_mm / 2.0);
        let zx = (self.viewport.width_px as f32 * 0.85) / page.width_mm as f32;
        let zy = (self.viewport.height_px as f32 * 0.85) / page.height_mm as f32;
        self.viewport.px_per_mm = zx.min(zy).clamp(0.2, 40.0);
    }

    pub fn zoom_to_all(&mut self, doc: &Document) {
        let mut union: Option<kurbo::Rect> = None;
        for obj in doc.all_objects_iter() {
            let b = obj.world_bounds();
            union = Some(match union {
                Some(u) => u.union(b),
                None => b,
            });
        }
        let Some(b) = union else {
            self.zoom_to_page(doc);
            return;
        };
        let cx = (b.x0 + b.x1) / 2.0;
        let cy = (b.y0 + b.y1) / 2.0;
        self.viewport.center_mm = (cx, cy);
        let w = b.width().max(10.0) as f32;
        let h = b.height().max(10.0) as f32;
        let zx = (self.viewport.width_px as f32 * 0.8) / w;
        let zy = (self.viewport.height_px as f32 * 0.8) / h;
        self.viewport.px_per_mm = zx.min(zy).clamp(0.2, 40.0);
    }

    pub fn commit_pen_draft(
        &mut self,
        doc: &mut Document,
        history: &mut History,
        selected_ids: &mut Vec<Uuid>,
        active_tool: &mut ToolKind,
        closed: bool,
    ) {
        let Some(draft) = self.pen_draft.take() else {
            return;
        };
        if draft.nodes.len() < 2 {
            return;
        }
        let vp = VectorPath {
            subpaths: vec![SubPath {
                nodes: draft.nodes,
                closed,
            }],
        };
        let bez = vp.to_kurbo();
        let bounds = bez.bounding_box();
        let cx = (bounds.x0 + bounds.x1) / 2.0;
        let cy = (bounds.y0 + bounds.y1) / 2.0;
        let mut centered = bez;
        centered.apply_affine(Affine::translate((-cx, -cy)));
        let centered_vp = VectorPath::from_kurbo(&centered);

        let count = doc.active_layer_mut().objects.len() + 1;
        let obj = VectorObject::new(format!("Curve {}", count), ShapeKind::Path(centered_vp), cx, cy);
        let id = obj.id;
        let prev = doc.clone();
        doc.active_layer_mut().objects.push(obj);
        history.push_snapshot("Draw Curve", prev);
        *selected_ids = vec![id];
        *active_tool = ToolKind::Pick;
        self.pick_mode = PickMode::Resize;
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        doc: &mut Document,
        history: &mut History,
        selected_ids: &mut Vec<Uuid>,
        active_tool: &mut ToolKind,
        fonts: &FontEngine,
    ) {
        if *active_tool != ToolKind::Shape {
            self.selected_nodes.clear();
        }
        if *active_tool != ToolKind::Envelope {
            self.selected_envelope_node = None;
        }
        // Drop node selections that no longer point into the current object
        // (e.g. after Ctrl+A while the Shape tool is active).
        if !self.selected_nodes.is_empty() {
            let valid = selected_ids.len() == 1
                && doc
                    .find_object(selected_ids[0])
                    .map(|o| match &o.shape {
                        ShapeKind::Path(vp) => self.selected_nodes.iter().all(|&(si, ni)| {
                            vp.subpaths
                                .get(si)
                                .and_then(|s| s.nodes.get(ni))
                                .is_some()
                        }),
                        _ => false,
                    })
                    .unwrap_or(false);
            if !valid {
                self.selected_nodes.clear();
            }
        }
        if let Some(idx) = self.selected_envelope_node {
            let valid = selected_ids.len() == 1
                && doc
                    .find_object(selected_ids[0])
                    .and_then(|o| o.envelope.as_ref())
                    .map(|e| idx < e.grid.len())
                    .unwrap_or(false);
            if !valid {
                self.selected_envelope_node = None;
            }
        }
        let full_rect = ui.available_rect_before_wrap();
        let ruler_size = 20.0_f32;
        let top_ruler_rect = Rect::from_min_max(
            Pos2::new(full_rect.min.x + ruler_size, full_rect.min.y),
            Pos2::new(full_rect.max.x, full_rect.min.y + ruler_size),
        );
        let left_ruler_rect = Rect::from_min_max(
            Pos2::new(full_rect.min.x, full_rect.min.y + ruler_size),
            Pos2::new(full_rect.min.x + ruler_size, full_rect.max.y),
        );
        let corner_rect = Rect::from_min_size(full_rect.min, Vec2::splat(ruler_size));
        let rect = Rect::from_min_max(
            Pos2::new(full_rect.min.x + ruler_size, full_rect.min.y + ruler_size),
            full_rect.max,
        );

        let w_px = (rect.width().max(1.0)) as u32;
        let h_px = (rect.height().max(1.0)) as u32;
        self.viewport.width_px = w_px;
        self.viewport.height_px = h_px;

        let corner_resp = ui
            .interact(
                corner_rect,
                ui.id().with("ruler_origin_corner"),
                Sense::click_and_drag(),
            )
            .on_hover_text("Drag to set Ruler Origin (0,0) — Double-click to reset");
        let top_ruler_resp = ui.interact(top_ruler_rect, ui.id().with("top_ruler"), Sense::drag());
        let left_ruler_resp = ui.interact(left_ruler_rect, ui.id().with("left_ruler"), Sense::drag());
        let response = ui.interact(rect, ui.id().with("canvas_area"), Sense::click_and_drag());

        if corner_resp.double_clicked() {
            self.ruler_origin_mm = Point::ZERO;
        } else if corner_resp.drag_started() {
            self.drag = Some(DragAction::DragRulerOrigin {
                current_mm: self.ruler_origin_mm,
            });
        } else if top_ruler_resp.drag_started() {
            self.drag = Some(DragAction::CreateGuideline {
                orientation: GuidelineOrientation::Horizontal,
                pos_mm: 0.0,
            });
        } else if left_ruler_resp.drag_started() {
            self.drag = Some(DragAction::CreateGuideline {
                orientation: GuidelineOrientation::Vertical,
                pos_mm: 0.0,
            });
        }

        if let Some(pos) = response.hover_pos() {
            let local = pos - rect.min;
            self.hover_local_px = Some(local);
            self.cursor_world_mm = self.viewport.screen_to_world(local.x, local.y);
            if let Some(ref mut draft) = self.pen_draft {
                draft.cursor_mm = self.cursor_world_mm;
            }
        } else {
            self.hover_local_px = None;
        }

        // Pen Tool keyboard finish/cancel
        if *active_tool == ToolKind::Pen && self.pen_draft.is_some() {
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                self.commit_pen_draft(doc, history, selected_ids, active_tool, false);
            } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.pen_draft = None;
            }
        }

        // B-Spline Tool keyboard finish/cancel
        if *active_tool == ToolKind::BSpline && !self.bspline_points.is_empty() {
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                self.commit_bspline(doc, history, selected_ids, active_tool);
            } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.bspline_points.clear();
            }
        }

        // Crop Tool keyboard apply/cancel
        if *active_tool == ToolKind::Crop && self.crop_rect_mm.is_some() {
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                if let Some(cr) = self.crop_rect_mm.take() {
                    let prev = doc.clone();
                    if crop_active_page(doc, fonts, cr) {
                        history.push_snapshot("Crop Objects", prev);
                        selected_ids.clear();
                    }
                }
            } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.crop_rect_mm = None;
            }
        }

        if response.hovered() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let factor = if scroll > 0.0 { 1.1 } else { 1.0 / 1.1 };
                self.viewport.px_per_mm = (self.viewport.px_per_mm * factor).clamp(0.15, 60.0);
            }
        }

        self.handle_pointer(ui, &rect, &response, doc, history, selected_ids, active_tool, fonts);

        let rgba = self.renderer.render_document(doc, &self.viewport, fonts);
        self.last_frame_rgba = rgba.to_vec();
        self.last_frame_size = (w_px, h_px);
        let image = ColorImage::from_rgba_unmultiplied([w_px as usize, h_px as usize], rgba);
        match &mut self.texture {
            Some(tex) => tex.set(image, TextureOptions::LINEAR),
            None => {
                self.texture = Some(ui.ctx().load_texture("canvas_tex", image, TextureOptions::LINEAR));
            }
        }
        if let Some(tex) = &self.texture {
            ui.painter().image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        self.draw_overlays(ui, &rect, doc, selected_ids, *active_tool, fonts);
        self.draw_inline_text_editor(ui, &rect, doc, history, fonts);
        self.draw_rulers(ui, corner_rect, top_ruler_rect, left_ruler_rect);
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_pointer(
        &mut self,
        ui: &egui::Ui,
        rect: &Rect,
        response: &egui::Response,
        doc: &mut Document,
        history: &mut History,
        selected_ids: &mut Vec<Uuid>,
        active_tool: &mut ToolKind,
        fonts: &FontEngine,
    ) {
        if !ui.is_enabled() {
            return;
        }
        let pointer_pos = ui.input(|i| i.pointer.interact_pos());
        let middle_down = ui.input(|i| i.pointer.button_down(egui::PointerButton::Middle));
        let primary_pressed = response.drag_started_by(egui::PointerButton::Primary)
            || (response.hovered() && ui.input(|i| i.pointer.primary_pressed()));
        let secondary_pressed = response.hovered() && ui.input(|i| i.pointer.secondary_pressed());
        let primary_down = ui.input(|i| i.pointer.primary_down());
        let primary_released = ui.input(|i| i.pointer.primary_released());
        let shift = ui.input(|i| i.modifiers.shift);
        let alt = ui.input(|i| i.modifiers.alt);

        if middle_down {
            if self.drag.is_none() {
                if let Some(pos) = pointer_pos {
                    self.drag = Some(DragAction::Pan {
                        start_pointer: pos,
                        start_center_mm: self.viewport.center_mm,
                    });
                }
            }
            if let (Some(DragAction::Pan { start_pointer, start_center_mm }), Some(pos)) =
                (&self.drag, pointer_pos)
            {
                let dx = (pos.x - start_pointer.x) / self.viewport.px_per_mm;
                let dy = (pos.y - start_pointer.y) / self.viewport.px_per_mm;
                self.viewport.center_mm = (start_center_mm.0 - dx as f64, start_center_mm.1 - dy as f64);
            }
            return;
        } else if matches!(self.drag, Some(DragAction::Pan { .. })) {
            self.drag = None;
        }

        let Some(pos) = pointer_pos else {
            if primary_released {
                self.finish_drag(doc, history, selected_ids, active_tool, alt, fonts);
            }
            return;
        };

        let local = pos - rect.min;
        let world_pt = self.viewport.screen_to_world(local.x, local.y);
        let tol_mm = (7.0 / self.viewport.px_per_mm) as f64;

        // Right-click in Eyedropper Apply mode -> apply sampled color to Outline!
        if secondary_pressed && *active_tool == ToolKind::Eyedropper {
            let eff_mode = if shift {
                EyedropperMode::Sample
            } else {
                self.eyedropper_mode
            };
            if eff_mode == EyedropperMode::Apply {
                if let (Some(c), Some(hit_id)) = (self.sampled_color, doc.hit_test_top(world_pt, tol_mm)) {
                    let prev = doc.clone();
                    if let Some(obj) = doc.find_object_mut(hit_id) {
                        let existing = obj.style.stroke.clone();
                        let mut next = existing.unwrap_or_else(|| StrokeStyle::solid(c, 0.35));
                        next.color = c;
                        next.width_mm = next.width_mm.max(0.35);
                        obj.style.stroke = Some(next);
                    }
                    history.push_snapshot("Eyedropper Apply Outline", prev);
                }
            }
            return;
        }

        // Right-click in Pick Tool -> open CorelDRAW Context Menu!
        if secondary_pressed && *active_tool == ToolKind::Pick {
            if let Some(hit_id) = doc.hit_test_top(world_pt, tol_mm) {
                if !selected_ids.contains(&hit_id) {
                    *selected_ids = vec![hit_id];
                    self.pick_mode = PickMode::Resize;
                }
            }
            self.context_menu_pos = pointer_pos;
            return;
        }

        if primary_pressed {
            self.context_menu_pos = None;
        }

        if primary_pressed && self.drag.is_none() {
            match *active_tool {
                ToolKind::Crop => {
                    self.drag = Some(DragAction::CropBox {
                        start_mm: world_pt,
                        current_mm: world_pt,
                    });
                }
                ToolKind::Knife => {
                    self.drag = Some(DragAction::KnifeLine {
                        start_mm: world_pt,
                        current_mm: world_pt,
                    });
                }
                ToolKind::Eraser => {
                    self.drag = Some(DragAction::EraseStroke {
                        points: vec![world_pt],
                    });
                }
                ToolKind::VirtualSegmentDelete => {
                    let prev = doc.clone();
                    if virtual_segment_delete_at(doc, fonts, world_pt, tol_mm * 1.4) {
                        history.push_snapshot("Virtual Segment Delete", prev);
                    }
                }
                ToolKind::SmartFill => {
                    if let Some(obj) = smart_fill_at(
                        doc,
                        fonts,
                        world_pt,
                        self.smart_fill_color,
                        self.smart_fill_outline,
                    ) {
                        let id = obj.id;
                        let prev = doc.clone();
                        doc.active_layer_mut().objects.push(obj);
                        history.push_snapshot("Smart Fill", prev);
                        *selected_ids = vec![id];
                    }
                }
                ToolKind::Zoom => {
                    let factor = if shift { 1.0 / 1.4 } else { 1.4 };
                    self.viewport.center_mm = (world_pt.x, world_pt.y);
                    self.viewport.px_per_mm = (self.viewport.px_per_mm * factor).clamp(0.15, 60.0);
                }
                ToolKind::Rectangle
                | ToolKind::Ellipse
                | ToolKind::Polygon
                | ToolKind::Spiral
                | ToolKind::CommonShape
                | ToolKind::Table => {
                    self.drag = Some(DragAction::CreateShape {
                        kind: *active_tool,
                        start_mm: world_pt,
                        current_mm: world_pt,
                    });
                }
                ToolKind::Dimension => {
                    self.drag = Some(DragAction::DimensionLine {
                        start_mm: world_pt,
                        current_mm: world_pt,
                    });
                }
                ToolKind::Connector => {
                    let start = doc
                        .hit_test_top(world_pt, tol_mm)
                        .and_then(|id| doc.find_object(id))
                        .map(|o| o.world_center())
                        .unwrap_or(world_pt);
                    self.drag = Some(DragAction::ConnectorLine {
                        start_mm: start,
                        current_mm: world_pt,
                        straight: shift,
                    });
                }
                ToolKind::Freehand => {
                    self.drag = Some(DragAction::Freehand {
                        points: vec![world_pt],
                    });
                }
                ToolKind::TwoPointLine => {
                    self.drag = Some(DragAction::TwoPointLine {
                        start_mm: world_pt,
                        current_mm: world_pt,
                    });
                }
                ToolKind::BSpline => {
                    if response.double_clicked() && self.bspline_points.len() >= 2 {
                        self.commit_bspline(doc, history, selected_ids, active_tool);
                    } else {
                        self.bspline_points.push(world_pt);
                    }
                }
                ToolKind::CalligraphicPen => {
                    self.drag = Some(DragAction::Calligraphic {
                        points: vec![world_pt],
                    });
                }
                ToolKind::Contour => {
                    let target_id = doc
                        .hit_test_top(world_pt, tol_mm)
                        .or_else(|| selected_ids.first().copied());
                    if let Some(tid) = target_id {
                        *selected_ids = vec![tid];
                        if let Some(obj) = doc.find_object(tid).cloned() {
                            if !matches!(obj.shape, ShapeKind::Bitmap(_) | ShapeKind::Group(_)) {
                                let center = obj.world_center();
                                let start_r = center.distance(world_pt);
                                self.drag = Some(DragAction::InteractiveContour {
                                    id: tid,
                                    center_mm: center,
                                    start_radius_mm: start_r,
                                    current_mm: world_pt,
                                    initial_obj: obj,
                                    snapshot_pushed: false,
                                });
                            }
                        }
                    }
                }
                ToolKind::DropShadow => {
                    let target_id = doc
                        .hit_test_top(world_pt, tol_mm)
                        .or_else(|| selected_ids.first().copied());
                    if let Some(tid) = target_id {
                        *selected_ids = vec![tid];
                        if let Some(obj) = doc.find_object(tid).cloned() {
                            let center = obj.world_center();
                            self.drag = Some(DragAction::DropShadowDrag {
                                id: tid,
                                center_mm: center,
                                initial_obj: obj,
                                snapshot_pushed: false,
                            });
                        }
                    }
                }
                ToolKind::Smooth | ToolKind::Roughen => {
                    let roughen = *active_tool == ToolKind::Roughen;
                    let target_id = selected_ids
                        .first()
                        .copied()
                        .or_else(|| doc.hit_test_top(world_pt, tol_mm));
                    if let Some(tid) = target_id {
                        *selected_ids = vec![tid];
                        let prev_doc = doc.clone();
                        let mut pushed = false;
                        if let Some(obj) = doc.find_object_mut(tid) {
                            if sculpt_object_with_brush(
                                obj,
                                fonts,
                                world_pt,
                                self.sculpt_radius_mm,
                                self.sculpt_strength,
                                roughen,
                            ) {
                                history.push_snapshot(
                                    if roughen { "Roughen Brush" } else { "Smooth Brush" },
                                    prev_doc,
                                );
                                pushed = true;
                            }
                        }
                        self.drag = Some(DragAction::SculptBrush {
                            id: tid,
                            roughen,
                            snapshot_pushed: pushed,
                        });
                    }
                }
                ToolKind::InteractiveFill => {
                    self.handle_interactive_fill_press(
                        world_pt,
                        local,
                        tol_mm,
                        response.double_clicked(),
                        doc,
                        history,
                        selected_ids,
                    );
                }
                ToolKind::Transparency => {
                    self.handle_transparency_press(world_pt, local, tol_mm, doc, selected_ids);
                }
                ToolKind::AttributesEyedropper => {
                    if let Some(hit_id) = doc.hit_test_top(world_pt, tol_mm) {
                        let sample_now = shift || self.sampled_attr_style.is_none();
                        if sample_now {
                            if let Some(src) = doc.find_object(hit_id) {
                                let txt_fmt = if let ShapeKind::Text(ref td) = src.shape {
                                    Some((td.font_family.clone(), td.font_size_mm, td.bold, td.italic))
                                } else {
                                    None
                                };
                                self.sampled_attr_style = Some((src.style.clone(), txt_fmt));
                                *selected_ids = vec![hit_id];
                            }
                        } else if let Some((ref st, ref txt_fmt)) = self.sampled_attr_style.clone() {
                            let prev = doc.clone();
                            if let Some(target) = doc.find_object_mut(hit_id) {
                                target.style = st.clone();
                                if let (Some((fam, sz, b, it)), ShapeKind::Text(ref mut td)) =
                                    (txt_fmt, &mut target.shape)
                                {
                                    td.font_family = fam.clone();
                                    td.font_size_mm = *sz;
                                    td.bold = *b;
                                    td.italic = *it;
                                }
                                history.push_snapshot("Apply Attributes Eyedropper", prev);
                                *selected_ids = vec![hit_id];
                            }
                        }
                    }
                }
                ToolKind::Eyedropper => {
                    let eff_mode = if shift {
                        EyedropperMode::Sample
                    } else {
                        self.eyedropper_mode
                    };
                    match eff_mode {
                        EyedropperMode::Sample => {
                            if let Some(c) = self.sample_frame_color(local) {
                                self.sampled_color = Some(c);
                                self.sampled_history.retain(|&x| x != c);
                                self.sampled_history.insert(0, c);
                                self.sampled_history.truncate(10);
                                self.eyedropper_mode = EyedropperMode::Apply;
                            }
                        }
                        EyedropperMode::Apply => {
                            if let (Some(c), Some(hit_id)) =
                                (self.sampled_color, doc.hit_test_top(world_pt, tol_mm))
                            {
                                let prev = doc.clone();
                                if let Some(obj) = doc.find_object_mut(hit_id) {
                                    obj.style.fill = Some(FillStyle::Solid(c));
                                }
                                history.push_snapshot("Eyedropper Apply Fill", prev);
                                *selected_ids = vec![hit_id];
                            }
                        }
                    }
                }
                ToolKind::Pen => {
                    self.handle_pen_press(world_pt, doc, history, selected_ids, active_tool);
                }
                ToolKind::Text => {
                    if let Some(hit_id) = doc.hit_test_top(world_pt, tol_mm) {
                        if let Some(obj) = doc.find_object(hit_id) {
                            if matches!(obj.shape, ShapeKind::Text(_)) {
                                *selected_ids = vec![hit_id];
                                self.editing_text_id = Some(hit_id);
                                self.focus_text_editor = true;
                                return;
                            }
                        }
                    }
                    self.drag = Some(DragAction::CreateTextFrame {
                        start_mm: world_pt,
                        current_mm: world_pt,
                    });
                }
                ToolKind::Shape => {
                    self.handle_shape_tool_press(
                        world_pt,
                        local,
                        tol_mm,
                        response.double_clicked(),
                        shift,
                        doc,
                        history,
                        selected_ids,
                    );
                }
                ToolKind::Envelope => {
                    self.handle_envelope_press(
                        world_pt,
                        local,
                        tol_mm,
                        doc,
                        history,
                        selected_ids,
                        fonts,
                    );
                }
                ToolKind::Pick => {
                    // 1. Single-selected object handles
                    if selected_ids.len() == 1 {
                        let sel_id = selected_ids[0];
                        if let Some(obj) = doc.find_object(sel_id).cloned() {
                            if let Some(handle) = self.hit_test_handles(&obj, local, fonts) {
                                match handle {
                                    HandleKind::Pivot => {
                                        self.drag = Some(DragAction::MovePivot {
                                            id: sel_id,
                                            initial_obj: obj,
                                            snapshot_pushed: false,
                                        });
                                    }
                                    HandleKind::RotateCorner(_) => {
                                        let pivot = obj.world_pivot();
                                        let angle = (world_pt.y - pivot.y).atan2(world_pt.x - pivot.x);
                                        self.drag = Some(DragAction::RotateObject {
                                            id: sel_id,
                                            pivot_mm: pivot,
                                            start_angle_rad: angle,
                                            initial_obj: obj,
                                            snapshot_pushed: false,
                                        });
                                    }
                                    HandleKind::SkewEdge(edge) => {
                                        self.drag = Some(DragAction::SkewObject {
                                            id: sel_id,
                                            edge,
                                            start_mm: world_pt,
                                            initial_obj: obj,
                                            snapshot_pushed: false,
                                        });
                                    }
                                    _ => {
                                        let bounds = fonts.object_world_bounds(&obj);
                                        self.drag = Some(DragAction::ResizeHandle {
                                            id: sel_id,
                                            handle,
                                            initial_obj: obj,
                                            initial_bounds: bounds,
                                            snapshot_pushed: false,
                                        });
                                    }
                                }
                                return;
                            }
                        }
                    }

                    // 1b. Multi-selected objects handles (Resize & Rotate)
                    if selected_ids.len() >= 2 {
                        if let Some(u) = selection_union_bounds(doc, selected_ids, fonts) {
                            if let Some(handle) = self.hit_test_multi_handles(u, local) {
                                let initial_objs: Vec<VectorObject> = selected_ids
                                    .iter()
                                    .filter_map(|&id| doc.find_object(id).cloned())
                                    .collect();
                                match handle {
                                    HandleKind::RotateCorner(_) => {
                                        let pivot = Point::new((u.x0 + u.x1) / 2.0, (u.y0 + u.y1) / 2.0);
                                        let start_angle = (world_pt.y - pivot.y).atan2(world_pt.x - pivot.x);
                                        self.drag = Some(DragAction::RotateMulti {
                                            pivot_mm: pivot,
                                            start_angle_rad: start_angle,
                                            initial_objs,
                                            snapshot_pushed: false,
                                        });
                                    }
                                    _ => {
                                        self.drag = Some(DragAction::ResizeMulti {
                                            handle,
                                            initial_bounds: u,
                                            initial_objs,
                                            snapshot_pushed: false,
                                        });
                                    }
                                }
                                return;
                            }
                        }
                    }

                    // 2. Hit test objects
                    if let Some(hit_id) = doc.hit_test_top(world_pt, tol_mm) {
                        self.selected_guideline_id = None;
                        if response.double_clicked() {
                            if let Some(obj) = doc.find_object(hit_id) {
                                if matches!(obj.shape, ShapeKind::Text(_)) {
                                    *selected_ids = vec![hit_id];
                                    self.editing_text_id = Some(hit_id);
                                    self.focus_text_editor = true;
                                    return;
                                }
                                if !obj.powerclip_contents.is_empty()
                                    && self.powerclip_frame_outline.is_none()
                                {
                                    self.pending_enter_powerclip = Some(hit_id);
                                    return;
                                }
                            }
                        }
                        if shift {
                            if let Some(pos_idx) = selected_ids.iter().position(|&id| id == hit_id) {
                                selected_ids.remove(pos_idx);
                            } else {
                                selected_ids.push(hit_id);
                            }
                            self.pick_mode = PickMode::Resize;
                        } else {
                            if !selected_ids.contains(&hit_id) {
                                *selected_ids = vec![hit_id];
                                self.pick_mode = PickMode::Resize;
                            }
                            let initial_objs: Vec<VectorObject> = selected_ids
                                .iter()
                                .filter_map(|&id| doc.find_object(id).cloned())
                                .collect();
                            self.drag = Some(DragAction::MoveObjects {
                                start_mm: world_pt,
                                initial_objs,
                                snapshot_pushed: false,
                            });
                        }
                    } else {
                        self.editing_text_id = None;
                        // Check if user clicked on a Guideline (CorelDRAW: click-drag to move, red when selected)
                        let hit_guide = doc.active_page().guidelines.iter().find(|g| match g.orientation {
                            GuidelineOrientation::Horizontal => {
                                let (_, sy) = self.viewport.world_to_screen(Point::new(0.0, g.pos_mm));
                                (local.y - sy).abs() <= 6.0
                            }
                            GuidelineOrientation::Vertical => {
                                let (sx, _) = self.viewport.world_to_screen(Point::new(g.pos_mm, 0.0));
                                (local.x - sx).abs() <= 6.0
                            }
                        }).cloned();

                        if let Some(g) = hit_guide {
                            selected_ids.clear();
                            self.selected_guideline_id = Some(g.id);
                            self.drag = Some(DragAction::MoveGuideline {
                                id: g.id,
                                orientation: g.orientation,
                                initial_pos_mm: g.pos_mm,
                                snapshot_pushed: false,
                            });
                        } else {
                            self.selected_guideline_id = None;
                            if !shift {
                                selected_ids.clear();
                                self.pick_mode = PickMode::Resize;
                            }
                            self.drag = Some(DragAction::Marquee {
                                start_mm: world_pt,
                                current_mm: world_pt,
                            });
                        }
                    }
                }
            }
        }

        // Update active drag / Pen handle drag
        if primary_down {
            if *active_tool == ToolKind::Pen {
                if let Some(ref mut draft) = self.pen_draft {
                    if draft.dragging_handle {
                        if let Some(last) = draft.nodes.last_mut() {
                            let dx = world_pt.x - last.pos[0];
                            let dy = world_pt.y - last.pos[1];
                            if dx.hypot(dy) > 1.0 {
                                last.kind = NodeKind::Symmetrical;
                                last.handle_out = Some([dx, dy]);
                                last.handle_in = Some([-dx, -dy]);
                            }
                        }
                    }
                }
            }

            let mut push_snap: Option<(&'static str, Vec<VectorObject>)> = None;
            match &mut self.drag {
                Some(DragAction::CreateShape { current_mm, .. })
                | Some(DragAction::Marquee { current_mm, .. }) => {
                    *current_mm = world_pt;
                }
                Some(DragAction::CropBox {
                    start_mm,
                    current_mm,
                }) => {
                    *current_mm = world_pt;
                    self.crop_rect_mm = Some(kurbo::Rect::from_points(*start_mm, *current_mm));
                }
                Some(DragAction::KnifeLine { current_mm, .. })
                | Some(DragAction::DimensionLine { current_mm, .. })
                | Some(DragAction::CreateTextFrame { current_mm, .. }) => {
                    *current_mm = world_pt;
                }
                Some(DragAction::EraseStroke { points }) => {
                    if points
                        .last()
                        .map(|p| p.distance(world_pt) > 0.8)
                        .unwrap_or(true)
                    {
                        points.push(world_pt);
                    }
                }
                Some(DragAction::ResizeMulti {
                    handle,
                    initial_bounds,
                    initial_objs,
                    snapshot_pushed,
                }) => {
                    if !*snapshot_pushed {
                        *snapshot_pushed = true;
                        push_snap = Some(("Resize Selection", initial_objs.clone()));
                    }
                    let effective_lock = self.lock_aspect_ratio ^ shift;
                    let (sx, sy, ax, ay) = compute_multi_resize_transform(
                        *initial_bounds,
                        *handle,
                        world_pt,
                        effective_lock,
                    );
                    let xf = Affine::translate((ax, ay))
                        * Affine::scale_non_uniform(sx, sy)
                        * Affine::translate((-ax, -ay));
                    for orig in initial_objs.iter() {
                        if let Some(obj) = doc.find_object_mut(orig.id) {
                            *obj = orig.clone();
                            obj.set_affine(xf * orig.affine());
                        }
                    }
                }
                Some(DragAction::RotateMulti {
                    pivot_mm,
                    start_angle_rad,
                    initial_objs,
                    snapshot_pushed,
                }) => {
                    let cur_angle = (world_pt.y - pivot_mm.y).atan2(world_pt.x - pivot_mm.x);
                    let mut delta = cur_angle - *start_angle_rad;
                    if ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
                        let step = 15.0_f64.to_radians();
                        delta = (delta / step).round() * step;
                    }
                    if !*snapshot_pushed {
                        *snapshot_pushed = true;
                        push_snap = Some(("Rotate Selection", initial_objs.clone()));
                    }
                    let xf = Affine::translate((pivot_mm.x, pivot_mm.y))
                        * Affine::rotate(delta)
                        * Affine::translate((-pivot_mm.x, -pivot_mm.y));
                    for orig in initial_objs.iter() {
                        if let Some(obj) = doc.find_object_mut(orig.id) {
                            *obj = orig.clone();
                            obj.set_affine(xf * orig.affine());
                        }
                    }
                }
                Some(DragAction::MoveObjects {
                    start_mm,
                    initial_objs,
                    snapshot_pushed,
                }) => {
                    let raw_dx = world_pt.x - start_mm.x;
                    let raw_dy = world_pt.y - start_mm.y;
                    if raw_dx.abs() > 0.2 || raw_dy.abs() > 0.2 {
                        let snap_tol = (6.0 / self.viewport.px_per_mm) as f64;
                        let mut union_b: Option<kurbo::Rect> = None;
                        for orig in initial_objs.iter() {
                            let b = fonts.object_world_bounds(orig);
                            union_b = Some(match union_b {
                                Some(u) => u.union(b),
                                None => b,
                            });
                        }
                        let (dx, dy, guides) = if let Some(ub) = union_b {
                            let moved_b = kurbo::Rect::new(
                                ub.x0 + raw_dx,
                                ub.y0 + raw_dy,
                                ub.x1 + raw_dx,
                                ub.y1 + raw_dy,
                            );
                            let (sdx, sdy, g) =
                                snap_bounds_with_guides(moved_b, doc, fonts, selected_ids, snap_tol);
                            (raw_dx + sdx, raw_dy + sdy, g)
                        } else {
                            (raw_dx, raw_dy, Vec::new())
                        };
                        self.active_smart_guides = guides;
                        if !*snapshot_pushed {
                            *snapshot_pushed = true;
                            push_snap = Some(("Move Objects", initial_objs.clone()));
                        }
                        for orig in initial_objs.iter() {
                            if let Some(obj) = doc.find_object_mut(orig.id) {
                                *obj = orig.clone();
                                obj.translate(dx, dy);
                            }
                        }
                    }
                }
                Some(DragAction::CreateGuideline {
                    orientation,
                    pos_mm,
                }) => {
                    *pos_mm = match orientation {
                        GuidelineOrientation::Horizontal => world_pt.y,
                        GuidelineOrientation::Vertical => world_pt.x,
                    };
                }
                Some(DragAction::MoveGuideline {
                    id,
                    orientation,
                    initial_pos_mm,
                    snapshot_pushed,
                }) => {
                    let new_pos = match orientation {
                        GuidelineOrientation::Horizontal => world_pt.y,
                        GuidelineOrientation::Vertical => world_pt.x,
                    };
                    if (new_pos - *initial_pos_mm).abs() > 0.2 {
                        if !*snapshot_pushed {
                            *snapshot_pushed = true;
                            let mut prev_doc = doc.clone();
                            if let Some(g) = prev_doc
                                .active_page_mut()
                                .guidelines
                                .iter_mut()
                                .find(|g| g.id == *id)
                            {
                                g.pos_mm = *initial_pos_mm;
                            }
                            history.push_snapshot("Move Guideline", prev_doc);
                        }
                        if let Some(g) = doc
                            .active_page_mut()
                            .guidelines
                            .iter_mut()
                            .find(|g| g.id == *id)
                        {
                            g.pos_mm = new_pos;
                        }
                    }
                }
                Some(DragAction::EditShapeParam {
                    id,
                    param,
                    initial_obj,
                    snapshot_pushed,
                }) => {
                    let local_pt = initial_obj.affine().inverse() * world_pt;
                    if !*snapshot_pushed {
                        *snapshot_pushed = true;
                        push_snap = Some(("Edit Shape (F10)", vec![initial_obj.clone()]));
                    }
                    if let Some(obj) = doc.find_object_mut(*id) {
                        match (&mut obj.shape, *param) {
                            (
                                ShapeKind::Rectangle {
                                    width,
                                    height,
                                    corner_radius,
                                    ..
                                },
                                ShapeParamHandle::RectCorner,
                            ) => {
                                let hw = width.abs() * 0.5;
                                let hh = height.abs() * 0.5;
                                let dx = (hw - local_pt.x.abs()).max(0.0);
                                let dy = (hh - local_pt.y.abs()).max(0.0);
                                *corner_radius = dx.max(dy).clamp(0.0, hw.min(hh));
                            }
                            (
                                ShapeKind::Ellipse {
                                    width,
                                    height,
                                    start_angle_deg,
                                    end_angle_deg,
                                    mode,
                                },
                                ShapeParamHandle::EllipseStartAngle
                                | ShapeParamHandle::EllipseEndAngle,
                            ) => {
                                let rx = (width.abs() * 0.5).max(0.5);
                                let ry = (height.abs() * 0.5).max(0.5);
                                let nx = local_pt.x / rx;
                                let ny = local_pt.y / ry;
                                let angle = ny.atan2(nx).to_degrees().rem_euclid(360.0);
                                let inside = (nx * nx + ny * ny) <= 1.05;
                                *mode = if inside {
                                    EllipseMode::Pie
                                } else {
                                    EllipseMode::Arc
                                };
                                match *param {
                                    ShapeParamHandle::EllipseStartAngle => {
                                        *start_angle_deg = angle;
                                    }
                                    ShapeParamHandle::EllipseEndAngle => {
                                        *end_angle_deg = angle;
                                    }
                                    _ => {}
                                }
                            }
                            (
                                ShapeKind::Polygon {
                                    width,
                                    height,
                                    inner_ratio,
                                    ..
                                },
                                ShapeParamHandle::PolygonInnerVertex,
                            ) => {
                                let rx = (width.abs() * 0.5).max(0.5);
                                let ry = (height.abs() * 0.5).max(0.5);
                                let norm = ((local_pt.x / rx).powi(2) + (local_pt.y / ry).powi(2))
                                    .sqrt();
                                *inner_ratio = norm.clamp(0.15, 1.0);
                            }
                            _ => {}
                        }
                    }
                }
                Some(DragAction::InteractiveTransparency {
                    id,
                    kind,
                    initial_obj,
                    snapshot_pushed,
                }) => {
                    let local_pt = initial_obj.affine().inverse() * world_pt;
                    if !*snapshot_pushed {
                        *snapshot_pushed = true;
                        push_snap = Some(("Interactive Transparency", vec![initial_obj.clone()]));
                    }
                    if let Some(obj) = doc.find_object_mut(*id) {
                        let bounds = obj.shape.local_bounds();
                        match *kind {
                            TransparencyDragKind::NewFade(start_local) => {
                                if start_local.distance(local_pt) > 0.5 {
                                    let (tkind, so, eo) = match &initial_obj.style.transparency {
                                        Some(ft) => (ft.kind, ft.start_opacity, ft.end_opacity),
                                        None => (FountainKind::Linear, 1.0, 0.0),
                                    };
                                    obj.style.transparency = Some(FountainTransparency {
                                        kind: tkind,
                                        start_opacity: so,
                                        end_opacity: eo,
                                        angle_deg: 0.0,
                                        start_pt: Some([start_local.x, start_local.y]),
                                        end_pt: Some([local_pt.x, local_pt.y]),
                                    });
                                }
                            }
                            TransparencyDragKind::Start => {
                                if let Some(ref mut ft) = obj.style.transparency {
                                    let (_, ep1) = ft.effective_endpoints(bounds);
                                    ft.start_pt = Some([local_pt.x, local_pt.y]);
                                    ft.end_pt = Some([ep1.x, ep1.y]);
                                }
                            }
                            TransparencyDragKind::End => {
                                if let Some(ref mut ft) = obj.style.transparency {
                                    let (ep0, _) = ft.effective_endpoints(bounds);
                                    ft.start_pt = Some([ep0.x, ep0.y]);
                                    ft.end_pt = Some([local_pt.x, local_pt.y]);
                                }
                            }
                        }
                    }
                }
                Some(DragAction::Freehand { points })
                | Some(DragAction::Calligraphic { points }) => {
                    if points
                        .last()
                        .map(|p| p.distance(world_pt) > 0.8)
                        .unwrap_or(true)
                    {
                        points.push(world_pt);
                    }
                }
                Some(DragAction::InteractiveGradient {
                    id,
                    kind,
                    initial_obj,
                    snapshot_pushed,
                }) => {
                    let local_pt = initial_obj.affine().inverse() * world_pt;
                    if !*snapshot_pushed {
                        *snapshot_pushed = true;
                        push_snap = Some(("Interactive Fill", vec![initial_obj.clone()]));
                    }
                    if let Some(obj) = doc.find_object_mut(*id) {
                        let bounds = obj.shape.local_bounds();
                        match *kind {
                            GradientDragKind::NewGradient(start_local) => {
                                if start_local.distance(local_pt) > 0.5 {
                                    let (gkind, stops) = match &initial_obj.style.fill {
                                        Some(FillStyle::Fountain(ff)) => {
                                            (ff.kind, ff.effective_stops())
                                        }
                                        Some(FillStyle::Solid(c)) => (
                                            FountainKind::Linear,
                                            vec![
                                                ColorStop { offset: 0.0, color: *c },
                                                ColorStop { offset: 1.0, color: Color::WHITE },
                                            ],
                                        ),
                                        Some(FillStyle::Pattern(pat)) => (
                                            FountainKind::Linear,
                                            vec![
                                                ColorStop { offset: 0.0, color: pat.foreground },
                                                ColorStop { offset: 1.0, color: pat.background },
                                            ],
                                        ),
                                        Some(FillStyle::Mesh(m)) => (
                                            FountainKind::Linear,
                                            vec![
                                                ColorStop { offset: 0.0, color: m.top_left },
                                                ColorStop { offset: 1.0, color: m.bottom_right },
                                            ],
                                        ),
                                        None => (
                                            FountainKind::Linear,
                                            vec![
                                                ColorStop { offset: 0.0, color: Color::BLUE },
                                                ColorStop { offset: 1.0, color: Color::WHITE },
                                            ],
                                        ),
                                    };
                                    let angle_deg = (local_pt.y - start_local.y)
                                        .atan2(local_pt.x - start_local.x)
                                        .to_degrees();
                                    let mut ff = FountainFill {
                                        kind: gkind,
                                        start_color: stops[0].color,
                                        end_color: stops.last().unwrap().color,
                                        angle_deg,
                                        start_pt: Some([start_local.x, start_local.y]),
                                        end_pt: Some([local_pt.x, local_pt.y]),
                                        stops,
                                    };
                                    ff.ensure_stops();
                                    obj.style.fill = Some(FillStyle::Fountain(ff));
                                    self.selected_gradient_stop = Some(1);
                                }
                            }
                            GradientDragKind::Start => {
                                if let Some(FillStyle::Fountain(ref mut ff)) = obj.style.fill {
                                    let (_, ep1) = ff.effective_endpoints(bounds);
                                    ff.start_pt = Some([local_pt.x, local_pt.y]);
                                    ff.end_pt = Some([ep1.x, ep1.y]);
                                    ff.angle_deg = (ep1.y - local_pt.y).atan2(ep1.x - local_pt.x).to_degrees();
                                }
                            }
                            GradientDragKind::End => {
                                if let Some(FillStyle::Fountain(ref mut ff)) = obj.style.fill {
                                    let (ep0, _) = ff.effective_endpoints(bounds);
                                    ff.start_pt = Some([ep0.x, ep0.y]);
                                    ff.end_pt = Some([local_pt.x, local_pt.y]);
                                    ff.angle_deg = (local_pt.y - ep0.y).atan2(local_pt.x - ep0.x).to_degrees();
                                }
                            }
                            GradientDragKind::MiddleStop(idx) => {
                                if let Some(FillStyle::Fountain(ref mut ff)) = obj.style.fill {
                                    ff.ensure_stops();
                                    let (ep0, ep1) = ff.effective_endpoints(bounds);
                                    let dx = ep1.x - ep0.x;
                                    let dy = ep1.y - ep0.y;
                                    let len2 = (dx * dx + dy * dy).max(1e-6);
                                    let t = (((local_pt.x - ep0.x) * dx + (local_pt.y - ep0.y) * dy) / len2)
                                        .clamp(0.02, 0.98) as f32;
                                    if let Some(st) = ff.stops.get_mut(idx) {
                                        st.offset = t;
                                    }
                                    ff.ensure_stops();
                                }
                            }
                        }
                    }
                }
                Some(DragAction::InteractiveContour {
                    id,
                    center_mm,
                    start_radius_mm,
                    current_mm,
                    initial_obj,
                    snapshot_pushed,
                }) => {
                    *current_mm = world_pt;
                    let cur_r = center_mm.distance(world_pt);
                    let delta = cur_r - *start_radius_mm;
                    if delta.abs() > 0.5 {
                        if !*snapshot_pushed {
                            *snapshot_pushed = true;
                            push_snap = Some(("Interactive Contour", vec![initial_obj.clone()]));
                        }
                        if let Some(obj) = doc.find_object_mut(*id) {
                            let mut ce = initial_obj.contour.clone().unwrap_or_default();
                            ce.direction = if delta >= 0.0 {
                                ContourDirection::Outside
                            } else {
                                ContourDirection::Inside
                            };
                            ce.offset_mm = (delta.abs() / ce.steps.max(1) as f64).clamp(0.3, 40.0);
                            obj.contour = Some(ce);
                        }
                    }
                }
                Some(DragAction::TwoPointLine {
                    start_mm,
                    current_mm,
                }) => {
                    let mut end = world_pt;
                    if shift {
                        let dx = end.x - start_mm.x;
                        let dy = end.y - start_mm.y;
                        let len = dx.hypot(dy);
                        let step = 15.0_f64.to_radians();
                        let ang = (dy.atan2(dx) / step).round() * step;
                        end = Point::new(start_mm.x + ang.cos() * len, start_mm.y + ang.sin() * len);
                    }
                    *current_mm = end;
                }
                Some(DragAction::ConnectorLine {
                    current_mm,
                    straight,
                    ..
                }) => {
                    *current_mm = world_pt;
                    *straight = shift;
                }
                Some(DragAction::DragRulerOrigin { current_mm }) => {
                    *current_mm = world_pt;
                }
                Some(DragAction::DropShadowDrag {
                    id,
                    center_mm,
                    initial_obj,
                    snapshot_pushed,
                }) => {
                    let dx = (world_pt.x - center_mm.x).clamp(-100.0, 100.0);
                    let dy = (world_pt.y - center_mm.y).clamp(-100.0, 100.0);
                    if dx.hypot(dy) > 0.4 {
                        if !*snapshot_pushed {
                            *snapshot_pushed = true;
                            push_snap = Some(("Interactive Drop Shadow", vec![initial_obj.clone()]));
                        }
                        if let Some(obj) = doc.find_object_mut(*id) {
                            let mut ds = initial_obj.style.shadow.clone().unwrap_or(DropShadow {
                                color: Color::rgba(0, 0, 0, 140),
                                offset_x_mm: 3.0,
                                offset_y_mm: 3.0,
                                blur_mm: 2.5,
                            });
                            ds.offset_x_mm = dx;
                            ds.offset_y_mm = dy;
                            obj.style.shadow = Some(ds);
                        }
                    }
                }
                Some(DragAction::SculptBrush {
                    id,
                    roughen,
                    snapshot_pushed,
                }) => {
                    let tid = *id;
                    let is_rough = *roughen;
                    let prev_doc = if !*snapshot_pushed {
                        Some(doc.clone())
                    } else {
                        None
                    };
                    if let Some(obj) = doc.find_object_mut(tid) {
                        if sculpt_object_with_brush(
                            obj,
                            fonts,
                            world_pt,
                            self.sculpt_radius_mm,
                            self.sculpt_strength,
                            is_rough,
                        ) {
                            if let Some(prev) = prev_doc {
                                *snapshot_pushed = true;
                                history.push_snapshot(
                                    if is_rough { "Roughen Brush" } else { "Smooth Brush" },
                                    prev,
                                );
                            }
                        }
                    }
                }
                Some(DragAction::ResizeHandle {
                    id,
                    handle,
                    initial_obj,
                    initial_bounds,
                    snapshot_pushed,
                }) => {
                    if !*snapshot_pushed {
                        *snapshot_pushed = true;
                        push_snap = Some(("Resize Object", vec![initial_obj.clone()]));
                    }
                    if let Some(obj) = doc.find_object_mut(*id) {
                        // Holding Shift temporarily inverts the proportional lock
                        let effective_lock = self.lock_aspect_ratio ^ shift;
                        apply_resize_drag(
                            initial_obj,
                            *initial_bounds,
                            *handle,
                            world_pt,
                            effective_lock,
                            obj,
                        );
                    }
                }
                Some(DragAction::RotateObject {
                    id,
                    pivot_mm,
                    start_angle_rad,
                    initial_obj,
                    snapshot_pushed,
                }) => {
                    let cur_angle = (world_pt.y - pivot_mm.y).atan2(world_pt.x - pivot_mm.x);
                    let mut delta = cur_angle - *start_angle_rad;
                    if ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
                        let step = 15.0_f64.to_radians();
                        delta = (delta / step).round() * step;
                    }
                    if !*snapshot_pushed {
                        *snapshot_pushed = true;
                        push_snap = Some(("Rotate Object", vec![initial_obj.clone()]));
                    }
                    if let Some(obj) = doc.find_object_mut(*id) {
                        *obj = initial_obj.clone();
                        obj.rotate_around_pivot(delta);
                    }
                }
                Some(DragAction::SkewObject {
                    id,
                    edge,
                    start_mm,
                    initial_obj,
                    snapshot_pushed,
                }) => {
                    let dx = world_pt.x - start_mm.x;
                    let dy = world_pt.y - start_mm.y;
                    let bounds = initial_obj.world_bounds();
                    let h = bounds.height().max(10.0);
                    let w = bounds.width().max(10.0);
                    let (kx, ky, anchor) = match *edge {
                        0 => (-dx / h, 0.0, Point::new(bounds.x0 + w / 2.0, bounds.y1)),
                        2 => (dx / h, 0.0, Point::new(bounds.x0 + w / 2.0, bounds.y0)),
                        1 => (0.0, dy / w, Point::new(bounds.x0, bounds.y0 + h / 2.0)),
                        _ => (0.0, -dy / w, Point::new(bounds.x1, bounds.y0 + h / 2.0)),
                    };
                    if !*snapshot_pushed {
                        *snapshot_pushed = true;
                        push_snap = Some(("Skew Object", vec![initial_obj.clone()]));
                    }
                    if let Some(obj) = doc.find_object_mut(*id) {
                        let next = Affine::translate((anchor.x, anchor.y))
                            * Affine::skew(kx, ky)
                            * Affine::translate((-anchor.x, -anchor.y))
                            * initial_obj.affine();
                        obj.set_affine(next);
                    }
                }
                Some(DragAction::MovePivot {
                    id,
                    initial_obj,
                    snapshot_pushed,
                }) => {
                    if !*snapshot_pushed {
                        *snapshot_pushed = true;
                        push_snap = Some(("Move Pivot", vec![initial_obj.clone()]));
                    }
                    if let Some(obj) = doc.find_object_mut(*id) {
                        let local_pivot = obj.affine().inverse() * world_pt;
                        obj.pivot_offset = (local_pivot.x, local_pivot.y);
                    }
                }
                Some(DragAction::EditNode {
                    id,
                    target,
                    initial_obj,
                    snapshot_pushed,
                }) => {
                    if !*snapshot_pushed {
                        *snapshot_pushed = true;
                        push_snap = Some(("Edit Node", vec![initial_obj.clone()]));
                    }
                    if let Some(obj) = doc.find_object_mut(*id) {
                        let local_pt = obj.affine().inverse() * world_pt;
                        if let ShapeKind::Path(ref mut vp) = obj.shape {
                            match *target {
                                NodeDragTarget::Anchor { subpath, node } => {
                                    if self.selected_nodes.len() > 1 {
                                        // Drag every selected node by the same delta,
                                        // anchored at the node that started the drag.
                                        if let ShapeKind::Path(ref init_vp) = initial_obj.shape {
                                            if let Some(base) = init_vp
                                                .subpaths
                                                .get(subpath)
                                                .and_then(|s| s.nodes.get(node))
                                            {
                                                let dx = local_pt.x - base.pos[0];
                                                let dy = local_pt.y - base.pos[1];
                                                for &(si, ni) in &self.selected_nodes {
                                                    let src = init_vp
                                                        .subpaths
                                                        .get(si)
                                                        .and_then(|s| s.nodes.get(ni))
                                                        .map(|n| n.pos);
                                                    if let (Some(src), Some(dst)) = (
                                                        src,
                                                        vp.subpaths
                                                            .get_mut(si)
                                                            .and_then(|s| s.nodes.get_mut(ni)),
                                                    ) {
                                                        dst.pos = [src[0] + dx, src[1] + dy];
                                                    }
                                                }
                                            }
                                        }
                                    } else if let Some(n) = vp
                                        .subpaths
                                        .get_mut(subpath)
                                        .and_then(|s| s.nodes.get_mut(node))
                                    {
                                        n.pos = [local_pt.x, local_pt.y];
                                    }
                                }
                                NodeDragTarget::HandleIn { subpath, node } => {
                                    if let Some(n) = vp.subpaths.get_mut(subpath).and_then(|s| s.nodes.get_mut(node)) {
                                        n.move_handle(false, [local_pt.x - n.pos[0], local_pt.y - n.pos[1]]);
                                    }
                                }
                                NodeDragTarget::HandleOut { subpath, node } => {
                                    if let Some(n) = vp.subpaths.get_mut(subpath).and_then(|s| s.nodes.get_mut(node)) {
                                        n.move_handle(true, [local_pt.x - n.pos[0], local_pt.y - n.pos[1]]);
                                    }
                                }
                            }
                        }
                    }
                }
                Some(DragAction::EnvelopeNode {
                    id,
                    node,
                    initial_obj,
                    snapshot_pushed,
                }) => {
                    if !*snapshot_pushed {
                        *snapshot_pushed = true;
                        push_snap = Some(("Envelope Node", vec![initial_obj.clone()]));
                    }
                    if let Some(obj) = doc.find_object_mut(*id) {
                        let local = obj.affine().inverse() * world_pt;
                        let mut changed = false;
                        if let Some(env) = obj.envelope.as_mut() {
                            if *node < env.grid.len() {
                                env.grid[*node] = [local.x, local.y];
                                changed = true;
                            }
                        }
                        if changed {
                            apply_envelope_to_object(obj);
                        }
                    }
                }
                _ => {}
            }
            if let Some((label, orig_objs)) = push_snap {
                let mut prev_doc = doc.clone();
                for orig in orig_objs {
                    if let Some(o) = prev_doc.find_object_mut(orig.id) {
                        *o = orig;
                    }
                }
                history.push_snapshot(label, prev_doc);
            }
        }

        if primary_released {
            if *active_tool == ToolKind::Pen {
                if let Some(ref mut draft) = self.pen_draft {
                    draft.dragging_handle = false;
                }
            }
            self.finish_drag(doc, history, selected_ids, active_tool, alt, fonts);
        }
    }

    fn handle_pen_press(
        &mut self,
        world_pt: Point,
        doc: &mut Document,
        history: &mut History,
        selected_ids: &mut Vec<Uuid>,
        active_tool: &mut ToolKind,
    ) {
        if let Some(ref mut draft) = self.pen_draft {
            if draft.nodes.len() >= 3 {
                let first = draft.nodes[0].point();
                let (sx, sy) = self.viewport.world_to_screen(first);
                let (cx, cy) = self.viewport.world_to_screen(world_pt);
                if Pos2::new(sx, sy).distance(Pos2::new(cx, cy)) <= 9.0 {
                    self.commit_pen_draft(doc, history, selected_ids, active_tool, true);
                    return;
                }
            }
            draft.nodes.push(Node::corner(world_pt.x, world_pt.y));
            draft.dragging_handle = true;
            draft.cursor_mm = world_pt;
        } else {
            self.pen_draft = Some(PenDraft {
                nodes: vec![Node::corner(world_pt.x, world_pt.y)],
                dragging_handle: true,
                cursor_mm: world_pt,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_shape_tool_press(
        &mut self,
        world_pt: Point,
        local_px: Vec2,
        tol_mm: f64,
        double_clicked: bool,
        shift: bool,
        doc: &mut Document,
        history: &mut History,
        selected_ids: &mut Vec<Uuid>,
    ) {
        let ptr = Pos2::new(local_px.x, local_px.y);
        if let Some(&sel_id) = selected_ids.first() {
            if let Some(obj) = doc.find_object(sel_id).cloned() {
                if let ShapeKind::Path(ref vp) = obj.shape {
                    let aff = obj.affine();
                    for (si, sp) in vp.subpaths.iter().enumerate() {
                        for (ni, node) in sp.nodes.iter().enumerate() {
                            // Check handles first if this node is selected
                            if !double_clicked && self.selected_nodes.contains(&(si, ni)) {
                                if let Some(h_in) = node.in_world() {
                                    let (sx, sy) = self.viewport.world_to_screen(aff * h_in);
                                    if ptr.distance(Pos2::new(sx, sy)) <= 8.0 {
                                        self.drag = Some(DragAction::EditNode {
                                            id: sel_id,
                                            target: NodeDragTarget::HandleIn { subpath: si, node: ni },
                                            initial_obj: obj.clone(),
                                            snapshot_pushed: false,
                                        });
                                        return;
                                    }
                                }
                                if let Some(h_out) = node.out_world() {
                                    let (sx, sy) = self.viewport.world_to_screen(aff * h_out);
                                    if ptr.distance(Pos2::new(sx, sy)) <= 8.0 {
                                        self.drag = Some(DragAction::EditNode {
                                            id: sel_id,
                                            target: NodeDragTarget::HandleOut { subpath: si, node: ni },
                                            initial_obj: obj.clone(),
                                            snapshot_pushed: false,
                                        });
                                        return;
                                    }
                                }
                            }
                            let (nx, ny) = self.viewport.world_to_screen(aff * node.point());
                            if ptr.distance(Pos2::new(nx, ny)) <= 8.0 {
                                if double_clicked && sp.nodes.len() > 2 {
                                    let prev = doc.clone();
                                    if let Some(target) = doc.find_object_mut(sel_id) {
                                        if let ShapeKind::Path(ref mut tvp) = target.shape {
                                            tvp.subpaths[si].nodes.remove(ni);
                                        }
                                    }
                                    history.push_snapshot("Delete Node", prev);
                                    self.selected_nodes.clear();
                                    return;
                                }
                                if shift {
                                    if let Some(pos) =
                                        self.selected_nodes.iter().position(|&x| x == (si, ni))
                                    {
                                        self.selected_nodes.remove(pos);
                                    } else {
                                        self.selected_nodes.push((si, ni));
                                    }
                                    return;
                                }
                                if !self.selected_nodes.contains(&(si, ni)) {
                                    self.selected_nodes.clear();
                                    self.selected_nodes.push((si, ni));
                                }
                                self.drag = Some(DragAction::EditNode {
                                    id: sel_id,
                                    target: NodeDragTarget::Anchor { subpath: si, node: ni },
                                    initial_obj: obj.clone(),
                                    snapshot_pushed: false,
                                });
                                return;
                            }
                        }
                    }

                    // Double-click on a curve segment -> insert node!
                    if double_clicked {
                        let local_pt = aff.inverse() * world_pt;
                        let mut next_vp = vp.clone();
                        if let Some((si, ni)) = next_vp.insert_node_nearest(local_pt, tol_mm) {
                            let prev = doc.clone();
                            if let Some(target) = doc.find_object_mut(sel_id) {
                                target.shape = ShapeKind::Path(next_vp);
                            }
                            history.push_snapshot("Add Node", prev);
                            self.selected_nodes.clear();
                            self.selected_nodes.push((si, ni));
                            return;
                        }
                    }
                } else {
                    let aff = obj.affine();
                    match obj.shape {
                        ShapeKind::Rectangle {
                            width,
                            height,
                            corner_radius,
                            ..
                        } => {
                            let hw = width.abs() * 0.5;
                            let hh = height.abs() * 0.5;
                            let r = corner_radius.clamp(0.0, hw.min(hh));
                            let handles = [
                                Point::new(-hw + r, -hh),
                                Point::new(hw - r, -hh),
                                Point::new(hw - r, hh),
                                Point::new(-hw + r, hh),
                            ];
                            for h in handles {
                                let (sx, sy) = self.viewport.world_to_screen(aff * h);
                                if ptr.distance(Pos2::new(sx, sy)) <= 10.0 {
                                    self.drag = Some(DragAction::EditShapeParam {
                                        id: sel_id,
                                        param: ShapeParamHandle::RectCorner,
                                        initial_obj: obj.clone(),
                                        snapshot_pushed: false,
                                    });
                                    return;
                                }
                            }
                        }
                        ShapeKind::Ellipse {
                            width,
                            height,
                            start_angle_deg,
                            end_angle_deg,
                            mode,
                        } => {
                            let rx = (width.abs() * 0.5).max(0.5);
                            let ry = (height.abs() * 0.5).max(0.5);
                            let pt_at = |deg: f64| {
                                let rad = deg.to_radians();
                                Point::new(rx * rad.cos(), ry * rad.sin())
                            };
                            if mode == EllipseMode::Full {
                                let (sx, sy) = self.viewport.world_to_screen(aff * pt_at(start_angle_deg));
                                if ptr.distance(Pos2::new(sx, sy)) <= 10.0 {
                                    self.drag = Some(DragAction::EditShapeParam {
                                        id: sel_id,
                                        param: ShapeParamHandle::EllipseEndAngle,
                                        initial_obj: obj.clone(),
                                        snapshot_pushed: false,
                                    });
                                    return;
                                }
                            } else {
                                let (ex, ey) = self.viewport.world_to_screen(aff * pt_at(end_angle_deg));
                                if ptr.distance(Pos2::new(ex, ey)) <= 10.0 {
                                    self.drag = Some(DragAction::EditShapeParam {
                                        id: sel_id,
                                        param: ShapeParamHandle::EllipseEndAngle,
                                        initial_obj: obj.clone(),
                                        snapshot_pushed: false,
                                    });
                                    return;
                                }
                                let (sx, sy) = self.viewport.world_to_screen(aff * pt_at(start_angle_deg));
                                if ptr.distance(Pos2::new(sx, sy)) <= 10.0 {
                                    self.drag = Some(DragAction::EditShapeParam {
                                        id: sel_id,
                                        param: ShapeParamHandle::EllipseStartAngle,
                                        initial_obj: obj.clone(),
                                        snapshot_pushed: false,
                                    });
                                    return;
                                }
                            }
                        }
                        ShapeKind::Polygon {
                            width,
                            height,
                            sides,
                            inner_ratio,
                        } => {
                            let rx = (width.abs() * 0.5).max(0.5);
                            let ry = (height.abs() * 0.5).max(0.5);
                            let n = sides.max(3);
                            let ratio = inner_ratio.clamp(0.15, 1.0);
                            for k in 0..n {
                                let ang = -std::f64::consts::FRAC_PI_2
                                    + (2 * k + 1) as f64 * std::f64::consts::PI / n as f64;
                                let h = Point::new(rx * ratio * ang.cos(), ry * ratio * ang.sin());
                                let (sx, sy) = self.viewport.world_to_screen(aff * h);
                                if ptr.distance(Pos2::new(sx, sy)) <= 10.0 {
                                    self.drag = Some(DragAction::EditShapeParam {
                                        id: sel_id,
                                        param: ShapeParamHandle::PolygonInnerVertex,
                                        initial_obj: obj.clone(),
                                        snapshot_pushed: false,
                                    });
                                    return;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        if let Some(hit_id) = doc.hit_test_top(world_pt, tol_mm) {
            *selected_ids = vec![hit_id];
            self.selected_nodes.clear();
        } else {
            self.selected_nodes.clear();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_envelope_press(
        &mut self,
        world_pt: Point,
        local_px: Vec2,
        tol_mm: f64,
        doc: &mut Document,
        history: &mut History,
        selected_ids: &mut Vec<Uuid>,
        fonts: &FontEngine,
    ) {
        let ptr = Pos2::new(local_px.x, local_px.y);

        // 1. With an up-to-date envelope selected, check whether one of its
        //    4 × 4 handles is under the pointer -> start a live grid drag.
        if let Some(&sel_id) = selected_ids.first() {
            if let Some(obj) = doc.find_object(sel_id).cloned() {
                if obj.envelope.is_some() && envelope_is_current(&obj) {
                    if let Some(env) = &obj.envelope {
                        let aff = obj.affine();
                        let mut hit_idx = None;
                        for (i, g) in env.grid.iter().enumerate() {
                            let p =
                                self.viewport.world_to_screen(aff * Point::new(g[0], g[1]));
                            if ptr.distance(Pos2::new(p.0, p.1)) <= 10.0 {
                                hit_idx = Some(i);
                                break;
                            }
                        }
                        if let Some(i) = hit_idx {
                            self.selected_envelope_node = Some(i);
                            self.drag = Some(DragAction::EnvelopeNode {
                                id: sel_id,
                                node: i,
                                initial_obj: obj.clone(),
                                snapshot_pushed: false,
                            });
                            return;
                        }
                    }
                }
            }
        }

        // 2. Otherwise pick the object under the pointer; create an envelope
        //    the first time, or refresh a stale one after curve node edits.
        let Some(id) = doc.hit_test_top(world_pt, tol_mm) else {
            selected_ids.clear();
            self.selected_envelope_node = None;
            return;
        };
        let (had_envelope, was_current) = doc
            .find_object(id)
            .map(|o| {
                (
                    o.envelope.is_some(),
                    o.envelope.is_some() && envelope_is_current(o),
                )
            })
            .unwrap_or((false, false));
        *selected_ids = vec![id];
        self.selected_envelope_node = None;
        if !was_current {
            let prev = doc.clone();
            let ok = doc
                .find_object_mut(id)
                .map(|o| ensure_envelope(o, fonts))
                .unwrap_or(false);
            if ok {
                history.push_snapshot(
                    if had_envelope {
                        "Refresh Envelope"
                    } else {
                        "Create Envelope"
                    },
                    prev,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_interactive_fill_press(
        &mut self,
        world_pt: Point,
        local_px: Vec2,
        tol_mm: f64,
        double_clicked: bool,
        doc: &mut Document,
        history: &mut History,
        selected_ids: &mut Vec<Uuid>,
    ) {
        let ptr = Pos2::new(local_px.x, local_px.y);

        // 1. Check existing gradient / mesh corner handles on currently selected object
        if let Some(&sel_id) = selected_ids.first() {
            if let Some(obj) = doc.find_object(sel_id).cloned() {
                if let Some(FillStyle::Mesh(_)) = obj.style.fill {
                    let aff = obj.affine();
                    let b = obj.shape.local_bounds();
                    let corners = [
                        (0u8, Point::new(b.x0, b.y0)),
                        (1u8, Point::new(b.x1, b.y0)),
                        (2u8, Point::new(b.x0, b.y1)),
                        (3u8, Point::new(b.x1, b.y1)),
                    ];
                    for (idx, lp) in corners {
                        let (sx, sy) = self.viewport.world_to_screen(aff * lp);
                        if ptr.distance(Pos2::new(sx, sy)) <= 12.0 {
                            self.selected_mesh_corner = Some(idx);
                            return;
                        }
                    }
                }
                if let Some(FillStyle::Fountain(ref ff)) = obj.style.fill {
                    let aff = obj.affine();
                    let bounds = obj.shape.local_bounds();
                    let (ep0, ep1) = ff.effective_endpoints(bounds);
                    let stops = ff.effective_stops();

                    for (idx, stop) in stops.iter().enumerate() {
                        let stop_world = aff * ep0.lerp(ep1, stop.offset as f64);
                        let (sx, sy) = self.viewport.world_to_screen(stop_world);
                        if ptr.distance(Pos2::new(sx, sy)) <= 10.0 {
                            let is_middle = idx > 0 && idx + 1 < stops.len();
                            if double_clicked && is_middle && stops.len() > 2 {
                                let prev = doc.clone();
                                if let Some(target) = doc.find_object_mut(sel_id) {
                                    if let Some(FillStyle::Fountain(ref mut tff)) = target.style.fill {
                                        tff.ensure_stops();
                                        if idx < tff.stops.len() {
                                            tff.stops.remove(idx);
                                            tff.ensure_stops();
                                        }
                                    }
                                }
                                history.push_snapshot("Delete Gradient Stop", prev);
                                self.selected_gradient_stop = Some(0);
                                return;
                            }
                            self.selected_gradient_stop = Some(idx);
                            let kind = if idx == 0 {
                                GradientDragKind::Start
                            } else if idx + 1 == stops.len() {
                                GradientDragKind::End
                            } else {
                                GradientDragKind::MiddleStop(idx)
                            };
                            self.drag = Some(DragAction::InteractiveGradient {
                                id: sel_id,
                                kind,
                                initial_obj: obj,
                                snapshot_pushed: false,
                            });
                            return;
                        }
                    }

                    // Double-click along gradient bar -> insert new stop at that position!
                    if double_clicked {
                        let (x0, y0) = self.viewport.world_to_screen(aff * ep0);
                        let (x1, y1) = self.viewport.world_to_screen(aff * ep1);
                        let dx = x1 - x0;
                        let dy = y1 - y0;
                        let len2 = (dx * dx + dy * dy).max(1.0);
                        let t = (((ptr.x - x0) * dx + (ptr.y - y0) * dy) / len2).clamp(0.02, 0.98);
                        let proj = Pos2::new(x0 + t * dx, y0 + t * dy);
                        if ptr.distance(proj) <= 10.0 {
                            let new_color = ff.sample_color(t);
                            let prev = doc.clone();
                            let mut new_idx = 1;
                            if let Some(target) = doc.find_object_mut(sel_id) {
                                if let Some(FillStyle::Fountain(ref mut tff)) = target.style.fill {
                                    tff.ensure_stops();
                                    tff.stops.push(ColorStop {
                                        offset: t,
                                        color: new_color,
                                    });
                                    tff.ensure_stops();
                                    if let Some(pos) = tff
                                        .stops
                                        .iter()
                                        .position(|s| (s.offset - t).abs() < 1e-4)
                                    {
                                        new_idx = pos;
                                    }
                                }
                            }
                            history.push_snapshot("Add Gradient Stop", prev);
                            self.selected_gradient_stop = Some(new_idx);
                            return;
                        }
                    }
                }
            }
        }

        // 2. Otherwise start a new gradient drag on the clicked (or selected) object
        let target_id = doc
            .hit_test_top(world_pt, tol_mm)
            .or_else(|| selected_ids.first().copied());
        if let Some(tid) = target_id {
            *selected_ids = vec![tid];
            if let Some(obj) = doc.find_object(tid).cloned() {
                let local_pt = obj.affine().inverse() * world_pt;
                self.drag = Some(DragAction::InteractiveGradient {
                    id: tid,
                    kind: GradientDragKind::NewGradient(local_pt),
                    initial_obj: obj,
                    snapshot_pushed: false,
                });
            }
        }
    }

    fn handle_transparency_press(
        &mut self,
        world_pt: Point,
        local_px: Vec2,
        tol_mm: f64,
        doc: &Document,
        selected_ids: &mut Vec<Uuid>,
    ) {
        let ptr = Pos2::new(local_px.x, local_px.y);

        if let Some(&sel_id) = selected_ids.first() {
            if let Some(obj) = doc.find_object(sel_id).cloned() {
                if let Some(ref ft) = obj.style.transparency {
                    let aff = obj.affine();
                    let bounds = obj.shape.local_bounds();
                    let (ep0, ep1) = ft.effective_endpoints(bounds);
                    let (x0, y0) = self.viewport.world_to_screen(aff * ep0);
                    if ptr.distance(Pos2::new(x0, y0)) <= 10.0 {
                        self.drag = Some(DragAction::InteractiveTransparency {
                            id: sel_id,
                            kind: TransparencyDragKind::Start,
                            initial_obj: obj,
                            snapshot_pushed: false,
                        });
                        return;
                    }
                    let (x1, y1) = self.viewport.world_to_screen(aff * ep1);
                    if ptr.distance(Pos2::new(x1, y1)) <= 10.0 {
                        self.drag = Some(DragAction::InteractiveTransparency {
                            id: sel_id,
                            kind: TransparencyDragKind::End,
                            initial_obj: obj,
                            snapshot_pushed: false,
                        });
                        return;
                    }
                }
            }
        }

        let target_id = doc
            .hit_test_top(world_pt, tol_mm)
            .or_else(|| selected_ids.first().copied());
        if let Some(tid) = target_id {
            *selected_ids = vec![tid];
            if let Some(obj) = doc.find_object(tid).cloned() {
                let local_pt = obj.affine().inverse() * world_pt;
                self.drag = Some(DragAction::InteractiveTransparency {
                    id: tid,
                    kind: TransparencyDragKind::NewFade(local_pt),
                    initial_obj: obj,
                    snapshot_pushed: false,
                });
            }
        }
    }

    fn finish_drag(
        &mut self,
        doc: &mut Document,
        history: &mut History,
        selected_ids: &mut Vec<Uuid>,
        active_tool: &mut ToolKind,
        alt_held: bool,
        fonts: &FontEngine,
    ) {
        self.active_smart_guides.clear();
        let Some(drag) = self.drag.take() else {
            return;
        };

        match drag {
            DragAction::CreateShape {
                kind,
                start_mm,
                current_mm,
            } => {
                let w = (current_mm.x - start_mm.x).abs();
                let h = (current_mm.y - start_mm.y).abs();
                if w >= 1.5 && h >= 1.5 {
                    let cx = (start_mm.x + current_mm.x) / 2.0;
                    let cy = (start_mm.y + current_mm.y) / 2.0;
                    let count = doc.active_layer_mut().objects.len() + 1;
                    let obj = match kind {
                        ToolKind::Rectangle => VectorObject::new(
                            format!("Rectangle {}", count),
                            ShapeKind::rect(w, h),
                            cx,
                            cy,
                        ),
                        ToolKind::Ellipse => VectorObject::new(
                            format!("Ellipse {}", count),
                            ShapeKind::ellipse(w, h),
                            cx,
                            cy,
                        ),
                        ToolKind::Polygon => VectorObject::new(
                            if self.polygon_inner_ratio < 0.995 {
                                format!("Star {}", count)
                            } else {
                                format!("Polygon {}", count)
                            },
                            ShapeKind::Polygon {
                                width: w,
                                height: h,
                                sides: self.polygon_sides,
                                inner_ratio: self.polygon_inner_ratio,
                            },
                            cx,
                            cy,
                        ),
                        ToolKind::Table => build_table_object(
                            self.table_cols,
                            self.table_rows,
                            w,
                            h,
                            cx,
                            cy,
                        ),
                        ToolKind::Spiral => build_spiral_object(
                            self.spiral_kind,
                            self.spiral_revolutions,
                            self.spiral_expansion_pct,
                            w,
                            h,
                            cx,
                            cy,
                        ),
                        ToolKind::CommonShape => build_common_shape_object(
                            self.common_shape_preset,
                            w,
                            h,
                            cx,
                            cy,
                        ),
                        _ => return,
                    };
                    let id = obj.id;
                    let prev = doc.clone();
                    doc.active_layer_mut().objects.push(obj);
                    history.push_snapshot("Create Shape", prev);
                    *selected_ids = vec![id];
                    *active_tool = ToolKind::Pick;
                    self.pick_mode = PickMode::Resize;
                }
            }
            DragAction::Marquee {
                start_mm,
                current_mm,
            } => {
                let mq = kurbo::Rect::from_points(start_mm, current_mm);
                if mq.width() > 1.0 || mq.height() > 1.0 {
                    for obj in doc.all_objects_iter() {
                        if obj.locked {
                            continue;
                        }
                        let b = obj.world_bounds();
                        let hit = if alt_held {
                            !mq.intersect(b).is_zero_area()
                        } else {
                            b.x0 >= mq.x0 && b.x1 <= mq.x1 && b.y0 >= mq.y0 && b.y1 <= mq.y1
                        };
                        if hit && !selected_ids.contains(&obj.id) {
                            selected_ids.push(obj.id);
                        }
                    }
                }
            }
            DragAction::CreateGuideline {
                orientation,
                pos_mm,
            } => {
                let prev = doc.clone();
                doc.active_page_mut().guidelines.push(Guideline {
                    id: Uuid::new_v4(),
                    orientation,
                    pos_mm,
                });
                history.push_snapshot("Add Guideline", prev);
            }
            DragAction::KnifeLine {
                start_mm,
                current_mm,
            } => {
                let prev = doc.clone();
                let parts = knife_cut_active_page(doc, fonts, selected_ids, start_mm, current_mm);
                if !parts.is_empty() {
                    history.push_snapshot("Knife Cut", prev);
                    *selected_ids = parts;
                }
            }
            DragAction::DimensionLine {
                start_mm,
                current_mm,
            } => {
                if let Some(dim_obj) = build_parallel_dimension_object(
                    start_mm,
                    current_mm,
                    doc.unit,
                    &fonts.default_family(),
                ) {
                    let id = dim_obj.id;
                    let prev = doc.clone();
                    doc.active_layer_mut().objects.push(dim_obj);
                    history.push_snapshot("Add Dimension", prev);
                    *selected_ids = vec![id];
                }
            }
            DragAction::CreateTextFrame {
                start_mm,
                current_mm,
            } => {
                let w = (current_mm.x - start_mm.x).abs();
                let h = (current_mm.y - start_mm.y).abs();
                let is_paragraph = w >= 12.0 && h >= 6.0;
                let (cx, cy, name, td) = if is_paragraph {
                    let count = doc.active_layer_mut().objects.len() + 1;
                    (
                        (start_mm.x + current_mm.x) * 0.5,
                        (start_mm.y + current_mm.y) * 0.5,
                        format!("Paragraph {}", count),
                        TextData {
                            content: "Paragraph text wraps automatically inside this frame. Double-click to edit."
                                .to_string(),
                            font_family: fonts.default_family(),
                            font_size_mm: 5.5,
                            bold: false,
                            italic: false,
                            align: vector_core::TextAlign::Left,
                            line_height: 1.25,
                            letter_spacing_mm: 0.0,
                            frame_width_mm: Some(w),
                            on_path: None,
                        },
                    )
                } else {
                    let count = doc.active_layer_mut().objects.len() + 1;
                    (
                        start_mm.x,
                        start_mm.y,
                        format!("Text {}", count),
                        TextData {
                            content: "Vector Dekorin".to_string(),
                            font_family: fonts.default_family(),
                            font_size_mm: 18.0,
                            bold: false,
                            italic: false,
                            align: vector_core::TextAlign::Left,
                            line_height: 1.2,
                            letter_spacing_mm: 0.0,
                            frame_width_mm: None,
                            on_path: None,
                        },
                    )
                };
                let mut obj = VectorObject::new(name, ShapeKind::Text(td), cx, cy);
                obj.style.fill = Some(FillStyle::Solid(Color::BLACK));
                obj.style.stroke = None;
                let id = obj.id;
                let prev = doc.clone();
                doc.active_layer_mut().objects.push(obj);
                history.push_snapshot(
                    if is_paragraph {
                        "Create Paragraph Text"
                    } else {
                        "Create Text"
                    },
                    prev,
                );
                *selected_ids = vec![id];
                *active_tool = ToolKind::Pick;
                self.pick_mode = PickMode::Resize;
                self.editing_text_id = Some(id);
                self.focus_text_editor = true;
            }
            DragAction::EraseStroke { points } => {
                let prev = doc.clone();
                if erase_stroke_active_page(doc, fonts, selected_ids, &points, self.eraser_radius_mm)
                {
                    history.push_snapshot("Erase", prev);
                    selected_ids.clear();
                }
            }
            DragAction::Calligraphic { points } => {
                if let Some((vp, center)) = build_calligraphic_stroke_path(
                    &points,
                    self.calligraphy_nib_mm,
                    self.calligraphy_angle_deg,
                ) {
                    let count = doc.active_layer_mut().objects.len() + 1;
                    let mut obj = VectorObject::new(
                        format!("Calligraphy {}", count),
                        ShapeKind::Path(vp),
                        center.x,
                        center.y,
                    );
                    obj.style.fill = Some(FillStyle::Solid(self.calligraphy_color));
                    obj.style.stroke = None;
                    let id = obj.id;
                    let prev = doc.clone();
                    doc.active_layer_mut().objects.push(obj);
                    history.push_snapshot("Calligraphic Stroke", prev);
                    *selected_ids = vec![id];
                }
            }
            DragAction::Freehand { points } => {
                if let Some((vp, center)) = simplify_freehand_to_path(&points, 0.8) {
                    let count = doc.active_layer_mut().objects.len() + 1;
                    let obj = VectorObject::new(
                        format!("Freehand {}", count),
                        ShapeKind::Path(vp),
                        center.x,
                        center.y,
                    );
                    let id = obj.id;
                    let prev = doc.clone();
                    doc.active_layer_mut().objects.push(obj);
                    history.push_snapshot("Freehand Stroke", prev);
                    *selected_ids = vec![id];
                }
            }
            DragAction::MoveObjects {
                snapshot_pushed: false,
                initial_objs,
                ..
            } => {
                if !initial_objs.is_empty() && !selected_ids.is_empty() {
                    self.pick_mode = match self.pick_mode {
                        PickMode::Resize => PickMode::RotateSkew,
                        PickMode::RotateSkew => PickMode::Resize,
                    };
                }
            }
            DragAction::TwoPointLine {
                start_mm,
                current_mm,
            } => {
                if start_mm.distance(current_mm) >= 1.0 {
                    let cx = (start_mm.x + current_mm.x) * 0.5;
                    let cy = (start_mm.y + current_mm.y) * 0.5;
                    let vp = VectorPath {
                        subpaths: vec![SubPath {
                            nodes: vec![
                                Node::corner(start_mm.x - cx, start_mm.y - cy),
                                Node::corner(current_mm.x - cx, current_mm.y - cy),
                            ],
                            closed: false,
                        }],
                    };
                    let count = doc.active_layer_mut().objects.len() + 1;
                    let mut obj = VectorObject::new(
                        format!("Line {}", count),
                        ShapeKind::Path(vp),
                        cx,
                        cy,
                    );
                    obj.style.fill = None;
                    obj.style.stroke = Some(StrokeStyle::solid(Color::BLACK, 0.5));
                    let id = obj.id;
                    let prev = doc.clone();
                    doc.active_layer_mut().objects.push(obj);
                    history.push_snapshot("Draw 2-Point Line", prev);
                    *selected_ids = vec![id];
                }
            }
            DragAction::ConnectorLine {
                start_mm,
                current_mm,
                straight,
            } => {
                let end = doc
                    .hit_test_top(current_mm, 3.0)
                    .and_then(|id| doc.find_object(id))
                    .map(|o| o.world_center())
                    .unwrap_or(current_mm);
                if start_mm.distance(end) >= 1.5 {
                    let pts: Vec<Point> = if straight {
                        vec![start_mm, end]
                    } else {
                        let mid_x = (start_mm.x + end.x) * 0.5;
                        vec![
                            start_mm,
                            Point::new(mid_x, start_mm.y),
                            Point::new(mid_x, end.y),
                            end,
                        ]
                    };
                    let mut min_x = f64::INFINITY;
                    let mut min_y = f64::INFINITY;
                    let mut max_x = f64::NEG_INFINITY;
                    let mut max_y = f64::NEG_INFINITY;
                    for p in &pts {
                        min_x = min_x.min(p.x);
                        min_y = min_y.min(p.y);
                        max_x = max_x.max(p.x);
                        max_y = max_y.max(p.y);
                    }
                    let cx = (min_x + max_x) * 0.5;
                    let cy = (min_y + max_y) * 0.5;
                    let nodes: Vec<Node> = pts
                        .into_iter()
                        .map(|p| Node::corner(p.x - cx, p.y - cy))
                        .collect();
                    let vp = VectorPath {
                        subpaths: vec![SubPath {
                            nodes,
                            closed: false,
                        }],
                    };
                    let count = doc.active_layer_mut().objects.len() + 1;
                    let mut obj = VectorObject::new(
                        format!("Connector {}", count),
                        ShapeKind::Path(vp),
                        cx,
                        cy,
                    );
                    obj.style.fill = None;
                    let mut st = StrokeStyle::solid(Color::rgb(40, 44, 52), 0.55);
                    st.end_arrow = vector_core::ArrowheadStyle::Triangle;
                    obj.style.stroke = Some(st);
                    let id = obj.id;
                    let prev = doc.clone();
                    doc.active_layer_mut().objects.push(obj);
                    history.push_snapshot("Draw Connector", prev);
                    *selected_ids = vec![id];
                }
            }
            DragAction::DragRulerOrigin { current_mm } => {
                self.ruler_origin_mm = current_mm;
            }
            DragAction::DropShadowDrag { .. } | DragAction::SculptBrush { .. } => {}
            _ => {}
        }
    }

    fn hit_test_handles(&self, obj: &VectorObject, local_px: Vec2, fonts: &FontEngine) -> Option<HandleKind> {
        let bounds = fonts.object_world_bounds(obj);
        let threshold = 9.0_f32;
        let ptr = Pos2::new(local_px.x, local_px.y);

        match self.pick_mode {
            PickMode::Resize => {
                for (kind, pt) in resize_handle_points(bounds) {
                    let (sx, sy) = self.viewport.world_to_screen(pt);
                    if ptr.distance(Pos2::new(sx, sy)) <= threshold {
                        return Some(kind);
                    }
                }
            }
            PickMode::RotateSkew => {
                let pivot = self.viewport.world_to_screen(obj.world_pivot());
                if ptr.distance(Pos2::new(pivot.0, pivot.1)) <= threshold {
                    return Some(HandleKind::Pivot);
                }
                let corners = [
                    Point::new(bounds.x0, bounds.y0),
                    Point::new(bounds.x1, bounds.y0),
                    Point::new(bounds.x1, bounds.y1),
                    Point::new(bounds.x0, bounds.y1),
                ];
                for (idx, pt) in corners.iter().enumerate() {
                    let (sx, sy) = self.viewport.world_to_screen(*pt);
                    if ptr.distance(Pos2::new(sx, sy)) <= threshold {
                        return Some(HandleKind::RotateCorner(idx as u8));
                    }
                }
                let cx = (bounds.x0 + bounds.x1) / 2.0;
                let cy = (bounds.y0 + bounds.y1) / 2.0;
                let edges = [
                    Point::new(cx, bounds.y0),
                    Point::new(bounds.x1, cy),
                    Point::new(cx, bounds.y1),
                    Point::new(bounds.x0, cy),
                ];
                for (idx, pt) in edges.iter().enumerate() {
                    let (sx, sy) = self.viewport.world_to_screen(*pt);
                    if ptr.distance(Pos2::new(sx, sy)) <= threshold {
                        return Some(HandleKind::SkewEdge(idx as u8));
                    }
                }
            }
        }
        None
    }

    fn draw_overlays(
        &self,
        ui: &egui::Ui,
        rect: &Rect,
        doc: &Document,
        selected_ids: &[Uuid],
        active_tool: ToolKind,
        fonts: &FontEngine,
    ) {
        let painter = ui.painter_at(*rect);
        let to_pos = |pt: Point| -> Pos2 {
            let (sx, sy) = self.viewport.world_to_screen(pt);
            rect.min + Vec2::new(sx, sy)
        };

        // Eraser Tool live brush cursor overlay
        if active_tool == ToolKind::Eraser {
            if let Some(local) = self.hover_local_px {
                let r_px = (self.eraser_radius_mm as f32 * self.viewport.px_per_mm).max(3.0);
                let center = rect.min + local;
                painter.circle_filled(
                    center,
                    r_px,
                    Color32::from_rgba_unmultiplied(240, 128, 150, 45),
                );
                painter.circle_stroke(
                    center,
                    r_px,
                    Stroke::new(1.2_f32, Color32::from_rgb(240, 128, 150)),
                );
            }
        }

        // Crop Tool overlay (dimmed exterior + crisp crop frame)
        if active_tool == ToolKind::Crop {
            if let Some(cr) = self.crop_rect_mm {
                let crop_screen = Rect::from_two_pos(
                    to_pos(Point::new(cr.x0, cr.y0)),
                    to_pos(Point::new(cr.x1, cr.y1)),
                );
                let dim = Color32::from_rgba_unmultiplied(0, 0, 0, 130);
                // 4 dimmed strips outside crop box
                painter.rect_filled(Rect::from_min_max(rect.min, Pos2::new(rect.max.x, crop_screen.min.y)), 0.0, dim);
                painter.rect_filled(Rect::from_min_max(Pos2::new(rect.min.x, crop_screen.max.y), rect.max), 0.0, dim);
                painter.rect_filled(Rect::from_min_max(Pos2::new(rect.min.x, crop_screen.min.y), Pos2::new(crop_screen.min.x, crop_screen.max.y)), 0.0, dim);
                painter.rect_filled(Rect::from_min_max(Pos2::new(crop_screen.max.x, crop_screen.min.y), Pos2::new(rect.max.x, crop_screen.max.y)), 0.0, dim);
                painter.rect_stroke(crop_screen, 0.0, Stroke::new(1.8_f32, Color32::from_rgb(76, 175, 80)));
            }
        }

        // Live Eyedropper cursor preview HUD
        if active_tool == ToolKind::Eyedropper {
            if let Some(local) = self.hover_local_px {
                let shift = ui.input(|i| i.modifiers.shift);
                let eff_mode = if shift {
                    EyedropperMode::Sample
                } else {
                    self.eyedropper_mode
                };
                let preview_color = match eff_mode {
                    EyedropperMode::Sample => self.sample_frame_color(local),
                    EyedropperMode::Apply => self.sampled_color.or_else(|| self.sample_frame_color(local)),
                };
                if let Some(c) = preview_color {
                    let cursor_pos = rect.min + local;
                    let (cc, cm, cy, ck) = c.to_cmyk();
                    let label = match eff_mode {
                        EyedropperMode::Sample => format!(
                            "Sample ({})\n{}  RGB({},{},{})\nCMYK({:.0},{:.0},{:.0},{:.0})",
                            self.eyedropper_sample_size.label(),
                            c.to_hex(),
                            c.r,
                            c.g,
                            c.b,
                            cc * 100.0,
                            cm * 100.0,
                            cy * 100.0,
                            ck * 100.0
                        ),
                        EyedropperMode::Apply => format!(
                            "Apply (L: Fill | R: Outline | Shift: Sample)\n{}",
                            c.to_hex()
                        ),
                    };
                    let badge_min = Pos2::new(
                        (cursor_pos.x + 16.0).min(rect.max.x - 220.0),
                        (cursor_pos.y + 16.0).min(rect.max.y - 60.0),
                    );
                    let badge_rect = Rect::from_min_size(badge_min, Vec2::new(212.0, 50.0));
                    painter.rect_filled(badge_rect, 4.0, Color32::from_rgba_unmultiplied(28, 29, 34, 235));
                    painter.rect_stroke(badge_rect, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(90, 94, 105)));

                    let swatch_rect = Rect::from_min_size(badge_min + Vec2::new(6.0, 6.0), Vec2::splat(38.0));
                    painter.rect_filled(swatch_rect, 3.0, Color32::from_rgb(c.r, c.g, c.b));
                    painter.rect_stroke(swatch_rect, 3.0, Stroke::new(1.0_f32, Color32::WHITE));

                    painter.text(
                        badge_min + Vec2::new(50.0, 6.0),
                        egui::Align2::LEFT_TOP,
                        label,
                        egui::FontId::proportional(10.0),
                        Color32::from_rgb(230, 232, 238),
                    );
                }
            }
        }

        // Smart / Dynamic Guides (CorelDRAW / Figma-style magnetic alignment lines)
        for guide in &self.active_smart_guides {
            let color = if guide.is_center {
                Color32::from_rgb(0, 195, 255) // Cyan for center alignment
            } else {
                Color32::from_rgb(236, 0, 140) // Magenta for edge alignment
            };
            let stroke = Stroke::new(1.25_f32, color);
            let (p0, p1) = match guide.orientation {
                GuidelineOrientation::Vertical => (
                    to_pos(Point::new(guide.pos_mm, guide.start_mm)),
                    to_pos(Point::new(guide.pos_mm, guide.end_mm)),
                ),
                GuidelineOrientation::Horizontal => (
                    to_pos(Point::new(guide.start_mm, guide.pos_mm)),
                    to_pos(Point::new(guide.end_mm, guide.pos_mm)),
                ),
            };
            painter.line_segment([p0, p1], stroke);
            // Tiny cross markers at both ends of the alignment guide
            for pt in [p0, p1] {
                let d = 3.0_f32;
                painter.line_segment(
                    [Pos2::new(pt.x - d, pt.y - d), Pos2::new(pt.x + d, pt.y + d)],
                    stroke,
                );
                painter.line_segment(
                    [Pos2::new(pt.x - d, pt.y + d), Pos2::new(pt.x + d, pt.y - d)],
                    stroke,
                );
            }
        }

        // Highlight selected guideline in CorelDRAW red
        if let Some(gid) = self.selected_guideline_id {
            if let Some(g) = doc.active_page().guidelines.iter().find(|g| g.id == gid) {
                let stroke = Stroke::new(1.5_f32, Color32::from_rgb(244, 67, 54));
                match g.orientation {
                    GuidelineOrientation::Horizontal => {
                        let p = to_pos(Point::new(0.0, g.pos_mm));
                        painter.line_segment(
                            [Pos2::new(rect.min.x, p.y), Pos2::new(rect.max.x, p.y)],
                            stroke,
                        );
                    }
                    GuidelineOrientation::Vertical => {
                        let p = to_pos(Point::new(g.pos_mm, 0.0));
                        painter.line_segment(
                            [Pos2::new(p.x, rect.min.y), Pos2::new(p.x, rect.max.y)],
                            stroke,
                        );
                    }
                }
            }
        }

        // Pen draft overlay
        if let Some(ref draft) = self.pen_draft {
            let vp = VectorPath {
                subpaths: vec![SubPath {
                    nodes: draft.nodes.clone(),
                    closed: false,
                }],
            };
            let bez = vp.to_kurbo();
            let mut pts = Vec::new();
            kurbo::flatten(bez.iter(), 0.2, |el| match el {
                kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => pts.push(to_pos(p)),
                _ => {}
            });
            if pts.len() >= 2 {
                painter.add(egui::Shape::line(
                    pts,
                    Stroke::new(1.5_f32, Color32::from_rgb(76, 175, 80)),
                ));
            }
            if let Some(last) = draft.nodes.last() {
                painter.line_segment(
                    [to_pos(last.point()), to_pos(draft.cursor_mm)],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(76, 175, 80, 140)),
                );
            }
            for (idx, n) in draft.nodes.iter().enumerate() {
                let p = to_pos(n.point());
                let fill = if idx == 0 { Color32::from_rgb(76, 175, 80) } else { Color32::WHITE };
                painter.rect_filled(Rect::from_center_size(p, Vec2::splat(6.0)), 0.0, fill);
            }
        }

        // CorelDRAW-style blue PowerClip frame wireframe while editing PowerClip contents in-place
        if let Some(ref frame_bez) = self.powerclip_frame_outline {
            let stroke = Stroke::new(2.0_f32, Color32::from_rgb(0, 174, 239));
            let mut sub_pts: Vec<Pos2> = Vec::new();
            let flush = |pts: &mut Vec<Pos2>| {
                if pts.len() >= 2 {
                    painter.add(egui::Shape::line(pts.clone(), stroke));
                }
                pts.clear();
            };
            kurbo::flatten(frame_bez.elements().iter().copied(), 0.25, |el| match el {
                kurbo::PathEl::MoveTo(p) => {
                    flush(&mut sub_pts);
                    sub_pts.push(to_pos(p));
                }
                kurbo::PathEl::LineTo(p) => {
                    sub_pts.push(to_pos(p));
                }
                kurbo::PathEl::ClosePath => {
                    if let Some(&first) = sub_pts.first() {
                        sub_pts.push(first);
                    }
                    flush(&mut sub_pts);
                }
                _ => {}
            });
            flush(&mut sub_pts);
        }

        // Shape creation / Marquee preview
        match &self.drag {
            Some(DragAction::CreateShape {
                kind,
                start_mm,
                current_mm,
            }) => {
                let r = Rect::from_two_pos(to_pos(*start_mm), to_pos(*current_mm));
                let stroke = Stroke::new(1.5_f32, Color32::from_rgb(76, 175, 80));
                match kind {
                    ToolKind::Rectangle => {
                        painter.rect_stroke(r, 0.0, stroke);
                    }
                    ToolKind::Table => {
                        painter.rect_stroke(r, 0.0, stroke);
                        let cols = self.table_cols.max(1);
                        let rows = self.table_rows.max(1);
                        let g = Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(76, 175, 80, 170));
                        for c in 1..cols {
                            let x = r.min.x + r.width() * (c as f32 / cols as f32);
                            painter.line_segment([Pos2::new(x, r.min.y), Pos2::new(x, r.max.y)], g);
                        }
                        for row in 1..rows {
                            let y = r.min.y + r.height() * (row as f32 / rows as f32);
                            painter.line_segment([Pos2::new(r.min.x, y), Pos2::new(r.max.x, y)], g);
                        }
                    }
                    ToolKind::Ellipse => {
                        let steps = 48;
                        let c = r.center();
                        let rx = r.width() / 2.0;
                        let ry = r.height() / 2.0;
                        let pts: Vec<Pos2> = (0..=steps)
                            .map(|i| {
                                let a = (i as f32 / steps as f32) * std::f32::consts::TAU;
                                Pos2::new(c.x + a.cos() * rx, c.y + a.sin() * ry)
                            })
                            .collect();
                        painter.add(egui::Shape::line(pts, stroke));
                    }
                    ToolKind::Polygon => {
                        painter.rect_stroke(r, 0.0, stroke);
                    }
                    ToolKind::Spiral | ToolKind::CommonShape => {
                        let w_mm = (current_mm.x - start_mm.x).abs().max(2.0);
                        let h_mm = (current_mm.y - start_mm.y).abs().max(2.0);
                        let cx_mm = (start_mm.x + current_mm.x) * 0.5;
                        let cy_mm = (start_mm.y + current_mm.y) * 0.5;
                        let mut preview_bez = if *kind == ToolKind::Spiral {
                            build_spiral_path(
                                self.spiral_kind,
                                self.spiral_revolutions,
                                self.spiral_expansion_pct,
                                w_mm,
                                h_mm,
                            )
                        } else {
                            build_common_shape_path(self.common_shape_preset, w_mm, h_mm)
                        };
                        preview_bez.apply_affine(Affine::translate((cx_mm, cy_mm)));
                        let mut sub_pts: Vec<Pos2> = Vec::new();
                        let flush = |pts: &mut Vec<Pos2>| {
                            if pts.len() >= 2 {
                                painter.add(egui::Shape::line(pts.clone(), stroke));
                            }
                            pts.clear();
                        };
                        kurbo::flatten(preview_bez.elements().iter().copied(), 0.35, |el| match el {
                            kurbo::PathEl::MoveTo(p) => {
                                flush(&mut sub_pts);
                                sub_pts.push(to_pos(p));
                            }
                            kurbo::PathEl::LineTo(p) => sub_pts.push(to_pos(p)),
                            kurbo::PathEl::ClosePath => {
                                if let Some(&first) = sub_pts.first() {
                                    sub_pts.push(first);
                                }
                                flush(&mut sub_pts);
                            }
                            _ => {}
                        });
                        flush(&mut sub_pts);
                    }
                    _ => {}
                }
            }
            Some(DragAction::Marquee {
                start_mm,
                current_mm,
            }) => {
                let r = Rect::from_two_pos(to_pos(*start_mm), to_pos(*current_mm));
                painter.rect_filled(
                    r,
                    0.0,
                    Color32::from_rgba_unmultiplied(100, 181, 246, 28),
                );
                painter.rect_stroke(
                    r,
                    0.0,
                    Stroke::new(1.0_f32, Color32::from_rgb(100, 181, 246)),
                );
            }
            Some(DragAction::CreateGuideline {
                orientation,
                pos_mm,
            }) => {
                let stroke = Stroke::new(1.0_f32, Color32::from_rgb(0, 188, 212));
                match orientation {
                    GuidelineOrientation::Horizontal => {
                        let p = to_pos(Point::new(0.0, *pos_mm));
                        painter.line_segment(
                            [Pos2::new(rect.min.x, p.y), Pos2::new(rect.max.x, p.y)],
                            stroke,
                        );
                    }
                    GuidelineOrientation::Vertical => {
                        let p = to_pos(Point::new(*pos_mm, 0.0));
                        painter.line_segment(
                            [Pos2::new(p.x, rect.min.y), Pos2::new(p.x, rect.max.y)],
                            stroke,
                        );
                    }
                }
            }
            Some(DragAction::TwoPointLine {
                start_mm,
                current_mm,
            }) => {
                let p0 = to_pos(*start_mm);
                let p1 = to_pos(*current_mm);
                let col = Color32::from_rgb(76, 175, 80);
                painter.line_segment([p0, p1], Stroke::new(1.8_f32, col));
                painter.circle_filled(p0, 3.0, col);
                painter.circle_filled(p1, 3.0, col);
            }
            Some(DragAction::ConnectorLine {
                start_mm,
                current_mm,
                straight,
            }) => {
                let col = Color32::from_rgb(0, 195, 255);
                let stroke = Stroke::new(1.8_f32, col);
                if *straight {
                    painter.line_segment([to_pos(*start_mm), to_pos(*current_mm)], stroke);
                } else {
                    let mid_x = (start_mm.x + current_mm.x) * 0.5;
                    let pts = vec![
                        to_pos(*start_mm),
                        to_pos(Point::new(mid_x, start_mm.y)),
                        to_pos(Point::new(mid_x, current_mm.y)),
                        to_pos(*current_mm),
                    ];
                    painter.add(egui::Shape::line(pts, stroke));
                }
                painter.circle_filled(to_pos(*start_mm), 3.0, col);
                painter.circle_filled(to_pos(*current_mm), 3.5, Color32::from_rgb(76, 175, 80));
            }
            Some(DragAction::DragRulerOrigin { current_mm }) => {
                let p = to_pos(*current_mm);
                let stroke = Stroke::new(1.2_f32, Color32::from_rgb(0, 195, 255));
                painter.line_segment([Pos2::new(rect.min.x, p.y), Pos2::new(rect.max.x, p.y)], stroke);
                painter.line_segment([Pos2::new(p.x, rect.min.y), Pos2::new(p.x, rect.max.y)], stroke);
                painter.circle_stroke(p, 5.0, stroke);
            }
            Some(DragAction::Freehand { points })
            | Some(DragAction::Calligraphic { points }) => {
                if points.len() >= 2 {
                    let pts: Vec<Pos2> = points.iter().map(|&p| to_pos(p)).collect();
                    painter.add(egui::Shape::line(
                        pts,
                        Stroke::new(1.5_f32, Color32::from_rgb(76, 175, 80)),
                    ));
                }
            }
            Some(DragAction::KnifeLine {
                start_mm,
                current_mm,
            }) => {
                let p0 = to_pos(*start_mm);
                let p1 = to_pos(*current_mm);
                painter.line_segment(
                    [p0, p1],
                    Stroke::new(2.0_f32, Color32::from_rgb(244, 67, 54)),
                );
                painter.circle_filled(p0, 3.5, Color32::from_rgb(244, 67, 54));
                painter.circle_filled(p1, 3.5, Color32::from_rgb(244, 67, 54));
            }
            Some(DragAction::DimensionLine {
                start_mm,
                current_mm,
            }) => {
                let p0 = to_pos(*start_mm);
                let p1 = to_pos(*current_mm);
                let col = Color32::from_rgb(0, 195, 255);
                painter.line_segment([p0, p1], Stroke::new(1.5_f32, col));
                painter.circle_filled(p0, 3.0, col);
                painter.circle_filled(p1, 3.0, col);
                let dist_mm = start_mm.distance(*current_mm);
                let label = match doc.unit {
                    Unit::Millimeters => format!("{:.1} mm", dist_mm),
                    Unit::Centimeters => format!("{:.2} cm", dist_mm / 10.0),
                    Unit::Pixels => format!("{:.0} px", dist_mm * 96.0 / 25.4),
                };
                let mid = Pos2::new((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5 - 14.0);
                let bg = Rect::from_center_size(mid, Vec2::new(72.0, 18.0));
                painter.rect_filled(bg, 3.0, Color32::from_rgba_unmultiplied(24, 26, 32, 230));
                painter.text(
                    mid,
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(10.5),
                    Color32::WHITE,
                );
            }
            Some(DragAction::CreateTextFrame {
                start_mm,
                current_mm,
            }) => {
                let r = Rect::from_two_pos(to_pos(*start_mm), to_pos(*current_mm));
                if r.width() > 6.0 || r.height() > 6.0 {
                    painter.rect_filled(
                        r,
                        0.0,
                        Color32::from_rgba_unmultiplied(100, 181, 246, 25),
                    );
                    painter.rect_stroke(r, 0.0, Stroke::new(1.3_f32, Color32::from_rgb(100, 181, 246)));
                    painter.text(
                        r.min + Vec2::new(4.0, 4.0),
                        egui::Align2::LEFT_TOP,
                        format!("Paragraph Frame ({:.0} mm)", (current_mm.x - start_mm.x).abs()),
                        egui::FontId::proportional(10.0),
                        Color32::from_rgb(100, 181, 246),
                    );
                }
            }
            Some(DragAction::EraseStroke { points }) => {
                let r_px = (self.eraser_radius_mm as f32 * self.viewport.px_per_mm).max(2.0);
                let pts: Vec<Pos2> = points.iter().map(|&p| to_pos(p)).collect();
                if pts.len() >= 2 {
                    painter.add(egui::Shape::line(
                        pts,
                        Stroke::new(
                            r_px * 2.0,
                            Color32::from_rgba_unmultiplied(240, 128, 150, 90),
                        ),
                    ));
                }
            }
            Some(DragAction::InteractiveGradient { .. }) => {}
            Some(DragAction::InteractiveContour {
                center_mm,
                current_mm,
                ..
            }) => {
                let p0 = to_pos(*center_mm);
                let p1 = to_pos(*current_mm);
                painter.line_segment([p0, p1], Stroke::new(1.5_f32, Color32::from_rgb(76, 175, 80)));
                painter.circle_filled(p1, 4.5, Color32::from_rgb(76, 175, 80));
            }
            _ => {}
        }

        // Persistent Interactive Transparency Tool overlay
        if active_tool == ToolKind::Transparency {
            if let Some(&id) = selected_ids.first() {
                if let Some(obj) = doc.find_object(id) {
                    if let Some(ref ft) = obj.style.transparency {
                        let aff = obj.affine();
                        let bounds = obj.shape.local_bounds();
                        let (ep0, ep1) = ft.effective_endpoints(bounds);
                        let p0 = to_pos(aff * ep0);
                        let p1 = to_pos(aff * ep1);

                        if ft.kind == FountainKind::Radial {
                            let rad_px = p0.distance(p1);
                            painter.circle_stroke(
                                p0,
                                rad_px,
                                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
                            );
                        }

                        painter.line_segment(
                            [p0, p1],
                            Stroke::new(3.0_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 180)),
                        );
                        painter.line_segment([p0, p1], Stroke::new(1.4_f32, Color32::WHITE));

                        // Start handle (white = opaque) & End handle (dark = transparent)
                        let h0 = Rect::from_center_size(p0, Vec2::splat(11.0));
                        let v0 = (ft.start_opacity * 255.0).round() as u8;
                        painter.rect_filled(h0, 2.0, Color32::from_rgb(v0, v0, v0));
                        painter.rect_stroke(h0, 2.0, Stroke::new(1.5_f32, Color32::from_rgb(76, 175, 80)));

                        let h1 = Rect::from_center_size(p1, Vec2::splat(11.0));
                        let v1 = (ft.end_opacity * 255.0).round() as u8;
                        painter.rect_filled(h1, 2.0, Color32::from_rgb(v1, v1, v1));
                        painter.rect_stroke(h1, 2.0, Stroke::new(1.5_f32, Color32::WHITE));
                        return;
                    }
                }
            }
        }

        // Persistent Interactive Fill (G) gradient / 4-corner Mesh bar overlay
        if active_tool == ToolKind::InteractiveFill {
            if let Some(&id) = selected_ids.first() {
                if let Some(obj) = doc.find_object(id) {
                    if let Some(FillStyle::Mesh(ref mesh)) = obj.style.fill {
                        let aff = obj.affine();
                        let b = obj.shape.local_bounds();
                        let corners = [
                            (0u8, "TL", Point::new(b.x0, b.y0), mesh.top_left),
                            (1u8, "TR", Point::new(b.x1, b.y0), mesh.top_right),
                            (2u8, "BL", Point::new(b.x0, b.y1), mesh.bottom_left),
                            (3u8, "BR", Point::new(b.x1, b.y1), mesh.bottom_right),
                        ];
                        let p_tl = to_pos(aff * corners[0].2);
                        let p_tr = to_pos(aff * corners[1].2);
                        let p_bl = to_pos(aff * corners[2].2);
                        let p_br = to_pos(aff * corners[3].2);
                        let grid_stroke = Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 190));
                        painter.add(egui::Shape::closed_line(vec![p_tl, p_tr, p_br, p_bl], grid_stroke));
                        // Inner cross-hair lines for CorelDRAW Mesh Fill feel
                        painter.line_segment([p_tl.lerp(p_tr, 0.5), p_bl.lerp(p_br, 0.5)], grid_stroke);
                        painter.line_segment([p_tl.lerp(p_bl, 0.5), p_tr.lerp(p_br, 0.5)], grid_stroke);
                        for (idx, _lbl, lp, c) in corners {
                            let sp = to_pos(aff * lp);
                            let is_sel = self.selected_mesh_corner == Some(idx);
                            let r = if is_sel { 8.5 } else { 6.5 };
                            painter.circle_filled(sp, r, Color32::from_rgb(c.r, c.g, c.b));
                            painter.circle_stroke(
                                sp,
                                r,
                                Stroke::new(
                                    if is_sel { 2.2_f32 } else { 1.4_f32 },
                                    if is_sel {
                                        Color32::from_rgb(76, 175, 80)
                                    } else {
                                        Color32::WHITE
                                    },
                                ),
                            );
                        }
                        return;
                    }
                    if let Some(FillStyle::Fountain(ref ff)) = obj.style.fill {
                        let aff = obj.affine();
                        let bounds = obj.shape.local_bounds();
                        let (ep0, ep1) = ff.effective_endpoints(bounds);
                        let p0 = to_pos(aff * ep0);
                        let p1 = to_pos(aff * ep1);

                        if ff.kind == FountainKind::Radial {
                            let rad_px = p0.distance(p1);
                            painter.circle_stroke(
                                p0,
                                rad_px,
                                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
                            );
                        }

                        // Gradient bar with contrast halo
                        painter.line_segment([p0, p1], Stroke::new(3.0_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 180)));
                        painter.line_segment([p0, p1], Stroke::new(1.4_f32, Color32::WHITE));

                        for (idx, stop) in ff.effective_stops().iter().enumerate() {
                            let sp = to_pos(aff * ep0.lerp(ep1, stop.offset as f64));
                            let is_sel = self.selected_gradient_stop == Some(idx);
                            let size = if is_sel { 13.0 } else { 10.0 };
                            let h_rect = Rect::from_center_size(sp, Vec2::splat(size));
                            let c32 = Color32::from_rgba_unmultiplied(
                                stop.color.r,
                                stop.color.g,
                                stop.color.b,
                                stop.color.a,
                            );
                            painter.rect_filled(h_rect, 2.0, c32);
                            let border = if is_sel {
                                Stroke::new(2.0_f32, Color32::from_rgb(76, 175, 80))
                            } else {
                                Stroke::new(1.2_f32, Color32::BLACK)
                            };
                            painter.rect_stroke(h_rect, 2.0, border);
                        }
                        return;
                    }
                }
            }
        }

        // Shape Tool (F10) node & parametric shape handle overlays
        if active_tool == ToolKind::Shape {
            if let Some(&id) = selected_ids.first() {
                if let Some(obj) = doc.find_object(id) {
                    let aff = obj.affine();
                    match &obj.shape {
                        ShapeKind::Path(vp) => {
                            for (si, sp) in vp.subpaths.iter().enumerate() {
                                for (ni, node) in sp.nodes.iter().enumerate() {
                                    let p = to_pos(aff * node.point());
                                    let is_sel = self.selected_nodes.contains(&(si, ni));
                                    if is_sel {
                                        if let Some(hin) = node.in_world() {
                                            let hp = to_pos(aff * hin);
                                            painter.line_segment([p, hp], Stroke::new(1.0_f32, Color32::from_rgb(100, 181, 246)));
                                            painter.circle_filled(hp, 4.0, Color32::from_rgb(100, 181, 246));
                                        }
                                        if let Some(hout) = node.out_world() {
                                            let hp = to_pos(aff * hout);
                                            painter.line_segment([p, hp], Stroke::new(1.0_f32, Color32::from_rgb(100, 181, 246)));
                                            painter.circle_filled(hp, 4.0, Color32::from_rgb(100, 181, 246));
                                        }
                                    }
                                    let n_rect = Rect::from_center_size(p, Vec2::splat(7.0));
                                    let fill = if is_sel { Color32::from_rgb(76, 175, 80) } else { Color32::WHITE };
                                    painter.rect_filled(n_rect, 0.0, fill);
                                    painter.rect_stroke(n_rect, 0.0, Stroke::new(1.0_f32, Color32::BLACK));
                                }
                            }
                            return;
                        }
                        ShapeKind::Rectangle {
                            width,
                            height,
                            corner_radius,
                            ..
                        } => {
                            let hw = width.abs() * 0.5;
                            let hh = height.abs() * 0.5;
                            let r = corner_radius.clamp(0.0, hw.min(hh));
                            for h in [
                                Point::new(-hw + r, -hh),
                                Point::new(hw - r, -hh),
                                Point::new(hw - r, hh),
                                Point::new(-hw + r, hh),
                            ] {
                                let p = to_pos(aff * h);
                                let h_rect = Rect::from_center_size(p, Vec2::splat(8.0));
                                painter.rect_filled(h_rect, 1.0, Color32::WHITE);
                                painter.rect_stroke(
                                    h_rect,
                                    1.0,
                                    Stroke::new(1.5_f32, Color32::from_rgb(76, 175, 80)),
                                );
                            }
                            return;
                        }
                        ShapeKind::Ellipse {
                            width,
                            height,
                            start_angle_deg,
                            end_angle_deg,
                            mode,
                        } => {
                            let rx = (width.abs() * 0.5).max(0.5);
                            let ry = (height.abs() * 0.5).max(0.5);
                            let pt_at = |deg: f64| {
                                let rad = deg.to_radians();
                                to_pos(aff * Point::new(rx * rad.cos(), ry * rad.sin()))
                            };
                            let p_start = pt_at(*start_angle_deg);
                            let h0 = Rect::from_center_size(p_start, Vec2::splat(8.5));
                            painter.rect_filled(h0, 1.0, Color32::WHITE);
                            painter.rect_stroke(
                                h0,
                                1.0,
                                Stroke::new(1.5_f32, Color32::from_rgb(76, 175, 80)),
                            );
                            if *mode != EllipseMode::Full {
                                let p_end = pt_at(*end_angle_deg);
                                let h1 = Rect::from_center_size(p_end, Vec2::splat(8.5));
                                painter.rect_filled(h1, 1.0, Color32::from_rgb(76, 175, 80));
                                painter.rect_stroke(h1, 1.0, Stroke::new(1.2_f32, Color32::BLACK));
                            }
                            return;
                        }
                        ShapeKind::Polygon {
                            width,
                            height,
                            sides,
                            inner_ratio,
                        } => {
                            let rx = (width.abs() * 0.5).max(0.5);
                            let ry = (height.abs() * 0.5).max(0.5);
                            let n = (*sides).max(3);
                            let ratio = inner_ratio.clamp(0.15, 1.0);
                            for k in 0..n {
                                let ang = -std::f64::consts::FRAC_PI_2
                                    + (2 * k + 1) as f64 * std::f64::consts::PI / n as f64;
                                let p = to_pos(
                                    aff * Point::new(rx * ratio * ang.cos(), ry * ratio * ang.sin()),
                                );
                                let h_rect = Rect::from_center_size(p, Vec2::splat(7.5));
                                painter.rect_filled(h_rect, 1.0, Color32::WHITE);
                                painter.rect_stroke(
                                    h_rect,
                                    1.0,
                                    Stroke::new(1.5_f32, Color32::from_rgb(76, 175, 80)),
                                );
                            }
                            return;
                        }
                        _ => {}
                    }
                }
            }
        }

        // Interactive Envelope Tool: 4 × 4 control lattice + draggable handles.
        if active_tool == ToolKind::Envelope {
            if let Some(&id) = selected_ids.first() {
                if let Some(obj) = doc.find_object(id) {
                    if let Some(env) = obj.envelope.as_ref() {
                        let cols = env.cols.max(2);
                        let rows = env.rows.max(2);
                        if env.grid.len() >= rows * cols {
                            let aff = obj.affine();
                            let pt_at = |r: usize, c: usize| -> Pos2 {
                                let g = env.grid[r * cols + c];
                                to_pos(aff * Point::new(g[0], g[1]))
                            };
                            let grid_stroke = Stroke::new(1.4_f32, Color32::from_rgb(255, 179, 71));
                            for r in 0..rows {
                                let pts: Vec<Pos2> = (0..cols).map(|c| pt_at(r, c)).collect();
                                painter.add(egui::Shape::line(pts, grid_stroke));
                            }
                            for c in 0..cols {
                                let pts: Vec<Pos2> = (0..rows).map(|r| pt_at(r, c)).collect();
                                painter.add(egui::Shape::line(pts, grid_stroke));
                            }
                            for r in 0..rows {
                                for c in 0..cols {
                                    let idx = r * cols + c;
                                    let p = pt_at(r, c);
                                    let is_sel = self.selected_envelope_node == Some(idx);
                                    let corner = (r == 0 || r == rows - 1)
                                        && (c == 0 || c == cols - 1);
                                    let size = if corner { 11.0 } else { 9.0 };
                                    let h = Rect::from_center_size(p, Vec2::splat(size));
                                    let fill = if is_sel {
                                        Color32::from_rgb(76, 175, 80)
                                    } else if corner {
                                        Color32::WHITE
                                    } else {
                                        Color32::from_rgb(255, 248, 225)
                                    };
                                    painter.rect_filled(h, 1.0, fill);
                                    painter.rect_stroke(
                                        h,
                                        1.0,
                                        Stroke::new(1.2_f32, Color32::from_rgb(230, 120, 0)),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        // Live B-Spline control polygon & smoothed curve preview
        if active_tool == ToolKind::BSpline && !self.bspline_points.is_empty() {
            let mut ctrl = self.bspline_points.clone();
            ctrl.push(self.cursor_world_mm);
            let ctrl_pos: Vec<Pos2> = ctrl.iter().map(|&p| to_pos(p)).collect();
            painter.add(egui::Shape::line(
                ctrl_pos.clone(),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(100, 181, 246, 140)),
            ));
            for &cp in &ctrl_pos {
                painter.circle_filled(cp, 3.0, Color32::from_rgb(100, 181, 246));
            }
            let smooth = chaikin_smooth(&ctrl, 3);
            if smooth.len() >= 2 {
                let s_pos: Vec<Pos2> = smooth.iter().map(|&p| to_pos(p)).collect();
                painter.add(egui::Shape::line(
                    s_pos,
                    Stroke::new(1.8_f32, Color32::from_rgb(76, 175, 80)),
                ));
            }
        }

        // Interactive Drop Shadow handle overlay
        if active_tool == ToolKind::DropShadow && selected_ids.len() == 1 {
            if let Some(obj) = doc.find_object(selected_ids[0]) {
                let c = obj.world_center();
                let p0 = to_pos(c);
                let (ox, oy) = obj
                    .style
                    .shadow
                    .as_ref()
                    .map(|ds| (ds.offset_x_mm, ds.offset_y_mm))
                    .unwrap_or((0.0, 0.0));
                let p1 = to_pos(Point::new(c.x + ox, c.y + oy));
                painter.line_segment(
                    [p0, p1],
                    Stroke::new(1.5_f32, Color32::from_rgb(0, 195, 255)),
                );
                let h0 = Rect::from_center_size(p0, Vec2::splat(7.0));
                painter.rect_filled(h0, 0.0, Color32::WHITE);
                painter.rect_stroke(h0, 0.0, Stroke::new(1.2_f32, Color32::BLACK));
                let h1 = Rect::from_center_size(p1, Vec2::splat(9.0));
                painter.rect_filled(h1, 0.0, Color32::from_rgb(30, 34, 42));
                painter.rect_stroke(h1, 0.0, Stroke::new(1.5_f32, Color32::from_rgb(0, 195, 255)));
            }
        }

        // Smooth / Roughen Sculpting Brush cursor ring
        if matches!(active_tool, ToolKind::Smooth | ToolKind::Roughen) {
            if let Some(local) = self.hover_local_px {
                let center = rect.min + local;
                let r_px = (self.sculpt_radius_mm as f32 * self.viewport.px_per_mm).max(4.0);
                let col = if active_tool == ToolKind::Roughen {
                    Color32::from_rgb(255, 152, 0)
                } else {
                    Color32::from_rgb(100, 181, 246)
                };
                painter.circle_stroke(center, r_px, Stroke::new(1.4_f32, col));
            }
        }

        // Pick Tool selection overlays (skip while editing text in-place)
        if selected_ids.len() == 1 && self.editing_text_id != Some(selected_ids[0]) {
            if let Some(obj) = doc.find_object(selected_ids[0]) {
                let bounds = fonts.object_world_bounds(obj);
                let box_rect = Rect::from_two_pos(
                    to_pos(Point::new(bounds.x0, bounds.y0)),
                    to_pos(Point::new(bounds.x1, bounds.y1)),
                );
                painter.rect_stroke(
                    box_rect,
                    0.0,
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(100, 181, 246, 180)),
                );

                match self.pick_mode {
                    PickMode::Resize => {
                        for (_, pt) in resize_handle_points(bounds) {
                            let p = to_pos(pt);
                            let h_rect = Rect::from_center_size(p, Vec2::splat(7.0));
                            painter.rect_filled(h_rect, 0.0, Color32::BLACK);
                            painter.rect_stroke(h_rect, 0.0, Stroke::new(1.0_f32, Color32::WHITE));
                        }
                        let c = to_pos(obj.world_center());
                        painter.line_segment(
                            [c - Vec2::new(4.0, 4.0), c + Vec2::new(4.0, 4.0)],
                            Stroke::new(1.2_f32, Color32::from_rgb(100, 181, 246)),
                        );
                        painter.line_segment(
                            [c - Vec2::new(-4.0, 4.0), c + Vec2::new(-4.0, 4.0)],
                            Stroke::new(1.2_f32, Color32::from_rgb(100, 181, 246)),
                        );
                    }
                    PickMode::RotateSkew => {
                        for pt in [
                            Point::new(bounds.x0, bounds.y0),
                            Point::new(bounds.x1, bounds.y0),
                            Point::new(bounds.x1, bounds.y1),
                            Point::new(bounds.x0, bounds.y1),
                        ] {
                            painter.circle_stroke(to_pos(pt), 5.5, Stroke::new(1.5_f32, Color32::from_rgb(76, 175, 80)));
                        }
                        let cx = (bounds.x0 + bounds.x1) / 2.0;
                        let cy = (bounds.y0 + bounds.y1) / 2.0;
                        for pt in [
                            Point::new(cx, bounds.y0),
                            Point::new(bounds.x1, cy),
                            Point::new(cx, bounds.y1),
                            Point::new(bounds.x0, cy),
                        ] {
                            let r = Rect::from_center_size(to_pos(pt), Vec2::splat(7.0));
                            painter.rect_filled(r, 1.0, Color32::from_rgb(255, 193, 7));
                        }
                        let piv = to_pos(obj.world_pivot());
                        painter.circle_stroke(piv, 6.0, Stroke::new(1.5_f32, Color32::WHITE));
                        painter.circle_filled(piv, 2.0, Color32::from_rgb(76, 175, 80));
                    }
                }
            }
        } else if selected_ids.len() > 1 {
            let mut union: Option<kurbo::Rect> = None;
            for &id in selected_ids {
                if let Some(obj) = doc.find_object(id) {
                    let b = fonts.object_world_bounds(obj);
                    union = Some(match union {
                        Some(u) => u.union(b),
                        None => b,
                    });
                    let r = Rect::from_two_pos(
                        to_pos(Point::new(b.x0, b.y0)),
                        to_pos(Point::new(b.x1, b.y1)),
                    );
                    painter.rect_stroke(
                        r,
                        0.0,
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(100, 181, 246, 120)),
                    );
                }
            }
            if let Some(u) = union {
                let r = Rect::from_two_pos(
                    to_pos(Point::new(u.x0, u.y0)),
                    to_pos(Point::new(u.x1, u.y1)),
                );
                painter.rect_stroke(r, 0.0, Stroke::new(1.5_f32, Color32::from_rgb(76, 175, 80)));
                match self.pick_mode {
                    PickMode::Resize => {
                        for (_, pt) in resize_handle_points(u) {
                            let h_rect = Rect::from_center_size(to_pos(pt), Vec2::splat(7.0));
                            painter.rect_filled(h_rect, 0.0, Color32::BLACK);
                            painter.rect_stroke(h_rect, 0.0, Stroke::new(1.0_f32, Color32::WHITE));
                        }
                    }
                    PickMode::RotateSkew => {
                        for pt in [
                            Point::new(u.x0, u.y0),
                            Point::new(u.x1, u.y0),
                            Point::new(u.x1, u.y1),
                            Point::new(u.x0, u.y1),
                        ] {
                            painter.circle_stroke(
                                to_pos(pt),
                                5.5,
                                Stroke::new(1.5_f32, Color32::from_rgb(76, 175, 80)),
                            );
                        }
                        let piv = to_pos(Point::new((u.x0 + u.x1) / 2.0, (u.y0 + u.y1) / 2.0));
                        painter.circle_stroke(piv, 6.0, Stroke::new(1.5_f32, Color32::WHITE));
                        painter.circle_filled(piv, 2.0, Color32::from_rgb(76, 175, 80));
                    }
                }
            }
        }
    }

    fn draw_rulers(
        &self,
        ui: &egui::Ui,
        corner: Rect,
        top_ruler: Rect,
        left_ruler: Rect,
    ) {
        let painter = ui.painter();
        let bg = Color32::from_rgb(35, 36, 40);
        let border = Color32::from_rgb(64, 66, 72);
        let tick_color = Color32::from_rgb(160, 165, 175);

        let has_custom_origin =
            self.ruler_origin_mm.x.abs() > 1e-3 || self.ruler_origin_mm.y.abs() > 1e-3;
        painter.rect_filled(
            corner,
            0.0,
            if has_custom_origin {
                Color32::from_rgb(24, 58, 72)
            } else {
                bg
            },
        );
        painter.rect_filled(top_ruler, 0.0, bg);
        painter.rect_filled(left_ruler, 0.0, bg);
        painter.rect_stroke(
            corner,
            0.0,
            Stroke::new(
                if has_custom_origin { 1.0_f32 } else { 0.5_f32 },
                if has_custom_origin {
                    Color32::from_rgb(0, 195, 255)
                } else {
                    border
                },
            ),
        );
        painter.text(
            corner.center(),
            egui::Align2::CENTER_CENTER,
            if has_custom_origin { "0,0" } else { "mm" },
            egui::FontId::proportional(8.5),
            if has_custom_origin {
                Color32::from_rgb(130, 230, 255)
            } else {
                tick_color
            },
        );

        let step_mm = if self.viewport.px_per_mm >= 4.0 {
            10.0
        } else if self.viewport.px_per_mm >= 1.5 {
            20.0
        } else {
            50.0
        };

        // Top ruler ticks (offset by ruler_origin_mm.x)
        let ox = self.ruler_origin_mm.x;
        let left_rel = self.viewport.screen_to_world(0.0, 0.0).x - ox;
        let right_rel = self.viewport.screen_to_world(top_ruler.width(), 0.0).x - ox;
        let mut x_rel = (left_rel / step_mm).floor() * step_mm;
        let top_painter = ui.painter_at(top_ruler);
        while x_rel <= right_rel {
            let (sx, _) = self.viewport.world_to_screen(Point::new(x_rel + ox, 0.0));
            let px = top_ruler.min.x + sx;
            top_painter.line_segment(
                [Pos2::new(px, top_ruler.max.y - 6.0), Pos2::new(px, top_ruler.max.y)],
                Stroke::new(0.8_f32, tick_color),
            );
            top_painter.text(
                Pos2::new(px + 2.0, top_ruler.min.y + 2.0),
                egui::Align2::LEFT_TOP,
                format!("{:.0}", x_rel),
                egui::FontId::proportional(9.0),
                tick_color,
            );
            x_rel += step_mm;
        }

        // Left ruler ticks (offset by ruler_origin_mm.y)
        let oy = self.ruler_origin_mm.y;
        let top_rel = self.viewport.screen_to_world(0.0, 0.0).y - oy;
        let bot_rel = self.viewport.screen_to_world(0.0, left_ruler.height()).y - oy;
        let mut y_rel = (top_rel / step_mm).floor() * step_mm;
        let left_painter = ui.painter_at(left_ruler);
        while y_rel <= bot_rel {
            let (_, sy) = self.viewport.world_to_screen(Point::new(0.0, y_rel + oy));
            let py = left_ruler.min.y + sy;
            left_painter.line_segment(
                [Pos2::new(left_ruler.max.x - 6.0, py), Pos2::new(left_ruler.max.x, py)],
                Stroke::new(0.8_f32, tick_color),
            );
            left_painter.text(
                Pos2::new(left_ruler.min.x + 2.0, py + 1.0),
                egui::Align2::LEFT_TOP,
                format!("{:.0}", y_rel),
                egui::FontId::proportional(8.5),
                tick_color,
            );
            y_rel += step_mm;
        }
    }

    fn draw_inline_text_editor(
        &mut self,
        ui: &mut egui::Ui,
        canvas_rect: &Rect,
        doc: &mut Document,
        history: &mut History,
        fonts: &FontEngine,
    ) {
        let Some(id) = self.editing_text_id else {
            return;
        };
        let Some(obj) = doc.find_object(id).cloned() else {
            self.editing_text_id = None;
            return;
        };
        let obj_aff = obj.affine();
        let ShapeKind::Text(mut td) = obj.shape else {
            self.editing_text_id = None;
            return;
        };

        let mut world_path = fonts.text_to_local_path(&td);
        world_path.apply_affine(obj_aff);
        let wb = world_path.bounding_box();
        let (sx0, sy0) = self.viewport.world_to_screen(Point::new(wb.x0, wb.y0));
        let (sx1, sy1) = self.viewport.world_to_screen(Point::new(wb.x1, wb.y1));

        let pad = 6.0_f32;
        let text_screen_rect = Rect::from_min_max(
            Pos2::new(canvas_rect.min.x + sx0 - pad, canvas_rect.min.y + sy0 - pad),
            Pos2::new(
                (canvas_rect.min.x + sx1 + pad).max(canvas_rect.min.x + sx0 + 40.0),
                (canvas_rect.min.y + sy1 + pad).max(canvas_rect.min.y + sy0 + 24.0),
            ),
        );

        // Draw subtle in-place editing frame right around the text on canvas
        let painter = ui.painter_at(*canvas_rect);
        painter.rect_stroke(
            text_screen_rect,
            2.0,
            Stroke::new(1.2_f32, Color32::from_rgb(76, 175, 80)),
        );

        let mut cursor_char_idx = td.content.chars().count();
        let mut sel_range: Option<(usize, usize)> = None;
        egui::Area::new(egui::Id::new("inline_text_editor_inplace"))
            .fixed_pos(text_screen_rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                // Hide egui's built-in 14px selection box; we render the exact vector-scaled highlight below.
                ui.visuals_mut().selection.bg_fill = Color32::TRANSPARENT;
                ui.visuals_mut().selection.stroke = Stroke::NONE;
                ui.set_min_size(text_screen_rect.size());
                let output = egui::TextEdit::multiline(&mut td.content)
                    .frame(false)
                    .text_color(Color32::TRANSPARENT)
                    .desired_width(text_screen_rect.width().max(60.0))
                    .show(ui);

                if self.focus_text_editor {
                    output.response.request_focus();
                    self.focus_text_editor = false;
                }
                if let Some(range) = output.cursor_range {
                    cursor_char_idx = range.primary.ccursor.index;
                    let a = range.primary.ccursor.index.min(range.secondary.ccursor.index);
                    let b = range.primary.ccursor.index.max(range.secondary.ccursor.index);
                    if a < b {
                        sel_range = Some((a, b));
                    }
                }
                if output.response.changed() {
                    let prev = doc.clone();
                    if let Some(target) = doc.find_object_mut(id) {
                        target.shape = ShapeKind::Text(td.clone());
                    }
                    history.push_snapshot("Edit Text", prev);
                }
            });

        // Draw exact vector-scaled selection highlight covering all selected characters
        if let Some((a, b)) = sel_range {
            let sel_fill = Color32::from_rgba_unmultiplied(46, 125, 50, 95);
            for local_r in fonts.selection_local_rects(&td, a, b) {
                let corners = [
                    Point::new(local_r.x0, local_r.y0),
                    Point::new(local_r.x1, local_r.y0),
                    Point::new(local_r.x1, local_r.y1),
                    Point::new(local_r.x0, local_r.y1),
                ];
                let pts: Vec<Pos2> = corners
                    .iter()
                    .map(|&p| {
                        let (sx, sy) = self.viewport.world_to_screen(obj_aff * p);
                        Pos2::new(canvas_rect.min.x + sx, canvas_rect.min.y + sy)
                    })
                    .collect();
                painter.add(egui::Shape::convex_polygon(pts, sel_fill, Stroke::NONE));
            }
        } else {
            // Draw blinking caret directly inside the rendered vector text
            let blink_on = (ui.input(|i| i.time) * 2.0) as u64 % 2 == 0;
            if blink_on {
                let (c_top_local, c_bot_local) = fonts.caret_local_segment(&td, cursor_char_idx);
                let (tx, ty) = self.viewport.world_to_screen(obj_aff * c_top_local);
                let (bx, by) = self.viewport.world_to_screen(obj_aff * c_bot_local);
                painter.line_segment(
                    [
                        Pos2::new(canvas_rect.min.x + tx, canvas_rect.min.y + ty),
                        Pos2::new(canvas_rect.min.x + bx, canvas_rect.min.y + by),
                    ],
                    Stroke::new(1.8_f32, Color32::from_rgb(76, 175, 80)),
                );
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }

        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.editing_text_id = None;
        }
    }

    pub fn commit_bspline(
        &mut self,
        doc: &mut Document,
        history: &mut History,
        selected_ids: &mut Vec<Uuid>,
        active_tool: &mut ToolKind,
    ) {
        if self.bspline_points.len() < 2 {
            self.bspline_points.clear();
            return;
        }
        let smooth = chaikin_smooth(&self.bspline_points, 3);
        self.bspline_points.clear();
        if smooth.len() < 2 {
            return;
        }
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for p in &smooth {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        let nodes: Vec<Node> = smooth
            .into_iter()
            .map(|p| Node::corner(p.x - cx, p.y - cy))
            .collect();
        let vp = VectorPath {
            subpaths: vec![SubPath {
                nodes,
                closed: false,
            }],
        };
        let count = doc.active_layer_mut().objects.len() + 1;
        let mut obj = VectorObject::new(format!("B-Spline {}", count), ShapeKind::Path(vp), cx, cy);
        obj.style.fill = None;
        obj.style.stroke = Some(StrokeStyle::solid(Color::BLACK, 0.5));
        let id = obj.id;
        let prev = doc.clone();
        doc.active_layer_mut().objects.push(obj);
        history.push_snapshot("Draw B-Spline", prev);
        *selected_ids = vec![id];
        *active_tool = ToolKind::Pick;
        self.pick_mode = PickMode::Resize;
    }

    fn hit_test_multi_handles(&self, u: kurbo::Rect, local_px: Vec2) -> Option<HandleKind> {
        let threshold = 9.0_f32;
        let ptr = Pos2::new(local_px.x, local_px.y);
        match self.pick_mode {
            PickMode::Resize => {
                for (kind, pt) in resize_handle_points(u) {
                    let (sx, sy) = self.viewport.world_to_screen(pt);
                    if ptr.distance(Pos2::new(sx, sy)) <= threshold {
                        return Some(kind);
                    }
                }
            }
            PickMode::RotateSkew => {
                for (idx, pt) in [
                    Point::new(u.x0, u.y0),
                    Point::new(u.x1, u.y0),
                    Point::new(u.x1, u.y1),
                    Point::new(u.x0, u.y1),
                ]
                .iter()
                .enumerate()
                {
                    let (sx, sy) = self.viewport.world_to_screen(*pt);
                    if ptr.distance(Pos2::new(sx, sy)) <= threshold {
                        return Some(HandleKind::RotateCorner(idx as u8));
                    }
                }
            }
        }
        None
    }
}

fn chaikin_smooth(pts: &[Point], iterations: usize) -> Vec<Point> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut cur = pts.to_vec();
    for _ in 0..iterations {
        let mut next = Vec::with_capacity(cur.len() * 2);
        next.push(cur[0]);
        for pair in cur.windows(2) {
            next.push(pair[0].lerp(pair[1], 0.25));
            next.push(pair[0].lerp(pair[1], 0.75));
        }
        next.push(*cur.last().unwrap());
        cur = next;
    }
    cur
}

fn selection_union_bounds(
    doc: &Document,
    selected_ids: &[Uuid],
    fonts: &FontEngine,
) -> Option<kurbo::Rect> {
    let mut union: Option<kurbo::Rect> = None;
    for &id in selected_ids {
        if let Some(obj) = doc.find_object(id) {
            let b = fonts.object_world_bounds(obj);
            union = Some(match union {
                Some(u) => u.union(b),
                None => b,
            });
        }
    }
    union
}

fn compute_multi_resize_transform(
    initial_bounds: kurbo::Rect,
    handle: HandleKind,
    world_pt: Point,
    lock_aspect_ratio: bool,
) -> (f64, f64, f64, f64) {
    let min_size = 1.0;
    let (mut x0, mut y0, mut x1, mut y1) = (
        initial_bounds.x0,
        initial_bounds.y0,
        initial_bounds.x1,
        initial_bounds.y1,
    );
    match handle {
        HandleKind::TopLeft => {
            x0 = world_pt.x.min(x1 - min_size);
            y0 = world_pt.y.min(y1 - min_size);
        }
        HandleKind::Top => y0 = world_pt.y.min(y1 - min_size),
        HandleKind::TopRight => {
            x1 = world_pt.x.max(x0 + min_size);
            y0 = world_pt.y.min(y1 - min_size);
        }
        HandleKind::Right => x1 = world_pt.x.max(x0 + min_size),
        HandleKind::BottomRight => {
            x1 = world_pt.x.max(x0 + min_size);
            y1 = world_pt.y.max(y0 + min_size);
        }
        HandleKind::Bottom => y1 = world_pt.y.max(y0 + min_size),
        HandleKind::BottomLeft => {
            x0 = world_pt.x.min(x1 - min_size);
            y1 = world_pt.y.max(y0 + min_size);
        }
        HandleKind::Left => x0 = world_pt.x.min(x1 - min_size),
        _ => return (1.0, 1.0, 0.0, 0.0),
    }

    let old_w = initial_bounds.width().max(min_size);
    let old_h = initial_bounds.height().max(min_size);
    let new_w = (x1 - x0).max(min_size);
    let new_h = (y1 - y0).max(min_size);

    let is_corner = matches!(
        handle,
        HandleKind::TopLeft
            | HandleKind::TopRight
            | HandleKind::BottomRight
            | HandleKind::BottomLeft
    );
    let (sx, sy) = if lock_aspect_ratio && is_corner {
        let u = (((new_w / old_w) + (new_h / old_h)) * 0.5).max(min_size / old_w.min(old_h));
        (u, u)
    } else {
        (new_w / old_w, new_h / old_h)
    };

    let ax = match handle {
        HandleKind::TopLeft | HandleKind::Left | HandleKind::BottomLeft => initial_bounds.x1,
        HandleKind::TopRight | HandleKind::Right | HandleKind::BottomRight => initial_bounds.x0,
        _ => (initial_bounds.x0 + initial_bounds.x1) / 2.0,
    };
    let ay = match handle {
        HandleKind::TopLeft | HandleKind::Top | HandleKind::TopRight => initial_bounds.y1,
        HandleKind::BottomLeft | HandleKind::Bottom | HandleKind::BottomRight => initial_bounds.y0,
        _ => (initial_bounds.y0 + initial_bounds.y1) / 2.0,
    };
    (sx, sy, ax, ay)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vector_core::{FontEngine, History};

    #[test]
    fn envelope_tool_press_creates_and_grabs_handles() {
        let mut canvas = CanvasState {
            renderer: HybridRenderer::Cpu(vector_render::TinySkiaRenderer::default()),
            ..Default::default()
        };
        canvas.viewport.width_px = 800;
        canvas.viewport.height_px = 600;

        let fonts = FontEngine::default();
        let mut doc = Document::default();
        let mut obj = VectorObject::new("R", ShapeKind::rect(40.0, 20.0), 100.0, 100.0);
        obj.style.fill = Some(FillStyle::Solid(Color::BLUE));
        let id = obj.id;
        doc.active_layer_mut().objects.push(obj);
        let mut history = History::default();
        let mut selected_ids: Vec<Uuid> = Vec::new();

        // Click the object with the Envelope tool -> create a live envelope.
        let (sx, sy) = canvas.viewport.world_to_screen(Point::new(100.0, 100.0));
        canvas.handle_envelope_press(
            Point::new(100.0, 100.0),
            Vec2::new(sx, sy),
            1.0,
            &mut doc,
            &mut history,
            &mut selected_ids,
            &fonts,
        );
        assert_eq!(selected_ids, vec![id]);
        let obj = doc.find_object(id).unwrap();
        let env = obj.envelope.as_ref().expect("envelope should be created");
        assert_eq!(
            env.grid.len(),
            vector_core::ENVELOPE_ROWS * vector_core::ENVELOPE_COLS
        );
        assert!(vector_core::envelope_is_current(obj));
        assert!(history.can_undo());

        // Click an interior grid handle -> drag starts for that grid node.
        let g = env.grid[5];
        let world = obj.affine() * Point::new(g[0], g[1]);
        let (hx, hy) = canvas.viewport.world_to_screen(world);
        canvas.handle_envelope_press(
            world,
            Vec2::new(hx, hy),
            1.0,
            &mut doc,
            &mut history,
            &mut selected_ids,
            &fonts,
        );
        assert!(matches!(
            canvas.drag,
            Some(DragAction::EnvelopeNode { node: 5, .. })
        ));
        assert_eq!(canvas.selected_envelope_node, Some(5));
    }

    #[test]
    fn envelope_tool_refreshes_stale_envelope_after_node_edit() {
        let fonts = FontEngine::default();
        let mut canvas = CanvasState {
            renderer: HybridRenderer::Cpu(vector_render::TinySkiaRenderer::default()),
            ..Default::default()
        };
        let mut doc = Document::default();
        let mut obj = VectorObject::new("R", ShapeKind::rect(40.0, 20.0), 100.0, 100.0);
        obj.style.fill = Some(FillStyle::Solid(Color::BLUE));
        let id = obj.id;
        doc.active_layer_mut().objects.push(obj);
        let mut history = History::default();
        let mut selected_ids = vec![id];

        // Create the envelope, as the property-bar action does.
        assert!(vector_core::ensure_envelope(
            doc.find_object_mut(id).unwrap(),
            &fonts
        ));
        let (sx, sy) = canvas.viewport.world_to_screen(Point::new(100.0, 100.0));
        canvas.handle_envelope_press(
            Point::new(100.0, 100.0),
            Vec2::new(sx, sy),
            1.0,
            &mut doc,
            &mut history,
            &mut selected_ids,
            &fonts,
        );
        assert!(vector_core::envelope_is_current(
            doc.find_object(id).unwrap()
        ));

        // Simulate a manual node edit: the live envelope is now stale...
        if let ShapeKind::Path(vp) = &mut doc.find_object_mut(id).unwrap().shape {
            vp.subpaths[0].nodes[0].pos[0] += 3.0;
        }
        assert!(!vector_core::envelope_is_current(
            doc.find_object(id).unwrap()
        ));
        // ... and clicking the object with the Envelope tool rebuilds it.
        canvas.handle_envelope_press(
            Point::new(100.0, 100.0),
            Vec2::new(sx, sy),
            1.0,
            &mut doc,
            &mut history,
            &mut selected_ids,
            &fonts,
        );
        assert!(vector_core::envelope_is_current(
            doc.find_object(id).unwrap()
        ));
    }

    #[test]
    fn shape_tool_shift_click_adds_nodes_to_selection() {
        let mut canvas = CanvasState {
            renderer: HybridRenderer::Cpu(vector_render::TinySkiaRenderer::default()),
            ..Default::default()
        };
        let mut doc = Document::default();
        let mut obj = VectorObject::new("R", ShapeKind::rect(40.0, 20.0), 100.0, 100.0);
        assert!(obj.convert_to_curves());
        let id = obj.id;
        doc.active_layer_mut().objects.push(obj);
        let mut history = History::default();
        let mut selected_ids = vec![id];

        let (p0, p2) = {
            let o = doc.find_object(id).unwrap();
            let ShapeKind::Path(ref vp) = o.shape else {
                panic!("expected path");
            };
            assert!(vp.subpaths[0].nodes.len() >= 3);
            (
                o.affine() * vp.subpaths[0].nodes[0].point(),
                o.affine() * vp.subpaths[0].nodes[2].point(),
            )
        };
        let (sx0, sy0) = canvas.viewport.world_to_screen(p0);
        canvas.handle_shape_tool_press(
            p0,
            Vec2::new(sx0, sy0),
            1.0,
            false,
            false,
            &mut doc,
            &mut history,
            &mut selected_ids,
        );
        assert_eq!(canvas.selected_nodes, vec![(0, 0)]);
        assert!(matches!(canvas.drag, Some(DragAction::EditNode { .. })));
        canvas.drag = None;

        let (sx2, sy2) = canvas.viewport.world_to_screen(p2);
        canvas.handle_shape_tool_press(
            p2,
            Vec2::new(sx2, sy2),
            1.0,
            false,
            true,
            &mut doc,
            &mut history,
            &mut selected_ids,
        );
        assert_eq!(canvas.selected_nodes, vec![(0, 0), (0, 2)]);
        assert!(canvas.drag.is_none());
    }
}
