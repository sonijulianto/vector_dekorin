use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::overlay::FloatOverlay;
use kurbo::{Affine, BezPath, PathEl, Point, Shape};

use crate::color::Color;
use crate::document::Document;
use crate::path::{Node, NodeKind, SubPath, VectorPath};
use crate::shape::{
    ContourCorner, ContourDirection, ContourEffect, FillStyle, ShapeKind, StrokeStyle, VectorObject,
};
use crate::text::FontEngine;
use uuid::Uuid;

/// Simplifies raw freehand points via Ramer-Douglas-Peucker and fits smooth Bézier handles.
pub fn simplify_freehand_to_path(pts: &[Point], epsilon_mm: f64) -> Option<(VectorPath, Point)> {
    if pts.len() < 2 {
        return None;
    }
    let simplified = rdp(pts, epsilon_mm.max(0.2));
    if simplified.len() < 2 {
        return None;
    }

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in &simplified {
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    let center = Point::new((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    let local: Vec<Point> = simplified
        .iter()
        .map(|p| Point::new(p.x - center.x, p.y - center.y))
        .collect();

    let mut nodes: Vec<Node> = local.iter().map(|p| Node::corner(p.x, p.y)).collect();
    // Smooth interior points with Catmull-Rom style tangents
    let tension = 0.25;
    for i in 1..nodes.len().saturating_sub(1) {
        let prev = local[i - 1];
        let next = local[i + 1];
        let tx = (next.x - prev.x) * tension;
        let ty = (next.y - prev.y) * tension;
        nodes[i].kind = NodeKind::Smooth;
        nodes[i].handle_in = Some([-tx, -ty]);
        nodes[i].handle_out = Some([tx, ty]);
    }

    Some((
        VectorPath {
            subpaths: vec![SubPath {
                nodes,
                closed: false,
            }],
        },
        center,
    ))
}

fn rdp(pts: &[Point], eps: f64) -> Vec<Point> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let a = pts[0];
    let b = pts[pts.len() - 1];
    let mut max_dist = 0.0;
    let mut max_idx = 0;
    for (i, &p) in pts.iter().enumerate().skip(1).take(pts.len() - 2) {
        let d = point_line_dist(p, a, b);
        if d > max_dist {
            max_dist = d;
            max_idx = i;
        }
    }
    if max_dist > eps {
        let mut left = rdp(&pts[..=max_idx], eps);
        let right = rdp(&pts[max_idx..], eps);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![a, b]
    }
}

fn point_line_dist(p: Point, a: Point, b: Point) -> f64 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-9 {
        return p.distance(a);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0);
    let proj = Point::new(a.x + t * dx, a.y + t * dy);
    p.distance(proj)
}

/// Generates CorelDRAW-style Contour (offset) curves for `obj`.
pub fn create_contour(
    obj: &VectorObject,
    direction: ContourDirection,
    steps: usize,
    offset_mm: f64,
) -> Vec<VectorObject> {
    let effect = ContourEffect {
        direction,
        corner: ContourCorner::Round,
        steps,
        offset_mm,
        fill_color: Color::WHITE,
        outline_color: Some(Color::BLACK),
        outline_width_mm: 0.35,
    };
    let fonts = FontEngine::default();
    build_contour_with_effect(obj, &effect, &fonts)
}

/// Builds live contour `VectorObject`s from `obj.contour` (works on shapes & live Text!).
/// For `Outside`, returns outermost-first (draw behind `obj`); for `Inside`, outermost-to-innermost (draw above `obj`).
pub fn build_live_contour_objects(obj: &VectorObject, fonts: &FontEngine) -> Vec<VectorObject> {
    let Some(ref effect) = obj.contour else {
        return Vec::new();
    };
    build_contour_with_effect(obj, effect, fonts)
}

pub fn build_contour_with_effect(
    obj: &VectorObject,
    effect: &ContourEffect,
    fonts: &FontEngine,
) -> Vec<VectorObject> {
    let steps = effect.steps.clamp(1, 20);
    let offset_mm = effect.offset_mm.abs().max(0.2);
    let mut world_path = match &obj.shape {
        ShapeKind::Text(td) => fonts.text_to_local_path(td),
        _ => obj.shape.to_local_path(),
    };
    world_path.apply_affine(obj.affine());

    let mut contours: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut current: Vec<[f64; 2]> = Vec::new();
    kurbo::flatten(world_path.iter(), 0.12, |el| match el {
        PathEl::MoveTo(p) => {
            if current.len() >= 3 {
                contours.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
            current.push([p.x, p.y]);
        }
        PathEl::LineTo(p) => current.push([p.x, p.y]),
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
    if contours.is_empty() {
        return Vec::new();
    }

    let sign = match effect.direction {
        ContourDirection::Outside => 1.0,
        ContourDirection::Inside => -1.0,
    };
    let base_fill = obj.style.solid_color().unwrap_or(Color::BLACK);

    let mut results = Vec::new();
    for step in 1..=steps {
        let dist = sign * (step as f64) * offset_mm;
        let mut offset_contours = Vec::new();
        for poly in &contours {
            if let Some(off) = offset_polygon(poly, dist, effect.corner) {
                offset_contours.push(off);
            }
        }
        if offset_contours.is_empty() {
            continue;
        }
        let mut overlay = FloatOverlay::<[f64; 2], i64>::from_subj(&offset_contours);
        let cleaned = overlay.overlay(OverlayRule::Subject, FillRule::EvenOdd);
        let vp = VectorPath::from_polygons(&cleaned);
        if vp.subpaths.is_empty() {
            continue;
        }
        let bez = vp.to_kurbo();
        let bbox = bez.bounding_box();
        let cx = (bbox.x0 + bbox.x1) / 2.0;
        let cy = (bbox.y0 + bbox.y1) / 2.0;
        let mut centered = bez;
        centered.apply_affine(Affine::translate((-cx, -cy)));
        let centered_vp = VectorPath::from_kurbo(&centered);

        let t = (step as f32) / (steps as f32);
        let step_fill = lerp_color(base_fill, effect.fill_color, t);

        let mut c_obj = VectorObject::new(
            format!("{} Contour {}", obj.name, step),
            ShapeKind::Path(centered_vp),
            cx,
            cy,
        );
        c_obj.style.fill = Some(FillStyle::Solid(step_fill));
        c_obj.style.stroke = effect
            .outline_color
            .map(|oc| StrokeStyle::solid(oc, effect.outline_width_mm.max(0.0)));
        c_obj.style.opacity = obj.style.opacity;
        results.push(c_obj);
    }

    // Outside contours should draw outermost-first so inner steps sit on top
    if effect.direction == ContourDirection::Outside {
        results.reverse();
    }
    results
}

/// Breaks a live contour into independent `Path` objects (CorelDRAW `Cmd/Ctrl+K`).
pub fn break_contour_apart(doc: &mut Document, id: Uuid, fonts: &FontEngine) -> Vec<Uuid> {
    let Some(obj) = doc.find_object(id).cloned() else {
        return Vec::new();
    };
    let Some(ref effect) = obj.contour else {
        return Vec::new();
    };
    let direction = effect.direction;
    let contour_objs = build_contour_with_effect(&obj, effect, fonts);
    if contour_objs.is_empty() {
        return Vec::new();
    }

    if let Some(target) = doc.find_object_mut(id) {
        target.contour = None;
    }

    let ids: Vec<Uuid> = contour_objs.iter().map(|o| o.id).collect();
    for layer in &mut doc.active_page_mut().layers {
        if let Some(pos) = layer.objects.iter().position(|o| o.id == id) {
            match direction {
                ContourDirection::Outside => {
                    for (offset, c) in contour_objs.into_iter().enumerate() {
                        layer.objects.insert(pos + offset, c);
                    }
                }
                ContourDirection::Inside => {
                    for (offset, c) in contour_objs.into_iter().enumerate() {
                        layer.objects.insert(pos + 1 + offset, c);
                    }
                }
            }
            return ids;
        }
    }
    Vec::new()
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color::rgba(
        mix(a.r, b.r),
        mix(a.g, b.g),
        mix(a.b, b.b),
        mix(a.a, b.a),
    )
}

fn signed_area(poly: &[[f64; 2]]) -> f64 {
    let mut area = 0.0;
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        area += a[0] * b[1] - b[0] * a[1];
    }
    area * 0.5
}

fn offset_polygon(poly: &[[f64; 2]], dist: f64, corner: ContourCorner) -> Option<Vec<[f64; 2]>> {
    let n = poly.len();
    if n < 3 {
        return None;
    }
    let area = signed_area(poly);
    let orient = if area >= 0.0 { 1.0 } else { -1.0 };
    let d = dist * orient;

    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        let prev = poly[(i + n - 1) % n];
        let curr = poly[i];
        let next = poly[(i + 1) % n];

        let e1x = curr[0] - prev[0];
        let e1y = curr[1] - prev[1];
        let l1 = e1x.hypot(e1y);
        let e2x = next[0] - curr[0];
        let e2y = next[1] - curr[1];
        let l2 = e2x.hypot(e2y);
        if l1 < 1e-6 || l2 < 1e-6 {
            continue;
        }
        let n1 = (e1y / l1, -e1x / l1);
        let n2 = (e2y / l2, -e2x / l2);

        let cross = n1.0 * n2.1 - n1.1 * n2.0;
        let is_convex_corner = (cross * d) > 0.0;

        match corner {
            ContourCorner::Round if is_convex_corner => {
                let a1 = (n1.1 * d.signum()).atan2(n1.0 * d.signum());
                let a2 = (n2.1 * d.signum()).atan2(n2.0 * d.signum());
                let mut delta = a2 - a1;
                if delta > std::f64::consts::PI {
                    delta -= std::f64::consts::TAU;
                } else if delta < -std::f64::consts::PI {
                    delta += std::f64::consts::TAU;
                }
                let arc_steps = ((delta.abs() / 0.35).ceil() as usize).clamp(2, 8);
                let r = d.abs();
                for s in 0..=arc_steps {
                    let a = a1 + delta * (s as f64 / arc_steps as f64);
                    out.push([curr[0] + a.cos() * r, curr[1] + a.sin() * r]);
                }
            }
            ContourCorner::Bevel if is_convex_corner => {
                out.push([curr[0] + n1.0 * d, curr[1] + n1.1 * d]);
                out.push([curr[0] + n2.0 * d, curr[1] + n2.1 * d]);
            }
            _ => {
                let bx = n1.0 + n2.0;
                let by = n1.1 + n2.1;
                let bl = bx.hypot(by);
                if bl < 1e-5 {
                    out.push([curr[0] + n1.0 * d, curr[1] + n1.1 * d]);
                } else {
                    let ux = bx / bl;
                    let uy = by / bl;
                    let cos_half = (ux * n1.0 + uy * n1.1).max(0.35);
                    let scale = d / cos_half;
                    out.push([curr[0] + ux * scale, curr[1] + uy * scale]);
                }
            }
        }
    }
    if out.len() >= 3 {
        Some(out)
    } else {
        None
    }
}

/// Attaches a `ShapeKind::Text` object non-destructively onto `path_obj`'s curve (Live Fit Text to Path).
pub fn attach_text_to_path(text_obj: &mut VectorObject, path_obj: &VectorObject) -> bool {
    let ShapeKind::Text(ref mut td) = text_obj.shape else {
        return false;
    };
    let local_path = VectorPath::from_kurbo(&path_obj.shape.to_local_path());
    if local_path.subpaths.is_empty() {
        return false;
    }
    td.on_path = Some(crate::shape::TextOnPath {
        path: local_path,
        distance_mm: 2.0,
        offset_ratio: 0.0,
        flip_side: false,
        letter_spacing_mm: 0.0,
    });
    text_obj.set_affine(path_obj.affine());
    true
}

/// Detaches `on_path` from a `ShapeKind::Text` object so it returns to straight text.
pub fn detach_text_from_path(text_obj: &mut VectorObject) -> bool {
    if let ShapeKind::Text(ref mut td) = text_obj.shape {
        if td.on_path.take().is_some() {
            return true;
        }
    }
    false
}

/// Fits a `ShapeKind::Text` object along `path_obj`'s world curve, returning a new `ShapeKind::Path`.
pub fn fit_text_to_path(
    text_obj: &VectorObject,
    path_obj: &VectorObject,
    fonts: &FontEngine,
) -> Option<VectorObject> {
    let ShapeKind::Text(ref td) = text_obj.shape else {
        return None;
    };
    let glyphs = fonts.glyph_outlines_with_advances(td);
    if glyphs.is_empty() {
        return None;
    }

    // Flatten target path into polyline
    let target_bez = path_obj.world_path();
    let mut poly: Vec<Point> = Vec::new();
    kurbo::flatten(target_bez.iter(), 0.2, |el| match el {
        PathEl::MoveTo(p) => {
            if poly.is_empty() {
                poly.push(p);
            }
        }
        PathEl::LineTo(p) => poly.push(p),
        PathEl::ClosePath => {
            if let Some(&first) = poly.first() {
                poly.push(first);
            }
        }
        _ => {}
    });
    if poly.len() < 2 {
        return None;
    }

    let mut cum_len = vec![0.0_f64; poly.len()];
    for i in 1..poly.len() {
        cum_len[i] = cum_len[i - 1] + poly[i - 1].distance(poly[i]);
    }
    let total_path_len = *cum_len.last()?;
    if total_path_len < 1.0 {
        return None;
    }

    let mut combined = BezPath::new();
    let mut cursor_dist = 0.0_f64;
    for (mut gpath, adv) in glyphs {
        let mid_dist = (cursor_dist + adv / 2.0).min(total_path_len);
        let (pos, angle) = sample_polyline(&poly, &cum_len, mid_dist);
        let xf = Affine::translate((pos.x, pos.y)) * Affine::rotate(angle);
        gpath.apply_affine(xf);
        combined.extend(gpath.elements().iter().copied());
        cursor_dist += adv;
    }

    let bbox = combined.bounding_box();
    let cx = (bbox.x0 + bbox.x1) / 2.0;
    let cy = (bbox.y0 + bbox.y1) / 2.0;
    combined.apply_affine(Affine::translate((-cx, -cy)));
    let vp = VectorPath::from_kurbo(&combined);
    if vp.subpaths.is_empty() {
        return None;
    }

    let mut out = VectorObject::new(
        format!("{} (on Path)", text_obj.name),
        ShapeKind::Path(vp),
        cx,
        cy,
    );
    out.style = text_obj.style.clone();
    Some(out)
}

fn sample_polyline(poly: &[Point], cum: &[f64], dist: f64) -> (Point, f64) {
    let idx = match cum.binary_search_by(|d| d.partial_cmp(&dist).unwrap()) {
        Ok(i) => i.min(poly.len() - 2),
        Err(i) => i.saturating_sub(1).min(poly.len() - 2),
    };
    let seg_len = (cum[idx + 1] - cum[idx]).max(1e-6);
    let t = ((dist - cum[idx]) / seg_len).clamp(0.0, 1.0);
    let a = poly[idx];
    let b = poly[idx + 1];
    let pos = a.lerp(b, t);
    let angle = (b.y - a.y).atan2(b.x - a.x);
    (pos, angle)
}

fn extract_world_subpaths(obj: &VectorObject, fonts: &FontEngine) -> Vec<(Vec<Point>, bool)> {
    let mut bez = match &obj.shape {
        ShapeKind::Text(td) => fonts.text_to_local_path(td),
        _ => obj.shape.to_local_path(),
    };
    bez.apply_affine(obj.affine());

    let mut result: Vec<(Vec<Point>, bool)> = Vec::new();
    let mut cur: Vec<Point> = Vec::new();
    let mut closed = false;

    kurbo::flatten(bez.iter(), 0.25, |el| match el {
        PathEl::MoveTo(p) => {
            if cur.len() >= 2 {
                result.push((std::mem::take(&mut cur), closed));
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
        result.push((cur, closed));
    }
    result
}

fn resample_polyline(pts: &[Point], count: usize) -> Vec<Point> {
    if pts.len() < 2 || count < 2 {
        return pts.to_vec();
    }
    let mut cum = vec![0.0_f64; pts.len()];
    for i in 1..pts.len() {
        cum[i] = cum[i - 1] + pts[i - 1].distance(pts[i]);
    }
    let total = *cum.last().unwrap_or(&0.0);
    if total < 1e-5 {
        return vec![pts[0]; count];
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let d = total * (i as f64) / ((count - 1) as f64);
        let (p, _) = sample_polyline(pts, &cum, d);
        out.push(p);
    }
    out
}

/// CorelDRAW Blend Tool: creates a `Group` of `steps` smoothly morphed intermediate objects
/// (interpolating geometry, fill color, outline color/width, and opacity) between `obj_a` and `obj_b`.
pub fn create_blend(
    obj_a: &VectorObject,
    obj_b: &VectorObject,
    fonts: &FontEngine,
    steps: usize,
) -> Option<VectorObject> {
    let steps = steps.clamp(1, 50);
    let subs_a = extract_world_subpaths(obj_a, fonts);
    let subs_b = extract_world_subpaths(obj_b, fonts);
    if subs_a.is_empty() || subs_b.is_empty() {
        return None;
    }

    let sub_count = subs_a.len().max(subs_b.len());
    let sample_n = 64usize;
    let resampled_a: Vec<(Vec<Point>, bool)> = (0..sub_count)
        .map(|i| {
            let (ref pts, cl) = subs_a[i % subs_a.len()];
            (resample_polyline(pts, sample_n), cl)
        })
        .collect();
    let resampled_b: Vec<(Vec<Point>, bool)> = (0..sub_count)
        .map(|i| {
            let (ref pts, cl) = subs_b[i % subs_b.len()];
            (resample_polyline(pts, sample_n), cl)
        })
        .collect();

    let fill_a = obj_a.style.fill.as_ref().map(|f| match f {
        FillStyle::Solid(c) => *c,
        FillStyle::Fountain(ff) => ff.start_color,
        FillStyle::Pattern(pat) => pat.foreground,
        FillStyle::Mesh(m) => m.top_left,
    });
    let fill_b = obj_b.style.fill.as_ref().map(|f| match f {
        FillStyle::Solid(c) => *c,
        FillStyle::Fountain(ff) => ff.start_color,
        FillStyle::Pattern(pat) => pat.foreground,
        FillStyle::Mesh(m) => m.top_left,
    });

    let mut children = Vec::with_capacity(steps);
    for step in 1..=steps {
        let t = step as f64 / (steps + 1) as f64;
        let mut bez = BezPath::new();
        for s in 0..sub_count {
            let (ref pa, cl_a) = resampled_a[s];
            let (ref pb, cl_b) = resampled_b[s];
            for k in 0..sample_n {
                let p = pa[k].lerp(pb[k], t);
                if k == 0 {
                    bez.move_to(p);
                } else {
                    bez.line_to(p);
                }
            }
            if cl_a || cl_b {
                bez.close_path();
            }
        }
        let bbox = bez.bounding_box();
        let cx = (bbox.x0 + bbox.x1) * 0.5;
        let cy = (bbox.y0 + bbox.y1) * 0.5;
        bez.apply_affine(Affine::translate((-cx, -cy)));
        let vp = VectorPath::from_kurbo(&bez);

        let mut item = VectorObject::new(format!("Blend {}", step), ShapeKind::Path(vp), cx, cy);
        item.style.fill = match (fill_a, fill_b) {
            (Some(ca), Some(cb)) => Some(FillStyle::Solid(lerp_color(ca, cb, t as f32))),
            (Some(ca), None) => Some(FillStyle::Solid(ca)),
            (None, Some(cb)) => Some(FillStyle::Solid(cb)),
            (None, None) => None,
        };
        item.style.stroke = match (&obj_a.style.stroke, &obj_b.style.stroke) {
            (Some(sa), Some(sb)) => Some(StrokeStyle {
                color: lerp_color(sa.color, sb.color, t as f32),
                width_mm: sa.width_mm + (sb.width_mm - sa.width_mm) * t,
                dash_pattern: sa.dash_pattern.clone(),
                cap: sa.cap,
                join: sa.join,
                behind_fill: sa.behind_fill,
                scale_with_object: sa.scale_with_object,
                start_arrow: sa.start_arrow,
                end_arrow: sa.end_arrow,
            }),
            (Some(sa), None) => Some(sa.clone()),
            (None, Some(sb)) => Some(sb.clone()),
            (None, None) => None,
        };
        item.style.opacity =
            obj_a.style.opacity + (obj_b.style.opacity - obj_a.style.opacity) * t as f32;
        children.push(item);
    }

    let mut group = VectorObject::new(
        format!("Blend ({} steps)", steps),
        ShapeKind::Group(children),
        0.0,
        0.0,
    );
    group.style.stroke = None;
    Some(group)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvelopePreset {
    ArcUp,
    ArcDown,
    Wave,
    Bulge,
    Pinch,
    PerspectiveTop,
    PerspectiveBottom,
    PerspectiveRight,
    PerspectiveLeft,
}

pub(crate) fn warp_point(
    pt: Point,
    bounds: kurbo::Rect,
    preset: EnvelopePreset,
    strength: f64,
) -> Point {
    let w = bounds.width().max(1.0);
    let h = bounds.height().max(1.0);
    let cx = (bounds.x0 + bounds.x1) * 0.5;
    let cy = (bounds.y0 + bounds.y1) * 0.5;
    let u = ((pt.x - cx) / (w * 0.5)).clamp(-1.0, 1.0);
    let v = ((pt.y - cy) / (h * 0.5)).clamp(-1.0, 1.0);
    let s = strength.clamp(-1.0, 1.0);

    match preset {
        EnvelopePreset::ArcUp => Point::new(pt.x, pt.y - s * h * 0.5 * (1.0 - u * u)),
        EnvelopePreset::ArcDown => Point::new(pt.x, pt.y + s * h * 0.5 * (1.0 - u * u)),
        EnvelopePreset::Wave => {
            Point::new(pt.x, pt.y + s * h * 0.35 * (u * std::f64::consts::PI).sin())
        }
        EnvelopePreset::Bulge => {
            let factor = 1.0 + s * 0.55 * (1.0 - u * u);
            Point::new(pt.x, cy + (pt.y - cy) * factor)
        }
        EnvelopePreset::Pinch => {
            let factor = (1.0 - s * 0.55 * (1.0 - u * u)).max(0.15);
            Point::new(pt.x, cy + (pt.y - cy) * factor)
        }
        EnvelopePreset::PerspectiveTop => {
            let sx = (1.0 - s * 0.55 * (1.0 - v) * 0.5).max(0.15);
            Point::new(cx + (pt.x - cx) * sx, pt.y)
        }
        EnvelopePreset::PerspectiveBottom => {
            let sx = (1.0 - s * 0.55 * (1.0 + v) * 0.5).max(0.15);
            Point::new(cx + (pt.x - cx) * sx, pt.y)
        }
        EnvelopePreset::PerspectiveRight => {
            let sy = (1.0 - s * 0.55 * (1.0 + u) * 0.5).max(0.15);
            Point::new(pt.x, cy + (pt.y - cy) * sy)
        }
        EnvelopePreset::PerspectiveLeft => {
            let sy = (1.0 - s * 0.55 * (1.0 - u) * 0.5).max(0.15);
            Point::new(pt.x, cy + (pt.y - cy) * sy)
        }
    }
}

fn subdivide_and_warp_bez(
    bez: &BezPath,
    bounds: kurbo::Rect,
    preset: EnvelopePreset,
    strength: f64,
) -> BezPath {
    let max_seg = (bounds.width().max(bounds.height()) / 24.0).clamp(0.5, 4.0);
    let mut out = BezPath::new();
    let mut last_pt: Option<Point> = None;

    kurbo::flatten(bez.iter(), 0.25, |el| match el {
        PathEl::MoveTo(p) => {
            out.move_to(warp_point(p, bounds, preset, strength));
            last_pt = Some(p);
        }
        PathEl::LineTo(p) => {
            if let Some(prev) = last_pt {
                let d = prev.distance(p);
                let n = ((d / max_seg).ceil() as usize).clamp(1, 32);
                for i in 1..=n {
                    let q = prev.lerp(p, i as f64 / n as f64);
                    out.line_to(warp_point(q, bounds, preset, strength));
                }
            } else {
                out.line_to(warp_point(p, bounds, preset, strength));
            }
            last_pt = Some(p);
        }
        PathEl::ClosePath => {
            out.close_path();
        }
        _ => {}
    });
    out
}

fn warp_object_with_bounds(
    obj: &VectorObject,
    parent_aff: Affine,
    bounds: kurbo::Rect,
    fonts: &FontEngine,
    preset: EnvelopePreset,
    strength: f64,
) -> Option<VectorObject> {
    let aff = parent_aff * obj.affine();
    if let ShapeKind::Group(ref children) = obj.shape {
        let warped_children: Vec<VectorObject> = children
            .iter()
            .filter_map(|c| warp_object_with_bounds(c, aff, bounds, fonts, preset, strength))
            .collect();
        if warped_children.is_empty() {
            return None;
        }
        let mut g = VectorObject::new(
            format!("{} (Warped)", obj.name),
            ShapeKind::Group(warped_children),
            0.0,
            0.0,
        );
        g.style.stroke = None;
        return Some(g);
    }
    if matches!(obj.shape, ShapeKind::Bitmap(_)) {
        return None;
    }

    let mut bez = match &obj.shape {
        ShapeKind::Text(td) => fonts.text_to_local_path(td),
        _ => obj.shape.to_local_path(),
    };
    bez.apply_affine(aff);

    let mut warped = subdivide_and_warp_bez(&bez, bounds, preset, strength);
    let wb = warped.bounding_box();
    let cx = (wb.x0 + wb.x1) * 0.5;
    let cy = (wb.y0 + wb.y1) * 0.5;
    warped.apply_affine(Affine::translate((-cx, -cy)));
    let vp = VectorPath::from_kurbo(&warped);
    if vp.subpaths.is_empty() {
        return None;
    }

    let mut out = VectorObject::new(
        format!("{} (Warped)", obj.name),
        ShapeKind::Path(vp),
        cx,
        cy,
    );
    out.style = obj.style.clone();
    Some(out)
}

/// CorelDRAW Envelope / Perspective Warp: deforms a vector object (including Text & Groups)
/// using an arc, wave, bulge, pinch, or 4-side perspective preset.
pub fn apply_envelope_warp(
    obj: &VectorObject,
    fonts: &FontEngine,
    preset: EnvelopePreset,
    strength: f64,
) -> Option<VectorObject> {
    let bounds = fonts.object_world_bounds(obj);
    warp_object_with_bounds(obj, Affine::IDENTITY, bounds, fonts, preset, strength)
}

/// Builds a solid 3D extruded vector silhouette (`BlockShadow`) behind `obj`.
pub fn build_block_shadow_object(obj: &VectorObject, fonts: &FontEngine) -> Option<VectorObject> {
    let bs = obj.block_shadow.as_ref()?;
    if bs.offset_x_mm.hypot(bs.offset_y_mm) < 0.05 {
        return None;
    }
    if matches!(obj.shape, ShapeKind::Bitmap(_) | ShapeKind::Group(_)) {
        return None;
    }

    let mut bez = match &obj.shape {
        ShapeKind::Text(td) => fonts.text_to_local_path(td),
        _ => obj.shape.to_local_path(),
    };
    bez.apply_affine(obj.affine());

    let mut contours: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut cur: Vec<[f64; 2]> = Vec::new();
    kurbo::flatten(bez.iter(), 0.25, |el| match el {
        PathEl::MoveTo(p) => {
            if cur.len() >= 3 {
                contours.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
            cur.push([p.x, p.y]);
        }
        PathEl::LineTo(p) => {
            if cur
                .last()
                .map(|q| (q[0] - p.x).hypot(q[1] - p.y) > 1e-3)
                .unwrap_or(true)
            {
                cur.push([p.x, p.y]);
            }
        }
        PathEl::ClosePath => {
            if cur.len() >= 3 {
                contours.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
        _ => {}
    });
    if cur.len() >= 3 {
        contours.push(cur);
    }
    if contours.is_empty() {
        return None;
    }

    let dx = bs.offset_x_mm;
    let dy = bs.offset_y_mm;
    let mut pieces: Vec<Vec<[f64; 2]>> = Vec::new();

    for poly in &contours {
        // Original face + shifted end face
        pieces.push(poly.clone());
        let shifted: Vec<[f64; 2]> = poly.iter().map(|p| [p[0] + dx, p[1] + dy]).collect();
        pieces.push(shifted);

        // Extruded side quads connecting every edge to its shifted copy
        let n = poly.len();
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            let a2 = [a[0] + dx, a[1] + dy];
            let b2 = [b[0] + dx, b[1] + dy];
            // Skip degenerate quads collinear with extrusion direction
            let cross = (b[0] - a[0]) * dy - (b[1] - a[1]) * dx;
            if cross.abs() > 1e-4 {
                if cross > 0.0 {
                    pieces.push(vec![a, b, b2, a2]);
                } else {
                    pieces.push(vec![a, a2, b2, b]);
                }
            }
        }
    }

    let empty_clip: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut overlay =
        i_overlay::float::overlay::FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(
            &pieces,
            &empty_clip,
        );
    let unified = overlay.overlay(
        i_overlay::core::overlay_rule::OverlayRule::Subject,
        i_overlay::core::fill_rule::FillRule::NonZero,
    );
    let vp = VectorPath::from_polygons(&unified);
    if vp.subpaths.is_empty() {
        return None;
    }

    let mut out_bez = vp.to_kurbo();
    let bbox = out_bez.bounding_box();
    let cx = (bbox.x0 + bbox.x1) * 0.5;
    let cy = (bbox.y0 + bbox.y1) * 0.5;
    out_bez.apply_affine(Affine::translate((-cx, -cy)));
    let centered_vp = VectorPath::from_kurbo(&out_bez);

    let mut bs_obj = VectorObject::new(
        format!("{} (Block Shadow)", obj.name),
        ShapeKind::Path(centered_vp),
        cx,
        cy,
    );
    bs_obj.style.fill = Some(FillStyle::Solid(bs.color));
    bs_obj.style.stroke = None;
    bs_obj.style.opacity = obj.style.opacity;
    Some(bs_obj)
}

/// Breaks a live Block Shadow into a standalone vector object placed directly behind `id`.
pub fn break_block_shadow_apart(
    doc: &mut Document,
    id: uuid::Uuid,
    fonts: &FontEngine,
) -> Option<uuid::Uuid> {
    let obj = doc.find_object(id)?.clone();
    let shadow_obj = build_block_shadow_object(&obj, fonts)?;
    let sid = shadow_obj.id;

    for layer in &mut doc.active_page_mut().layers {
        if let Some(pos) = layer.objects.iter().position(|o| o.id == id) {
            layer.objects[pos].block_shadow = None;
            layer.objects.insert(pos, shadow_obj);
            return Some(sid);
        }
    }
    None
}

/// CorelDRAW Artistic Media / Calligraphic Pen: sweeps a flat angled nib along `pts`
/// and unions the ribbon into a clean closed filled vector curve.
pub fn build_calligraphic_stroke_path(
    pts: &[Point],
    nib_width_mm: f64,
    nib_angle_deg: f64,
) -> Option<(VectorPath, Point)> {
    if pts.len() < 2 {
        return None;
    }
    let hw = (nib_width_mm.max(0.5)) * 0.5;
    let rad = nib_angle_deg.to_radians();
    let nx = rad.cos() * hw;
    let ny = rad.sin() * hw;

    let mut quads: Vec<Vec<[f64; 2]>> = Vec::new();
    for win in pts.windows(2) {
        let a = win[0];
        let b = win[1];
        if a.distance(b) < 0.05 {
            continue;
        }
        let al = [a.x - nx, a.y - ny];
        let ar = [a.x + nx, a.y + ny];
        let bl = [b.x - nx, b.y - ny];
        let br = [b.x + nx, b.y + ny];
        // Build convex hull / oriented quad for this segment
        let cross = (b.x - a.x) * (ar[1] - al[1]) - (b.y - a.y) * (ar[0] - al[0]);
        if cross.abs() > 1e-4 {
            if cross > 0.0 {
                quads.push(vec![al, bl, br, ar]);
            } else {
                quads.push(vec![al, ar, br, bl]);
            }
        } else {
            // Stroke moving nearly parallel to nib: add tiny thin quad so stroke stays continuous
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let len = dx.hypot(dy).max(1e-4);
            let px = -dy / len * 0.25;
            let py = dx / len * 0.25;
            quads.push(vec![
                [a.x + px, a.y + py],
                [b.x + px, b.y + py],
                [b.x - px, b.y - py],
                [a.x - px, a.y - py],
            ]);
        }
    }
    if quads.is_empty() {
        return None;
    }

    let empty_clip: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut overlay =
        i_overlay::float::overlay::FloatOverlay::<[f64; 2], i64>::from_subj_and_clip(
            &quads,
            &empty_clip,
        );
    let unified = overlay.overlay(
        i_overlay::core::overlay_rule::OverlayRule::Subject,
        i_overlay::core::fill_rule::FillRule::NonZero,
    );
    let vp = VectorPath::from_polygons(&unified);
    if vp.subpaths.is_empty() {
        return None;
    }

    let mut bez = vp.to_kurbo();
    let bbox = bez.bounding_box();
    let cx = (bbox.x0 + bbox.x1) * 0.5;
    let cy = (bbox.y0 + bbox.y1) * 0.5;
    bez.apply_affine(Affine::translate((-cx, -cy)));
    Some((VectorPath::from_kurbo(&bez), Point::new(cx, cy)))
}

/// CorelDRAW Parallel Dimension Tool: builds a grouped vector dimension line with
/// double arrowheads, perpendicular witness ticks, and an auto-formatted measurement label.
pub fn build_parallel_dimension_object(
    p0: Point,
    p1: Point,
    unit: crate::document::Unit,
    font_family: &str,
) -> Option<VectorObject> {
    let dist_mm = p0.distance(p1);
    if dist_mm < 1.0 {
        return None;
    }

    let label = match unit {
        crate::document::Unit::Millimeters => format!("{:.1} mm", dist_mm),
        crate::document::Unit::Centimeters => format!("{:.2} cm", dist_mm / 10.0),
        crate::document::Unit::Pixels => format!("{:.0} px", dist_mm * 96.0 / 25.4),
    };

    let mid = p0.lerp(p1, 0.5);
    let dx = p1.x - p0.x;
    let dy = p1.y - p0.y;
    let ux = dx / dist_mm;
    let uy = dy / dist_mm;
    // Perpendicular unit vector
    let nx = -uy;
    let ny = ux;
    let tick = 3.5;

    // 1. Main dimension line with both-end Triangle arrowheads
    let main_vp = VectorPath {
        subpaths: vec![SubPath {
            nodes: vec![
                Node::corner(p0.x - mid.x, p0.y - mid.y),
                Node::corner(p1.x - mid.x, p1.y - mid.y),
            ],
            closed: false,
        }],
    };
    let mut main_line = VectorObject::new("Dimension Line", ShapeKind::Path(main_vp), mid.x, mid.y);
    main_line.style.fill = None;
    main_line.style.stroke = Some(StrokeStyle {
        color: Color::rgb(30, 34, 42),
        width_mm: 0.4,
        dash_pattern: Vec::new(),
        cap: crate::shape::LineCap::Butt,
        join: crate::shape::LineJoin::Miter,
        behind_fill: false,
        scale_with_object: false,
        start_arrow: crate::shape::ArrowheadStyle::Triangle,
        end_arrow: crate::shape::ArrowheadStyle::Triangle,
    });

    // 2. Witness extension ticks at p0 and p1
    let ticks_vp = VectorPath {
        subpaths: vec![
            SubPath {
                nodes: vec![
                    Node::corner(p0.x - mid.x - nx * tick, p0.y - mid.y - ny * tick),
                    Node::corner(p0.x - mid.x + nx * tick, p0.y - mid.y + ny * tick),
                ],
                closed: false,
            },
            SubPath {
                nodes: vec![
                    Node::corner(p1.x - mid.x - nx * tick, p1.y - mid.y - ny * tick),
                    Node::corner(p1.x - mid.x + nx * tick, p1.y - mid.y + ny * tick),
                ],
                closed: false,
            },
        ],
    };
    let mut ticks_obj = VectorObject::new("Witness Ticks", ShapeKind::Path(ticks_vp), mid.x, mid.y);
    ticks_obj.style.fill = None;
    ticks_obj.style.stroke = Some(StrokeStyle::solid(Color::rgb(30, 34, 42), 0.3));

    // 3. Measurement text label slightly offset above the dimension line, kept upright
    let mut angle_rad = dy.atan2(dx);
    let mut label_nx = nx;
    let mut label_ny = ny;
    if angle_rad > std::f64::consts::FRAC_PI_2 || angle_rad < -std::f64::consts::FRAC_PI_2 {
        angle_rad += std::f64::consts::PI;
        label_nx = -label_nx;
        label_ny = -label_ny;
    }
    let text_offset = 4.2;
    let tx = mid.x - label_nx * text_offset;
    let ty = mid.y - label_ny * text_offset;
    let mut text_obj = VectorObject::new(
        format!("Dim {}", label),
        ShapeKind::Text(crate::shape::TextData {
            content: label.clone(),
            font_family: font_family.to_string(),
            font_size_mm: 4.5,
            bold: false,
            italic: false,
            align: crate::shape::TextAlign::Center,
            line_height: 1.2,
            letter_spacing_mm: 0.0,
            frame_width_mm: None,
            on_path: None,
        }),
        tx,
        ty,
    );
    text_obj.style.fill = Some(FillStyle::Solid(Color::rgb(30, 34, 42)));
    text_obj.style.stroke = None;
    text_obj.rotate_around_pivot(angle_rad);

    let mut group = VectorObject::new(
        format!("Dimension ({})", label),
        ShapeKind::Group(vec![ticks_obj, main_line, text_obj]),
        0.0,
        0.0,
    );
    group.style.stroke = None;
    Some(group)
}

/// CorelDRAW Table Tool: creates a grouped vector grid of `cols x rows` cells
/// with a lightly shaded header row and crisp cell borders.
pub fn build_table_object(
    cols: usize,
    rows: usize,
    width_mm: f64,
    height_mm: f64,
    cx: f64,
    cy: f64,
) -> VectorObject {
    let cols = cols.clamp(1, 24);
    let rows = rows.clamp(1, 40);
    let w = width_mm.max(10.0);
    let h = height_mm.max(6.0);
    let cell_w = w / cols as f64;
    let cell_h = h / rows as f64;
    let x0 = -w * 0.5;
    let y0 = -h * 0.5;

    let mut cells = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let cell_cx = x0 + (c as f64 + 0.5) * cell_w;
            let cell_cy = y0 + (r as f64 + 0.5) * cell_h;
            let mut cell = VectorObject::new(
                format!("Cell R{}C{}", r + 1, c + 1),
                ShapeKind::rect(cell_w, cell_h),
                cell_cx,
                cell_cy,
            );
            cell.style.fill = Some(FillStyle::Solid(if r == 0 && rows > 1 {
                Color::rgb(232, 236, 242)
            } else {
                Color::WHITE
            }));
            cell.style.stroke = Some(StrokeStyle::solid(Color::rgb(50, 54, 62), 0.35));
            cells.push(cell);
        }
    }

    let mut group = VectorObject::new(
        format!("Table ({}x{})", cols, rows),
        ShapeKind::Group(cells),
        cx,
        cy,
    );
    group.style.stroke = None;
    group
}

/// CorelDRAW-style Common Shapes (Arrows, Banners, Callouts, Basic & Flowchart shapes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CommonShapePreset {
    ArrowRight,
    ArrowDouble,
    BannerRibbon,
    CalloutSpeech,
    CalloutRounded,
    Heart,
    PlusCross,
    BurstBadge,
    Diamond,
    Trapezoid,
}

impl CommonShapePreset {
    pub const ALL: [CommonShapePreset; 10] = [
        CommonShapePreset::ArrowRight,
        CommonShapePreset::ArrowDouble,
        CommonShapePreset::BannerRibbon,
        CommonShapePreset::CalloutSpeech,
        CommonShapePreset::CalloutRounded,
        CommonShapePreset::Heart,
        CommonShapePreset::PlusCross,
        CommonShapePreset::BurstBadge,
        CommonShapePreset::Diamond,
        CommonShapePreset::Trapezoid,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CommonShapePreset::ArrowRight => "Arrow Right",
            CommonShapePreset::ArrowDouble => "Double Arrow",
            CommonShapePreset::BannerRibbon => "Banner Ribbon",
            CommonShapePreset::CalloutSpeech => "Speech Callout",
            CommonShapePreset::CalloutRounded => "Rounded Callout",
            CommonShapePreset::Heart => "Heart",
            CommonShapePreset::PlusCross => "Plus / Cross",
            CommonShapePreset::BurstBadge => "Promo Burst (16pt)",
            CommonShapePreset::Diamond => "Diamond (Flowchart)",
            CommonShapePreset::Trapezoid => "Trapezoid",
        }
    }
}

/// Builds a centered local `BezPath` (width `w_mm`, height `h_mm`) for a Common Shape preset.
pub fn build_common_shape_path(preset: CommonShapePreset, w_mm: f64, h_mm: f64) -> BezPath {
    let hw = (w_mm.abs() * 0.5).max(1.0);
    let hh = (h_mm.abs() * 0.5).max(1.0);
    let pt = |nx: f64, ny: f64| Point::new(nx * hw, ny * hh);
    let mut bez = BezPath::new();

    match preset {
        CommonShapePreset::ArrowRight => {
            bez.move_to(pt(-1.0, -0.42));
            bez.line_to(pt(0.18, -0.42));
            bez.line_to(pt(0.18, -1.0));
            bez.line_to(pt(1.0, 0.0));
            bez.line_to(pt(0.18, 1.0));
            bez.line_to(pt(0.18, 0.42));
            bez.line_to(pt(-1.0, 0.42));
            bez.close_path();
        }
        CommonShapePreset::ArrowDouble => {
            bez.move_to(pt(-1.0, 0.0));
            bez.line_to(pt(-0.38, -1.0));
            bez.line_to(pt(-0.38, -0.42));
            bez.line_to(pt(0.38, -0.42));
            bez.line_to(pt(0.38, -1.0));
            bez.line_to(pt(1.0, 0.0));
            bez.line_to(pt(0.38, 1.0));
            bez.line_to(pt(0.38, 0.42));
            bez.line_to(pt(-0.38, 0.42));
            bez.line_to(pt(-0.38, 1.0));
            bez.close_path();
        }
        CommonShapePreset::BannerRibbon => {
            // Classic forked ribbon banner
            bez.move_to(pt(-1.0, -0.75));
            bez.line_to(pt(1.0, -0.75));
            bez.line_to(pt(0.78, 0.0));
            bez.line_to(pt(1.0, 0.75));
            bez.line_to(pt(-1.0, 0.75));
            bez.line_to(pt(-0.78, 0.0));
            bez.close_path();
        }
        CommonShapePreset::CalloutSpeech => {
            bez.move_to(pt(-1.0, -1.0));
            bez.line_to(pt(1.0, -1.0));
            bez.line_to(pt(1.0, 0.48));
            bez.line_to(pt(-0.08, 0.48));
            bez.line_to(pt(-0.55, 1.0));
            bez.line_to(pt(-0.42, 0.48));
            bez.line_to(pt(-1.0, 0.48));
            bez.close_path();
        }
        CommonShapePreset::CalloutRounded => {
            let rx = (hw * 0.22).min(hh * 0.35);
            let ry = rx;
            let top = -hh;
            let bot = hh * 0.48;
            bez.move_to(Point::new(-hw + rx, top));
            bez.line_to(Point::new(hw - rx, top));
            bez.quad_to(Point::new(hw, top), Point::new(hw, top + ry));
            bez.line_to(Point::new(hw, bot - ry));
            bez.quad_to(Point::new(hw, bot), Point::new(hw - rx, bot));
            bez.line_to(Point::new(-hw * 0.08, bot));
            bez.line_to(Point::new(-hw * 0.55, hh));
            bez.line_to(Point::new(-hw * 0.42, bot));
            bez.line_to(Point::new(-hw + rx, bot));
            bez.quad_to(Point::new(-hw, bot), Point::new(-hw, bot - ry));
            bez.line_to(Point::new(-hw, top + ry));
            bez.quad_to(Point::new(-hw, top), Point::new(-hw + rx, top));
            bez.close_path();
        }
        CommonShapePreset::Heart => {
            bez.move_to(pt(0.0, 1.0));
            bez.curve_to(pt(-0.15, 0.78), pt(-1.0, 0.32), pt(-1.0, -0.32));
            bez.curve_to(pt(-1.0, -0.92), pt(-0.32, -1.08), pt(0.0, -0.52));
            bez.curve_to(pt(0.32, -1.08), pt(1.0, -0.92), pt(1.0, -0.32));
            bez.curve_to(pt(1.0, 0.32), pt(0.15, 0.78), pt(0.0, 1.0));
            bez.close_path();
        }
        CommonShapePreset::PlusCross => {
            let a = 0.36;
            bez.move_to(pt(-a, -1.0));
            bez.line_to(pt(a, -1.0));
            bez.line_to(pt(a, -a));
            bez.line_to(pt(1.0, -a));
            bez.line_to(pt(1.0, a));
            bez.line_to(pt(a, a));
            bez.line_to(pt(a, 1.0));
            bez.line_to(pt(-a, 1.0));
            bez.line_to(pt(-a, a));
            bez.line_to(pt(-1.0, a));
            bez.line_to(pt(-1.0, -a));
            bez.line_to(pt(-a, -a));
            bez.close_path();
        }
        CommonShapePreset::BurstBadge => {
            let pts = 16usize;
            for i in 0..(pts * 2) {
                let ang = -std::f64::consts::FRAC_PI_2
                    + (i as f64) * std::f64::consts::PI / (pts as f64);
                let r = if i % 2 == 0 { 1.0 } else { 0.76 };
                let p = Point::new(ang.cos() * hw * r, ang.sin() * hh * r);
                if i == 0 {
                    bez.move_to(p);
                } else {
                    bez.line_to(p);
                }
            }
            bez.close_path();
        }
        CommonShapePreset::Diamond => {
            bez.move_to(pt(0.0, -1.0));
            bez.line_to(pt(1.0, 0.0));
            bez.line_to(pt(0.0, 1.0));
            bez.line_to(pt(-1.0, 0.0));
            bez.close_path();
        }
        CommonShapePreset::Trapezoid => {
            bez.move_to(pt(-0.65, -1.0));
            bez.line_to(pt(0.65, -1.0));
            bez.line_to(pt(1.0, 1.0));
            bez.line_to(pt(-1.0, 1.0));
            bez.close_path();
        }
    }
    bez
}

/// Builds a `VectorObject` for a CorelDRAW Common Shape preset.
pub fn build_common_shape_object(
    preset: CommonShapePreset,
    w_mm: f64,
    h_mm: f64,
    cx_mm: f64,
    cy_mm: f64,
) -> VectorObject {
    let bez = build_common_shape_path(preset, w_mm, h_mm);
    let vp = VectorPath::from_kurbo(&bez);
    VectorObject::new(preset.label(), ShapeKind::Path(vp), cx_mm, cy_mm)
}

/// CorelDRAW Spiral Tool mode: Symmetrical (Archimedean) or Logarithmic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SpiralKind {
    Symmetrical,
    Logarithmic,
}

/// Builds a centered local `BezPath` for a CorelDRAW Spiral (`A`).
pub fn build_spiral_path(
    kind: SpiralKind,
    revolutions: usize,
    expansion_pct: f64,
    w_mm: f64,
    h_mm: f64,
) -> BezPath {
    let revs = revolutions.clamp(1, 20);
    let rx = (w_mm.abs() * 0.5).max(1.0);
    let ry = (h_mm.abs() * 0.5).max(1.0);
    let steps_per_rev = 24usize;
    let total_steps = revs * steps_per_rev;
    let k = (expansion_pct.clamp(1.0, 100.0) / 100.0) * 3.5;

    let mut bez = BezPath::new();
    for i in 0..=total_steps {
        let t = i as f64 / total_steps as f64;
        let theta = t * (revs as f64) * std::f64::consts::TAU;
        let r_norm = match kind {
            SpiralKind::Symmetrical => t,
            SpiralKind::Logarithmic => {
                if k < 1e-4 {
                    t
                } else {
                    ((k * t).exp() - 1.0) / (k.exp() - 1.0)
                }
            }
        };
        let p = Point::new(theta.cos() * rx * r_norm, theta.sin() * ry * r_norm);
        if i == 0 {
            bez.move_to(p);
        } else {
            bez.line_to(p);
        }
    }
    bez
}

/// Builds an open-curve `VectorObject` for a CorelDRAW Spiral (`A`).
pub fn build_spiral_object(
    kind: SpiralKind,
    revolutions: usize,
    expansion_pct: f64,
    w_mm: f64,
    h_mm: f64,
    cx_mm: f64,
    cy_mm: f64,
) -> VectorObject {
    let bez = build_spiral_path(kind, revolutions, expansion_pct, w_mm, h_mm);
    let vp = VectorPath::from_kurbo(&bez);
    let mut obj = VectorObject::new(
        format!("Spiral ({} rev)", revolutions.clamp(1, 20)),
        ShapeKind::Path(vp),
        cx_mm,
        cy_mm,
    );
    obj.style.fill = None;
    obj.style.stroke = Some(StrokeStyle::solid(Color::BLACK, 0.5));
    obj
}

/// Interactive CorelDRAW Sculpting Brush (`Smooth` / `Roughen`):
/// Converts `obj` to a curve if needed, subdivides segments near `brush_pt_mm`,
/// and applies either Laplacian smoothing (`roughen = false`) or jagged stamp-like roughening (`roughen = true`).
pub fn sculpt_object_with_brush(
    obj: &mut VectorObject,
    fonts: &FontEngine,
    brush_pt_mm: Point,
    radius_mm: f64,
    strength: f64,
    roughen: bool,
) -> bool {
    let radius = radius_mm.max(2.0);
    let str_clamped = strength.clamp(0.05, 1.0);
    let aff = obj.affine();
    let inv = aff.inverse();

    let mut world_bez = match &obj.shape {
        ShapeKind::Text(td) => fonts.text_to_local_path(td),
        ShapeKind::Bitmap(_) | ShapeKind::Group(_) => return false,
        _ => obj.shape.to_local_path(),
    };
    world_bez.apply_affine(aff);

    let mut subpaths: Vec<(Vec<Point>, bool)> = Vec::new();
    let mut cur_pts: Vec<Point> = Vec::new();
    kurbo::flatten(world_bez.elements().iter().copied(), 0.35, |el| match el {
        PathEl::MoveTo(p) => {
            if cur_pts.len() >= 2 {
                subpaths.push((std::mem::take(&mut cur_pts), false));
            } else {
                cur_pts.clear();
            }
            cur_pts.push(p);
        }
        PathEl::LineTo(p) => {
            cur_pts.push(p);
        }
        PathEl::ClosePath => {
            if cur_pts.len() >= 2 {
                subpaths.push((std::mem::take(&mut cur_pts), true));
            } else {
                cur_pts.clear();
            }
        }
        _ => {}
    });
    if cur_pts.len() >= 2 {
        subpaths.push((cur_pts, false));
    }
    if subpaths.is_empty() {
        return false;
    }

    let max_seg = (radius * 0.28).clamp(0.8, 3.5);
    let mut modified = false;
    let mut out_subpaths: Vec<SubPath> = Vec::with_capacity(subpaths.len());

    for (raw_pts, closed) in subpaths {
        if raw_pts.len() < 2 {
            continue;
        }
        // Subdivide long segments that pass near the brush so sculpting has enough resolution
        let mut pts: Vec<Point> = Vec::with_capacity(raw_pts.len() * 2);
        let seg_count = if closed { raw_pts.len() } else { raw_pts.len() - 1 };
        for i in 0..seg_count {
            let a = raw_pts[i];
            let b = raw_pts[(i + 1) % raw_pts.len()];
            pts.push(a);
            let len = a.distance(b);
            let mid = a.lerp(b, 0.5);
            if len > max_seg && mid.distance(brush_pt_mm) < radius * 1.4 {
                let divs = ((len / max_seg).ceil() as usize).clamp(2, 16);
                for d in 1..divs {
                    pts.push(a.lerp(b, d as f64 / divs as f64));
                }
            }
        }
        if !closed {
            if let Some(&last) = raw_pts.last() {
                pts.push(last);
            }
        }

        let n = pts.len();
        if n < 3 {
            continue;
        }

        let mut next_pts = pts.clone();
        for i in 0..n {
            if !closed && (i == 0 || i == n - 1) {
                continue;
            }
            let p = pts[i];
            let dist = p.distance(brush_pt_mm);
            if dist >= radius {
                continue;
            }
            modified = true;
            let falloff = (1.0 - dist / radius).powi(2);
            let prev_p = pts[(i + n - 1) % n];
            let next_p = pts[(i + 1) % n];
            if !roughen {
                // Smooth: Laplacian relaxation towards midpoint of neighbors
                let target = prev_p.lerp(next_p, 0.5);
                let factor = (falloff * str_clamped * 0.65).clamp(0.0, 0.8);
                next_pts[i] = p.lerp(target, factor);
            } else {
                // Roughen: deterministic high-frequency normal jitter (stamp/jagged edge)
                let tx = next_p.x - prev_p.x;
                let ty = next_p.y - prev_p.y;
                let tlen = tx.hypot(ty).max(1e-6);
                let nx = -ty / tlen;
                let ny = tx / tlen;
                let phase = ((i as f64) * 2.39996 + p.x * 0.73 + p.y * 1.17).sin();
                let amp = radius * 0.16 * str_clamped * falloff * phase;
                next_pts[i] = Point::new(p.x + nx * amp, p.y + ny * amp);
            }
        }

        let nodes: Vec<Node> = next_pts
            .into_iter()
            .map(|wp| {
                let lp = inv * wp;
                Node::corner(lp.x, lp.y)
            })
            .collect();
        out_subpaths.push(SubPath { nodes, closed });
    }

    if modified && !out_subpaths.is_empty() {
        obj.shape = ShapeKind::Path(VectorPath {
            subpaths: out_subpaths,
        });
        true
    } else {
        false
    }
}

/// Simplifies a `ShapeKind::Path` using Ramer-Douglas-Peucker node reduction (CorelDRAW Reduce Nodes).
/// Returns `Some((before_nodes, after_nodes))` if the object is a path.
pub fn reduce_path_nodes(obj: &mut VectorObject, tolerance_mm: f64) -> Option<(usize, usize)> {
    let ShapeKind::Path(ref mut vp) = obj.shape else {
        return None;
    };
    let before: usize = vp.subpaths.iter().map(|s| s.nodes.len()).sum();
    let tol = tolerance_mm.max(0.05);
    for sp in &mut vp.subpaths {
        if sp.nodes.len() <= 3 {
            continue;
        }
        let pts: Vec<Point> = sp.nodes.iter().map(|n| Point::new(n.pos[0], n.pos[1])).collect();
        if let Some((simplified, center)) = simplify_freehand_to_path(&pts, tol) {
            if let Some(mut first_sp) = simplified.subpaths.into_iter().next() {
                if first_sp.nodes.len() >= 2 {
                    for n in &mut first_sp.nodes {
                        n.pos[0] += center.x;
                        n.pos[1] += center.y;
                        if let Some(ref mut hi) = n.handle_in {
                            hi[0] += center.x;
                            hi[1] += center.y;
                        }
                        if let Some(ref mut ho) = n.handle_out {
                            ho[0] += center.x;
                            ho[1] += center.y;
                        }
                    }
                    sp.nodes = first_sp.nodes;
                }
            }
        }
    }
    let after: usize = vp.subpaths.iter().map(|s| s.nodes.len()).sum();
    Some((before, after))
}

/// Reverses node order and swaps cubic handles on all subpaths (CorelDRAW Reverse Subpath).
pub fn reverse_path_direction(obj: &mut VectorObject) -> bool {
    let ShapeKind::Path(ref mut vp) = obj.shape else {
        return false;
    };
    for sp in &mut vp.subpaths {
        sp.nodes.reverse();
        for n in &mut sp.nodes {
            std::mem::swap(&mut n.handle_in, &mut n.handle_out);
        }
    }
    true
}

/// Toggles open/closed state on all subpaths of a `ShapeKind::Path`.
pub fn toggle_path_closed(obj: &mut VectorObject) -> bool {
    let ShapeKind::Path(ref mut vp) = obj.shape else {
        return false;
    };
    let all_closed = vp.subpaths.iter().all(|s| s.closed);
    for sp in &mut vp.subpaths {
        sp.closed = !all_closed;
    }
    true
}

/// Converts an object's outline/stroke into a closed filled curve object (`Ctrl+Shift+Q`).
/// Generates an offset ribbon around each flattened subpath matching the stroke width and color.
pub fn convert_outline_to_object(obj: &VectorObject, fonts: &FontEngine) -> Option<VectorObject> {
    let st = obj.style.stroke.as_ref()?;
    if st.width_mm <= 0.01 {
        return None;
    }
    let half_w = st.width_mm * 0.5;
    let aff = obj.affine();
    let mut world_bez = match &obj.shape {
        ShapeKind::Text(td) => fonts.text_to_local_path(td),
        ShapeKind::Bitmap(_) | ShapeKind::Group(_) => return None,
        _ => obj.shape.to_local_path(),
    };
    world_bez.apply_affine(aff);

    let mut subpaths: Vec<(Vec<Point>, bool)> = Vec::new();
    let mut cur: Vec<Point> = Vec::new();
    kurbo::flatten(world_bez.elements().iter().copied(), 0.25, |el| match el {
        PathEl::MoveTo(p) => {
            if cur.len() >= 2 {
                subpaths.push((std::mem::take(&mut cur), false));
            } else {
                cur.clear();
            }
            cur.push(p);
        }
        PathEl::LineTo(p) => cur.push(p),
        PathEl::ClosePath => {
            if cur.len() >= 2 {
                subpaths.push((std::mem::take(&mut cur), true));
            } else {
                cur.clear();
            }
        }
        _ => {}
    });
    if cur.len() >= 2 {
        subpaths.push((cur, false));
    }
    if subpaths.is_empty() {
        return None;
    }

    let mut out_bez = BezPath::new();
    for (pts, closed) in subpaths {
        let n = pts.len();
        if n < 2 {
            continue;
        }
        let mut left: Vec<Point> = Vec::with_capacity(n);
        let mut right: Vec<Point> = Vec::with_capacity(n);
        for i in 0..n {
            let p_prev = if i > 0 {
                pts[i - 1]
            } else if closed {
                pts[n - 1]
            } else {
                pts[i]
            };
            let p_next = if i + 1 < n {
                pts[i + 1]
            } else if closed {
                pts[0]
            } else {
                pts[i]
            };
            let tx = p_next.x - p_prev.x;
            let ty = p_next.y - p_prev.y;
            let tlen = tx.hypot(ty).max(1e-6);
            let nx = -ty / tlen;
            let ny = tx / tlen;
            left.push(Point::new(pts[i].x + nx * half_w, pts[i].y + ny * half_w));
            right.push(Point::new(pts[i].x - nx * half_w, pts[i].y - ny * half_w));
        }
        if closed {
            out_bez.move_to(left[0]);
            for p in &left[1..] {
                out_bez.line_to(*p);
            }
            out_bez.close_path();
            out_bez.move_to(right[n - 1]);
            for p in right[..n - 1].iter().rev() {
                out_bez.line_to(*p);
            }
            out_bez.close_path();
        } else {
            out_bez.move_to(left[0]);
            for p in &left[1..] {
                out_bez.line_to(*p);
            }
            for p in right.iter().rev() {
                out_bez.line_to(*p);
            }
            out_bez.close_path();
        }
    }

    let bounds = out_bez.bounding_box();
    let cx = (bounds.x0 + bounds.x1) * 0.5;
    let cy = (bounds.y0 + bounds.y1) * 0.5;
    out_bez.apply_affine(Affine::translate((-cx, -cy)));
    let vp = VectorPath::from_kurbo(&out_bez);
    let mut out_obj = VectorObject::new(format!("{} (Outline)", obj.name), ShapeKind::Path(vp), cx, cy);
    out_obj.style.fill = Some(FillStyle::Solid(st.color));
    out_obj.style.stroke = None;
    out_obj.style.opacity = obj.style.opacity;
    Some(out_obj)
}

/// Joins 2 or more open curve objects whose endpoints are within `tolerance_mm`
/// into a single continuous path (great after importing DXF cut lines).
pub fn join_open_curves(objs: &[VectorObject], tolerance_mm: f64) -> Option<VectorObject> {
    let tol = tolerance_mm.max(0.1);
    let mut chains: Vec<Vec<Point>> = Vec::new();
    for obj in objs {
        if let ShapeKind::Path(ref vp) = obj.shape {
            let aff = obj.affine();
            for sp in &vp.subpaths {
                if sp.closed || sp.nodes.len() < 2 {
                    continue;
                }
                let pts: Vec<Point> = sp
                    .nodes
                    .iter()
                    .map(|n| aff * Point::new(n.pos[0], n.pos[1]))
                    .collect();
                chains.push(pts);
            }
        }
    }
    if chains.len() < 2 {
        return None;
    }

    let mut cur = chains.remove(0);
    let mut merged_any = false;
    loop {
        let mut found: Option<(usize, bool, bool)> = None;
        let head = *cur.first()?;
        let tail = *cur.last()?;
        for (idx, ch) in chains.iter().enumerate() {
            let ch_head = *ch.first().unwrap();
            let ch_tail = *ch.last().unwrap();
            if tail.distance(ch_head) <= tol {
                found = Some((idx, true, false));
                break;
            }
            if tail.distance(ch_tail) <= tol {
                found = Some((idx, true, true));
                break;
            }
            if head.distance(ch_tail) <= tol {
                found = Some((idx, false, false));
                break;
            }
            if head.distance(ch_head) <= tol {
                found = Some((idx, false, true));
                break;
            }
        }
        let Some((idx, append, rev)) = found else {
            break;
        };
        let mut other = chains.remove(idx);
        if rev {
            other.reverse();
        }
        if append {
            cur.extend(other.into_iter().skip(1));
        } else {
            other.extend(cur.into_iter().skip(1));
            cur = other;
        }
        merged_any = true;
    }

    if !merged_any {
        return None;
    }
    let closed = cur.len() >= 3 && cur.first().unwrap().distance(*cur.last().unwrap()) <= tol;
    if closed {
        cur.pop();
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in &cur {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let nodes: Vec<Node> = cur.into_iter().map(|p| Node::corner(p.x - cx, p.y - cy)).collect();
    let vp = VectorPath {
        subpaths: vec![SubPath { nodes, closed }],
    };
    let mut out_obj = VectorObject::new("Joined Curve", ShapeKind::Path(vp), cx, cy);
    out_obj.style = objs[0].style.clone();
    if closed && out_obj.style.fill.is_none() {
        out_obj.style.fill = None;
    }
    Some(out_obj)
}
