use std::collections::BTreeSet;

use fontdb::{Database, Family, Query, Style as FontStyle, Weight};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use ttf_parser::{Face, OutlineBuilder};

use crate::path::VectorPath;
use crate::shape::{ShapeKind, TextData, VectorObject};

pub struct FontEngine {
    db: Database,
    families: Vec<String>,
}

impl Default for FontEngine {
    fn default() -> Self {
        let mut db = Database::new();
        db.load_system_fonts();
        let mut set = BTreeSet::new();
        for face in db.faces() {
            for (name, _) in &face.families {
                set.insert(name.clone());
            }
        }
        let families = set.into_iter().collect();
        Self { db, families }
    }
}

struct KurboOutlineBuilder {
    path: BezPath,
    scale: f64,
    offset_x: f64,
    offset_y: f64,
}

impl OutlineBuilder for KurboOutlineBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to((
            self.offset_x + x as f64 * self.scale,
            self.offset_y - y as f64 * self.scale,
        ));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to((
            self.offset_x + x as f64 * self.scale,
            self.offset_y - y as f64 * self.scale,
        ));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(
            (
                self.offset_x + x1 as f64 * self.scale,
                self.offset_y - y1 as f64 * self.scale,
            ),
            (
                self.offset_x + x as f64 * self.scale,
                self.offset_y - y as f64 * self.scale,
            ),
        );
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.curve_to(
            (
                self.offset_x + x1 as f64 * self.scale,
                self.offset_y - y1 as f64 * self.scale,
            ),
            (
                self.offset_x + x2 as f64 * self.scale,
                self.offset_y - y2 as f64 * self.scale,
            ),
            (
                self.offset_x + x as f64 * self.scale,
                self.offset_y - y as f64 * self.scale,
            ),
        );
    }

    fn close(&mut self) {
        self.path.close_path();
    }
}

impl FontEngine {
    pub fn families(&self) -> &[String] {
        &self.families
    }

    pub fn default_family(&self) -> String {
        for preferred in ["Helvetica Neue", "Arial", "Inter", "SF Pro Text", "Segoe UI"] {
            if self.families.iter().any(|f| f == preferred) {
                return preferred.to_string();
            }
        }
        self.families
            .first()
            .cloned()
            .unwrap_or_else(|| "sans-serif".to_string())
    }

    /// Builds a centered local-space `BezPath` in mm for the given `TextData`.
    /// If `td.on_path` is set, lays out each glyph live along the attached curve.
    pub fn text_to_local_path(&self, td: &TextData) -> BezPath {
        if let Some(ref top) = td.on_path {
            return self.layout_text_on_path(td, top);
        }

        let mut path = self.text_to_local_path_raw(td);
        let bbox = path.bounding_box();
        if !bbox.is_zero_area() {
            let cx = (bbox.x0 + bbox.x1) / 2.0;
            let cy = (bbox.y0 + bbox.y1) / 2.0;
            path.apply_affine(Affine::translate((-cx, -cy)));
        }
        path
    }

    /// Converts a `ShapeKind::Text` object into `ShapeKind::Path` (Ctrl/Cmd+Q).
    pub fn convert_text_to_curves(&self, obj: &mut VectorObject) -> bool {
        if let ShapeKind::Text(ref td) = obj.shape {
            let path = self.text_to_local_path(td);
            let vp = VectorPath::from_kurbo(&path);
            obj.shape = ShapeKind::Path(vp);
            true
        } else {
            false
        }
    }

    /// Returns the exact world-space bounding box of any object (using real glyph outlines for Text).
    pub fn object_world_bounds(&self, obj: &VectorObject) -> Rect {
        match &obj.shape {
            ShapeKind::Text(td) => {
                let mut p = self.text_to_local_path(td);
                p.apply_affine(obj.affine());
                let b = p.bounding_box();
                if b.is_zero_area() {
                    obj.world_bounds()
                } else {
                    b
                }
            }
            _ => obj.world_bounds(),
        }
    }

