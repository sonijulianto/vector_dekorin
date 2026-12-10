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
