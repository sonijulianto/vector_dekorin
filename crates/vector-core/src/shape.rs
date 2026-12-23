use kurbo::{Affine, BezPath, Ellipse, ParamCurveNearest, Point, Rect, RoundedRect, Shape};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::color::Color;
use crate::envelope::EnvelopeData;
use crate::path::VectorPath;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FountainKind {
    Linear,
    Radial,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorStop {
    /// Position along the gradient in `0.0..=1.0`.
    pub offset: f32,
    pub color: Color,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FountainFill {
    pub kind: FountainKind,
    pub start_color: Color,
    pub end_color: Color,
    pub angle_deg: f64,
    /// Optional local-space start/end points set by Interactive Fill (G).
    #[serde(default)]
    pub start_pt: Option<[f64; 2]>,
    #[serde(default)]
    pub end_pt: Option<[f64; 2]>,
    /// Multi-stop gradient entries. If fewer than 2 entries, falls back to start_color -> end_color.
    #[serde(default)]
    pub stops: Vec<ColorStop>,
}

impl FountainFill {
    pub fn effective_stops(&self) -> Vec<ColorStop> {
        if self.stops.len() >= 2 {
            let mut s = self.stops.clone();
            s.sort_by(|a, b| a.offset.partial_cmp(&b.offset).unwrap_or(std::cmp::Ordering::Equal));
            s
        } else {
            vec![
                ColorStop {
                    offset: 0.0,
                    color: self.start_color,
                },
                ColorStop {
                    offset: 1.0,
                    color: self.end_color,
                },
            ]
        }
    }

    pub fn ensure_stops(&mut self) {
        if self.stops.len() < 2 {
            self.stops = self.effective_stops();
        }
        self.stops.sort_by(|a, b| {
            a.offset
                .partial_cmp(&b.offset)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(first) = self.stops.first() {
            self.start_color = first.color;
        }
        if let Some(last) = self.stops.last() {
            self.end_color = last.color;
        }
    }

    pub fn sample_color(&self, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let stops = self.effective_stops();
        if t <= stops[0].offset {
            return stops[0].color;
        }
        for pair in stops.windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            if t <= b.offset {
                let span = (b.offset - a.offset).max(1e-5);
                let u = ((t - a.offset) / span).clamp(0.0, 1.0);
                let lerp = |x: u8, y: u8| -> u8 {
                    (x as f32 + (y as f32 - x as f32) * u).round() as u8
                };
                return Color::rgba(
                    lerp(a.color.r, b.color.r),
                    lerp(a.color.g, b.color.g),
                    lerp(a.color.b, b.color.b),
                    lerp(a.color.a, b.color.a),
                );
            }
        }
        stops.last().map(|s| s.color).unwrap_or(self.end_color)
    }

    pub fn reverse(&mut self) {
        self.ensure_stops();
        for s in &mut self.stops {
            s.offset = (1.0 - s.offset).clamp(0.0, 1.0);
        }
        self.ensure_stops();
    }

    pub fn effective_endpoints(&self, local_bounds: Rect) -> (Point, Point) {
        if let (Some(sp), Some(ep)) = (self.start_pt, self.end_pt) {
            return (Point::new(sp[0], sp[1]), Point::new(ep[0], ep[1]));
        }
        let cx = (local_bounds.x0 + local_bounds.x1) / 2.0;
        let cy = (local_bounds.y0 + local_bounds.y1) / 2.0;
        let rx = (local_bounds.width() / 2.0).max(1.0);
        let ry = (local_bounds.height() / 2.0).max(1.0);
        match self.kind {
            FountainKind::Linear => {
                let rad = self.angle_deg.to_radians();
                let dx = rad.cos() * rx;
                let dy = rad.sin() * ry;
                (Point::new(cx - dx, cy - dy), Point::new(cx + dx, cy + dy))
            }
            FountainKind::Radial => (Point::new(cx, cy), Point::new(cx + rx.max(ry), cy)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatternKind {
    DiagonalHatch,
    CrossHatch,
    PolkaDots,
    Checkerboard,
    Grid,
    HorizontalStripes,
}

impl PatternKind {
    pub fn label(self) -> &'static str {
        match self {
            PatternKind::DiagonalHatch => "Diagonal Hatch",
            PatternKind::CrossHatch => "Cross Hatch",
            PatternKind::PolkaDots => "Polka Dots",
            PatternKind::Checkerboard => "Checkerboard",
            PatternKind::Grid => "Grid",
            PatternKind::HorizontalStripes => "Horizontal Stripes",
        }
    }

    pub const ALL: [PatternKind; 6] = [
        PatternKind::DiagonalHatch,
        PatternKind::CrossHatch,
        PatternKind::PolkaDots,
        PatternKind::Checkerboard,
        PatternKind::Grid,
        PatternKind::HorizontalStripes,
    ];
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatternFill {
    pub kind: PatternKind,
    pub foreground: Color,
    pub background: Color,
    /// Tile size in millimeters.
    pub scale_mm: f64,
    /// Pattern rotation in degrees.
    pub angle_deg: f64,
    /// Relative line/dot weight (0.08..=0.45).
    #[serde(default = "default_pattern_weight")]
    pub line_weight: f64,
}

fn default_pattern_weight() -> f64 {
    0.22
}

impl Default for PatternFill {
    fn default() -> Self {
        Self {
            kind: PatternKind::DiagonalHatch,
            foreground: Color::rgb(0, 114, 188),
            background: Color::WHITE,
            scale_mm: 6.0,
            angle_deg: 0.0,
            line_weight: 0.22,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshFill {
    pub top_left: Color,
    pub top_right: Color,
    pub bottom_left: Color,
    pub bottom_right: Color,
}

impl Default for MeshFill {
    fn default() -> Self {
        Self {
            top_left: Color::rgb(0, 174, 239),
            top_right: Color::rgb(123, 31, 162),
            bottom_left: Color::rgb(255, 193, 7),
            bottom_right: Color::rgb(233, 30, 99),
        }
    }
}

impl MeshFill {
    /// Bilinearly interpolates the 4 corner colors at normalized `(u, v)` in `0.0..=1.0`.
    pub fn sample(&self, u: f32, v: f32) -> Color {
        let u = u.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let bilerp = |tl: u8, tr: u8, bl: u8, br: u8| -> u8 {
            let top = tl as f32 + (tr as f32 - tl as f32) * u;
            let bot = bl as f32 + (br as f32 - bl as f32) * u;
            (top + (bot - top) * v).round().clamp(0.0, 255.0) as u8
        };
        Color::rgba(
            bilerp(self.top_left.r, self.top_right.r, self.bottom_left.r, self.bottom_right.r),
            bilerp(self.top_left.g, self.top_right.g, self.bottom_left.g, self.bottom_right.g),
            bilerp(self.top_left.b, self.top_right.b, self.bottom_left.b, self.bottom_right.b),
            bilerp(self.top_left.a, self.top_right.a, self.bottom_left.a, self.bottom_right.a),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FillStyle {
    Solid(Color),
    Fountain(FountainFill),
    Pattern(PatternFill),
    Mesh(MeshFill),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContourDirection {
    Outside,
    Inside,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContourCorner {
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContourEffect {
    pub direction: ContourDirection,
    pub corner: ContourCorner,
    pub steps: usize,
    pub offset_mm: f64,
    pub fill_color: Color,
    pub outline_color: Option<Color>,
    pub outline_width_mm: f64,
}

impl Default for ContourEffect {
    fn default() -> Self {
        Self {
            direction: ContourDirection::Outside,
            corner: ContourCorner::Round,
            steps: 1,
            offset_mm: 3.0,
            fill_color: Color::WHITE,
            outline_color: Some(Color::BLACK),
            outline_width_mm: 0.35,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropShadow {
    pub color: Color,
    pub offset_x_mm: f64,
    pub offset_y_mm: f64,
    pub blur_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextOnPath {
    pub path: VectorPath,
    /// Perpendicular distance from the path in mm.
    pub distance_mm: f64,
    /// Starting offset along path (0.0..=1.0).
    pub offset_ratio: f64,
    /// Reverse path direction for bottom-of-circle / mirrored placement.
    pub flip_side: bool,
    /// Extra tracking / letter spacing in mm.
    #[serde(default)]
    pub letter_spacing_mm: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

fn default_line_height() -> f64 {
    1.2
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextData {
    pub content: String,
    pub font_family: String,
    pub font_size_mm: f64,
    pub bold: bool,
    pub italic: bool,
    #[serde(default)]
    pub align: TextAlign,
    #[serde(default = "default_line_height")]
    pub line_height: f64,
    #[serde(default)]
    pub letter_spacing_mm: f64,
    /// When `Some(w)`, enables CorelDRAW Paragraph Text word-wrapping to `w` mm width.
    #[serde(default)]
    pub frame_width_mm: Option<f64>,
    #[serde(default)]
    pub on_path: Option<TextOnPath>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BitmapData {
    pub width_px: u32,
    pub height_px: u32,
    pub width_mm: f64,
    pub height_mm: f64,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum CornerStyle {
    #[default]
    Round,
    Scalloped,
    Chamfered,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum EllipseMode {
    #[default]
    Full,
    Pie,
    Arc,
}

fn default_end_angle_deg() -> f64 {
    360.0
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ShapeKind {
    Rectangle {
        width: f64,
        height: f64,
        corner_radius: f64,
        #[serde(default)]
        corner_style: CornerStyle,
    },
    Ellipse {
        width: f64,
        height: f64,
        #[serde(default)]
        start_angle_deg: f64,
        #[serde(default = "default_end_angle_deg")]
        end_angle_deg: f64,
        #[serde(default)]
        mode: EllipseMode,
    },
    Polygon {
        width: f64,
        height: f64,
        sides: u32,
        /// 1.0 = regular polygon; < 1.0 (e.g. 0.45) = star.
        inner_ratio: f64,
    },
    Path(VectorPath),
    Group(Vec<VectorObject>),
    Text(TextData),
    Bitmap(BitmapData),
}

impl ShapeKind {
    pub fn rect(width: f64, height: f64) -> Self {
        Self::Rectangle {
            width,
            height,
            corner_radius: 0.0,
            corner_style: CornerStyle::Round,
        }
    }

    pub fn ellipse(width: f64, height: f64) -> Self {
        Self::Ellipse {
            width,
            height,
            start_angle_deg: 0.0,
            end_angle_deg: 360.0,
            mode: EllipseMode::Full,
        }
    }

    /// Returns the local-space path centered around (0, 0).
    pub fn to_local_path(&self) -> BezPath {
        match self {
            ShapeKind::Rectangle {
                width,
                height,
                corner_radius,
                corner_style,
            } => {
                let hw = width.abs() / 2.0;
                let hh = height.abs() / 2.0;
                let rect = Rect::new(-hw, -hh, hw, hh);
                if *corner_radius > 0.001 {
                    let r = corner_radius.min(hw).min(hh);
                    match corner_style {
                        CornerStyle::Round => RoundedRect::from_rect(rect, r).to_path(0.1),
                        CornerStyle::Chamfered => {
                            let mut bp = BezPath::new();
                            bp.move_to((-hw + r, -hh));
                            bp.line_to((hw - r, -hh));
                            bp.line_to((hw, -hh + r));
                            bp.line_to((hw, hh - r));
                            bp.line_to((hw - r, hh));
                            bp.line_to((-hw + r, hh));
                            bp.line_to((-hw, hh - r));
                            bp.line_to((-hw, -hh + r));
                            bp.close_path();
                            bp
                        }
                        CornerStyle::Scalloped => {
                            let k = 0.5522847498 * r;
                            let mut bp = BezPath::new();
                            bp.move_to((-hw + r, -hh));
                            bp.line_to((hw - r, -hh));
                            bp.curve_to((hw - r, -hh + k), (hw - k, -hh + r), (hw, -hh + r));
                            bp.line_to((hw, hh - r));
                            bp.curve_to((hw - k, hh - r), (hw - r, hh - k), (hw - r, hh));
                            bp.line_to((-hw + r, hh));
                            bp.curve_to((-hw + r, hh - k), (-hw + k, hh - r), (-hw, hh - r));
                            bp.line_to((-hw, -hh + r));
                            bp.curve_to((-hw + k, -hh + r), (-hw + r, -hh + k), (-hw + r, -hh));
                            bp.close_path();
                            bp
                        }
                    }
                } else {
                    rect.to_path(0.1)
                }
            }
            ShapeKind::Ellipse {
                width,
                height,
                start_angle_deg,
                end_angle_deg,
                mode,
            } => {
                let rx = (width.abs() / 2.0).max(0.01);
                let ry = (height.abs() / 2.0).max(0.01);
                let sweep_deg = (end_angle_deg - start_angle_deg).rem_euclid(360.0);
                if *mode == EllipseMode::Full || sweep_deg <= 0.01 || sweep_deg >= 359.99 {
                    Ellipse::new(Point::ZERO, (rx, ry), 0.0).to_path(0.1)
                } else {
                    let mut bp = kurbo::Arc::new(
                        Point::ZERO,
                        (rx, ry),
                        start_angle_deg.to_radians(),
                        sweep_deg.to_radians(),
                        0.0,
                    )
                    .to_path(0.1);
                    if *mode == EllipseMode::Pie {
                        bp.line_to(Point::ZERO);
                        bp.close_path();
                    }
                    bp
                }
            }
            ShapeKind::Polygon {
                width,
                height,
                sides,
                inner_ratio,
            } => {
                let n = (*sides).max(3) as usize;
                let rx = (width.abs() / 2.0).max(0.01);
                let ry = (height.abs() / 2.0).max(0.01);
                let ratio = inner_ratio.clamp(0.15, 1.0);
                let is_star = ratio < 0.995;
                let total = if is_star { n * 2 } else { n };
                let mut path = BezPath::new();
                for i in 0..total {
                    let angle = -std::f64::consts::FRAC_PI_2
                        + (i as f64 / total as f64) * std::f64::consts::TAU;
                    let r_scale = if is_star && i % 2 == 1 { ratio } else { 1.0 };
                    let pt = Point::new(angle.cos() * rx * r_scale, angle.sin() * ry * r_scale);
                    if i == 0 {
                        path.move_to(pt);
                    } else {
                        path.line_to(pt);
                    }
                }
                path.close_path();
                path
            }
            ShapeKind::Path(vp) => vp.to_kurbo(),
            ShapeKind::Group(children) => {
                let mut combined = BezPath::new();
                for child in children {
                    combined.extend(child.world_path().elements().iter().copied());
                }
                combined
            }
            ShapeKind::Text(td) => {
                if let Some(ref top) = td.on_path {
                    let pad = td.font_size_mm.max(4.0) + top.distance_mm.abs();
                    top.path.to_kurbo().bounding_box().inflate(pad, pad).to_path(0.1)
                } else {
                    // Approximate bounding box when FontEngine isn't invoked; real glyph path comes from FontEngine
                    let w = (td.content.chars().count().max(1) as f64) * td.font_size_mm * 0.6;
                    let h = td.font_size_mm.max(2.0);
                    Rect::new(-w / 2.0, -h / 2.0, w / 2.0, h / 2.0).to_path(0.1)
                }
            }
            ShapeKind::Bitmap(bd) => {
                let hw = bd.width_mm.abs() / 2.0;
                let hh = bd.height_mm.abs() / 2.0;
                Rect::new(-hw, -hh, hw, hh).to_path(0.1)
            }
        }
    }

    pub fn local_bounds(&self) -> Rect {
        match self {
            ShapeKind::Rectangle { width, height, .. }
            | ShapeKind::Ellipse { width, height, .. }
            | ShapeKind::Polygon { width, height, .. } => {
                let hw = width.abs() / 2.0;
                let hh = height.abs() / 2.0;
                Rect::new(-hw, -hh, hw, hh)
            }
            ShapeKind::Path(vp) => vp.to_kurbo().bounding_box(),
            ShapeKind::Group(_) | ShapeKind::Text(_) | ShapeKind::Bitmap(_) => {
                self.to_local_path().bounding_box()
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ArrowheadStyle {
    #[default]
    None,
    Triangle,
    OpenV,
    Diamond,
    Circle,
}

impl ArrowheadStyle {
    pub fn label(self) -> &'static str {
        match self {
            ArrowheadStyle::None => "None",
            ArrowheadStyle::Triangle => "Triangle",
            ArrowheadStyle::OpenV => "Open V",
            ArrowheadStyle::Diamond => "Diamond",
            ArrowheadStyle::Circle => "Circle",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StrokeStyle {
    pub color: Color,
    pub width_mm: f64,
    /// Dash/gap lengths in mm (empty = solid line). E.g. `[4.0, 2.0]` for dashed, `[0.5, 2.0]` for dotted.
    #[serde(default)]
    pub dash_pattern: Vec<f64>,
    #[serde(default)]
    pub cap: LineCap,
    #[serde(default)]
    pub join: LineJoin,
    /// CorelDRAW "Behind Fill": draws the outline underneath the fill so thick outlines don't eat into thin text.
    #[serde(default)]
    pub behind_fill: bool,
    /// CorelDRAW "Scale with Object": scales stroke thickness proportionally when resizing the object.
    #[serde(default)]
    pub scale_with_object: bool,
    #[serde(default)]
    pub start_arrow: ArrowheadStyle,
    #[serde(default)]
    pub end_arrow: ArrowheadStyle,
}

impl StrokeStyle {
    pub fn solid(color: Color, width_mm: f64) -> Self {
        Self {
            color,
            width_mm,
            dash_pattern: Vec::new(),
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            behind_fill: false,
            scale_with_object: false,
            start_arrow: ArrowheadStyle::None,
            end_arrow: ArrowheadStyle::None,
        }
    }
}

/// Builds a filled arrowhead `BezPath` at `tip` pointing along unit vector `dir`.
pub fn build_arrowhead_path(
    tip: Point,
    dir: (f64, f64),
    stroke_width_mm: f64,
    style: ArrowheadStyle,
) -> Option<BezPath> {
    if style == ArrowheadStyle::None {
        return None;
    }
    let len = (stroke_width_mm.max(0.45) * 4.5).clamp(1.8, 35.0);
    let half_w = len * 0.42;
    let (dx, dy) = dir;
    let (nx, ny) = (-dy, dx);
    let back = Point::new(tip.x - dx * len, tip.y - dy * len);

    let mut bp = BezPath::new();
    match style {
        ArrowheadStyle::None => return None,
        ArrowheadStyle::Triangle => {
            bp.move_to(tip);
            bp.line_to((back.x + nx * half_w, back.y + ny * half_w));
            bp.line_to((back.x - nx * half_w, back.y - ny * half_w));
            bp.close_path();
        }
        ArrowheadStyle::OpenV => {
            let t = (stroke_width_mm * 0.9).max(0.35);
            let inner_tip = Point::new(tip.x - dx * t * 1.5, tip.y - dy * t * 1.5);
            let p1 = Point::new(back.x + nx * half_w, back.y + ny * half_w);
            let p2 = Point::new(back.x - nx * half_w, back.y - ny * half_w);
            let q1 = Point::new(p1.x - dx * t, p1.y - dy * t);
            let q2 = Point::new(p2.x - dx * t, p2.y - dy * t);
            bp.move_to(tip);
            bp.line_to(p1);
            bp.line_to(q1);
            bp.line_to(inner_tip);
            bp.line_to(q2);
            bp.line_to(p2);
            bp.close_path();
        }
        ArrowheadStyle::Diamond => {
            let mid = Point::new(tip.x - dx * len * 0.5, tip.y - dy * len * 0.5);
            bp.move_to(tip);
            bp.line_to((mid.x + nx * half_w * 0.85, mid.y + ny * half_w * 0.85));
            bp.line_to(back);
            bp.line_to((mid.x - nx * half_w * 0.85, mid.y - ny * half_w * 0.85));
            bp.close_path();
        }
        ArrowheadStyle::Circle => {
            let r = len * 0.36;
            let center = Point::new(tip.x - dx * r * 0.4, tip.y - dy * r * 0.4);
            bp = Ellipse::new(center, (r, r), 0.0).to_path(0.1);
        }
    }
    Some(bp)
}

/// Builds combined arrowhead paths for all open subpaths in `local_path`.
pub fn build_stroke_arrowheads(
    local_path: &BezPath,
    stroke: &StrokeStyle,
    effective_width_mm: f64,
) -> Option<BezPath> {
    if stroke.start_arrow == ArrowheadStyle::None && stroke.end_arrow == ArrowheadStyle::None {
        return None;
    }
    let mut subpaths: Vec<(Vec<Point>, bool)> = Vec::new();
    let mut cur: Vec<Point> = Vec::new();
    let mut closed = false;
    kurbo::flatten(local_path.iter(), 0.25, |el| match el {
        kurbo::PathEl::MoveTo(p) => {
            if cur.len() >= 2 {
                subpaths.push((std::mem::take(&mut cur), closed));
            } else {
                cur.clear();
            }
            closed = false;
            cur.push(p);
        }
        kurbo::PathEl::LineTo(p) => {
            if cur.last().map(|&prev| prev.distance(p) > 1e-4).unwrap_or(true) {
                cur.push(p);
            }
        }
        kurbo::PathEl::ClosePath => {
            closed = true;
        }
        _ => {}
    });
    if cur.len() >= 2 {
        subpaths.push((cur, closed));
    }

    let mut combined = BezPath::new();
    for (pts, is_closed) in subpaths {
        if is_closed || pts.len() < 2 {
            continue;
        }
        if stroke.start_arrow != ArrowheadStyle::None {
            let p0 = pts[0];
            let p1 = pts[1];
            let dx = p0.x - p1.x;
            let dy = p0.y - p1.y;
            let mag = dx.hypot(dy).max(1e-6);
            if let Some(ah) =
                build_arrowhead_path(p0, (dx / mag, dy / mag), effective_width_mm, stroke.start_arrow)
            {
                combined.extend(ah.elements().iter().copied());
            }
        }
        if stroke.end_arrow != ArrowheadStyle::None {
            let pn = pts[pts.len() - 1];
            let pm = pts[pts.len() - 2];
            let dx = pn.x - pm.x;
            let dy = pn.y - pm.y;
            let mag = dx.hypot(dy).max(1e-6);
            if let Some(ah) =
                build_arrowhead_path(pn, (dx / mag, dy / mag), effective_width_mm, stroke.end_arrow)
            {
                combined.extend(ah.elements().iter().copied());
            }
        }
    }

    if combined.elements().is_empty() {
        None
    } else {
        Some(combined)
    }
}

fn default_opacity() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FountainTransparency {
    pub kind: FountainKind,
    /// Opacity at start point in `0.0..=1.0` (1.0 = opaque, 0.0 = fully transparent).
    pub start_opacity: f32,
    /// Opacity at end point in `0.0..=1.0`.
    pub end_opacity: f32,
    pub angle_deg: f64,
    #[serde(default)]
    pub start_pt: Option<[f64; 2]>,
    #[serde(default)]
    pub end_pt: Option<[f64; 2]>,
}

impl Default for FountainTransparency {
    fn default() -> Self {
        Self {
            kind: FountainKind::Linear,
            start_opacity: 1.0,
            end_opacity: 0.0,
            angle_deg: 0.0,
            start_pt: None,
            end_pt: None,
        }
    }
}

impl FountainTransparency {
    pub fn effective_endpoints(&self, local_bounds: Rect) -> (Point, Point) {
        if let (Some(sp), Some(ep)) = (self.start_pt, self.end_pt) {
            return (Point::new(sp[0], sp[1]), Point::new(ep[0], ep[1]));
        }
        let cx = (local_bounds.x0 + local_bounds.x1) * 0.5;
        let cy = (local_bounds.y0 + local_bounds.y1) * 0.5;
        let rx = (local_bounds.width() * 0.5).max(1.0);
        let ry = (local_bounds.height() * 0.5).max(1.0);
        match self.kind {
            FountainKind::Linear => {
                let rad = self.angle_deg.to_radians();
                let dx = rad.cos() * rx;
                let dy = rad.sin() * ry;
                (Point::new(cx - dx, cy - dy), Point::new(cx + dx, cy + dy))
            }
            FountainKind::Radial => (Point::new(cx, cy), Point::new(cx + rx.max(ry), cy)),
        }
    }

    pub fn sample_opacity(&self, pt: Point, local_bounds: Rect) -> f32 {
        let (p0, p1) = self.effective_endpoints(local_bounds);
        let t = match self.kind {
            FountainKind::Linear => {
                let dx = p1.x - p0.x;
                let dy = p1.y - p0.y;
                let len2 = (dx * dx + dy * dy).max(1e-6);
                (((pt.x - p0.x) * dx + (pt.y - p0.y) * dy) / len2).clamp(0.0, 1.0)
            }
            FountainKind::Radial => {
                let rad = p0.distance(p1).max(1e-4);
                (p0.distance(pt) / rad).clamp(0.0, 1.0)
            }
        } as f32;
        (self.start_opacity + (self.end_opacity - self.start_opacity) * t).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Style {
    pub fill: Option<FillStyle>,
    pub stroke: Option<StrokeStyle>,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    #[serde(default)]
    pub shadow: Option<DropShadow>,
    #[serde(default)]
    pub transparency: Option<FountainTransparency>,
}

impl Style {
    pub fn solid_color(&self) -> Option<Color> {
        match &self.fill {
            Some(FillStyle::Solid(c)) => Some(*c),
            _ => None,
        }
    }
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: None,
            stroke: Some(StrokeStyle::solid(Color::BLACK, 0.35)), // ~1 pt hairline-ish default in CorelDRAW
            opacity: 1.0,
            shadow: None,
            transparency: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockShadow {
    pub color: Color,
    pub offset_x_mm: f64,
    pub offset_y_mm: f64,
}

impl Default for BlockShadow {
    fn default() -> Self {
        Self {
            color: Color::rgb(28, 30, 36),
            offset_x_mm: 5.0,
            offset_y_mm: 5.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VectorObject {
    pub id: Uuid,
    pub name: String,
    pub shape: ShapeKind,
    /// Affine transform coefficients [a, b, c, d, e, f] mapping local mm -> page mm.
    pub transform: [f64; 6],
    /// Pivot offset in local space relative to object center (0, 0).
    pub pivot_offset: (f64, f64),
    pub style: Style,
    pub visible: bool,
    pub locked: bool,
    #[serde(default)]
    pub powerclip_contents: Vec<VectorObject>,
    #[serde(default)]
    pub contour: Option<ContourEffect>,
    #[serde(default)]
    pub block_shadow: Option<BlockShadow>,
    /// Editable envelope (live grid) attached by the Envelope tool.
    #[serde(default)]
    pub envelope: Option<EnvelopeData>,
}

impl VectorObject {
    pub fn new(name: impl Into<String>, shape: ShapeKind, center_x_mm: f64, center_y_mm: f64) -> Self {
        let affine = Affine::translate((center_x_mm, center_y_mm));
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            shape,
            transform: affine.as_coeffs(),
            pivot_offset: (0.0, 0.0),
            style: Style::default(),
            visible: true,
            locked: false,
            powerclip_contents: Vec::new(),
            contour: None,
            block_shadow: None,
            envelope: None,
        }
    }

    pub fn affine(&self) -> Affine {
        Affine::new(self.transform)
    }

    pub fn set_affine(&mut self, affine: Affine) {
        self.transform = affine.as_coeffs();
    }

    pub fn world_path(&self) -> BezPath {
        let mut path = self.shape.to_local_path();
        path.apply_affine(self.affine());
        path
    }

    /// World-space axis-aligned bounding box.
    pub fn world_bounds(&self) -> Rect {
        self.world_path().bounding_box()
    }

    /// World-space rotation pivot point.
    pub fn world_pivot(&self) -> Point {
        self.affine() * Point::new(self.pivot_offset.0, self.pivot_offset.1)
    }

    /// Center of the object in world space.
    pub fn world_center(&self) -> Point {
        self.affine() * Point::ZERO
    }

    /// Decomposed rotation angle in degrees (counter-clockwise / screen-space angle).
    pub fn rotation_degrees(&self) -> f64 {
        let c = self.transform;
        c[1].atan2(c[0]).to_degrees()
    }

    /// Hit-tests a world-space point against the object's fill or stroke.
    pub fn hit_test(&self, world_pt: Point, tolerance_mm: f64) -> bool {
        if !self.visible {
            return false;
        }
        let inv = self.affine().inverse();
        let local_pt = inv * world_pt;

        if let ShapeKind::Group(children) = &self.shape {
            return children.iter().any(|c| c.hit_test(local_pt, tolerance_mm));
        }

        let path = self.shape.to_local_path();

        if self.style.fill.is_some() && path.contains(local_pt) {
            return true;
        }

        // Check stroke / outline proximity
        let stroke_tol = self
            .style
            .stroke
            .as_ref()
            .map(|s| (s.width_mm / 2.0).max(tolerance_mm))
            .unwrap_or(tolerance_mm);

        let world_path = self.world_path();
        for seg in world_path.segments() {
            let nearest = seg.nearest(world_pt, 0.1);
            if nearest.distance_sq <= stroke_tol * stroke_tol {
                return true;
            }
        }
        false
    }

    /// Converts Rectangle or Ellipse into an editable Path (Ctrl/Cmd+Q).
    pub fn convert_to_curves(&mut self) -> bool {
        match &self.shape {
            ShapeKind::Rectangle { .. }
            | ShapeKind::Ellipse { .. }
            | ShapeKind::Polygon { .. } => {
                let vp = VectorPath::from_kurbo(&self.shape.to_local_path());
                self.shape = ShapeKind::Path(vp);
                true
            }
            ShapeKind::Path(_) | ShapeKind::Text(_) | ShapeKind::Bitmap(_) => false,
            ShapeKind::Group(children) => {
                let mut any = false;
                let mut next_children = children.clone();
                for c in &mut next_children {
                    if c.convert_to_curves() {
                        any = true;
                    }
                }
                if any {
                    self.shape = ShapeKind::Group(next_children);
                }
                any
            }
        }
    }

    pub fn translate(&mut self, dx: f64, dy: f64) {
        let next = Affine::translate((dx, dy)) * self.affine();
        self.set_affine(next);
    }

    pub fn rotate_around_pivot(&mut self, delta_rad: f64) {
        let pivot = self.world_pivot();
        let next = Affine::translate((pivot.x, pivot.y))
            * Affine::rotate(delta_rad)
            * Affine::translate((-pivot.x, -pivot.y))
            * self.affine();
        self.set_affine(next);
    }
}
