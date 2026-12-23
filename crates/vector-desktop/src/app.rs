use std::path::{Path, PathBuf};
use std::time::Instant;

use egui::{Color32, Key, Sense, Stroke, Vec2};
use egui_dock::{DockArea, DockState, Style as DockStyle};
use uuid::Uuid;
use vector_core::{
    align_objects, apply_envelope_warp, apply_shaping, attach_text_to_path, break_contour_apart,
    build_selected_only_document, cmyk_palette, collect_document_colors, create_blend,
    crop_active_page, default_palette, detach_text_from_path, distribute_objects,
    export_pdf_with_options, export_svg, extract_powerclip, generate_barcode_object,
    generate_qr_code_object, group_objects, import_bitmap,
    import_cdr, import_svg, mirror_objects, powerclip_inside, reorder_object,
    replace_document_color, trace_bitmap_object, ungroup_object, AlignMode, ArrowheadStyle, Color,
    ContourCorner, ContourDirection, ContourEffect, CornerStyle, DistributeMode, Document,
    EllipseMode, EnvelopePreset, FillStyle, FontEngine, FountainKind, FountainTransparency,
    History, LineCap, LineJoin, NodeKind, OrderOp, Page, ShapeKind, ShapingOp, StrokeStyle,
    TraceMode, Unit,
};
use vector_render::{export_jpg_bytes, export_png_bytes};

