//! Node-editing operations used by the Shape tool (F10).
//!
//! All indices are `(subpath, node)` pairs and operate on `VectorPath` in
//! object-local coordinates. Callers are responsible for undo snapshots and
//! for clearing a selection that may have shifted after a structural edit.

use crate::path::{Node, NodeKind, SubPath, VectorPath};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeAlign {
    /// Same x — leftmost selected node.
    Left,
    /// Same x — horizontal centre of the selected nodes.
    CenterHorizontal,
    /// Same x — rightmost selected node.
    Right,
    /// Same y — topmost selected node.
    Top,
    /// Same y — vertical centre of the selected nodes.
    CenterVertical,
    /// Same y — bottommost selected node.
    Bottom,
}

fn valid_selection(vp: &VectorPath, selection: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = selection
        .iter()
        .copied()
        .filter(|(si, ni)| {
            vp.subpaths
                .get(*si)
                .and_then(|sp| sp.nodes.get(*ni))
                .is_some()
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Changes the node kind of every selected node. Smooth/Symmetrical nodes keep
/// their opposite handle in sync using the same rule as dragging a handle.
pub fn set_node_kind(vp: &mut VectorPath, selection: &[(usize, usize)], kind: NodeKind) -> bool {
    let sel = valid_selection(vp, selection);
    if sel.is_empty() {
        return false;
    }
    for (si, ni) in sel {
        if let Some(n) = vp
            .subpaths
            .get_mut(si)
            .and_then(|sp| sp.nodes.get_mut(ni))
        {
            n.kind = kind;
            if n.handle_out.is_some() {
                n.sync_opposite_handle(true);
            } else if n.handle_in.is_some() {
                n.sync_opposite_handle(false);
            }
        }
    }
    true
}

/// Aligns selected nodes to the selection's bounding box.
pub fn align_nodes(vp: &mut VectorPath, selection: &[(usize, usize)], align: NodeAlign) -> bool {
    let sel = valid_selection(vp, selection);
    if sel.len() < 2 {
        return false;
    }
    let positions: Vec<(usize, usize, f64, f64)> = sel
        .iter()
        .filter_map(|&(si, ni)| {
            let n = vp.subpaths.get(si)?.nodes.get(ni)?;
            Some((si, ni, n.pos[0], n.pos[1]))
        })
        .collect();
    let min_x = positions.iter().map(|p| p.2).fold(f64::INFINITY, f64::min);
    let max_x = positions
        .iter()
        .map(|p| p.2)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = positions.iter().map(|p| p.3).fold(f64::INFINITY, f64::min);
    let max_y = positions
        .iter()
        .map(|p| p.3)
        .fold(f64::NEG_INFINITY, f64::max);
    let mid_x = (min_x + max_x) * 0.5;
    let mid_y = (min_y + max_y) * 0.5;
    let mut changed = false;
    for (si, ni, x, y) in positions {
        let (nx, ny) = match align {
            NodeAlign::Left => (min_x, y),
            NodeAlign::CenterHorizontal => (mid_x, y),
            NodeAlign::Right => (max_x, y),
            NodeAlign::Top => (x, min_y),
            NodeAlign::CenterVertical => (x, mid_y),
            NodeAlign::Bottom => (x, max_y),
        };
        if (nx - x).abs() > 1e-9 || (ny - y).abs() > 1e-9 {
            if let Some(n) = vp
                .subpaths
                .get_mut(si)
                .and_then(|sp| sp.nodes.get_mut(ni))
            {
                n.pos = [nx, ny];
                changed = true;
            }
        }
    }
    changed
}

/// Evenly spaces 3+ selected nodes between the first and last along one axis.
pub fn distribute_nodes(
    vp: &mut VectorPath,
    selection: &[(usize, usize)],
    horizontal: bool,
) -> bool {
    let mut pts: Vec<(usize, usize, f64)> = valid_selection(vp, selection)
        .into_iter()
        .filter_map(|(si, ni)| {
            let n = vp.subpaths.get(si)?.nodes.get(ni)?;
            let v = if horizontal { n.pos[0] } else { n.pos[1] };
            Some((si, ni, v))
        })
        .collect();
    if pts.len() < 3 {
        return false;
    }
    pts.sort_by(|a, b| a.2.total_cmp(&b.2));
    let first = pts.first().unwrap().2;
    let last = pts.last().unwrap().2;
    if (last - first).abs() < 1e-9 {
        return false;
    }
    let count = pts.len();
    let mut changed = false;
    for (k, (si, ni, old)) in pts.into_iter().enumerate() {
        let target = first + (last - first) * (k as f64 / (count - 1) as f64);
        if (target - old).abs() > 1e-9 {
            if let Some(n) = vp
                .subpaths
                .get_mut(si)
                .and_then(|sp| sp.nodes.get_mut(ni))
            {
                if horizontal {
                    n.pos[0] = target;
                } else {
                    n.pos[1] = target;
                }
                changed = true;
            }
        }
    }
    changed
}

/// Collects the segments touching the selected nodes as `(subpath, start_idx)`.
fn affected_segments(vp: &VectorPath, selection: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (si, ni) in valid_selection(vp, selection) {
        let Some(sp) = vp.subpaths.get(si) else {
            continue;
        };
        let n = sp.nodes.len();
        if n < 2 {
            continue;
        }
        if ni >= n {
            continue;
        }
        if sp.closed {
            out.push((si, ni));
            out.push((si, (ni + n - 1) % n));
        } else {
            if ni > 0 {
                out.push((si, ni - 1));
            }
            if ni + 1 < n {
                out.push((si, ni));
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Converts the segments touching the selected nodes to straight lines by
/// deleting their control handles.
pub fn straighten_segments_at_nodes(vp: &mut VectorPath, selection: &[(usize, usize)]) -> bool {
    let segments = affected_segments(vp, selection);
    let mut changed = false;
    for (si, seg) in segments {
        let Some(sp) = vp.subpaths.get_mut(si) else {
            continue;
        };
        let n = sp.nodes.len();
        if n < 2 {
            continue;
        }
        let end = (seg + 1) % n;
        if sp.nodes[seg].handle_out.is_some() || sp.nodes[end].handle_in.is_some() {
            changed = true;
        }
        sp.nodes[seg].handle_out = None;
        sp.nodes[end].handle_in = None;
    }
    changed
}

/// Converts the segments touching the selected nodes to curves. Segments that
/// are already curved are left untouched; straight ones get handles at 1/3
/// and 2/3 of the chord so their shape does not jump when converted.
pub fn curve_segments_at_nodes(vp: &mut VectorPath, selection: &[(usize, usize)]) -> bool {
    let segments = affected_segments(vp, selection);
    let mut changed = false;
    for (si, seg) in segments {
        let Some(sp) = vp.subpaths.get_mut(si) else {
            continue;
        };
        let n = sp.nodes.len();
        if n < 2 {
            continue;
        }
        let end = (seg + 1) % n;
        let a_handles = sp.nodes[seg].handle_out.is_some();
        let b_handles = sp.nodes[end].handle_in.is_some();
        if a_handles || b_handles {
            continue;
        }
        let a = sp.nodes[seg].point();
        let b = sp.nodes[end].point();
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        if dx.hypot(dy) < 1e-6 {
            continue;
        }
        sp.nodes[seg].handle_out = Some([dx / 3.0, dy / 3.0]);
        sp.nodes[end].handle_in = Some([-dx / 3.0, -dy / 3.0]);
        changed = true;
    }
    changed
}

/// Closes an open subpath. Coincident end nodes are merged so the incoming
/// handle of the old end node is preserved.
pub fn close_subpath(vp: &mut VectorPath, si: usize) -> bool {
    let Some(sp) = vp.subpaths.get_mut(si) else {
        return false;
    };
    if sp.closed || sp.nodes.len() < 2 {
        return false;
    }
    let n = sp.nodes.len();
    let first = sp.nodes[0].point();
    let last = sp.nodes[n - 1].point();
    if n > 2 && (first.x - last.x).hypot(first.y - last.y) < 1e-4 {
        let last = sp.nodes.pop().unwrap();
        if sp.nodes[0].handle_in.is_none() {
            sp.nodes[0].handle_in = last.handle_in;
        }
    }
    sp.closed = true;
    true
}

fn reverse_nodes(mut nodes: Vec<Node>) -> Vec<Node> {
    nodes.reverse();
    for n in &mut nodes {
        std::mem::swap(&mut n.handle_in, &mut n.handle_out);
    }
    nodes
}

/// Breaks a subpath at a node:
/// * closed subpath -> opened at that node (the node is duplicated at the ends)
/// * open subpath, interior node -> split in two subpaths, sharing the node
/// * open subpath, end node -> not possible
pub fn break_subpath_at_node(vp: &mut VectorPath, si: usize, ni: usize) -> bool {
    let Some(sp) = vp.subpaths.get(si) else {
        return false;
    };
    if ni >= sp.nodes.len() || sp.nodes.len() < 2 {
        return false;
    }
    if sp.closed {
        let mut rotated: Vec<Node> = sp.nodes[ni..].to_vec();
        rotated.extend_from_slice(&sp.nodes[..ni]);
        let start = rotated[0].clone();
        rotated.push(start);
        if let Some(sp) = vp.subpaths.get_mut(si) {
            sp.nodes = rotated;
            sp.closed = false;
        }
        true
    } else if ni > 0 && ni + 1 < sp.nodes.len() {
        let tail: Vec<Node> = sp.nodes[ni..].to_vec();
        if let Some(sp) = vp.subpaths.get_mut(si) {
            // Include the shared/duplicated node at the end of the first part.
            sp.nodes.truncate(ni + 1);
        }
        vp.subpaths.insert(
            si + 1,
            SubPath {
                nodes: tail,
                closed: false,
            },
        );
        true
    } else {
        false
    }
}

/// Joins two selected endpoints of two different open subpaths.
/// Coincident endpoints are merged into a single node; otherwise the two
/// endpoints are connected with a straight line segment.
pub fn join_selected_nodes(vp: &mut VectorPath, selection: &[(usize, usize)]) -> bool {
    let sel = valid_selection(vp, selection);
    if sel.len() != 2 {
        return false;
    }
    let (si_a, ni_a) = sel[0];
    let (si_b, ni_b) = sel[1];
    if si_a == si_b {
        return false;
    }
    let Some(a) = vp.subpaths.get(si_a) else {
        return false;
    };
    let Some(b) = vp.subpaths.get(si_b) else {
        return false;
    };
    if a.closed || b.closed || a.nodes.len() < 2 || b.nodes.len() < 2 {
        return false;
    }
    if !(ni_a == 0 || ni_a + 1 == a.nodes.len()) {
        return false;
    }
    if !(ni_b == 0 || ni_b + 1 == b.nodes.len()) {
        return false;
    }

    let mut a_nodes = a.nodes.clone();
    let mut b_nodes = b.nodes.clone();
    if ni_a == 0 {
        a_nodes = reverse_nodes(a_nodes);
    }
    if ni_b + 1 == b_nodes.len() {
        b_nodes = reverse_nodes(b_nodes);
    }
    let a_end = a_nodes.last().unwrap().point();
    let b_start = b_nodes.first().unwrap().point();
    let dist = (a_end.x - b_start.x).hypot(a_end.y - b_start.y);
    if dist < 0.05 {
        let b_first = b_nodes.remove(0);
        if let Some(last) = a_nodes.last_mut() {
            last.handle_out = b_first.handle_out;
        }
    }
    a_nodes.extend(b_nodes);

    let (lo, hi) = if si_a < si_b {
        (si_a, si_b)
    } else {
        (si_b, si_a)
    };
    vp.subpaths.remove(hi);
    vp.subpaths.remove(lo);
    vp.subpaths.insert(
        lo.min(vp.subpaths.len()),
        SubPath {
            nodes: a_nodes,
            closed: false,
        },
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Node;

    fn sample_path() -> VectorPath {
        // Open 4-node polyline: (0,0) (10,0) (10,10) (0,10)
        VectorPath {
            subpaths: vec![SubPath {
                nodes: vec![
                    Node::corner(0.0, 0.0),
                    Node::corner(10.0, 0.0),
                    Node::corner(10.0, 10.0),
                    Node::corner(0.0, 10.0),
                ],
                closed: false,
            }],
        }
    }

    #[test]
    fn align_and_distribute_nodes() {
        let mut vp = sample_path();
        assert!(align_nodes(&mut vp, &[(0, 0), (0, 2)], NodeAlign::Left));
        assert_eq!(vp.subpaths[0].nodes[2].pos, [0.0, 10.0]);
        assert!(align_nodes(&mut vp, &[(0, 0), (0, 3)], NodeAlign::Bottom));
        assert_eq!(vp.subpaths[0].nodes[0].pos[1], 10.0);

        let mut vp2 = sample_path();
        assert!(distribute_nodes(&mut vp2, &[(0, 0), (0, 1), (0, 3)], true));
        // Sorted by x: node 0 (0), node 3 (0), node 1 (10) -> node 3 goes to x=5.
        assert!((vp2.subpaths[0].nodes[3].pos[0] - 5.0).abs() < 1e-4);

        vp2.subpaths[0].nodes.push(Node::corner(10.0, 5.0));
        assert!(distribute_nodes(&mut vp2, &[(0, 1), (0, 2), (0, 3), (0, 4)], false));
    }

    #[test]
    fn close_and_break_subpath() {
        let mut vp = sample_path();
        assert!(close_subpath(&mut vp, 0));
        assert!(vp.subpaths[0].closed);
        assert!(break_subpath_at_node(&mut vp, 0, 2));
        assert!(!vp.subpaths[0].closed);
        assert_eq!(vp.subpaths[0].nodes.len(), 5);
        // The path still starts and ends at the same (duplicated) point.
        assert_eq!(
            vp.subpaths[0].nodes.first().unwrap().pos,
            vp.subpaths[0].nodes.last().unwrap().pos
        );
    }

    #[test]
    fn break_open_subpath_splits_it() {
        let mut vp = sample_path();
        assert!(break_subpath_at_node(&mut vp, 0, 1));
        assert_eq!(vp.subpaths.len(), 2);
        assert_eq!(vp.subpaths[0].nodes.len(), 2); // 0..=1 (shared node duplicated)
        assert_eq!(vp.subpaths[1].nodes.len(), 3);
        assert!(!break_subpath_at_node(&mut vp, 0, 0));
    }

    #[test]
    fn line_curve_toggle() {
        let mut vp = sample_path();
        assert!(curve_segments_at_nodes(&mut vp, &[(0, 1)]));
        assert!(vp.subpaths[0].nodes[0].handle_out.is_some());
        assert!(vp.subpaths[0].nodes[1].handle_in.is_some());
        assert!(vp.subpaths[0].nodes[1].handle_out.is_some());
        assert!(straighten_segments_at_nodes(&mut vp, &[(0, 1)]));
        assert!(vp.subpaths[0].nodes[1].handle_in.is_none());
        assert!(vp.subpaths[0].nodes[1].handle_out.is_none());
    }

    #[test]
    fn join_two_open_subpaths() {
        let mut vp = VectorPath {
            subpaths: vec![
                SubPath {
                    nodes: vec![Node::corner(0.0, 0.0), Node::corner(10.0, 0.0)],
                    closed: false,
                },
                SubPath {
                    nodes: vec![Node::corner(10.0, 0.0), Node::corner(20.0, 0.0)],
                    closed: false,
                },
            ],
        };
        // Join end of first with start of second: coincident -> merged.
        assert!(join_selected_nodes(&mut vp, &[(0, 1), (1, 0)]));
        assert_eq!(vp.subpaths.len(), 1);
        assert_eq!(vp.subpaths[0].nodes.len(), 3);
        assert!(vp.subpaths[0].nodes[0].handle_in.is_none());
    }

    #[test]
    fn join_with_line_when_endpoints_differ() {
        let mut vp = VectorPath {
            subpaths: vec![
                SubPath {
                    nodes: vec![Node::corner(0.0, 0.0), Node::corner(10.0, 0.0)],
                    closed: false,
                },
                SubPath {
                    nodes: vec![Node::corner(30.0, 0.0), Node::corner(40.0, 0.0)],
                    closed: false,
                },
            ],
        };
        // Join end of first with end of second (reversed internally).
        assert!(join_selected_nodes(&mut vp, &[(0, 1), (1, 1)]));
        assert_eq!(vp.subpaths[0].nodes.len(), 4);
        assert_eq!(vp.subpaths[0].nodes[2].pos, [40.0, 0.0]);
    }

    #[test]
    fn node_kind_conversion() {
        let mut vp = sample_path();
        vp.subpaths[0].nodes[1].handle_in = Some([-2.0, 0.0]);
        vp.subpaths[0].nodes[1].handle_out = Some([3.0, 0.0]);
        vp.subpaths[0].nodes[1].kind = NodeKind::Cusp;
        assert!(set_node_kind(&mut vp, &[(0, 1)], NodeKind::Symmetrical));
        assert_eq!(vp.subpaths[0].nodes[1].handle_in, Some([-3.0, 0.0]));
    }
}