    /// Resizes any object (including Text, Path, Polygon, Group, Bitmap) to `(new_w, new_h)` around its center.
    pub fn resize_object_to(&self, obj: &mut VectorObject, new_w: f64, new_h: f64) {
        let new_w = new_w.max(0.5);
        let new_h = new_h.max(0.5);
        let rot = obj.rotation_degrees().abs();

        if rot < 0.01 {
            match obj.shape {
                ShapeKind::Rectangle {
                    ref mut width,
                    ref mut height,
                    ..
                }
                | ShapeKind::Ellipse {
                    ref mut width,
                    ref mut height,
                    ..
                }
                | ShapeKind::Polygon {
                    ref mut width,
                    ref mut height,
                    ..
                } => {
                    let old_w = (*width).abs().max(0.5);
                    let old_h = (*height).abs().max(0.5);
                    let avg_scale = ((new_w / old_w) + (new_h / old_h)) * 0.5;
                    *width = new_w;
                    *height = new_h;
                    if let Some(ref mut st) = obj.style.stroke {
                        if st.scale_with_object {
                            st.width_mm = (st.width_mm * avg_scale).clamp(0.05, 200.0);
                        }
                    }
                    return;
                }
                ShapeKind::Text(ref mut td) if td.frame_width_mm.is_some() => {
                    td.frame_width_mm = Some(new_w.max(10.0));
                    return;
                }
                _ => {}
            }
        }

        let bounds = self.object_world_bounds(obj);
        let cur_w = bounds.width().max(0.5);
        let cur_h = bounds.height().max(0.5);
        let sx = new_w / cur_w;
        let sy = new_h / cur_h;
        let cx = (bounds.x0 + bounds.x1) / 2.0;
        let cy = (bounds.y0 + bounds.y1) / 2.0;
        let next = Affine::translate((cx, cy))
            * Affine::scale_non_uniform(sx, sy)
            * Affine::translate((-cx, -cy))
            * obj.affine();
        obj.set_affine(next);
    }

    /// Returns per-glyph outlines (centered horizontally at x=0, baseline at y=0) and their horizontal advance in mm.
    pub fn glyph_outlines_with_advances(&self, td: &TextData) -> Vec<(BezPath, f64)> {
        let query = Query {
            families: &[Family::Name(&td.font_family), Family::SansSerif],
            weight: if td.bold { Weight::BOLD } else { Weight::NORMAL },
            style: if td.italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
            ..Default::default()
        };
        let Some(face_id) = self.db.query(&query) else {
            return Vec::new();
        };

        let mut out = Vec::new();
        self.db.with_face_data(face_id, |data, face_index| {
            let Ok(face) = Face::parse(data, face_index) else {
                return;
            };
            let upem = face.units_per_em().max(1) as f64;
            let scale = td.font_size_mm.max(1.0) / upem;
            for ch in td.content.chars() {
                if ch == '\n' {
                    continue;
                }
                let mut builder = KurboOutlineBuilder {
                    path: BezPath::new(),
                    scale,
                    offset_x: 0.0,
                    offset_y: 0.0,
                };
                let adv = if let Some(gid) = face.glyph_index(ch) {
                    face.outline_glyph(gid, &mut builder);
                    face.glyph_hor_advance(gid).unwrap_or((upem * 0.5) as u16) as f64 * scale
                } else {
                    td.font_size_mm * 0.4
                };
                let mut gpath = builder.path;
                gpath.apply_affine(Affine::translate((-adv / 2.0, 0.0)));
                out.push((gpath, adv));
            }
        });
        out
    }

    fn layout_text_on_path(&self, td: &TextData, top: &crate::shape::TextOnPath) -> BezPath {
        let glyphs = self.glyph_outlines_with_advances(td);
        if glyphs.is_empty() {
            return BezPath::new();
        }

        let target_bez = top.path.to_kurbo();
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
            return BezPath::new();
        }