use crate::canvas_view::{CanvasState, EyedropperMode, SampleSize};
use crate::dockers::{DockerContext, DockerTab, TransformDockerState};
use crate::icons::{flyout_tool_row, toolbox_icon_button};
use crate::print_dialog::PrintDialogState;
use crate::theme::{apply_workspace_theme, WorkspaceTheme};
use crate::tools::ToolKind;
use crate::welcome_screen::{WelcomeAction, WelcomeScreenState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaletteMode {
    Rgb,
    Cmyk,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportFormat {
    Png,
    Jpg,
    Svg,
    Pdf,
    Dxf,
    Eps,
}

struct ImpositionDialog {
    open: bool,
    sheet_w_mm: f64,
    sheet_h_mm: f64,
    gutter_mm: f64,
    margin_mm: f64,
    add_cut_marks: bool,
}

impl Default for ImpositionDialog {
    fn default() -> Self {
        Self {
            open: false,
            sheet_w_mm: 329.0,
            sheet_h_mm: 483.0,
            gutter_mm: 3.0,
            margin_mm: 5.0,
            add_cut_marks: true,
        }
    }
}

struct ExportDialog {
    open: bool,
    format: ExportFormat,
    dpi: f32,
    transparent_png: bool,
    pdf_cmyk: bool,
    pdf_bleed_mm: f64,
    pdf_crop_marks: bool,
    selected_only: bool,
}

impl Default for ExportDialog {
    fn default() -> Self {
        Self {
            open: false,
            format: ExportFormat::Png,
            dpi: 300.0,
            transparent_png: false,
            pdf_cmyk: true,
            pdf_bleed_mm: 0.0,
            pdf_crop_marks: false,
            selected_only: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InsertCodeKind {
    QrCode,
    Barcode39,
}

const TOOLBOX_GROUPS: &[&[ToolKind]] = &[
    &[ToolKind::Pick],
    &[ToolKind::Shape, ToolKind::Smooth, ToolKind::Roughen],
    &[
        ToolKind::Crop,
        ToolKind::Knife,
        ToolKind::VirtualSegmentDelete,
        ToolKind::Eraser,
    ],
    &[ToolKind::Zoom],
    &[
        ToolKind::Freehand,
        ToolKind::TwoPointLine,
        ToolKind::BSpline,
        ToolKind::CalligraphicPen,
        ToolKind::Pen,
    ],
    &[ToolKind::Rectangle],
    &[ToolKind::Ellipse],
    &[ToolKind::Polygon, ToolKind::Spiral, ToolKind::CommonShape],
    &[ToolKind::Text, ToolKind::Table, ToolKind::Dimension, ToolKind::Connector],
    &[ToolKind::Contour, ToolKind::DropShadow, ToolKind::Envelope],
    &[
        ToolKind::InteractiveFill,
        ToolKind::Transparency,
        ToolKind::SmartFill,
    ],
    &[ToolKind::Eyedropper, ToolKind::AttributesEyedropper],
];

const ENVELOPE_PRESET_OPTIONS: &[(&str, EnvelopePreset)] = &[
    ("Arc Up", EnvelopePreset::ArcUp),
    ("Arc Down", EnvelopePreset::ArcDown),
    ("Wave", EnvelopePreset::Wave),
    ("Bulge", EnvelopePreset::Bulge),
    ("Pinch", EnvelopePreset::Pinch),
    ("Perspective Top", EnvelopePreset::PerspectiveTop),
    ("Perspective Bottom", EnvelopePreset::PerspectiveBottom),
    ("Perspective Right", EnvelopePreset::PerspectiveRight),
    ("Perspective Left", EnvelopePreset::PerspectiveLeft),
];

fn envelope_preset_label(preset: EnvelopePreset) -> &'static str {
    ENVELOPE_PRESET_OPTIONS
        .iter()
        .find(|(_, p)| *p == preset)
        .map(|(label, _)| *label)
        .unwrap_or("Preset")
}

struct FindReplaceTextDialog {
    open: bool,
    find: String,
    replace: String,
    case_sensitive: bool,
    all_pages: bool,
}

impl Default for FindReplaceTextDialog {
    fn default() -> Self {
        Self {
            open: false,
            find: String::new(),
            replace: String::new(),
            case_sensitive: false,
            all_pages: true,
        }
    }
}

struct PrintMergeDialog {
    open: bool,
    csv_text: String,
    file_label: String,
    use_cmyk: bool,
}

impl Default for PrintMergeDialog {
    fn default() -> Self {
        Self {
            open: false,
            csv_text: "Nama,Jabatan,Nomor\nSoni Julianto,Desainer Utama,001\nBudi Santoso,Manajer Produksi,002\nAni Wijaya,Staf Kreatif,003\n".to_string(),
            file_label: "(Sample CSV — klik Load CSV untuk impor file)".to_string(),
            use_cmyk: false,
        }
    }
}

struct CopyPropsDialog {
    open: bool,
    copy_fill: bool,
    copy_outline: bool,
    copy_text: bool,
    source_id: Option<Uuid>,
}

impl Default for CopyPropsDialog {
    fn default() -> Self {
        Self {
            open: false,
            copy_fill: true,
            copy_outline: true,
            copy_text: true,
            source_id: None,
        }
    }
}

struct InsertCodeDialog {
    open: bool,
    kind: InsertCodeKind,
    text: String,
    qr_size_mm: f64,
    bc_width_mm: f64,
    bc_height_mm: f64,
    color: [u8; 3],
    include_bg: bool,
    error: Option<String>,
}

impl Default for InsertCodeDialog {
    fn default() -> Self {
        Self {
            open: false,
            kind: InsertCodeKind::QrCode,
            text: "https://dekorin.id".to_string(),
            qr_size_mm: 40.0,
            bc_width_mm: 65.0,
            bc_height_mm: 24.0,
            color: [0, 0, 0],
            include_bg: true,
            error: None,
        }
    }
}

struct OutlinePenDialog {
    open: bool,
    color: [u8; 3],
    width_mm: f64,
    dash_preset: usize,
    cap: LineCap,
    join: LineJoin,
    behind_fill: bool,
    scale_with_object: bool,
    start_arrow: ArrowheadStyle,
    end_arrow: ArrowheadStyle,
}

impl Default for OutlinePenDialog {
    fn default() -> Self {
        Self {
            open: false,
            color: [0, 0, 0],
            width_mm: 0.5,
            dash_preset: 0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            behind_fill: false,
            scale_with_object: false,
            start_arrow: ArrowheadStyle::None,
            end_arrow: ArrowheadStyle::None,
        }
    }
}

struct FindReplaceColorDialog {
    open: bool,
    from_color: [u8; 3],
    to_color: [u8; 3],
    replace_fills: bool,
    replace_outlines: bool,
}

impl Default for FindReplaceColorDialog {
    fn default() -> Self {
        Self {
            open: false,
            from_color: [0, 0, 0],
            to_color: [237, 28, 36],
            replace_fills: true,
            replace_outlines: true,
        }
    }
}

struct DocTab {
    doc: Document,
    history: History,
    selected_ids: Vec<Uuid>,
    current_file: Option<PathBuf>,
    viewport_center_mm: (f64, f64),
    viewport_px_per_mm: f32,
}

struct PowerClipEditSession {
    container_id: Uuid,
    container_name: String,
    content_ids: Vec<Uuid>,
    other_ids_before: Vec<Uuid>,
    doc_snapshot_before: Document,
    was_locked: bool,
}

struct SmartDupTracker {
    dup_ids: Vec<Uuid>,
    orig_center: kurbo::Point,
    orig_angle_deg: f64,
    delta_x: f64,
    delta_y: f64,
    delta_angle_deg: f64,
}

pub struct VectorDekorinApp {
    doc: Document,
    history: History,
    selected_ids: Vec<Uuid>,
    active_tool: ToolKind,
    canvas: CanvasState,
    dock_state: DockState<DockerTab>,
    current_file: Option<PathBuf>,
    status_message: String,
    initialized_theme: bool,
    font_engine: FontEngine,
    palette_mode: PaletteMode,
    custom_palette: Vec<(String, Color)>,
    nudge_mm: f64,
    super_nudge_mm: f64,
    reduce_nodes_tol_mm: f64,
    export_dialog: ExportDialog,
    print_dialog: PrintDialogState,
    contour_dir: ContourDirection,
    contour_steps: usize,
    contour_offset_mm: f64,
    clipboard: Vec<vector_core::VectorObject>,
    /// Stores `(source, object_id, original_font_family)` while hovering fonts for live preview.
    font_preview_backup: Option<(&'static str, Uuid, String)>,
    font_search: String,
    recent_files: Vec<PathBuf>,
    autosave_enabled: bool,
    last_autosave: Instant,
    last_autosaved_doc: Option<Document>,
    show_recovery_prompt: bool,
    welcome_screen: WelcomeScreenState,
    transform_state: TransformDockerState,
    smart_dup: Option<SmartDupTracker>,
    find_replace_color: FindReplaceColorDialog,
    outline_pen: OutlinePenDialog,
    insert_code: InsertCodeDialog,
    flyout_active: [ToolKind; 12],
    open_flyout: Option<(usize, egui::Pos2)>,
    /// CorelDRAW 9-point Object Origin anchor `(col: 0..=2, row: 0..=2)`, default `(1, 1)` center.
    object_origin: (u8, u8),
    copy_props: CopyPropsDialog,
    powerclip_edit: Option<PowerClipEditSession>,
    /// Multi-document tabs: `doc_tabs[active_tab_idx]` is `None` (live in `self.doc` etc.);
    /// every other slot holds `Some(DocTab)` preserving exact tab order.
    doc_tabs: Vec<Option<DocTab>>,
    active_tab_idx: usize,
    shortcuts_dialog_open: bool,
    shortcuts_filter: String,
    print_merge: PrintMergeDialog,
    find_replace_text: FindReplaceTextDialog,
    preflight_dialog_open: bool,
    workspace_theme: WorkspaceTheme,
    glyphs_dialog_open: bool,
    rename_page_dialog: Option<(usize, String)>,
    imposition: ImpositionDialog,
}

fn app_data_dir() -> PathBuf {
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
    dir
}

fn recent_files_path() -> PathBuf {
    app_data_dir().join("recent.json")
}

fn autosave_path() -> PathBuf {
    app_data_dir().join("autosave.vdek")
}

fn load_recent_files() -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(recent_files_path()) else {
        return Vec::new();
    };
    let Ok(list) = serde_json::from_str::<Vec<String>>(&text) else {
        return Vec::new();
    };
    list.into_iter().map(PathBuf::from).collect()
}

fn save_recent_files(files: &[PathBuf]) {
    let list: Vec<String> = files
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        let _ = std::fs::write(recent_files_path(), json);
    }
}

impl Default for VectorDekorinApp {
    fn default() -> Self {
        let doc = Document::default();
        let mut canvas = CanvasState::default();
        canvas.zoom_to_page(&doc);
        Self {
            doc,
            history: History::default(),
            selected_ids: Vec::new(),
            active_tool: ToolKind::Pick,
            canvas,
            dock_state: DockState::new(vec![
                DockerTab::ObjectManager,
                DockerTab::Properties,
                DockerTab::AlignDistribute,
                DockerTab::Transformations,
                DockerTab::Symbols,
                DockerTab::ColorHarmony,
                DockerTab::Styles,
                DockerTab::History,
            ]),
            current_file: None,
            status_message: "Ready".to_string(),
            initialized_theme: false,
            font_engine: FontEngine::default(),
            palette_mode: PaletteMode::Rgb,
            custom_palette: load_custom_palette(),
            nudge_mm: 1.0,
            super_nudge_mm: 10.0,
            reduce_nodes_tol_mm: 0.8,
            export_dialog: ExportDialog::default(),
            print_dialog: PrintDialogState::default(),
            contour_dir: ContourDirection::Outside,
            contour_steps: 2,
            contour_offset_mm: 2.0,
            clipboard: Vec::new(),
            font_preview_backup: None,
            font_search: String::new(),
            recent_files: load_recent_files(),
            autosave_enabled: true,
            last_autosave: Instant::now(),
            last_autosaved_doc: None,
            show_recovery_prompt: false,
            welcome_screen: WelcomeScreenState::default(),
            transform_state: TransformDockerState::default(),
            smart_dup: None,
            find_replace_color: FindReplaceColorDialog::default(),
            outline_pen: OutlinePenDialog::default(),
            insert_code: InsertCodeDialog::default(),
            flyout_active: [
                ToolKind::Pick,
                ToolKind::Shape,
                ToolKind::Crop,
                ToolKind::Zoom,
                ToolKind::Freehand,
                ToolKind::Rectangle,
                ToolKind::Ellipse,
                ToolKind::Polygon,
                ToolKind::Text,
                ToolKind::Contour,
                ToolKind::InteractiveFill,
                ToolKind::Eyedropper,
            ],
            open_flyout: None,
            object_origin: (1, 1),
            copy_props: CopyPropsDialog::default(),
            powerclip_edit: None,
            doc_tabs: vec![None],
            active_tab_idx: 0,
            shortcuts_dialog_open: false,
            shortcuts_filter: String::new(),
            print_merge: PrintMergeDialog::default(),
            find_replace_text: FindReplaceTextDialog::default(),
            preflight_dialog_open: false,
            workspace_theme: std::fs::read_to_string(app_data_dir().join("theme.txt"))
                .map(|s| WorkspaceTheme::from_id(&s))
                .unwrap_or(WorkspaceTheme::ModernDark),
            glyphs_dialog_open: false,
            rename_page_dialog: None,
            imposition: ImpositionDialog::default(),
        }
    }
}

impl VectorDekorinApp {
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            let shift = i.modifiers.shift;

            if cmd && shift && i.key_pressed(Key::Z) {
                if self.history.redo(&mut self.doc) {
                    self.status_message = "Redo".to_string();
                }
            } else if cmd && i.key_pressed(Key::Z) {
                if self.history.undo(&mut self.doc) {
                    self.status_message = "Undo".to_string();
                }
            } else if cmd && i.key_pressed(Key::S) {
                self.save_document(shift);
            } else if cmd && i.key_pressed(Key::O) {
                self.open_document();
            } else if cmd && i.key_pressed(Key::N) {
                self.new_document();
            } else if cmd && i.key_pressed(Key::W) {
                let idx = self.active_tab_idx;
                self.close_tab(idx);
            } else if cmd && i.key_pressed(Key::Tab) {
                if self.doc_tabs.len() > 1 {
                    let next = if shift {
                        (self.active_tab_idx + self.doc_tabs.len() - 1) % self.doc_tabs.len()
                    } else {
                        (self.active_tab_idx + 1) % self.doc_tabs.len()
                    };
                    self.switch_to_tab(next);
                }
            } else if i.key_pressed(Key::F1) {
                self.shortcuts_dialog_open = true;
            } else if cmd && i.key_pressed(Key::H) {
                self.find_replace_text.open = true;
            } else if cmd && i.key_pressed(Key::I) {
                self.import_asset();
            } else if cmd && i.key_pressed(Key::E) {
                self.export_dialog.open = true;
            } else if cmd && i.key_pressed(Key::P) {
                self.print_dialog.open_dialog();
            } else if cmd && i.key_pressed(Key::D) {
                self.duplicate_selected();
            } else if cmd && shift && i.key_pressed(Key::C) {
                self.copy_selection_as_png_to_clipboard();
            } else if cmd && i.key_pressed(Key::C) {
                self.copy_selected();
            } else if cmd && i.key_pressed(Key::X) {
                self.cut_selected();
            } else if cmd && i.key_pressed(Key::V) {
                self.paste_clipboard();
            } else if cmd && i.key_pressed(Key::A) {
                self.select_all();
            } else if i.key_pressed(Key::ArrowLeft) {
                let step = if shift { self.super_nudge_mm } else { self.nudge_mm };
                self.nudge_selected(-step, 0.0);
            } else if i.key_pressed(Key::ArrowRight) {
                let step = if shift { self.super_nudge_mm } else { self.nudge_mm };
                self.nudge_selected(step, 0.0);
            } else if i.key_pressed(Key::ArrowUp) {
                let step = if shift { self.super_nudge_mm } else { self.nudge_mm };
                self.nudge_selected(0.0, -step);
            } else if i.key_pressed(Key::ArrowDown) {
                let step = if shift { self.super_nudge_mm } else { self.nudge_mm };
                self.nudge_selected(0.0, step);
            } else if cmd && shift && i.key_pressed(Key::Q) {
                self.convert_selected_outline_to_object();
            } else if cmd && i.key_pressed(Key::Q) {
                self.convert_selected_to_curves();
            } else if cmd && i.key_pressed(Key::G) {
                self.group_selected();
            } else if cmd && i.key_pressed(Key::U) {
                self.ungroup_selected();
            } else if cmd && i.key_pressed(Key::K) {
                self.break_selected_contour_apart();
            } else if cmd && i.key_pressed(Key::PageUp) {
                self.reorder_selected(OrderOp::ForwardOne);
            } else if cmd && i.key_pressed(Key::PageDown) {
                self.reorder_selected(OrderOp::BackOne);
            } else if shift && i.key_pressed(Key::PageUp) {
                self.reorder_selected(OrderOp::ToFront);
            } else if shift && i.key_pressed(Key::PageDown) {
                self.reorder_selected(OrderOp::ToBack);
            } else if i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace) {
                self.delete_selected();
            } else if i.key_pressed(Key::Space) {
                self.active_tool = ToolKind::Pick;
            } else if i.key_pressed(Key::F10) {
                self.active_tool = ToolKind::Shape;
            } else if i.key_pressed(Key::X) && !cmd {
                self.active_tool = ToolKind::Eraser;
            } else if i.key_pressed(Key::Z) && !cmd {
                self.active_tool = ToolKind::Zoom;
            } else if i.key_pressed(Key::F5) {
                self.active_tool = ToolKind::Freehand;
            } else if i.key_pressed(Key::F6) {
                self.active_tool = ToolKind::Rectangle;
            } else if i.key_pressed(Key::F7) {
                self.active_tool = ToolKind::Ellipse;
            } else if i.key_pressed(Key::F8) {
                self.active_tool = ToolKind::Text;
            } else if !cmd && i.key_pressed(Key::Y) {
                self.active_tool = ToolKind::Polygon;
                self.flyout_active[7] = ToolKind::Polygon;
            } else if !cmd && i.key_pressed(Key::A) {
                self.active_tool = ToolKind::Spiral;
                self.flyout_active[7] = ToolKind::Spiral;
            } else if !cmd && i.key_pressed(Key::G) {
                self.active_tool = ToolKind::InteractiveFill;
            } else if !cmd && i.key_pressed(Key::M) {
                if !self.selected_ids.is_empty() {
                    let prev = self.doc.clone();
                    for &id in &self.selected_ids {
                        if let Some(t) = self.doc.find_object_mut(id) {
                            let tl = t.style.solid_color().unwrap_or(Color::rgb(0, 174, 239));
                            t.style.fill = Some(FillStyle::Mesh(vector_core::MeshFill {
                                top_left: tl,
                                ..vector_core::MeshFill::default()
                            }));
                        }
                    }
                    self.history.push_snapshot("Apply Mesh Fill", prev);
                    self.status_message = "Applied 4-Corner Mesh Fill (edit corners in Object Properties)".to_string();
                }
            } else if i.key_pressed(Key::F12) {
                self.open_outline_pen_dialog();
            } else if shift && i.key_pressed(Key::F9) {
                self.canvas.viewport.wireframe = !self.canvas.viewport.wireframe;
                self.status_message = if self.canvas.viewport.wireframe {
                    "Wireframe View: ON".to_string()
                } else {
                    "Wireframe View: OFF".to_string()
                };
            } else if i.key_pressed(Key::F4) && shift {
                self.canvas.zoom_to_page(&self.doc);
            } else if i.key_pressed(Key::F4) {
                self.canvas.zoom_to_all(&self.doc);
            } else if !cmd && i.key_pressed(Key::P) {
                self.run_align(AlignMode::CenterToPage, "Center to Page");
            } else if !cmd && i.key_pressed(Key::L) {
                self.run_align(AlignMode::Left, "Align Left");
            } else if !cmd && i.key_pressed(Key::R) {
                self.run_align(AlignMode::Right, "Align Right");
            } else if !cmd && i.key_pressed(Key::T) {
                self.run_align(AlignMode::Top, "Align Top");
            } else if !cmd && i.key_pressed(Key::B) {
                self.run_align(AlignMode::Bottom, "Align Bottom");
            } else if !cmd && i.key_pressed(Key::C) {
                self.run_align(AlignMode::CenterH, "Align Center H");
            } else if !cmd && i.key_pressed(Key::E) {
                self.run_align(AlignMode::CenterV, "Align Center V");
            } else if i.key_pressed(Key::Escape)
                && self.powerclip_edit.is_some()
                && self.canvas.editing_text_id.is_none()
                && self.canvas.context_menu_pos.is_none()
            {
                self.finish_powerclip_edit();
            }
        });
    }

    fn clear_transient_canvas_state(&mut self) {
        self.canvas.editing_text_id = None;
        self.canvas.drag = None;
        self.canvas.pen_draft = None;
        self.canvas.selected_nodes.clear();
        self.canvas.selected_envelope_node = None;
        self.canvas.selected_guideline_id = None;
        self.canvas.context_menu_pos = None;
        self.canvas.active_smart_guides.clear();
        self.canvas.powerclip_frame_outline = None;
        self.smart_dup = None;
    }

    fn is_current_tab_pristine(&self) -> bool {
        self.current_file.is_none()
            && !self.history.can_undo()
            && self.doc.pages.len() == 1
            && self.doc.all_objects_iter().next().is_none()
    }

    fn tab_title(&self, idx: usize) -> String {
        let (file_opt, doc_name) = if idx == self.active_tab_idx {
            (&self.current_file, self.doc.name.as_str())
        } else if let Some(Some(t)) = self.doc_tabs.get(idx) {
            (&t.current_file, t.doc.name.as_str())
        } else {
            return "Untitled".to_string();
        };
        if let Some(p) = file_opt {
            if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                return fname.to_string();
            }
        }
        doc_name.to_string()
    }

    fn switch_to_tab(&mut self, idx: usize) {
        if idx == self.active_tab_idx || idx >= self.doc_tabs.len() {
            return;
        }
        if self.powerclip_edit.is_some() {
            self.finish_powerclip_edit();
        }
        self.clear_transient_canvas_state();
        let Some(next) = self.doc_tabs[idx].take() else {
            return;
        };
        let old = DocTab {
            doc: std::mem::replace(&mut self.doc, next.doc),
            history: std::mem::replace(&mut self.history, next.history),
            selected_ids: std::mem::replace(&mut self.selected_ids, next.selected_ids),
            current_file: std::mem::replace(&mut self.current_file, next.current_file),
            viewport_center_mm: self.canvas.viewport.center_mm,
            viewport_px_per_mm: self.canvas.viewport.px_per_mm,
        };
        self.doc_tabs[self.active_tab_idx] = Some(old);
        self.canvas.viewport.center_mm = next.viewport_center_mm;
        self.canvas.viewport.px_per_mm = next.viewport_px_per_mm;
        self.active_tab_idx = idx;
        self.status_message = format!("Switched to tab: {}", self.tab_title(idx));
    }

    fn open_in_new_tab(&mut self, doc: Document, file: Option<PathBuf>, status: String) {
        if self.powerclip_edit.is_some() {
            self.finish_powerclip_edit();
        }
        self.clear_transient_canvas_state();
        if self.is_current_tab_pristine() {
            self.doc = doc;
            self.history = History::default();
            self.selected_ids.clear();
            self.current_file = file;
        } else {
            let old = DocTab {
                doc: std::mem::replace(&mut self.doc, doc),
                history: std::mem::replace(&mut self.history, History::default()),
                selected_ids: std::mem::take(&mut self.selected_ids),
                current_file: std::mem::replace(&mut self.current_file, file),
                viewport_center_mm: self.canvas.viewport.center_mm,
                viewport_px_per_mm: self.canvas.viewport.px_per_mm,
            };
            self.doc_tabs[self.active_tab_idx] = Some(old);
            self.doc_tabs.push(None);
            self.active_tab_idx = self.doc_tabs.len() - 1;
        }
        self.last_autosaved_doc = Some(self.doc.clone());
        self.canvas.zoom_to_page(&self.doc);
        self.status_message = status;
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.doc_tabs.len() {
            return;
        }
        if self.doc_tabs.len() <= 1 {
            if self.powerclip_edit.is_some() {
                self.cancel_powerclip_edit();
            }
            self.clear_transient_canvas_state();
            self.doc = Document::default();
            self.history = History::default();
            self.selected_ids.clear();
            self.current_file = None;
            self.last_autosaved_doc = Some(self.doc.clone());
            self.canvas.zoom_to_page(&self.doc);
            self.status_message = "Reset to new blank document".to_string();
            return;
        }
        if idx == self.active_tab_idx {
            if self.powerclip_edit.is_some() {
                self.cancel_powerclip_edit();
            }
            self.clear_transient_canvas_state();
            self.doc_tabs.remove(idx);
            let new_idx = idx.min(self.doc_tabs.len() - 1);
            if let Some(next) = self.doc_tabs[new_idx].take() {
                self.doc = next.doc;
                self.history = next.history;
                self.selected_ids = next.selected_ids;
                self.current_file = next.current_file;
                self.canvas.viewport.center_mm = next.viewport_center_mm;
                self.canvas.viewport.px_per_mm = next.viewport_px_per_mm;
            }
            self.active_tab_idx = new_idx;
            self.status_message = format!("Closed tab — active: {}", self.tab_title(new_idx));
        } else {
            self.doc_tabs.remove(idx);
            if idx < self.active_tab_idx {
                self.active_tab_idx -= 1;
            }
        }
    }

    fn draw_document_tabs(&mut self, ctx: &egui::Context) {
        let mut switch_to: Option<usize> = None;
        let mut close_idx: Option<usize> = None;
        let mut open_new = false;
        let tab_count = self.doc_tabs.len();

        egui::TopBottomPanel::top("document_tabs_bar")
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(30, 32, 37))
                    .inner_margin(egui::Margin::symmetric(6.0, 3.0))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(52, 55, 63))),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for i in 0..tab_count {
                        let is_active = i == self.active_tab_idx;
                        let title = self.tab_title(i);
                        let bg = if is_active {
                            Color32::from_rgb(46, 50, 58)
                        } else {
                            Color32::from_rgb(34, 36, 42)
                        };
                        let border = if is_active {
                            Stroke::new(1.2_f32, Color32::from_rgb(76, 175, 80))
                        } else {
                            Stroke::new(1.0_f32, Color32::from_rgb(54, 57, 65))
                        };
                        egui::Frame::none()
                            .fill(bg)
                            .stroke(border)
                            .rounding(egui::Rounding {
                                nw: 4.0,
                                ne: 4.0,
                                sw: 0.0,
                                se: 0.0,
                            })
                            .inner_margin(egui::Margin::symmetric(8.0, 3.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let label_color = if is_active {
                                        Color32::WHITE
                                    } else {
                                        Color32::from_rgb(175, 180, 190)
                                    };
                                    let lbl = ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(title)
                                                .size(11.5)
                                                .color(label_color),
                                        )
                                        .sense(egui::Sense::click()),
                                    );
                                    if lbl.clicked() && !is_active {
                                        switch_to = Some(i);
                                    }
                                    let close_btn = ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("x")
                                                    .size(10.5)
                                                    .color(Color32::from_rgb(160, 165, 175)),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text("Close Tab (Ctrl+W)");
                                    if close_btn.clicked() {
                                        close_idx = Some(i);
                                    }
                                });
                            });
                    }
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("+").strong().size(12.0))
                                .min_size(egui::vec2(22.0, 20.0)),
                        )
                        .on_hover_text("New Document Tab (Ctrl+N)")
                        .clicked()
                    {
                        open_new = true;
                    }
                });
            });

        if let Some(i) = close_idx {
            self.close_tab(i);
        } else if let Some(i) = switch_to {
            self.switch_to_tab(i);
        }
        if open_new {
            self.new_document();
        }
    }

    fn new_document(&mut self) {
        self.welcome_screen.open = true;
    }

    fn new_document_with_size(&mut self, name: String, width_mm: f64, height_mm: f64) {
        let doc = Document::new_with_size(name.clone(), width_mm, height_mm);
        let status = format!("New document: {} ({:.0} x {:.0} mm)", name, width_mm, height_mm);
        self.open_in_new_tab(doc, None, status);
    }

    fn record_recent_file(&mut self, path: &Path) {
        self.recent_files.retain(|p| p != path);
        self.recent_files.insert(0, path.to_path_buf());
        self.recent_files.truncate(10);
        save_recent_files(&self.recent_files);
    }

    fn open_path(&mut self, path: PathBuf) {
        // If already open in an existing tab, just switch to it
        for i in 0..self.doc_tabs.len() {
            let matches_path = if i == self.active_tab_idx {
                self.current_file.as_ref() == Some(&path)
            } else {
                self.doc_tabs[i]
                    .as_ref()
                    .and_then(|t| t.current_file.as_ref())
                    == Some(&path)
            };
            if matches_path {
                self.switch_to_tab(i);
                return;
            }
        }
        match std::fs::read_to_string(&path) {
            Ok(content) => match Document::from_vdek_json(&content) {
                Ok(doc) => {
                    self.record_recent_file(&path);
                    let status = format!("Opened {}", path.display());
                    self.open_in_new_tab(doc, Some(path), status);
                }
                Err(e) => {
                    self.status_message = format!("Failed to parse file: {}", e);
                }
            },
            Err(e) => {
                self.status_message = format!("Failed to read file: {}", e);
            }
        }
    }

    fn open_document(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Vector Dekorin", &["vdek", "json"])
            .pick_file()
        {
            self.open_path(path);
        }
    }

    fn recover_autosave(&mut self) {
        let p = autosave_path();
        match std::fs::read_to_string(&p) {
            Ok(content) => match Document::from_vdek_json(&content) {
                Ok(doc) => {
                    self.powerclip_edit = None;
                    self.canvas.powerclip_frame_outline = None;
                    self.doc = doc;
                    self.history = History::default();
                    self.selected_ids.clear();
                    self.current_file = None;
                    self.last_autosaved_doc = Some(self.doc.clone());
                    self.canvas.zoom_to_page(&self.doc);
                    self.status_message = "Recovered autosaved document".to_string();
                }
                Err(e) => {
                    self.status_message = format!("Autosave parse error: {}", e);
                }
            },
            Err(e) => {
                self.status_message = format!("Autosave read error: {}", e);
            }
        }
    }

    fn maybe_autosave(&mut self) {
        if !self.autosave_enabled || self.last_autosave.elapsed().as_secs() < 60 {
            return;
        }
        self.last_autosave = Instant::now();
        if self.doc.all_objects_iter().next().is_none() {
            return;
        }
        if self.last_autosaved_doc.as_ref() == Some(&self.doc) {
            return;
        }
        if let Ok(json) = self.doc.to_vdek_json() {
            if std::fs::write(autosave_path(), json).is_ok() {
                self.last_autosaved_doc = Some(self.doc.clone());
                self.status_message = "Autosaved backup".to_string();
            }
        }
    }

    fn draw_recovery_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_recovery_prompt {
            return;
        }
        let mut recover = false;
        let mut discard = false;
        egui::Window::new("Autosave Recovery")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("An autosaved backup from a previous session was found.");
                ui.label(
                    egui::RichText::new("Would you like to recover your unsaved work?")
                        .weak()
                        .small(),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Recover Backup").clicked() {
                        recover = true;
                    }
                    if ui.button("Discard").clicked() {
                        discard = true;
                    }
                });
            });
        if recover {
            self.show_recovery_prompt = false;
            self.recover_autosave();
        } else if discard {
            self.show_recovery_prompt = false;
            let _ = std::fs::remove_file(autosave_path());
        }
    }

    fn save_document(&mut self, save_as: bool) {
        let target_path = if !save_as && self.current_file.is_some() {
            self.current_file.clone()
        } else {
            rfd::FileDialog::new()
                .add_filter("Vector Dekorin", &["vdek"])
                .set_file_name(format!("{}.vdek", self.doc.name))
                .save_file()
        };

        if let Some(path) = target_path {
            match self.doc.to_vdek_json() {
                Ok(json) => {
                    if let Err(e) = std::fs::write(&path, json) {
                        self.status_message = format!("Save error: {}", e);
                    } else {
                        self.current_file = Some(path.clone());
                        self.last_autosaved_doc = Some(self.doc.clone());
                        self.record_recent_file(&path);
                        let _ = std::fs::remove_file(autosave_path());
                        self.status_message = format!("Saved {}", path.display());
                    }
                }
                Err(e) => {
                    self.status_message = format!("Serialize error: {}", e);
                }
            }
        }
    }

    fn import_asset(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "CorelDRAW, DXF, Vector & Images",
                &["cdr", "dxf", "svg", "png", "jpg", "jpeg", "webp"],
            )
            .pick_file()
        {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Imported")
                .to_string();
            let cx = self.doc.active_page().width_mm / 2.0;
            let cy = self.doc.active_page().height_mm / 2.0;

            if ext == "dxf" {
                match std::fs::read_to_string(&path) {
                    Ok(text) => {
                        let page_h = self.doc.active_page().height_mm;
                        match vector_core::import_dxf(&text, page_h) {
                            Ok(objs) => {
                                let count = objs.len();
                                let ids: Vec<Uuid> = objs.iter().map(|o| o.id).collect();
                                let prev = self.doc.clone();
                                self.doc.active_layer_mut().objects.extend(objs);
                                self.history.push_snapshot("Import DXF", prev);
                                self.selected_ids = ids;
                                self.active_tool = ToolKind::Pick;
                                self.canvas.zoom_to_all(&self.doc);
                                self.status_message =
                                    format!("Imported {} DXF entities from {}", count, path.display());
                            }
                            Err(e) => {
                                self.status_message = format!("DXF import failed: {}", e);
                            }
                        }
                    }
                    Err(e) => {
                        self.status_message = format!("Read error: {}", e);
                    }
                }
                return;
            }

            let res = if ext == "cdr" {
                import_cdr(&path, &name, cx, cy)
            } else {
                match std::fs::read(&path) {
                    Ok(bytes) => {
                        if ext == "svg" {
                            import_svg(&bytes, &name, cx, cy)
                        } else {
                            import_bitmap(&bytes, &name, cx, cy)
                        }
                    }
                    Err(e) => Err(format!("Read error: {}", e)),
                }
            };

            match res {
                Ok(obj) => {
                    let id = obj.id;
                    let prev = self.doc.clone();
                    self.doc.active_layer_mut().objects.push(obj);
                    self.history.push_snapshot("Import Asset", prev);
                    self.selected_ids = vec![id];
                    self.active_tool = ToolKind::Pick;
                    self.status_message = format!("Imported {}", path.display());
                }
                Err(e) => {
                    self.status_message = format!("Import failed: {}", e);
                }
            }
        }
    }

    fn trace_selected_bitmap(&mut self, mode: TraceMode) {
        if self.selected_ids.len() != 1 {
            return;
        }
        let id = self.selected_ids[0];
        let Some(obj) = self.doc.find_object(id).cloned() else {
            return;
        };
        match trace_bitmap_object(&obj, mode) {
            Ok(traced) => {
                let tid = traced.id;
                let prev = self.doc.clone();
                for layer in &mut self.doc.active_page_mut().layers {
                    layer.objects.retain(|o| o.id != id);
                }
                self.doc.active_layer_mut().objects.push(traced);
                self.history.push_snapshot("PowerTRACE Bitmap", prev);
                self.selected_ids = vec![tid];
                self.status_message = "PowerTRACE completed".to_string();
            }
            Err(e) => {
                self.status_message = format!("PowerTRACE error: {}", e);
            }
        }
    }

    fn draw_export_dialog(&mut self, ctx: &egui::Context) {
        if !self.export_dialog.open {
            return;
        }
        let mut open = true;
        let mut do_export = false;
        egui::Window::new("Export Document")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Format:");
                    ui.selectable_value(&mut self.export_dialog.format, ExportFormat::Png, "PNG");
                    ui.selectable_value(&mut self.export_dialog.format, ExportFormat::Jpg, "JPG");
                    ui.selectable_value(&mut self.export_dialog.format, ExportFormat::Svg, "SVG");
                    ui.selectable_value(&mut self.export_dialog.format, ExportFormat::Pdf, "PDF");
                    ui.selectable_value(&mut self.export_dialog.format, ExportFormat::Dxf, "DXF");
                    ui.selectable_value(&mut self.export_dialog.format, ExportFormat::Eps, "EPS");
                });
                ui.separator();

                match self.export_dialog.format {
                    ExportFormat::Png | ExportFormat::Jpg => {
                        ui.horizontal(|ui| {
                            ui.label("Resolution:");
                            ui.selectable_value(&mut self.export_dialog.dpi, 96.0, "96 DPI");
                            ui.selectable_value(&mut self.export_dialog.dpi, 150.0, "150 DPI");
                            ui.selectable_value(&mut self.export_dialog.dpi, 300.0, "300 DPI");
                        });
                        if self.export_dialog.format == ExportFormat::Png {
                            ui.checkbox(
                                &mut self.export_dialog.transparent_png,
                                "Transparent Background",
                            );
                        }
                    }
                    ExportFormat::Pdf => {
                        ui.checkbox(
                            &mut self.export_dialog.pdf_cmyk,
                            "Export Colors as DeviceCMYK (Print)",
                        );
                        ui.horizontal(|ui| {
                            ui.label("Bleed:");
                            ui.add(
                                egui::DragValue::new(&mut self.export_dialog.pdf_bleed_mm)
                                    .speed(0.5)
                                    .range(0.0..=25.0)
                                    .suffix(" mm"),
                            );
                            if ui.small_button("0 mm").clicked() {
                                self.export_dialog.pdf_bleed_mm = 0.0;
                            }
                            if ui.small_button("3 mm").clicked() {
                                self.export_dialog.pdf_bleed_mm = 3.0;
                            }
                        });
                        ui.checkbox(
                            &mut self.export_dialog.pdf_crop_marks,
                            "Include Crop / Trim Marks",
                        );
                    }
                    ExportFormat::Svg => {
                        ui.label("Exports vector paths, gradients, and opacity in mm.");
                    }
                    ExportFormat::Dxf => {
                        ui.label("Exports AutoCAD DXF polylines (mm) for laser cutting, CNC & cutting plotters.");
                    }
                    ExportFormat::Eps => {
                        ui.label("Exports CMYK Encapsulated PostScript (.eps) for screen printing & legacy RIPs.");
                    }
                }

                ui.separator();
                let has_sel = !self.selected_ids.is_empty();
                if !has_sel {
                    self.export_dialog.selected_only = false;
                }
                ui.add_enabled(
                    has_sel,
                    egui::Checkbox::new(
                        &mut self.export_dialog.selected_only,
                        format!("Selected Only ({} object(s))", self.selected_ids.len()),
                    ),
                );

                ui.add_space(8.0);
                let mut do_batch = false;
                ui.horizontal(|ui| {
                    if ui.button("Export...").clicked() {
                        do_export = true;
                    }
                    if self.doc.pages.len() > 1
                        && matches!(
                            self.export_dialog.format,
                            ExportFormat::Png | ExportFormat::Jpg | ExportFormat::Svg | ExportFormat::Dxf
                        )
                        && ui
                            .button(format!("Batch Export All {} Pages...", self.doc.pages.len()))
                            .clicked()
                    {
                        do_batch = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.export_dialog.open = false;
                    }
                });
                if do_batch {
                    self.export_dialog.open = false;
                    self.batch_export_all_pages();
                }
            });

        if !open {
            self.export_dialog.open = false;
        }
        if do_export {
            self.export_dialog.open = false;
            self.perform_export();
        }
    }

    fn perform_export(&mut self) {
        let (ext, filter_name) = match self.export_dialog.format {
            ExportFormat::Png => ("png", "PNG Image"),
            ExportFormat::Jpg => ("jpg", "JPEG Image"),
            ExportFormat::Svg => ("svg", "Scalable Vector Graphics"),
            ExportFormat::Pdf => ("pdf", "PDF Document"),
            ExportFormat::Dxf => ("dxf", "AutoCAD DXF (Laser / CNC)"),
            ExportFormat::Eps => ("eps", "Encapsulated PostScript (Print)"),
        };

        let Some(path) = rfd::FileDialog::new()
            .add_filter(filter_name, &[ext])
            .set_file_name(format!("{}.{}", self.doc.name, ext))
            .save_file()
        else {
            return;
        };

        let selected_doc = if self.export_dialog.selected_only && !self.selected_ids.is_empty() {
            build_selected_only_document(&self.doc, &self.selected_ids, &self.font_engine, 2.0)
        } else {
            None
        };
        let target_doc = selected_doc.as_ref().unwrap_or(&self.doc);

        let result: Result<Vec<u8>, String> = match self.export_dialog.format {
            ExportFormat::Png => export_png_bytes(
                target_doc,
                &self.font_engine,
                self.export_dialog.dpi,
                self.export_dialog.transparent_png,
            ),
            ExportFormat::Jpg => {
                export_jpg_bytes(target_doc, &self.font_engine, self.export_dialog.dpi)
            }
            ExportFormat::Svg => Ok(export_svg(target_doc, &self.font_engine).into_bytes()),
            ExportFormat::Pdf => Ok(export_pdf_with_options(
                target_doc,
                &self.font_engine,
                self.export_dialog.pdf_cmyk,
                self.export_dialog.pdf_bleed_mm,
                self.export_dialog.pdf_crop_marks,
            )),
            ExportFormat::Dxf => Ok(vector_core::export_dxf(target_doc, &self.font_engine).into_bytes()),
            ExportFormat::Eps => Ok(vector_core::export_eps(target_doc, &self.font_engine).into_bytes()),
        };

        match result {
            Ok(bytes) => match std::fs::write(&path, bytes) {
                Ok(_) => self.status_message = format!("Exported {}", path.display()),
                Err(e) => self.status_message = format!("Export write error: {}", e),
            },
            Err(e) => {
                self.status_message = format!("Export error: {}", e);
            }
        }
    }

    fn batch_export_all_pages(&mut self) {
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let ext = match self.export_dialog.format {
            ExportFormat::Png => "png",
            ExportFormat::Jpg => "jpg",
            ExportFormat::Svg => "svg",
            ExportFormat::Dxf => "dxf",
            ExportFormat::Eps => "eps",
            ExportFormat::Pdf => "pdf",
        };
        let mut exported = 0usize;
        for idx in 0..self.doc.pages.len() {
            let mut single = self.doc.clone();
            single.active_page_index = idx;
            let page_name: String = single.pages[idx]
                .name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                .collect();
            let file_path = folder.join(format!("page_{:02}_{}.{}", idx + 1, page_name, ext));
            let res: Result<Vec<u8>, String> = match self.export_dialog.format {
                ExportFormat::Png => export_png_bytes(
                    &single,
                    &self.font_engine,
                    self.export_dialog.dpi,
                    self.export_dialog.transparent_png,
                ),
                ExportFormat::Jpg => export_jpg_bytes(&single, &self.font_engine, self.export_dialog.dpi),
                ExportFormat::Svg => Ok(export_svg(&single, &self.font_engine).into_bytes()),
                ExportFormat::Dxf => Ok(vector_core::export_dxf(&single, &self.font_engine).into_bytes()),
                ExportFormat::Eps => Ok(vector_core::export_eps(&single, &self.font_engine).into_bytes()),
                ExportFormat::Pdf => Ok(export_pdf_with_options(
                    &single,
                    &self.font_engine,
                    self.export_dialog.pdf_cmyk,
                    self.export_dialog.pdf_bleed_mm,
                    self.export_dialog.pdf_crop_marks,
                )),
            };
            if let Ok(bytes) = res {
                if std::fs::write(&file_path, bytes).is_ok() {
                    exported += 1;
                }
            }
        }
        self.status_message = format!(
            "Batch exported {} page(s) as .{} to {}",
            exported,
            ext,
            folder.display()
        );
    }

    fn delete_selected(&mut self) {
        // 1. Delete selected guideline if any
        if let Some(gid) = self.canvas.selected_guideline_id.take() {
            let prev = self.doc.clone();
            self.doc
                .active_page_mut()
                .guidelines
                .retain(|g| g.id != gid);
            self.history.push_snapshot("Delete Guideline", prev);
            self.status_message = "Deleted guideline".to_string();
            return;
        }

        // 2. Delete selected node when in Shape Tool (F10)
        if self.active_tool == ToolKind::Shape && self.selected_ids.len() == 1 {
            if !self.canvas.selected_nodes.is_empty() {
                let id = self.selected_ids[0];
                self.delete_selected_nodes(id);
                return;
            }
        }

        // 3. Delete selected middle gradient stop when in Interactive Fill (G)
        if self.active_tool == ToolKind::InteractiveFill && self.selected_ids.len() == 1 {
            if let Some(stop_idx) = self.canvas.selected_gradient_stop {
                let id = self.selected_ids[0];
                if self.delete_gradient_stop(id, stop_idx) {
                    return;
                }
            }
        }

        if self.selected_ids.is_empty() {
            return;
        }
        let prev = self.doc.clone();
        let mut removed = false;
        for layer in &mut self.doc.active_page_mut().layers {
            let before = layer.objects.len();
            layer.objects.retain(|o| !self.selected_ids.contains(&o.id));
            if layer.objects.len() != before {
                removed = true;
            }
        }
        if removed {
            self.history.push_snapshot("Delete Selected", prev);
            self.selected_ids.clear();
            self.status_message = "Deleted selected object(s)".to_string();
        }
    }

    fn copy_selected(&mut self) {
        let items: Vec<_> = self
            .selected_ids
            .iter()
            .filter_map(|&id| self.doc.find_object(id).cloned())
            .collect();
        if !items.is_empty() {
            let count = items.len();
            self.clipboard = items;
            self.status_message = format!("Copied {} object(s)", count);
        }
    }

    fn cut_selected(&mut self) {
        self.copy_selected();
        if !self.clipboard.is_empty() {
            self.delete_selected();
            self.status_message = "Cut selected object(s)".to_string();
        }
    }

    fn paste_clipboard(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        let prev = self.doc.clone();
        let mut new_ids = Vec::with_capacity(self.clipboard.len());
        for orig in &self.clipboard {
            let mut pasted = orig.clone();
            pasted.id = Uuid::new_v4();
            new_ids.push(pasted.id);
            self.doc.active_layer_mut().objects.push(pasted);
        }
        self.history.push_snapshot("Paste", prev);
        self.selected_ids = new_ids;
        self.status_message = format!("Pasted {} object(s)", self.selected_ids.len());
    }

    fn select_all(&mut self) {
        self.selected_ids = self
            .doc
            .all_objects_iter()
            .filter(|o| !o.locked)
            .map(|o| o.id)
            .collect();
        self.status_message = format!("Selected {} object(s)", self.selected_ids.len());
    }

    fn nudge_selected(&mut self, dx: f64, dy: f64) {
        if self.selected_ids.is_empty() {
            return;
        }
        let prev = self.doc.clone();
        for &id in &self.selected_ids {
            if let Some(obj) = self.doc.find_object_mut(id) {
                obj.translate(dx, dy);
            }
        }
        self.history.push_snapshot("Nudge", prev);
    }

    fn mirror_selected(&mut self, horizontal: bool) {
        let prev = self.doc.clone();
        if mirror_objects(&mut self.doc, &self.selected_ids, &self.font_engine, horizontal) {
            let label = if horizontal {
                "Mirror Horizontally"
            } else {
                "Mirror Vertically"
            };
            self.history.push_snapshot(label, prev);
            self.status_message = label.to_string();
        }
    }

    fn run_distribute(&mut self, mode: DistributeMode, label: &str) {
        let prev = self.doc.clone();
        if distribute_objects(&mut self.doc, &self.selected_ids, &self.font_engine, mode) {
            self.history.push_snapshot(label, prev);
            self.status_message = label.to_string();
        }
    }

    fn blend_selected(&mut self, steps: usize) {
        if self.selected_ids.len() != 2 {
            return;
        }
        let Some(a) = self.doc.find_object(self.selected_ids[0]).cloned() else {
            return;
        };
        let Some(b) = self.doc.find_object(self.selected_ids[1]).cloned() else {
            return;
        };
        if let Some(blend) = create_blend(&a, &b, &self.font_engine, steps) {
            let bid = blend.id;
            let prev = self.doc.clone();
            self.doc.active_layer_mut().objects.push(blend);
            self.history.push_snapshot("Blend Objects", prev);
            self.selected_ids = vec![bid];
            self.status_message = format!("Created Blend ({} steps)", steps);
        }
    }

    fn warp_selected(&mut self, preset: EnvelopePreset, label: &str) {
        if self.selected_ids.len() != 1 {
            return;
        }
        let id = self.selected_ids[0];
        let strength = self.transform_state.warp_strength_pct / 100.0;

        // Prefer the live, editable envelope grid so the result can keep being
        // node-edited with the Envelope tool (F-key flyout).
        let prev = self.doc.clone();
        let editable = self
            .doc
            .find_object_mut(id)
            .map(|o| {
                vector_core::ensure_envelope(o, &self.font_engine)
                    && vector_core::apply_envelope_preset(o, preset, strength)
            })
            .unwrap_or(false);
        if editable {
            self.history.push_snapshot(label, prev);
            self.selected_ids = vec![id];
            self.status_message = format!("{} (editable envelope)", label);
            return;
        }

        // Fallback for shapes the grid builder cannot represent (e.g. groups
        // containing bitmaps): keep the previous destructive warp path.
        let Some(obj) = self.doc.find_object(id).cloned() else {
            return;
        };
        if let Some(warped) = apply_envelope_warp(&obj, &self.font_engine, preset, strength) {
            let wid = warped.id;
            let prev = self.doc.clone();
            for layer in &mut self.doc.active_page_mut().layers {
                if let Some(pos) = layer.objects.iter().position(|o| o.id == id) {
                    layer.objects[pos] = warped;
                    break;
                }
            }
            self.history.push_snapshot(label, prev);
            self.selected_ids = vec![wid];
            self.status_message = label.to_string();
        }
    }

    fn toggle_lock_selected(&mut self) {
        if self.selected_ids.is_empty() {
            return;
        }
        let prev = self.doc.clone();
        for &id in &self.selected_ids {
            if let Some(obj) = self.doc.find_object_mut(id) {
                obj.locked = !obj.locked;
            }
        }
        self.history.push_snapshot("Toggle Lock", prev);
        self.selected_ids.clear();
    }

    fn draw_context_menu(&mut self, ctx: &egui::Context) {
        let Some(pos) = self.canvas.context_menu_pos else {
            return;
        };
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.canvas.context_menu_pos = None;
            return;
        }

        let has_sel = !self.selected_ids.is_empty();
        let multi = self.selected_ids.len() >= 2;
        let single_is_group = self.selected_ids.len() == 1
            && self
                .doc
                .find_object(self.selected_ids[0])
                .map(|o| matches!(o.shape, ShapeKind::Group(_)))
                .unwrap_or(false);
        let single_has_pc = self.selected_ids.len() == 1
            && self
                .doc
                .find_object(self.selected_ids[0])
                .map(|o| !o.powerclip_contents.is_empty())
                .unwrap_or(false);

        let mut close = false;
        egui::Area::new(egui::Id::new("canvas_context_menu"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(Color32::from_rgb(38, 40, 46))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(76, 80, 90)))
                    .show(ui, |ui| {
                        ui.set_min_width(185.0);
                        if has_sel {
                            if ui.button("Convert to Curves (Ctrl+Q)").clicked() {
                                self.convert_selected_to_curves();
                                close = true;
                            }
                            if multi && ui.button("Group (Ctrl+G)").clicked() {
                                self.group_selected();
                                close = true;
                            }
                            if single_is_group && ui.button("Ungroup (Ctrl+U)").clicked() {
                                self.ungroup_selected();
                                close = true;
                            }
                            ui.separator();
                            if ui.button("Order: To Front").clicked() {
                                self.reorder_selected(OrderOp::ToFront);
                                close = true;
                            }
                            if ui.button("Order: To Back").clicked() {
                                self.reorder_selected(OrderOp::ToBack);
                                close = true;
                            }
                            if ui.button("Order: Forward One").clicked() {
                                self.reorder_selected(OrderOp::ForwardOne);
                                close = true;
                            }
                            if ui.button("Order: Back One").clicked() {
                                self.reorder_selected(OrderOp::BackOne);
                                close = true;
                            }
                            ui.separator();
                            if ui.button("Mirror Horizontally (Flip H)").clicked() {
                                self.mirror_selected(true);
                                close = true;
                            }
                            if ui.button("Mirror Vertically (Flip V)").clicked() {
                                self.mirror_selected(false);
                                close = true;
                            }
                            if multi && ui.button("PowerClip Inside").clicked() {
                                self.powerclip_selected();
                                close = true;
                            }
                            if single_has_pc && self.powerclip_edit.is_none() {
                                if ui.button("Edit PowerClip").clicked() {
                                    let cid = self.selected_ids[0];
                                    self.enter_powerclip_edit(cid);
                                    close = true;
                                }
                            }
                            if single_has_pc && ui.button("Extract PowerClip").clicked() {
                                self.extract_selected_powerclip();
                                close = true;
                            }
                            if self.powerclip_edit.is_some()
                                && ui.button("Finish Editing PowerClip (Esc)").clicked()
                            {
                                self.finish_powerclip_edit();
                                close = true;
                            }
                            ui.separator();
                            if ui.button("Lock / Unlock Object").clicked() {
                                self.toggle_lock_selected();
                                close = true;
                            }
                            if ui.button("Cut (Ctrl+X)").clicked() {
                                self.cut_selected();
                                close = true;
                            }
                            if ui.button("Copy (Ctrl+C)").clicked() {
                                self.copy_selected();
                                close = true;
                            }
                            if ui.button("Duplicate (Ctrl+D)").clicked() {
                                self.duplicate_selected();
                                close = true;
                            }
                            if ui.button("Delete (Del)").clicked() {
                                self.delete_selected();
                                close = true;
                            }
                        } else {
                            if !self.clipboard.is_empty() && ui.button("Paste (Ctrl+V)").clicked() {
                                self.paste_clipboard();
                                close = true;
                            }
                            if ui.button("Select All (Ctrl+A)").clicked() {
                                self.select_all();
                                close = true;
                            }
                            if ui.button("Zoom to Page (Shift+F4)").clicked() {
                                self.canvas.zoom_to_page(&self.doc);
                                close = true;
                            }
                            if ui.button("Zoom to All (F4)").clicked() {
                                self.canvas.zoom_to_all(&self.doc);
                                close = true;
                            }
                        }
                    });
            });

        if close {
            self.canvas.context_menu_pos = None;
        }
    }

    fn selection_center_and_angle(&self, ids: &[Uuid]) -> Option<(kurbo::Point, f64)> {
        let mut union: Option<kurbo::Rect> = None;
        let mut first_angle = 0.0;
        let mut got_first = false;
        for &id in ids {
            if let Some(obj) = self.doc.find_object(id) {
                if !got_first {
                    first_angle = obj.rotation_degrees();
                    got_first = true;
                }
                let b = self.font_engine.object_world_bounds(obj);
                union = Some(match union {
                    Some(u) => u.union(b),
                    None => b,
                });
            }
        }
        let u = union?;
        Some((
            kurbo::Point::new((u.x0 + u.x1) * 0.5, (u.y0 + u.y1) * 0.5),
            first_angle,
        ))
    }

    fn duplicate_selected(&mut self) {
        if self.selected_ids.is_empty() {
            return;
        }
        let clones: Vec<_> = self
            .selected_ids
            .iter()
            .filter_map(|&id| self.doc.find_object(id).cloned())
            .collect();
        if clones.is_empty() {
            return;
        }
        let Some((cur_center, cur_angle)) = self.selection_center_and_angle(&self.selected_ids)
        else {
            return;
        };

        // CorelDRAW Smart Duplicate: if user moved/rotated the last duplicate, repeat that exact delta!
        let (dx, dy, d_angle) = if let Some(ref tracker) = self.smart_dup {
            if tracker.dup_ids == self.selected_ids {
                let moved_dx = cur_center.x - tracker.orig_center.x;
                let moved_dy = cur_center.y - tracker.orig_center.y;
                let moved_rot = cur_angle - tracker.orig_angle_deg;
                if moved_dx.hypot(moved_dy) > 0.05 || moved_rot.abs() > 0.05 {
                    (moved_dx, moved_dy, moved_rot)
                } else {
                    (tracker.delta_x, tracker.delta_y, tracker.delta_angle_deg)
                }
            } else {
                (8.0, 8.0, 0.0)
            }
        } else {
            (8.0, 8.0, 0.0)
        };

        let prev = self.doc.clone();
        let mut new_ids = Vec::with_capacity(clones.len());
        let rot_rad = d_angle.to_radians();
        let pivot_after = kurbo::Point::new(cur_center.x + dx, cur_center.y + dy);
        let rot_xf = if d_angle.abs() > 1e-4 {
            kurbo::Affine::translate((pivot_after.x, pivot_after.y))
                * kurbo::Affine::rotate(rot_rad)
                * kurbo::Affine::translate((-pivot_after.x, -pivot_after.y))
        } else {
            kurbo::Affine::IDENTITY
        };

        for mut clone in clones {
            clone.id = Uuid::new_v4();
            clone.name = format!("{} Copy", clone.name);
            clone.translate(dx, dy);
            if d_angle.abs() > 1e-4 {
                let next = rot_xf * clone.affine();
                clone.set_affine(next);
            }
            new_ids.push(clone.id);
            self.doc.active_layer_mut().objects.push(clone);
        }
        self.history.push_snapshot("Duplicate", prev);
        self.selected_ids = new_ids.clone();

        if let Some((new_center, new_angle)) = self.selection_center_and_angle(&new_ids) {
            self.smart_dup = Some(SmartDupTracker {
                dup_ids: new_ids,
                orig_center: new_center,
                orig_angle_deg: new_angle,
                delta_x: dx,
                delta_y: dy,
                delta_angle_deg: d_angle,
            });
        }
        self.status_message = format!("Smart Duplicate (dx:{:.1} dy:{:.1} rot:{:.1}°)", dx, dy, d_angle);
    }

    fn convert_selected_to_curves(&mut self) {
        if self.selected_ids.is_empty() {
            return;
        }
        let prev = self.doc.clone();
        let mut converted = false;
        for &id in &self.selected_ids {
            if let Some(obj) = self.doc.find_object_mut(id) {
                if self.font_engine.convert_text_to_curves(obj) || obj.convert_to_curves() {
                    converted = true;
                }
            }
        }
        if converted {
            self.history.push_snapshot("Convert to Curves", prev);
            self.status_message = "Converted to Curves".to_string();
        }
    }

    fn group_selected(&mut self) {
        let prev = self.doc.clone();
        if let Some(gid) = group_objects(&mut self.doc, &self.selected_ids) {
            self.history.push_snapshot("Group", prev);
            self.selected_ids = vec![gid];
            self.status_message = "Grouped objects".to_string();
        }
    }

    fn ungroup_selected(&mut self) {
        if self.selected_ids.len() != 1 {
            return;
        }
        let id = self.selected_ids[0];
        let prev = self.doc.clone();
        let new_ids = ungroup_object(&mut self.doc, id);
        if !new_ids.is_empty() {
            self.history.push_snapshot("Ungroup", prev);
            self.selected_ids = new_ids;
            self.status_message = "Ungrouped".to_string();
        }
    }

    fn break_selected_contour_apart(&mut self) {
        if self.selected_ids.len() != 1 {
            return;
        }
        let id = self.selected_ids[0];
        let prev = self.doc.clone();
        // If selected object is Text on Path, detach it first
        if let Some(obj) = self.doc.find_object_mut(id) {
            if detach_text_from_path(obj) {
                self.history.push_snapshot("Detach Text from Path", prev);
                self.status_message = "Detached Text from Path".to_string();
                return;
            }
        }
        let broken = break_contour_apart(&mut self.doc, id, &self.font_engine);
        if !broken.is_empty() {
            self.history.push_snapshot("Break Contour Apart", prev);
            self.selected_ids = broken;
            self.status_message = "Broke Contour Apart".to_string();
        }
    }

    fn powerclip_selected(&mut self) {
        if self.selected_ids.len() < 2 {
            return;
        }
        let container_id = *self.selected_ids.last().unwrap();
        let content_ids = self.selected_ids[..self.selected_ids.len() - 1].to_vec();
        let prev = self.doc.clone();
        if powerclip_inside(&mut self.doc, &content_ids, container_id) {
            self.history.push_snapshot("PowerClip Inside", prev);
            self.selected_ids = vec![container_id];
            self.status_message = "Placed inside PowerClip frame".to_string();
        }
    }

    fn extract_selected_powerclip(&mut self) {
        if self.selected_ids.len() != 1 {
            return;
        }
        let id = self.selected_ids[0];
        let prev = self.doc.clone();
        let extracted = extract_powerclip(&mut self.doc, id);
        if !extracted.is_empty() {
            self.history.push_snapshot("Extract PowerClip", prev);
            self.selected_ids = extracted;
            self.status_message = "Extracted PowerClip contents".to_string();
        }
    }

    fn enter_powerclip_edit(&mut self, container_id: Uuid) {
        if self.powerclip_edit.is_some() {
            self.finish_powerclip_edit();
        }
        let Some(container) = self.doc.find_object(container_id).cloned() else {
            return;
        };
        if container.powerclip_contents.is_empty() {
            return;
        }
        let doc_snapshot_before = self.doc.clone();
        let other_ids_before: Vec<Uuid> = self.doc.all_objects_iter().map(|o| o.id).collect();

        // Compute world-space clipping frame outline so CorelDRAW's blue boundary stays visible
        let mut frame_bez = match &container.shape {
            ShapeKind::Text(td) => self.font_engine.text_to_local_path(td),
            _ => container.shape.to_local_path(),
        };
        frame_bez.apply_affine(container.affine());
        self.canvas.powerclip_frame_outline = Some(frame_bez);

        let was_locked = container.locked;
        if let Some(c_mut) = self.doc.find_object_mut(container_id) {
            c_mut.locked = true;
        }

        let content_ids = extract_powerclip(&mut self.doc, container_id);
        if content_ids.is_empty() {
            self.canvas.powerclip_frame_outline = None;
            self.doc = doc_snapshot_before;
            return;
        }

        self.selected_ids = content_ids.clone();
        self.active_tool = ToolKind::Pick;
        self.canvas.pick_mode = crate::tools::PickMode::Resize;
        self.status_message = format!(
            "Editing PowerClip '{}' — geser/edit isi lalu klik Finish atau tekan Esc",
            container.name
        );
        self.powerclip_edit = Some(PowerClipEditSession {
            container_id,
            container_name: container.name,
            content_ids,
            other_ids_before,
            doc_snapshot_before,
            was_locked,
        });
    }

    fn finish_powerclip_edit(&mut self) {
        let Some(session) = self.powerclip_edit.take() else {
            return;
        };
        self.canvas.powerclip_frame_outline = None;
        self.canvas.editing_text_id = None;

        if let Some(c_mut) = self.doc.find_object_mut(session.container_id) {
            c_mut.locked = session.was_locked;
        }

        // Pack all original contents still present + any newly created/duplicated objects during edit
        let mut pack_ids: Vec<Uuid> = Vec::new();
        for layer in &self.doc.active_page().layers {
            for obj in &layer.objects {
                if obj.id == session.container_id {
                    continue;
                }
                if session.content_ids.contains(&obj.id)
                    || !session.other_ids_before.contains(&obj.id)
                {
                    pack_ids.push(obj.id);
                }
            }
        }
        if !pack_ids.is_empty() {
            powerclip_inside(&mut self.doc, &pack_ids, session.container_id);
        }
        self.history
            .push_snapshot("Edit PowerClip", session.doc_snapshot_before);
        self.selected_ids = vec![session.container_id];
        self.status_message = format!("Finished editing PowerClip '{}'", session.container_name);
    }

    fn cancel_powerclip_edit(&mut self) {
        let Some(session) = self.powerclip_edit.take() else {
            return;
        };
        self.canvas.powerclip_frame_outline = None;
        self.canvas.editing_text_id = None;
        self.doc = session.doc_snapshot_before;
        self.selected_ids = vec![session.container_id];
        self.status_message = format!("Canceled editing PowerClip '{}'", session.container_name);
    }

    fn draw_powerclip_edit_bar(&mut self, ctx: &egui::Context) {
        let Some(ref session) = self.powerclip_edit else {
            return;
        };
        let label = format!("Editing PowerClip: {}", session.container_name);
        let mut finish = false;
        let mut cancel = false;
        egui::Area::new(egui::Id::new("powerclip_edit_bar"))
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 102.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Color32::from_rgb(28, 34, 42))
                    .stroke(Stroke::new(1.5_f32, Color32::from_rgb(0, 174, 239)))
                    .rounding(6.0)
                    .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(label)
                                    .strong()
                                    .color(Color32::from_rgb(130, 220, 255)),
                            );
                            ui.separator();
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Finish Editing (Esc)")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(46, 125, 50)),
                                )
                                .clicked()
                            {
                                finish = true;
                            }
                            if ui.button("Cancel").clicked() {
                                cancel = true;
                            }
                        });
                    });
            });
        if finish {
            self.finish_powerclip_edit();
        } else if cancel {
            self.cancel_powerclip_edit();
        }
    }

    fn can_fit_text_to_path(&self) -> bool {
        if self.selected_ids.len() != 2 {
            return false;
        }
        let a = self.doc.find_object(self.selected_ids[0]);
        let b = self.doc.find_object(self.selected_ids[1]);
        matches!(
            (a.map(|o| &o.shape), b.map(|o| &o.shape)),
            (Some(ShapeKind::Text(_)), Some(_)) | (Some(_), Some(ShapeKind::Text(_)))
        )
    }

    fn fit_selected_text_to_path(&mut self) {
        if self.selected_ids.len() != 2 {
            return;
        }
        let Some(a) = self.doc.find_object(self.selected_ids[0]).cloned() else {
            return;
        };
        let Some(b) = self.doc.find_object(self.selected_ids[1]).cloned() else {
            return;
        };
        let (text_id, path_obj) = if matches!(a.shape, ShapeKind::Text(_)) {
            (a.id, b)
        } else if matches!(b.shape, ShapeKind::Text(_)) {
            (b.id, a)
        } else {
            return;
        };
        let prev = self.doc.clone();
        let ok = self
            .doc
            .find_object_mut(text_id)
            .map(|t| attach_text_to_path(t, &path_obj))
            .unwrap_or(false);
        if ok {
            self.history.push_snapshot("Fit Text to Path", prev);
            self.selected_ids = vec![text_id];
            self.status_message = "Attached Text to Path (Live)".to_string();
        }
    }

    fn reorder_selected(&mut self, op: OrderOp) {
        let Some(&id) = self.selected_ids.last() else {
            return;
        };
        let prev = self.doc.clone();
        if reorder_object(&mut self.doc, id, op) {
            self.history.push_snapshot("Reorder", prev);
        }
    }

    fn run_align(&mut self, mode: AlignMode, label: &str) {
        let prev = self.doc.clone();
        if align_objects(&mut self.doc, &self.selected_ids, mode) {
            self.history.push_snapshot(label, prev);
            self.status_message = label.to_string();
        }
    }

    fn run_shaping(&mut self, op: ShapingOp) {
        if self.selected_ids.len() < 2 {
            return;
        }
        let objs: Vec<_> = self
            .selected_ids
            .iter()
            .filter_map(|&id| self.doc.find_object(id).cloned())
            .collect();
        if objs.len() < 2 {
            return;
        }
        let Some(result) = apply_shaping(&objs, op) else {
            return;
        };
        let prev = self.doc.clone();
        for layer in &mut self.doc.active_page_mut().layers {
            layer.objects.retain(|o| !self.selected_ids.contains(&o.id));
        }
        let new_ids: Vec<Uuid> = result.iter().map(|o| o.id).collect();
        self.doc.active_layer_mut().objects.extend(result);
        let label = match op {
            ShapingOp::Weld => "Weld",
            ShapingOp::Trim => "Trim",
            ShapingOp::Intersect => "Intersect",
            ShapingOp::Simplify => "Simplify",
        };
        self.history.push_snapshot(label, prev);
        self.selected_ids = new_ids;
        self.status_message = format!("Applied {}", label);
    }

    fn apply_palette_color(&mut self, color: Option<Color>, is_outline: bool) {
        if self.selected_ids.is_empty() {
            return;
        }
        // In Interactive Fill (G), left-clicking a palette color updates the selected gradient stop!
        if !is_outline && self.active_tool == ToolKind::InteractiveFill && self.selected_ids.len() == 1 {
            if let (Some(c), Some(stop_idx)) = (color, self.canvas.selected_gradient_stop) {
                let id = self.selected_ids[0];
                let mut updated = false;
                let prev = self.doc.clone();
                if let Some(obj) = self.doc.find_object_mut(id) {
                    if let Some(FillStyle::Fountain(ref mut ff)) = obj.style.fill {
                        ff.ensure_stops();
                        if let Some(st) = ff.stops.get_mut(stop_idx) {
                            st.color = c;
                            ff.ensure_stops();
                            updated = true;
                        }
                    }
                }
                if updated {
                    self.history.push_snapshot("Change Gradient Stop Color", prev);
                    return;
                }
            }
        }

        let prev = self.doc.clone();
        for &id in &self.selected_ids {
            if let Some(obj) = self.doc.find_object_mut(id) {
                if is_outline {
                    obj.style.stroke = color.map(|c| {
                        let mut next = obj
                            .style
                            .stroke
                            .clone()
                            .unwrap_or_else(|| StrokeStyle::solid(c, 0.35));
                        next.color = c;
                        next.width_mm = next.width_mm.max(0.35);
                        next
                    });
                } else {
                    obj.style.fill = color.map(FillStyle::Solid);
                }
            }
        }
        self.history.push_snapshot(
            if is_outline {
                "Change Outline"
            } else {
                "Change Fill"
            },
            prev,
        );
    }

    fn draw_menu_and_toolbars(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_bars").show(ctx, |ui| {
            // 1. Menu Bar
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New / Presets... (Ctrl+N)").clicked() {
                        self.new_document();
                        ui.close_menu();
                    }
                    if ui.button("Open... (Ctrl+O)").clicked() {
                        self.open_document();
                        ui.close_menu();
                    }
                    ui.menu_button("Open Recent", |ui| {
                        if self.recent_files.is_empty() {
                            ui.label(egui::RichText::new("(No recent files)").weak().small());
                        } else {
                            let mut to_open: Option<PathBuf> = None;
                            for p in &self.recent_files {
                                let label = p
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("Untitled.vdek");
                                if ui
                                    .button(label)
                                    .on_hover_text(p.to_string_lossy().as_ref())
                                    .clicked()
                                {
                                    to_open = Some(p.clone());
                                    ui.close_menu();
                                }
                            }
                            if let Some(p) = to_open {
                                self.open_path(p);
                            }
                            ui.separator();
                            if ui.button("Clear Recent").clicked() {
                                self.recent_files.clear();
                                save_recent_files(&self.recent_files);
                                ui.close_menu();
                            }
                        }
                    });
                    if ui.button("Save (Ctrl+S)").clicked() {
                        self.save_document(false);
                        ui.close_menu();
                    }
                    if ui.button("Save As... (Ctrl+Shift+S)").clicked() {
                        self.save_document(true);
                        ui.close_menu();
                    }
                    ui.separator();
                    ui.checkbox(&mut self.autosave_enabled, "Autosave (every 60s)");
                    if ui
                        .add_enabled(autosave_path().exists(), egui::Button::new("Recover Autosave"))
                        .clicked()
                    {
                        self.recover_autosave();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Import CDR / SVG / Image... (Ctrl+I)").clicked() {
                        self.import_asset();
                        ui.close_menu();
                    }
                    if ui.button("Export... (Ctrl+E)").clicked() {
                        self.export_dialog.open = true;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Print... (Ctrl+P)").clicked() {
                        self.print_dialog.open_dialog();
                        ui.close_menu();
                    }
                    if ui.button("Print Merge / Mail Merge (CSV)...").clicked() {
                        self.print_merge.open = true;
                        ui.close_menu();
                    }
                    if ui.button("Imposition / Auto N-Up Sheet...").clicked() {
                        self.imposition.open = true;
                        ui.close_menu();
                    }
                    if ui.button("Collect for Output (Print Package)...").clicked() {
                        self.collect_for_output();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Document Info & Preflight...").clicked() {
                        self.preflight_dialog_open = true;
                        ui.close_menu();
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if ui
                        .add_enabled(self.history.can_undo(), egui::Button::new("Undo (Ctrl+Z)"))
                        .clicked()
                    {
                        self.history.undo(&mut self.doc);
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            self.history.can_redo(),
                            egui::Button::new("Redo (Ctrl+Shift+Z)"),
                        )
                        .clicked()
                    {
                        self.history.redo(&mut self.doc);
                        ui.close_menu();
                    }
                    ui.separator();
                    let has_sel = !self.selected_ids.is_empty();
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Cut (Ctrl+X)"))
                        .clicked()
                    {
                        self.cut_selected();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Copy (Ctrl+C)"))
                        .clicked()
                    {
                        self.copy_selected();
                        ui.close_menu();
                    }
                    if ui.button("Copy as PNG Image (Ctrl+Shift+C)").clicked() {
                        self.copy_selection_as_png_to_clipboard();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(!self.clipboard.is_empty(), egui::Button::new("Paste (Ctrl+V)"))
                        .clicked()
                    {
                        self.paste_clipboard();
                        ui.close_menu();
                    }
                    if ui.button("Select All (Ctrl+A)").clicked() {
                        self.select_all();
                        ui.close_menu();
                    }
                    ui.menu_button("Select All By Type", |ui| {
                        if ui.button("All Text Objects").clicked() {
                            self.select_all_by_type(|o| matches!(o.shape, ShapeKind::Text(_)), "Text");
                            ui.close_menu();
                        }
                        if ui.button("All Curves & Shapes").clicked() {
                            self.select_all_by_type(
                                |o| {
                                    matches!(
                                        o.shape,
                                        ShapeKind::Path(_)
                                            | ShapeKind::Rectangle { .. }
                                            | ShapeKind::Ellipse { .. }
                                            | ShapeKind::Polygon { .. }
                                    )
                                },
                                "Curves & Shapes",
                            );
                            ui.close_menu();
                        }
                        if ui.button("All Bitmaps / Images").clicked() {
                            self.select_all_by_type(|o| matches!(o.shape, ShapeKind::Bitmap(_)), "Bitmaps");
                            ui.close_menu();
                        }
                        if ui.button("All PowerClips").clicked() {
                            self.select_all_by_type(|o| !o.powerclip_contents.is_empty(), "PowerClips");
                            ui.close_menu();
                        }
                    });
                    ui.separator();
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Duplicate (Ctrl+D)"))
                        .clicked()
                    {
                        self.duplicate_selected();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Delete (Del)"))
                        .clicked()
                    {
                        self.delete_selected();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Outline Pen... (F12)"))
                        .clicked()
                    {
                        self.open_outline_pen_dialog();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Copy Properties From..."))
                        .clicked()
                    {
                        self.copy_props.source_id = self
                            .doc
                            .all_objects_iter()
                            .find(|o| !self.selected_ids.contains(&o.id))
                            .map(|o| o.id);
                        self.copy_props.open = true;
                        ui.close_menu();
                    }
                    if ui.button("Find & Replace Color...").clicked() {
                        if let Some(first) = collect_document_colors(&self.doc).first() {
                            self.find_replace_color.from_color = [first.r, first.g, first.b];
                        }
                        self.find_replace_color.open = true;
                        ui.close_menu();
                    }
                    if ui.button("Find & Replace Text... (Ctrl+H)").clicked() {
                        self.find_replace_text.open = true;
                        ui.close_menu();
                    }
                });
                ui.menu_button("View", |ui| {
                    if ui
                        .checkbox(&mut self.canvas.viewport.wireframe, "Wireframe View (Shift+F9)")
                        .changed()
                    {
                        self.status_message = if self.canvas.viewport.wireframe {
                            "Wireframe View: ON".to_string()
                        } else {
                            "Wireframe View: OFF".to_string()
                        };
                    }
                    ui.separator();
                    if ui.button("Zoom to Page (Shift+F4)").clicked() {
                        self.canvas.zoom_to_page(&self.doc);
                        ui.close_menu();
                    }
                    if ui.button("Zoom to All Objects (F4)").clicked() {
                        self.canvas.zoom_to_all(&self.doc);
                        ui.close_menu();
                    }
                    ui.separator();
                    ui.checkbox(&mut self.doc.snap.show_grid, "Show Grid");
                    ui.checkbox(&mut self.doc.snap.snap_to_grid, "Snap to Grid");
                    ui.separator();
                    {
                        let page = self.doc.active_page_mut();
                        ui.checkbox(&mut page.show_bleed, "Show Bleed Box (Red)");
                        if page.show_bleed {
                            ui.horizontal(|ui| {
                                ui.label("Bleed:");
                                ui.add(
                                    egui::DragValue::new(&mut page.bleed_mm)
                                        .speed(0.5)
                                        .range(0.5..=25.0)
                                        .suffix(" mm"),
                                );
                            });
                        }
                        ui.checkbox(&mut page.show_safe_margin, "Show Safe Margin (Blue)");
                        if page.show_safe_margin {
                            ui.horizontal(|ui| {
                                ui.label("Margin:");
                                ui.add(
                                    egui::DragValue::new(&mut page.safe_margin_mm)
                                        .speed(0.5)
                                        .range(1.0..=40.0)
                                        .suffix(" mm"),
                                );
                            });
                        }
                        ui.horizontal(|ui| {
                            ui.label("Page BG:");
                            let bg = page.background.unwrap_or(Color::WHITE);
                            let mut rgb = [bg.r, bg.g, bg.b];
                            if ui.color_edit_button_srgb(&mut rgb).changed() {
                                page.background = Some(Color::rgb(rgb[0], rgb[1], rgb[2]));
                            }
                            if page.background.is_some() && ui.small_button("White").clicked() {
                                page.background = None;
                            }
                        });
                    }
                    ui.separator();
                    ui.checkbox(
                        &mut self.doc.snap.snap_to_objects,
                        "Smart Guides (Snap to Objects)",
                    );
                    ui.checkbox(&mut self.doc.snap.snap_to_guidelines, "Snap to Guidelines");
                    ui.checkbox(&mut self.doc.snap.snap_to_page, "Snap to Page");
                    if ui.button("Clear Guidelines").clicked() {
                        let prev = self.doc.clone();
                        self.doc.active_page_mut().guidelines.clear();
                        self.history.push_snapshot("Clear Guidelines", prev);
                        ui.close_menu();
                    }
                    ui.separator();
                    let mut use_gpu = self.canvas.renderer.is_gpu();
                    if ui.checkbox(&mut use_gpu, "Use GPU Renderer (Vello/wgpu)").changed() {
                        self.canvas.renderer.set_gpu(use_gpu);
                        self.status_message =
                            format!("Renderer: {}", self.canvas.renderer.backend_name());
                    }
                    ui.separator();
                    ui.menu_button("Workspace Theme", |ui| {
                        for th in [
                            WorkspaceTheme::ModernDark,
                            WorkspaceTheme::MediumGray,
                            WorkspaceTheme::ClassicLight,
                        ] {
                            if ui
                                .selectable_label(self.workspace_theme == th, th.label())
                                .clicked()
                            {
                                self.workspace_theme = th;
                                apply_workspace_theme(ctx, th);
                                let _ = std::fs::write(app_data_dir().join("theme.txt"), th.id());
                                self.status_message = format!("Theme: {}", th.label());
                                ui.close_menu();
                            }
                        }
                    });
                });
                ui.menu_button("Layout", |ui| {
                    let cur = self.doc.active_page_index;
                    let total = self.doc.pages.len();
                    if ui.button("Insert Page After").clicked() {
                        self.insert_page_after(cur);
                        ui.close_menu();
                    }
                    if ui.button("Duplicate Current Page").clicked() {
                        self.duplicate_page(cur);
                        ui.close_menu();
                    }
                    if ui.button("Rename Current Page...").clicked() {
                        let name = self.doc.pages[cur].name.clone();
                        self.rename_page_dialog = Some((cur, name));
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.add_enabled(cur > 0, egui::Button::new("Move Page Left")).clicked() {
                        self.move_page(cur, cur - 1);
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(cur + 1 < total, egui::Button::new("Move Page Right"))
                        .clicked()
                    {
                        self.move_page(cur, cur + 1);
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(total > 1, egui::Button::new("Delete Current Page"))
                        .clicked()
                    {
                        self.delete_page(cur);
                        ui.close_menu();
                    }
                });
                ui.menu_button("Arrange", |ui| {
                    let has_sel = !self.selected_ids.is_empty();
                    let multi = self.selected_ids.len() >= 2;
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Convert to Curves (Ctrl+Q)"))
                        .clicked()
                    {
                        self.convert_selected_to_curves();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Convert Outline to Object (Ctrl+Shift+Q)"))
                        .clicked()
                    {
                        self.convert_selected_outline_to_object();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(multi, egui::Button::new("Join Open Curves (DXF)"))
                        .clicked()
                    {
                        self.join_selected_open_curves();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(multi, egui::Button::new("Group (Ctrl+G)"))
                        .clicked()
                    {
                        self.group_selected();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(self.selected_ids.len() == 1, egui::Button::new("Ungroup (Ctrl+U)"))
                        .clicked()
                    {
                        self.ungroup_selected();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(self.selected_ids.len() == 1, egui::Button::new("Break Contour Apart (Ctrl+K)"))
                        .clicked()
                    {
                        self.break_selected_contour_apart();
                        ui.close_menu();
                    }
                    ui.separator();
                    ui.menu_button("Shaping", |ui| {
                        if ui.add_enabled(multi, egui::Button::new("Weld")).clicked() {
                            self.run_shaping(ShapingOp::Weld);
                            ui.close_menu();
                        }
                        if ui.add_enabled(multi, egui::Button::new("Trim")).clicked() {
                            self.run_shaping(ShapingOp::Trim);
                            ui.close_menu();
                        }
                        if ui.add_enabled(multi, egui::Button::new("Intersect")).clicked() {
                            self.run_shaping(ShapingOp::Intersect);
                            ui.close_menu();
                        }
                        if ui.add_enabled(multi, egui::Button::new("Simplify")).clicked() {
                            self.run_shaping(ShapingOp::Simplify);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("Order", |ui| {
                        if ui.add_enabled(has_sel, egui::Button::new("To Front (Shift+PgUp)")).clicked() {
                            self.reorder_selected(OrderOp::ToFront);
                            ui.close_menu();
                        }
                        if ui.add_enabled(has_sel, egui::Button::new("To Back (Shift+PgDn)")).clicked() {
                            self.reorder_selected(OrderOp::ToBack);
                            ui.close_menu();
                        }
                        if ui.add_enabled(has_sel, egui::Button::new("Forward One (Ctrl+PgUp)")).clicked() {
                            self.reorder_selected(OrderOp::ForwardOne);
                            ui.close_menu();
                        }
                        if ui.add_enabled(has_sel, egui::Button::new("Back One (Ctrl+PgDn)")).clicked() {
                            self.reorder_selected(OrderOp::BackOne);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("PowerClip", |ui| {
                        if ui
                            .add_enabled(multi, egui::Button::new("Place Inside Frame"))
                            .clicked()
                        {
                            self.powerclip_selected();
                            ui.close_menu();
                        }
                        let single_has_pc = self.selected_ids.len() == 1
                            && self
                                .doc
                                .find_object(self.selected_ids[0])
                                .map(|o| !o.powerclip_contents.is_empty())
                                .unwrap_or(false);
                        if ui
                            .add_enabled(
                                single_has_pc && self.powerclip_edit.is_none(),
                                egui::Button::new("Edit Contents"),
                            )
                            .clicked()
                        {
                            let cid = self.selected_ids[0];
                            self.enter_powerclip_edit(cid);
                            ui.close_menu();
                        }
                        if self.powerclip_edit.is_some()
                            && ui.button("Finish Editing PowerClip (Esc)").clicked()
                        {
                            self.finish_powerclip_edit();
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(single_has_pc, egui::Button::new("Extract Contents"))
                            .clicked()
                        {
                            self.extract_selected_powerclip();
                            ui.close_menu();
                        }
                    });
                    ui.separator();
                    if ui
                        .add_enabled(multi, egui::Button::new("Fit Text to Path"))
                        .clicked()
                    {
                        self.fit_selected_text_to_path();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Center to Page (P)"))
                        .clicked()
                    {
                        self.run_align(AlignMode::CenterToPage, "Center to Page");
                        ui.close_menu();
                    }
                    ui.menu_button("Mirror", |ui| {
                        if ui
                            .add_enabled(has_sel, egui::Button::new("Mirror Horizontally (Flip H)"))
                            .clicked()
                        {
                            self.mirror_selected(true);
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(has_sel, egui::Button::new("Mirror Vertically (Flip V)"))
                            .clicked()
                        {
                            self.mirror_selected(false);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("Create Symmetry", |ui| {
                        let one_sel = self.selected_ids.len() == 1;
                        for (label, mode) in [
                            ("Mirror Left-Right Pair", vector_core::SymmetryMode::MirrorHorizontal),
                            ("Mirror Top-Bottom Pair", vector_core::SymmetryMode::MirrorVertical),
                            ("Radial 4-Way Symmetry", vector_core::SymmetryMode::Radial4),
                            ("Radial 6-Way Ornament", vector_core::SymmetryMode::Radial6),
                            ("Radial 8-Way Mandala", vector_core::SymmetryMode::Radial8),
                        ] {
                            if ui.add_enabled(one_sel, egui::Button::new(label)).clicked() {
                                self.create_symmetry_for_selected(mode);
                                ui.close_menu();
                            }
                        }
                    });
                    let can_dist = self.selected_ids.len() >= 3;
                    ui.menu_button("Distribute", |ui| {
                        if ui
                            .add_enabled(can_dist, egui::Button::new("Distribute Spacing H"))
                            .clicked()
                        {
                            self.run_distribute(DistributeMode::SpacingH, "Distribute Spacing H");
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(can_dist, egui::Button::new("Distribute Centers H"))
                            .clicked()
                        {
                            self.run_distribute(DistributeMode::CenterH, "Distribute Centers H");
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(can_dist, egui::Button::new("Distribute Spacing V"))
                            .clicked()
                        {
                            self.run_distribute(DistributeMode::SpacingV, "Distribute Spacing V");
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(can_dist, egui::Button::new("Distribute Centers V"))
                            .clicked()
                        {
                            self.run_distribute(DistributeMode::CenterV, "Distribute Centers V");
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("Effects (Blend & Warp)", |ui| {
                        let two_sel = self.selected_ids.len() == 2;
                        let one_sel = self.selected_ids.len() == 1;
                        if ui
                            .add_enabled(two_sel, egui::Button::new("Blend 2 Objects"))
                            .clicked()
                        {
                            let steps = self.transform_state.blend_steps;
                            self.blend_selected(steps);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(one_sel, egui::Button::new("Envelope: Arc Up"))
                            .clicked()
                        {
                            self.warp_selected(EnvelopePreset::ArcUp, "Envelope Arc Up");
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(one_sel, egui::Button::new("Envelope: Arc Down"))
                            .clicked()
                        {
                            self.warp_selected(EnvelopePreset::ArcDown, "Envelope Arc Down");
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(one_sel, egui::Button::new("Envelope: Wave"))
                            .clicked()
                        {
                            self.warp_selected(EnvelopePreset::Wave, "Envelope Wave");
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(one_sel, egui::Button::new("Envelope: Bulge"))
                            .clicked()
                        {
                            self.warp_selected(EnvelopePreset::Bulge, "Envelope Bulge");
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(one_sel, egui::Button::new("Perspective: Top"))
                            .clicked()
                        {
                            self.warp_selected(EnvelopePreset::PerspectiveTop, "Perspective Top");
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(one_sel, egui::Button::new("Perspective: Right"))
                            .clicked()
                        {
                            self.warp_selected(EnvelopePreset::PerspectiveRight, "Perspective Right");
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(one_sel, egui::Button::new("Perspective: Left"))
                            .clicked()
                        {
                            self.warp_selected(EnvelopePreset::PerspectiveLeft, "Perspective Left");
                            ui.close_menu();
                        }
                    });
                });
                ui.menu_button("Insert", |ui| {
                    if ui.button("QR Code (Vector)...").clicked() {
                        self.insert_code.kind = InsertCodeKind::QrCode;
                        if self.insert_code.text.trim().is_empty() {
                            self.insert_code.text = "https://dekorin.id".to_string();
                        }
                        self.insert_code.error = None;
                        self.insert_code.open = true;
                        ui.close_menu();
                    }
                    if ui.button("Barcode Code-39 (Vector)...").clicked() {
                        self.insert_code.kind = InsertCodeKind::Barcode39;
                        self.insert_code.text = "VD-2026".to_string();
                        self.insert_code.error = None;
                        self.insert_code.open = true;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Special Character / Glyph...").clicked() {
                        self.glyphs_dialog_open = true;
                        ui.close_menu();
                    }
                    if ui.button("Lorem Ipsum Paragraph").clicked() {
                        self.insert_lorem_ipsum();
                        ui.close_menu();
                    }
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("Keyboard Shortcuts (F1)").clicked() {
                        self.shortcuts_dialog_open = true;
                        ui.close_menu();
                    }
                });
            });

            ui.separator();

            // 2. Standard Toolbar
            ui.horizontal(|ui| {
                if ui.button("New").clicked() {
                    self.new_document();
                }
                if ui.button("Open").clicked() {
                    self.open_document();
                }
                if ui.button("Save").clicked() {
                    self.save_document(false);
                }
                if ui.button("Import").clicked() {
                    self.import_asset();
                }
                if ui.button("Export").clicked() {
                    self.export_dialog.open = true;
                }
                if ui.button("Print").clicked() {
                    self.print_dialog.open_dialog();
                }
                ui.separator();
                if ui
                    .add_enabled(self.history.can_undo(), egui::Button::new("Undo"))
                    .clicked()
                {
                    self.history.undo(&mut self.doc);
                }
                if ui
                    .add_enabled(self.history.can_redo(), egui::Button::new("Redo"))
                    .clicked()
                {
                    self.history.redo(&mut self.doc);
                }
                ui.separator();
                let zoom_pct = (self.canvas.viewport.px_per_mm / 3.7795) * 100.0;
                ui.label(format!("Zoom: {:.0}%", zoom_pct));
                if ui.small_button("To Page").clicked() {
                    self.canvas.zoom_to_page(&self.doc);
                }
                if ui.small_button("To All").clicked() {
                    self.canvas.zoom_to_all(&self.doc);
                }
            });

            ui.separator();

            // 3. Dynamic Property Bar (CorelDRAW-style)
            self.draw_property_bar(ui);
        });
    }

    fn draw_property_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // Smart Fill Tool Property Bar
            if self.active_tool == ToolKind::SmartFill {
                ui.label("Smart Fill:");
                let mut fc = [
                    self.canvas.smart_fill_color.r,
                    self.canvas.smart_fill_color.g,
                    self.canvas.smart_fill_color.b,
                ];
                ui.label("Fill:");
                if ui.color_edit_button_srgb(&mut fc).changed() {
                    self.canvas.smart_fill_color = Color::rgb(fc[0], fc[1], fc[2]);
                }
                let mut has_out = self.canvas.smart_fill_outline.is_some();
                if ui.checkbox(&mut has_out, "Outline").changed() {
                    self.canvas.smart_fill_outline = if has_out { Some(Color::BLACK) } else { None };
                }
                if let Some(oc) = self.canvas.smart_fill_outline {
                    let mut oca = [oc.r, oc.g, oc.b];
                    if ui.color_edit_button_srgb(&mut oca).changed() {
                        self.canvas.smart_fill_outline = Some(Color::rgb(oca[0], oca[1], oca[2]));
                    }
                }
                ui.separator();
                ui.label(egui::RichText::new("Click any enclosed area between shapes to create a filled object.").weak().small());
                return;
            }

            // Knife / Virtual Segment Delete / Eraser Property Bars
            if self.active_tool == ToolKind::Knife {
                ui.label(egui::RichText::new("Knife Tool:").strong());
                ui.label(
                    egui::RichText::new("Drag a straight line across any shape to slice it into 2 separate vector objects.")
                        .weak()
                        .small(),
                );
                return;
            }
            if self.active_tool == ToolKind::VirtualSegmentDelete {
                ui.label(egui::RichText::new("Virtual Segment Delete:").strong());
                ui.label(
                    egui::RichText::new("Click any intersecting curve segment to trim it cleanly between intersection points.")
                        .weak()
                        .small(),
                );
                return;
            }
            if self.active_tool == ToolKind::Eraser {
                ui.label(egui::RichText::new("Eraser Tool (X):").strong());
                ui.label("Radius:");
                ui.add(
                    egui::DragValue::new(&mut self.canvas.eraser_radius_mm)
                        .speed(0.5)
                        .range(1.0..=50.0)
                        .suffix(" mm"),
                );
                ui.separator();
                ui.label(
                    egui::RichText::new("Drag across objects to erase parts (select objects first to limit erasing to selection).")
                        .weak()
                        .small(),
                );
                return;
            }

            // Table & Dimension Tool Property Bars
            if self.active_tool == ToolKind::Table {
                ui.label(egui::RichText::new("Table Tool:").strong());
                ui.label("Cols:");
                ui.add(egui::DragValue::new(&mut self.canvas.table_cols).range(1..=20));
                ui.label("Rows:");
                ui.add(egui::DragValue::new(&mut self.canvas.table_rows).range(1..=30));
                ui.separator();
                ui.label(
                    egui::RichText::new("Drag a rectangle on the canvas to create an editable vector table.")
                        .weak()
                        .small(),
                );
                return;
            }
            if self.active_tool == ToolKind::Dimension {
                ui.label(egui::RichText::new("Parallel Dimension:").strong());
                ui.label("Units:");
                ui.selectable_value(&mut self.doc.unit, Unit::Millimeters, "mm");
                ui.selectable_value(&mut self.doc.unit, Unit::Centimeters, "cm");
                ui.selectable_value(&mut self.doc.unit, Unit::Pixels, "px");
                ui.separator();
                ui.label(
                    egui::RichText::new("Drag between two points to draw a dimension line with measurement.")
                        .weak()
                        .small(),
                );
                return;
            }
            if self.active_tool == ToolKind::Connector {
                ui.label(egui::RichText::new("Connector Tool (Flowchart):").strong());
                ui.label(
                    egui::RichText::new("Drag from one object to another for a right-angle arrow (hold Shift for straight connector).")
                        .weak()
                        .small(),
                );
                return;
            }
            if self.active_tool == ToolKind::Spiral {
                ui.label(egui::RichText::new("Spiral Tool (A):").strong());
                ui.add(
                    egui::DragValue::new(&mut self.canvas.spiral_revolutions)
                        .range(1..=20)
                        .prefix("Revs: "),
                );
                ui.selectable_value(
                    &mut self.canvas.spiral_kind,
                    vector_core::SpiralKind::Symmetrical,
                    "Symmetrical",
                );
                ui.selectable_value(
                    &mut self.canvas.spiral_kind,
                    vector_core::SpiralKind::Logarithmic,
                    "Logarithmic",
                );
                if self.canvas.spiral_kind == vector_core::SpiralKind::Logarithmic {
                    ui.add(
                        egui::DragValue::new(&mut self.canvas.spiral_expansion_pct)
                            .range(1.0..=100.0)
                            .prefix("Expand: ")
                            .suffix("%"),
                    );
                }
                return;
            }
            if self.active_tool == ToolKind::CommonShape {
                ui.label(egui::RichText::new("Common Shapes:").strong());
                egui::ComboBox::from_id_salt("common_shape_preset_combo")
                    .selected_text(self.canvas.common_shape_preset.label())
                    .width(155.0)
                    .show_ui(ui, |ui| {
                        for preset in vector_core::CommonShapePreset::ALL {
                            ui.selectable_value(
                                &mut self.canvas.common_shape_preset,
                                preset,
                                preset.label(),
                            );
                        }
                    });
                ui.separator();
                ui.label(
                    egui::RichText::new("Drag on canvas to draw the selected shape.")
                        .weak()
                        .small(),
                );
                return;
            }
            if self.active_tool == ToolKind::DropShadow {
                ui.label(egui::RichText::new("Interactive Drop Shadow:").strong());
                if self.selected_ids.len() == 1 {
                    let id = self.selected_ids[0];
                    if let Some(obj) = self.doc.find_object(id).cloned() {
                        let mut ds = obj.style.shadow.clone().unwrap_or(vector_core::DropShadow {
                            color: Color::rgba(0, 0, 0, 140),
                            offset_x_mm: 3.0,
                            offset_y_mm: 3.0,
                            blur_mm: 2.5,
                        });
                        let mut changed = false;
                        if ui
                            .add(egui::DragValue::new(&mut ds.offset_x_mm).speed(0.2).range(-100.0..=100.0).prefix("X: ").suffix(" mm"))
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .add(egui::DragValue::new(&mut ds.offset_y_mm).speed(0.2).range(-100.0..=100.0).prefix("Y: ").suffix(" mm"))
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .add(egui::DragValue::new(&mut ds.blur_mm).speed(0.2).range(0.0..=25.0).prefix("Blur: ").suffix(" mm"))
                            .changed()
                        {
                            changed = true;
                        }
                        let mut col = [ds.color.r, ds.color.g, ds.color.b];
                        if ui.color_edit_button_srgb(&mut col).changed() {
                            ds.color = Color::rgba(col[0], col[1], col[2], ds.color.a);
                            changed = true;
                        }
                        if changed {
                            let prev = self.doc.clone();
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.style.shadow = Some(ds);
                            }
                            self.history.push_snapshot("Edit Drop Shadow", prev);
                        }
                        if obj.style.shadow.is_some() && ui.button("Remove Shadow").clicked() {
                            let prev = self.doc.clone();
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.style.shadow = None;
                            }
                            self.history.push_snapshot("Remove Drop Shadow", prev);
                        }
                    }
                } else {
                    ui.label(
                        egui::RichText::new("Drag from any object on canvas to cast an interactive drop shadow.")
                            .weak()
                            .small(),
                    );
                }
                return;
            }
            if self.active_tool == ToolKind::Shape && self.selected_ids.len() == 1 {
                let id = self.selected_ids[0];
                let path_stats = self.doc.find_object(id).and_then(|o| {
                    if let ShapeKind::Path(ref vp) = o.shape {
                        Some((
                            vp.subpaths.iter().map(|s| s.nodes.len()).sum::<usize>(),
                            vp.subpaths.len(),
                        ))
                    } else {
                        None
                    }
                });
                let Some((node_count, subpath_count)) = path_stats else {
                    ui.label(
                        "Shape Tool (F10): drag a shape handle, or use Convert to Curves (Ctrl+Q) to edit nodes.",
                    );
                    return;
                };
                ui.label(
                    egui::RichText::new(format!(
                        "Curve: {} nodes / {} subpaths",
                        node_count, subpath_count
                    ))
                    .strong(),
                );
                ui.add(
                    egui::DragValue::new(&mut self.reduce_nodes_tol_mm)
                        .speed(0.1)
                        .range(0.05..=10.0)
                        .prefix("Tol: ")
                        .suffix(" mm"),
                );
                if ui
                    .button("Reduce Nodes")
                    .on_hover_text("Simplify curve nodes for smoother cutting plotter paths")
                    .clicked()
                {
                    let prev = self.doc.clone();
                    if let Some(obj) = self.doc.find_object_mut(id) {
                        if let Some((b, a)) =
                            vector_core::reduce_path_nodes(obj, self.reduce_nodes_tol_mm)
                        {
                            self.history.push_snapshot("Reduce Nodes", prev);
                            self.status_message = format!("Reduced nodes: {} -> {}", b, a);
                        }
                    }
                }
                if ui.button("Close/Open").clicked() {
                    let prev = self.doc.clone();
                    if let Some(obj) = self.doc.find_object_mut(id) {
                        if vector_core::toggle_path_closed(obj) {
                            self.history.push_snapshot("Toggle Curve Closed", prev);
                            self.status_message = "Toggled curve open/closed".to_string();
                        }
                    }
                }
                if ui.button("Reverse").clicked() {
                    let prev = self.doc.clone();
                    if let Some(obj) = self.doc.find_object_mut(id) {
                        if vector_core::reverse_path_direction(obj) {
                            self.history.push_snapshot("Reverse Curve Direction", prev);
                            self.status_message = "Reversed curve direction".to_string();
                        }
                    }
                }
                ui.separator();
                if ui
                    .button("Select All Nodes")
                    .on_hover_text("Select every node on this curve for align / move operations")
                    .clicked()
                {
                    self.select_all_nodes();
                }
                if self.canvas.selected_nodes.is_empty() {
                    ui.label(
                        egui::RichText::new(
                            "Click a node to select. Shift+click adds/removes nodes. Double-click a segment to insert a node.",
                        )
                        .weak()
                        .small(),
                    );
                    return;
                }

                let sel = self.canvas.selected_nodes.clone();
                ui.label(egui::RichText::new(format!("{} node(s):", sel.len())).strong());

                // Node kind shared by the selection (None = mixed kinds).
                let common_kind = {
                    let mut kinds: Vec<NodeKind> = Vec::new();
                    if let Some(obj) = self.doc.find_object(id) {
                        if let ShapeKind::Path(ref vp) = obj.shape {
                            for &(si, ni) in &sel {
                                if let Some(n) = vp.subpaths.get(si).and_then(|s| s.nodes.get(ni)) {
                                    kinds.push(n.kind);
                                }
                            }
                        }
                    }
                    let first = kinds.first().copied();
                    if kinds.iter().all(|k| Some(*k) == first) {
                        first
                    } else {
                        None
                    }
                };
                ui.label("Node:");
                if ui
                    .selectable_label(common_kind == Some(NodeKind::Cusp), "Cusp")
                    .on_hover_text("Independent handles (sharp corner)")
                    .clicked()
                {
                    self.set_selected_node_kind(NodeKind::Cusp);
                }
                if ui
                    .selectable_label(common_kind == Some(NodeKind::Smooth), "Smooth")
                    .on_hover_text("Collinear handles with independent lengths")
                    .clicked()
                {
                    self.set_selected_node_kind(NodeKind::Smooth);
                }
                if ui
                    .selectable_label(common_kind == Some(NodeKind::Symmetrical), "Symmetrical")
                    .on_hover_text("Collinear handles with equal lengths")
                    .clicked()
                {
                    self.set_selected_node_kind(NodeKind::Symmetrical);
                }
                ui.separator();

                // Exact node position (world/page mm) for a single node.
                if sel.len() == 1 {
                    let (si, ni) = sel[0];
                    let node_world = self.doc.find_object(id).and_then(|o| {
                        if let ShapeKind::Path(ref vp) = o.shape {
                            vp.subpaths
                                .get(si)
                                .and_then(|s| s.nodes.get(ni))
                                .map(|n| {
                                    let w = o.affine() * n.point();
                                    (w.x, w.y)
                                })
                        } else {
                            None
                        }
                    });
                    if let Some((wx, wy)) = node_world {
                        let mut nx = wx;
                        let mut ny = wy;
                        ui.label("X:");
                        let rx = ui.add(egui::DragValue::new(&mut nx).speed(0.1).suffix(" mm"));
                        ui.label("Y:");
                        let ry = ui.add(egui::DragValue::new(&mut ny).speed(0.1).suffix(" mm"));
                        if rx.changed() || ry.changed() {
                            self.set_selected_node_world_position(id, nx, ny);
                        }
                    }
                    ui.separator();
                }

                if ui
                    .button("To Curve")
                    .on_hover_text("Convert the segments touching the selected nodes to curves")
                    .clicked()
                {
                    self.curve_selected_nodes();
                }
                if ui
                    .button("To Line")
                    .on_hover_text("Straighten the segments touching the selected nodes")
                    .clicked()
                {
                    self.straighten_selected_nodes();
                }
                if sel.len() == 1 {
                    if ui
                        .button("Break")
                        .on_hover_text("Break the curve at this node (closed -> open, or split in two)")
                        .clicked()
                    {
                        self.break_selected_node();
                        return;
                    }
                    let can_close = self
                        .doc
                        .find_object(id)
                        .map(|o| {
                            if let ShapeKind::Path(vp) = &o.shape {
                                vp.subpaths
                                    .get(sel[0].0)
                                    .map(|s| !s.closed && s.nodes.len() >= 2)
                                    .unwrap_or(false)
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                    if can_close
                        && ui
                            .button("Close Curve")
                            .on_hover_text("Join the two open endpoints of this subpath")
                            .clicked()
                    {
                        self.close_selected_subpath();
                        return;
                    }
                }
                if sel.len() == 2
                    && ui
                        .button("Join Nodes")
                        .on_hover_text("Join two selected endpoints of different open subpaths")
                        .clicked()
                {
                    self.join_selected_node_pair();
                    return;
                }
                if sel.len() >= 2 {
                    ui.menu_button("Align / Distribute", |ui| {
                        for (label, mode) in [
                            ("Align Left", vector_core::NodeAlign::Left),
                            ("Align Center H", vector_core::NodeAlign::CenterHorizontal),
                            ("Align Right", vector_core::NodeAlign::Right),
                            ("Align Top", vector_core::NodeAlign::Top),
                            ("Align Center V", vector_core::NodeAlign::CenterVertical),
                            ("Align Bottom", vector_core::NodeAlign::Bottom),
                        ] {
                            if ui.button(label).clicked() {
                                self.align_selected_nodes(mode);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        if ui.button("Distribute Horizontally").clicked() {
                            self.distribute_selected_nodes(true);
                            ui.close_menu();
                        }
                        if ui.button("Distribute Vertically").clicked() {
                            self.distribute_selected_nodes(false);
                            ui.close_menu();
                        }
                    });
                }
                if ui.button("Delete Node").clicked() {
                    self.delete_selected_nodes(id);
                    return;
                }
                return;
            }

            if self.active_tool == ToolKind::Envelope {
                ui.label(egui::RichText::new("Envelope Tool:").strong());
                if self.selected_ids.len() != 1 {
                    ui.label(
                        egui::RichText::new(
                            "Click an object on the canvas to create an editable 4 × 4 envelope, then drag its nodes.",
                        )
                        .weak()
                        .small(),
                    );
                    return;
                }
                let id = self.selected_ids[0];
                let env_dims = self
                    .doc
                    .find_object(id)
                    .and_then(|o| o.envelope.as_ref().map(|e| (e.rows, e.cols)));
                let Some((rows, cols)) = env_dims else {
                    if ui.button("Create Envelope").clicked() {
                        self.create_envelope_for_selected();
                    }
                    ui.label(
                        egui::RichText::new(
                            "or click the object on the canvas. The grid is live: every drag re-warps the original geometry.",
                        )
                        .weak()
                        .small(),
                    );
                    return;
                };
                ui.label(format!("Grid {} × {}", cols, rows));
                if ui
                    .button("Reset Envelope")
                    .on_hover_text("Reset the grid to a regular rectangle (restores the un-warped geometry)")
                    .clicked()
                {
                    self.reset_envelope_for_selected();
                }
                if ui
                    .button("Remove Envelope")
                    .on_hover_text("Keep the current warped shape but remove the editable grid")
                    .clicked()
                {
                    self.remove_envelope_from_selected();
                    return;
                }
                ui.separator();
                ui.label("Preset:");
                egui::ComboBox::from_id_salt("env_tool_preset_combo")
                    .selected_text(envelope_preset_label(self.transform_state.warp_preset))
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        for &(label, preset) in ENVELOPE_PRESET_OPTIONS {
                            ui.selectable_value(
                                &mut self.transform_state.warp_preset,
                                preset,
                                label,
                            );
                        }
                    });
                ui.add(
                    egui::Slider::new(&mut self.transform_state.warp_strength_pct, 10.0..=100.0)
                        .suffix("%")
                        .text("Strength"),
                );
                if ui.button("Apply Preset").clicked() {
                    let strength = self.transform_state.warp_strength_pct / 100.0;
                    self.apply_envelope_preset_for_selected(
                        self.transform_state.warp_preset,
                        strength,
                    );
                }
                ui.label(
                    egui::RichText::new(
                        "Drag the gold 4 × 4 handles on canvas — the preset just fills the grid, so it stays editable.",
                    )
                    .weak()
                    .small(),
                );
                return;
            }

            if self.active_tool == ToolKind::TwoPointLine {
                ui.label(egui::RichText::new("2-Point Line Tool:").strong());
                ui.label(
                    egui::RichText::new("Drag between 2 points to draw a straight line (hold Shift to snap 15 deg).")
                        .weak()
                        .small(),
                );
                return;
            }
            if self.active_tool == ToolKind::BSpline {
                ui.label(egui::RichText::new("B-Spline Tool:").strong());
                ui.label(
                    egui::RichText::new(format!(
                        "Click points to shape smooth curve ({} pts) — Double-click or Enter to finish, Esc to cancel.",
                        self.canvas.bspline_points.len()
                    ))
                    .weak()
                    .small(),
                );
                if self.canvas.bspline_points.len() >= 2 && ui.button("Finish Curve").clicked() {
                    self.canvas.commit_bspline(
                        &mut self.doc,
                        &mut self.history,
                        &mut self.selected_ids,
                        &mut self.active_tool,
                    );
                }
                return;
            }
            if self.active_tool == ToolKind::AttributesEyedropper {
                ui.label(egui::RichText::new("Attributes Eyedropper:").strong());
                if self.canvas.sampled_attr_style.is_some() {
                    ui.label(
                        egui::RichText::new("Style sampled! Click any object to apply (Shift+Click to re-sample).")
                            .color(Color32::from_rgb(129, 199, 132)),
                    );
                    if ui.small_button("Reset Sample").clicked() {
                        self.canvas.sampled_attr_style = None;
                    }
                } else {
                    ui.label(
                        egui::RichText::new("Click any object on canvas to copy its Fill + Outline + Shadow + Font.")
                            .weak()
                            .small(),
                    );
                }
                return;
            }
            if matches!(self.active_tool, ToolKind::Smooth | ToolKind::Roughen) {
                let title = if self.active_tool == ToolKind::Roughen {
                    "Roughen Brush:"
                } else {
                    "Smooth Brush:"
                };
                ui.label(egui::RichText::new(title).strong());
                ui.add(
                    egui::DragValue::new(&mut self.canvas.sculpt_radius_mm)
                        .speed(0.5)
                        .range(2.0..=60.0)
                        .prefix("Radius: ")
                        .suffix(" mm"),
                );
                let mut str_pct = (self.canvas.sculpt_strength * 100.0).round();
                if ui
                    .add(
                        egui::DragValue::new(&mut str_pct)
                            .speed(1.0)
                            .range(5.0..=100.0)
                            .prefix("Strength: ")
                            .suffix("%"),
                    )
                    .changed()
                {
                    self.canvas.sculpt_strength = (str_pct / 100.0).clamp(0.05, 1.0);
                }
                ui.separator();
                ui.label(
                    egui::RichText::new("Brush along an object's edge to sculpt it.")
                        .weak()
                        .small(),
                );
                return;
            }

            // Calligraphic Pen Property Bar
            if self.active_tool == ToolKind::CalligraphicPen {
                ui.label(egui::RichText::new("Calligraphic Pen:").strong());
                ui.label("Nib Width:");
                ui.add(
                    egui::DragValue::new(&mut self.canvas.calligraphy_nib_mm)
                        .speed(0.2)
                        .range(1.0..=30.0)
                        .suffix(" mm"),
                );
                ui.label("Angle:");
                ui.add(
                    egui::DragValue::new(&mut self.canvas.calligraphy_angle_deg)
                        .speed(1.0)
                        .range(0.0..=180.0)
                        .suffix("°"),
                );
                let mut cc = [
                    self.canvas.calligraphy_color.r,
                    self.canvas.calligraphy_color.g,
                    self.canvas.calligraphy_color.b,
                ];
                ui.label("Ink:");
                if ui.color_edit_button_srgb(&mut cc).changed() {
                    self.canvas.calligraphy_color = Color::rgb(cc[0], cc[1], cc[2]);
                }
                return;
            }

            // Crop Tool Property Bar
            if self.active_tool == ToolKind::Crop {
                ui.label("Crop Tool:");
                if let Some(cr) = self.canvas.crop_rect_mm {
                    ui.label(format!("Area: {:.1} × {:.1} mm", cr.width(), cr.height()));
                    if ui.button("Apply Crop (Enter)").clicked() {
                        let prev = self.doc.clone();
                        if crop_active_page(&mut self.doc, &self.font_engine, cr) {
                            self.history.push_snapshot("Crop Objects", prev);
                            self.selected_ids.clear();
                            self.status_message = "Cropped objects".to_string();
                        }
                        self.canvas.crop_rect_mm = None;
                    }
                    if ui.button("Cancel (Esc)").clicked() {
                        self.canvas.crop_rect_mm = None;
                    }
                } else {
                    ui.label(egui::RichText::new("Drag a rectangle on the canvas to define the crop area.").weak().small());
                }
                return;
            }

            // Color Eyedropper Property Bar (always visible when Eyedropper is active)
            if self.active_tool == ToolKind::Eyedropper {
                ui.label("Eyedropper:");
                ui.selectable_value(&mut self.canvas.eyedropper_mode, EyedropperMode::Sample, "Sample");
                ui.selectable_value(&mut self.canvas.eyedropper_mode, EyedropperMode::Apply, "Apply");
                ui.separator();
                ui.label("Size:");
                ui.selectable_value(&mut self.canvas.eyedropper_sample_size, SampleSize::One, "1×1");
                ui.selectable_value(&mut self.canvas.eyedropper_sample_size, SampleSize::Three, "3×3");
                ui.selectable_value(&mut self.canvas.eyedropper_sample_size, SampleSize::Five, "5×5");
                ui.separator();
                if let Some(c) = self.canvas.sampled_color {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    ui.painter().rect_filled(r, 2.0, Color32::from_rgb(c.r, c.g, c.b));
                    ui.painter().rect_stroke(r, 2.0, Stroke::new(1.0_f32, Color32::WHITE));
                    let (cc, cm, cy, ck) = c.to_cmyk();
                    ui.label(format!(
                        "{} | CMYK({:.0},{:.0},{:.0},{:.0})",
                        c.to_hex(),
                        cc * 100.0,
                        cm * 100.0,
                        cy * 100.0,
                        ck * 100.0
                    ));
                } else {
                    ui.label(egui::RichText::new("Click canvas to sample color").weak());
                }
                if !self.canvas.sampled_history.is_empty() {
                    ui.separator();
                    ui.label("Recent:");
                    let hist = self.canvas.sampled_history.clone();
                    for hc in hist {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::click());
                        ui.painter().rect_filled(r, 2.0, Color32::from_rgb(hc.r, hc.g, hc.b));
                        ui.painter().rect_stroke(r, 2.0, Stroke::new(0.8_f32, Color32::from_rgb(120, 120, 130)));
                        if resp.on_hover_text(hc.to_hex()).clicked() {
                            self.canvas.sampled_color = Some(hc);
                            self.canvas.eyedropper_mode = EyedropperMode::Apply;
                        }
                    }
                }
                return;
            }

            // Contour Tool Property Bar
            if self.active_tool == ToolKind::Contour && self.selected_ids.len() == 1 {
                let id = self.selected_ids[0];
                if let Some(obj) = self.doc.find_object(id).cloned() {
                    if let Some(mut ce) = obj.contour {
                        let mut changed = false;
                        ui.label("Contour:");
                        if ui.selectable_label(ce.direction == ContourDirection::Outside, "Outside").clicked() {
                            ce.direction = ContourDirection::Outside;
                            changed = true;
                        }
                        if ui.selectable_label(ce.direction == ContourDirection::Inside, "Inside").clicked() {
                            ce.direction = ContourDirection::Inside;
                            changed = true;
                        }
                        ui.separator();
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
                        ui.separator();
                        ui.label("Steps:");
                        if ui.add(egui::DragValue::new(&mut ce.steps).range(1..=20)).changed() {
                            changed = true;
                        }
                        ui.label("Offset:");
                        if ui
                            .add(egui::DragValue::new(&mut ce.offset_mm).speed(0.2).range(0.3..=40.0).suffix(" mm"))
                            .changed()
                        {
                            changed = true;
                        }
                        let mut fc = [ce.fill_color.r, ce.fill_color.g, ce.fill_color.b];
                        ui.label("Fill:");
                        if ui.color_edit_button_srgb(&mut fc).changed() {
                            ce.fill_color = Color::rgb(fc[0], fc[1], fc[2]);
                            changed = true;
                        }
                        if changed {
                            let prev = self.doc.clone();
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.contour = Some(ce);
                            }
                            self.history.push_snapshot("Edit Contour", prev);
                        }
                        ui.separator();
                        if ui.button("Break Apart (Ctrl+K)").clicked() {
                            self.break_selected_contour_apart();
                        }
                        if ui.button("Clear").clicked() {
                            let prev = self.doc.clone();
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.contour = None;
                            }
                            self.history.push_snapshot("Clear Contour", prev);
                        }
                        return;
                    } else if ui.button("+ Add Outside Contour").clicked() {
                        let prev = self.doc.clone();
                        if let Some(t) = self.doc.find_object_mut(id) {
                            t.contour = Some(ContourEffect::default());
                        }
                        self.history.push_snapshot("Add Contour", prev);
                        return;
                    }
                }
                ui.label("Contour Tool: Drag outward/inward from an object to create a live Contour.");
                return;
            }

            // Transparency Tool Property Bar
            if self.active_tool == ToolKind::Transparency {
                if self.selected_ids.len() == 1 {
                    let id = self.selected_ids[0];
                    if let Some(obj) = self.doc.find_object(id).cloned() {
                        if let Some(mut ft) = obj.style.transparency {
                            let mut changed = false;
                            ui.label("Transparency:");
                            if ui.selectable_label(ft.kind == FountainKind::Linear, "Linear").clicked() {
                                ft.kind = FountainKind::Linear;
                                changed = true;
                            }
                            if ui.selectable_label(ft.kind == FountainKind::Radial, "Radial").clicked() {
                                ft.kind = FountainKind::Radial;
                                changed = true;
                            }
                            let mut s_pct = (ft.start_opacity * 100.0).round();
                            let mut e_pct = (ft.end_opacity * 100.0).round();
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
                            if ui.button("Reverse").clicked() {
                                std::mem::swap(&mut ft.start_opacity, &mut ft.end_opacity);
                                changed = true;
                            }
                            if changed {
                                let prev = self.doc.clone();
                                if let Some(t) = self.doc.find_object_mut(id) {
                                    t.style.transparency = Some(ft);
                                }
                                self.history.push_snapshot("Edit Transparency", prev);
                            }
                            if ui.button("Clear").clicked() {
                                let prev = self.doc.clone();
                                if let Some(t) = self.doc.find_object_mut(id) {
                                    t.style.transparency = None;
                                }
                                self.history.push_snapshot("Clear Transparency", prev);
                            }
                            return;
                        } else if ui.button("+ Add Fountain Fade").clicked() {
                            let prev = self.doc.clone();
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.style.transparency = Some(FountainTransparency::default());
                            }
                            self.history.push_snapshot("Add Fountain Transparency", prev);
                            return;
                        }
                    }
                }
                ui.label("Transparency Tool: Drag across any object or photo to create a smooth fade.");
                return;
            }

            // Interactive Fill (G) Property Bar
            if self.active_tool == ToolKind::InteractiveFill && self.selected_ids.len() == 1 {
                let id = self.selected_ids[0];
                if let Some(obj) = self.doc.find_object(id).cloned() {
                    if let Some(FillStyle::Mesh(mut mesh)) = obj.style.fill.clone() {
                        let corner = self.canvas.selected_mesh_corner.unwrap_or(0).min(3);
                        let (label, mut col) = match corner {
                            0 => ("Top-Left", [mesh.top_left.r, mesh.top_left.g, mesh.top_left.b]),
                            1 => ("Top-Right", [mesh.top_right.r, mesh.top_right.g, mesh.top_right.b]),
                            2 => ("Bottom-Left", [mesh.bottom_left.r, mesh.bottom_left.g, mesh.bottom_left.b]),
                            _ => ("Bottom-Right", [mesh.bottom_right.r, mesh.bottom_right.g, mesh.bottom_right.b]),
                        };
                        ui.label(egui::RichText::new(format!("Mesh Corner ({}):", label)).strong());
                        if ui.color_edit_button_srgb(&mut col).changed() {
                            let c = Color::rgb(col[0], col[1], col[2]);
                            match corner {
                                0 => mesh.top_left = c,
                                1 => mesh.top_right = c,
                                2 => mesh.bottom_left = c,
                                _ => mesh.bottom_right = c,
                            }
                            let prev = self.doc.clone();
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.style.fill = Some(FillStyle::Mesh(mesh));
                            }
                            self.history.push_snapshot("Edit Mesh Corner Color", prev);
                        }
                        ui.label(egui::RichText::new("(Click any of the 4 corner circles on canvas)").small().weak());
                        return;
                    }
                    if let Some(FillStyle::Fountain(mut ff)) = obj.style.fill {
                        ff.ensure_stops();
                        ui.label("Fountain Fill:");
                        if ui.selectable_label(ff.kind == FountainKind::Linear, "Linear").clicked()
                            && ff.kind != FountainKind::Linear
                        {
                            let prev = self.doc.clone();
                            ff.kind = FountainKind::Linear;
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.style.fill = Some(FillStyle::Fountain(ff.clone()));
                            }
                            self.history.push_snapshot("Linear Fountain Fill", prev);
                        }
                        if ui.selectable_label(ff.kind == FountainKind::Radial, "Radial").clicked()
                            && ff.kind != FountainKind::Radial
                        {
                            let prev = self.doc.clone();
                            ff.kind = FountainKind::Radial;
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.style.fill = Some(FillStyle::Fountain(ff.clone()));
                            }
                            self.history.push_snapshot("Radial Fountain Fill", prev);
                        }
                        if ui.button("Reverse").clicked() {
                            let prev = self.doc.clone();
                            ff.reverse();
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.style.fill = Some(FillStyle::Fountain(ff.clone()));
                            }
                            self.history.push_snapshot("Reverse Gradient", prev);
                        }
                        ui.separator();
                        let stop_idx = self
                            .canvas
                            .selected_gradient_stop
                            .unwrap_or(0)
                            .min(ff.stops.len().saturating_sub(1));
                        let mut c_arr = [
                            ff.stops[stop_idx].color.r,
                            ff.stops[stop_idx].color.g,
                            ff.stops[stop_idx].color.b,
                        ];
                        let mut pos_pct = (ff.stops[stop_idx].offset * 100.0).round();
                        ui.label(format!("Stop #{}:", stop_idx + 1));
                        if ui.color_edit_button_srgb(&mut c_arr).changed() {
                            let prev = self.doc.clone();
                            ff.stops[stop_idx].color = Color::rgb(c_arr[0], c_arr[1], c_arr[2]);
                            ff.ensure_stops();
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.style.fill = Some(FillStyle::Fountain(ff.clone()));
                            }
                            self.history.push_snapshot("Edit Stop Color", prev);
                        }
                        let is_middle = stop_idx > 0 && stop_idx + 1 < ff.stops.len();
                        if is_middle {
                            if ui
                                .add(
                                    egui::DragValue::new(&mut pos_pct)
                                        .speed(1.0)
                                        .range(2.0..=98.0)
                                        .suffix("%"),
                                )
                                .changed()
                            {
                                let prev = self.doc.clone();
                                ff.stops[stop_idx].offset = (pos_pct / 100.0).clamp(0.02, 0.98);
                                ff.ensure_stops();
                                if let Some(t) = self.doc.find_object_mut(id) {
                                    t.style.fill = Some(FillStyle::Fountain(ff.clone()));
                                }
                                self.history.push_snapshot("Move Gradient Stop", prev);
                            }
                            if ui.button("Delete Stop").clicked() {
                                self.delete_gradient_stop(id, stop_idx);
                            }
                        } else {
                            ui.label(format!("{:.0}%", pos_pct));
                        }
                        ui.separator();
                        ui.label(
                            egui::RichText::new("Double-click line to add stop | Click palette to recolor")
                                .weak()
                                .small(),
                        );
                        return;
                    }
                }
                ui.label("Interactive Fill (G): Drag across an object to create a Fountain Fill.");
                return;
            }

            // Multi-selection Property Bar: Shaping + Group + Align
            if self.selected_ids.len() >= 2 {
                ui.label(format!("{} objects selected  |", self.selected_ids.len()));
                if ui.button("Weld").clicked() {
                    self.run_shaping(ShapingOp::Weld);
                }
                if ui.button("Trim").clicked() {
                    self.run_shaping(ShapingOp::Trim);
                }
                if ui.button("Intersect").clicked() {
                    self.run_shaping(ShapingOp::Intersect);
                }
                if ui.button("Simplify").clicked() {
                    self.run_shaping(ShapingOp::Simplify);
                }
                ui.separator();
                if ui.button("Group (Ctrl+G)").clicked() {
                    self.group_selected();
                }
                if ui.button("Flip H").on_hover_text("Mirror Horizontally").clicked() {
                    self.mirror_selected(true);
                }
                if ui.button("Flip V").on_hover_text("Mirror Vertically").clicked() {
                    self.mirror_selected(false);
                }
                if ui.button("PowerClip Inside").clicked() {
                    self.powerclip_selected();
                }
                if self.selected_ids.len() == 2 {
                    ui.separator();
                    ui.label("Steps:");
                    ui.add(
                        egui::DragValue::new(&mut self.transform_state.blend_steps).range(1..=50),
                    );
                    if ui
                        .button("Blend")
                        .on_hover_text("Create morphed Blend steps between 2 selected objects")
                        .clicked()
                    {
                        let steps = self.transform_state.blend_steps;
                        self.blend_selected(steps);
                    }
                }
                if self.can_fit_text_to_path() && ui.button("Fit Text to Path").clicked() {
                    self.fit_selected_text_to_path();
                }
                if ui.button("Center Page (P)").clicked() {
                    self.run_align(AlignMode::CenterToPage, "Center to Page");
                }
                return;
            }

            // Single-object Property Bar
            if self.selected_ids.len() == 1 {
                let id = self.selected_ids[0];
                if let Some(obj) = self.doc.find_object(id).cloned() {
                    let bounds = self.font_engine.object_world_bounds(&obj);
                    // CorelDRAW 9-Point Object Origin Anchor (3x3 mini-grid)
                    let (orig_rect, orig_resp) =
                        ui.allocate_exact_size(Vec2::splat(21.0), Sense::click());
                    let p = ui.painter();
                    for row in 0..3u8 {
                        for col in 0..3u8 {
                            let cell = egui::Rect::from_min_size(
                                orig_rect.min + Vec2::new(col as f32 * 7.0 + 1.0, row as f32 * 7.0 + 1.0),
                                Vec2::splat(5.0),
                            );
                            let active = self.object_origin == (col, row);
                            p.rect_filled(
                                cell,
                                0.5,
                                if active {
                                    Color32::from_rgb(76, 175, 80)
                                } else {
                                    Color32::from_rgb(95, 100, 112)
                                },
                            );
                        }
                    }
                    if orig_resp.clicked() {
                        if let Some(pos) = orig_resp.interact_pointer_pos() {
                            let c = ((pos.x - orig_rect.min.x) / 7.0).floor().clamp(0.0, 2.0) as u8;
                            let r = ((pos.y - orig_rect.min.y) / 7.0).floor().clamp(0.0, 2.0) as u8;
                            self.object_origin = (c, r);
                        }
                    }
                    let _ = orig_resp.on_hover_text("Object Origin (9-Point Anchor for X / Y)");

                    let anchor_x = match self.object_origin.0 {
                        0 => bounds.x0,
                        2 => bounds.x1,
                        _ => (bounds.x0 + bounds.x1) * 0.5,
                    };
                    let anchor_y = match self.object_origin.1 {
                        0 => bounds.y0,
                        2 => bounds.y1,
                        _ => (bounds.y0 + bounds.y1) * 0.5,
                    };
                    let mut cx = anchor_x;
                    let mut cy = anchor_y;
                    let orig_w = bounds.width().max(0.5);
                    let orig_h = bounds.height().max(0.5);
                    let mut w = orig_w;
                    let mut h = orig_h;
                    let mut angle = obj.rotation_degrees();

                    ui.label("X:");
                    if ui
                        .add(egui::DragValue::new(&mut cx).speed(0.5).suffix(" mm"))
                        .changed()
                    {
                        let dx = cx - anchor_x;
                        let prev = self.doc.clone();
                        if let Some(t) = self.doc.find_object_mut(id) {
                            t.translate(dx, 0.0);
                        }
                        self.history.push_snapshot("Move X", prev);
                    }
                    ui.label("Y:");
                    if ui
                        .add(egui::DragValue::new(&mut cy).speed(0.5).suffix(" mm"))
                        .changed()
                    {
                        let dy = cy - anchor_y;
                        let prev = self.doc.clone();
                        if let Some(t) = self.doc.find_object_mut(id) {
                            t.translate(0.0, dy);
                        }
                        self.history.push_snapshot("Move Y", prev);
                    }
                    ui.separator();
                    ui.label("W:");
                    if ui
                        .add(egui::DragValue::new(&mut w).speed(0.5).range(1.0..=5000.0).suffix(" mm"))
                        .changed()
                    {
                        let target_h = if self.canvas.lock_aspect_ratio {
                            (orig_h * (w / orig_w)).max(0.5)
                        } else {
                            orig_h
                        };
                        let prev = self.doc.clone();
                        if let Some(t) = self.doc.find_object_mut(id) {
                            self.font_engine.resize_object_to(t, w, target_h);
                        }
                        self.history.push_snapshot("Resize Width", prev);
                    }
                    ui.label("H:");
                    if ui
                        .add(egui::DragValue::new(&mut h).speed(0.5).range(1.0..=5000.0).suffix(" mm"))
                        .changed()
                    {
                        let target_w = if self.canvas.lock_aspect_ratio {
                            (orig_w * (h / orig_h)).max(0.5)
                        } else {
                            orig_w
                        };
                        let prev = self.doc.clone();
                        if let Some(t) = self.doc.find_object_mut(id) {
                            self.font_engine.resize_object_to(t, target_w, h);
                        }
                        self.history.push_snapshot("Resize Height", prev);
                    }
                    let lock_icon = if self.canvas.lock_aspect_ratio { "Lock" } else { "Free" };
                    if ui
                        .selectable_label(self.canvas.lock_aspect_ratio, lock_icon)
                        .on_hover_text("Lock Ratio (Proportional Scaling)")
                        .clicked()
                    {
                        self.canvas.lock_aspect_ratio = !self.canvas.lock_aspect_ratio;
                    }
                    ui.separator();
                    ui.label("Angle:");
                    if ui
                        .add(egui::DragValue::new(&mut angle).speed(1.0).suffix("°"))
                        .changed()
                    {
                        let delta = (angle - obj.rotation_degrees()).to_radians();
                        let prev = self.doc.clone();
                        if let Some(t) = self.doc.find_object_mut(id) {
                            t.rotate_around_pivot(delta);
                        }
                        self.history.push_snapshot("Rotate", prev);
                    }
                    if ui.button("Flip H").on_hover_text("Mirror Horizontally").clicked() {
                        self.mirror_selected(true);
                    }
                    if ui.button("Flip V").on_hover_text("Mirror Vertically").clicked() {
                        self.mirror_selected(false);
                    }
                    ui.separator();
                    if matches!(
                        obj.shape,
                        ShapeKind::Rectangle { .. }
                            | ShapeKind::Ellipse { .. }
                            | ShapeKind::Polygon { .. }
                            | ShapeKind::Text(_)
                    ) && ui.button("Convert to Curves (Ctrl+Q)").clicked()
                    {
                        self.convert_selected_to_curves();
                    }
                    if let ShapeKind::Rectangle {
                        mut corner_radius,
                        mut corner_style,
                        ..
                    } = obj.shape
                    {
                        let mut changed = false;
                        ui.separator();
                        ui.label("R:");
                        if ui
                            .add(egui::DragValue::new(&mut corner_radius).speed(0.2).range(0.0..=200.0).suffix(" mm"))
                            .changed()
                        {
                            changed = true;
                        }
                        if ui.selectable_label(corner_style == CornerStyle::Round, "Round").clicked() {
                            corner_style = CornerStyle::Round;
                            changed = true;
                        }
                        if ui.selectable_label(corner_style == CornerStyle::Scalloped, "Scallop").clicked() {
                            corner_style = CornerStyle::Scalloped;
                            changed = true;
                        }
                        if ui.selectable_label(corner_style == CornerStyle::Chamfered, "Chamfer").clicked() {
                            corner_style = CornerStyle::Chamfered;
                            changed = true;
                        }
                        if changed {
                            let prev = self.doc.clone();
                            if let Some(t) = self.doc.find_object_mut(id) {
                                if let ShapeKind::Rectangle {
                                    corner_radius: ref mut r,
                                    corner_style: ref mut cs,
                                    ..
                                } = t.shape
                                {
                                    *r = corner_radius;
                                    *cs = corner_style;
                                }
                            }
                            self.history.push_snapshot("Edit Rectangle Corners", prev);
                        }
                    } else if let ShapeKind::Ellipse {
                        mut start_angle_deg,
                        mut end_angle_deg,
                        mut mode,
                        ..
                    } = obj.shape
                    {
                        let mut changed = false;
                        ui.separator();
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
                        if changed {
                            let prev = self.doc.clone();
                            if let Some(t) = self.doc.find_object_mut(id) {
                                if let ShapeKind::Ellipse {
                                    start_angle_deg: ref mut sa,
                                    end_angle_deg: ref mut ea,
                                    mode: ref mut m,
                                    ..
                                } = t.shape
                                {
                                    *sa = start_angle_deg;
                                    *ea = end_angle_deg;
                                    *m = mode;
                                }
                            }
                            self.history.push_snapshot("Edit Ellipse Mode", prev);
                        }
                    }
                    if let vector_core::ShapeKind::Text(mut td) = obj.shape.clone() {
                        let mut changed = false;
                        ui.separator();
                        let mut hovered_font: Option<String> = None;
                        let mut clicked_font: Option<String> = None;
                        let combo_resp = egui::ComboBox::from_id_salt("prop_bar_font_combo")
                            .width(150.0)
                            .selected_text(&td.font_family)
                            .show_ui(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.font_search)
                                            .hint_text("Search font...")
                                            .desired_width(130.0),
                                    );
                                    if !self.font_search.is_empty() && ui.small_button("X").clicked() {
                                        self.font_search.clear();
                                    }
                                });
                                ui.separator();
                                let q = self.font_search.trim().to_lowercase();
                                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                                    let mut any = false;
                                    for fam in self.font_engine.families() {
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
                                self.font_preview_backup =
                                    Some(("prop_bar", id, td.font_family.clone()));
                            }
                            if td.font_family != fam {
                                td.font_family = fam;
                                if let Some(t) = self.doc.find_object_mut(id) {
                                    t.shape = ShapeKind::Text(td.clone());
                                }
                            }
                        } else if combo_resp.inner.is_none() {
                            if matches!(self.font_preview_backup, Some(("prop_bar", _, _))) {
                                if let Some((_, bid, bfont)) = self.font_preview_backup.take() {
                                    if let Some(t) = self.doc.find_object_mut(bid) {
                                        if let ShapeKind::Text(ref mut ttd) = t.shape {
                                            ttd.font_family = bfont;
                                        }
                                    }
                                }
                            }
                        }
                        if ui
                            .add(
                                egui::DragValue::new(&mut td.font_size_mm)
                                    .speed(0.5)
                                    .range(2.0..=200.0)
                                    .suffix(" mm"),
                            )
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
                        ui.separator();
                        ui.label("Text:");
                        if ui
                            .add(egui::TextEdit::singleline(&mut td.content).desired_width(120.0))
                            .changed()
                        {
                            changed = true;
                        }
                        if let Some(ref mut top) = td.on_path {
                            ui.separator();
                            let mut off_pct = top.offset_ratio * 100.0;
                            if ui
                                .add(egui::DragValue::new(&mut off_pct).speed(0.5).range(0.0..=100.0).prefix("Off:").suffix("%"))
                                .changed()
                            {
                                top.offset_ratio = off_pct / 100.0;
                                changed = true;
                            }
                            if ui
                                .add(egui::DragValue::new(&mut top.distance_mm).speed(0.2).range(-50.0..=50.0).prefix("Dist:").suffix("mm"))
                                .changed()
                            {
                                changed = true;
                            }
                            if ui.toggle_value(&mut top.flip_side, "Flip").changed() {
                                changed = true;
                            }
                            if ui.button("Detach").clicked() {
                                td.on_path = None;
                                changed = true;
                            }
                        }
                        if changed {
                            let prev = self.doc.clone();
                            if let Some(t) = self.doc.find_object_mut(id) {
                                t.shape = ShapeKind::Text(td);
                            }
                            self.history.push_snapshot("Edit Text", prev);
                        }
                    }
                    if matches!(obj.shape, ShapeKind::Group(_))
                        && ui.button("Ungroup (Ctrl+U)").clicked()
                    {
                        self.ungroup_selected();
                    }
                    if matches!(obj.shape, ShapeKind::Bitmap(_)) {
                        if ui.button("Trace Bitmap (Color)").clicked() {
                            self.trace_selected_bitmap(TraceMode::Color);
                        }
                        if ui.button("Trace Bitmap (B&W)").clicked() {
                            self.trace_selected_bitmap(TraceMode::BlackAndWhite);
                        }
                    }
                    return;
                }
            }

            // Tool-specific Property Bar when nothing is selected
            if self.active_tool == ToolKind::Polygon {
                ui.label("Polygon/Star:");
                ui.add(egui::DragValue::new(&mut self.canvas.polygon_sides).range(3..=24).prefix("Sides: "));
                if ui.selectable_label(self.canvas.polygon_inner_ratio >= 0.995, "Polygon").clicked() {
                    self.canvas.polygon_inner_ratio = 1.0;
                }
                if ui.selectable_label(self.canvas.polygon_inner_ratio < 0.995, "Star").clicked() {
                    self.canvas.polygon_inner_ratio = 0.45;
                }
                return;
            }

            // Default Property Bar when nothing is selected: Page Size & Orientation (CorelDRAW-style)
            let mut pw = self.doc.active_page().width_mm;
            let mut ph = self.doc.active_page().height_mm;
            let is_landscape = pw > ph;
            let preset_label = match (pw.round() as i32, ph.round() as i32) {
                (210, 297) | (297, 210) => "A4",
                (297, 420) | (420, 297) => "A3",
                (420, 594) | (594, 420) => "A2",
                (215, 330) | (330, 215) => "F4 / Folio",
                _ => "Custom",
            };
            ui.label("Page:");
            egui::ComboBox::from_id_salt("doc_page_preset_combo")
                .width(86.0)
                .selected_text(preset_label)
                .show_ui(ui, |ui| {
                    for (name, w, h) in [
                        ("A4 (210×297)", 210.0, 297.0),
                        ("F4 (215×330)", 215.0, 330.0),
                        ("A3 (297×420)", 297.0, 420.0),
                        ("A2 (420×594)", 420.0, 594.0),
                    ] {
                        if ui.selectable_label(false, name).clicked() {
                            let prev = self.doc.clone();
                            let p = self.doc.active_page_mut();
                            if is_landscape {
                                p.width_mm = h;
                                p.height_mm = w;
                            } else {
                                p.width_mm = w;
                                p.height_mm = h;
                            }
                            self.history.push_snapshot("Change Page Size", prev);
                            self.canvas.zoom_to_page(&self.doc);
                        }
                    }
                });
            if ui
                .add(egui::DragValue::new(&mut pw).speed(1.0).range(20.0..=5000.0).prefix("W:").suffix(" mm"))
                .changed()
            {
                let prev = self.doc.clone();
                self.doc.active_page_mut().width_mm = pw;
                self.history.push_snapshot("Change Page Width", prev);
            }
            if ui
                .add(egui::DragValue::new(&mut ph).speed(1.0).range(20.0..=5000.0).prefix("H:").suffix(" mm"))
                .changed()
            {
                let prev = self.doc.clone();
                self.doc.active_page_mut().height_mm = ph;
                self.history.push_snapshot("Change Page Height", prev);
            }
            if ui.selectable_label(!is_landscape, "Portrait").clicked() && is_landscape {
                let prev = self.doc.clone();
                let p = self.doc.active_page_mut();
                std::mem::swap(&mut p.width_mm, &mut p.height_mm);
                self.history.push_snapshot("Page Portrait", prev);
                self.canvas.zoom_to_page(&self.doc);
            }
            if ui.selectable_label(is_landscape, "Landscape").clicked() && !is_landscape {
                let prev = self.doc.clone();
                let p = self.doc.active_page_mut();
                std::mem::swap(&mut p.width_mm, &mut p.height_mm);
                self.history.push_snapshot("Page Landscape", prev);
                self.canvas.zoom_to_page(&self.doc);
            }
            ui.separator();
            ui.label("Units:");
            ui.selectable_value(&mut self.doc.unit, Unit::Millimeters, "mm");
            ui.selectable_value(&mut self.doc.unit, Unit::Centimeters, "cm");
            ui.selectable_value(&mut self.doc.unit, Unit::Pixels, "px");
            ui.separator();
            ui.add(
                egui::DragValue::new(&mut self.nudge_mm)
                    .speed(0.1)
                    .range(0.05..=100.0)
                    .prefix("Nudge: ")
                    .suffix(" mm"),
            )
            .on_hover_text("Arrow key nudge distance");
            ui.add(
                egui::DragValue::new(&mut self.super_nudge_mm)
                    .speed(0.5)
                    .range(0.5..=250.0)
                    .prefix("Shift: ")
                    .suffix(" mm"),
            )
            .on_hover_text("Shift+Arrow super nudge distance");
            ui.separator();
            ui.label(format!("Tool: {}", self.active_tool.label()));
        });
    }

    /// Runs a node operation on the selected path object with undo support.
    fn edit_selected_path(
        &mut self,
        label: &str,
        op: impl FnOnce(&mut vector_core::VectorPath) -> bool,
    ) -> bool {
        let Some(&id) = self.selected_ids.first() else {
            return false;
        };
        let prev = self.doc.clone();
        let changed = self
            .doc
            .find_object_mut(id)
            .map(|obj| match &mut obj.shape {
                ShapeKind::Path(vp) => op(vp),
                _ => false,
            })
            .unwrap_or(false);
        if changed {
            self.history.push_snapshot(label, prev);
        }
        changed
    }

    fn set_selected_node_kind(&mut self, kind: NodeKind) {
        let sel = self.canvas.selected_nodes.clone();
        if sel.is_empty() {
            return;
        }
        self.edit_selected_path("Change Node Type", |vp| {
            vector_core::set_node_kind(vp, &sel, kind)
        });
    }

    fn align_selected_nodes(&mut self, align: vector_core::NodeAlign) {
        let sel = self.canvas.selected_nodes.clone();
        self.edit_selected_path("Align Nodes", |vp| {
            vector_core::align_nodes(vp, &sel, align)
        });
    }

    fn distribute_selected_nodes(&mut self, horizontal: bool) {
        let sel = self.canvas.selected_nodes.clone();
        self.edit_selected_path("Distribute Nodes", |vp| {
            vector_core::distribute_nodes(vp, &sel, horizontal)
        });
    }

    fn straighten_selected_nodes(&mut self) {
        let sel = self.canvas.selected_nodes.clone();
        self.edit_selected_path("Straighten Segments", |vp| {
            vector_core::straighten_segments_at_nodes(vp, &sel)
        });
    }

    fn curve_selected_nodes(&mut self) {
        let sel = self.canvas.selected_nodes.clone();
        self.edit_selected_path("Curve Segments", |vp| {
            vector_core::curve_segments_at_nodes(vp, &sel)
        });
    }

    fn close_selected_subpath(&mut self) {
        let Some(&(si, _)) = self.canvas.selected_nodes.first() else {
            return;
        };
        if self.edit_selected_path("Close Curve", |vp| vector_core::close_subpath(vp, si)) {
            self.status_message = "Closed curve at selected node".to_string();
        }
    }

    fn break_selected_node(&mut self) {
        let Some(&(si, ni)) = self.canvas.selected_nodes.first() else {
            return;
        };
        if self.edit_selected_path("Break Curve at Node", |vp| {
            vector_core::break_subpath_at_node(vp, si, ni)
        }) {
            self.canvas.selected_nodes.clear();
            self.status_message = "Broke curve at node".to_string();
        }
    }

    fn join_selected_node_pair(&mut self) {
        let sel = self.canvas.selected_nodes.clone();
        if self.edit_selected_path("Join Nodes", |vp| {
            vector_core::join_selected_nodes(vp, &sel)
        }) {
            self.canvas.selected_nodes.clear();
            self.status_message = "Joined endpoints".to_string();
        }
    }

    fn delete_selected_nodes(&mut self, id: Uuid) {
        let mut sel = self.canvas.selected_nodes.clone();
        sel.sort_unstable();
        sel.dedup();
        if sel.is_empty() {
            return;
        }
        let prev = self.doc.clone();
        let mut deleted = false;
        if let Some(obj) = self.doc.find_object_mut(id) {
            if let ShapeKind::Path(ref mut vp) = obj.shape {
                // Remove highest index first so earlier removals do not shift it.
                for &(si, ni) in sel.iter().rev() {
                    if let Some(sp) = vp.subpaths.get_mut(si) {
                        if sp.nodes.len() > 2 && ni < sp.nodes.len() {
                            sp.nodes.remove(ni);
                            deleted = true;
                        }
                    }
                }
            }
        }
        if deleted {
            self.history.push_snapshot("Delete Nodes", prev);
            self.canvas.selected_nodes.clear();
        }
    }

    fn select_all_nodes(&mut self) {
        let id = self.selected_ids.first().copied();
        if let Some(id) = id {
            if let Some(obj) = self.doc.find_object(id) {
                if let ShapeKind::Path(vp) = &obj.shape {
                    let mut all = Vec::new();
                    for (si, sp) in vp.subpaths.iter().enumerate() {
                        for ni in 0..sp.nodes.len() {
                            all.push((si, ni));
                        }
                    }
                    self.canvas.selected_nodes = all;
                }
            }
        }
    }

    fn set_selected_node_world_position(&mut self, id: Uuid, x: f64, y: f64) {
        if self.canvas.selected_nodes.len() != 1 {
            return;
        }
        let (si, ni) = self.canvas.selected_nodes[0];
        let prev = self.doc.clone();
        let mut changed = false;
        if let Some(obj) = self.doc.find_object_mut(id) {
            let local = obj.affine().inverse() * kurbo::Point::new(x, y);
            if let ShapeKind::Path(vp) = &mut obj.shape {
                if let Some(n) = vp
                    .subpaths
                    .get_mut(si)
                    .and_then(|s| s.nodes.get_mut(ni))
                {
                    if (n.pos[0] - local.x).abs() > 1e-9
                        || (n.pos[1] - local.y).abs() > 1e-9
                    {
                        n.pos = [local.x, local.y];
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.history.push_snapshot("Move Node", prev);
        }
    }

    fn create_envelope_for_selected(&mut self) {
        let Some(&id) = self.selected_ids.first() else {
            self.status_message = "Select an object first to create an envelope".to_string();
            return;
        };
        let prev = self.doc.clone();
        let was_current = self
            .doc
            .find_object(id)
            .map(|o| o.envelope.is_some() && vector_core::envelope_is_current(o))
            .unwrap_or(false);
        if was_current {
            return;
        }
        let ok = self
            .doc
            .find_object_mut(id)
            .map(|o| vector_core::ensure_envelope(o, &self.font_engine))
            .unwrap_or(false);
        if ok {
            self.history.push_snapshot("Create Envelope", prev);
            self.canvas.selected_envelope_node = None;
            self.status_message =
                "Envelope created — drag the 4 × 4 grid nodes to warp".to_string();
        } else {
            self.status_message =
                "Envelope: select a vector object (bitmaps are not supported)".to_string();
        }
    }

    fn reset_envelope_for_selected(&mut self) {
        let Some(&id) = self.selected_ids.first() else {
            return;
        };
        let current = self
            .doc
            .find_object(id)
            .map(|o| o.envelope.is_some() && vector_core::envelope_is_current(o))
            .unwrap_or(false);
        if !current {
            // The outline was edited with the Shape tool; rebuild the grid from
            // that geometry first rather than resetting to an outdated outline.
            self.create_envelope_for_selected();
            return;
        }
        let prev = self.doc.clone();
        let ok = self
            .doc
            .find_object_mut(id)
            .map(vector_core::reset_envelope_grid)
            .unwrap_or(false);
        if ok {
            self.history.push_snapshot("Reset Envelope", prev);
            self.status_message = "Envelope grid reset".to_string();
        }
    }

    fn remove_envelope_from_selected(&mut self) {
        let Some(&id) = self.selected_ids.first() else {
            return;
        };
        let prev = self.doc.clone();
        let mut changed = false;
        if let Some(obj) = self.doc.find_object_mut(id) {
            if obj.envelope.take().is_some() {
                changed = true;
            }
        }
        if changed {
            self.history.push_snapshot("Remove Envelope", prev);
            self.canvas.selected_envelope_node = None;
            self.status_message = "Envelope removed (current shape kept)".to_string();
        }
    }

    fn apply_envelope_preset_for_selected(
        &mut self,
        preset: vector_core::effects::EnvelopePreset,
        strength: f64,
    ) {
        let Some(&id) = self.selected_ids.first() else {
            return;
        };
        let prev = self.doc.clone();
        let ok = self
            .doc
            .find_object_mut(id)
            .map(|o| {
                vector_core::ensure_envelope(o, &self.font_engine)
                    && vector_core::apply_envelope_preset(o, preset, strength)
            })
            .unwrap_or(false);
        if ok {
            self.history.push_snapshot("Envelope Preset", prev);
            self.status_message = "Applied envelope preset to editable grid".to_string();
        } else {
            // ensure_envelope may have initialized a grid even if the preset
            // could not be applied; roll that partial change back.
            self.doc = prev;
        }
    }

    fn delete_gradient_stop(&mut self, id: Uuid, stop_idx: usize) -> bool {
        let prev = self.doc.clone();
        let mut deleted = false;
        if let Some(obj) = self.doc.find_object_mut(id) {
            if let Some(FillStyle::Fountain(ref mut ff)) = obj.style.fill {
                ff.ensure_stops();
                if stop_idx > 0 && stop_idx + 1 < ff.stops.len() && ff.stops.len() > 2 {
                    ff.stops.remove(stop_idx);
                    ff.ensure_stops();
                    deleted = true;
                }
            }
        }
        if deleted {
            self.history.push_snapshot("Delete Gradient Stop", prev);
            self.canvas.selected_gradient_stop = Some(0);
            self.status_message = "Deleted gradient stop".to_string();
        }
        deleted
    }

    fn draw_toolbox(&mut self, ctx: &egui::Context) {
        // Keep each flyout slot synced if active_tool was changed via keyboard shortcut
        for (slot_idx, group) in TOOLBOX_GROUPS.iter().enumerate() {
            if group.contains(&self.active_tool) {
                self.flyout_active[slot_idx] = self.active_tool;
            }
        }

        egui::SidePanel::left("toolbox")
            .resizable(false)
            .exact_width(44.0)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(4.0);
                    for (slot_idx, group) in TOOLBOX_GROUPS.iter().enumerate() {
                        let shown_tool = self.flyout_active[slot_idx];
                        let has_flyout = group.len() > 1;
                        let selected = group.contains(&self.active_tool);
                        let resp = toolbox_icon_button(ui, shown_tool, selected, has_flyout);

                        let corner_clicked = resp.clicked()
                            && has_flyout
                            && resp
                                .interact_pointer_pos()
                                .map(|pt| {
                                    pt.x >= resp.rect.max.x - 10.0 && pt.y >= resp.rect.max.y - 10.0
                                })
                                .unwrap_or(false);

                        if has_flyout
                            && (resp.secondary_clicked()
                                || corner_clicked
                                || (resp.clicked() && selected))
                        {
                            let popup_pos = egui::Pos2::new(resp.rect.max.x + 6.0, resp.rect.min.y);
                            if self.open_flyout.map(|(i, _)| i) == Some(slot_idx) {
                                self.open_flyout = None;
                            } else {
                                self.open_flyout = Some((slot_idx, popup_pos));
                            }
                        } else if resp.clicked() {
                            self.active_tool = shown_tool;
                            self.open_flyout = None;
                            if shown_tool == ToolKind::Eyedropper {
                                self.canvas.eyedropper_mode = EyedropperMode::Sample;
                            }
                        }
                        ui.add_space(4.0);
                    }
                });
            });
    }

    fn draw_toolbox_flyout(&mut self, ctx: &egui::Context) {
        let Some((slot_idx, pos)) = self.open_flyout else {
            return;
        };
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.open_flyout = None;
            return;
        }
        let Some(group) = TOOLBOX_GROUPS.get(slot_idx) else {
            self.open_flyout = None;
            return;
        };

        let mut close_now = false;
        let area_resp = egui::Area::new(egui::Id::new("toolbox_flyout_popup"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(Color32::from_rgb(38, 40, 46))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(82, 86, 98)))
                    .rounding(4.0)
                    .inner_margin(egui::Margin::same(4.0))
                    .show(ui, |ui| {
                        for &tool in *group {
                            let is_sel = self.active_tool == tool;
                            if flyout_tool_row(ui, tool, is_sel).clicked() {
                                self.active_tool = tool;
                                self.flyout_active[slot_idx] = tool;
                                if tool == ToolKind::Eyedropper {
                                    self.canvas.eyedropper_mode = EyedropperMode::Sample;
                                }
                                close_now = true;
                            }
                        }
                    });
            });

        if close_now
            || (ctx.input(|i| i.pointer.any_pressed())
                && !area_resp.response.hovered()
                && ctx
                    .input(|i| i.pointer.interact_pos())
                    .map(|p| p.x > 46.0)
                    .unwrap_or(false))
        {
            self.open_flyout = None;
        }
    }

    fn draw_color_palette(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("color_palette")
            .resizable(false)
            .exact_width(30.0)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(4.0);
                    let (x_rect, x_resp) =
                        ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                    ui.painter().rect_filled(x_rect, 2.0, Color32::WHITE);
                    ui.painter().line_segment(
                        [x_rect.left_top(), x_rect.right_bottom()],
                        Stroke::new(1.5_f32, Color32::RED),
                    );
                    ui.painter().line_segment(
                        [x_rect.right_top(), x_rect.left_bottom()],
                        Stroke::new(1.5_f32, Color32::RED),
                    );
                    let x_resp = x_resp.on_hover_text("Left-click: No Fill | Right-click: No Outline");
                    if x_resp.clicked() {
                        self.apply_palette_color(None, false);
                    } else if x_resp.secondary_clicked() {
                        self.apply_palette_color(None, true);
                    }

                    ui.add_space(4.0);
                    let pal_label = match self.palette_mode {
                        PaletteMode::Rgb => "RGB",
                        PaletteMode::Cmyk => "CMYK",
                        PaletteMode::Custom => "CUST",
                    };
                    if ui
                        .small_button(pal_label)
                        .on_hover_text("Cycle RGB / CMYK / Custom Brand Palette")
                        .clicked()
                    {
                        self.palette_mode = match self.palette_mode {
                            PaletteMode::Rgb => PaletteMode::Cmyk,
                            PaletteMode::Cmyk => PaletteMode::Custom,
                            PaletteMode::Custom => PaletteMode::Rgb,
                        };
                    }
                    if self.palette_mode == PaletteMode::Custom {
                        if ui
                            .small_button("+")
                            .on_hover_text("Add selected object's fill color to Custom Palette")
                            .clicked()
                        {
                            if let Some(&sid) = self.selected_ids.first() {
                                if let Some(c) = self
                                    .doc
                                    .find_object(sid)
                                    .and_then(|o| o.style.solid_color())
                                {
                                    self.custom_palette.push((c.to_hex(), c));
                                    save_custom_palette(&self.custom_palette);
                                    self.status_message =
                                        format!("Added {} to Custom Palette", c.to_hex());
                                }
                            }
                        }
                        if ui
                            .small_button("GPL")
                            .on_hover_text("Import .gpl (GIMP/Inkscape/Corel) color palette")
                            .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("GPL Palette", &["gpl", "txt"])
                                .pick_file()
                            {
                                if let Ok(txt) = std::fs::read_to_string(&path) {
                                    let imported = vector_core::parse_gpl_palette(&txt);
                                    if !imported.is_empty() {
                                        let n = imported.len();
                                        self.custom_palette = imported;
                                        save_custom_palette(&self.custom_palette);
                                        self.status_message =
                                            format!("Imported {} colors from GPL palette", n);
                                    }
                                }
                            }
                        }
                    }
                    ui.add_space(2.0);
                    let palette: Vec<(String, Color)> = match self.palette_mode {
                        PaletteMode::Cmyk => cmyk_palette()
                            .into_iter()
                            .map(|(n, c)| (n.to_string(), c))
                            .collect(),
                        PaletteMode::Rgb => default_palette()
                            .into_iter()
                            .map(|(n, c)| (n.to_string(), c))
                            .collect(),
                        PaletteMode::Custom => self.custom_palette.clone(),
                    };
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for (name, color) in palette {
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                            let c32 = Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a);
                            ui.painter().rect_filled(rect, 2.0, c32);
                            ui.painter().rect_stroke(
                                rect,
                                2.0,
                                Stroke::new(0.8_f32, Color32::from_rgb(80, 82, 90)),
                            );
                            let resp = resp.on_hover_text(format!(
                                "{}\nLeft-click: Fill | Right-click: Outline",
                                name
                            ));
                            if resp.clicked() {
                                self.apply_palette_color(Some(color), false);
                            } else if resp.secondary_clicked() {
                                self.apply_palette_color(Some(color), true);
                            }
                            ui.add_space(2.0);
                        }
                    });
                });
            });
    }

    fn draw_dockers(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("dockers_panel")
            .default_width(250.0)
            .min_width(190.0)
            .show(ctx, |ui| {
                let mut viewer = DockerContext {
                    doc: &mut self.doc,
                    history: &mut self.history,
                    selected_ids: &mut self.selected_ids,
                    fonts: &self.font_engine,
                    contour_dir: &mut self.contour_dir,
                    contour_steps: &mut self.contour_steps,
                    contour_offset_mm: &mut self.contour_offset_mm,
                    font_preview_backup: &mut self.font_preview_backup,
                    font_search: &mut self.font_search,
                    transform_state: &mut self.transform_state,
                };
                DockArea::new(&mut self.dock_state)
                    .style(DockStyle::from_egui(ui.style().as_ref()))
                    .show_inside(ui, &mut viewer);
            });
    }

    fn draw_bottom_bars(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("bottom_bars").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let mut switch_to = None;
                let mut page_action: Option<(&'static str, usize)> = None;
                let total_pages = self.doc.pages.len();
                for (idx, page) in self.doc.pages.iter().enumerate() {
                    let active = idx == self.doc.active_page_index;
                    let resp = ui
                        .selectable_label(active, &page.name)
                        .on_hover_text("Click to switch page | Right-click for Page options");
                    if resp.clicked() {
                        switch_to = Some(idx);
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Duplicate Page").clicked() {
                            page_action = Some(("dup", idx));
                            ui.close_menu();
                        }
                        if ui.button("Rename Page...").clicked() {
                            page_action = Some(("rename", idx));
                            ui.close_menu();
                        }
                        if idx > 0 && ui.button("Move Left").clicked() {
                            page_action = Some(("left", idx));
                            ui.close_menu();
                        }
                        if idx + 1 < total_pages && ui.button("Move Right").clicked() {
                            page_action = Some(("right", idx));
                            ui.close_menu();
                        }
                        if total_pages > 1 {
                            ui.separator();
                            if ui.button("Delete Page").clicked() {
                                page_action = Some(("delete", idx));
                                ui.close_menu();
                            }
                        }
                    });
                }
                if let Some(idx) = switch_to {
                    self.doc.active_page_index = idx;
                    self.selected_ids.clear();
                    self.canvas.zoom_to_page(&self.doc);
                }
                if let Some((act, idx)) = page_action {
                    match act {
                        "dup" => self.duplicate_page(idx),
                        "rename" => {
                            let name = self.doc.pages[idx].name.clone();
                            self.rename_page_dialog = Some((idx, name));
                        }
                        "left" if idx > 0 => self.move_page(idx, idx - 1),
                        "right" if idx + 1 < self.doc.pages.len() => self.move_page(idx, idx + 1),
                        "delete" => self.delete_page(idx),
                        _ => {}
                    }
                }
                if ui.small_button("+").on_hover_text("Add Page").clicked() {
                    let cur = self.doc.active_page_index;
                    self.insert_page_after(cur);
                }
                ui.separator();
                // CorelDRAW Document Color Palette (all colors used in active page)
                ui.label(egui::RichText::new("Doc Palette:").small().weak());
                let doc_colors = collect_document_colors(&self.doc);
                if doc_colors.is_empty() {
                    ui.label(egui::RichText::new("(none)").small().weak());
                } else {
                    let mut apply_doc_color: Option<(Color, bool)> = None;
                    for c in doc_colors.iter().take(24) {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::click());
                        ui.painter()
                            .rect_filled(r, 2.0, Color32::from_rgb(c.r, c.g, c.b));
                        ui.painter().rect_stroke(
                            r,
                            2.0,
                            Stroke::new(0.8_f32, Color32::from_rgb(85, 90, 100)),
                        );
                        let resp = resp.on_hover_text(format!(
                            "{} (Left: Fill | Right: Outline)",
                            c.to_hex()
                        ));
                        if resp.clicked() {
                            apply_doc_color = Some((*c, false));
                        } else if resp.secondary_clicked() {
                            apply_doc_color = Some((*c, true));
                        }
                    }
                    if let Some((col, is_outline)) = apply_doc_color {
                        self.apply_palette_color(Some(col), is_outline);
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                let ox = self.canvas.ruler_origin_mm.x;
                let oy = self.canvas.ruler_origin_mm.y;
                let (cx, cy) = (
                    self.canvas.cursor_world_mm.x - ox,
                    self.canvas.cursor_world_mm.y - oy,
                );
                let coord_label = match self.doc.unit {
                    Unit::Millimeters => format!("({:.1}, {:.1}) mm", cx, cy),
                    Unit::Centimeters => format!("({:.2}, {:.2}) cm", cx / 10.0, cy / 10.0),
                    Unit::Pixels => format!("({:.0}, {:.0}) px", cx * 96.0 / 25.4, cy * 96.0 / 25.4),
                };
                ui.label(coord_label);
                if ox.abs() > 1e-3 || oy.abs() > 1e-3 {
                    if ui
                        .small_button(format!("Origin ({:.0},{:.0}) x", ox, oy))
                        .on_hover_text("Click to reset Ruler Origin back to (0,0)")
                        .clicked()
                    {
                        self.canvas.ruler_origin_mm = kurbo::Point::ZERO;
                    }
                }
                ui.separator();
                if self.selected_ids.len() > 1 {
                    ui.label(format!("{} objects selected", self.selected_ids.len()));
                } else if let Some(&id) = self.selected_ids.first() {
                    if let Some(obj) = self.doc.find_object(id) {
                        ui.label(format!("Selected: {}", obj.name));
                    }
                } else {
                    ui.label(&self.status_message);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("Engine: {}", self.canvas.renderer.backend_name()))
                            .small()
                            .weak(),
                    );
                    if self.canvas.viewport.wireframe {
                        ui.separator();
                        ui.label(
                            egui::RichText::new("WIREFRAME")
                                .small()
                                .strong()
                                .color(Color32::from_rgb(250, 200, 70)),
                        );
                    }
                });
            });
        });
    }
    fn draw_find_replace_color_dialog(&mut self, ctx: &egui::Context) {
        if !self.find_replace_color.open {
            return;
        }
        let mut open = true;
        let mut do_replace = false;
        let doc_colors = collect_document_colors(&self.doc);

        egui::Window::new("Find & Replace Color")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new("Colors in Document (click to pick Find):").small().weak());
                ui.horizontal_wrapped(|ui| {
                    if doc_colors.is_empty() {
                        ui.label(egui::RichText::new("(No colors on active page)").weak().small());
                    } else {
                        for c in &doc_colors {
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                            ui.painter().rect_filled(r, 3.0, Color32::from_rgb(c.r, c.g, c.b));
                            let selected = self.find_replace_color.from_color == [c.r, c.g, c.b];
                            let stroke = if selected {
                                Stroke::new(2.0_f32, Color32::from_rgb(76, 175, 80))
                            } else {
                                Stroke::new(1.0_f32, Color32::from_rgb(90, 94, 104))
                            };
                            ui.painter().rect_stroke(r, 3.0, stroke);
                            if resp.on_hover_text(c.to_hex()).clicked() {
                                self.find_replace_color.from_color = [c.r, c.g, c.b];
                            }
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Find Color:");
                    ui.color_edit_button_srgb(&mut self.find_replace_color.from_color);
                    ui.add_space(12.0);
                    ui.label("Replace With:");
                    ui.color_edit_button_srgb(&mut self.find_replace_color.to_color);
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.find_replace_color.replace_fills, "Replace Fills");
                    ui.checkbox(
                        &mut self.find_replace_color.replace_outlines,
                        "Replace Outlines",
                    );
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Replace All").clicked() {
                        do_replace = true;
                    }
                    if ui.button("Close").clicked() {
                        self.find_replace_color.open = false;
                    }
                });
            });

        if !open {
            self.find_replace_color.open = false;
        }
        if do_replace {
            let from = Color::rgb(
                self.find_replace_color.from_color[0],
                self.find_replace_color.from_color[1],
                self.find_replace_color.from_color[2],
            );
            let to = Color::rgb(
                self.find_replace_color.to_color[0],
                self.find_replace_color.to_color[1],
                self.find_replace_color.to_color[2],
            );
            let prev = self.doc.clone();
            let count = replace_document_color(
                &mut self.doc,
                from,
                to,
                self.find_replace_color.replace_fills,
                self.find_replace_color.replace_outlines,
            );
            if count > 0 {
                self.history.push_snapshot("Find & Replace Color", prev);
                self.status_message = format!("Replaced color in {} property/object(s)", count);
            } else {
                self.status_message = "No matching color found".to_string();
            }
        }
    }

    fn open_outline_pen_dialog(&mut self) {
        if let Some(&id) = self.selected_ids.last() {
            if let Some(obj) = self.doc.find_object(id) {
                if let Some(ref st) = obj.style.stroke {
                    self.outline_pen.color = [st.color.r, st.color.g, st.color.b];
                    self.outline_pen.width_mm = st.width_mm;
                    self.outline_pen.dash_preset = if st.dash_pattern.is_empty() {
                        0
                    } else if st.dash_pattern.len() == 4 {
                        4
                    } else if st.dash_pattern[0] < 1.0 {
                        3
                    } else if st.dash_pattern[0] > 6.0 {
                        2
                    } else {
                        1
                    };
                    self.outline_pen.cap = st.cap;
                    self.outline_pen.join = st.join;
                    self.outline_pen.behind_fill = st.behind_fill;
                    self.outline_pen.scale_with_object = st.scale_with_object;
                    self.outline_pen.start_arrow = st.start_arrow;
                    self.outline_pen.end_arrow = st.end_arrow;
                }
            }
        }
        self.outline_pen.open = true;
    }

    fn draw_outline_pen_dialog(&mut self, ctx: &egui::Context) {
        if !self.outline_pen.open {
            return;
        }
        let mut open = true;
        let mut apply = false;
        let mut remove = false;
        let all_arrows = [
            ArrowheadStyle::None,
            ArrowheadStyle::Triangle,
            ArrowheadStyle::OpenV,
            ArrowheadStyle::Diamond,
            ArrowheadStyle::Circle,
        ];

        egui::Window::new("Outline Pen (F12)")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Color:");
                    ui.color_edit_button_srgb(&mut self.outline_pen.color);
                    ui.add_space(12.0);
                    ui.label("Width:");
                    ui.add(
                        egui::DragValue::new(&mut self.outline_pen.width_mm)
                            .speed(0.1)
                            .range(0.05..=50.0)
                            .suffix(" mm"),
                    );
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Style:");
                    ui.selectable_value(&mut self.outline_pen.dash_preset, 0, "Solid");
                    ui.selectable_value(&mut self.outline_pen.dash_preset, 1, "Dashed");
                    ui.selectable_value(&mut self.outline_pen.dash_preset, 2, "Long");
                    ui.selectable_value(&mut self.outline_pen.dash_preset, 3, "Dotted");
                    ui.selectable_value(&mut self.outline_pen.dash_preset, 4, "Dash-Dot");
                });
                ui.horizontal(|ui| {
                    ui.label("Corners (Join):");
                    ui.selectable_value(&mut self.outline_pen.join, LineJoin::Miter, "Miter");
                    ui.selectable_value(&mut self.outline_pen.join, LineJoin::Round, "Round");
                    ui.selectable_value(&mut self.outline_pen.join, LineJoin::Bevel, "Bevel");
                });
                ui.horizontal(|ui| {
                    ui.label("Line Caps:");
                    ui.selectable_value(&mut self.outline_pen.cap, LineCap::Butt, "Butt");
                    ui.selectable_value(&mut self.outline_pen.cap, LineCap::Round, "Round");
                    ui.selectable_value(&mut self.outline_pen.cap, LineCap::Square, "Square");
                });
                ui.horizontal(|ui| {
                    ui.label("Start Arrow:");
                    egui::ComboBox::from_id_salt("f12_start_arrow")
                        .width(85.0)
                        .selected_text(self.outline_pen.start_arrow.label())
                        .show_ui(ui, |ui| {
                            for a in all_arrows {
                                ui.selectable_value(&mut self.outline_pen.start_arrow, a, a.label());
                            }
                        });
                    ui.label("End Arrow:");
                    egui::ComboBox::from_id_salt("f12_end_arrow")
                        .width(85.0)
                        .selected_text(self.outline_pen.end_arrow.label())
                        .show_ui(ui, |ui| {
                            for a in all_arrows {
                                ui.selectable_value(&mut self.outline_pen.end_arrow, a, a.label());
                            }
                        });
                });
                ui.separator();
                ui.checkbox(
                    &mut self.outline_pen.behind_fill,
                    "Behind Fill (outline renders underneath fill — ideal for bold text)",
                );
                ui.checkbox(
                    &mut self.outline_pen.scale_with_object,
                    "Scale with Object (outline width scales when resizing)",
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.selected_ids.is_empty(), egui::Button::new("OK / Apply"))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui
                        .add_enabled(!self.selected_ids.is_empty(), egui::Button::new("No Outline"))
                        .clicked()
                    {
                        remove = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.outline_pen.open = false;
                    }
                });
            });

        if !open {
            self.outline_pen.open = false;
        }
        if apply && !self.selected_ids.is_empty() {
            let dash_pattern = match self.outline_pen.dash_preset {
                1 => vec![4.0, 2.5],
                2 => vec![8.0, 3.0],
                3 => vec![0.4, 2.0],
                4 => vec![6.0, 2.0, 0.8, 2.0],
                _ => Vec::new(),
            };
            let stroke = StrokeStyle {
                color: Color::rgb(
                    self.outline_pen.color[0],
                    self.outline_pen.color[1],
                    self.outline_pen.color[2],
                ),
                width_mm: self.outline_pen.width_mm,
                dash_pattern,
                cap: self.outline_pen.cap,
                join: self.outline_pen.join,
                behind_fill: self.outline_pen.behind_fill,
                scale_with_object: self.outline_pen.scale_with_object,
                start_arrow: self.outline_pen.start_arrow,
                end_arrow: self.outline_pen.end_arrow,
            };
            let prev = self.doc.clone();
            for &id in &self.selected_ids {
                if let Some(obj) = self.doc.find_object_mut(id) {
                    obj.style.stroke = Some(stroke.clone());
                }
            }
            self.history.push_snapshot("Outline Pen (F12)", prev);
            self.outline_pen.open = false;
            self.status_message = "Applied Outline Pen settings".to_string();
        } else if remove && !self.selected_ids.is_empty() {
            let prev = self.doc.clone();
            for &id in &self.selected_ids {
                if let Some(obj) = self.doc.find_object_mut(id) {
                    obj.style.stroke = None;
                }
            }
            self.history.push_snapshot("Remove Outline", prev);
            self.outline_pen.open = false;
            self.status_message = "Removed Outline".to_string();
        }
    }

    fn draw_insert_code_dialog(&mut self, ctx: &egui::Context) {
        if !self.insert_code.open {
            return;
        }
        let mut open = true;
        let mut do_insert = false;

        egui::Window::new("Insert QR Code / Barcode")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.insert_code.kind, InsertCodeKind::QrCode, "QR Code");
                    ui.selectable_value(
                        &mut self.insert_code.kind,
                        InsertCodeKind::Barcode39,
                        "Barcode (Code 39)",
                    );
                });
                ui.separator();
                ui.label("Content / URL / Product Code:");
                ui.add(egui::TextEdit::singleline(&mut self.insert_code.text).desired_width(280.0));
                ui.add_space(4.0);
                match self.insert_code.kind {
                    InsertCodeKind::QrCode => {
                        ui.horizontal(|ui| {
                            ui.label("Size:");
                            ui.add(
                                egui::DragValue::new(&mut self.insert_code.qr_size_mm)
                                    .speed(1.0)
                                    .range(10.0..=300.0)
                                    .suffix(" mm"),
                            );
                        });
                    }
                    InsertCodeKind::Barcode39 => {
                        ui.horizontal(|ui| {
                            ui.label("Width:");
                            ui.add(
                                egui::DragValue::new(&mut self.insert_code.bc_width_mm)
                                    .speed(1.0)
                                    .range(20.0..=300.0)
                                    .suffix(" mm"),
                            );
                            ui.label("Height:");
                            ui.add(
                                egui::DragValue::new(&mut self.insert_code.bc_height_mm)
                                    .speed(1.0)
                                    .range(8.0..=150.0)
                                    .suffix(" mm"),
                            );
                        });
                    }
                }
                ui.horizontal(|ui| {
                    ui.label("Color:");
                    ui.color_edit_button_srgb(&mut self.insert_code.color);
                    ui.checkbox(&mut self.insert_code.include_bg, "White Background");
                });
                if let Some(ref err) = self.insert_code.error {
                    ui.label(egui::RichText::new(err).color(Color32::from_rgb(244, 67, 54)).small());
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Insert").clicked() {
                        do_insert = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.insert_code.open = false;
                    }
                });
            });

        if !open {
            self.insert_code.open = false;
        }
        if do_insert {
            let cx = self.doc.active_page().width_mm * 0.5;
            let cy = self.doc.active_page().height_mm * 0.5;
            let col = Color::rgb(
                self.insert_code.color[0],
                self.insert_code.color[1],
                self.insert_code.color[2],
            );
            let res = match self.insert_code.kind {
                InsertCodeKind::QrCode => generate_qr_code_object(
                    &self.insert_code.text,
                    self.insert_code.qr_size_mm,
                    col,
                    self.insert_code.include_bg,
                    cx,
                    cy,
                ),
                InsertCodeKind::Barcode39 => generate_barcode_object(
                    &self.insert_code.text,
                    self.insert_code.bc_width_mm,
                    self.insert_code.bc_height_mm,
                    col,
                    self.insert_code.include_bg,
                    cx,
                    cy,
                ),
            };
            match res {
                Ok(obj) => {
                    let id = obj.id;
                    let label = obj.name.clone();
                    let prev = self.doc.clone();
                    self.doc.active_layer_mut().objects.push(obj);
                    self.history.push_snapshot("Insert QR/Barcode", prev);
                    self.selected_ids = vec![id];
                    self.insert_code.open = false;
                    self.insert_code.error = None;
                    self.status_message = format!("Inserted {}", label);
                }
                Err(e) => {
                    self.insert_code.error = Some(e);
                }
            }
        }
    }

    fn draw_copy_props_dialog(&mut self, ctx: &egui::Context) {
        if !self.copy_props.open {
            return;
        }
        let mut open = true;
        let mut do_apply = false;

        let candidates: Vec<(Uuid, String)> = self
            .doc
            .all_objects_iter()
            .filter(|o| !self.selected_ids.contains(&o.id))
            .map(|o| (o.id, o.name.clone()))
            .collect();

        egui::Window::new("Copy Properties From...")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new("Properties to copy:").strong());
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.copy_props.copy_fill, "Fill & Transparency");
                    ui.checkbox(&mut self.copy_props.copy_outline, "Outline Pen");
                    ui.checkbox(&mut self.copy_props.copy_text, "Text Style");
                });
                ui.separator();
                ui.label(egui::RichText::new("Source Object:").strong());
                if candidates.is_empty() {
                    ui.label(
                        egui::RichText::new("(Need at least one other object on the page)")
                            .weak()
                            .small(),
                    );
                } else {
                    egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        for (cid, cname) in &candidates {
                            let is_sel = self.copy_props.source_id == Some(*cid);
                            if ui.selectable_label(is_sel, cname).clicked() {
                                self.copy_props.source_id = Some(*cid);
                            }
                        }
                    });
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let can_apply = self.copy_props.source_id.is_some()
                        && !self.selected_ids.is_empty()
                        && (self.copy_props.copy_fill
                            || self.copy_props.copy_outline
                            || self.copy_props.copy_text);
                    if ui
                        .add_enabled(can_apply, egui::Button::new("Apply"))
                        .clicked()
                    {
                        do_apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.copy_props.open = false;
                    }
                });
            });

        if !open {
            self.copy_props.open = false;
        }
        if do_apply {
            if let Some(src_id) = self.copy_props.source_id {
                if let Some(src) = self.doc.find_object(src_id).cloned() {
                    let prev = self.doc.clone();
                    for &tid in &self.selected_ids {
                        if let Some(target) = self.doc.find_object_mut(tid) {
                            if self.copy_props.copy_fill {
                                target.style.fill = src.style.fill.clone();
                                target.style.opacity = src.style.opacity;
                                target.style.transparency = src.style.transparency.clone();
                            }
                            if self.copy_props.copy_outline {
                                target.style.stroke = src.style.stroke.clone();
                            }
                            if self.copy_props.copy_text {
                                if let (
                                    ShapeKind::Text(ref src_td),
                                    ShapeKind::Text(ref mut tgt_td),
                                ) = (&src.shape, &mut target.shape)
                                {
                                    tgt_td.font_family = src_td.font_family.clone();
                                    tgt_td.font_size_mm = src_td.font_size_mm;
                                    tgt_td.bold = src_td.bold;
                                    tgt_td.italic = src_td.italic;
                                    tgt_td.align = src_td.align;
                                    tgt_td.line_height = src_td.line_height;
                                    tgt_td.letter_spacing_mm = src_td.letter_spacing_mm;
                                }
                            }
                        }
                    }
                    self.history.push_snapshot("Copy Properties From", prev);
                    self.status_message = format!("Copied properties from {}", src.name);
                }
            }
            self.copy_props.open = false;
        }
    }

    fn draw_shortcuts_dialog(&mut self, ctx: &egui::Context) {
        if !self.shortcuts_dialog_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.shortcuts_dialog_open = false;
            return;
        }
        let mut open = self.shortcuts_dialog_open;
        let sections: &[(&str, &[(&str, &str)])] = &[
            (
                "File & Document Tabs",
                &[
                    ("Ctrl+N", "New Document / Presets"),
                    ("Ctrl+O", "Open File (.vdek) in New Tab"),
                    ("Ctrl+S / Ctrl+Shift+S", "Save / Save As"),
                    ("Ctrl+I", "Import Asset (CDR, SVG, PNG, JPG)"),
                    ("Ctrl+E", "Export Pro (SVG / PNG / PDF)"),
                    ("Ctrl+P", "Print / Tiled Multi-A4"),
                    ("Ctrl+Tab / Ctrl+Shift+Tab", "Switch Document Tab"),
                    ("Ctrl+W", "Close Active Document Tab"),
                ],
            ),
            (
                "Tools (CorelDRAW Standard)",
                &[
                    ("Space", "Pick Tool (Select / Move / Resize)"),
                    ("F10", "Shape Tool (Edit Nodes, Corners, Pie/Arc)"),
                    ("Z", "Zoom Tool"),
                    ("F5", "Freehand Drawing Tool"),
                    ("F6", "Rectangle Tool"),
                    ("F7", "Ellipse Tool"),
                    ("Y", "Polygon / Star Tool"),
                    ("A", "Spiral Tool (Symmetrical / Logarithmic)"),
                    ("F8", "Text Tool (Artistic & Paragraph)"),
                    ("G", "Interactive Fill (Gradient) Tool"),
                    ("M", "Apply 4-Corner Mesh Fill to Selected"),
                    ("Envelope (flyout)", "Interactive Envelope — drag the editable 4 × 4 grid nodes"),
                    ("X", "Eraser Tool"),
                    ("F12", "Outline Pen Dialog"),
                ],
            ),
            (
                "Node Editing (Shape Tool / F10)",
                &[
                    ("Shift+Click Node", "Add / remove a node from the selection"),
                    ("Double-Click Segment", "Insert a node (exact De Casteljau split)"),
                    ("Delete", "Delete selected node(s)"),
                    ("Align / Distribute", "Align or evenly space selected nodes"),
                    ("Break / Join / Close", "Split at a node, join two endpoints, or close the curve"),
                    ("To Curve / To Line", "Convert the segments touching the selected nodes"),
                ],
            ),
            (
                "Edit, Clipboard & Nudge",
                &[
                    ("Ctrl+Z / Ctrl+Shift+Z", "Undo / Redo"),
                    ("Ctrl+C / Ctrl+X / Ctrl+V", "Copy / Cut / Paste (works across Tabs)"),
                    ("Ctrl+Shift+C", "Copy Selection / Page as PNG to System Clipboard"),
                    ("Ctrl+D", "Smart Duplicate (repeats offset & rotation)"),
                    ("Ctrl+A", "Select All Objects"),
                    ("Ctrl+H", "Find & Replace Text (Across Pages)"),
                    ("Delete / Backspace", "Delete Selected"),
                    ("Arrow Keys", "Nudge 1 mm (Shift+Arrow = 10 mm)"),
                ],
            ),
            (
                "Arrange, Align & Order",
                &[
                    ("Ctrl+Q", "Convert to Curves"),
                    ("Ctrl+G / Ctrl+U", "Group / Ungroup"),
                    ("Ctrl+K", "Break Contour / Shadow Apart"),
                    ("L / R / T / B", "Align Left / Right / Top / Bottom"),
                    ("C / E", "Align Center Horizontal / Vertical"),
                    ("P", "Center to Page"),
                    ("Shift+PgUp / Shift+PgDn", "Order: To Front / To Back"),
                    ("Ctrl+PgUp / Ctrl+PgDn", "Order: Forward One / Back One"),
                    ("Double-Click PowerClip", "Edit PowerClip Contents In-Place"),
                    ("Esc", "Finish Edit PowerClip / Close Dialog"),
                ],
            ),
            (
                "View & Help",
                &[
                    ("F4", "Zoom to All Objects"),
                    ("Shift+F4", "Zoom to Page"),
                    ("Shift+F9", "Toggle Wireframe View"),
                    ("F1", "Open Keyboard Shortcuts Reference"),
                ],
            ),
        ];

        egui::Window::new("Keyboard Shortcuts (CorelDRAW Reference)")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(540.0)
            .default_height(480.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Search:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.shortcuts_filter)
                            .hint_text("Filter by key or action (e.g. F12, Align, PowerClip)...")
                            .desired_width(340.0),
                    );
                    if !self.shortcuts_filter.is_empty() && ui.button("Clear").clicked() {
                        self.shortcuts_filter.clear();
                    }
                });
                ui.separator();
                let needle = self.shortcuts_filter.trim().to_lowercase();
                egui::ScrollArea::vertical()
                    .max_height(390.0)
                    .show(ui, |ui| {
                        for (title, rows) in sections {
                            let filtered: Vec<(&str, &str)> = rows
                                .iter()
                                .copied()
                                .filter(|(k, d)| {
                                    needle.is_empty()
                                        || k.to_lowercase().contains(&needle)
                                        || d.to_lowercase().contains(&needle)
                                        || title.to_lowercase().contains(&needle)
                                })
                                .collect();
                            if filtered.is_empty() {
                                continue;
                            }
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(*title)
                                    .strong()
                                    .size(13.0)
                                    .color(Color32::from_rgb(110, 210, 120)),
                            );
                            egui::Grid::new(format!("sc_grid_{}", title))
                                .num_columns(2)
                                .spacing([18.0, 4.0])
                                .striped(true)
                                .min_col_width(175.0)
                                .show(ui, |ui| {
                                    for (key, desc) in filtered {
                                        ui.label(
                                            egui::RichText::new(key)
                                                .monospace()
                                                .strong()
                                                .color(Color32::from_rgb(230, 235, 245)),
                                        );
                                        ui.label(desc);
                                        ui.end_row();
                                    }
                                });
                            ui.add_space(6.0);
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Tip: On macOS, Cmd and Ctrl both work for shortcuts.")
                            .small()
                            .color(Color32::GRAY),
                    );
                });
            });
        self.shortcuts_dialog_open = open;
    }

    fn draw_print_merge_dialog(&mut self, ctx: &egui::Context) {
        if !self.print_merge.open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.print_merge.open = false;
            return;
        }
        let mut open = self.print_merge.open;
        let parsed = vector_core::parse_csv_merge(&self.print_merge.csv_text);
        let mut insert_field: Option<String> = None;
        let mut do_generate_pages = false;
        let mut do_export_pdf = false;

        egui::Window::new("Print Merge / Mail Merge (CSV)")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(540.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Load CSV File...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("CSV", &["csv", "txt"])
                            .pick_file()
                        {
                            if let Ok(content) = std::fs::read_to_string(&path) {
                                self.print_merge.csv_text = content;
                                self.print_merge.file_label = path
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("data.csv")
                                    .to_string();
                            }
                        }
                    }
                    ui.label(egui::RichText::new(&self.print_merge.file_label).small().weak());
                });
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Data CSV (baris pertama = nama kolom, pemisah koma atau titik koma):")
                        .small(),
                );
                egui::ScrollArea::vertical()
                    .id_salt("print_merge_csv_scroll")
                    .max_height(140.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.print_merge.csv_text)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY)
                                .desired_rows(6),
                        );
                    });

                ui.add_space(6.0);
                ui.separator();
                ui.label(
                    egui::RichText::new(format!(
                        "Kolom Terdeteksi ({} kolom, {} baris) — klik untuk sisipkan ke kanvas:",
                        parsed.headers.len(),
                        parsed.rows.len()
                    ))
                    .strong(),
                );
                ui.horizontal_wrapped(|ui| {
                    if parsed.headers.is_empty() {
                        ui.label(egui::RichText::new("(Belum ada kolom CSV)").small().weak());
                    } else {
                        for h in &parsed.headers {
                            if ui.button(format!("+ <<{}>>", h)).clicked() {
                                insert_field = Some(h.clone());
                            }
                        }
                    }
                });

                if !parsed.rows.is_empty() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Preview Baris Pertama:").small().weak());
                    let preview_str: String = parsed
                        .headers
                        .iter()
                        .enumerate()
                        .map(|(i, h)| {
                            let v = parsed.rows[0].get(i).map(|s| s.as_str()).unwrap_or("");
                            format!("<<{}>> = {}", h, v)
                        })
                        .collect::<Vec<_>>()
                        .join("  |  ");
                    ui.label(egui::RichText::new(preview_str).monospace().small());
                }

                ui.add_space(8.0);
                ui.separator();
                ui.checkbox(&mut self.print_merge.use_cmyk, "Export PDF dalam mode CMYK");
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let can_merge = !parsed.headers.is_empty() && !parsed.rows.is_empty();
                    if ui
                        .add_enabled(
                            can_merge,
                            egui::Button::new(format!(
                                "Generate {} Merged Pages (New Tab)",
                                parsed.rows.len()
                            )),
                        )
                        .clicked()
                    {
                        do_generate_pages = true;
                    }
                    if ui
                        .add_enabled(can_merge, egui::Button::new("Export Merged PDF..."))
                        .clicked()
                    {
                        do_export_pdf = true;
                    }
                });
            });

        self.print_merge.open = open;

        if let Some(field) = insert_field {
            let page = self.doc.active_page();
            let cx = page.width_mm * 0.5;
            let cy = page.height_mm * 0.5;
            let mut txt = vector_core::VectorObject::new(
                format!("Merge <<{}>>", field),
                ShapeKind::Text(vector_core::TextData {
                    content: format!("<<{}>>", field),
                    font_family: self.font_engine.default_family(),
                    font_size_mm: 10.0,
                    bold: true,
                    italic: false,
                    align: vector_core::TextAlign::Center,
                    line_height: 1.2,
                    letter_spacing_mm: 0.0,
                    frame_width_mm: None,
                    on_path: None,
                }),
                cx,
                cy,
            );
            txt.style.fill = Some(FillStyle::Solid(Color::BLACK));
            txt.style.stroke = None;
            let id = txt.id;
            let prev = self.doc.clone();
            self.doc.active_layer_mut().objects.push(txt);
            self.history.push_snapshot("Insert Merge Field", prev);
            self.selected_ids = vec![id];
            self.status_message = format!("Inserted placeholder <<{}>>", field);
        }

        if do_generate_pages {
            let merged = vector_core::apply_print_merge_to_document(&self.doc, &parsed);
            let count = merged.pages.len();
            self.open_in_new_tab(
                merged,
                None,
                format!("Print Merge generated {} pages in new tab", count),
            );
            self.print_merge.open = false;
        }

        if do_export_pdf {
            let merged = vector_core::apply_print_merge_to_document(&self.doc, &parsed);
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("merged_output.pdf")
                .add_filter("PDF", &["pdf"])
                .save_file()
            {
                let pdf = vector_core::export_pdf(&merged, &self.font_engine, self.print_merge.use_cmyk);
                match std::fs::write(&path, pdf) {
                    Ok(_) => {
                        self.status_message = format!(
                            "Exported {} merged pages to {}",
                            merged.pages.len(),
                            path.display()
                        );
                        self.print_merge.open = false;
                    }
                    Err(e) => {
                        self.status_message = format!("Failed to write merged PDF: {}", e);
                    }
                }
            }
        }
    }

    fn draw_find_replace_text_dialog(&mut self, ctx: &egui::Context) {
        if !self.find_replace_text.open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.find_replace_text.open = false;
            return;
        }
        let mut open = self.find_replace_text.open;
        let mut do_replace = false;
        egui::Window::new("Find & Replace Text (Ctrl+H)")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(380.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                egui::Grid::new("find_replace_text_grid")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Find:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.find_replace_text.find)
                                .desired_width(240.0),
                        );
                        ui.end_row();
                        ui.label("Replace with:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.find_replace_text.replace)
                                .desired_width(240.0),
                        );
                        ui.end_row();
                    });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.find_replace_text.case_sensitive, "Case Sensitive");
                    ui.checkbox(&mut self.find_replace_text.all_pages, "All Pages");
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.find_replace_text.find.is_empty(),
                            egui::Button::new("Replace All"),
                        )
                        .clicked()
                    {
                        do_replace = true;
                    }
                    if ui.button("Close").clicked() {
                        self.find_replace_text.open = false;
                    }
                });
            });
        self.find_replace_text.open = open;
        if do_replace {
            let prev = self.doc.clone();
            let count = vector_core::replace_document_text(
                &mut self.doc,
                &self.find_replace_text.find,
                &self.find_replace_text.replace,
                self.find_replace_text.case_sensitive,
                self.find_replace_text.all_pages,
            );
            if count > 0 {
                self.history.push_snapshot("Find & Replace Text", prev);
                self.status_message = format!(
                    "Replaced {} occurrence(s) of '{}'",
                    count, self.find_replace_text.find
                );
            } else {
                self.status_message = format!("No matches found for '{}'", self.find_replace_text.find);
            }
        }
    }

    fn draw_preflight_dialog(&mut self, ctx: &egui::Context) {
        if !self.preflight_dialog_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.preflight_dialog_open = false;
            return;
        }
        let report = vector_core::analyze_document_preflight(&self.doc);
        let mut open = self.preflight_dialog_open;
        egui::Window::new("Document Properties & Print Preflight")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(format!("Document: {}", self.doc.name)).strong());
                let page = self.doc.active_page();
                ui.label(
                    egui::RichText::new(format!(
                        "Active Page: {} ({:.1} x {:.1} mm)",
                        page.name, page.width_mm, page.height_mm
                    ))
                    .small()
                    .weak(),
                );
                ui.separator();

                egui::Grid::new("preflight_stats_grid")
                    .num_columns(2)
                    .spacing([24.0, 4.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for (k, v) in [
                            ("Pages", report.page_count.to_string()),
                            ("Layers", report.layer_count.to_string()),
                            ("Total Objects", report.total_objects.to_string()),
                            ("Vector Shapes / Curves", report.curve_count.to_string()),
                            ("Editable Text Objects", report.text_count.to_string()),
                            ("Bitmaps / Images", report.bitmap_count.to_string()),
                            ("Groups / PowerClips", format!("{} / {}", report.group_count, report.powerclip_count)),
                            ("Unique Colors (Active Page)", report.color_count.to_string()),
                        ] {
                            ui.label(k);
                            ui.label(egui::RichText::new(v).strong());
                            ui.end_row();
                        }
                    });

                ui.add_space(6.0);
                ui.label(egui::RichText::new("Fonts Used:").strong());
                if report.fonts_used.is_empty() {
                    ui.label(egui::RichText::new("(No editable fonts)").small().weak());
                } else {
                    ui.label(report.fonts_used.join(", "));
                }

                ui.add_space(8.0);
                ui.separator();
                ui.label(egui::RichText::new("Print Preflight Check:").strong());
                if report.warnings.is_empty() {
                    ui.label(
                        egui::RichText::new("OK — No print issues detected! Ready for PDF / Print.")
                            .color(Color32::from_rgb(102, 187, 106))
                            .strong(),
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("preflight_warn_scroll")
                        .max_height(140.0)
                        .show(ui, |ui| {
                            for w in &report.warnings {
                                ui.label(
                                    egui::RichText::new(format!("! {}", w))
                                        .color(Color32::from_rgb(255, 193, 7))
                                        .small(),
                                );
                            }
                        });
                }
            });
        self.preflight_dialog_open = open;
    }

    fn select_all_by_type<F>(&mut self, pred: F, label: &str)
    where
        F: Fn(&vector_core::VectorObject) -> bool,
    {
        let ids: Vec<Uuid> = self
            .doc
            .all_objects_iter()
            .filter(|o| o.visible && !o.locked && pred(o))
            .map(|o| o.id)
            .collect();
        let count = ids.len();
        self.selected_ids = ids;
        self.active_tool = ToolKind::Pick;
        self.status_message = format!("Selected {} {} object(s)", count, label);
    }

    fn insert_page_after(&mut self, idx: usize) {
        let prev = self.doc.clone();
        let (w, h) = (
            self.doc.pages[idx].width_mm,
            self.doc.pages[idx].height_mm,
        );
        let next_num = self.doc.pages.len() + 1;
        let insert_at = (idx + 1).min(self.doc.pages.len());
        self.doc
            .pages
            .insert(insert_at, Page::new_custom(format!("Page {}", next_num), w, h));
        self.doc.active_page_index = insert_at;
        self.selected_ids.clear();
        self.history.push_snapshot("Insert Page", prev);
        self.canvas.zoom_to_page(&self.doc);
        self.status_message = format!("Inserted Page {}", next_num);
    }

    fn duplicate_page(&mut self, idx: usize) {
        if idx >= self.doc.pages.len() {
            return;
        }
        let prev = self.doc.clone();
        let mut cloned = self.doc.pages[idx].clone();
        cloned.id = Uuid::new_v4();
        cloned.name = format!("{} (Copy)", cloned.name);
        for layer in &mut cloned.layers {
            layer.id = Uuid::new_v4();
            for obj in &mut layer.objects {
                obj.id = Uuid::new_v4();
            }
        }
        let insert_at = idx + 1;
        self.doc.pages.insert(insert_at, cloned);
        self.doc.active_page_index = insert_at;
        self.selected_ids.clear();
        self.history.push_snapshot("Duplicate Page", prev);
        self.canvas.zoom_to_page(&self.doc);
        self.status_message = format!("Duplicated page {}", idx + 1);
    }

    fn move_page(&mut self, from: usize, to: usize) {
        if from >= self.doc.pages.len() || to >= self.doc.pages.len() || from == to {
            return;
        }
        let prev = self.doc.clone();
        let page = self.doc.pages.remove(from);
        self.doc.pages.insert(to, page);
        self.doc.active_page_index = to;
        self.history.push_snapshot("Reorder Pages", prev);
    }

    fn delete_page(&mut self, idx: usize) {
        if self.doc.pages.len() <= 1 || idx >= self.doc.pages.len() {
            return;
        }
        let prev = self.doc.clone();
        self.doc.pages.remove(idx);
        self.doc.active_page_index = self.doc.active_page_index.min(self.doc.pages.len() - 1);
        self.selected_ids.clear();
        self.history.push_snapshot("Delete Page", prev);
        self.canvas.zoom_to_page(&self.doc);
        self.status_message = "Deleted page".to_string();
    }

    fn insert_lorem_ipsum(&mut self) {
        let page = self.doc.active_page();
        let cx = page.width_mm * 0.5;
        let cy = page.height_mm * 0.5;
        let mut obj = vector_core::VectorObject::new(
            "Lorem Ipsum",
            ShapeKind::Text(vector_core::TextData {
                content: "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.".to_string(),
                font_family: self.font_engine.default_family(),
                font_size_mm: 6.0,
                bold: false,
                italic: false,
                align: vector_core::TextAlign::Left,
                line_height: 1.35,
                letter_spacing_mm: 0.0,
                frame_width_mm: Some(95.0),
                on_path: None,
            }),
            cx,
            cy,
        );
        obj.style.fill = Some(FillStyle::Solid(Color::rgb(30, 34, 42)));
        obj.style.stroke = None;
        let id = obj.id;
        let prev = self.doc.clone();
        self.doc.active_layer_mut().objects.push(obj);
        self.history.push_snapshot("Insert Lorem Ipsum", prev);
        self.selected_ids = vec![id];
        self.status_message = "Inserted Lorem Ipsum paragraph text".to_string();
    }

    fn draw_glyphs_dialog(&mut self, ctx: &egui::Context) {
        if !self.glyphs_dialog_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.glyphs_dialog_open = false;
            return;
        }
        let glyphs: &[(&str, &str)] = &[
            ("©", "Copyright"),
            ("®", "Registered"),
            ("™", "Trademark"),
            ("•", "Bullet"),
            ("★", "Filled Star"),
            ("☆", "Outline Star"),
            ("✓", "Checkmark"),
            ("✗", "Cross"),
            ("→", "Arrow Right"),
            ("←", "Arrow Left"),
            ("↑", "Arrow Up"),
            ("↓", "Arrow Down"),
            ("±", "Plus-Minus"),
            ("×", "Multiply"),
            ("÷", "Divide"),
            ("°", "Degree"),
            ("§", "Section"),
            ("¶", "Pilcrow"),
            ("€", "Euro"),
            ("£", "Pound"),
            ("¥", "Yen"),
            ("Rp", "Rupiah"),
            ("—", "Em Dash"),
            ("…", "Ellipsis"),
        ];
        let mut open = self.glyphs_dialog_open;
        let mut clicked_glyph: Option<&str> = None;
        egui::Window::new("Insert Special Character / Glyph")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(360.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("Click any glyph to append to selected Text (or insert new Text):")
                        .small()
                        .weak(),
                );
                ui.add_space(6.0);
                egui::Grid::new("glyphs_grid")
                    .num_columns(6)
                    .spacing([6.0, 6.0])
                    .show(ui, |ui| {
                        for (i, (sym, tip)) in glyphs.iter().enumerate() {
                            if ui
                                .add(
                                    egui::Button::new(egui::RichText::new(*sym).size(15.0))
                                        .min_size(egui::vec2(44.0, 32.0)),
                                )
                                .on_hover_text(*tip)
                                .clicked()
                            {
                                clicked_glyph = Some(*sym);
                            }
                            if (i + 1) % 6 == 0 {
                                ui.end_row();
                            }
                        }
                    });
            });
        self.glyphs_dialog_open = open;

        if let Some(sym) = clicked_glyph {
            let mut appended = false;
            if self.selected_ids.len() == 1 {
                let id = self.selected_ids[0];
                if let Some(obj) = self.doc.find_object(id) {
                    if matches!(obj.shape, ShapeKind::Text(_)) {
                        let prev = self.doc.clone();
                        if let Some(t) = self.doc.find_object_mut(id) {
                            if let ShapeKind::Text(ref mut td) = t.shape {
                                td.content.push_str(sym);
                            }
                        }
                        self.history.push_snapshot("Insert Glyph", prev);
                        appended = true;
                    }
                }
            }
            if !appended {
                let page = self.doc.active_page();
                let mut obj = vector_core::VectorObject::new(
                    format!("Glyph {}", sym),
                    ShapeKind::Text(vector_core::TextData {
                        content: sym.to_string(),
                        font_family: self.font_engine.default_family(),
                        font_size_mm: 16.0,
                        bold: false,
                        italic: false,
                        align: vector_core::TextAlign::Center,
                        line_height: 1.2,
                        letter_spacing_mm: 0.0,
                        frame_width_mm: None,
                        on_path: None,
                    }),
                    page.width_mm * 0.5,
                    page.height_mm * 0.5,
                );
                obj.style.fill = Some(FillStyle::Solid(Color::BLACK));
                obj.style.stroke = None;
                let id = obj.id;
                let prev = self.doc.clone();
                self.doc.active_layer_mut().objects.push(obj);
                self.history.push_snapshot("Insert Glyph", prev);
                self.selected_ids = vec![id];
            }
            self.status_message = format!("Inserted glyph '{}'", sym);
        }
    }

    fn draw_rename_page_dialog(&mut self, ctx: &egui::Context) {
        let Some((idx, mut name)) = self.rename_page_dialog.clone() else {
            return;
        };
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.rename_page_dialog = None;
            return;
        }
        let mut keep = true;
        let mut commit = false;
        let mut cancel = false;
        egui::Window::new("Rename Page")
            .open(&mut keep)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                let resp = ui.text_edit_singleline(&mut name);
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    commit = true;
                }
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        commit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if commit {
            if idx < self.doc.pages.len() && !name.trim().is_empty() {
                let prev = self.doc.clone();
                self.doc.pages[idx].name = name.trim().to_string();
                self.history.push_snapshot("Rename Page", prev);
            }
            self.rename_page_dialog = None;
        } else if !keep || cancel {
            self.rename_page_dialog = None;
        } else {
            self.rename_page_dialog = Some((idx, name));
        }
    }

    fn create_symmetry_for_selected(&mut self, mode: vector_core::SymmetryMode) {
        if self.selected_ids.len() != 1 {
            return;
        }
        let id = self.selected_ids[0];
        let Some(obj) = self.doc.find_object(id).cloned() else {
            return;
        };
        let sym = vector_core::create_symmetry_group(&obj, mode, 2.0);
        let sid = sym.id;
        let prev = self.doc.clone();
        for layer in &mut self.doc.active_page_mut().layers {
            if let Some(pos) = layer.objects.iter().position(|o| o.id == id) {
                layer.objects[pos] = sym;
                break;
            }
        }
        self.history.push_snapshot("Create Symmetry", prev);
        self.selected_ids = vec![sid];
        self.status_message = "Created symmetrical group".to_string();
    }

    fn copy_selection_as_png_to_clipboard(&mut self) {
        let selected_doc = if !self.selected_ids.is_empty() {
            build_selected_only_document(&self.doc, &self.selected_ids, &self.font_engine, 2.0)
        } else {
            None
        };
        let target_doc = selected_doc.as_ref().unwrap_or(&self.doc);
        let transparent = selected_doc.is_some();
        match export_png_bytes(target_doc, &self.font_engine, 150.0, transparent) {
            Ok(bytes) => {
                let tmp = std::env::temp_dir().join("vector_dekorin_clip.png");
                if let Err(e) = std::fs::write(&tmp, &bytes) {
                    self.status_message = format!("Clipboard temp write failed: {}", e);
                    return;
                }
                #[cfg(target_os = "macos")]
                let ok = std::process::Command::new("osascript")
                    .arg("-e")
                    .arg(format!(
                        "set the clipboard to (read (POSIX file \"{}\") as «class PNGf»)",
                        tmp.display()
                    ))
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                #[cfg(target_os = "windows")]
                let ok = std::process::Command::new("powershell")
                    .args([
                        "-NoProfile",
                        "-Command",
                        &format!(
                            "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.Clipboard]::SetImage([System.Drawing.Image]::FromFile('{}'))",
                            tmp.display()
                        ),
                    ])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                let ok = false;

                if ok {
                    self.status_message = "Copied PNG image to system clipboard!".to_string();
                } else {
                    self.status_message =
                        format!("Saved clipboard PNG at {} (OS clipboard unavailable)", tmp.display());
                }
            }
            Err(e) => {
                self.status_message = format!("Copy PNG failed: {}", e);
            }
        }
    }
}

