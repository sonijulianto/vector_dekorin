//! Interactive envelope: a rows x cols lattice of control points that deforms
//! the base geometry of a vector object.
//!
//! The object keeps its **already warped** outline in `shape`, so every
//! existing renderer / exporter / hit-test keeps working untouched. The
//! original leaf geometry is stored in `EnvelopeData::base_paths` (in object
//! local coordinates). Dragging a grid node re-warps those base paths, which
//! is what makes the envelope live & re-editable.
//!
//! NOTE: like CorelDRAW's "convert to curves" workflows, creating an envelope
//! turns the source (text, rectangle, group, ...) into path geometry.

use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use serde::{Deserialize, Serialize};

use crate::effects::warp_point;
use crate::path::VectorPath;
use crate::shape::{
    BlockShadow, ContourEffect, ShapeKind, Style, VectorObject,
};
use crate::text::FontEngine;

/// Default envelope lattice resolution (matches CorelDRAW's editable envelope
/// when it is created: corners plus a handful of control nodes per side).
pub const ENVELOPE_ROWS: usize = 4;
pub const ENVELOPE_COLS: usize = 4;

/// Editable envelope data stored on a `VectorObject`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvelopeData {
    pub rows: usize,
    pub cols: usize,
    /// Control point positions (row-major, `rows * cols`) in object-local mm.
    pub grid: Vec<[f64; 2]>,
    /// Pre-envelope path of every vector leaf, in the same object-local space.
    pub base_paths: Vec<VectorPath>,
}

impl EnvelopeData {
    pub fn point(&self, row: usize, col: usize) -> Option<Point> {
        if row >= self.rows || col >= self.cols {
            return None;
        }
        let g = self.grid.get(row * self.cols + col)?;
        Some(Point::new(g[0], g[1]))
    }
}

/// A single leaf harvested from an object tree while building an envelope.
struct Leaf {
    path: VectorPath,
    name: String,
    style: Style,
    visible: bool,
    locked: bool,
    contour: Option<ContourEffect>,
    block_shadow: Option<BlockShadow>,
    powerclip_contents: Vec<VectorObject>,
}

/// Union of all base-path bounding boxes (object-local mm).
pub fn envelope_bounds(env: &EnvelopeData) -> Option<Rect> {
    let mut union: Option<Rect> = None;
    for path in &env.base_paths {
        let b = path.to_kurbo().bounding_box();
        union = Some(match union {
            Some(u) => u.union(b),
            None => b,
        });
    }
    union
}

/// Avoid zero-width / zero-height parameterization for degenerate curves.
fn safe_bounds(r: Rect) -> Rect {
    let mut x0 = r.x0;
    let mut y0 = r.y0;
    let mut x1 = r.x1;
    let mut y1 = r.y1;
    if (x1 - x0).abs() < 1e-6 {
        x0 -= 0.5;
        x1 += 0.5;
    }
    if (y1 - y0).abs() < 1e-6 {
        y0 -= 0.5;
        y1 += 0.5;
    }
    Rect::new(x0, y0, x1, y1)
}

/// Uniform (un-warped) envelope grid for `bounds`.
pub fn uniform_grid(rows: usize, cols: usize, bounds: Rect) -> Vec<[f64; 2]> {
    let rows = rows.max(3);
    let cols = cols.max(3);
    let b = safe_bounds(bounds);
    let mut grid = Vec::with_capacity(rows * cols);
    for r in 0..rows {
        let v = r as f64 / (rows - 1) as f64;
        for c in 0..cols {
            let u = c as f64 / (cols - 1) as f64;
            grid.push([b.x0 + (b.x1 - b.x0) * u, b.y0 + (b.y1 - b.y0) * v]);
        }
    }
    grid
}

fn catmull_rom(p0: Point, p1: Point, p2: Point, p3: Point, t: f64) -> Point {
    let t2 = t * t;
    let t3 = t2 * t;
    let b0 = -0.5 * t3 + t2 - 0.5 * t;
    let b1 = 1.5 * t3 - 2.5 * t2 + 1.0;
    let b2 = -1.5 * t3 + 2.0 * t2 + 0.5 * t;
    let b3 = 0.5 * t3 - 0.5 * t2;
    Point::new(
        p0.x * b0 + p1.x * b1 + p2.x * b2 + p3.x * b3,
        p0.y * b0 + p1.y * b1 + p2.y * b2 + p3.y * b3,
    )
}

