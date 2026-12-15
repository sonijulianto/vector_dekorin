use std::sync::Arc;

use kurbo::{BezPath, PathEl, Shape};
use vello::peniko::{
    Blob, Color as VelloColor, ColorStop as VelloColorStop, Fill, Gradient, ImageAlphaType,
    ImageData, ImageFormat,
};
use vello::{wgpu, AaConfig, RenderParams, Renderer, RendererOptions, Scene};
use vector_core::{
    build_block_shadow_object, build_live_contour_objects, build_stroke_arrowheads, Color,
    ContourDirection, Document, FillStyle, FontEngine, FountainKind, GuidelineOrientation,
    LineJoin, PatternKind, ShapeKind, StrokeStyle, VectorObject,
};

use crate::{VectorRenderer, ViewportTransform};

pub struct VelloGpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    scene: Scene,
    texture: Option<wgpu::Texture>,
    staging: Option<wgpu::Buffer>,
    tex_size: (u32, u32),
    rgba_out: Vec<u8>,
}

impl VelloGpuRenderer {
    pub fn try_new() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .map_err(|e| format!("No GPU adapter: {}", e))?;

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Vector Dekorin Vello GPU"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            ..Default::default()
        }))
        .map_err(|e| format!("Failed to create GPU device: {}", e))?;

        let renderer = Renderer::new(&device, RendererOptions::default())
            .map_err(|e| format!("Vello renderer init failed: {}", e))?;

        Ok(Self {
            device,
            queue,
            renderer,
            scene: Scene::new(),
            texture: None,
            staging: None,
            tex_size: (0, 0),
            rgba_out: Vec::new(),
        })
    }

    fn ensure_targets(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.tex_size == (w, h) && self.texture.is_some() {
            return;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vello_canvas_target"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        let padded_bytes_per_row = align_to_256(w * 4);
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vello_canvas_staging"),
            size: (padded_bytes_per_row as u64) * (h as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        self.texture = Some(texture);
        self.staging = Some(staging);
        self.tex_size = (w, h);
        self.rgba_out.resize((w * h * 4) as usize, 0);
    }

    fn encode_object(
        scene: &mut Scene,
        obj: &VectorObject,
        vp_aff: vello::kurbo::Affine,
        fonts: &FontEngine,
        wireframe: bool,
        wire_width_mm: f64,
    ) {
        if !obj.visible {
            return;
        }
        let obj_aff = vp_aff * to_vello_affine(obj.affine());

        if let ShapeKind::Group(children) = &obj.shape {
            for child in children {
                Self::encode_object(scene, child, obj_aff, fonts, wireframe, wire_width_mm);
            }
            return;
        }

        if let ShapeKind::Bitmap(ref bd) = obj.shape {
            if wireframe {
                let hw = bd.width_mm * 0.5;
                let hh = bd.height_mm * 0.5;
                let mut bp = vello::kurbo::BezPath::new();
                bp.move_to((-hw, -hh));
                bp.line_to((hw, -hh));
                bp.line_to((hw, hh));
                bp.line_to((-hw, hh));
                bp.close_path();
                bp.move_to((-hw, -hh));
                bp.line_to((hw, hh));
                bp.move_to((hw, -hh));
                bp.line_to((-hw, hh));
                scene.stroke(
                    &vello::kurbo::Stroke::new(wire_width_mm),
                    obj_aff,
                    VelloColor::from_rgba8(110, 120, 135, 255),
                    None,
                    &bp,
                );
                return;
            }
            let rgba_data = if let Some(ref ft) = obj.style.transparency {
                crate::apply_bitmap_fountain_transparency(bd, ft, obj.style.opacity.clamp(0.0, 1.0))
            } else if obj.style.opacity < 0.999 {
                let op = obj.style.opacity.clamp(0.0, 1.0);
                let mut v = bd.rgba.clone();
                for px in v.chunks_exact_mut(4) {
                    px[3] = (px[3] as f32 * op).round().clamp(0.0, 255.0) as u8;
                }
                v
            } else {
                bd.rgba.clone()
            };
            let img = ImageData {
                data: Blob::new(Arc::new(rgba_data)),
                format: ImageFormat::Rgba8,
                alpha_type: ImageAlphaType::Alpha,
                width: bd.width_px,
                height: bd.height_px,
            };
            let sx = bd.width_mm / bd.width_px.max(1) as f64;
            let sy = bd.height_mm / bd.height_px.max(1) as f64;
            let bmp_aff = obj_aff
                * vello::kurbo::Affine::translate((-bd.width_mm / 2.0, -bd.height_mm / 2.0))
                * vello::kurbo::Affine::scale_non_uniform(sx, sy);
            scene.draw_image(&img, bmp_aff);
            return;
        }

        // 0a. Live Block Shadow / 3D Extrude
        if let Some(bs_obj) = build_block_shadow_object(obj, fonts) {
            Self::encode_object(scene, &bs_obj, vp_aff, fonts, wireframe, wire_width_mm);
        }

        // 0. Live Outside Contour
        let live_contours = if obj.contour.is_some() {
            build_live_contour_objects(obj, fonts)
        } else {
            Vec::new()
        };
        if let Some(ref ce) = obj.contour {
            if ce.direction == ContourDirection::Outside {
                for c_obj in &live_contours {
                    Self::encode_object(scene, c_obj, vp_aff, fonts, wireframe, wire_width_mm);
                }
            }
        }

        let local_path = match &obj.shape {
            ShapeKind::Text(td) => fonts.text_to_local_path(td),
            _ => obj.shape.to_local_path(),
        };
        let vpath = to_vello_path(&local_path);
        let opacity = obj.style.opacity.clamp(0.0, 1.0);

        if wireframe {
            scene.stroke(
                &vello::kurbo::Stroke::new(wire_width_mm),
                obj_aff,
                VelloColor::from_rgba8(28, 32, 40, 255),
                None,
                &vpath,
            );
            for inner in &obj.powerclip_contents {
                Self::encode_object(scene, inner, obj_aff, fonts, true, wire_width_mm);
            }
            if let Some(ref ce) = obj.contour {
                if ce.direction == ContourDirection::Inside {
                    for c_obj in &live_contours {
                        Self::encode_object(scene, c_obj, vp_aff, fonts, true, wire_width_mm);
                    }
                }
            }
            return;
        }

        // 1. Drop Shadow
        if let Some(ref sh) = obj.style.shadow {
            let sh_aff = obj_aff * vello::kurbo::Affine::translate((sh.offset_x_mm, sh.offset_y_mm));
            scene.fill(
                Fill::EvenOdd,
                sh_aff,
                to_vello_color(sh.color, opacity),
                None,
                &vpath,
            );
        }

        let coeffs = obj.affine().as_coeffs();
        let obj_scale = ((coeffs[0].hypot(coeffs[1]) + coeffs[2].hypot(coeffs[3])) * 0.5).max(0.05);

        let encode_stroke = |scene: &mut Scene, st: &StrokeStyle| {
            let effective_w = if st.scale_with_object {
                st.width_mm
            } else {
                st.width_mm / obj_scale
            };
            let cap = match st.cap {
                vector_core::LineCap::Butt => vello::kurbo::Cap::Butt,
                vector_core::LineCap::Round => vello::kurbo::Cap::Round,
                vector_core::LineCap::Square => vello::kurbo::Cap::Square,
            };
            let join = match st.join {
                LineJoin::Miter => vello::kurbo::Join::Miter,
                LineJoin::Round => vello::kurbo::Join::Round,
                LineJoin::Bevel => vello::kurbo::Join::Bevel,
            };
            let mut vstroke = vello::kurbo::Stroke::new(effective_w)
                .with_caps(cap)
                .with_join(join);
            if !st.dash_pattern.is_empty() {
                let scale_dash = if st.scale_with_object { 1.0 } else { 1.0 / obj_scale };
                let scaled: Vec<f64> = st
                    .dash_pattern
                    .iter()
                    .map(|&v| (v * scale_dash).max(0.05))
                    .collect();
                vstroke = vstroke.with_dashes(0.0, scaled.as_slice());
            }
            let scol = to_vello_color(st.color, opacity);
            if let Some(ref ft) = obj.style.transparency {
                let bounds = local_path.bounding_box();
                let (ep0, ep1) = ft.effective_endpoints(bounds);
                let stops = [
                    VelloColorStop {
                        offset: 0.0,
                        color: to_vello_color(st.color, opacity * ft.start_opacity).into(),
                    },
                    VelloColorStop {
                        offset: 1.0,
                        color: to_vello_color(st.color, opacity * ft.end_opacity).into(),
                    },
                ];
                let grad = match ft.kind {
                    FountainKind::Linear => Gradient::new_linear(
                        vello::kurbo::Point::new(ep0.x, ep0.y),
                        vello::kurbo::Point::new(ep1.x, ep1.y),
                    )
                    .with_stops(stops.as_slice()),
                    FountainKind::Radial => {
                        let r = ep0.distance(ep1).max(1.0) as f32;
                        Gradient::new_radial(vello::kurbo::Point::new(ep0.x, ep0.y), r)
                            .with_stops(stops.as_slice())
                    }
                };
                scene.stroke(&vstroke, obj_aff, &grad, None, &vpath);
            } else {
                scene.stroke(&vstroke, obj_aff, scol, None, &vpath);
            }
            if let Some(ah_bez) = build_stroke_arrowheads(&local_path, st, effective_w) {
                let ah_vpath = to_vello_path(&ah_bez);
                scene.fill(Fill::NonZero, obj_aff, scol, None, &ah_vpath);
            }
        };

        // 1b. Stroke Behind Fill (if enabled)
        if let Some(ref st) = obj.style.stroke {
            if st.width_mm > 0.0 && st.behind_fill {
                encode_stroke(scene, st);
            }
        }

        // 2. Fill (Solid or Multi-Stop Fountain, with optional Fountain Transparency)
        if let Some(ref fill) = obj.style.fill {
            let bounds = local_path.bounding_box();
            match fill {
                FillStyle::Solid(c) => {
                    if let Some(ref ft) = obj.style.transparency {
                        let (ep0, ep1) = ft.effective_endpoints(bounds);
                        let stops = [
                            VelloColorStop {
                                offset: 0.0,
                                color: to_vello_color(*c, opacity * ft.start_opacity).into(),
                            },
                            VelloColorStop {
                                offset: 1.0,
                                color: to_vello_color(*c, opacity * ft.end_opacity).into(),
                            },
                        ];
                        let grad = match ft.kind {
                            FountainKind::Linear => Gradient::new_linear(
                                vello::kurbo::Point::new(ep0.x, ep0.y),
                                vello::kurbo::Point::new(ep1.x, ep1.y),
                            )
                            .with_stops(stops.as_slice()),
                            FountainKind::Radial => {
                                let r = ep0.distance(ep1).max(1.0) as f32;
                                Gradient::new_radial(vello::kurbo::Point::new(ep0.x, ep0.y), r)
                                    .with_stops(stops.as_slice())
                            }
                        };
                        scene.fill(Fill::EvenOdd, obj_aff, &grad, None, &vpath);
                    } else {
                        scene.fill(Fill::EvenOdd, obj_aff, to_vello_color(*c, opacity), None, &vpath);
                    }
                }
                FillStyle::Fountain(ff) => {
                    let (ep0, ep1) = ff.effective_endpoints(bounds);
                    let stops: Vec<VelloColorStop> = ff
                        .effective_stops()
                        .into_iter()
                        .map(|s| {
                            let ft_mult = obj
                                .style
                                .transparency
                                .as_ref()
                                .map(|ft| ft.sample_opacity(ep0.lerp(ep1, s.offset as f64), bounds))
                                .unwrap_or(1.0);
                            VelloColorStop {
                                offset: s.offset.clamp(0.0, 1.0),
                                color: to_vello_color(s.color, opacity * ft_mult).into(),
                            }
                        })
                        .collect();
                    let grad = match ff.kind {
                        FountainKind::Linear => Gradient::new_linear(
                            vello::kurbo::Point::new(ep0.x, ep0.y),
                            vello::kurbo::Point::new(ep1.x, ep1.y),
                        )
                        .with_stops(stops.as_slice()),
                        FountainKind::Radial => {
                            let r = ep0.distance(ep1).max(1.0) as f32;
                            Gradient::new_radial(vello::kurbo::Point::new(ep0.x, ep0.y), r)
                                .with_stops(stops.as_slice())
                        }
                    };
                    scene.fill(Fill::EvenOdd, obj_aff, &grad, None, &vpath);
                }
                FillStyle::Pattern(pat) => {
                    let eff_op = opacity
                        * obj
                            .style
                            .transparency
                            .as_ref()
                            .map(|ft| (ft.start_opacity + ft.end_opacity) * 0.5)
                            .unwrap_or(1.0);
                    let bg_col = to_vello_color(pat.background, eff_op);
                    let fg_col = to_vello_color(pat.foreground, eff_op);
                    scene.fill(Fill::EvenOdd, obj_aff, bg_col, None, &vpath);

                    let s = pat.scale_mm.max(0.5);
                    let w = (s * pat.line_weight.clamp(0.05, 0.5)).max(0.15);
                    let cx = (bounds.x0 + bounds.x1) * 0.5;
                    let cy = (bounds.y0 + bounds.y1) * 0.5;
                    let diag = bounds.width().hypot(bounds.height()) * 0.6 + s * 2.0;
                    let steps = ((diag / s).ceil() as i32).clamp(1, 80);
                    let pat_aff = obj_aff
                        * vello::kurbo::Affine::translate((cx, cy))
                        * vello::kurbo::Affine::rotate(pat.angle_deg.to_radians());

                    scene.push_clip_layer(Fill::EvenOdd, obj_aff, &vpath);
                    let mut p = vello::kurbo::BezPath::new();
                    let stroke = vello::kurbo::Stroke::new(w);
                    match pat.kind {
                        PatternKind::DiagonalHatch => {
                            let span = steps as f64 * s;
                            for k in -steps * 2..=steps * 2 {
                                let off = k as f64 * s;
                                p.move_to((-span, off - span));
                                p.line_to((span, off + span));
                            }
                            scene.stroke(&stroke, pat_aff, fg_col, None, &p);
                        }
                        PatternKind::CrossHatch => {
                            let span = steps as f64 * s;
                            for k in -steps * 2..=steps * 2 {
                                let off = k as f64 * s;
                                p.move_to((-span, off - span));
                                p.line_to((span, off + span));
                                p.move_to((-span, off + span));
                                p.line_to((span, off - span));
                            }
                            scene.stroke(&stroke, pat_aff, fg_col, None, &p);
                        }
                        PatternKind::PolkaDots => {
                            let r = (s * pat.line_weight.clamp(0.08, 0.45)).max(0.2);
                            for iy in -steps..=steps {
                                for ix in -steps..=steps {
                                    let circ = vello::kurbo::Circle::new(
                                        (ix as f64 * s, iy as f64 * s),
                                        r,
                                    );
                                    scene.fill(Fill::NonZero, pat_aff, fg_col, None, &circ);
                                }
                            }
                        }
                        PatternKind::Checkerboard => {
                            let h = s * 0.5;
                            for iy in -steps * 2..=steps * 2 {
                                for ix in -steps * 2..=steps * 2 {
                                    if (ix + iy).rem_euclid(2) == 0 {
                                        let r = vello::kurbo::Rect::new(
                                            ix as f64 * h,
                                            iy as f64 * h,
                                            (ix + 1) as f64 * h,
                                            (iy + 1) as f64 * h,
                                        );
                                        scene.fill(Fill::NonZero, pat_aff, fg_col, None, &r);
                                    }
                                }
                            }
                        }
                        PatternKind::Grid => {
                            let span = steps as f64 * s;
                            for k in -steps..=steps {
                                let c = k as f64 * s;
                                p.move_to((-span, c));
                                p.line_to((span, c));
                                p.move_to((c, -span));
                                p.line_to((c, span));
                            }
                            scene.stroke(&stroke, pat_aff, fg_col, None, &p);
                        }
                        PatternKind::HorizontalStripes => {
                            let span = steps as f64 * s;
                            let h = (s * pat.line_weight.clamp(0.08, 0.48) * 2.0).min(s);
                            for iy in -steps..=steps {
                                let y = iy as f64 * s;
                                let r = vello::kurbo::Rect::new(-span, y, span, y + h);
                                scene.fill(Fill::NonZero, pat_aff, fg_col, None, &r);
                            }
                        }
                    }
                    scene.pop_layer();
                }
                FillStyle::Mesh(mesh) => {
                    let eff_op = opacity
                        * obj
                            .style
                            .transparency
                            .as_ref()
                            .map(|ft| (ft.start_opacity + ft.end_opacity) * 0.5)
                            .unwrap_or(1.0);
                    let cols = 12usize;
                    let rows = 12usize;
                    let bw = bounds.width().max(1.0);
                    let bh = bounds.height().max(1.0);
                    let cw = bw / cols as f64;
                    let ch = bh / rows as f64;
                    scene.push_clip_layer(Fill::EvenOdd, obj_aff, &vpath);
                    for r in 0..rows {
                        let v = (r as f32 + 0.5) / rows as f32;
                        let y0 = bounds.y0 + r as f64 * ch;
                        for c in 0..cols {
                            let u = (c as f32 + 0.5) / cols as f32;
                            let x0 = bounds.x0 + c as f64 * cw;
                            let col = to_vello_color(mesh.sample(u, v), eff_op);
                            let cell = vello::kurbo::Rect::new(x0, y0, x0 + cw + 0.2, y0 + ch + 0.2);
                            scene.fill(Fill::NonZero, obj_aff, col, None, &cell);
                        }
                    }
                    scene.pop_layer();
                }
            }
        }

        // 3. PowerClip Contents
        if !obj.powerclip_contents.is_empty() {
            scene.push_clip_layer(Fill::EvenOdd, obj_aff, &vpath);
            for inner in &obj.powerclip_contents {
                Self::encode_object(scene, inner, obj_aff, fonts, wireframe, wire_width_mm);
            }
            scene.pop_layer();
        }

        // 4. Stroke (on top of fill when behind_fill is false)
        if let Some(ref st) = obj.style.stroke {
            if st.width_mm > 0.0 && !st.behind_fill {
                encode_stroke(scene, st);
            }
        }

        // 5. Live Inside Contour
        if let Some(ref ce) = obj.contour {
            if ce.direction == ContourDirection::Inside {
                for c_obj in &live_contours {
                    Self::encode_object(scene, c_obj, vp_aff, fonts, wireframe, wire_width_mm);
                }
            }
        }
    }
}

impl VectorRenderer for VelloGpuRenderer {
    fn render_document(
        &mut self,
        doc: &Document,
        viewport: &ViewportTransform,
        fonts: &FontEngine,
    ) -> &[u8] {
        let w = viewport.width_px.max(1);
        let h = viewport.height_px.max(1);
        self.ensure_targets(w, h);

        self.scene.reset();

        let tx = w as f64 / 2.0 - viewport.center_mm.0 * viewport.px_per_mm as f64;
        let ty = h as f64 / 2.0 - viewport.center_mm.1 * viewport.px_per_mm as f64;
        let vp_aff = vello::kurbo::Affine::new([
            viewport.px_per_mm as f64,
            0.0,
            0.0,
            viewport.px_per_mm as f64,
            tx,
            ty,
        ]);

        // Page shadow + white A4 page
        let page = doc.active_page();
        let shadow_rect = vello::kurbo::Rect::new(2.5, 2.5, page.width_mm + 2.5, page.height_mm + 2.5);
        self.scene.fill(
            Fill::NonZero,
            vp_aff,
            VelloColor::from_rgba8(10, 10, 12, 110),
            None,
            &shadow_rect,
        );
        let bg = page.background.unwrap_or(Color::WHITE);
        let page_rect = vello::kurbo::Rect::new(0.0, 0.0, page.width_mm, page.height_mm);
        self.scene.fill(
            Fill::NonZero,
            vp_aff,
            VelloColor::from_rgba8(bg.r, bg.g, bg.b, bg.a),
            None,
            &page_rect,
        );

        // Optional grid
        if doc.snap.show_grid && doc.snap.grid_spacing_mm >= 1.0 {
            let step = doc.snap.grid_spacing_mm;
            let mut gp = vello::kurbo::BezPath::new();
            let mut x = step;
            while x < page.width_mm {
                gp.move_to((x, 0.0));
                gp.line_to((x, page.height_mm));
                x += step;
            }
            let mut y = step;
            while y < page.height_mm {
                gp.move_to((0.0, y));
                gp.line_to((page.width_mm, y));
                y += step;
            }
            self.scene.stroke(
                &vello::kurbo::Stroke::new(0.15),
                vp_aff,
                VelloColor::from_rgba8(210, 215, 225, 160),
                None,
                &gp,
            );
        }

        // Page border
        self.scene.stroke(
            &vello::kurbo::Stroke::new(0.3),
            vp_aff,
            VelloColor::from_rgba8(90, 90, 98, 255),
            None,
            &page_rect,
        );

        // Live Bleed guide (red dashed outside trim box)
        if page.show_bleed && page.bleed_mm > 0.0 {
            let b = page.bleed_mm;
            let bleed_rect =
                vello::kurbo::Rect::new(-b, -b, page.width_mm + b, page.height_mm + b);
            let bleed_stroke = vello::kurbo::Stroke::new(0.35).with_dashes(0.0, [2.0, 1.5]);
            self.scene.stroke(
                &bleed_stroke,
                vp_aff,
                VelloColor::from_rgba8(239, 83, 80, 215),
                None,
                &bleed_rect,
            );
        }

        // Live Safe Margin guide (blue dashed inside trim box)
        if page.show_safe_margin && page.safe_margin_mm > 0.0 {
            let m = page.safe_margin_mm;
            if page.width_mm > m * 2.0 && page.height_mm > m * 2.0 {
                let safe_rect =
                    vello::kurbo::Rect::new(m, m, page.width_mm - m, page.height_mm - m);
                let safe_stroke = vello::kurbo::Stroke::new(0.3).with_dashes(0.0, [1.5, 1.5]);
                self.scene.stroke(
                    &safe_stroke,
                    vp_aff,
                    VelloColor::from_rgba8(66, 165, 245, 200),
                    None,
                    &safe_rect,
                );
            }
        }

        // All document objects
        let wire_width_mm = (1.0 / viewport.px_per_mm.max(0.2) as f64).clamp(0.12, 0.5);
        for obj in doc.all_objects_iter() {
            Self::encode_object(
                &mut self.scene,
                obj,
                vp_aff,
                fonts,
                viewport.wireframe,
                wire_width_mm,
            );
        }

        // Guidelines
        if !page.guidelines.is_empty() {
            let mut glp = vello::kurbo::BezPath::new();
            for g in &page.guidelines {
                match g.orientation {
                    GuidelineOrientation::Horizontal => {
                        glp.move_to((-2000.0, g.pos_mm));
                        glp.line_to((2000.0, g.pos_mm));
                    }
                    GuidelineOrientation::Vertical => {
                        glp.move_to((g.pos_mm, -2000.0));
                        glp.line_to((g.pos_mm, 2000.0));
                    }
                }
            }
            self.scene.stroke(
                &vello::kurbo::Stroke::new(0.25),
                vp_aff,
                VelloColor::from_rgba8(0, 188, 212, 200),
                None,
                &glp,
            );
        }

        let texture = self.texture.as_ref().unwrap();
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let params = RenderParams {
            base_color: VelloColor::from_rgba8(34, 35, 40, 255),
            width: w,
            height: h,
            antialiasing_method: AaConfig::Area,
        };
        let _ = self
            .renderer
            .render_to_texture(&self.device, &self.queue, &self.scene, &view, &params);

        // Read back rendered GPU texture to staging buffer
        let padded_bpr = align_to_256(w * 4);
        let staging = self.staging.as_ref().unwrap();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("vello_readback"),
            });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (tx_done, rx_done) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx_done.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        if let Ok(Ok(())) = rx_done.recv() {
            if let Ok(mapped) = slice.get_mapped_range() {
                let row_bytes = (w * 4) as usize;
                let stride = padded_bpr as usize;
                for y in 0..h as usize {
                    let src_row = &mapped[y * stride..y * stride + row_bytes];
                    let dst_row = &mut self.rgba_out[y * row_bytes..(y + 1) * row_bytes];
                    dst_row.copy_from_slice(src_row);
                }
            }
            staging.unmap();
        }

        &self.rgba_out
    }
}

fn align_to_256(n: u32) -> u32 {
    (n + 255) & !255
}

fn to_vello_color(c: Color, opacity: f32) -> VelloColor {
    let a = ((c.a as f32) * opacity.clamp(0.0, 1.0)).round() as u8;
    VelloColor::from_rgba8(c.r, c.g, c.b, a)
}

fn to_vello_affine(a: kurbo::Affine) -> vello::kurbo::Affine {
    vello::kurbo::Affine::new(a.as_coeffs())
}

fn to_vello_path(bez: &BezPath) -> vello::kurbo::BezPath {
    let mut out = vello::kurbo::BezPath::new();
    for el in bez.elements() {
        match *el {
            PathEl::MoveTo(p) => out.move_to((p.x, p.y)),
            PathEl::LineTo(p) => out.line_to((p.x, p.y)),
            PathEl::QuadTo(c, p) => out.quad_to((c.x, c.y), (p.x, p.y)),
            PathEl::CurveTo(c1, c2, p) => out.curve_to((c1.x, c1.y), (c2.x, c2.y), (p.x, p.y)),
            PathEl::ClosePath => out.close_path(),
        }
    }
    out
}