fn load_custom_palette() -> Vec<(String, Color)> {
    let p = app_data_dir().join("custom_palette.json");
    if let Ok(raw) = std::fs::read_to_string(p) {
        if let Ok(list) = serde_json::from_str::<Vec<(String, Color)>>(&raw) {
            if !list.is_empty() {
                return list;
            }
        }
    }
    vec![
        ("Dekorin Green".to_string(), Color::rgb(46, 125, 50)),
        ("Dekorin Gold".to_string(), Color::rgb(255, 193, 7)),
        ("Dekorin Navy".to_string(), Color::rgb(21, 52, 98)),
        ("Promo Red".to_string(), Color::rgb(229, 57, 53)),
        ("Warm Cream".to_string(), Color::rgb(248, 243, 230)),
        ("Charcoal".to_string(), Color::rgb(38, 42, 48)),
    ]
}

fn save_custom_palette(list: &[(String, Color)]) {
    if let Ok(json) = serde_json::to_string_pretty(list) {
        let _ = std::fs::write(app_data_dir().join("custom_palette.json"), json);
    }
}

impl VectorDekorinApp {
    fn convert_selected_outline_to_object(&mut self) {
        if self.selected_ids.is_empty() {
            return;
        }
        let prev = self.doc.clone();
        let mut new_ids: Vec<Uuid> = Vec::new();
        for &id in &self.selected_ids {
            if let Some(obj) = self.doc.find_object(id).cloned() {
                if let Some(converted) =
                    vector_core::convert_outline_to_object(&obj, &self.font_engine)
                {
                    let nid = converted.id;
                    self.doc.active_layer_mut().objects.push(converted);
                    new_ids.push(nid);
                }
            }
        }
        if !new_ids.is_empty() {
            self.history.push_snapshot("Convert Outline to Object", prev);
            self.selected_ids = new_ids;
            self.status_message = "Converted outline(s) to filled curve object(s)".to_string();
        } else {
            self.status_message = "Selected object has no outline to convert".to_string();
        }
    }