/// Maps a base-space point through the envelope grid.
///
/// The interior uses a Catmull-Rom (smooth cubic) interpolation, so moving one
/// envelope node bends the object smoothly instead of producing a kink at
/// every cell boundary. A uniform grid is reproduced exactly.
pub fn map_envelope_point(p: Point, bounds: Rect, env: &EnvelopeData) -> Point {
    let cols = env.cols.max(3);
    let rows = env.rows.max(3);
    if env.grid.len() < rows * cols {
        return p;
    }
    let b = safe_bounds(bounds);
    let u = ((p.x - b.x0) / (b.x1 - b.x0)).clamp(0.0, 1.0) * (cols - 1) as f64;
    let v = ((p.y - b.y0) / (b.y1 - b.y0)).clamp(0.0, 1.0) * (rows - 1) as f64;
    let ci = (u.floor() as usize).min(cols - 2);
    let ri = (v.floor() as usize).min(rows - 2);
    let fu = u - ci as f64;
    let fv = v - ri as f64;

    let at = |r: usize, c: usize| -> Point {
        let g = env.grid[r * cols + c];
        Point::new(g[0], g[1])
    };
    // Natural end condition: extrapolate phantom neighbour points instead of
    // clamping. This keeps a uniform (identity) grid perfectly linear right
    // up to the envelope border, and gives a smooth, predictable bend there.
    let sample_row = |r: usize| -> Point {
        let cp = |idx: isize| -> Point {
            if idx < 0 {
                let a = at(r, 0);
                let b = at(r, 1);
                Point::new(2.0 * a.x - b.x, 2.0 * a.y - b.y)
            } else if idx as usize >= cols {
                let a = at(r, cols - 1);
                let b = at(r, cols - 2);
                Point::new(2.0 * a.x - b.x, 2.0 * a.y - b.y)
            } else {
                at(r, idx as usize)
            }
        };
        catmull_rom(
            cp(ci as isize - 1),
            cp(ci as isize),
            cp(ci as isize + 1),
            cp(ci as isize + 2),
            fu,
        )
    };
    let rp = |idx: isize| -> Point {
        if idx < 0 {
            let a = sample_row(0);
            let b = sample_row(1);
            Point::new(2.0 * a.x - b.x, 2.0 * a.y - b.y)
        } else if idx as usize >= rows {
            let a = sample_row(rows - 1);
            let b = sample_row(rows - 2);
            Point::new(2.0 * a.x - b.x, 2.0 * a.y - b.y)
        } else {
            sample_row(idx as usize)
        }
    };
    let rows_pts = [
        rp(ri as isize - 1),
        rp(ri as isize),
        rp(ri as isize + 1),
        rp(ri as isize + 2),
    ];
    catmull_rom(rows_pts[0], rows_pts[1], rows_pts[2], rows_pts[3], fv)
}

/// Warps one path through the envelope. Curves are flattened with a tight
/// tolerance and re-emitted as polylines (same approach as CorelDRAW's
/// "convert envelope to curves"), so arbitrary grid distortions reproduce
/// faithfully.
fn warp_envelope_path(path: &VectorPath, env: &EnvelopeData, bounds: Rect) -> VectorPath {
    let b = safe_bounds(bounds);
    let max_dim = b.width().max(b.height()).max(1.0);
    let tol = (max_dim / 1000.0).clamp(0.05, 0.2);
    let max_seg = (max_dim / 60.0).clamp(0.5, 3.0);

    let bez = path.to_kurbo();
    let mut out = BezPath::new();
    let mut last: Option<Point> = None;

    kurbo::flatten(bez.iter(), tol, |el| match el {
        PathEl::MoveTo(p) => {
            out.move_to(map_envelope_point(p, b, env));
            last = Some(p);
        }
        PathEl::LineTo(p) => {
            if let Some(prev) = last {
                let dist = prev.distance(p);
                let n = ((dist / max_seg).ceil() as usize).clamp(1, 96);
                for i in 1..=n {
                    let q = prev.lerp(p, i as f64 / n as f64);
                    let w = map_envelope_point(q, b, env);
                    out.line_to(w);
                }
            } else {
                out.line_to(map_envelope_point(p, b, env));
            }
            last = Some(p);
        }
        PathEl::ClosePath => {
            out.close_path();
        }
        _ => {}
    });

    VectorPath::from_kurbo(&out)
}

