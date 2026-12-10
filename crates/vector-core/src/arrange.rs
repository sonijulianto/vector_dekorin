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