    fn join_selected_open_curves(&mut self) {
        let objs: Vec<vector_core::VectorObject> = self
            .selected_ids
            .iter()
            .filter_map(|&id| self.doc.find_object(id).cloned())
            .collect();
        if let Some(joined) = vector_core::join_open_curves(&objs, 2.0) {
            let jid = joined.id;
            let prev = self.doc.clone();
            for layer in &mut self.doc.active_page_mut().layers {
                layer.objects.retain(|o| !self.selected_ids.contains(&o.id));
            }
            self.doc.active_layer_mut().objects.push(joined);
            self.history.push_snapshot("Join Open Curves", prev);
            self.selected_ids = vec![jid];
            self.status_message = "Joined open curve segments into one path".to_string();
        } else {
            self.status_message = "No matching open curve endpoints within 2 mm".to_string();
        }
    }

    fn collect_for_output(&mut self) {
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let safe_name: String = self
            .doc
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .collect();
        let pkg_dir = folder.join(format!("{}_print_package", safe_name));
        let _ = std::fs::create_dir_all(&pkg_dir);

        if let Ok(json) = self.doc.to_vdek_json() {
            let _ = std::fs::write(pkg_dir.join(format!("{}.vdek", safe_name)), json);
        }
        let pdf = export_pdf_with_options(&self.doc, &self.font_engine, true, 3.0, true);
        let _ = std::fs::write(pkg_dir.join(format!("{}_print_cmyk.pdf", safe_name)), pdf);

        let eps = vector_core::export_eps(&self.doc, &self.font_engine);
        let _ = std::fs::write(pkg_dir.join(format!("{}.eps", safe_name)), eps);

        let report = vector_core::analyze_document_preflight(&self.doc);
        let mut txt = format!(
            "Vector Dekorin - Collect for Output Report\nDocument: {}\nPages: {}\nLayers: {}\nObjects: {} (Curves: {}, Text: {}, Bitmaps: {})\nFonts: {}\n\nWarnings:\n",
            self.doc.name,
            report.page_count,
            report.layer_count,
            report.total_objects,
            report.curve_count,
            report.text_count,
            report.bitmap_count,
            if report.fonts_used.is_empty() {
                "None (all curves)".to_string()
            } else {
                report.fonts_used.join(", ")
            }
        );
        if report.warnings.is_empty() {
            txt.push_str("  - OK: No preflight warnings.\n");
        } else {
            for w in &report.warnings {
                txt.push_str(&format!("  - {}\n", w));
            }
        }
        let _ = std::fs::write(pkg_dir.join(format!("{}_preflight.txt", safe_name)), txt);

        self.status_message = format!("Collected print package to {}", pkg_dir.display());
    }