        if top.flip_side {
            poly.reverse();
        }

        let mut cum_len = vec![0.0_f64; poly.len()];
        for i in 1..poly.len() {
            cum_len[i] = cum_len[i - 1] + poly[i - 1].distance(poly[i]);
        }
        let total_len = *cum_len.last().unwrap_or(&0.0);
        if total_len < 1.0 {
            return BezPath::new();
        }

        let mut combined = BezPath::new();
        let start_dist = top.offset_ratio.rem_euclid(1.0) * total_len;
        let mut cursor_dist = start_dist;

        for (mut gpath, adv) in glyphs {
            let step = (adv + top.letter_spacing_mm).max(0.5);
            let mid_dist = (cursor_dist + adv / 2.0).rem_euclid(total_len);
            let idx = match cum_len.binary_search_by(|d| d.partial_cmp(&mid_dist).unwrap()) {
                Ok(i) => i.min(poly.len() - 2),
                Err(i) => i.saturating_sub(1).min(poly.len() - 2),
            };
            let seg_len = (cum_len[idx + 1] - cum_len[idx]).max(1e-6);
            let t = ((mid_dist - cum_len[idx]) / seg_len).clamp(0.0, 1.0);
            let a = poly[idx];
            let b = poly[idx + 1];
            let pos = a.lerp(b, t);
            let angle = (b.y - a.y).atan2(b.x - a.x);

            // Outward normal (perpendicular to tangent)
            let nx = angle.sin();
            let ny = -angle.cos();
            let shifted = Point::new(pos.x + nx * top.distance_mm, pos.y + ny * top.distance_mm);

            let xf = Affine::translate((shifted.x, shifted.y)) * Affine::rotate(angle);
            gpath.apply_affine(xf);
            combined.extend(gpath.elements().iter().copied());
            cursor_dist += step;
        }
        combined
    }

    /// Returns the local-space (top, bottom) points of the text caret at `char_idx`.
    pub fn caret_local_segment(&self, td: &TextData, char_idx: usize) -> (Point, Point) {
        let query = Query {
            families: &[Family::Name(&td.font_family), Family::SansSerif],
            weight: if td.bold { Weight::BOLD } else { Weight::NORMAL },
            style: if td.italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
            ..Default::default()
        };

        let line_height = td.font_size_mm * 1.2;
        let mut caret_x = 0.0;
        let mut caret_y = 0.0;

        if let Some(face_id) = self.db.query(&query) {
            self.db.with_face_data(face_id, |data, face_index| {
                let Ok(face) = Face::parse(data, face_index) else {
                    return;
                };
                let upem = face.units_per_em().max(1) as f64;
                let scale = td.font_size_mm.max(1.0) / upem;
                let mut pen_x = 0.0;
                let mut pen_y = 0.0;
                for (idx, ch) in td.content.chars().enumerate() {
                    if idx == char_idx {
                        caret_x = pen_x;
                        caret_y = pen_y;
                        break;
                    }
                    if ch == '\n' {
                        pen_x = 0.0;
                        pen_y += line_height;
                        continue;
                    }
                    if let Some(gid) = face.glyph_index(ch) {
                        let adv = face.glyph_hor_advance(gid).unwrap_or((upem * 0.5) as u16) as f64;
                        pen_x += adv * scale;
                    } else {
                        pen_x += td.font_size_mm * 0.4;
                    }
                    caret_x = pen_x;
                    caret_y = pen_y;
                }
            });
        }

        // Apply same centering offset as `text_to_local_path`
        let full_path = self.text_to_local_path_raw(td);
        let bbox = full_path.bounding_box();
        let (off_x, off_y) = if !bbox.is_zero_area() {
            ((bbox.x0 + bbox.x1) / 2.0, (bbox.y0 + bbox.y1) / 2.0)
        } else {
            (0.0, 0.0)
        };

        let x = caret_x - off_x;
        let top_y = caret_y - td.font_size_mm * 0.85 - off_y;
        let bot_y = caret_y + td.font_size_mm * 0.25 - off_y;
        (Point::new(x, top_y), Point::new(x, bot_y))
    }

    /// Returns local-space highlight rectangles covering characters `[start_idx..end_idx)`.
    pub fn selection_local_rects(
        &self,
        td: &TextData,
        start_idx: usize,
        end_idx: usize,
    ) -> Vec<Rect> {
        if start_idx >= end_idx {
            return Vec::new();
        }
        let query = Query {
            families: &[Family::Name(&td.font_family), Family::SansSerif],
            weight: if td.bold { Weight::BOLD } else { Weight::NORMAL },
            style: if td.italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
            ..Default::default()
        };

        let line_height = td.font_size_mm * 1.2;
        let mut raw_rects: Vec<Rect> = Vec::new();

        if let Some(face_id) = self.db.query(&query) {
            self.db.with_face_data(face_id, |data, face_index| {
                let Ok(face) = Face::parse(data, face_index) else {
                    return;
                };
                let upem = face.units_per_em().max(1) as f64;
                let scale = td.font_size_mm.max(1.0) / upem;
                let mut pen_x = 0.0;
                let mut pen_y = 0.0;
                let mut line_sel_start: Option<f64> = None;

                for (idx, ch) in td.content.chars().enumerate() {
                    let in_sel = idx >= start_idx && idx < end_idx;
                    if in_sel && line_sel_start.is_none() {
                        line_sel_start = Some(pen_x);
                    }

                    if ch == '\n' {
                        if let Some(sx) = line_sel_start.take() {
                            let ex = pen_x.max(sx + td.font_size_mm * 0.25);
                            raw_rects.push(Rect::new(
                                sx,
                                pen_y - td.font_size_mm * 0.85,
                                ex,
                                pen_y + td.font_size_mm * 0.25,
                            ));
                        }
                        pen_x = 0.0;
                        pen_y += line_height;
                        continue;
                    }

                    let adv_mm = if let Some(gid) = face.glyph_index(ch) {
                        face.glyph_hor_advance(gid).unwrap_or((upem * 0.5) as u16) as f64 * scale
                    } else {
                        td.font_size_mm * 0.4
                    };
                    pen_x += adv_mm;

                    if idx + 1 == end_idx {
                        if let Some(sx) = line_sel_start.take() {
                            raw_rects.push(Rect::new(
                                sx,
                                pen_y - td.font_size_mm * 0.85,
                                pen_x,
                                pen_y + td.font_size_mm * 0.25,
                            ));
                        }
                    }
                }

                if let Some(sx) = line_sel_start.take() {
                    raw_rects.push(Rect::new(
                        sx,
                        pen_y - td.font_size_mm * 0.85,
                        pen_x,
                        pen_y + td.font_size_mm * 0.25,
                    ));
                }
            });
        }

        let full_path = self.text_to_local_path_raw(td);
        let bbox = full_path.bounding_box();
        let (off_x, off_y) = if !bbox.is_zero_area() {
            ((bbox.x0 + bbox.x1) / 2.0, (bbox.y0 + bbox.y1) / 2.0)
        } else {
            (0.0, 0.0)
        };

        raw_rects
            .into_iter()
            .map(|r| Rect::new(r.x0 - off_x, r.y0 - off_y, r.x1 - off_x, r.y1 - off_y))
            .collect()
    }

    fn text_to_local_path_raw(&self, td: &TextData) -> BezPath {
        let query = Query {
            families: &[Family::Name(&td.font_family), Family::SansSerif],
            weight: if td.bold { Weight::BOLD } else { Weight::NORMAL },
            style: if td.italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
            ..Default::default()
        };

        let Some(face_id) = self.db.query(&query) else {
            return ShapeKind::Text(td.clone()).to_local_path();
        };

        let mut built: Option<BezPath> = None;
        self.db.with_face_data(face_id, |data, face_index| {
            let Ok(face) = Face::parse(data, face_index) else {
                return;
            };
            let upem = face.units_per_em().max(1) as f64;
            let scale = td.font_size_mm.max(1.0) / upem;
            let line_height = td.font_size_mm * td.line_height.clamp(0.5, 4.0);
            let tracking = td.letter_spacing_mm;

            let measure_str = |s: &str| -> f64 {
                let mut w = 0.0;
                let chars: Vec<char> = s.chars().collect();
                for (idx, &ch) in chars.iter().enumerate() {
                    let adv = if let Some(gid) = face.glyph_index(ch) {
                        face.glyph_hor_advance(gid).unwrap_or((upem * 0.5) as u16) as f64 * scale
                    } else {
                        td.font_size_mm * 0.4
                    };
                    w += adv;
                    if idx + 1 < chars.len() {
                        w += tracking;
                    }
                }
                w
            };

            let lines: Vec<String> = if let Some(frame_w) = td.frame_width_mm {
                let limit = frame_w.max(10.0);
                let mut wrapped: Vec<String> = Vec::new();
                for para in td.content.split('\n') {
                    if para.is_empty() {
                        wrapped.push(String::new());
                        continue;
                    }
                    let mut cur_line = String::new();
                    for word in para.split_whitespace() {
                        let cand = if cur_line.is_empty() {
                            word.to_string()
                        } else {
                            format!("{} {}", cur_line, word)
                        };
                        if !cur_line.is_empty() && measure_str(&cand) > limit {
                            wrapped.push(std::mem::take(&mut cur_line));
                            if measure_str(word) > limit {
                                // Long single word: break by character
                                let mut chunk = String::new();
                                for ch in word.chars() {
                                    let mut next = chunk.clone();
                                    next.push(ch);
                                    if !chunk.is_empty() && measure_str(&next) > limit {
                                        wrapped.push(std::mem::take(&mut chunk));
                                    }
                                    chunk.push(ch);
                                }
                                cur_line = chunk;
                            } else {
                                cur_line = word.to_string();
                            }
                        } else {
                            cur_line = cand;
                        }
                    }
                    wrapped.push(cur_line);
                }
                wrapped
            } else {
                td.content.split('\n').map(|s| s.to_string()).collect()
            };

            let line_widths: Vec<f64> = lines.iter().map(|l| measure_str(l)).collect();
            let max_w = td
                .frame_width_mm
                .map(|fw| fw.max(10.0))
                .unwrap_or_else(|| line_widths.iter().copied().fold(0.0_f64, f64::max));

            let mut builder = KurboOutlineBuilder {
                path: BezPath::new(),
                scale,
                offset_x: 0.0,
                offset_y: 0.0,
            };

            for (li, line) in lines.iter().enumerate() {
                let lw = line_widths[li];
                let mut pen_x = match td.align {
                    crate::shape::TextAlign::Left => 0.0,
                    crate::shape::TextAlign::Center => (max_w - lw) * 0.5,
                    crate::shape::TextAlign::Right => max_w - lw,
                };
                let pen_y = li as f64 * line_height;
                for ch in line.chars() {
                    if let Some(gid) = face.glyph_index(ch) {
                        builder.offset_x = pen_x;
                        builder.offset_y = pen_y;
                        face.outline_glyph(gid, &mut builder);
                        let adv = face.glyph_hor_advance(gid).unwrap_or((upem * 0.5) as u16) as f64;
                        pen_x += adv * scale + tracking;
                    } else {
                        pen_x += td.font_size_mm * 0.4 + tracking;
                    }
                }
            }
            built = Some(builder.path);
        });

        built.unwrap_or_else(|| ShapeKind::Text(td.clone()).to_local_path())
    }
}
