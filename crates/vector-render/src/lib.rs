pub mod vello_gpu;

use std::io::Cursor;

pub use vello_gpu::VelloGpuRenderer;

use kurbo::{Affine, BezPath, PathEl, Point, Shape};
use tiny_skia::{
    Color as SkiaColor, FillRule, FilterQuality, GradientStop, LinearGradient, Mask, Paint,
    PathBuilder, Pattern as SkiaPattern, Pixmap, PixmapPaint, PixmapRef, Point as SkiaPoint,
    RadialGradient, Shader, SpreadMode, Stroke, Transform,
};
use vector_core::{
    build_block_shadow_object, build_live_contour_objects, build_stroke_arrowheads, BitmapData,
    Color, ContourDirection, Document, FillStyle, FontEngine, FountainKind, FountainTransparency,
    GuidelineOrientation, LineJoin, MeshFill, PatternFill, PatternKind, ShapeKind, StrokeStyle,
    VectorObject,
};

#[derive(Debug, Clone, Copy)]
pub struct ViewportTransform {
    /// World-space (mm) point at the center of the viewport.
    pub center_mm: (f64, f64),
    /// Pixels per millimeter (zoom factor). At 100% zoom, ~3.7795 px/mm (96 DPI).
    pub px_per_mm: f32,
    pub width_px: u32,
    pub height_px: u32,
    /// CorelDRAW Wireframe view: renders vector outlines only (no fills or drop shadows).
    pub wireframe: bool,
}

impl ViewportTransform {
    pub fn new(width_px: u32, height_px: u32) -> Self {
        Self {
            center_mm: (105.0, 148.5),
            px_per_mm: 2.5,
            width_px: width_px.max(1),
            height_px: height_px.max(1),
            wireframe: false,
        }
    }

    pub fn world_to_screen(&self, pt: Point) -> (f32, f32) {
        let sx = (pt.x - self.center_mm.0) as f32 * self.px_per_mm + self.width_px as f32 / 2.0;
        let sy = (pt.y - self.center_mm.1) as f32 * self.px_per_mm + self.height_px as f32 / 2.0;
        (sx, sy)
    }

    pub fn screen_to_world(&self, sx: f32, sy: f32) -> Point {
        let wx = ((sx - self.width_px as f32 / 2.0) / self.px_per_mm) as f64 + self.center_mm.0;
        let wy = ((sy - self.height_px as f32 / 2.0) / self.px_per_mm) as f64 + self.center_mm.1;
        Point::new(wx, wy)
    }

    pub fn to_skia_transform(&self) -> Transform {
        let tx = self.width_px as f32 / 2.0 - (self.center_mm.0 as f32 * self.px_per_mm);
        let ty = self.height_px as f32 / 2.0 - (self.center_mm.1 as f32 * self.px_per_mm);
        Transform::from_row(self.px_per_mm, 0.0, 0.0, self.px_per_mm, tx, ty)
    }
}

pub trait VectorRenderer {
    fn render_document(
        &mut self,
        doc: &Document,
        viewport: &ViewportTransform,
        fonts: &FontEngine,
    ) -> &[u8];
}

/// Automatically uses GPU (`vello` / `wgpu` Metal/DX12/Vulkan) with seamless CPU (`tiny-skia`) fallback.
pub enum HybridRenderer {
    Gpu(VelloGpuRenderer),
    Cpu(TinySkiaRenderer),
}

impl Default for HybridRenderer {
    fn default() -> Self {
        match VelloGpuRenderer::try_new() {
            Ok(gpu) => HybridRenderer::Gpu(gpu),
            Err(_) => HybridRenderer::Cpu(TinySkiaRenderer::default()),
        }
    }
}

impl HybridRenderer {
    pub fn backend_name(&self) -> &'static str {
        match self {
            HybridRenderer::Gpu(_) => "GPU (Vello/wgpu)",
            HybridRenderer::Cpu(_) => "CPU (tiny-skia)",
        }
    }

    pub fn is_gpu(&self) -> bool {
        matches!(self, HybridRenderer::Gpu(_))
    }

    pub fn set_gpu(&mut self, enable_gpu: bool) {
        if enable_gpu && !self.is_gpu() {
            if let Ok(gpu) = VelloGpuRenderer::try_new() {
                *self = HybridRenderer::Gpu(gpu);
            }
        } else if !enable_gpu && self.is_gpu() {
            *self = HybridRenderer::Cpu(TinySkiaRenderer::default());
        }
    }
}

impl VectorRenderer for HybridRenderer {
    fn render_document(
        &mut self,
        doc: &Document,
        viewport: &ViewportTransform,
        fonts: &FontEngine,
    ) -> &[u8] {
        match self {
            HybridRenderer::Gpu(g) => g.render_document(doc, viewport, fonts),
            HybridRenderer::Cpu(c) => c.render_document(doc, viewport, fonts),
        }
    }
}

pub struct TinySkiaRenderer {
    pixmap: Pixmap,
}