    fn draw_imposition_dialog(&mut self, ctx: &egui::Context) {
        if !self.imposition.open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.imposition.open = false;
            return;
        }
        let mut open = self.imposition.open;
        let mut do_generate = false;
        let preview_info = vector_core::build_imposition_sheet(
            &self.doc,
            self.imposition.sheet_w_mm,
            self.imposition.sheet_h_mm,
            self.imposition.gutter_mm,
            self.imposition.margin_mm,
            false,
            &self.selected_ids,
            &self.font_engine,
        )
        .map(|(_, c, r, t)| (c, r, t));

        egui::Window::new("Imposition / Auto N-Up Print Sheet")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(390.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(egui::RichText::new("Sheet Size Preset:").strong());
                ui.horizontal_wrapped(|ui| {
                    for (name, w, h) in [
                        ("A3+ (329x483)", 329.0, 483.0),
                        ("A3 (297x420)", 297.0, 420.0),
                        ("A4 (210x297)", 210.0, 297.0),
                        ("F4 (215x330)", 215.0, 330.0),
                    ] {
                        if ui.small_button(name).clicked() {
                            self.imposition.sheet_w_mm = w;
                            self.imposition.sheet_h_mm = h;
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Sheet:");
                    ui.add(egui::DragValue::new(&mut self.imposition.sheet_w_mm).range(50.0..=2000.0).prefix("W: ").suffix(" mm"));
                    ui.add(egui::DragValue::new(&mut self.imposition.sheet_h_mm).range(50.0..=2000.0).prefix("H: ").suffix(" mm"));
                });
                ui.horizontal(|ui| {
                    ui.label("Gutter:");
                    ui.add(egui::DragValue::new(&mut self.imposition.gutter_mm).speed(0.5).range(0.0..=30.0).suffix(" mm"));
                    ui.label("Margin:");
                    ui.add(egui::DragValue::new(&mut self.imposition.margin_mm).speed(0.5).range(0.0..=30.0).suffix(" mm"));
                });
                ui.checkbox(&mut self.imposition.add_cut_marks, "Include Cut / Trim Marks Layer");
                ui.separator();
                if let Some((cols, rows, total)) = preview_info {
                    ui.label(
                        egui::RichText::new(format!(
                            "Fits: {} x {} = {} pcs per sheet",
                            cols, rows, total
                        ))
                        .strong()
                        .color(Color32::from_rgb(102, 187, 106)),
                    );
                } else {
                    ui.label(egui::RichText::new("No objects on page to impose.").weak());
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(preview_info.is_some(), egui::Button::new("Generate Sheet (New Tab)"))
                        .clicked()
                    {
                        do_generate = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.imposition.open = false;
                    }
                });
            });