fn warp_envelope_paths(env: &EnvelopeData) -> Vec<VectorPath> {
    let Some(bounds) = envelope_bounds(env) else {
        return Vec::new();
    };
    env.base_paths
        .iter()
        .map(|p| warp_envelope_path(p, env, bounds))
        .collect()
}

/// The path leaves of `obj` in the same order as `EnvelopeData::base_paths`.
fn leaf_paths(obj: &VectorObject) -> Option<Vec<&VectorPath>> {
    match &obj.shape {
        ShapeKind::Path(p) => Some(vec![p]),
        ShapeKind::Group(children) => {
            let mut out = Vec::with_capacity(children.len());
            for c in children {
                match &c.shape {
                    ShapeKind::Path(p) => out.push(p),
                    _ => return None,
                }
            }
            Some(out)
        }
        _ => None,
    }
}

/// True when `obj`'s current path leaves are exactly what its envelope grid
/// produces. If another tool edited the nodes (or the object changed in a
/// way that replaced its outline) this returns false and the envelope can be
/// rebuilt from the edited geometry instead of silently reverting it.
pub fn envelope_is_current(obj: &VectorObject) -> bool {
    let Some(env) = obj.envelope.as_ref() else {
        return false;
    };
    let Some(current) = leaf_paths(obj) else {
        return false;
    };
    if current.len() != env.base_paths.len() {
        return false;
    }
    let warped = warp_envelope_paths(env);
    if warped.len() != current.len() {
        return false;
    }
    // JSON float parsing can move coordinates by an ULP; compare with a tiny
    // tolerance so a save/reload does not look like a manual curve edit.
    current.iter().zip(warped.iter()).all(|(p, w)| path_almost_equal(p, w))
}

fn path_almost_equal(a: &VectorPath, b: &VectorPath) -> bool {
    const TOL: f64 = 1e-6;
    if a.subpaths.len() != b.subpaths.len() {
        return false;
    }
    let close = |x: f64, y: f64| (x - y).abs() <= TOL;
    for (sa, sb) in a.subpaths.iter().zip(b.subpaths.iter()) {
        if sa.closed != sb.closed || sa.nodes.len() != sb.nodes.len() {
            return false;
        }
        for (na, nb) in sa.nodes.iter().zip(sb.nodes.iter()) {
            if !close(na.pos[0], nb.pos[0]) || !close(na.pos[1], nb.pos[1]) {
                return false;
            }
            let handles_match = |ha: Option<[f64; 2]>, hb: Option<[f64; 2]>| match (ha, hb) {
                (None, None) => true,
                (Some(x), Some(y)) => close(x[0], y[0]) && close(x[1], y[1]),
                _ => false,
            };
            if !handles_match(na.handle_in, nb.handle_in)
                || !handles_match(na.handle_out, nb.handle_out)
            {
                return false;
            }
        }
    }
    true
}

/// Applies the stored envelope grid to the object's current leaf geometry.
/// Does nothing if the envelope is missing or the object is not in the
/// standard "path / group of paths" form.
pub fn apply_envelope_to_object(obj: &mut VectorObject) -> bool {
    let Some(env) = obj.envelope.clone() else {
        return false;
    };
    let warped = warp_envelope_paths(&env);
    if warped.len() != env.base_paths.len() {
        return false;
    }
    match &mut obj.shape {
        ShapeKind::Path(p) if warped.len() == 1 => {
            *p = warped[0].clone();
            true
        }
        ShapeKind::Group(children)
            if children.len() == warped.len()
                && children
                    .iter()
                    .all(|c| matches!(c.shape, ShapeKind::Path(_))) =>
        {
            for (c, path) in children.iter_mut().zip(warped.iter()) {
                c.shape = ShapeKind::Path(path.clone());
            }
            true
        }
        _ => false,
    }
}

/// Resets the grid back to a regular rectangle (identity warp). The envelope
/// stays attached so it can immediately be edited again.
pub fn reset_envelope_grid(obj: &mut VectorObject) -> bool {
    let Some(bounds) = obj.envelope.as_ref().and_then(envelope_bounds) else {
        return false;
    };
    let Some(env) = obj.envelope.as_mut() else {
        return false;
    };
    env.grid = uniform_grid(env.rows, env.cols, bounds);
    apply_envelope_to_object(obj)
}