impl Default for TinySkiaRenderer {
    fn default() -> Self {
        Self {
            pixmap: Pixmap::new(1, 1).expect("1x1 pixmap"),
        }
    }
}

impl TinySkiaRenderer {
    fn ensure_size(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.pixmap.width() != w || self.pixmap.height() != h {
            self.pixmap = Pixmap::new(w, h).expect("valid pixmap size");
        }
    }

    fn draw_page(&mut self, doc: &Document, ts: Transform) {
        let page = doc.active_page();
        let w = page.width_mm as f32;
        let h = page.height_mm as f32;

        // Drop shadow behind page
        let mut shadow_pb = PathBuilder::new();
        shadow_pb.push_rect(tiny_skia::Rect::from_xywh(2.5, 2.5, w, h).unwrap());
        if let Some(shadow_path) = shadow_pb.finish() {
            let mut paint = Paint::default();
            paint.set_color_rgba8(10, 10, 12, 110);
            self.pixmap
                .fill_path(&shadow_path, &paint, FillRule::Winding, ts, None);
        }

        // Printable page (custom background or crisp white)
        let bg = page.background.unwrap_or(Color::WHITE);
        let mut page_pb = PathBuilder::new();
        page_pb.push_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, w, h).unwrap());
        if let Some(page_path) = page_pb.finish() {
            let mut paint = Paint::default();
            paint.set_color_rgba8(bg.r, bg.g, bg.b, bg.a);
            self.pixmap
                .fill_path(&page_path, &paint, FillRule::Winding, ts, None);

            // Optional Grid inside Page
            if doc.snap.show_grid && doc.snap.grid_spacing_mm >= 1.0 {
                let step = doc.snap.grid_spacing_mm as f32;
                let mut grid_pb = PathBuilder::new();
                let mut x = step;
                while x < w {
                    grid_pb.move_to(x, 0.0);
                    grid_pb.line_to(x, h);
                    x += step;
                }
                let mut y = step;
                while y < h {
                    grid_pb.move_to(0.0, y);
                    grid_pb.line_to(w, y);
                    y += step;
                }
                if let Some(grid_path) = grid_pb.finish() {
                    let mut gp = Paint::default();
                    gp.set_color_rgba8(210, 215, 225, 160);
                    let mut gs = Stroke::default();
                    gs.width = 0.15;
                    self.pixmap.stroke_path(&grid_path, &gp, &gs, ts, None);
                }
            }

            let mut border_paint = Paint::default();
            border_paint.set_color_rgba8(90, 90, 98, 255);
            let mut stroke = Stroke::default();
            stroke.width = 0.3;
            self.pixmap
                .stroke_path(&page_path, &border_paint, &stroke, ts, None);

            // Live Bleed guide (red dashed box outside page trim box)
            if page.show_bleed && page.bleed_mm > 0.0 {
                let b = page.bleed_mm as f32;
                if let Some(br) = tiny_skia::Rect::from_xywh(-b, -b, w + b * 2.0, h + b * 2.0) {
                    let bp = PathBuilder::from_rect(br);
                    let mut paint = Paint::default();
                    paint.set_color_rgba8(239, 83, 80, 215);
                    let mut st = Stroke::default();
                    st.width = 0.35;
                    st.dash = tiny_skia::StrokeDash::new(vec![2.0, 1.5], 0.0);
                    self.pixmap.stroke_path(&bp, &paint, &st, ts, None);
                }
            }

            // Live Safe Margin guide (blue dashed box inside page trim box)
            if page.show_safe_margin && page.safe_margin_mm > 0.0 {
                let m = page.safe_margin_mm as f32;
                if w > m * 2.0 && h > m * 2.0 {
                    if let Some(mr) = tiny_skia::Rect::from_xywh(m, m, w - m * 2.0, h - m * 2.0) {
                        let mp = PathBuilder::from_rect(mr);
                        let mut paint = Paint::default();
                        paint.set_color_rgba8(66, 165, 245, 200);
                        let mut st = Stroke::default();
                        st.width = 0.3;
                        st.dash = tiny_skia::StrokeDash::new(vec![1.5, 1.5], 0.0);
                        self.pixmap.stroke_path(&mp, &paint, &st, ts, None);
                    }
                }
            }
        }
    }

    fn draw_guidelines(&mut self, doc: &Document, ts: Transform) {
        let page = doc.active_page();
        if page.guidelines.is_empty() {
            return;
        }
        let mut pb = PathBuilder::new();
        for g in &page.guidelines {
            let pos = g.pos_mm as f32;
            match g.orientation {
                GuidelineOrientation::Horizontal => {
                    pb.move_to(-2000.0, pos);
                    pb.line_to(2000.0, pos);
                }
                GuidelineOrientation::Vertical => {
                    pb.move_to(pos, -2000.0);
                    pb.line_to(pos, 2000.0);
                }
            }
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color_rgba8(0, 188, 212, 200);
            let mut stroke = Stroke::default();
            stroke.width = 0.25;
            self.pixmap.stroke_path(&path, &paint, &stroke, ts, None);
        }
    }

    fn resolve_local_path(obj: &VectorObject, fonts: &FontEngine) -> BezPath {
        match &obj.shape {
            ShapeKind::Text(td) => fonts.text_to_local_path(td),
            _ => obj.shape.to_local_path(),
        }
    }

    fn draw_object(
        &mut self,
        obj: &VectorObject,
        ts: Transform,
        fonts: &FontEngine,
        mask: Option<&Mask>,
        wireframe: bool,
    ) {
        if !obj.visible {
            return;
        }
        let obj_ts = ts.pre_concat(affine_to_skia(obj.affine()));

        if let ShapeKind::Group(children) = &obj.shape {
            for child in children {
                self.draw_object(child, obj_ts, fonts, mask, wireframe);
            }
            return;
        }

        if let ShapeKind::Bitmap(ref bd) = obj.shape {
            if wireframe {
                let hw = (bd.width_mm * 0.5) as f32;
                let hh = (bd.height_mm * 0.5) as f32;
                let mut pb = PathBuilder::new();
                pb.move_to(-hw, -hh);
                pb.line_to(hw, -hh);
                pb.line_to(hw, hh);
                pb.line_to(-hw, hh);
                pb.close();
                pb.move_to(-hw, -hh);
                pb.line_to(hw, hh);
                pb.move_to(hw, -hh);
                pb.line_to(-hw, hh);
                if let Some(wp) = pb.finish() {
                    let mut paint = Paint::default();
                    paint.set_color_rgba8(110, 120, 135, 255);
                    let mut st = Stroke::default();
                    st.width = 0.25;
                    self.pixmap.stroke_path(&wp, &paint, &st, obj_ts, mask);
                }
                return;
            }
            let modulated_rgba = obj
                .style
                .transparency
                .as_ref()
                .map(|ft| apply_bitmap_fountain_transparency(bd, ft, 1.0));
            let bytes: &[u8] = modulated_rgba.as_deref().unwrap_or(&bd.rgba);
            if let Some(bmp_ref) = PixmapRef::from_bytes(bytes, bd.width_px, bd.height_px) {
                let sx = bd.width_mm as f32 / bd.width_px.max(1) as f32;
                let sy = bd.height_mm as f32 / bd.height_px.max(1) as f32;
                let bmp_ts = obj_ts
                    .pre_translate(-(bd.width_mm as f32) / 2.0, -(bd.height_mm as f32) / 2.0)
                    .pre_scale(sx, sy);
                let mut pp = PixmapPaint::default();
                pp.opacity = obj.style.opacity.clamp(0.0, 1.0);
                self.pixmap.draw_pixmap(0, 0, bmp_ref, &pp, bmp_ts, mask);
            }
            return;
        }

        // 0a. Live Block Shadow / 3D Extrude (drawn behind everything)
        if let Some(bs_obj) = build_block_shadow_object(obj, fonts) {
            self.draw_object(&bs_obj, ts, fonts, mask, wireframe);
        }

        // 0. Live Outside Contour (drawn behind the object)
        let live_contours = if obj.contour.is_some() {
            build_live_contour_objects(obj, fonts)
        } else {
            Vec::new()
        };
        if let Some(ref ce) = obj.contour {
            if ce.direction == ContourDirection::Outside {
                for c_obj in &live_contours {
                    self.draw_object(c_obj, ts, fonts, mask, wireframe);
                }
            }
        }

        let local_path = Self::resolve_local_path(obj, fonts);
        let Some(skia_path) = bez_to_skia_path(&local_path) else {
            return;
        };

        if wireframe {
            let mut paint = Paint {
                anti_alias: true,
                ..Default::default()
            };
            paint.set_color_rgba8(28, 32, 40, 255);
            let mut stroke = Stroke::default();
            stroke.width = (1.0 / ts.sx.abs().max(0.2)).clamp(0.12, 0.5);
            self.pixmap
                .stroke_path(&skia_path, &paint, &stroke, obj_ts, mask);
            for inner in &obj.powerclip_contents {
                self.draw_object(inner, obj_ts, fonts, mask, true);
            }
            if let Some(ref ce) = obj.contour {
                if ce.direction == ContourDirection::Inside {
                    for c_obj in &live_contours {
                        self.draw_object(c_obj, ts, fonts, mask, true);
                    }
                }
            }
            return;
        }

        // 1. Drop Shadow (if enabled)
        if let Some(ref shadow) = obj.style.shadow {
            self.draw_drop_shadow(&skia_path, obj_ts, shadow, obj.style.opacity, mask);
        }

        let coeffs = obj.affine().as_coeffs();
        let obj_scale = ((coeffs[0].hypot(coeffs[1]) + coeffs[2].hypot(coeffs[3])) * 0.5).max(0.05);

        // 1b. Stroke Behind Fill (if enabled)
        if let Some(ref st) = obj.style.stroke {
            if st.width_mm > 0.0 && st.behind_fill {
                self.draw_stroke_and_arrows(
                    &local_path,
                    &skia_path,
                    st,
                    obj_scale,
                    obj.style.opacity,
                    obj.style.transparency.as_ref(),
                    obj_ts,
                    mask,
                );
            }
        }

        // 2. Fill (Solid or Fountain Gradient, with optional Fountain Transparency)
        if let Some(ref fill) = obj.style.fill {
            let mut paint = Paint {
                anti_alias: true,
                ..Default::default()
            };
            let opacity = obj.style.opacity.clamp(0.0, 1.0);
            let bounds = local_path.bounding_box();
            match fill {
                FillStyle::Solid(c) => {
                    if let Some(ref ft) = obj.style.transparency {
                        let (ep0, ep1) = ft.effective_endpoints(bounds);
                        let stops = vec![
                            GradientStop::new(0.0, to_skia_color_with_opacity(*c, opacity * ft.start_opacity)),
                            GradientStop::new(1.0, to_skia_color_with_opacity(*c, opacity * ft.end_opacity)),
                        ];
                        let shader: Option<Shader> = match ft.kind {
                            FountainKind::Linear => LinearGradient::new(
                                SkiaPoint::from_xy(ep0.x as f32, ep0.y as f32),
                                SkiaPoint::from_xy(ep1.x as f32, ep1.y as f32),
                                stops,
                                SpreadMode::Pad,
                                Transform::identity(),
                            ),
                            FountainKind::Radial => RadialGradient::new(
                                SkiaPoint::from_xy(ep0.x as f32, ep0.y as f32),
                                SkiaPoint::from_xy(ep0.x as f32, ep0.y as f32),
                                (ep0.distance(ep1) as f32).max(1.0),
                                stops,
                                SpreadMode::Pad,
                                Transform::identity(),
                            ),
                        };
                        if let Some(sh) = shader {
                            paint.shader = sh;
                        } else {
                            paint.set_color(to_skia_color_with_opacity(*c, opacity));
                        }
                    } else {
                        paint.set_color(to_skia_color_with_opacity(*c, opacity));
                    }
                }
                FillStyle::Fountain(ff) => {
                    let (ep0, ep1) = ff.effective_endpoints(bounds);
                    let stops: Vec<GradientStop> = ff
                        .effective_stops()
                        .into_iter()
                        .map(|s| {
                            let ft_mult = obj
                                .style
                                .transparency
                                .as_ref()
                                .map(|ft| ft.sample_opacity(ep0.lerp(ep1, s.offset as f64), bounds))
                                .unwrap_or(1.0);
                            GradientStop::new(
                                s.offset.clamp(0.0, 1.0),
                                to_skia_color_with_opacity(s.color, opacity * ft_mult),
                            )
                        })
                        .collect();
                    let shader: Option<Shader> = match ff.kind {
                        FountainKind::Linear => LinearGradient::new(
                            SkiaPoint::from_xy(ep0.x as f32, ep0.y as f32),
                            SkiaPoint::from_xy(ep1.x as f32, ep1.y as f32),
                            stops,
                            SpreadMode::Pad,
                            Transform::identity(),
                        ),
                        FountainKind::Radial => {
                            let radius = (ep0.distance(ep1) as f32).max(1.0);
                            RadialGradient::new(
                                SkiaPoint::from_xy(ep0.x as f32, ep0.y as f32),
                                SkiaPoint::from_xy(ep0.x as f32, ep0.y as f32),
                                radius,
                                stops,
                                SpreadMode::Pad,
                                Transform::identity(),
                            )
                        }
                    };
                    if let Some(sh) = shader {
                        paint.shader = sh;
                    } else {
                        paint.set_color(to_skia_color_with_opacity(ff.start_color, opacity));
                    }
                }
                FillStyle::Pattern(pat) => {
                    let tile_px: u32 = 64;
                    if let Some(tile) = render_pattern_tile_pixmap(pat, tile_px) {
                        let scale = (pat.scale_mm.max(0.5) as f32) / (tile_px as f32);
                        let pat_ts = Transform::from_scale(scale, scale)
                            .post_rotate(pat.angle_deg as f32);
                        let eff_op = opacity
                            * obj
                                .style
                                .transparency
                                .as_ref()
                                .map(|ft| (ft.start_opacity + ft.end_opacity) * 0.5)
                                .unwrap_or(1.0);
                        let mut pat_paint = Paint {
                            anti_alias: true,
                            ..Default::default()
                        };
                        pat_paint.shader = SkiaPattern::new(
                            tile.as_ref(),
                            SpreadMode::Repeat,
                            FilterQuality::Bilinear,
                            eff_op.clamp(0.0, 1.0),
                            pat_ts,
                        );
                        self.pixmap
                            .fill_path(&skia_path, &pat_paint, FillRule::EvenOdd, obj_ts, mask);
                    } else {
                        paint.set_color(to_skia_color_with_opacity(pat.background, opacity));
                        self.pixmap
                            .fill_path(&skia_path, &paint, FillRule::EvenOdd, obj_ts, mask);
                    }
                }
                FillStyle::Mesh(mesh) => {
                    let grid_px: u32 = 48;
                    let eff_op = opacity
                        * obj
                            .style
                            .transparency
                            .as_ref()
                            .map(|ft| (ft.start_opacity + ft.end_opacity) * 0.5)
                            .unwrap_or(1.0);
                    if let Some(tile) = render_mesh_pixmap(mesh, grid_px, eff_op) {
                        let bw = bounds.width().max(1.0) as f32;
                        let bh = bounds.height().max(1.0) as f32;
                        let mesh_ts = Transform::from_scale(bw / grid_px as f32, bh / grid_px as f32)
                            .post_translate(bounds.x0 as f32, bounds.y0 as f32);
                        let mut mesh_paint = Paint {
                            anti_alias: true,
                            ..Default::default()
                        };
                        mesh_paint.shader = SkiaPattern::new(
                            tile.as_ref(),
                            SpreadMode::Pad,
                            FilterQuality::Bilinear,
                            1.0,
                            mesh_ts,
                        );
                        self.pixmap
                            .fill_path(&skia_path, &mesh_paint, FillRule::EvenOdd, obj_ts, mask);
                    }
                }
            }
            if !matches!(fill, FillStyle::Pattern(_) | FillStyle::Mesh(_)) {
                self.pixmap
                    .fill_path(&skia_path, &paint, FillRule::EvenOdd, obj_ts, mask);
            }
        }

        // 3. PowerClip Contents (clipped inside container's path)
        if !obj.powerclip_contents.is_empty() {
            if let Some(mut clip_mask) = Mask::new(self.pixmap.width(), self.pixmap.height()) {
                clip_mask.fill_path(&skia_path, FillRule::EvenOdd, true, obj_ts);
                for inner in &obj.powerclip_contents {
                    self.draw_object(inner, obj_ts, fonts, Some(&clip_mask), wireframe);
                }
            }
        }

        // 4. Stroke / Outline (on top of fill when behind_fill is false)
        if let Some(ref st) = obj.style.stroke {
            if st.width_mm > 0.0 && !st.behind_fill {
                self.draw_stroke_and_arrows(
                    &local_path,
                    &skia_path,
                    st,
                    obj_scale,
                    obj.style.opacity,
                    obj.style.transparency.as_ref(),
                    obj_ts,
                    mask,
                );
            }
        }

        // 5. Live Inside Contour (drawn on top of the object)
        if let Some(ref ce) = obj.contour {
            if ce.direction == ContourDirection::Inside {
                for c_obj in &live_contours {
                    self.draw_object(c_obj, ts, fonts, mask, wireframe);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_stroke_and_arrows(
        &mut self,
        local_path: &BezPath,
        skia_path: &tiny_skia::Path,
        st: &StrokeStyle,
        obj_scale: f64,
        opacity: f32,
        transparency: Option<&FountainTransparency>,
        obj_ts: Transform,
        mask: Option<&Mask>,
    ) {
        let effective_w = if st.scale_with_object {
            st.width_mm
        } else {
            st.width_mm / obj_scale
        };
        let mut paint = Paint {
            anti_alias: true,
            ..Default::default()
        };
        if let Some(ft) = transparency {
            let bounds = local_path.bounding_box();
            let (ep0, ep1) = ft.effective_endpoints(bounds);
            let stops = vec![
                GradientStop::new(0.0, to_skia_color_with_opacity(st.color, opacity * ft.start_opacity)),
                GradientStop::new(1.0, to_skia_color_with_opacity(st.color, opacity * ft.end_opacity)),
            ];
            let shader: Option<Shader> = match ft.kind {
                FountainKind::Linear => LinearGradient::new(
                    SkiaPoint::from_xy(ep0.x as f32, ep0.y as f32),
                    SkiaPoint::from_xy(ep1.x as f32, ep1.y as f32),
                    stops,
                    SpreadMode::Pad,
                    Transform::identity(),
                ),
                FountainKind::Radial => RadialGradient::new(
                    SkiaPoint::from_xy(ep0.x as f32, ep0.y as f32),
                    SkiaPoint::from_xy(ep0.x as f32, ep0.y as f32),
                    (ep0.distance(ep1) as f32).max(1.0),
                    stops,
                    SpreadMode::Pad,
                    Transform::identity(),
                ),
            };
            if let Some(sh) = shader {
                paint.shader = sh;
            } else {
                paint.set_color(to_skia_color_with_opacity(st.color, opacity));
            }
        } else {
            paint.set_color(to_skia_color_with_opacity(st.color, opacity));
        }
        let line_cap = match st.cap {
            vector_core::LineCap::Butt => tiny_skia::LineCap::Butt,
            vector_core::LineCap::Round => tiny_skia::LineCap::Round,
            vector_core::LineCap::Square => tiny_skia::LineCap::Square,
        };
        let line_join = match st.join {
            LineJoin::Miter => tiny_skia::LineJoin::Miter,
            LineJoin::Round => tiny_skia::LineJoin::Round,
            LineJoin::Bevel => tiny_skia::LineJoin::Bevel,
        };
        let dash = if !st.dash_pattern.is_empty() {
            let scale_dash = if st.scale_with_object { 1.0 } else { 1.0 / obj_scale };
            let arr: Vec<f32> = st
                .dash_pattern
                .iter()
                .map(|&v| (v * scale_dash).max(0.05) as f32)
                .collect();
            tiny_skia::StrokeDash::new(arr, 0.0)
        } else {
            None
        };
        let stroke = Stroke {
            width: effective_w as f32,
            line_cap,
            line_join,
            dash,
            ..Default::default()
        };
        self.pixmap
            .stroke_path(skia_path, &paint, &stroke, obj_ts, mask);

        if let Some(ah_bez) = build_stroke_arrowheads(local_path, st, effective_w) {
            if let Some(ah_skia) = bez_to_skia_path(&ah_bez) {
                self.pixmap
                    .fill_path(&ah_skia, &paint, FillRule::Winding, obj_ts, mask);
            }
        }
    }

    fn draw_drop_shadow(
        &mut self,
        skia_path: &tiny_skia::Path,
        obj_ts: Transform,
        shadow: &vector_core::DropShadow,
        obj_opacity: f32,
        mask: Option<&Mask>,
    ) {
        let shadow_ts = obj_ts.post_translate(
            shadow.offset_x_mm as f32 * obj_ts.sx,
            shadow.offset_y_mm as f32 * obj_ts.sy,
        );
        let radius_px = ((shadow.blur_mm as f32) * obj_ts.sx.abs()).round() as usize;

        if radius_px <= 1 {
            let mut paint = Paint {
                anti_alias: true,
                ..Default::default()
            };
            paint.set_color(to_skia_color_with_opacity(shadow.color, obj_opacity));
            self.pixmap
                .fill_path(skia_path, &paint, FillRule::EvenOdd, shadow_ts, mask);
            return;
        }

        let w = self.pixmap.width();
        let h = self.pixmap.height();
        let Some(mut tmp) = Pixmap::new(w, h) else {
            return;
        };
        let mut paint = Paint {
            anti_alias: true,
            ..Default::default()
        };
        paint.set_color(to_skia_color_with_opacity(shadow.color, obj_opacity));
        tmp.fill_path(skia_path, &paint, FillRule::EvenOdd, shadow_ts, None);

        box_blur_rgba(tmp.data_mut(), w as usize, h as usize, radius_px.min(20));

        let mut pp = PixmapPaint::default();
        pp.opacity = 1.0;
        self.pixmap
            .draw_pixmap(0, 0, tmp.as_ref(), &pp, Transform::identity(), mask);
    }
}

impl VectorRenderer for TinySkiaRenderer {
    fn render_document(
        &mut self,
        doc: &Document,
        viewport: &ViewportTransform,
        fonts: &FontEngine,
    ) -> &[u8] {
        self.ensure_size(viewport.width_px, viewport.height_px);
        self.pixmap.fill(SkiaColor::from_rgba8(34, 35, 40, 255));

        let ts = viewport.to_skia_transform();
        self.draw_page(doc, ts);

        for obj in doc.all_objects_iter() {
            self.draw_object(obj, ts, fonts, None, viewport.wireframe);
        }

        self.draw_guidelines(doc, ts);
        self.pixmap.data()
    }
}

/// Renders the active page at the requested DPI into RGBA8 bytes.
pub fn render_page_rgba(
    doc: &Document,
    fonts: &FontEngine,
    dpi: f32,
    transparent: bool,
) -> (u32, u32, Vec<u8>) {
    let page = doc.active_page();
    let px_per_mm = dpi.max(36.0) / 25.4;
    let w_px = (page.width_mm as f32 * px_per_mm).round().max(1.0) as u32;
    let h_px = (page.height_mm as f32 * px_per_mm).round().max(1.0) as u32;

    let mut renderer = TinySkiaRenderer::default();
    renderer.ensure_size(w_px, h_px);
    if transparent {
        renderer.pixmap.fill(SkiaColor::from_rgba8(0, 0, 0, 0));
    } else {
        let bg = page.background.unwrap_or(Color::WHITE);
        renderer.pixmap.fill(SkiaColor::from_rgba8(bg.r, bg.g, bg.b, bg.a));
    }

    let ts = Transform::from_scale(px_per_mm, px_per_mm);
    for obj in doc.all_objects_iter() {
        renderer.draw_object(obj, ts, fonts, None, false);
    }

    (w_px, h_px, renderer.pixmap.data().to_vec())
}

pub(crate) fn apply_bitmap_fountain_transparency(
    bd: &BitmapData,
    ft: &FountainTransparency,
    base_opacity: f32,
) -> Vec<u8> {
    let mut out = bd.rgba.clone();
    let w = bd.width_px.max(1) as usize;
    let h = bd.height_px.max(1) as usize;
    let hw = bd.width_mm * 0.5;
    let hh = bd.height_mm * 0.5;
    let bounds = kurbo::Rect::new(-hw, -hh, hw, hh);
    for y in 0..h {
        let ly = -hh + ((y as f64 + 0.5) / h as f64) * bd.height_mm;
        for x in 0..w {
            let lx = -hw + ((x as f64 + 0.5) / w as f64) * bd.width_mm;
            let mult = ft.sample_opacity(Point::new(lx, ly), bounds) * base_opacity;
            let idx = (y * w + x) * 4 + 3;
            if idx < out.len() {
                out[idx] = (out[idx] as f32 * mult).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Renders an arbitrary world-space rectangle `bounds_mm` into RGBA8 bytes (for Print Preview).
pub fn render_bounds_rgba(
    doc: &Document,
    fonts: &FontEngine,
    bounds_mm: kurbo::Rect,
    max_px: u32,
) -> (u32, u32, Vec<u8>) {
    let bw = bounds_mm.width().max(1.0) as f32;
    let bh = bounds_mm.height().max(1.0) as f32;
    let px_per_mm = (max_px.max(64) as f32) / bw.max(bh);
    let w_px = (bw * px_per_mm).round().max(1.0) as u32;
    let h_px = (bh * px_per_mm).round().max(1.0) as u32;

    let mut renderer = TinySkiaRenderer::default();
    renderer.ensure_size(w_px, h_px);
    renderer
        .pixmap
        .fill(SkiaColor::from_rgba8(255, 255, 255, 255));

    let ts = Transform::from_row(
        px_per_mm,
        0.0,
        0.0,
        px_per_mm,
        -(bounds_mm.x0 as f32) * px_per_mm,
        -(bounds_mm.y0 as f32) * px_per_mm,
    );
    for obj in doc.all_objects_iter() {
        renderer.draw_object(obj, ts, fonts, None, false);
    }

    (w_px, h_px, renderer.pixmap.data().to_vec())
}

pub fn export_png_bytes(
    doc: &Document,
    fonts: &FontEngine,
    dpi: f32,
    transparent: bool,
) -> Result<Vec<u8>, String> {
    let (w, h, rgba) = render_page_rgba(doc, fonts, dpi, transparent);
    let img = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| "Failed to build RGBA image".to_string())?;
    let mut buf = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| format!("PNG encode error: {}", e))?;
    Ok(buf.into_inner())
}

pub fn export_jpg_bytes(doc: &Document, fonts: &FontEngine, dpi: f32) -> Result<Vec<u8>, String> {
    let (w, h, rgba) = render_page_rgba(doc, fonts, dpi, false);
    let img = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| "Failed to build RGBA image".to_string())?;
    let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
    let mut buf = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(rgb)
        .write_to(&mut buf, image::ImageFormat::Jpeg)
        .map_err(|e| format!("JPG encode error: {}", e))?;
    Ok(buf.into_inner())
}

fn affine_to_skia(a: Affine) -> Transform {
    let c = a.as_coeffs();
    Transform::from_row(
        c[0] as f32,
        c[1] as f32,
        c[2] as f32,
        c[3] as f32,
        c[4] as f32,
        c[5] as f32,
    )
}

fn to_skia_color_with_opacity(c: Color, opacity: f32) -> SkiaColor {
    let a = ((c.a as f32) * opacity.clamp(0.0, 1.0)).round() as u8;
    SkiaColor::from_rgba8(c.r, c.g, c.b, a)
}

fn box_blur_rgba(data: &mut [u8], w: usize, h: usize, radius: usize) {
    if radius == 0 || w == 0 || h == 0 {
        return;
    }
    let mut temp = vec![0u8; data.len()];
    let div = (radius * 2 + 1) as u32;

    // Horizontal pass
    for y in 0..h {
        let row = y * w * 4;
        for x in 0..w {
            let mut sums = [0u32; 4];
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let count = (x1 - x0 + 1) as u32;
            for sx in x0..=x1 {
                let idx = row + sx * 4;
                sums[0] += data[idx] as u32;
                sums[1] += data[idx + 1] as u32;
                sums[2] += data[idx + 2] as u32;
                sums[3] += data[idx + 3] as u32;
            }
            let out = row + x * 4;
            let d = count.max(1).min(div);
            temp[out] = (sums[0] / d) as u8;
            temp[out + 1] = (sums[1] / d) as u8;
            temp[out + 2] = (sums[2] / d) as u8;
            temp[out + 3] = (sums[3] / d) as u8;
        }
    }

    // Vertical pass
    for x in 0..w {
        for y in 0..h {
            let mut sums = [0u32; 4];
            let y0 = y.saturating_sub(radius);
            let y1 = (y + radius).min(h - 1);
            let count = (y1 - y0 + 1) as u32;
            for sy in y0..=y1 {
                let idx = (sy * w + x) * 4;
                sums[0] += temp[idx] as u32;
                sums[1] += temp[idx + 1] as u32;
                sums[2] += temp[idx + 2] as u32;
                sums[3] += temp[idx + 3] as u32;
            }
            let out = (y * w + x) * 4;
            let d = count.max(1).min(div);
            data[out] = (sums[0] / d) as u8;
            data[out + 1] = (sums[1] / d) as u8;
            data[out + 2] = (sums[2] / d) as u8;
            data[out + 3] = (sums[3] / d) as u8;
        }
    }
}

fn render_mesh_pixmap(mesh: &MeshFill, size_px: u32, opacity: f32) -> Option<Pixmap> {
    let n = size_px.max(4);
    let mut pm = Pixmap::new(n, n)?;
    let data = pm.data_mut();
    let op = opacity.clamp(0.0, 1.0);
    let denom = (n - 1).max(1) as f32;
    for y in 0..n {
        let v = y as f32 / denom;
        for x in 0..n {
            let u = x as f32 / denom;
            let c = mesh.sample(u, v);
            let a = ((c.a as f32 / 255.0) * op).clamp(0.0, 1.0);
            let idx = ((y * n + x) * 4) as usize;
            // tiny-skia Pixmap uses premultiplied RGBA8
            data[idx] = (c.r as f32 * a).round() as u8;
            data[idx + 1] = (c.g as f32 * a).round() as u8;
            data[idx + 2] = (c.b as f32 * a).round() as u8;
            data[idx + 3] = (a * 255.0).round() as u8;
        }
    }
    Some(pm)
}

fn render_pattern_tile_pixmap(pat: &PatternFill, tile_px: u32) -> Option<Pixmap> {
    let s = tile_px.max(8) as f32;
    let mut pm = Pixmap::new(tile_px.max(8), tile_px.max(8))?;
    pm.fill(to_skia_color_with_opacity(pat.background, 1.0));

    let mut fg_paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    fg_paint.set_color(to_skia_color_with_opacity(pat.foreground, 1.0));

    let w = (s * pat.line_weight.clamp(0.05, 0.5) as f32).max(1.2);
    let mut stroke = Stroke::default();
    stroke.width = w;

    match pat.kind {
        PatternKind::DiagonalHatch => {
            let mut pb = PathBuilder::new();
            let h = s * 0.5;
            pb.move_to(0.0, s);
            pb.line_to(s, 0.0);
            pb.move_to(-h, h);
            pb.line_to(h, -h);
            pb.move_to(h, s + h);
            pb.line_to(s + h, h);
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &fg_paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::CrossHatch => {
            let mut pb = PathBuilder::new();
            let h = s * 0.5;
            pb.move_to(0.0, s);
            pb.line_to(s, 0.0);
            pb.move_to(-h, h);
            pb.line_to(h, -h);
            pb.move_to(h, s + h);
            pb.line_to(s + h, h);
            pb.move_to(0.0, 0.0);
            pb.line_to(s, s);
            pb.move_to(-h, h);
            pb.line_to(h, s + h);
            pb.move_to(h, -h);
            pb.line_to(s + h, h);
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &fg_paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::PolkaDots => {
            let r = (s * pat.line_weight.clamp(0.08, 0.45) as f32).max(1.5);
            if let Some(p) = PathBuilder::from_circle(s * 0.5, s * 0.5, r) {
                pm.fill_path(&p, &fg_paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        PatternKind::Checkerboard => {
            let h = s * 0.5;
            if let Some(r1) = tiny_skia::Rect::from_xywh(0.0, 0.0, h, h) {
                let p = PathBuilder::from_rect(r1);
                pm.fill_path(&p, &fg_paint, FillRule::Winding, Transform::identity(), None);
            }
            if let Some(r2) = tiny_skia::Rect::from_xywh(h, h, h, h) {
                let p = PathBuilder::from_rect(r2);
                pm.fill_path(&p, &fg_paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        PatternKind::Grid => {
            let mut pb = PathBuilder::new();
            pb.move_to(0.0, w * 0.5);
            pb.line_to(s, w * 0.5);
            pb.move_to(w * 0.5, 0.0);
            pb.line_to(w * 0.5, s);
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &fg_paint, &stroke, Transform::identity(), None);
            }
        }
        PatternKind::HorizontalStripes => {
            let h = (s * pat.line_weight.clamp(0.08, 0.48) as f32 * 2.0).min(s);
            if let Some(r) = tiny_skia::Rect::from_xywh(0.0, 0.0, s, h) {
                let p = PathBuilder::from_rect(r);
                pm.fill_path(&p, &fg_paint, FillRule::Winding, Transform::identity(), None);
            }
        }
    }
    Some(pm)
}

fn bez_to_skia_path(bez: &BezPath) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for el in bez.elements() {
        match *el {
            PathEl::MoveTo(p) => pb.move_to(p.x as f32, p.y as f32),
            PathEl::LineTo(p) => pb.line_to(p.x as f32, p.y as f32),
            PathEl::QuadTo(p1, p2) => {
                pb.quad_to(p1.x as f32, p1.y as f32, p2.x as f32, p2.y as f32)
            }
            PathEl::CurveTo(p1, p2, p3) => pb.cubic_to(
                p1.x as f32,
                p1.y as f32,
                p2.x as f32,
                p2.y as f32,
                p3.x as f32,
                p3.y as f32,
            ),
            PathEl::ClosePath => pb.close(),
        }
    }
    pb.finish()
}
