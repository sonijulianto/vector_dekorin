use kurbo::{BezPath, CubicBez, Line, ParamCurveNearest, PathEl, PathSeg, Point};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind {
    Cusp,
    Smooth,
    Symmetrical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub pos: [f64; 2],
    /// Relative offset from `pos` to incoming control point.
    pub handle_in: Option<[f64; 2]>,
    /// Relative offset from `pos` to outgoing control point.
    pub handle_out: Option<[f64; 2]>,
    pub kind: NodeKind,
}

impl Node {
    pub fn corner(x: f64, y: f64) -> Self {
        Self {
            pos: [x, y],
            handle_in: None,
            handle_out: None,
            kind: NodeKind::Cusp,
        }
    }

    pub fn point(&self) -> Point {
        Point::new(self.pos[0], self.pos[1])
    }

    pub fn in_world(&self) -> Option<Point> {
        self.handle_in
            .map(|h| Point::new(self.pos[0] + h[0], self.pos[1] + h[1]))
    }

    pub fn out_world(&self) -> Option<Point> {
        self.handle_out
            .map(|h| Point::new(self.pos[0] + h[0], self.pos[1] + h[1]))
    }

    pub fn move_handle(&mut self, is_out: bool, rel: [f64; 2]) {
        if is_out {
            self.handle_out = Some(rel);
            self.sync_opposite_handle(true);
        } else {
            self.handle_in = Some(rel);
            self.sync_opposite_handle(false);
        }
    }

