use kurbo::{Affine, Point, Rect};
use uuid::Uuid;
use vector_core::{Document, FontEngine, GuidelineOrientation, ShapeKind, VectorObject};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Pick,
    Shape,
    Smooth,
    Roughen,
    Crop,
    Knife,
    VirtualSegmentDelete,
    Eraser,
    Zoom,
    Freehand,
    TwoPointLine,
    BSpline,
    CalligraphicPen,
    Pen,
    Rectangle,
    Ellipse,
    Polygon,
    Spiral,
    CommonShape,
    Text,
    Table,
    Dimension,
    Connector,
    Contour,
    DropShadow,
    Envelope,
    InteractiveFill,
    Transparency,
    SmartFill,
    Eyedropper,
    AttributesEyedropper,
}

impl ToolKind {
    pub fn label(self) -> &'static str {
        match self {
            ToolKind::Pick => "Pick Tool (Space)",
            ToolKind::Shape => "Shape Tool (F10)",
            ToolKind::Smooth => "Smooth Brush (Sculpt)",
            ToolKind::Roughen => "Roughen Brush (Jagged Edge)",
            ToolKind::Crop => "Crop Tool",
            ToolKind::Knife => "Knife Tool (Slice Objects)",
            ToolKind::VirtualSegmentDelete => "Virtual Segment Delete",
            ToolKind::Eraser => "Eraser Tool (X)",
            ToolKind::Zoom => "Zoom Tool (Z)",
            ToolKind::Freehand => "Freehand Tool (F5)",
            ToolKind::TwoPointLine => "2-Point Line Tool",
            ToolKind::BSpline => "B-Spline Smooth Curve Tool",
            ToolKind::CalligraphicPen => "Artistic Media / Calligraphic Pen",
            ToolKind::Pen => "Pen / Bézier Tool",
            ToolKind::Rectangle => "Rectangle Tool (F6)",
            ToolKind::Ellipse => "Ellipse Tool (F7)",
            ToolKind::Polygon => "Polygon / Star Tool (Y)",
            ToolKind::Spiral => "Spiral Tool (A)",
            ToolKind::CommonShape => "Common Shapes (Arrow / Banner / Callout)",
            ToolKind::Text => "Text Tool (F8)",
            ToolKind::Table => "Table Tool (Grid)",
            ToolKind::Dimension => "Parallel Dimension Tool",
            ToolKind::Connector => "Right-Angle Connector (Flowchart)",
            ToolKind::Contour => "Contour Tool",
            ToolKind::DropShadow => "Interactive Drop Shadow Tool",
            ToolKind::Envelope => "Envelope Tool (Interactive 4 × 4 Grid)",
            ToolKind::InteractiveFill => "Interactive Fill Tool (G)",
            ToolKind::Transparency => "Transparency Tool (Fountain Fade)",
            ToolKind::SmartFill => "Smart Fill Tool",
            ToolKind::Eyedropper => "Color Eyedropper",
            ToolKind::AttributesEyedropper => "Attributes Eyedropper (Copy Style)",
        }
    }
}

/// Snaps a world-space point (mm) to Grid, Guidelines, Page, and Objects.
#[allow(dead_code)]
pub fn snap_point(
    pt: Point,
    doc: &Document,
    exclude_ids: &[Uuid],
    threshold_mm: f64,
) -> Point {
    let mut best_x = pt.x;
    let mut best_dx = threshold_mm;
    let mut best_y = pt.y;
    let mut best_dy = threshold_mm;

    let mut try_x = |cand: f64| {
        let d = (pt.x - cand).abs();
        if d < best_dx {
            best_dx = d;
            best_x = cand;
        }
    };
    let mut try_y = |cand: f64| {
        let d = (pt.y - cand).abs();
        if d < best_dy {
            best_dy = d;
            best_y = cand;
        }
    };

    if doc.snap.snap_to_grid && doc.snap.grid_spacing_mm >= 1.0 {
        let g = doc.snap.grid_spacing_mm;
        try_x((pt.x / g).round() * g);
        try_y((pt.y / g).round() * g);
    }

    let page = doc.active_page();
    if doc.snap.snap_to_page {
        try_x(0.0);
        try_x(page.width_mm / 2.0);
        try_x(page.width_mm);
        try_y(0.0);
        try_y(page.height_mm / 2.0);
        try_y(page.height_mm);
    }

    if doc.snap.snap_to_guidelines {
        for g in &page.guidelines {
            match g.orientation {
                GuidelineOrientation::Vertical => try_x(g.pos_mm),
                GuidelineOrientation::Horizontal => try_y(g.pos_mm),
            }
        }
    }

    if doc.snap.snap_to_objects {
        for obj in doc.all_objects_iter() {
            if exclude_ids.contains(&obj.id) {
                continue;
            }
            let b = obj.world_bounds();
            try_x(b.x0);
            try_x((b.x0 + b.x1) / 2.0);
            try_x(b.x1);
            try_y(b.y0);
            try_y((b.y0 + b.y1) / 2.0);
            try_y(b.y1);
        }
    }

    Point::new(best_x, best_y)
}