fn gather_leaves(
    obj: &VectorObject,
    accum: Affine,
    fonts: &FontEngine,
    out: &mut Vec<Leaf>,
) -> bool {
    match &obj.shape {
        ShapeKind::Group(children) => {
            for child in children {
                if !child.visible {
                    continue;
                }
                if !gather_leaves(child, accum * child.affine(), fonts, out) {
                    return false;
                }
            }
            true
        }
        ShapeKind::Bitmap(_) => false,
        _ => {
            let local = match &obj.shape {
                ShapeKind::Text(td) => fonts.text_to_local_path(td),
                _ => obj.shape.to_local_path(),
            };
            let mut vp = VectorPath::from_kurbo(&local);
            apply_affine_to_path(&mut vp, accum);
            out.push(Leaf {
                path: vp,
                name: obj.name.clone(),
                style: obj.style.clone(),
                visible: obj.visible,
                locked: obj.locked,
                contour: obj.contour.clone(),
                block_shadow: obj.block_shadow.clone(),
                powerclip_contents: obj.powerclip_contents.clone(),
            });
            true
        }
    }
}

fn apply_affine_to_path(vp: &mut VectorPath, aff: Affine) {
    for sp in &mut vp.subpaths {
        for n in &mut sp.nodes {
            let old = Point::new(n.pos[0], n.pos[1]);
            let np = aff * old;
            if let Some(h) = n.handle_in {
                let hp = aff * Point::new(old.x + h[0], old.y + h[1]);
                n.handle_in = Some([hp.x - np.x, hp.y - np.y]);
            }
            if let Some(h) = n.handle_out {
                let hp = aff * Point::new(old.x + h[0], old.y + h[1]);
                n.handle_out = Some([hp.x - np.x, hp.y - np.y]);
            }
            n.pos = [np.x, np.y];
        }
    }
}

fn leaf_to_object(leaf: Leaf) -> VectorObject {
    let mut o = VectorObject::new(leaf.name, ShapeKind::Path(leaf.path), 0.0, 0.0);
    o.transform = Affine::IDENTITY.as_coeffs();
    o.style = leaf.style;
    o.visible = leaf.visible;
    o.locked = leaf.locked;
    o.contour = leaf.contour;
    o.block_shadow = leaf.block_shadow;
    o.powerclip_contents = leaf.powerclip_contents;
    o
}

fn build_envelope(obj: &mut VectorObject, fonts: &FontEngine) -> bool {
    let mut leaves = Vec::new();
    if !gather_leaves(obj, Affine::IDENTITY, fonts, &mut leaves) || leaves.is_empty() {
        return false;
    }
    let base_paths: Vec<VectorPath> = leaves.iter().map(|l| l.path.clone()).collect();
    let mut union: Option<Rect> = None;
    for p in &base_paths {
        let b = p.to_kurbo().bounding_box();
        union = Some(match union {
            Some(u) => u.union(b),
            None => b,
        });
    }
    let Some(bounds) = union else {
        return false;
    };
    let rows = ENVELOPE_ROWS;
    let cols = ENVELOPE_COLS;
    let envelope = EnvelopeData {
        rows,
        cols,
        grid: uniform_grid(rows, cols, bounds),
        base_paths: base_paths.clone(),
    };

    // Flatten the source into path leaves. For a plain single shape this keeps
    // the original object (and its id/style); for groups, children keep their
    // own styles so a multi-colour group still warps correctly.
    if leaves.len() == 1 && !matches!(obj.shape, ShapeKind::Group(_)) {
        obj.shape = ShapeKind::Path(leaves.remove(0).path);
    } else {
        obj.shape = ShapeKind::Group(leaves.into_iter().map(leaf_to_object).collect());
    }
    obj.envelope = Some(envelope);
    // Identity grid -> flatten curves to the exact same polylines used later
    // when nodes are dragged. This also guarantees `envelope_is_current()`.
    apply_envelope_to_object(obj)
}

