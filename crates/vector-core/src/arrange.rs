use kurbo::Affine;
use uuid::Uuid;

use crate::document::Document;
use crate::shape::{ShapeKind, VectorObject};
use crate::text::FontEngine;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignMode {
    Left,
    Right,
    Top,
    Bottom,
    CenterH,
    CenterV,
    CenterToPage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistributeMode {
    Left,
    CenterH,
    Right,
    SpacingH,
    Top,
    CenterV,
    Bottom,
    SpacingV,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderOp {
    ToFront,
    ToBack,
    ForwardOne,
    BackOne,
}

/// Aligns selected objects. In CorelDRAW, `C/E/L/R/T/B` align to the last selected object;
/// `P` (`CenterToPage`) centers each selected object on the active page.
pub fn align_objects(doc: &mut Document, selected_ids: &[Uuid], mode: AlignMode) -> bool {
    if selected_ids.is_empty() {
        return false;
    }

    if mode == AlignMode::CenterToPage {
        let pw = doc.active_page().width_mm;
        let ph = doc.active_page().height_mm;
        for &id in selected_ids {
            if let Some(obj) = doc.find_object(id) {
                let b = obj.world_bounds();
                let dx = pw / 2.0 - (b.x0 + b.x1) / 2.0;
                let dy = ph / 2.0 - (b.y0 + b.y1) / 2.0;
                if let Some(target) = doc.find_object_mut(id) {
                    target.translate(dx, dy);
                }
            }
        }
        return true;
    }

    if selected_ids.len() < 2 {
        return false;
    }

    let anchor_id = *selected_ids.last().unwrap();
    let Some(anchor) = doc.find_object(anchor_id) else {
        return false;
    };
    let anchor_b = anchor.world_bounds();
    let anchor_cx = (anchor_b.x0 + anchor_b.x1) / 2.0;
    let anchor_cy = (anchor_b.y0 + anchor_b.y1) / 2.0;

    for &id in &selected_ids[..selected_ids.len() - 1] {
        let Some(obj) = doc.find_object(id) else {
            continue;
        };
        let b = obj.world_bounds();
        let (dx, dy) = match mode {
            AlignMode::Left => (anchor_b.x0 - b.x0, 0.0),
            AlignMode::Right => (anchor_b.x1 - b.x1, 0.0),
            AlignMode::Top => (0.0, anchor_b.y0 - b.y0),
            AlignMode::Bottom => (0.0, anchor_b.y1 - b.y1),
            AlignMode::CenterH => (anchor_cx - (b.x0 + b.x1) / 2.0, 0.0),
            AlignMode::CenterV => (0.0, anchor_cy - (b.y0 + b.y1) / 2.0),
            AlignMode::CenterToPage => (0.0, 0.0),
        };
        if let Some(target) = doc.find_object_mut(id) {
            target.translate(dx, dy);
        }
    }
    true
}

pub fn reorder_object(doc: &mut Document, id: Uuid, op: OrderOp) -> bool {
    for layer in &mut doc.active_page_mut().layers {
        if let Some(idx) = layer.objects.iter().position(|o| o.id == id) {
            let len = layer.objects.len();
            match op {
                OrderOp::ToFront if idx + 1 < len => {
                    let obj = layer.objects.remove(idx);
                    layer.objects.push(obj);
                    return true;
                }
                OrderOp::ToBack if idx > 0 => {
                    let obj = layer.objects.remove(idx);
                    layer.objects.insert(0, obj);
                    return true;
                }
                OrderOp::ForwardOne if idx + 1 < len => {
                    layer.objects.swap(idx, idx + 1);
                    return true;
                }
                OrderOp::BackOne if idx > 0 => {
                    layer.objects.swap(idx, idx - 1);
                    return true;
                }
                _ => return false,
            }
        }
    }
    false
}

pub fn group_objects(doc: &mut Document, ids: &[Uuid]) -> Option<Uuid> {
    if ids.len() < 2 {
        return None;
    }
    let mut collected: Vec<VectorObject> = Vec::new();
    let mut insert_layer = 0;

    for (li, layer) in doc.active_page_mut().layers.iter_mut().enumerate() {
        let mut i = 0;
        while i < layer.objects.len() {
            if ids.contains(&layer.objects[i].id) {
                collected.push(layer.objects.remove(i));
                insert_layer = li;
            } else {
                i += 1;
            }
        }
    }

    if collected.len() < 2 {
        // Restore if fewer than 2 were found
        doc.active_page_mut().layers[insert_layer]
            .objects
            .extend(collected);
        return None;
    }

    let group = VectorObject::new("Group", ShapeKind::Group(collected), 0.0, 0.0);
    let gid = group.id;
    doc.active_page_mut().layers[insert_layer]
        .objects
        .push(group);
    Some(gid)
}

pub fn ungroup_object(doc: &mut Document, id: Uuid) -> Vec<Uuid> {
    for layer in &mut doc.active_page_mut().layers {
        if let Some(idx) = layer.objects.iter().position(|o| o.id == id) {
            if let ShapeKind::Group(_) = layer.objects[idx].shape {
                let group = layer.objects.remove(idx);
                let group_affine = group.affine();
                if let ShapeKind::Group(children) = group.shape {
                    let mut new_ids = Vec::with_capacity(children.len());
                    for (offset, mut child) in children.into_iter().enumerate() {
                        let next_aff = group_affine * child.affine();
                        child.set_affine(next_aff);
                        new_ids.push(child.id);
                        layer.objects.insert(idx + offset, child);
                    }
                    return new_ids;
                }
            }
        }
    }
    Vec::new()
}

/// Places `content_ids` inside `container_id` (PowerClip Inside).
/// Contents are transformed into the container's local space.
pub fn powerclip_inside(doc: &mut Document, content_ids: &[Uuid], container_id: Uuid) -> bool {
    let Some(container) = doc.find_object(container_id).cloned() else {
        return false;
    };
    let inv_container = container.affine().inverse();
    let mut moved: Vec<VectorObject> = Vec::new();

    for layer in &mut doc.active_page_mut().layers {
        let mut i = 0;
        while i < layer.objects.len() {
            let id = layer.objects[i].id;
            if id != container_id && content_ids.contains(&id) {
                let mut obj = layer.objects.remove(i);
                let next_aff = inv_container * obj.affine();
                obj.set_affine(next_aff);
                moved.push(obj);
            } else {
                i += 1;
            }
        }
    }

    if moved.is_empty() {
        return false;
    }

    if let Some(target) = doc.find_object_mut(container_id) {
        target.powerclip_contents.extend(moved);
        true
    } else {
        false
    }
}

/// Extracts all PowerClip contents from `container_id` back onto the active layer.
pub fn extract_powerclip(doc: &mut Document, container_id: Uuid) -> Vec<Uuid> {
    let Some(container) = doc.find_object(container_id).cloned() else {
        return Vec::new();
    };
    if container.powerclip_contents.is_empty() {
        return Vec::new();
    }
    let container_aff = container.affine();
    let extracted = if let Some(target) = doc.find_object_mut(container_id) {
        std::mem::take(&mut target.powerclip_contents)
    } else {
        return Vec::new();
    };

    let mut ids = Vec::with_capacity(extracted.len());
    for mut obj in extracted {
        let next_aff = container_aff * obj.affine();
        obj.set_affine(next_aff);
        ids.push(obj.id);
        doc.active_layer_mut().objects.push(obj);
    }
    ids
}

/// Mirrors selected objects horizontally (`horizontal = true`) or vertically around their combined center.
pub fn mirror_objects(
    doc: &mut Document,
    selected_ids: &[Uuid],
    fonts: &FontEngine,
    horizontal: bool,
) -> bool {
    if selected_ids.is_empty() {
        return false;
    }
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
    let Some(u) = union else {
        return false;
    };
    let cx = (u.x0 + u.x1) / 2.0;
    let cy = (u.y0 + u.y1) / 2.0;
    let (sx, sy) = if horizontal { (-1.0, 1.0) } else { (1.0, -1.0) };
    let flip = Affine::translate((cx, cy))
        * Affine::scale_non_uniform(sx, sy)
        * Affine::translate((-cx, -cy));

    for &id in selected_ids {
        if let Some(obj) = doc.find_object_mut(id) {
            let next = flip * obj.affine();
            obj.set_affine(next);
        }
    }
    true
}

/// Distributes 3 or more selected objects evenly along the horizontal or vertical axis.
/// Keeps the outermost objects anchored and moves intermediate objects.
pub fn distribute_objects(
    doc: &mut Document,
    selected_ids: &[Uuid],
    fonts: &FontEngine,
    mode: DistributeMode,
) -> bool {
    let mut items: Vec<(Uuid, kurbo::Rect)> = Vec::new();
    for &id in selected_ids {
        if items.iter().any(|(existing, _)| *existing == id) {
            continue;
        }
        if let Some(obj) = doc.find_object(id) {
            items.push((id, fonts.object_world_bounds(obj)));
        }
    }
    if items.len() < 3 {
        return false;
    }

    let n = items.len();
    let is_horizontal = matches!(
        mode,
        DistributeMode::Left
            | DistributeMode::CenterH
            | DistributeMode::Right
            | DistributeMode::SpacingH
    );

    items.sort_by(|a, b| {
        let ka = match mode {
            DistributeMode::Left => a.1.x0,
            DistributeMode::Right => a.1.x1,
            DistributeMode::CenterH | DistributeMode::SpacingH => (a.1.x0 + a.1.x1) * 0.5,
            DistributeMode::Top => a.1.y0,
            DistributeMode::Bottom => a.1.y1,
            DistributeMode::CenterV | DistributeMode::SpacingV => (a.1.y0 + a.1.y1) * 0.5,
        };
        let kb = match mode {
            DistributeMode::Left => b.1.x0,
            DistributeMode::Right => b.1.x1,
            DistributeMode::CenterH | DistributeMode::SpacingH => (b.1.x0 + b.1.x1) * 0.5,
            DistributeMode::Top => b.1.y0,
            DistributeMode::Bottom => b.1.y1,
            DistributeMode::CenterV | DistributeMode::SpacingV => (b.1.y0 + b.1.y1) * 0.5,
        };
        ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut deltas: Vec<(Uuid, f64, f64)> = Vec::with_capacity(n - 2);
    let denom = (n - 1) as f64;

    if is_horizontal {
        match mode {
            DistributeMode::SpacingH => {
                let first_x0 = items[0].1.x0;
                let last_x1 = items[n - 1].1.x1;
                let total_w: f64 = items.iter().map(|(_, r)| r.width()).sum();
                let gap = ((last_x1 - first_x0) - total_w) / denom;
                let mut cursor = items[0].1.x1 + gap;
                for &(id, r) in &items[1..n - 1] {
                    let dx = cursor - r.x0;
                    deltas.push((id, dx, 0.0));
                    cursor += r.width() + gap;
                }
            }
            DistributeMode::Left => {
                let start = items[0].1.x0;
                let step = (items[n - 1].1.x0 - start) / denom;
                for (i, &(id, r)) in items.iter().enumerate().take(n - 1).skip(1) {
                    let target = start + step * i as f64;
                    deltas.push((id, target - r.x0, 0.0));
                }
            }
            DistributeMode::Right => {
                let start = items[0].1.x1;
                let step = (items[n - 1].1.x1 - start) / denom;
                for (i, &(id, r)) in items.iter().enumerate().take(n - 1).skip(1) {
                    let target = start + step * i as f64;
                    deltas.push((id, target - r.x1, 0.0));
                }
            }
            DistributeMode::CenterH => {
                let start = (items[0].1.x0 + items[0].1.x1) * 0.5;
                let end = (items[n - 1].1.x0 + items[n - 1].1.x1) * 0.5;
                let step = (end - start) / denom;
                for (i, &(id, r)) in items.iter().enumerate().take(n - 1).skip(1) {
                    let cur = (r.x0 + r.x1) * 0.5;
                    let target = start + step * i as f64;
                    deltas.push((id, target - cur, 0.0));
                }
            }
            _ => {}
        }
    } else {
        match mode {
            DistributeMode::SpacingV => {
                let first_y0 = items[0].1.y0;
                let last_y1 = items[n - 1].1.y1;
                let total_h: f64 = items.iter().map(|(_, r)| r.height()).sum();
                let gap = ((last_y1 - first_y0) - total_h) / denom;
                let mut cursor = items[0].1.y1 + gap;
                for &(id, r) in &items[1..n - 1] {
                    let dy = cursor - r.y0;
                    deltas.push((id, 0.0, dy));
                    cursor += r.height() + gap;
                }
            }
            DistributeMode::Top => {
                let start = items[0].1.y0;
                let step = (items[n - 1].1.y0 - start) / denom;
                for (i, &(id, r)) in items.iter().enumerate().take(n - 1).skip(1) {
                    let target = start + step * i as f64;
                    deltas.push((id, 0.0, target - r.y0));
                }
            }
            DistributeMode::Bottom => {
                let start = items[0].1.y1;
                let step = (items[n - 1].1.y1 - start) / denom;
                for (i, &(id, r)) in items.iter().enumerate().take(n - 1).skip(1) {
                    let target = start + step * i as f64;
                    deltas.push((id, 0.0, target - r.y1));
                }
            }
            DistributeMode::CenterV => {
                let start = (items[0].1.y0 + items[0].1.y1) * 0.5;
                let end = (items[n - 1].1.y0 + items[n - 1].1.y1) * 0.5;
                let step = (end - start) / denom;
                for (i, &(id, r)) in items.iter().enumerate().take(n - 1).skip(1) {
                    let cur = (r.y0 + r.y1) * 0.5;
                    let target = start + step * i as f64;
                    deltas.push((id, 0.0, target - cur));
                }
            }
            _ => {}
        }
    }

    for (id, dx, dy) in deltas {
        if let Some(obj) = doc.find_object_mut(id) {
            obj.translate(dx, dy);
        }
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TransformRepeatOp {
    Position {
        dx_mm: f64,
        dy_mm: f64,
        copies: usize,
    },
    Rotate {
        angle_deg: f64,
        pivot_offset_x_mm: f64,
        pivot_offset_y_mm: f64,
        copies: usize,
    },
    Scale {
        scale_x_pct: f64,
        scale_y_pct: f64,
        copies: usize,
    },
    Grid {
        cols: usize,
        rows: usize,
        gap_x_mm: f64,
        gap_y_mm: f64,
    },
}

/// Applies CorelDRAW-style Transformations / Step & Repeat (Position, Rotate, Scale, or Grid)
/// to `selected_ids`. Returns the affected/newly created object IDs.
pub fn apply_transform_repeat(
    doc: &mut Document,
    selected_ids: &[Uuid],
    fonts: &FontEngine,
    op: TransformRepeatOp,
) -> Vec<Uuid> {
    let originals: Vec<VectorObject> = selected_ids
        .iter()
        .filter_map(|&id| doc.find_object(id).cloned())
        .collect();
    if originals.is_empty() {
        return Vec::new();
    }

    let mut union: Option<kurbo::Rect> = None;
    for obj in &originals {
        let b = fonts.object_world_bounds(obj);
        union = Some(match union {
            Some(u) => u.union(b),
            None => b,
        });
    }
    let u = union.unwrap();
    let cx = (u.x0 + u.x1) * 0.5;
    let cy = (u.y0 + u.y1) * 0.5;

    match op {
        TransformRepeatOp::Position {
            dx_mm,
            dy_mm,
            copies,
        } => {
            if copies == 0 {
                for &id in selected_ids {
                    if let Some(obj) = doc.find_object_mut(id) {
                        obj.translate(dx_mm, dy_mm);
                    }
                }
                return selected_ids.to_vec();
            }
            let mut created = Vec::new();
            for step in 1..=copies.min(200) {
                let s = step as f64;
                for orig in &originals {
                    let mut c = orig.clone();
                    c.id = Uuid::new_v4();
                    c.translate(dx_mm * s, dy_mm * s);
                    created.push(c.id);
                    doc.active_layer_mut().objects.push(c);
                }
            }
            created
        }
        TransformRepeatOp::Rotate {
            angle_deg,
            pivot_offset_x_mm,
            pivot_offset_y_mm,
            copies,
        } => {
            let px = cx + pivot_offset_x_mm;
            let py = cy + pivot_offset_y_mm;
            let make_rot = |deg: f64| {
                Affine::translate((px, py))
                    * Affine::rotate(deg.to_radians())
                    * Affine::translate((-px, -py))
            };
            if copies == 0 {
                let xf = make_rot(angle_deg);
                for &id in selected_ids {
                    if let Some(obj) = doc.find_object_mut(id) {
                        let next = xf * obj.affine();
                        obj.set_affine(next);
                    }
                }
                return selected_ids.to_vec();
            }
            let mut created = Vec::new();
            for step in 1..=copies.min(200) {
                let xf = make_rot(angle_deg * step as f64);
                for orig in &originals {
                    let mut c = orig.clone();
                    c.id = Uuid::new_v4();
                    c.set_affine(xf * orig.affine());
                    created.push(c.id);
                    doc.active_layer_mut().objects.push(c);
                }
            }
            created
        }
        TransformRepeatOp::Scale {
            scale_x_pct,
            scale_y_pct,
            copies,
        } => {
            let sx = (scale_x_pct / 100.0).clamp(0.05, 20.0);
            let sy = (scale_y_pct / 100.0).clamp(0.05, 20.0);
            let make_scale = |fx: f64, fy: f64| {
                Affine::translate((cx, cy))
                    * Affine::scale_non_uniform(fx, fy)
                    * Affine::translate((-cx, -cy))
            };
            if copies == 0 {
                let xf = make_scale(sx, sy);
                for &id in selected_ids {
                    if let Some(obj) = doc.find_object_mut(id) {
                        let next = xf * obj.affine();
                        obj.set_affine(next);
                    }
                }
                return selected_ids.to_vec();
            }
            let mut created = Vec::new();
            for step in 1..=copies.min(100) {
                let xf = make_scale(sx.powi(step as i32), sy.powi(step as i32));
                for orig in &originals {
                    let mut c = orig.clone();
                    c.id = Uuid::new_v4();
                    c.set_affine(xf * orig.affine());
                    created.push(c.id);
                    doc.active_layer_mut().objects.push(c);
                }
            }
            created
        }
        TransformRepeatOp::Grid {
            cols,
            rows,
            gap_x_mm,
            gap_y_mm,
        } => {
            let cols = cols.clamp(1, 50);
            let rows = rows.clamp(1, 50);
            let step_x = u.width().max(1.0) + gap_x_mm;
            let step_y = u.height().max(1.0) + gap_y_mm;
            let mut created = Vec::new();
            for r in 0..rows {
                for c_idx in 0..cols {
                    if r == 0 && c_idx == 0 {
                        continue;
                    }
                    let dx = c_idx as f64 * step_x;
                    let dy = r as f64 * step_y;
                    for orig in &originals {
                        let mut c = orig.clone();
                        c.id = Uuid::new_v4();
                        c.translate(dx, dy);
                        created.push(c.id);
                        doc.active_layer_mut().objects.push(c);
                    }
                }
            }
            created
        }
    }
}

fn collect_object_colors_rec(obj: &VectorObject, out: &mut Vec<crate::color::Color>) {
    let mut push_unique = |c: crate::color::Color| {
        if !out.contains(&c) {
            out.push(c);
        }
    };
    if let Some(ref fill) = obj.style.fill {
        match fill {
            crate::shape::FillStyle::Solid(c) => push_unique(*c),
            crate::shape::FillStyle::Fountain(ff) => {
                push_unique(ff.start_color);
                push_unique(ff.end_color);
                for st in &ff.stops {
                    push_unique(st.color);
                }
            }
            crate::shape::FillStyle::Pattern(pat) => {
                push_unique(pat.foreground);
                push_unique(pat.background);
            }
            crate::shape::FillStyle::Mesh(m) => {
                push_unique(m.top_left);
                push_unique(m.top_right);
                push_unique(m.bottom_left);
                push_unique(m.bottom_right);
            }
        }
    }
    if let Some(ref st) = obj.style.stroke {
        push_unique(st.color);
    }
    if let Some(ref ce) = obj.contour {
        push_unique(ce.fill_color);
        if let Some(oc) = ce.outline_color {
            push_unique(oc);
        }
    }
    if let ShapeKind::Group(ref children) = obj.shape {
        for c in children {
            collect_object_colors_rec(c, out);
        }
    }
    for inner in &obj.powerclip_contents {
        collect_object_colors_rec(inner, out);
    }
}

/// Returns all unique fill & outline colors used on the active page.
pub fn collect_document_colors(doc: &Document) -> Vec<crate::color::Color> {
    let mut colors = Vec::new();
    for layer in &doc.active_page().layers {
        for obj in &layer.objects {
            collect_object_colors_rec(obj, &mut colors);
        }
    }
    colors
}

fn replace_object_color_rec(
    obj: &mut VectorObject,
    from: crate::color::Color,
    to: crate::color::Color,
    replace_fills: bool,
    replace_outlines: bool,
) -> usize {
    let same_rgb = |a: crate::color::Color, b: crate::color::Color| {
        a.r == b.r && a.g == b.g && a.b == b.b
    };
    let mut count = 0;

    if replace_fills {
        if let Some(ref mut fill) = obj.style.fill {
            match fill {
                crate::shape::FillStyle::Solid(c) => {
                    if same_rgb(*c, from) {
                        *c = crate::color::Color::rgba(to.r, to.g, to.b, c.a);
                        count += 1;
                    }
                }
                crate::shape::FillStyle::Fountain(ff) => {
                    let mut hit = false;
                    if same_rgb(ff.start_color, from) {
                        ff.start_color = crate::color::Color::rgba(to.r, to.g, to.b, ff.start_color.a);
                        hit = true;
                    }
                    if same_rgb(ff.end_color, from) {
                        ff.end_color = crate::color::Color::rgba(to.r, to.g, to.b, ff.end_color.a);
                        hit = true;
                    }
                    for st in &mut ff.stops {
                        if same_rgb(st.color, from) {
                            st.color = crate::color::Color::rgba(to.r, to.g, to.b, st.color.a);
                            hit = true;
                        }
                    }
                    if hit {
                        count += 1;
                    }
                }
                crate::shape::FillStyle::Mesh(m) => {
                    let mut hit = false;
                    for c in [&mut m.top_left, &mut m.top_right, &mut m.bottom_left, &mut m.bottom_right] {
                        if same_rgb(*c, from) {
                            *c = crate::color::Color::rgba(to.r, to.g, to.b, c.a);
                            hit = true;
                        }
                    }
                    if hit {
                        count += 1;
                    }
                }
                crate::shape::FillStyle::Pattern(pat) => {
                    let mut hit = false;
                    if same_rgb(pat.foreground, from) {
                        pat.foreground =
                            crate::color::Color::rgba(to.r, to.g, to.b, pat.foreground.a);
                        hit = true;
                    }
                    if same_rgb(pat.background, from) {
                        pat.background =
                            crate::color::Color::rgba(to.r, to.g, to.b, pat.background.a);
                        hit = true;
                    }
                    if hit {
                        count += 1;
                    }
                }
            }
        }
        if let Some(ref mut ce) = obj.contour {
            if same_rgb(ce.fill_color, from) {
                ce.fill_color = crate::color::Color::rgba(to.r, to.g, to.b, ce.fill_color.a);
                count += 1;
            }
        }
    }

    if replace_outlines {
        if let Some(ref mut st) = obj.style.stroke {
            if same_rgb(st.color, from) {
                st.color = crate::color::Color::rgba(to.r, to.g, to.b, st.color.a);
                count += 1;
            }
        }
        if let Some(ref mut ce) = obj.contour {
            if let Some(ref mut oc) = ce.outline_color {
                if same_rgb(*oc, from) {
                    *oc = crate::color::Color::rgba(to.r, to.g, to.b, oc.a);
                    count += 1;
                }
            }
        }
    }

    if let ShapeKind::Group(ref mut children) = obj.shape {
        for c in children {
            count += replace_object_color_rec(c, from, to, replace_fills, replace_outlines);
        }
    }
    for inner in &mut obj.powerclip_contents {
        count += replace_object_color_rec(inner, from, to, replace_fills, replace_outlines);
    }

    count
}

/// Replaces matching colors across all objects on the active page (including Groups & PowerClips).
pub fn replace_document_color(
    doc: &mut Document,
    from: crate::color::Color,
    to: crate::color::Color,
    replace_fills: bool,
    replace_outlines: bool,
) -> usize {
    let mut total = 0;
    for layer in &mut doc.active_page_mut().layers {
        for obj in &mut layer.objects {
            total += replace_object_color_rec(obj, from, to, replace_fills, replace_outlines);
        }
    }
    total
}

/// Builds a tightly cropped single-page `Document` containing only `selected_ids`
/// (with optional `pad_mm` margin around the selection bounds) for "Export Selected Only".
pub fn build_selected_only_document(
    doc: &Document,
    selected_ids: &[Uuid],
    fonts: &FontEngine,
    pad_mm: f64,
) -> Option<Document> {
    if selected_ids.is_empty() {
        return None;
    }
    let mut selected_objs: Vec<VectorObject> = Vec::new();
    for layer in &doc.active_page().layers {
        if !layer.visible {
            continue;
        }
        for obj in &layer.objects {
            if obj.visible && selected_ids.contains(&obj.id) {
                selected_objs.push(obj.clone());
            }
        }
    }
    if selected_objs.is_empty() {
        return None;
    }

    let mut union: Option<kurbo::Rect> = None;
    for obj in &selected_objs {
        let b = fonts.object_world_bounds(obj);
        union = Some(match union {
            Some(u) => u.union(b),
            None => b,
        });
    }
    let u = union?;
    let pad = pad_mm.max(0.0);
    let w = (u.width().max(1.0)) + pad * 2.0;
    let h = (u.height().max(1.0)) + pad * 2.0;

    let mut out = Document::new_with_size(format!("{}_selected", doc.name), w, h);
    let dx = -u.x0 + pad;
    let dy = -u.y0 + pad;
    for mut obj in selected_objs {
        obj.translate(dx, dy);
        out.active_layer_mut().objects.push(obj);
    }
    Some(out)
}

// ============================================================================
// Print Merge / Mail Merge (CSV -> Multi-page Document)
// ============================================================================

#[derive(Debug, Clone, Default)]
pub struct CsvMergeData {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

fn parse_csv_line(line: &str, delim: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' {
            in_quotes = true;
        } else if ch == delim {
            fields.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    fields.push(cur.trim().to_string());
    fields
}

/// Parses CSV text (auto-detecting `,` or `;` delimiter) into headers + data rows.
pub fn parse_csv_merge(csv_text: &str) -> CsvMergeData {
    let clean = csv_text.trim_start_matches('\u{feff}');
    let mut lines = clean
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty());
    let Some(header_line) = lines.next() else {
        return CsvMergeData::default();
    };
    let delim = if header_line.matches(';').count() > header_line.matches(',').count() {
        ';'
    } else {
        ','
    };
    let headers: Vec<String> = parse_csv_line(header_line, delim)
        .into_iter()
        .filter(|h| !h.is_empty())
        .collect();
    if headers.is_empty() {
        return CsvMergeData::default();
    }
    let rows: Vec<Vec<String>> = lines
        .map(|l| {
            let mut r = parse_csv_line(l, delim);
            r.resize(headers.len(), String::new());
            r
        })
        .collect();
    CsvMergeData { headers, rows }
}

fn replace_placeholders_in_text(text: &str, headers: &[String], row: &[String]) -> String {
    let mut out = text.to_string();
    for (idx, h) in headers.iter().enumerate() {
        let val = row.get(idx).map(|s| s.as_str()).unwrap_or("");
        let exact = format!("<<{}>>", h);
        if out.contains(&exact) {
            out = out.replace(&exact, val);
        } else {
            // Case-insensitive placeholder match
            let needle_lower = exact.to_lowercase();
            let mut result = String::new();
            let mut rest = out.as_str();
            let mut changed = false;
            while let Some(pos) = rest.to_lowercase().find(&needle_lower) {
                result.push_str(&rest[..pos]);
                result.push_str(val);
                rest = &rest[pos + exact.len()..];
                changed = true;
            }
            if changed {
                result.push_str(rest);
                out = result;
            }
        }
    }
    out
}

fn replace_placeholders_in_object(obj: &mut VectorObject, headers: &[String], row: &[String]) {
    if let ShapeKind::Text(ref mut td) = obj.shape {
        td.content = replace_placeholders_in_text(&td.content, headers, row);
    }
    if let ShapeKind::Group(ref mut children) = obj.shape {
        for c in children {
            replace_placeholders_in_object(c, headers, row);
        }
    }
    for inner in &mut obj.powerclip_contents {
        replace_placeholders_in_object(inner, headers, row);
    }
}

/// Generates a multi-page `Document` by cloning the active page once per CSV row
/// and substituting all `<<Column>>` placeholders in text objects.
pub fn apply_print_merge_to_document(doc: &Document, data: &CsvMergeData) -> Document {
    let mut out = doc.clone();
    out.name = format!("{} (Merged {} rows)", doc.name, data.rows.len());
    if data.headers.is_empty() || data.rows.is_empty() {
        return out;
    }
    let template_page = doc.active_page().clone();
    let mut pages = Vec::with_capacity(data.rows.len());
    for (idx, row) in data.rows.iter().enumerate() {
        let mut page = template_page.clone();
        page.name = format!("Merge {}", idx + 1);
        for layer in &mut page.layers {
            for obj in &mut layer.objects {
                replace_placeholders_in_object(obj, &data.headers, row);
            }
        }
        pages.push(page);
    }
    out.pages = pages;
    out.active_page_index = 0;
    out
}

// ============================================================================
// Color Harmony (HSL Shift across entire page)
// ============================================================================

pub fn rgb_to_hsl(c: crate::color::Color) -> (f32, f32, f32) {
    let r = c.r as f32 / 255.0;
    let g = c.g as f32 / 255.0;
    let b = c.b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - r).abs() < 1e-6 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h, s, l)
}

pub fn hsl_to_rgb(h_deg: f32, s: f32, l: f32, a: u8) -> crate::color::Color {
    let h = h_deg.rem_euclid(360.0) / 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    if s < 1e-6 {
        let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return crate::color::Color::rgba(v, v, v, a);
    }
    let hue2rgb = |p: f32, q: f32, mut t: f32| -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 0.5 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    };
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let r = (hue2rgb(p, q, h + 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = (hue2rgb(p, q, h) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (hue2rgb(p, q, h - 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    crate::color::Color::rgba(r, g, b, a)
}

fn shift_color_hsl(c: crate::color::Color, hue_deg: f32, sat_delta: f32, light_delta: f32) -> crate::color::Color {
    let (h, s, l) = rgb_to_hsl(c);
    hsl_to_rgb(h + hue_deg, s + sat_delta, l + light_delta, c.a)
}

fn shift_object_harmony_rec(
    obj: &mut VectorObject,
    hue_deg: f32,
    sat_delta: f32,
    light_delta: f32,
) -> usize {
    let mut count = 0;
    if let Some(ref mut fill) = obj.style.fill {
        match fill {
            crate::shape::FillStyle::Solid(c) => {
                *c = shift_color_hsl(*c, hue_deg, sat_delta, light_delta);
                count += 1;
            }
            crate::shape::FillStyle::Fountain(ff) => {
                ff.start_color = shift_color_hsl(ff.start_color, hue_deg, sat_delta, light_delta);
                ff.end_color = shift_color_hsl(ff.end_color, hue_deg, sat_delta, light_delta);
                for st in &mut ff.stops {
                    st.color = shift_color_hsl(st.color, hue_deg, sat_delta, light_delta);
                }
                count += 1;
            }
            crate::shape::FillStyle::Pattern(pat) => {
                pat.foreground = shift_color_hsl(pat.foreground, hue_deg, sat_delta, light_delta);
                pat.background = shift_color_hsl(pat.background, hue_deg, sat_delta, light_delta);
                count += 1;
            }
            crate::shape::FillStyle::Mesh(m) => {
                m.top_left = shift_color_hsl(m.top_left, hue_deg, sat_delta, light_delta);
                m.top_right = shift_color_hsl(m.top_right, hue_deg, sat_delta, light_delta);
                m.bottom_left = shift_color_hsl(m.bottom_left, hue_deg, sat_delta, light_delta);
                m.bottom_right = shift_color_hsl(m.bottom_right, hue_deg, sat_delta, light_delta);
                count += 1;
            }
        }
    }
    if let Some(ref mut st) = obj.style.stroke {
        st.color = shift_color_hsl(st.color, hue_deg, sat_delta, light_delta);
        count += 1;
    }
    if let Some(ref mut ce) = obj.contour {
        ce.fill_color = shift_color_hsl(ce.fill_color, hue_deg, sat_delta, light_delta);
        if let Some(ref mut oc) = ce.outline_color {
            *oc = shift_color_hsl(*oc, hue_deg, sat_delta, light_delta);
        }
        count += 1;
    }
    if let Some(ref mut bs) = obj.block_shadow {
        bs.color = shift_color_hsl(bs.color, hue_deg, sat_delta, light_delta);
        count += 1;
    }
    if let ShapeKind::Group(ref mut children) = obj.shape {
        for c in children {
            count += shift_object_harmony_rec(c, hue_deg, sat_delta, light_delta);
        }
    }
    for inner in &mut obj.powerclip_contents {
        count += shift_object_harmony_rec(inner, hue_deg, sat_delta, light_delta);
    }
    count
}

/// Shifts all fill, outline, contour, and block-shadow colors on the active page harmoniously in HSL space.
pub fn shift_document_color_harmony(
    doc: &mut Document,
    hue_deg: f32,
    sat_delta: f32,
    light_delta: f32,
) -> usize {
    let mut total = 0;
    for layer in &mut doc.active_page_mut().layers {
        for obj in &mut layer.objects {
            total += shift_object_harmony_rec(obj, hue_deg, sat_delta, light_delta);
        }
    }
    total
}

// ============================================================================
// Find & Replace Text (Ctrl+H)
// ============================================================================

fn replace_text_in_string(src: &str, find: &str, replace: &str, case_sensitive: bool) -> (String, usize) {
    if find.is_empty() {
        return (src.to_string(), 0);
    }
    if case_sensitive {
        let count = src.matches(find).count();
        if count == 0 {
            (src.to_string(), 0)
        } else {
            (src.replace(find, replace), count)
        }
    } else {
        let needle_lower = find.to_lowercase();
        let mut out = String::new();
        let mut rest = src;
        let mut count = 0usize;
        while let Some(pos) = rest.to_lowercase().find(&needle_lower) {
            out.push_str(&rest[..pos]);
            out.push_str(replace);
            rest = &rest[pos + find.len()..];
            count += 1;
        }
        if count == 0 {
            (src.to_string(), 0)
        } else {
            out.push_str(rest);
            (out, count)
        }
    }
}

fn replace_text_in_object(obj: &mut VectorObject, find: &str, replace: &str, case_sensitive: bool) -> usize {
    let mut count = 0;
    if let ShapeKind::Text(ref mut td) = obj.shape {
        let (next, c) = replace_text_in_string(&td.content, find, replace, case_sensitive);
        if c > 0 {
            td.content = next;
            count += c;
        }
    }
    if let ShapeKind::Group(ref mut children) = obj.shape {
        for c in children {
            count += replace_text_in_object(c, find, replace, case_sensitive);
        }
    }
    for inner in &mut obj.powerclip_contents {
        count += replace_text_in_object(inner, find, replace, case_sensitive);
    }
    count
}

/// Replaces text occurrences across the active page or all pages in `doc`.
pub fn replace_document_text(
    doc: &mut Document,
    find: &str,
    replace: &str,
    case_sensitive: bool,
    all_pages: bool,
) -> usize {
    if find.is_empty() {
        return 0;
    }
    let mut total = 0;
    if all_pages {
        for page in &mut doc.pages {
            for layer in &mut page.layers {
                for obj in &mut layer.objects {
                    total += replace_text_in_object(obj, find, replace, case_sensitive);
                }
            }
        }
    } else {
        for layer in &mut doc.active_page_mut().layers {
            for obj in &mut layer.objects {
                total += replace_text_in_object(obj, find, replace, case_sensitive);
            }
        }
    }
    total
}

// ============================================================================
// Document Properties & Print Preflight Analyzer
// ============================================================================

#[derive(Debug, Clone, Default)]
pub struct DocumentPreflightReport {
    pub page_count: usize,
    pub layer_count: usize,
    pub total_objects: usize,
    pub curve_count: usize,
    pub text_count: usize,
    pub bitmap_count: usize,
    pub group_count: usize,
    pub powerclip_count: usize,
    pub fonts_used: Vec<String>,
    pub color_count: usize,
    pub warnings: Vec<String>,
}

fn inspect_preflight_obj(obj: &VectorObject, report: &mut DocumentPreflightReport) {
    report.total_objects += 1;
    if !obj.powerclip_contents.is_empty() {
        report.powerclip_count += 1;
        for inner in &obj.powerclip_contents {
            inspect_preflight_obj(inner, report);
        }
    }
    if let Some(ref st) = obj.style.stroke {
        if st.width_mm > 0.0 && st.width_mm < 0.15 {
            report.warnings.push(format!(
                "Hairline outline ({:.2} mm) on '{}' — may be too thin for offset print",
                st.width_mm, obj.name
            ));
        }
    }
    match &obj.shape {
        ShapeKind::Text(td) => {
            report.text_count += 1;
            if !report.fonts_used.contains(&td.font_family) {
                report.fonts_used.push(td.font_family.clone());
            }
        }
        ShapeKind::Bitmap(bd) => {
            report.bitmap_count += 1;
            let dpi_x = if bd.width_mm > 0.1 {
                (bd.width_px as f64) / (bd.width_mm / 25.4)
            } else {
                300.0
            };
            let dpi_y = if bd.height_mm > 0.1 {
                (bd.height_px as f64) / (bd.height_mm / 25.4)
            } else {
                300.0
            };
            let eff_dpi = dpi_x.min(dpi_y);
            if eff_dpi < 150.0 {
                report.warnings.push(format!(
                    "Low-resolution bitmap '{}' ({:.0} DPI < 150 DPI recommended for print)",
                    obj.name, eff_dpi
                ));
            }
        }
        ShapeKind::Group(children) => {
            report.group_count += 1;
            for c in children {
                inspect_preflight_obj(c, report);
            }
        }
        ShapeKind::Path(_)
        | ShapeKind::Rectangle { .. }
        | ShapeKind::Ellipse { .. }
        | ShapeKind::Polygon { .. } => {
            report.curve_count += 1;
        }
    }
}

/// Computes CorelDRAW-style Document Properties & Print Preflight diagnostics.
pub fn analyze_document_preflight(doc: &Document) -> DocumentPreflightReport {
    let mut report = DocumentPreflightReport {
        page_count: doc.pages.len(),
        color_count: collect_document_colors(doc).len(),
        ..Default::default()
    };
    for page in &doc.pages {
        report.layer_count += page.layers.len();
        for layer in &page.layers {
            for obj in &layer.objects {
                inspect_preflight_obj(obj, &mut report);
            }
        }
    }
    if report.text_count > 0 {
        report.warnings.push(format!(
            "{} editable text object(s) not converted to curves (Convert to Curves / Ctrl+Q before sending to print shop)",
            report.text_count
        ));
    }
    report
}

// ============================================================================
// Symmetry / Mirror & Radial Mandala Creator (CorelDRAW Symmetry)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymmetryMode {
    MirrorHorizontal,
    MirrorVertical,
    Radial4,
    Radial6,
    Radial8,
}

/// Creates a symmetrical `Group` from `obj` (horizontal/vertical mirror pair or radial mandala).
pub fn create_symmetry_group(obj: &VectorObject, mode: SymmetryMode, gap_mm: f64) -> VectorObject {
    let bounds = obj.world_bounds();
    let cx = (bounds.x0 + bounds.x1) * 0.5;
    let gap = gap_mm.max(0.0);

    let mut children: Vec<VectorObject> = Vec::new();
    match mode {
        SymmetryMode::MirrorHorizontal => {
            let axis_x = bounds.x1 + gap * 0.5;
            let a = obj.clone();
            let mut b = obj.clone();
            b.id = Uuid::new_v4();
            let mirror = Affine::translate((axis_x, 0.0))
                * Affine::scale_non_uniform(-1.0, 1.0)
                * Affine::translate((-axis_x, 0.0));
            b.set_affine(mirror * b.affine());
            children.push(a);
            children.push(b);
        }
        SymmetryMode::MirrorVertical => {
            let axis_y = bounds.y1 + gap * 0.5;
            let a = obj.clone();
            let mut b = obj.clone();
            b.id = Uuid::new_v4();
            let mirror = Affine::translate((0.0, axis_y))
                * Affine::scale_non_uniform(1.0, -1.0)
                * Affine::translate((0.0, -axis_y));
            b.set_affine(mirror * b.affine());
            children.push(a);
            children.push(b);
        }
        SymmetryMode::Radial4 | SymmetryMode::Radial6 | SymmetryMode::Radial8 => {
            let count = match mode {
                SymmetryMode::Radial4 => 4usize,
                SymmetryMode::Radial6 => 6usize,
                _ => 8usize,
            };
            // Pivot slightly below the object so petals/ornaments radiate outward cleanly
            let pivot_x = cx;
            let pivot_y = bounds.y1 + gap + bounds.height() * 0.15;
            for k in 0..count {
                let mut copy = obj.clone();
                copy.id = Uuid::new_v4();
                let ang = (k as f64 / count as f64) * std::f64::consts::TAU;
                let rot = Affine::translate((pivot_x, pivot_y))
                    * Affine::rotate(ang)
                    * Affine::translate((-pivot_x, -pivot_y));
                copy.set_affine(rot * copy.affine());
                children.push(copy);
            }
        }
    }

    // Center the group around the union bounds of all generated children
    let mut union = children[0].world_bounds();
    for c in &children[1..] {
        union = union.union(c.world_bounds());
    }
    let gcx = (union.x0 + union.x1) * 0.5;
    let gcy = (union.y0 + union.y1) * 0.5;
    for c in &mut children {
        c.translate(-gcx, -gcy);
    }

    let label = match mode {
        SymmetryMode::MirrorHorizontal => format!("{} (Symmetry H)", obj.name),
        SymmetryMode::MirrorVertical => format!("{} (Symmetry V)", obj.name),
        SymmetryMode::Radial4 => format!("{} (Radial 4x)", obj.name),
        SymmetryMode::Radial6 => format!("{} (Radial 6x)", obj.name),
        SymmetryMode::Radial8 => format!("{} (Mandala 8x)", obj.name),
    };
    let mut group = VectorObject::new(label, ShapeKind::Group(children), gcx, gcy);
    group.style.fill = None;
    group.style.stroke = None;
    group
}

// ============================================================================
// Imposition / Auto N-Up Step-and-Repeat Print Sheet (Stickers & Business Cards)
// ============================================================================

/// Packs as many copies of the selected objects (or entire active page artwork) as possible
/// onto a target print sheet (e.g. A3+ 329x483 mm) with configurable `gutter_mm`, `margin_mm`,
/// and optional cut/trim lines. Returns `(sheet_doc, cols, rows, total_copies)`.
#[allow(clippy::too_many_arguments)]
pub fn build_imposition_sheet(
    source_doc: &Document,
    sheet_w_mm: f64,
    sheet_h_mm: f64,
    gutter_mm: f64,
    margin_mm: f64,
    add_cut_marks: bool,
    selected_ids: &[Uuid],
    fonts: &FontEngine,
) -> Option<(Document, usize, usize, usize)> {
    let items: Vec<VectorObject> = source_doc
        .all_objects_iter()
        .filter(|o| o.visible && (selected_ids.is_empty() || selected_ids.contains(&o.id)))
        .cloned()
        .collect();
    if items.is_empty() {
        return None;
    }

    let mut union = fonts.object_world_bounds(&items[0]);
    for o in &items[1..] {
        union = union.union(fonts.object_world_bounds(o));
    }
    let item_w = union.width().max(1.0);
    let item_h = union.height().max(1.0);
    let gap = gutter_mm.max(0.0);
    let margin = margin_mm.max(0.0);
    let usable_w = (sheet_w_mm - margin * 2.0).max(item_w);
    let usable_h = (sheet_h_mm - margin * 2.0).max(item_h);

    let cols = (((usable_w + gap) / (item_w + gap)).floor() as usize).max(1);
    let rows = (((usable_h + gap) / (item_h + gap)).floor() as usize).max(1);

    let grid_w = cols as f64 * item_w + (cols.saturating_sub(1)) as f64 * gap;
    let grid_h = rows as f64 * item_h + (rows.saturating_sub(1)) as f64 * gap;
    let start_x = (sheet_w_mm - grid_w) * 0.5;
    let start_y = (sheet_h_mm - grid_h) * 0.5;

    let mut out = Document::new_with_size(
        format!("{} (N-Up {}x{})", source_doc.name, cols, rows),
        sheet_w_mm,
        sheet_h_mm,
    );
    out.active_page_mut().layers[0].name = "Imposition Artwork".to_string();

    for r in 0..rows {
        for c in 0..cols {
            let dx = start_x + c as f64 * (item_w + gap) - union.x0;
            let dy = start_y + r as f64 * (item_h + gap) - union.y0;
            for src in &items {
                let mut cloned = src.clone();
                cloned.id = Uuid::new_v4();
                cloned.translate(dx, dy);
                out.active_page_mut().layers[0].objects.push(cloned);
            }
        }
    }

    if add_cut_marks {
        let mut marks_layer = crate::document::Layer::new("Cut Marks");
        let stroke = crate::shape::StrokeStyle::solid(crate::color::Color::rgb(0, 0, 0), 0.15);
        let mark_len = 3.5;
        let offset = 1.5;
        for c in 0..cols {
            let x0 = start_x + c as f64 * (item_w + gap);
            let x1 = x0 + item_w;
            for x in [x0, x1] {
                for (y0, y1) in [
                    (start_y - offset - mark_len, start_y - offset),
                    (start_y + grid_h + offset, start_y + grid_h + offset + mark_len),
                ] {
                    let vp = crate::path::VectorPath {
                        subpaths: vec![crate::path::SubPath {
                            nodes: vec![
                                crate::path::Node::corner(0.0, y0 - (y0 + y1) * 0.5),
                                crate::path::Node::corner(0.0, y1 - (y0 + y1) * 0.5),
                            ],
                            closed: false,
                        }],
                    };
                    let mut m = VectorObject::new("Cut V", ShapeKind::Path(vp), x, (y0 + y1) * 0.5);
                    m.style.fill = None;
                    m.style.stroke = Some(stroke.clone());
                    marks_layer.objects.push(m);
                }
            }
        }
        for r in 0..rows {
            let y0 = start_y + r as f64 * (item_h + gap);
            let y1 = y0 + item_h;
            for y in [y0, y1] {
                for (x0, x1) in [
                    (start_x - offset - mark_len, start_x - offset),
                    (start_x + grid_w + offset, start_x + grid_w + offset + mark_len),
                ] {
                    let vp = crate::path::VectorPath {
                        subpaths: vec![crate::path::SubPath {
                            nodes: vec![
                                crate::path::Node::corner(x0 - (x0 + x1) * 0.5, 0.0),
                                crate::path::Node::corner(x1 - (x0 + x1) * 0.5, 0.0),
                            ],
                            closed: false,
                        }],
                    };
                    let mut m = VectorObject::new("Cut H", ShapeKind::Path(vp), (x0 + x1) * 0.5, y);
                    m.style.fill = None;
                    m.style.stroke = Some(stroke.clone());
                    marks_layer.objects.push(m);
                }
            }
        }
        out.active_page_mut().layers.push(marks_layer);
    }

    Some((out, cols, rows, cols * rows))
}