    pub fn sync_opposite_handle(&mut self, from_out: bool) {
        match self.kind {
            NodeKind::Cusp => {}
            NodeKind::Smooth => {
                let (src, dst) = if from_out {
                    (self.handle_out, &mut self.handle_in)
                } else {
                    (self.handle_in, &mut self.handle_out)
                };
                if let (Some(s), Some(d)) = (src, dst.as_mut()) {
                    let s_len = (s[0] * s[0] + s[1] * s[1]).sqrt();
                    let d_len = (d[0] * d[0] + d[1] * d[1]).sqrt();
                    if s_len > 1e-6 && d_len > 1e-6 {
                        d[0] = -s[0] / s_len * d_len;
                        d[1] = -s[1] / s_len * d_len;
                    }
                }
            }
            NodeKind::Symmetrical => {
                if from_out {
                    if let Some(s) = self.handle_out {
                        self.handle_in = Some([-s[0], -s[1]]);
                    }
                } else if let Some(s) = self.handle_in {
                    self.handle_out = Some([-s[0], -s[1]]);
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubPath {
    pub nodes: Vec<Node>,
    pub closed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct VectorPath {
    pub subpaths: Vec<SubPath>,
}

impl VectorPath {
    pub fn from_kurbo(path: &BezPath) -> Self {
        let mut subpaths: Vec<SubPath> = Vec::new();
        let mut cur_nodes: Vec<Node> = Vec::new();
        let mut cur_closed = false;

        let flush = |nodes: &mut Vec<Node>, closed: &mut bool, out: &mut Vec<SubPath>| {
            if !nodes.is_empty() {
                // If closed and last node coincides with first node, merge handles into first node
                if *closed && nodes.len() > 1 {
                    let first = nodes[0].pos;
                    let last = nodes[nodes.len() - 1].pos;
                    let dist2 = (first[0] - last[0]).powi(2) + (first[1] - last[1]).powi(2);
                    if dist2 < 1e-4 {
                        let last_node = nodes.pop().unwrap();
                        if last_node.handle_in.is_some() {
                            nodes[0].handle_in = last_node.handle_in;
                        }
                    }
                }
                out.push(SubPath {
                    nodes: std::mem::take(nodes),
                    closed: *closed,
                });
                *closed = false;
            }
        };

        for el in path.elements() {
            match *el {
                PathEl::MoveTo(p) => {
                    flush(&mut cur_nodes, &mut cur_closed, &mut subpaths);
                    cur_nodes.push(Node::corner(p.x, p.y));
                }
                PathEl::LineTo(p) => {
                    cur_nodes.push(Node::corner(p.x, p.y));
                }
                PathEl::QuadTo(c, p) => {
                    if let Some(prev) = cur_nodes.last_mut() {
                        let p0 = prev.point();
                        let c1 = p0.lerp(c, 2.0 / 3.0);
                        let c2 = p.lerp(c, 2.0 / 3.0);
                        prev.handle_out = Some([c1.x - p0.x, c1.y - p0.y]);
                        let mut node = Node::corner(p.x, p.y);
                        node.handle_in = Some([c2.x - p.x, c2.y - p.y]);
                        cur_nodes.push(node);
                    }
                }
                PathEl::CurveTo(c1, c2, p) => {
                    if let Some(prev) = cur_nodes.last_mut() {
                        prev.handle_out = Some([c1.x - prev.pos[0], c1.y - prev.pos[1]]);
                    }
                    let mut node = Node::corner(p.x, p.y);
                    node.handle_in = Some([c2.x - p.x, c2.y - p.y]);
                    cur_nodes.push(node);
                }
                PathEl::ClosePath => {
                    cur_closed = true;
                    flush(&mut cur_nodes, &mut cur_closed, &mut subpaths);
                }
            }
        }
        flush(&mut cur_nodes, &mut cur_closed, &mut subpaths);
        Self { subpaths }
    }

    pub fn to_kurbo(&self) -> BezPath {
        let mut path = BezPath::new();
        for sp in &self.subpaths {
            if sp.nodes.is_empty() {
                continue;
            }
            path.move_to(sp.nodes[0].point());
            let count = sp.nodes.len();
            let segs = if sp.closed { count } else { count.saturating_sub(1) };

            for i in 0..segs {
                let a = &sp.nodes[i];
                let b = &sp.nodes[(i + 1) % count];
                match (a.out_world(), b.in_world()) {
                    (None, None) => path.line_to(b.point()),
                    (Some(c1), Some(c2)) => path.curve_to(c1, c2, b.point()),
                    (Some(c1), None) => path.curve_to(c1, b.point(), b.point()),
                    (None, Some(c2)) => path.curve_to(a.point(), c2, b.point()),
                }
            }
            if sp.closed {
                path.close_path();
            }
        }
        path
    }

    pub fn from_polygons(shapes: &[Vec<Vec<[f64; 2]>>]) -> Self {
        let mut subpaths = Vec::new();
        for shape in shapes {
            for contour in shape {
                if contour.len() < 3 {
                    continue;
                }
                let nodes = contour
                    .iter()
                    .map(|pt| Node::corner(pt[0], pt[1]))
                    .collect();
                subpaths.push(SubPath {
                    nodes,
                    closed: true,
                });
            }
        }
        Self { subpaths }
    }

    /// Inserts a node on the nearest segment within `tol_mm` (exact De Casteljau split for cubics).
    /// Returns `(subpath_idx, new_node_idx)` if inserted.
    pub fn insert_node_nearest(&mut self, local_pt: Point, tol_mm: f64) -> Option<(usize, usize)> {
        let mut best: Option<(usize, usize, f64, f64)> = None; // (sp, seg_start_idx, dist_sq, t)

        for (si, sp) in self.subpaths.iter().enumerate() {
            let count = sp.nodes.len();
            if count < 2 {
                continue;
            }
            let segs = if sp.closed { count } else { count - 1 };
            for i in 0..segs {
                let a = &sp.nodes[i];
                let b = &sp.nodes[(i + 1) % count];
                let seg = match (a.out_world(), b.in_world()) {
                    (None, None) => PathSeg::Line(Line::new(a.point(), b.point())),
                    (Some(c1), Some(c2)) => PathSeg::Cubic(CubicBez::new(a.point(), c1, c2, b.point())),
                    (Some(c1), None) => PathSeg::Cubic(CubicBez::new(a.point(), c1, b.point(), b.point())),
                    (None, Some(c2)) => PathSeg::Cubic(CubicBez::new(a.point(), a.point(), c2, b.point())),
                };
                let nearest = seg.nearest(local_pt, 0.05);
                if nearest.distance_sq <= tol_mm * tol_mm {
                    let is_better = best.map(|b| nearest.distance_sq < b.2).unwrap_or(true);
                    if is_better {
                        best = Some((si, i, nearest.distance_sq, nearest.t));
                    }
                }
            }
        }

        let (si, i, _, t) = best?;
        let sp = &mut self.subpaths[si];
        let count = sp.nodes.len();
        let next_i = (i + 1) % count;
        let a = sp.nodes[i].clone();
        let b = sp.nodes[next_i].clone();

        let new_node = match (a.out_world(), b.in_world()) {
            (None, None) => {
                let p = a.point().lerp(b.point(), t);
                Node::corner(p.x, p.y)
            }
            (opt_c1, opt_c2) => {
                let p0 = a.point();
                let p1 = opt_c1.unwrap_or(p0);
                let p3 = b.point();
                let p2 = opt_c2.unwrap_or(p3);
                // De Casteljau subdivision at t
                let q0 = p0.lerp(p1, t);
                let q1 = p1.lerp(p2, t);
                let q2 = p2.lerp(p3, t);
                let r0 = q0.lerp(q1, t);
                let r1 = q1.lerp(q2, t);
                let mid = r0.lerp(r1, t);

                sp.nodes[i].handle_out = Some([q0.x - p0.x, q0.y - p0.y]);
                sp.nodes[next_i].handle_in = Some([q2.x - p3.x, q2.y - p3.y]);
                Node {
                    pos: [mid.x, mid.y],
                    handle_in: Some([r0.x - mid.x, r0.y - mid.y]),
                    handle_out: Some([r1.x - mid.x, r1.y - mid.y]),
                    kind: NodeKind::Smooth,
                }
            }
        };

        let insert_idx = i + 1;
        sp.nodes.insert(insert_idx, new_node);
        Some((si, insert_idx))
    }
}