        self.imposition.open = open;
        if do_generate {
            if let Some((sheet, cols, rows, total)) = vector_core::build_imposition_sheet(
                &self.doc,
                self.imposition.sheet_w_mm,
                self.imposition.sheet_h_mm,
                self.imposition.gutter_mm,
                self.imposition.margin_mm,
                self.imposition.add_cut_marks,
                &self.selected_ids,
                &self.font_engine,
            ) {
                self.open_in_new_tab(
                    sheet,
                    None,
                    format!("Generated N-Up sheet: {}x{} = {} pcs", cols, rows, total),
                );
            }
            self.imposition.open = false;
        }
    }
}

impl eframe::App for VectorDekorinApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.initialized_theme {
            apply_workspace_theme(ctx, self.workspace_theme);
            self.initialized_theme = true;
        }

        self.maybe_autosave();

        let modal_open = self.print_dialog.open
            || self.export_dialog.open
            || self.show_recovery_prompt
            || self.welcome_screen.open
            || self.find_replace_color.open
            || self.outline_pen.open
            || self.insert_code.open
            || self.copy_props.open
            || self.shortcuts_dialog_open
            || self.print_merge.open
            || self.find_replace_text.open
            || self.preflight_dialog_open
            || self.glyphs_dialog_open
            || self.rename_page_dialog.is_some()
            || self.imposition.open;
        if !modal_open {
            self.handle_shortcuts(ctx);
        }
        self.draw_menu_and_toolbars(ctx);
        self.draw_toolbox(ctx);
        self.draw_color_palette(ctx);
        self.draw_dockers(ctx);
        self.draw_bottom_bars(ctx);
        self.draw_document_tabs(ctx);

        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                if modal_open {
                    ui.disable();
                }
                self.canvas.show(
                    ui,
                    &mut self.doc,
                    &mut self.history,
                    &mut self.selected_ids,
                    &mut self.active_tool,
                    &self.font_engine,
                );
            });

        // Consume pending PowerClip edit requests from canvas double-click or Object Properties docker
        if let Some(cid) = self
            .canvas
            .pending_enter_powerclip
            .take()
            .or_else(|| self.transform_state.pending_enter_powerclip.take())
        {
            self.enter_powerclip_edit(cid);
        }

        // Draw modals & canvas context menu AFTER CentralPanel so they always receive clicks cleanly on top
        self.draw_powerclip_edit_bar(ctx);
        self.draw_context_menu(ctx);
        self.draw_toolbox_flyout(ctx);
        self.draw_export_dialog(ctx);
        self.draw_recovery_dialog(ctx);
        self.draw_find_replace_color_dialog(ctx);
        self.draw_outline_pen_dialog(ctx);
        self.draw_insert_code_dialog(ctx);
        self.draw_copy_props_dialog(ctx);
        self.draw_shortcuts_dialog(ctx);
        self.draw_print_merge_dialog(ctx);
        self.draw_find_replace_text_dialog(ctx);
        self.draw_preflight_dialog(ctx);
        self.draw_glyphs_dialog(ctx);
        self.draw_rename_page_dialog(ctx);
        self.draw_imposition_dialog(ctx);
        match self
            .welcome_screen
            .show(ctx, &self.recent_files, autosave_path().exists())
        {
            WelcomeAction::None => {}
            WelcomeAction::CreateNew {
                name,
                width_mm,
                height_mm,
            } => {
                self.new_document_with_size(name, width_mm, height_mm);
            }
            WelcomeAction::OpenDialog => {
                self.open_document();
            }
            WelcomeAction::OpenRecent(path) => {
                self.open_path(path);
            }
            WelcomeAction::ImportAsset => {
                self.import_asset();
            }
            WelcomeAction::RecoverAutosave => {
                self.recover_autosave();
            }
            WelcomeAction::DiscardAutosave => {
                let _ = std::fs::remove_file(autosave_path());
            }
        }
        self.print_dialog
            .show(ctx, &self.doc, &self.font_engine, &mut self.status_message);
    }
}