/// Ensures `obj` has a usable, up-to-date envelope.
///
/// * A valid envelope is left untouched (returns true).
/// * A missing envelope is created from the current geometry.
/// * A stale envelope (the outline was edited by another tool) is rebuilt
///   from the edited geometry instead of discarding those edits.
///
/// Returns false when the object cannot be enveloped (bitmaps, empty groups).
pub fn ensure_envelope(obj: &mut VectorObject, fonts: &FontEngine) -> bool {
    if obj.envelope.is_some() && envelope_is_current(obj) {
        return true;
    }
    obj.envelope = None;
    build_envelope(obj, fonts)
}

/// Re-applies an existing envelope preset to the editable grid. The grid then
/// remains fully draggable, unlike the old destructive `apply_envelope_warp`.
pub fn apply_envelope_preset(
    obj: &mut VectorObject,
    preset: crate::effects::EnvelopePreset,
    strength: f64,
) -> bool {
    let Some(bounds) = obj.envelope.as_ref().and_then(envelope_bounds) else {
        return false;
    };
    let b = safe_bounds(bounds);
    let Some(env) = obj.envelope.as_mut() else {
        return false;
    };
    let (rows, cols) = (env.rows, env.cols);
    let base = uniform_grid(rows, cols, b);
    env.grid = base
        .iter()
        .map(|p| {
            let q = warp_point(Point::new(p[0], p[1]), b, preset, strength);
            [q.x, q.y]
        })
        .collect();
    apply_envelope_to_object(obj)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect_obj() -> VectorObject {
        VectorObject::new("R", ShapeKind::rect(80.0, 40.0), 50.0, 50.0)
    }

    #[test]
    fn identity_grid_is_exact() {
        let env = EnvelopeData {
            rows: 4,
            cols: 4,
            grid: uniform_grid(4, 4, Rect::new(-40.0, -20.0, 40.0, 20.0)),
            base_paths: vec![],
        };
        for p in [
            Point::new(-40.0, -20.0),
            Point::new(12.5, 7.25),
            Point::new(0.0, 0.0),
            Point::new(40.0, 20.0),
        ] {
            let q = map_envelope_point(p, Rect::new(-40.0, -20.0, 40.0, 20.0), &env);
            assert!((q.x - p.x).abs() < 1e-9, "x {} != {}", q.x, p.x);
            assert!((q.y - p.y).abs() < 1e-9, "y {} != {}", q.y, p.y);
        }
    }

    #[test]
    fn envelope_round_trip_and_edit() {
        let fonts = FontEngine::default();
        let mut obj = rect_obj();
        let before = obj.world_bounds();
        assert!(ensure_envelope(&mut obj, &fonts));
        assert!(obj.envelope.is_some());
        assert_eq!(obj.envelope.as_ref().unwrap().grid.len(), 16);
        assert!(envelope_is_current(&obj));
        let after_create = obj.world_bounds();
        assert!((after_create.width() - before.width()).abs() < 0.05);
        assert!((after_create.height() - before.height()).abs() < 0.05);

        // Drag the top-left grid node left and up -> the bounding box must grow.
        let env = obj.envelope.as_mut().unwrap();
        let mut g = env.grid[0];
        g[0] -= 20.0;
        g[1] -= 15.0;
        env.grid[0] = g;
        assert!(apply_envelope_to_object(&mut obj));
        assert!(envelope_is_current(&obj));
        let edited = obj.world_bounds();
        assert!(edited.x0 < after_create.x0 - 5.0);
        assert!(edited.y0 < after_create.y0 - 5.0);

        // Reset restores the original bounds.
        assert!(reset_envelope_grid(&mut obj));
        let reset = obj.world_bounds();
        assert!((reset.width() - before.width()).abs() < 0.05);
        assert!((reset.x0 - before.x0).abs() < 0.05);
    }

    #[test]
    fn editing_nodes_marks_envelope_stale_and_rebuilds() {
        let fonts = FontEngine::default();
        let mut obj = rect_obj();
        assert!(ensure_envelope(&mut obj, &fonts));
        // Manually edit the warped outline, like the Shape tool would.
        let ShapeKind::Path(vp) = &mut obj.shape else {
            panic!("expected path")
        };
        vp.subpaths[0].nodes[0].pos[0] += 3.0;
        assert!(!envelope_is_current(&obj));
        assert!(ensure_envelope(&mut obj, &fonts));
        assert!(envelope_is_current(&obj));
    }

    #[test]
    fn serde_round_trip_keeps_envelope() {
        let fonts = FontEngine::default();
        let mut obj = rect_obj();
        assert!(ensure_envelope(&mut obj, &fonts));
        let json = serde_json::to_string(&obj).unwrap();
        let back: VectorObject = serde_json::from_str(&json).unwrap();
        assert_eq!(back.envelope, obj.envelope);
        assert!(envelope_is_current(&back));
    }

    #[test]
    fn preset_on_envelope_is_editable() {
        let fonts = FontEngine::default();
        let mut obj = rect_obj();
        assert!(ensure_envelope(&mut obj, &fonts));
        assert!(apply_envelope_preset(&mut obj, crate::effects::EnvelopePreset::Wave, 0.6));
        assert!(envelope_is_current(&obj));
        let grid = &obj.envelope.as_ref().unwrap().grid;
        assert!(grid.iter().any(|g| (g[1] - obj.envelope.as_ref().unwrap().grid[0][1]).abs() > 1.0));
    }

    #[test]
    fn bitmap_is_rejected() {
        let fonts = FontEngine::default();
        let mut obj = VectorObject::new(
            "bmp",
            ShapeKind::Bitmap(crate::shape::BitmapData {
                width_px: 1,
                height_px: 1,
                width_mm: 10.0,
                height_mm: 10.0,
                rgba: vec![0, 0, 0, 255],
            }),
            0.0,
            0.0,
        );
        assert!(!ensure_envelope(&mut obj, &fonts));
        assert!(obj.envelope.is_none());
    }

    #[test]
    fn text_object_can_be_enveloped() {
        let fonts = FontEngine::default();
        let mut obj = VectorObject::new(
            "Text 1",
            ShapeKind::Text(crate::shape::TextData {
                content: "Envelope".to_string(),
                font_family: fonts.default_family(),
                font_size_mm: 14.0,
                bold: false,
                italic: false,
                align: crate::shape::TextAlign::Left,
                line_height: 1.25,
                letter_spacing_mm: 0.0,
                frame_width_mm: None,
                on_path: None,
            }),
            100.0,
            100.0,
        );
        let before = fonts.object_world_bounds(&obj);
        assert!(ensure_envelope(&mut obj, &fonts));
        assert!(matches!(obj.shape, ShapeKind::Path(_)));
        let after = fonts.object_world_bounds(&obj);
        assert!((after.width() - before.width()).abs() < 0.05);
        assert!(envelope_is_current(&obj));

        // After a move/scale the envelope still regenerates the same local outline.
        obj.translate(20.0, 30.0);
        let mut aff = obj.affine();
        aff = Affine::scale(1.5) * aff;
        obj.set_affine(aff);
        assert!(envelope_is_current(&obj));
        let scaled = fonts.object_world_bounds(&obj);
        assert!((scaled.width() - after.width() * 1.5).abs() < 0.1);
    }

    #[test]
    fn group_envelope_keeps_child_styles() {
        let fonts = FontEngine::default();
        let mut doc = crate::Document::default();
        let mut a = VectorObject::new("A", ShapeKind::rect(20.0, 20.0), 30.0, 30.0);
        a.style.fill = Some(crate::FillStyle::Solid(crate::Color::RED));
        let mut b = VectorObject::new("B", ShapeKind::ellipse(20.0, 20.0), 48.0, 30.0);
        b.style.fill = Some(crate::FillStyle::Solid(crate::Color::BLUE));
        let (aid, bid) = (a.id, b.id);
        doc.active_layer_mut().objects.extend([a, b]);
        let gid = crate::group_objects(&mut doc, &[aid, bid]).unwrap();
        let g = doc.find_object_mut(gid).unwrap();
        assert!(ensure_envelope(g, &fonts));
        match &g.shape {
            ShapeKind::Group(children) => {
                assert_eq!(children.len(), 2);
                assert_eq!(children[0].style.fill, Some(crate::FillStyle::Solid(crate::Color::RED)));
                assert_eq!(children[1].style.fill, Some(crate::FillStyle::Solid(crate::Color::BLUE)));
            }
            _ => panic!("expected a group of warped paths"),
        }
        // Drag a corner and make sure the group still re-warps.
        let env = g.envelope.as_mut().unwrap();
        env.grid[0][0] -= 12.0;
        assert!(apply_envelope_to_object(g));
        assert!(envelope_is_current(g));
        assert!(g.world_bounds().x0 < 15.0);
    }
}