#[derive(Debug, Clone)]
pub struct SmartGuideLine {
    pub orientation: GuidelineOrientation,
    pub pos_mm: f64,
    pub start_mm: f64,
    pub end_mm: f64,
    pub is_center: bool,
}

/// Snaps a moving bounding box (`moving_bounds`) to other objects' edges/centers,
/// page edges/centers, guidelines, and grid, returning `(dx_snap, dy_snap, active_guides)`.
pub fn snap_bounds_with_guides(
    moving_bounds: Rect,
    doc: &Document,
    fonts: &FontEngine,
    exclude_ids: &[Uuid],
    threshold_mm: f64,
) -> (f64, f64, Vec<SmartGuideLine>) {
    let page = doc.active_page();
    let pw = page.width_mm;
    let ph = page.height_mm;

    let mut x_targets: Vec<(f64, f64, f64, bool)> = Vec::new();
    let mut y_targets: Vec<(f64, f64, f64, bool)> = Vec::new();

    if doc.snap.snap_to_page {
        x_targets.push((0.0, 0.0, ph, false));
        x_targets.push((pw * 0.5, 0.0, ph, true));
        x_targets.push((pw, 0.0, ph, false));
        y_targets.push((0.0, 0.0, pw, false));
        y_targets.push((ph * 0.5, 0.0, pw, true));
        y_targets.push((ph, 0.0, pw, false));
    }

    if doc.snap.snap_to_guidelines {
        for g in &page.guidelines {
            match g.orientation {
                GuidelineOrientation::Vertical => x_targets.push((g.pos_mm, 0.0, ph, false)),
                GuidelineOrientation::Horizontal => y_targets.push((g.pos_mm, 0.0, pw, false)),
            }
        }
    }

    if doc.snap.snap_to_objects {
        for obj in doc.all_objects_iter() {
            if !obj.visible || exclude_ids.contains(&obj.id) {
                continue;
            }
            let b = fonts.object_world_bounds(obj);
            let cx = (b.x0 + b.x1) * 0.5;
            let cy = (b.y0 + b.y1) * 0.5;
            x_targets.push((b.x0, b.y0, b.y1, false));
            x_targets.push((cx, b.y0, b.y1, true));
            x_targets.push((b.x1, b.y0, b.y1, false));
            y_targets.push((b.y0, b.x0, b.x1, false));
            y_targets.push((cy, b.x0, b.x1, true));
            y_targets.push((b.y1, b.x0, b.x1, false));
        }
    }

    let mov_xs = [
        moving_bounds.x0,
        (moving_bounds.x0 + moving_bounds.x1) * 0.5,
        moving_bounds.x1,
    ];
    let mov_ys = [
        moving_bounds.y0,
        (moving_bounds.y0 + moving_bounds.y1) * 0.5,
        moving_bounds.y1,
    ];

    let mut best_dx = 0.0;
    let mut best_dx_abs = threshold_mm;
    let mut snapped_x = false;
    for &mx in &mov_xs {
        for &(tx, _, _, _) in &x_targets {
            let d = tx - mx;
            if d.abs() < best_dx_abs {
                best_dx_abs = d.abs();
                best_dx = d;
                snapped_x = true;
            }
        }
    }

    let mut best_dy = 0.0;
    let mut best_dy_abs = threshold_mm;
    let mut snapped_y = false;
    for &my in &mov_ys {
        for &(ty, _, _, _) in &y_targets {
            let d = ty - my;
            if d.abs() < best_dy_abs {
                best_dy_abs = d.abs();
                best_dy = d;
                snapped_y = true;
            }
        }
    }

    if !snapped_x && doc.snap.snap_to_grid && doc.snap.grid_spacing_mm >= 1.0 {
        let g = doc.snap.grid_spacing_mm;
        let cand = (moving_bounds.x0 / g).round() * g;
        let d = cand - moving_bounds.x0;
        if d.abs() < threshold_mm {
            best_dx = d;
        }
    }
    if !snapped_y && doc.snap.snap_to_grid && doc.snap.grid_spacing_mm >= 1.0 {
        let g = doc.snap.grid_spacing_mm;
        let cand = (moving_bounds.y0 / g).round() * g;
        let d = cand - moving_bounds.y0;
        if d.abs() < threshold_mm {
            best_dy = d;
        }
    }

    let snapped_b = Rect::new(
        moving_bounds.x0 + best_dx,
        moving_bounds.y0 + best_dy,
        moving_bounds.x1 + best_dx,
        moving_bounds.y1 + best_dy,
    );
    let final_xs = [
        (snapped_b.x0, false),
        ((snapped_b.x0 + snapped_b.x1) * 0.5, true),
        (snapped_b.x1, false),
    ];
    let final_ys = [
        (snapped_b.y0, false),
        ((snapped_b.y0 + snapped_b.y1) * 0.5, true),
        (snapped_b.y1, false),
    ];

    let mut guides: Vec<SmartGuideLine> = Vec::new();
    let eps = 1e-3;

    if snapped_x {
        for &(fx, f_is_center) in &final_xs {
            let mut matched = false;
            let mut min_y = snapped_b.y0;
            let mut max_y = snapped_b.y1;
            let mut center_hit = f_is_center;
            for &(tx, ry0, ry1, t_is_center) in &x_targets {
                if (tx - fx).abs() < eps {
                    matched = true;
                    min_y = min_y.min(ry0);
                    max_y = max_y.max(ry1);
                    center_hit |= t_is_center;
                }
            }
            if matched {
                guides.push(SmartGuideLine {
                    orientation: GuidelineOrientation::Vertical,
                    pos_mm: fx,
                    start_mm: min_y,
                    end_mm: max_y,
                    is_center: center_hit,
                });
            }
        }
    }

    if snapped_y {
        for &(fy, f_is_center) in &final_ys {
            let mut matched = false;
            let mut min_x = snapped_b.x0;
            let mut max_x = snapped_b.x1;
            let mut center_hit = f_is_center;
            for &(ty, rx0, rx1, t_is_center) in &y_targets {
                if (ty - fy).abs() < eps {
                    matched = true;
                    min_x = min_x.min(rx0);
                    max_x = max_x.max(rx1);
                    center_hit |= t_is_center;
                }
            }
            if matched {
                guides.push(SmartGuideLine {
                    orientation: GuidelineOrientation::Horizontal,
                    pos_mm: fy,
                    start_mm: min_x,
                    end_mm: max_x,
                    is_center: center_hit,
                });
            }
        }
    }

    (best_dx, best_dy, guides)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickMode {
    Resize,
    RotateSkew,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleKind {
    // 8 Resize handles
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
    // Rotate & Skew handles
    RotateCorner(u8), // 0=TL, 1=TR, 2=BR, 3=BL
    SkewEdge(u8),     // 0=Top, 1=Right, 2=Bottom, 3=Left
    Pivot,
}

/// Returns the 8 resize handle positions in world mm for a given world bounding box.
pub fn resize_handle_points(bounds: Rect) -> [(HandleKind, Point); 8] {
    let cx = (bounds.x0 + bounds.x1) / 2.0;
    let cy = (bounds.y0 + bounds.y1) / 2.0;
    [
        (HandleKind::TopLeft, Point::new(bounds.x0, bounds.y0)),
        (HandleKind::Top, Point::new(cx, bounds.y0)),
        (HandleKind::TopRight, Point::new(bounds.x1, bounds.y0)),
        (HandleKind::Right, Point::new(bounds.x1, cy)),
        (HandleKind::BottomRight, Point::new(bounds.x1, bounds.y1)),
        (HandleKind::Bottom, Point::new(cx, bounds.y1)),
        (HandleKind::BottomLeft, Point::new(bounds.x0, bounds.y1)),
        (HandleKind::Left, Point::new(bounds.x0, cy)),
    ]
}

/// Applies a resize drag in world space from `initial_obj` given a handle and current world pointer.
pub fn apply_resize_drag(
    initial_obj: &VectorObject,
    initial_bounds: Rect,
    handle: HandleKind,
    world_pt: Point,
    lock_aspect_ratio: bool,
    target: &mut VectorObject,
) {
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
        HandleKind::Top => {
            y0 = world_pt.y.min(y1 - min_size);
        }
        HandleKind::TopRight => {
            x1 = world_pt.x.max(x0 + min_size);
            y0 = world_pt.y.min(y1 - min_size);
        }
        HandleKind::Right => {
            x1 = world_pt.x.max(x0 + min_size);
        }
        HandleKind::BottomRight => {
            x1 = world_pt.x.max(x0 + min_size);
            y1 = world_pt.y.max(y0 + min_size);
        }
        HandleKind::Bottom => {
            y1 = world_pt.y.max(y0 + min_size);
        }
        HandleKind::BottomLeft => {
            x0 = world_pt.x.min(x1 - min_size);
            y1 = world_pt.y.max(y0 + min_size);
        }
        HandleKind::Left => {
            x0 = world_pt.x.min(x1 - min_size);
        }
        _ => return,
    }

    let old_w = initial_bounds.width().max(min_size);
    let old_h = initial_bounds.height().max(min_size);
    let mut new_w = (x1 - x0).max(min_size);
    let mut new_h = (y1 - y0).max(min_size);

    let is_corner = matches!(
        handle,
        HandleKind::TopLeft
            | HandleKind::TopRight
            | HandleKind::BottomRight
            | HandleKind::BottomLeft
    );

    let (sx, sy) = if lock_aspect_ratio && is_corner {
        let uniform = ((new_w / old_w) + (new_h / old_h)) * 0.5;
        let uniform = uniform.max(min_size / old_w.min(old_h));
        new_w = old_w * uniform;
        new_h = old_h * uniform;
        match handle {
            HandleKind::TopLeft => {
                x0 = x1 - new_w;
                y0 = y1 - new_h;
            }
            HandleKind::TopRight => {
                x1 = x0 + new_w;
                y0 = y1 - new_h;
            }
            HandleKind::BottomRight => {
                x1 = x0 + new_w;
                y1 = y0 + new_h;
            }
            HandleKind::BottomLeft => {
                x0 = x1 - new_w;
                y1 = y0 + new_h;
            }
            _ => {}
        }
        (uniform, uniform)
    } else {
        (new_w / old_w, new_h / old_h)
    };

    let anchor_x = match handle {
        HandleKind::TopLeft | HandleKind::Left | HandleKind::BottomLeft => initial_bounds.x1,
        HandleKind::TopRight | HandleKind::Right | HandleKind::BottomRight => initial_bounds.x0,
        _ => (initial_bounds.x0 + initial_bounds.x1) / 2.0,
    };
    let anchor_y = match handle {
        HandleKind::TopLeft | HandleKind::Top | HandleKind::TopRight => initial_bounds.y1,
        HandleKind::BottomLeft | HandleKind::Bottom | HandleKind::BottomRight => initial_bounds.y0,
        _ => (initial_bounds.y0 + initial_bounds.y1) / 2.0,
    };

    // If unrotated Paragraph Text, reflow frame_width_mm instead of distorting font glyphs!
    let rot = initial_obj.rotation_degrees().abs();
    if rot < 0.01 {
        if let ShapeKind::Text(ref init_td) = initial_obj.shape {
            if init_td.frame_width_mm.is_some() {
                let mut next_td = init_td.clone();
                next_td.frame_width_mm = Some(new_w.max(10.0));
                target.shape = ShapeKind::Text(next_td);
                let cx = (x0 + x1) * 0.5;
                let cy = (y0 + y1) * 0.5;
                target.set_affine(Affine::translate((cx, cy)));
                return;
            }
        }
    }

    // If unrotated Rectangle/Ellipse/Polygon, update exact ShapeKind dimensions directly
    if rot < 0.01
        && matches!(
            initial_obj.shape,
            ShapeKind::Rectangle { .. } | ShapeKind::Ellipse { .. } | ShapeKind::Polygon { .. }
        )
    {
        let cx = (x0 + x1) / 2.0;
        let cy = (y0 + y1) / 2.0;
        match initial_obj.shape {
            ShapeKind::Rectangle {
                corner_radius,
                corner_style,
                ..
            } => {
                target.shape = ShapeKind::Rectangle {
                    width: new_w,
                    height: new_h,
                    corner_radius,
                    corner_style,
                };
            }
            ShapeKind::Ellipse {
                start_angle_deg,
                end_angle_deg,
                mode,
                ..
            } => {
                target.shape = ShapeKind::Ellipse {
                    width: new_w,
                    height: new_h,
                    start_angle_deg,
                    end_angle_deg,
                    mode,
                };
            }
            ShapeKind::Polygon {
                sides, inner_ratio, ..
            } => {
                target.shape = ShapeKind::Polygon {
                    width: new_w,
                    height: new_h,
                    sides,
                    inner_ratio,
                };
            }
            _ => {}
        }
        target.set_affine(Affine::translate((cx, cy)));
        if let (Some(init_st), Some(ref mut target_st)) =
            (&initial_obj.style.stroke, &mut target.style.stroke)
        {
            if init_st.scale_with_object {
                let avg = ((sx + sy) * 0.5).max(0.05);
                target_st.width_mm = (init_st.width_mm * avg).clamp(0.05, 200.0);
            }
        }
    } else {
        let next = Affine::translate((anchor_x, anchor_y))
            * Affine::scale_non_uniform(sx, sy)
            * Affine::translate((-anchor_x, -anchor_y))
            * initial_obj.affine();
        target.set_affine(next);
    }
}
