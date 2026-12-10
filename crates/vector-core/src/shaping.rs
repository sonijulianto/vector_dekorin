use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::overlay::FloatOverlay;
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};

use crate::color::Color;
use crate::document::Document;
use crate::path::VectorPath;
use crate::shape::{FillStyle, ShapeKind, StrokeStyle, VectorObject};
use crate::text::FontEngine;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapingOp {
    Weld,
    Trim,
    Intersect,
    Simplify,
}

fn bez_to_contours(path: &BezPath) -> Vec<Vec<[f64; 2]>> {
    let mut contours: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut current: Vec<[f64; 2]> = Vec::new();

    kurbo::flatten(path.iter(), 0.05, |el| match el {
        PathEl::MoveTo(p) => {
            if current.len() >= 3 {
                contours.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
            current.push([p.x, p.y]);
        }
        PathEl::LineTo(p) => {
            current.push([p.x, p.y]);
        }
        PathEl::ClosePath => {
            if current.len() >= 3 {
                contours.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
        _ => {}
    });

    if current.len() >= 3 {
        contours.push(current);
    }
    contours
}

fn shapes_to_object(
    shapes: &[Vec<Vec<[f64; 2]>>],
    template: &VectorObject,
    name: &str,
) -> Option<VectorObject> {
    let vp = VectorPath::from_polygons(shapes);
    if vp.subpaths.is_empty() {
        return None;
    }
    let bez = vp.to_kurbo();
    let bounds = bez.bounding_box();
    let cx = (bounds.x0 + bounds.x1) / 2.0;
    let cy = (bounds.y0 + bounds.y1) / 2.0;

    // Recenter local path around (0, 0) and store translation in transform
    let mut centered_bez = bez;
    centered_bez.apply_affine(Affine::translate((-cx, -cy)));
    let centered_vp = VectorPath::from_kurbo(&centered_bez);

    let mut obj = VectorObject::new(name, ShapeKind::Path(centered_vp), cx, cy);
    obj.style = template.style.clone();
    Some(obj)
}

/// Applies CorelDRAW-style Shaping operations.
/// `objects` must have at least 2 items; the last item is the target (whose style is used for Weld/Trim/Intersect).
pub fn apply_shaping(objects: &[VectorObject], op: ShapingOp) -> Option<Vec<VectorObject>> {
    if objects.len() < 2 {
        return None;
    }

    let target = objects.last()?;
    match op {
        ShapingOp::Weld => {
            let mut acc = bez_to_contours(&objects[0].world_path());
            for obj in &objects[1..] {
                let next = bez_to_contours(&obj.world_path());
                let mut overlay = FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(&acc, &next);
                let result = overlay.overlay(OverlayRule::Union, FillRule::EvenOdd);
                acc = result.into_iter().flatten().collect();
            }
            let welded = shapes_to_object(&[acc], target, "Welded Curve")?;
            Some(vec![welded])
        }
        ShapingOp::Trim => {
            let subj = bez_to_contours(&target.world_path());
            let mut clip_acc: Vec<Vec<[f64; 2]>> = Vec::new();
            for cutter in &objects[..objects.len() - 1] {
                clip_acc.extend(bez_to_contours(&cutter.world_path()));
            }
            let mut overlay = FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(&subj, &clip_acc);
            let result = overlay.overlay(OverlayRule::Difference, FillRule::EvenOdd);

            let mut out = Vec::new();
            // Keep cutters (like CorelDRAW Property Bar Trim) + replace target with trimmed result
            for cutter in &objects[..objects.len() - 1] {
                out.push(cutter.clone());
            }
            if let Some(trimmed) = shapes_to_object(&result, target, &format!("{} (Trimmed)", target.name)) {
                out.push(trimmed);
            }
            Some(out)
        }
        ShapingOp::Intersect => {
            let mut acc = bez_to_contours(&objects[0].world_path());
            for obj in &objects[1..] {
                let next = bez_to_contours(&obj.world_path());
                let mut overlay = FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(&acc, &next);
                let result = overlay.overlay(OverlayRule::Intersect, FillRule::EvenOdd);
                acc = result.into_iter().flatten().collect();
            }
            let intersected = shapes_to_object(&[acc], target, "Intersection")?;
            Some(vec![intersected])
        }
        ShapingOp::Simplify => {
            // Each object below is trimmed by the union of objects above it
            let mut out = Vec::new();
            for i in 0..objects.len() {
                let subj = bez_to_contours(&objects[i].world_path());
                if i + 1 == objects.len() {
                    out.push(objects[i].clone());
                } else {
                    let mut clip_acc = Vec::new();
                    for above in &objects[i + 1..] {
                        clip_acc.extend(bez_to_contours(&above.world_path()));
                    }
                    let mut overlay =
                        FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(&subj, &clip_acc);
                    let result = overlay.overlay(OverlayRule::Difference, FillRule::EvenOdd);
                    if let Some(simplified) =
                        shapes_to_object(&result, &objects[i], &objects[i].name)
                    {
                        out.push(simplified);
                    }
                }
            }
            Some(out)
        }
    }
}

/// CorelDRAW Smart Fill: computes the minimal enclosed vector region containing `world_pt`
/// formed by overlapping/intersecting shapes, and returns a new filled `ShapeKind::Path` object.
pub fn smart_fill_at(
    doc: &Document,
    fonts: &FontEngine,
    world_pt: Point,
    fill_color: Color,
    outline_color: Option<Color>,
) -> Option<VectorObject> {
    let mut inside_contours: Vec<Vec<Vec<[f64; 2]>>> = Vec::new();
    let mut outside_contours: Vec<Vec<[f64; 2]>> = Vec::new();

    for obj in doc.all_objects_iter() {
        if matches!(obj.shape, ShapeKind::Bitmap(_)) {
            continue;
        }
        let mut path = match &obj.shape {
            ShapeKind::Text(td) => fonts.text_to_local_path(td),
            _ => obj.shape.to_local_path(),
        };
        path.apply_affine(obj.affine());
        let contours = bez_to_contours(&path);
        if contours.is_empty() {
            continue;
        }
        if path.contains(world_pt) {
            inside_contours.push(contours);
        } else {
            outside_contours.extend(contours);
        }
    }

    let page = doc.active_page();
    let page_rect = Rect::new(0.0, 0.0, page.width_mm, page.height_mm);
    let from_background = inside_contours.is_empty();

    let mut region: Vec<Vec<[f64; 2]>> = if from_background {
        if !page_rect.contains(world_pt) || outside_contours.is_empty() {
            return None;
        }
        vec![vec![
            [page_rect.x0, page_rect.y0],
            [page_rect.x1, page_rect.y0],
            [page_rect.x1, page_rect.y1],
            [page_rect.x0, page_rect.y1],
        ]]
    } else {
        let mut acc = inside_contours[0].clone();
        for next in &inside_contours[1..] {
            let mut overlay = FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(&acc, next);
            let res = overlay.overlay(OverlayRule::Intersect, FillRule::EvenOdd);
            acc = res.into_iter().flatten().collect();
            if acc.is_empty() {
                return None;
            }
        }
        acc
    };

    if !outside_contours.is_empty() {
        let mut overlay = FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(&region, &outside_contours);
        let shapes = overlay.overlay(OverlayRule::Difference, FillRule::EvenOdd);
        // Find the single resulting shape whose outer contour contains `world_pt`
        for shape in shapes {
            let vp = VectorPath::from_polygons(&[shape.clone()]);
            let bez = vp.to_kurbo();
            if bez.contains(world_pt) {
                if from_background {
                    // Reject if it's the open exterior touching the page boundary
                    let b = bez.bounding_box();
                    if (b.x0 - page_rect.x0).abs() < 0.5 && (b.x1 - page_rect.x1).abs() < 0.5 {
                        return None;
                    }
                }
                return make_smart_fill_obj(&[shape], fill_color, outline_color);
            }
        }
        return None;
    }

    region.retain(|c| c.len() >= 3);
    if region.is_empty() {
        return None;
    }
    make_smart_fill_obj(&[region], fill_color, outline_color)
}

fn make_smart_fill_obj(
    shapes: &[Vec<Vec<[f64; 2]>>],
    fill_color: Color,
    outline_color: Option<Color>,
) -> Option<VectorObject> {
    let vp = VectorPath::from_polygons(shapes);
    if vp.subpaths.is_empty() {
        return None;
    }
    let bez = vp.to_kurbo();
    let bounds = bez.bounding_box();
    let cx = (bounds.x0 + bounds.x1) / 2.0;
    let cy = (bounds.y0 + bounds.y1) / 2.0;
    let mut centered = bez;
    centered.apply_affine(Affine::translate((-cx, -cy)));
    let centered_vp = VectorPath::from_kurbo(&centered);

    let mut obj = VectorObject::new("Smart Fill", ShapeKind::Path(centered_vp), cx, cy);
    obj.style.fill = Some(FillStyle::Solid(fill_color));
    obj.style.stroke = outline_color.map(|c| StrokeStyle::solid(c, 0.35));
    Some(obj)
}

/// CorelDRAW Crop Tool: crops all visible vector objects on the active page to `crop_rect`.
pub fn crop_active_page(doc: &mut Document, fonts: &FontEngine, crop_rect: Rect) -> bool {
    if crop_rect.width() < 1.0 || crop_rect.height() < 1.0 {
        return false;
    }
    let clip_poly = vec![vec![
        [crop_rect.x0, crop_rect.y0],
        [crop_rect.x1, crop_rect.y0],
        [crop_rect.x1, crop_rect.y1],
        [crop_rect.x0, crop_rect.y1],
    ]];

    let mut any_changed = false;
    for layer in &mut doc.active_page_mut().layers {
        if !layer.visible || layer.locked {
            continue;
        }
        let mut next_objects = Vec::new();
        for obj in layer.objects.drain(..) {
            if !obj.visible || obj.locked {
                next_objects.push(obj);
                continue;
            }
            if matches!(obj.shape, ShapeKind::Bitmap(_)) {
                // Keep bitmap if it intersects crop_rect
                if !obj.world_bounds().intersect(crop_rect).is_zero_area() {
                    next_objects.push(obj);
                } else {
                    any_changed = true;
                }
                continue;
            }
            let mut path = match &obj.shape {
                ShapeKind::Text(td) => fonts.text_to_local_path(td),
                _ => obj.shape.to_local_path(),
            };
            path.apply_affine(obj.affine());
            let subj = bez_to_contours(&path);
            if subj.is_empty() {
                continue;
            }
            let mut overlay = FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(&subj, &clip_poly);
            let result = overlay.overlay(OverlayRule::Intersect, FillRule::EvenOdd);
            if let Some(cropped) = shapes_to_object(&result, &obj, &obj.name) {
                next_objects.push(cropped);
            }
            any_changed = true;
        }
        layer.objects = next_objects;
    }
    any_changed
}

fn world_bez_for_object(obj: &VectorObject, fonts: &FontEngine) -> BezPath {
    let mut bez = match &obj.shape {
        ShapeKind::Text(td) => fonts.text_to_local_path(td),
        _ => obj.shape.to_local_path(),
    };
    bez.apply_affine(obj.affine());
    bez
}

/// CorelDRAW Knife Tool: slices intersected objects along the straight line `p0 -> p1`
/// into two separate vector objects. If `selected_ids` is non-empty, only slices selected objects.
pub fn knife_cut_active_page(
    doc: &mut Document,
    fonts: &FontEngine,
    selected_ids: &[uuid::Uuid],
    p0: Point,
    p1: Point,
) -> Vec<uuid::Uuid> {
    let dx = p1.x - p0.x;
    let dy = p1.y - p0.y;
    let len = dx.hypot(dy);
    if len < 0.5 {
        return Vec::new();
    }
    let ux = dx / len;
    let uy = dy / len;
    let nx = -uy;
    let ny = ux;
    let ext = 10_000.0;
    let a0 = Point::new(p0.x - ux * ext, p0.y - uy * ext);
    let a1 = Point::new(p1.x + ux * ext, p1.y + uy * ext);

    let half_pos = vec![vec![
        [a0.x, a0.y],
        [a1.x, a1.y],
        [a1.x + nx * ext, a1.y + ny * ext],
        [a0.x + nx * ext, a0.y + ny * ext],
    ]];
    let half_neg = vec![vec![
        [a0.x, a0.y],
        [a0.x - nx * ext, a0.y - ny * ext],
        [a1.x - nx * ext, a1.y - ny * ext],
        [a1.x, a1.y],
    ]];

    let line_rect = Rect::from_points(p0, p1).inflate(1.0, 1.0);
    let mut created_ids = Vec::new();

    for layer in &mut doc.active_page_mut().layers {
        if !layer.visible || layer.locked {
            continue;
        }
        let mut next_objects = Vec::with_capacity(layer.objects.len());
        for obj in layer.objects.drain(..) {
            let targeted = selected_ids.is_empty() || selected_ids.contains(&obj.id);
            if !targeted
                || !obj.visible
                || obj.locked
                || matches!(obj.shape, ShapeKind::Bitmap(_) | ShapeKind::Group(_))
            {
                next_objects.push(obj);
                continue;
            }
            let b = fonts.object_world_bounds(&obj);
            if b.intersect(line_rect).is_zero_area() {
                next_objects.push(obj);
                continue;
            }

            let contours = bez_to_contours(&world_bez_for_object(&obj, fonts));
            if contours.is_empty() {
                next_objects.push(obj);
                continue;
            }

            let mut ov_pos = FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(&contours, &half_pos);
            let res_pos = ov_pos.overlay(OverlayRule::Intersect, FillRule::EvenOdd);
            let mut ov_neg = FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(&contours, &half_neg);
            let res_neg = ov_neg.overlay(OverlayRule::Intersect, FillRule::EvenOdd);

            if !res_pos.is_empty() && !res_neg.is_empty() {
                if let Some(o1) =
                    shapes_to_object(&res_pos, &obj, &format!("{} (Part 1)", obj.name))
                {
                    created_ids.push(o1.id);
                    next_objects.push(o1);
                }
                if let Some(o2) =
                    shapes_to_object(&res_neg, &obj, &format!("{} (Part 2)", obj.name))
                {
                    created_ids.push(o2.id);
                    next_objects.push(o2);
                }
            } else {
                next_objects.push(obj);
            }
        }
        layer.objects = next_objects;
    }

    created_ids
}

fn build_eraser_contours(pts: &[Point], radius_mm: f64) -> Vec<Vec<[f64; 2]>> {
    let r = radius_mm.max(0.5);
    let mut contours: Vec<Vec<[f64; 2]>> = Vec::new();
    let circle_at = |c: Point| -> Vec<[f64; 2]> {
        let n = 14usize;
        (0..n)
            .map(|i| {
                let a = (i as f64) * std::f64::consts::TAU / (n as f64);
                [c.x + r * a.cos(), c.y + r * a.sin()]
            })
            .collect()
    };

    for &pt in pts {
        contours.push(circle_at(pt));
    }
    for win in pts.windows(2) {
        let a = win[0];
        let b = win[1];
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = dx.hypot(dy);
        if len > 0.1 {
            let nx = -dy / len * r;
            let ny = dx / len * r;
            contours.push(vec![
                [a.x + nx, a.y + ny],
                [b.x + nx, b.y + ny],
                [b.x - nx, b.y - ny],
                [a.x - nx, a.y - ny],
            ]);
        }
    }
    contours
}

/// CorelDRAW Eraser Tool: subtracts a freehand stroke of radius `radius_mm` from targeted objects.
pub fn erase_stroke_active_page(
    doc: &mut Document,
    fonts: &FontEngine,
    selected_ids: &[uuid::Uuid],
    stroke_pts: &[Point],
    radius_mm: f64,
) -> bool {
    if stroke_pts.is_empty() {
        return false;
    }
    let mut stroke_rect = Rect::from_points(stroke_pts[0], stroke_pts[0]);
    for &p in stroke_pts.iter().skip(1) {
        stroke_rect = stroke_rect.union_pt(p);
    }
    stroke_rect = stroke_rect.inflate(radius_mm + 0.5, radius_mm + 0.5);

    let eraser_contours = build_eraser_contours(stroke_pts, radius_mm);
    let mut changed = false;

    for layer in &mut doc.active_page_mut().layers {
        if !layer.visible || layer.locked {
            continue;
        }
        let mut next_objects = Vec::with_capacity(layer.objects.len());
        for obj in layer.objects.drain(..) {
            let targeted = selected_ids.is_empty() || selected_ids.contains(&obj.id);
            if !targeted
                || !obj.visible
                || obj.locked
                || matches!(obj.shape, ShapeKind::Bitmap(_) | ShapeKind::Group(_))
            {
                next_objects.push(obj);
                continue;
            }
            let b = fonts.object_world_bounds(&obj);
            if b.intersect(stroke_rect).is_zero_area() {
                next_objects.push(obj);
                continue;
            }

            let contours = bez_to_contours(&world_bez_for_object(&obj, fonts));
            if contours.is_empty() {
                next_objects.push(obj);
                continue;
            }

            let mut ov =
                FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(&contours, &eraser_contours);
            let res = ov.overlay(OverlayRule::Difference, FillRule::EvenOdd);
            changed = true;
            if res.is_empty() {
                continue;
            }
            if res.len() == 1 {
                if let Some(updated) = shapes_to_object(&res, &obj, &obj.name) {
                    next_objects.push(updated);
                }
            } else {
                for (idx, piece) in res.into_iter().enumerate() {
                    if let Some(updated) = shapes_to_object(
                        &[piece],
                        &obj,
                        &format!("{} ({})", obj.name, idx + 1),
                    ) {
                        next_objects.push(updated);
                    }
                }
            }
        }
        layer.objects = next_objects;
    }

    changed
}

fn flatten_world_subpaths(obj: &VectorObject, fonts: &FontEngine) -> Vec<(Vec<Point>, bool)> {
    let bez = world_bez_for_object(obj, fonts);
    let mut out: Vec<(Vec<Point>, bool)> = Vec::new();
    let mut cur: Vec<Point> = Vec::new();
    let mut closed = false;
    kurbo::flatten(bez.iter(), 0.2, |el| match el {
        PathEl::MoveTo(p) => {
            if cur.len() >= 2 {
                out.push((std::mem::take(&mut cur), closed));
            } else {
                cur.clear();
            }
            closed = false;
            cur.push(p);
        }
        PathEl::LineTo(p) => {
            if cur.last().map(|&prev| prev.distance(p) > 1e-4).unwrap_or(true) {
                cur.push(p);
            }
        }
        PathEl::ClosePath => {
            closed = true;
            if let Some(&first) = cur.first() {
                if cur.last().map(|&last| last.distance(first) > 1e-4).unwrap_or(false) {
                    cur.push(first);
                }
            }
        }
        _ => {}
    });
    if cur.len() >= 2 {
        out.push((cur, closed));
    }
    out
}

fn seg_intersect_t(a0: Point, a1: Point, b0: Point, b1: Point) -> Option<f64> {
    let r = (a1.x - a0.x, a1.y - a0.y);
    let s = (b1.x - b0.x, b1.y - b0.y);
    let rxs = r.0 * s.1 - r.1 * s.0;
    if rxs.abs() < 1e-9 {
        return None;
    }
    let qp = (b0.x - a0.x, b0.y - a0.y);
    let t = (qp.0 * s.1 - qp.1 * s.0) / rxs;
    let u = (qp.0 * r.1 - qp.1 * r.0) / rxs;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some(t)
    } else {
        None
    }
}

fn slice_polyline(pts: &[Point], cum: &[f64], s_start: f64, s_end: f64) -> Vec<Point> {
    if s_end <= s_start + 1e-3 || pts.len() < 2 {
        return Vec::new();
    }
    let sample_at = |s: f64| -> Point {
        let total = *cum.last().unwrap_or(&0.0);
        let s = s.clamp(0.0, total);
        let idx = match cum.binary_search_by(|d| d.partial_cmp(&s).unwrap()) {
            Ok(i) => i.min(pts.len() - 2),
            Err(i) => i.saturating_sub(1).min(pts.len() - 2),
        };
        let seg = (cum[idx + 1] - cum[idx]).max(1e-6);
        let t = ((s - cum[idx]) / seg).clamp(0.0, 1.0);
        pts[idx].lerp(pts[idx + 1], t)
    };

    let mut out = vec![sample_at(s_start)];
    for i in 0..pts.len() {
        if cum[i] > s_start + 1e-3 && cum[i] < s_end - 1e-3 {
            out.push(pts[i]);
        }
    }
    out.push(sample_at(s_end));
    out
}

/// CorelDRAW Virtual Segment Delete Tool: clicks on any curve segment and deletes the portion
/// between its two nearest intersection points with other curves on the page.
pub fn virtual_segment_delete_at(
    doc: &mut Document,
    fonts: &FontEngine,
    click_pt: Point,
    tol_mm: f64,
) -> bool {
    struct FlatSub {
        obj_id: uuid::Uuid,
        sp_idx: usize,
        pts: Vec<Point>,
        closed: bool,
    }

    let mut all_subs: Vec<FlatSub> = Vec::new();
    for layer in &doc.active_page().layers {
        if !layer.visible || layer.locked {
            continue;
        }
        for obj in &layer.objects {
            if !obj.visible
                || obj.locked
                || matches!(obj.shape, ShapeKind::Bitmap(_) | ShapeKind::Group(_))
            {
                continue;
            }
            for (sp_idx, (pts, closed)) in flatten_world_subpaths(obj, fonts).into_iter().enumerate()
            {
                all_subs.push(FlatSub {
                    obj_id: obj.id,
                    sp_idx,
                    pts,
                    closed,
                });
            }
        }
    }

    // 1. Find closest segment to click_pt
    let mut best: Option<(usize, f64, f64)> = None;
    for (fi, sub) in all_subs.iter().enumerate() {
        let mut s_acc = 0.0;
        for w in sub.pts.windows(2) {
            let a = w[0];
            let b = w[1];
            let seg_len = a.distance(b);
            let t = if seg_len > 1e-6 {
                (((click_pt.x - a.x) * (b.x - a.x) + (click_pt.y - a.y) * (b.y - a.y))
                    / (seg_len * seg_len))
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            let proj = a.lerp(b, t);
            let d = click_pt.distance(proj);
            if d <= tol_mm && best.map(|(_, bd, _)| d < bd).unwrap_or(true) {
                best = Some((fi, d, s_acc + t * seg_len));
            }
            s_acc += seg_len;
        }
    }

    let Some((target_fi, _, s_click)) = best else {
        return false;
    };
    let target_obj_id = all_subs[target_fi].obj_id;
    let target_sp_idx = all_subs[target_fi].sp_idx;
    let target_pts = &all_subs[target_fi].pts;
    let target_closed = all_subs[target_fi].closed;

    let mut cum = vec![0.0_f64; target_pts.len()];
    for i in 1..target_pts.len() {
        cum[i] = cum[i - 1] + target_pts[i - 1].distance(target_pts[i]);
    }
    let total_len = *cum.last().unwrap_or(&0.0);
    if total_len < 1e-3 {
        return false;
    }

    // 2. Collect all intersections along target_subpath with every other subpath
    let mut inters: Vec<f64> = Vec::new();
    for (oi, other) in all_subs.iter().enumerate() {
        if oi == target_fi {
            continue;
        }
        for i in 0..target_pts.len() - 1 {
            let a0 = target_pts[i];
            let a1 = target_pts[i + 1];
            let seg_len = cum[i + 1] - cum[i];
            for j in 0..other.pts.len() - 1 {
                if let Some(t) = seg_intersect_t(a0, a1, other.pts[j], other.pts[j + 1]) {
                    let s = cum[i] + t * seg_len;
                    if !inters.iter().any(|&ex| (ex - s).abs() < 0.05) {
                        inters.push(s);
                    }
                }
            }
        }
    }
    inters.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    // 3. Build replacement polylines for target_sp_idx
    let mut replacement_polylines: Vec<(Vec<Point>, bool)> = Vec::new();
    if inters.is_empty() {
        // Delete entire subpath (no intersections)
    } else if !target_closed {
        let s_prev = inters.iter().copied().filter(|&s| s <= s_click).last().unwrap_or(0.0);
        let s_next = inters
            .iter()
            .copied()
            .find(|&s| s >= s_click)
            .unwrap_or(total_len);
        let left = slice_polyline(target_pts, &cum, 0.0, s_prev);
        if left.len() >= 2 {
            replacement_polylines.push((left, false));
        }
        let right = slice_polyline(target_pts, &cum, s_next, total_len);
        if right.len() >= 2 {
            replacement_polylines.push((right, false));
        }
    } else if inters.len() >= 2 {
        let prev_opt = inters.iter().copied().filter(|&s| s <= s_click).last();
        let next_opt = inters.iter().copied().find(|&s| s >= s_click);
        let (s_prev, s_next) = match (prev_opt, next_opt) {
            (Some(p), Some(n)) => (p, n),
            (None, Some(n)) => (*inters.last().unwrap(), n),
            (Some(p), None) => (p, inters[0]),
            (None, None) => (0.0, total_len),
        };
        let mut kept: Vec<Point> = Vec::new();
        if s_next >= s_prev {
            kept.extend(slice_polyline(target_pts, &cum, s_next, total_len));
            let part2 = slice_polyline(target_pts, &cum, 0.0, s_prev);
            if !kept.is_empty() && !part2.is_empty() {
                kept.extend(part2.into_iter().skip(1));
            } else {
                kept.extend(part2);
            }
        } else {
            kept.extend(slice_polyline(target_pts, &cum, s_next, s_prev));
        }
        if kept.len() >= 2 {
            replacement_polylines.push((kept, false));
        }
    }

    // 4. Rebuild target object's BezPath
    let mut new_bez = BezPath::new();
    for sub in all_subs.iter().filter(|s| s.obj_id == target_obj_id) {
        if sub.sp_idx == target_sp_idx {
            for (pts, cl) in &replacement_polylines {
                for (k, &p) in pts.iter().enumerate() {
                    if k == 0 {
                        new_bez.move_to(p);
                    } else {
                        new_bez.line_to(p);
                    }
                }
                if *cl {
                    new_bez.close_path();
                }
            }
        } else {
            for (k, &p) in sub.pts.iter().enumerate() {
                if k == 0 {
                    new_bez.move_to(p);
                } else {
                    new_bez.line_to(p);
                }
            }
            if sub.closed {
                new_bez.close_path();
            }
        }
    }

    if new_bez.elements().is_empty() {
        for layer in &mut doc.active_page_mut().layers {
            layer.objects.retain(|o| o.id != target_obj_id);
        }
        return true;
    }

    let bbox = new_bez.bounding_box();
    let cx = (bbox.x0 + bbox.x1) * 0.5;
    let cy = (bbox.y0 + bbox.y1) * 0.5;
    new_bez.apply_affine(Affine::translate((-cx, -cy)));
    let vp = VectorPath::from_kurbo(&new_bez);

    if let Some(target) = doc.find_object_mut(target_obj_id) {
        target.shape = ShapeKind::Path(vp);
        target.set_affine(Affine::translate((cx, cy)));
        if target.style.stroke.is_none() {
            target.style.stroke = Some(StrokeStyle::solid(Color::BLACK, 0.35));
        }
        if replacement_polylines.iter().any(|(_, cl)| !cl) {
            target.style.fill = None;
        }
    }
    true
}
