use kurbo::{Affine, Rect};
use pdf_writer::{Content, Pdf, Rect as PdfRect, Ref};

use crate::document::Document;
use crate::io::write_pdf_object;
use crate::text::FontEngine;

const MM_TO_PT: f32 = 72.0 / 25.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaperSize {
    A4,
    F4,
    Letter,
    A3,
}

impl PaperSize {
    pub fn label(self) -> &'static str {
        match self {
            PaperSize::A4 => "A4 (210 × 297 mm)",
            PaperSize::F4 => "F4 / Folio (215 × 330 mm)",
            PaperSize::Letter => "Letter (216 × 279 mm)",
            PaperSize::A3 => "A3 (297 × 420 mm)",
        }
    }

    pub fn portrait_mm(self) -> (f64, f64) {
        match self {
            PaperSize::A4 => (210.0, 297.0),
            PaperSize::F4 => (215.0, 330.0),
            PaperSize::Letter => (215.9, 279.4),
            PaperSize::A3 => (297.0, 420.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintPosition {
    TopLeft,
    Center,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl PrintPosition {
    pub fn label(self) -> &'static str {
        match self {
            PrintPosition::TopLeft => "Top-Left Corner",
            PrintPosition::Center => "Center of Page",
            PrintPosition::TopRight => "Top-Right Corner",
            PrintPosition::BottomLeft => "Bottom-Left Corner",
            PrintPosition::BottomRight => "Bottom-Right Corner",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintArea {
    AllObjects,
    CurrentPage,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageMargins {
    pub top_mm: f64,
    pub bottom_mm: f64,
    pub left_mm: f64,
    pub right_mm: f64,
}

impl PageMargins {
    pub const fn uniform(mm: f64) -> Self {
        Self {
            top_mm: mm,
            bottom_mm: mm,
            left_mm: mm,
            right_mm: mm,
        }
    }
    pub const NONE: Self = Self::uniform(0.0);
    pub const NARROW: Self = Self::uniform(5.0);
    pub const NORMAL: Self = Self::uniform(10.0);
    pub const WIDE: Self = Self::uniform(20.0);
}

#[derive(Debug, Clone)]
pub struct PrintSettings {
    pub area: PrintArea,
    pub paper: PaperSize,
    pub orientation: Orientation,
    pub position: PrintPosition,
    pub margins: PageMargins,
    pub tile_pages: bool,
    pub tile_overlap_mm: f64,
    pub tile_marks: bool,
    pub use_cmyk: bool,
    pub copies: u32,
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            area: PrintArea::AllObjects,
            paper: PaperSize::A4,
            orientation: Orientation::Portrait,
            position: PrintPosition::TopLeft,
            margins: PageMargins::NARROW,
            tile_pages: true,
            tile_overlap_mm: 5.0,
            tile_marks: true,
            use_cmyk: false,
            copies: 1,
        }
    }
}

impl PrintSettings {
    pub fn source_bounds_mm(&self, doc: &Document, fonts: &FontEngine) -> Rect {
        let page = doc.active_page();
        let page_rect = Rect::new(0.0, 0.0, page.width_mm, page.height_mm);
        match self.area {
            PrintArea::CurrentPage => page_rect,
            PrintArea::AllObjects => {
                let mut union: Option<Rect> = None;
                for obj in doc.all_objects_iter() {
                    let b = fonts.object_world_bounds(obj);
                    if !b.is_zero_area() {
                        union = Some(match union {
                            Some(u) => u.union(b),
                            None => b,
                        });
                    }
                }
                union
                    .map(|u| u.inflate(2.0, 2.0))
                    .unwrap_or(page_rect)
            }
        }
    }

    pub fn sheet_size_mm(&self) -> (f64, f64) {
        let (w, h) = self.paper.portrait_mm();
        match self.orientation {
            Orientation::Portrait => (w, h),
            Orientation::Landscape => (h, w),
        }
    }

    pub fn compute_layout(&self, doc_w_mm: f64, doc_h_mm: f64) -> TileLayout {
        let (sheet_w, sheet_h) = self.sheet_size_mm();
        let m = self.margins;
        let print_w = (sheet_w - m.left_mm - m.right_mm).max(20.0);
        let print_h = (sheet_h - m.top_mm - m.bottom_mm).max(20.0);

        let overlap = if self.tile_pages {
            self.tile_overlap_mm.clamp(0.0, print_w.min(print_h) * 0.25)
        } else {
            0.0
        };
        let step_x = (print_w - overlap).max(10.0);
        let step_y = (print_h - overlap).max(10.0);

        let (cols, rows) = if !self.tile_pages {
            (1usize, 1usize)
        } else {
            let c = if doc_w_mm <= print_w + 0.1 {
                1
            } else {
                ((doc_w_mm - overlap) / step_x).ceil().max(1.0) as usize
            };
            let r = if doc_h_mm <= print_h + 0.1 {
                1
            } else {
                ((doc_h_mm - overlap) / step_y).ceil().max(1.0) as usize
            };
            (c.min(20), r.min(20))
        };

        let total_w = print_w + (cols.saturating_sub(1)) as f64 * step_x;
        let total_h = print_h + (rows.saturating_sub(1)) as f64 * step_y;

        let (doc_origin_x, doc_origin_y) = match self.position {
            PrintPosition::TopLeft => (0.0, 0.0),
            PrintPosition::Center => ((total_w - doc_w_mm) / 2.0, (total_h - doc_h_mm) / 2.0),
            PrintPosition::TopRight => (total_w - doc_w_mm, 0.0),
            PrintPosition::BottomLeft => (0.0, total_h - doc_h_mm),
            PrintPosition::BottomRight => (total_w - doc_w_mm, total_h - doc_h_mm),
        };

        TileLayout {
            sheet_w_mm: sheet_w,
            sheet_h_mm: sheet_h,
            print_w_mm: print_w,
            print_h_mm: print_h,
            margins: m,
            step_x_mm: step_x,
            step_y_mm: step_y,
            overlap_mm: overlap,
            cols,
            rows,
            total_w_mm: total_w,
            total_h_mm: total_h,
            doc_origin_x_mm: doc_origin_x,
            doc_origin_y_mm: doc_origin_y,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TileLayout {
    pub sheet_w_mm: f64,
    pub sheet_h_mm: f64,
    pub print_w_mm: f64,
    pub print_h_mm: f64,
    pub margins: PageMargins,
    pub step_x_mm: f64,
    pub step_y_mm: f64,
    pub overlap_mm: f64,
    pub cols: usize,
    pub rows: usize,
    pub total_w_mm: f64,
    pub total_h_mm: f64,
    pub doc_origin_x_mm: f64,
    pub doc_origin_y_mm: f64,
}

impl TileLayout {
    pub fn total_sheets(&self) -> usize {
        self.cols * self.rows
    }
}

/// Generates a multi-page print-ready PDF split across tiled sheets according to `PrintSettings`.
pub fn export_tiled_pdf(doc: &Document, fonts: &FontEngine, settings: &PrintSettings) -> Vec<u8> {
    let src = settings.source_bounds_mm(doc, fonts);
    let layout = settings.compute_layout(src.width(), src.height());
    let w_pt = layout.sheet_w_mm as f32 * MM_TO_PT;
    let h_pt = layout.sheet_h_mm as f32 * MM_TO_PT;

    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);

    let total_tiles = layout.total_sheets();
    let mut page_ids = Vec::with_capacity(total_tiles);
    let mut content_ids = Vec::with_capacity(total_tiles);
    for i in 0..total_tiles {
        let base = 3 + (i as i32) * 2;
        page_ids.push(Ref::new(base));
        content_ids.push(Ref::new(base + 1));
    }

    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(total_tiles as i32);

    let mut tile_idx = 0usize;
    for row in 0..layout.rows {
        for col in 0..layout.cols {
            let page_id = page_ids[tile_idx];
            let content_id = content_ids[tile_idx];
            tile_idx += 1;

            pdf.page(page_id)
                .parent(page_tree_id)
                .media_box(PdfRect::new(0.0, 0.0, w_pt, h_pt))
                .contents(content_id);

            let tile_x = col as f64 * layout.step_x_mm;
            let tile_y = row as f64 * layout.step_y_mm;
            let shift = Affine::translate((
                layout.margins.left_mm + layout.doc_origin_x_mm - src.x0 - tile_x,
                layout.margins.top_mm + layout.doc_origin_y_mm - src.y0 - tile_y,
            ));

            let mut content = Content::new();
            // Clip artwork cleanly to the printable area inside the page margins
            content.save_state();
            let clip_x = layout.margins.left_mm as f32 * MM_TO_PT;
            let clip_y = layout.margins.bottom_mm as f32 * MM_TO_PT;
            let clip_w = layout.print_w_mm as f32 * MM_TO_PT;
            let clip_h = layout.print_h_mm as f32 * MM_TO_PT;
            content.rect(clip_x, clip_y, clip_w, clip_h);
            content.clip_nonzero();
            content.end_path();

            for obj in doc.all_objects_iter() {
                write_pdf_object(
                    obj,
                    shift,
                    layout.sheet_h_mm,
                    fonts,
                    settings.use_cmyk,
                    &mut content,
                );
            }
            content.restore_state();

            // Draw CorelDRAW-style tile alignment marks at the 4 corners of the printable margin box
            if settings.tile_marks && total_tiles > 1 {
                draw_tile_marks(&mut content, &layout);
            }

            pdf.stream(content_id, &content.finish());
        }
    }

    pdf.finish()
}

fn draw_tile_marks(content: &mut Content, layout: &TileLayout) {
    let x0 = layout.margins.left_mm.max(3.0) as f32 * MM_TO_PT;
    let x1 = (layout.sheet_w_mm - layout.margins.right_mm.max(3.0)) as f32 * MM_TO_PT;
    let y0 = layout.margins.bottom_mm.max(3.0) as f32 * MM_TO_PT;
    let y1 = (layout.sheet_h_mm - layout.margins.top_mm.max(3.0)) as f32 * MM_TO_PT;
    let len = 3.5 * MM_TO_PT;

    content.set_stroke_rgb(0.4, 0.4, 0.4);
    content.set_line_width(0.4);

    for (cx, cy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
        content.move_to(cx - len, cy);
        content.line_to(cx + len, cy);
        content.move_to(cx, cy - len);
        content.line_to(cx, cy + len);
        content.stroke();
    }
}
