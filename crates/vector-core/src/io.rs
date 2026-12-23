use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

use kurbo::{Affine, BezPath, PathEl, Point, Shape};
use pdf_writer::{Content, Pdf, Rect as PdfRect, Ref};
use usvg::tiny_skia_path::PathSegment;
use vtracer::{ColorImage as VTracerImage, Config as VTracerConfig, Preset};

use crate::color::Color;
use crate::document::Document;
use crate::effects::{build_block_shadow_object, build_live_contour_objects};
use crate::path::VectorPath;
use crate::shape::{
    build_stroke_arrowheads, ArrowheadStyle, BitmapData, ContourDirection, FillStyle, FountainKind,
    LineCap, LineJoin, ShapeKind, StrokeStyle, VectorObject,
};
use crate::text::FontEngine;

const PX_TO_MM: f64 = 25.4 / 96.0;
const MM_TO_PT: f32 = 72.0 / 25.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceMode {
    Color,
    BlackAndWhite,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BitmapAdjustOp {
    Grayscale,
    Sepia,
    Invert,
    Adjust {
        brightness: f32,
        contrast: f32,
        saturation: f32,
    },
    Blur {
        radius: usize,
    },
    Posterize {
        levels: u8,
    },
    Duotone {
        dark: Color,
        light: Color,
    },
    Vignette {
        strength: f32,
    },
}

/// Applies CorelDRAW-style color adjustments or filters directly to a `BitmapData` RGBA buffer.
pub fn apply_bitmap_effect(bd: &mut BitmapData, op: BitmapAdjustOp) {
    let clamp_u8 = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    match op {
        BitmapAdjustOp::Grayscale => {
            for px in bd.rgba.chunks_exact_mut(4) {
                let y = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
                let g = clamp_u8(y);
                px[0] = g;
                px[1] = g;
                px[2] = g;
            }
        }
        BitmapAdjustOp::Sepia => {
            for px in bd.rgba.chunks_exact_mut(4) {
                let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
                px[0] = clamp_u8(0.393 * r + 0.769 * g + 0.189 * b);
                px[1] = clamp_u8(0.349 * r + 0.686 * g + 0.168 * b);
                px[2] = clamp_u8(0.272 * r + 0.534 * g + 0.131 * b);
            }
        }
        BitmapAdjustOp::Invert => {
            for px in bd.rgba.chunks_exact_mut(4) {
                px[0] = 255 - px[0];
                px[1] = 255 - px[1];
                px[2] = 255 - px[2];
            }
        }
        BitmapAdjustOp::Adjust {
            brightness,
            contrast,
            saturation,
        } => {
            let b_off = brightness.clamp(-100.0, 100.0) * 2.55;
            let c_val = contrast.clamp(-100.0, 100.0) * 2.55;
            let c_factor = (259.0 * (c_val + 255.0)) / (255.0 * (259.0 - c_val).max(1.0));
            let sat_factor = (1.0 + saturation.clamp(-100.0, 100.0) / 100.0).max(0.0);

            for px in bd.rgba.chunks_exact_mut(4) {
                let mut r = c_factor * (px[0] as f32 - 128.0) + 128.0 + b_off;
                let mut g = c_factor * (px[1] as f32 - 128.0) + 128.0 + b_off;
                let mut b = c_factor * (px[2] as f32 - 128.0) + 128.0 + b_off;
                let lum = 0.299 * r + 0.587 * g + 0.114 * b;
                r = lum + (r - lum) * sat_factor;
                g = lum + (g - lum) * sat_factor;
                b = lum + (b - lum) * sat_factor;
                px[0] = clamp_u8(r);
                px[1] = clamp_u8(g);
                px[2] = clamp_u8(b);
            }
        }
        BitmapAdjustOp::Blur { radius } => {
            let r = radius.clamp(1, 20);
            let w = bd.width_px as usize;
            let h = bd.height_px as usize;
            if w == 0 || h == 0 || bd.rgba.len() < w * h * 4 {
                return;
            }
            for _pass in 0..2 {
                // Horizontal pass
                let mut tmp = vec![0u8; bd.rgba.len()];
                for y in 0..h {
                    for x in 0..w {
                        let x0 = x.saturating_sub(r);
                        let x1 = (x + r).min(w - 1);
                        let cnt = (x1 - x0 + 1) as u32;
                        let (mut sr, mut sg, mut sb, mut sa) = (0u32, 0u32, 0u32, 0u32);
                        for xx in x0..=x1 {
                            let i = (y * w + xx) * 4;
                            sr += bd.rgba[i] as u32;
                            sg += bd.rgba[i + 1] as u32;
                            sb += bd.rgba[i + 2] as u32;
                            sa += bd.rgba[i + 3] as u32;
                        }
                        let o = (y * w + x) * 4;
                        tmp[o] = (sr / cnt) as u8;
                        tmp[o + 1] = (sg / cnt) as u8;
                        tmp[o + 2] = (sb / cnt) as u8;
                        tmp[o + 3] = (sa / cnt) as u8;
                    }
                }
                // Vertical pass
                for x in 0..w {
                    for y in 0..h {
                        let y0 = y.saturating_sub(r);
                        let y1 = (y + r).min(h - 1);
                        let cnt = (y1 - y0 + 1) as u32;
                        let (mut sr, mut sg, mut sb, mut sa) = (0u32, 0u32, 0u32, 0u32);
                        for yy in y0..=y1 {
                            let i = (yy * w + x) * 4;
                            sr += tmp[i] as u32;
                            sg += tmp[i + 1] as u32;
                            sb += tmp[i + 2] as u32;
                            sa += tmp[i + 3] as u32;
                        }
                        let o = (y * w + x) * 4;
                        bd.rgba[o] = (sr / cnt) as u8;
                        bd.rgba[o + 1] = (sg / cnt) as u8;
                        bd.rgba[o + 2] = (sb / cnt) as u8;
                        bd.rgba[o + 3] = (sa / cnt) as u8;
                    }
                }
            }
        }
        BitmapAdjustOp::Posterize { levels } => {
            let lv = (levels.clamp(2, 16) - 1) as f32;
            for px in bd.rgba.chunks_exact_mut(4) {
                for ch in px.iter_mut().take(3) {
                    let q = ((*ch as f32 / 255.0) * lv).round() / lv;
                    *ch = clamp_u8(q * 255.0);
                }
            }
        }
        BitmapAdjustOp::Duotone { dark, light } => {
            for px in bd.rgba.chunks_exact_mut(4) {
                let lum = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) / 255.0;
                let t = lum.clamp(0.0, 1.0);
                px[0] = clamp_u8(dark.r as f32 + (light.r as f32 - dark.r as f32) * t);
                px[1] = clamp_u8(dark.g as f32 + (light.g as f32 - dark.g as f32) * t);
                px[2] = clamp_u8(dark.b as f32 + (light.b as f32 - dark.b as f32) * t);
            }
        }
        BitmapAdjustOp::Vignette { strength } => {
            let w = bd.width_px.max(1) as f32;
            let h = bd.height_px.max(1) as f32;
            let cx = w * 0.5;
            let cy = h * 0.5;
            let max_r = cx.hypot(cy).max(1.0);
            let s = strength.clamp(0.0, 1.0);
            for y in 0..bd.height_px {
                for x in 0..bd.width_px {
                    let dx = (x as f32 + 0.5) - cx;
                    let dy = (y as f32 + 0.5) - cy;
                    let d = (dx.hypot(dy) / max_r).clamp(0.0, 1.0);
                    let falloff = 1.0 - s * d * d;
                    let i = ((y * bd.width_px + x) * 4) as usize;
                    if i + 2 < bd.rgba.len() {
                        bd.rgba[i] = clamp_u8(bd.rgba[i] as f32 * falloff);
                        bd.rgba[i + 1] = clamp_u8(bd.rgba[i + 1] as f32 * falloff);
                        bd.rgba[i + 2] = clamp_u8(bd.rgba[i + 2] as f32 * falloff);
                    }
                }
            }
        }
    }
}

/// Imports an image (PNG/JPG/WebP) into a centered `ShapeKind::Bitmap` object.
pub fn import_bitmap(bytes: &[u8], name: &str, center_x_mm: f64, center_y_mm: f64) -> Result<VectorObject, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("Image decode error: {}", e))?;
    let rgba = img.to_rgba8();
    let (w_px, h_px) = rgba.dimensions();
    let w_mm = (w_px as f64 * PX_TO_MM).max(5.0);
    let h_mm = (h_px as f64 * PX_TO_MM).max(5.0);

    let mut obj = VectorObject::new(
        name,
        ShapeKind::Bitmap(BitmapData {
            width_px: w_px,
            height_px: h_px,
            width_mm: w_mm,
            height_mm: h_mm,
            rgba: rgba.into_raw(),
        }),
        center_x_mm,
        center_y_mm,
    );
    obj.style.stroke = None;
    Ok(obj)
}

/// Imports an SVG file into a `Group` of `Path` objects (in mm).
pub fn import_svg(svg_bytes: &[u8], name: &str, center_x_mm: f64, center_y_mm: f64) -> Result<VectorObject, String> {
    let tree = usvg::Tree::from_data(svg_bytes, &usvg::Options::default(), &usvg::Resolvers::default())
        .map_err(|e| format!("SVG parse error: {}", e))?;

    let mut objects = Vec::new();
    collect_usvg_group(tree.root(), &mut objects);

    if objects.is_empty() {
        return Err("No vector paths found in SVG".to_string());
    }

    // Center the imported group around (center_x_mm, center_y_mm)
    let mut union: Option<kurbo::Rect> = None;
    for obj in &objects {
        let b = obj.world_bounds();
        union = Some(match union {
            Some(u) => u.union(b),
            None => b,
        });
    }
    if let Some(u) = union {
        let ucx = (u.x0 + u.x1) / 2.0;
        let ucy = (u.y0 + u.y1) / 2.0;
        for obj in &mut objects {
            obj.translate(-ucx, -ucy);
        }
    }

    let mut group = VectorObject::new(name, ShapeKind::Group(objects), center_x_mm, center_y_mm);
    group.style.stroke = None;
    Ok(group)
}

/// Imports a CorelDRAW `.cdr` file by converting it to SVG via `cdr2xhtml` (libcdr),
/// `inkscape`, or `soffice` (LibreOffice) in the background, then parsing with `import_svg`.
pub fn import_cdr(
    path: &Path,
    name: &str,
    center_x_mm: f64,
    center_y_mm: f64,
) -> Result<VectorObject, String> {
    let svg_bytes = convert_cdr_to_svg(path)?;
    import_svg(&svg_bytes, name, center_x_mm, center_y_mm)
}

fn find_executable(candidates: &[&str]) -> Option<String> {
    for &c in candidates {
        let p = Path::new(c);
        if p.is_absolute() {
            if p.exists() {
                return Some(c.to_string());
            }
        } else if Command::new(c)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return Some(c.to_string());
        }
    }
    None
}

fn extract_svg_from_xhtml(xhtml: &str) -> Option<String> {
    let start = xhtml.find("<svg")?;
    let end_tag = "</svg>";
    let end = xhtml[start..].find(end_tag)?;
    let mut svg = xhtml[start..start + end + end_tag.len()].to_string();
    if !svg.contains("xmlns=") {
        svg = svg.replacen("<svg", r#"<svg xmlns="http://www.w3.org/2000/svg""#, 1);
    }
    Some(svg)
}

fn convert_cdr_to_svg(path: &Path) -> Result<Vec<u8>, String> {
    // 1. Try `cdr2xhtml` (from `libcdr`, fast & lightweight)
    let cdr2xhtml_bins = [
        "/opt/homebrew/bin/cdr2xhtml",
        "/usr/local/bin/cdr2xhtml",
        "cdr2xhtml",
    ];
    for bin in cdr2xhtml_bins {
        let exists = if Path::new(bin).is_absolute() {
            Path::new(bin).exists()
        } else {
            Command::new("which")
                .arg(bin)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        };
        if exists {
            let out = Command::new(bin)
                .arg(path)
                .output()
                .map_err(|e| format!("Failed to run {}: {}", bin, e))?;
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(svg) = extract_svg_from_xhtml(&text) {
                    return Ok(svg.into_bytes());
                }
            }
        }
    }

    // 2. Try Inkscape CLI (`inkscape input.cdr --export-type=svg --export-filename=...`)
    let inkscape_bins = [
        "/Applications/Inkscape.app/Contents/MacOS/inkscape",
        "/opt/homebrew/bin/inkscape",
        "/usr/local/bin/inkscape",
        "C:\\Program Files\\Inkscape\\bin\\inkscape.exe",
        "inkscape",
    ];
    if let Some(bin) = find_executable(&inkscape_bins) {
        let tmp_svg = std::env::temp_dir().join("vector_dekorin_cdr_import.svg");
        let _ = std::fs::remove_file(&tmp_svg);
        let status = Command::new(&bin)
            .arg(path)
            .arg("--export-type=svg")
            .arg(format!("--export-filename={}", tmp_svg.display()))
            .status()
            .map_err(|e| format!("Failed to run Inkscape: {}", e))?;
        if status.success() && tmp_svg.exists() {
            let bytes = std::fs::read(&tmp_svg).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&tmp_svg);
            return Ok(bytes);
        }
    }

    // 3. Try LibreOffice (`soffice --headless --convert-to svg`)
    let soffice_bins = [
        "/Applications/LibreOffice.app/Contents/MacOS/soffice",
        "/opt/homebrew/bin/soffice",
        "C:\\Program Files\\LibreOffice\\program\\soffice.exe",
        "soffice",
    ];
    if let Some(bin) = find_executable(&soffice_bins) {
        let tmp_dir = std::env::temp_dir().join("vector_dekorin_cdr_lo");
        let _ = std::fs::create_dir_all(&tmp_dir);
        let status = Command::new(&bin)
            .args(["--headless", "--convert-to", "svg", "--outdir"])
            .arg(&tmp_dir)
            .arg(path)
            .status()
            .map_err(|e| format!("Failed to run LibreOffice: {}", e))?;
        if status.success() {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("converted");
            let out_svg = tmp_dir.join(format!("{}.svg", stem));
            if out_svg.exists() {
                let bytes = std::fs::read(&out_svg).map_err(|e| e.to_string())?;
                let _ = std::fs::remove_file(&out_svg);
                return Ok(bytes);
            }
        }
    }

    Err(
        "No CDR converter found. Install libcdr (`brew install libcdr`) or Inkscape to import .cdr files."
            .to_string(),
    )
}

fn collect_usvg_group(group: &usvg::Group, out: &mut Vec<VectorObject>) {
    for child in group.children() {
        match child {
            usvg::Node::Group(g) => collect_usvg_group(g, out),
            usvg::Node::Path(p) => {
                let ts = p.abs_transform();
                let mut bez = BezPath::new();
                for seg in p.data().segments() {
                    let map_pt = |pt: usvg::tiny_skia_path::Point| -> Point {
                        let x = (ts.sx as f64 * pt.x as f64 + ts.kx as f64 * pt.y as f64 + ts.tx as f64) * PX_TO_MM;
                        let y = (ts.ky as f64 * pt.x as f64 + ts.sy as f64 * pt.y as f64 + ts.ty as f64) * PX_TO_MM;
                        Point::new(x, y)
                    };
                    match seg {
                        PathSegment::MoveTo(pt) => bez.move_to(map_pt(pt)),
                        PathSegment::LineTo(pt) => bez.line_to(map_pt(pt)),
                        PathSegment::QuadTo(c, pt) => bez.quad_to(map_pt(c), map_pt(pt)),
                        PathSegment::CubicTo(c1, c2, pt) => {
                            bez.curve_to(map_pt(c1), map_pt(c2), map_pt(pt))
                        }
                        PathSegment::Close => bez.close_path(),
                    }
                }
                let bbox = bez.bounding_box();
                let cx = (bbox.x0 + bbox.x1) / 2.0;
                let cy = (bbox.y0 + bbox.y1) / 2.0;
                bez.apply_affine(Affine::translate((-cx, -cy)));
                let vp = VectorPath::from_kurbo(&bez);
                if vp.subpaths.is_empty() {
                    continue;
                }

                let mut obj = VectorObject::new("SVG Path", ShapeKind::Path(vp), cx, cy);
                obj.style.fill = p.fill().and_then(|f| match f.paint() {
                    usvg::Paint::Color(c) => Some(FillStyle::Solid(Color::rgba(
                        c.red,
                        c.green,
                        c.blue,
                        (f.opacity().get() * 255.0).round() as u8,
                    ))),
                    _ => None,
                });
                obj.style.stroke = p.stroke().and_then(|s| match s.paint() {
                    usvg::Paint::Color(c) => {
                        let dash_pattern = s
                            .dasharray()
                            .map(|arr| arr.iter().map(|&v| v as f64 * PX_TO_MM).collect())
                            .unwrap_or_default();
                        let cap = match s.linecap() {
                            usvg::LineCap::Butt => LineCap::Butt,
                            usvg::LineCap::Round => LineCap::Round,
                            usvg::LineCap::Square => LineCap::Square,
                        };
                        let join = match s.linejoin() {
                            usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => LineJoin::Miter,
                            usvg::LineJoin::Round => LineJoin::Round,
                            usvg::LineJoin::Bevel => LineJoin::Bevel,
                        };
                        Some(StrokeStyle {
                            color: Color::rgba(
                                c.red,
                                c.green,
                                c.blue,
                                (s.opacity().get() * 255.0).round() as u8,
                            ),
                            width_mm: (s.width().get() as f64 * PX_TO_MM).max(0.1),
                            dash_pattern,
                            cap,
                            join,
                            behind_fill: false,
                            scale_with_object: false,
                            start_arrow: ArrowheadStyle::None,
                            end_arrow: ArrowheadStyle::None,
                        })
                    }
                    _ => None,
                });
                out.push(obj);
            }
            _ => {}
        }
    }
}

/// PowerTRACE: converts a `BitmapData` object into a vectorized `Group` of `Path`s using `vtracer`.
pub fn trace_bitmap_object(
    bitmap_obj: &VectorObject,
    mode: TraceMode,
) -> Result<VectorObject, String> {
    let ShapeKind::Bitmap(ref bd) = bitmap_obj.shape else {
        return Err("Selected object is not a Bitmap".to_string());
    };
    let img = VTracerImage {
        pixels: bd.rgba.clone(),
        width: bd.width_px as usize,
        height: bd.height_px as usize,
    };
    let preset = match mode {
        TraceMode::Color => Preset::Poster,
        TraceMode::BlackAndWhite => Preset::Bw,
    };
    let pipeline = VTracerConfig::from_preset(preset)
        .build()
        .map_err(|e| format!("vtracer config error: {}", e))?;
    let svg = pipeline
        .to_svg(&img)
        .map_err(|e| format!("vtracer trace error: {}", e))?;

    let mut traced = import_svg(
        svg.as_bytes(),
        &format!("{} (Traced)", bitmap_obj.name),
        0.0,
        0.0,
    )?;

    // Scale traced group to match bitmap's physical mm dimensions and apply bitmap's affine
    let b = traced.world_bounds();
    let sx = if b.width() > 0.01 {
        bd.width_mm / b.width()
    } else {
        1.0
    };
    let sy = if b.height() > 0.01 {
        bd.height_mm / b.height()
    } else {
        1.0
    };
    let next_aff = bitmap_obj.affine() * Affine::scale_non_uniform(sx, sy);
    traced.set_affine(next_aff);
    Ok(traced)
}

/// Exports the active page of `doc` to an SVG string (in mm).
pub fn export_svg(doc: &Document, fonts: &FontEngine) -> String {
    let page = doc.active_page();
    let mut out = String::new();
    let mut defs = String::new();
    let mut body = String::new();
    let mut grad_idx = 0usize;

    for obj in doc.all_objects_iter() {
        write_svg_object(obj, Affine::IDENTITY, fonts, &mut defs, &mut body, &mut grad_idx);
    }

    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{:.2}mm" height="{:.2}mm" viewBox="0 0 {:.2} {:.2}">"#,
        page.width_mm, page.height_mm, page.width_mm, page.height_mm
    );
    if !defs.is_empty() {
        let _ = writeln!(out, "  <defs>\n{}  </defs>", defs);
    }
    if let Some(bg) = page.background {
        let _ = writeln!(
            out,
            r#"  <rect x="0" y="0" width="{:.2}" height="{:.2}" fill="{}"/>"#,
            page.width_mm,
            page.height_mm,
            bg.to_hex()
        );
    }
    out.push_str(&body);
    out.push_str("</svg>\n");
    out
}

fn write_svg_object(
    obj: &VectorObject,
    parent_aff: Affine,
    fonts: &FontEngine,
    defs: &mut String,
    body: &mut String,
    grad_idx: &mut usize,
) {
    if !obj.visible {
        return;
    }
    let aff = parent_aff * obj.affine();

    if let ShapeKind::Group(children) = &obj.shape {
        let _ = writeln!(body, "  <g>");
        for c in children {
            write_svg_object(c, aff, fonts, defs, body, grad_idx);
        }
        let _ = writeln!(body, "  </g>");
        return;
    }

    if let Some(bs_obj) = build_block_shadow_object(obj, fonts) {
        write_svg_object(&bs_obj, parent_aff, fonts, defs, body, grad_idx);
    }

    let live_contours = if obj.contour.is_some() {
        build_live_contour_objects(obj, fonts)
    } else {
        Vec::new()
    };
    if let Some(ref ce) = obj.contour {
        if ce.direction == ContourDirection::Outside {
            for c_obj in &live_contours {
                write_svg_object(c_obj, parent_aff, fonts, defs, body, grad_idx);
            }
        }
    }

    let mut path = match &obj.shape {
        ShapeKind::Text(td) => fonts.text_to_local_path(td),
        _ => obj.shape.to_local_path(),
    };
    path.apply_affine(aff);

    let d = bez_to_svg_d(&path);
    if d.is_empty() {
        return;
    }

    let fill_attr = match &obj.style.fill {
        None => "none".to_string(),
        Some(FillStyle::Solid(c)) => c.to_hex(),
        Some(FillStyle::Fountain(ff)) => {
            let gid = format!("grad_{}", *grad_idx);
            *grad_idx += 1;
            let mut stops_xml = String::new();
            for st in ff.effective_stops() {
                let _ = write!(
                    stops_xml,
                    r#"<stop offset="{:.1}%" stop-color="{}"/>"#,
                    st.offset * 100.0,
                    st.color.to_hex()
                );
            }
            match ff.kind {
                FountainKind::Linear => {
                    let _ = writeln!(
                        defs,
                        r#"    <linearGradient id="{}" gradientTransform="rotate({:.1})">{}</linearGradient>"#,
                        gid, ff.angle_deg, stops_xml
                    );
                }
                FountainKind::Radial => {
                    let _ = writeln!(
                        defs,
                        r#"    <radialGradient id="{}">{}</radialGradient>"#,
                        gid, stops_xml
                    );
                }
            }
            format!("url(#{})", gid)
        }
        Some(FillStyle::Pattern(pat)) => {
            let pid = format!("pat_{}", *grad_idx);
            *grad_idx += 1;
            let s = pat.scale_mm.max(0.5);
            let w = (s * pat.line_weight.clamp(0.05, 0.5)).max(0.15);
            let fg = pat.foreground.to_hex();
            let bg = pat.background.to_hex();
            let body = match pat.kind {
                crate::shape::PatternKind::DiagonalHatch => format!(
                    r#"<rect width="{s:.2}" height="{s:.2}" fill="{bg}"/><path d="M 0 {s:.2} L {s:.2} 0 M -{h:.2} {h:.2} L {h:.2} -{h:.2} M {h:.2} {s2:.2} L {s2:.2} {h:.2}" stroke="{fg}" stroke-width="{w:.2}"/>"#,
                    s = s,
                    h = s * 0.5,
                    s2 = s * 1.5,
                    bg = bg,
                    fg = fg,
                    w = w
                ),
                crate::shape::PatternKind::CrossHatch => format!(
                    r#"<rect width="{s:.2}" height="{s:.2}" fill="{bg}"/><path d="M 0 {s:.2} L {s:.2} 0 M 0 0 L {s:.2} {s:.2}" stroke="{fg}" stroke-width="{w:.2}"/>"#,
                    s = s,
                    bg = bg,
                    fg = fg,
                    w = w
                ),
                crate::shape::PatternKind::PolkaDots => format!(
                    r#"<rect width="{s:.2}" height="{s:.2}" fill="{bg}"/><circle cx="{c:.2}" cy="{c:.2}" r="{r:.2}" fill="{fg}"/>"#,
                    s = s,
                    c = s * 0.5,
                    r = (s * pat.line_weight.clamp(0.08, 0.45)).max(0.2),
                    bg = bg,
                    fg = fg
                ),
                crate::shape::PatternKind::Checkerboard => format!(
                    r#"<rect width="{s:.2}" height="{s:.2}" fill="{bg}"/><rect x="0" y="0" width="{h:.2}" height="{h:.2}" fill="{fg}"/><rect x="{h:.2}" y="{h:.2}" width="{h:.2}" height="{h:.2}" fill="{fg}"/>"#,
                    s = s,
                    h = s * 0.5,
                    bg = bg,
                    fg = fg
                ),
                crate::shape::PatternKind::Grid => format!(
                    r#"<rect width="{s:.2}" height="{s:.2}" fill="{bg}"/><path d="M {s:.2} 0 L 0 0 0 {s:.2}" fill="none" stroke="{fg}" stroke-width="{w:.2}"/>"#,
                    s = s,
                    bg = bg,
                    fg = fg,
                    w = w
                ),
                crate::shape::PatternKind::HorizontalStripes => format!(
                    r#"<rect width="{s:.2}" height="{s:.2}" fill="{bg}"/><rect x="0" y="0" width="{s:.2}" height="{h:.2}" fill="{fg}"/>"#,
                    s = s,
                    h = (s * pat.line_weight.clamp(0.08, 0.48) * 2.0).min(s),
                    bg = bg,
                    fg = fg
                ),
            };
            let _ = writeln!(
                defs,
                r#"    <pattern id="{}" width="{:.2}" height="{:.2}" patternUnits="userSpaceOnUse" patternTransform="rotate({:.1})">{}</pattern>"#,
                pid, s, s, pat.angle_deg, body
            );
            format!("url(#{})", pid)
        }
        Some(FillStyle::Mesh(m)) => {
            let gid = format!("mesh_{}", *grad_idx);
            *grad_idx += 1;
            let mid = m.sample(0.5, 0.5);
            let _ = writeln!(
                defs,
                r#"    <linearGradient id="{}" x1="0%" y1="0%" x2="100%" y2="100%"><stop offset="0%" stop-color="{}"/><stop offset="50%" stop-color="{}"/><stop offset="100%" stop-color="{}"/></linearGradient>"#,
                gid,
                m.top_left.to_hex(),
                mid.to_hex(),
                m.bottom_right.to_hex()
            );
            format!("url(#{})", gid)
        }
    };

    let (stroke_attr, stroke_w, extra_stroke_attrs) = match &obj.style.stroke {
        Some(st) if st.width_mm > 0.0 => {
            let mut extra = String::new();
            let cap_str = match st.cap {
                LineCap::Butt => "butt",
                LineCap::Round => "round",
                LineCap::Square => "square",
            };
            let join_str = match st.join {
                LineJoin::Miter => "miter",
                LineJoin::Round => "round",
                LineJoin::Bevel => "bevel",
            };
            let _ = write!(
                extra,
                r#" stroke-linecap="{}" stroke-linejoin="{}""#,
                cap_str, join_str
            );
            if st.behind_fill {
                extra.push_str(r#" paint-order="stroke fill""#);
            }
            if !st.dash_pattern.is_empty() {
                let list: Vec<String> = st.dash_pattern.iter().map(|v| format!("{:.2}", v)).collect();
                let _ = write!(extra, r#" stroke-dasharray="{}""#, list.join(","));
            }
            (st.color.to_hex(), st.width_mm, extra)
        }
        _ => ("none".to_string(), 0.0, String::new()),
    };

    let _ = writeln!(
        body,
        r#"  <path d="{}" fill="{}" fill-rule="evenodd" stroke="{}" stroke-width="{:.3}"{} opacity="{:.2}" />"#,
        d, fill_attr, stroke_attr, stroke_w, extra_stroke_attrs, obj.style.opacity
    );

    if let Some(st) = obj.style.stroke.as_ref().filter(|s| s.width_mm > 0.0) {
        if let Some(ah) = build_stroke_arrowheads(&path, st, st.width_mm) {
            let ah_d = bez_to_svg_d(&ah);
            if !ah_d.is_empty() {
                let _ = writeln!(
                    body,
                    r#"  <path d="{}" fill="{}" opacity="{:.2}" />"#,
                    ah_d,
                    st.color.to_hex(),
                    obj.style.opacity
                );
            }
        }
    }

    if let Some(ref ce) = obj.contour {
        if ce.direction == ContourDirection::Inside {
            for c_obj in &live_contours {
                write_svg_object(c_obj, parent_aff, fonts, defs, body, grad_idx);
            }
        }
    }
}

fn bez_to_svg_d(bez: &BezPath) -> String {
    let mut s = String::new();
    for el in bez.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                let _ = write!(s, "M {:.3} {:.3} ", p.x, p.y);
            }
            PathEl::LineTo(p) => {
                let _ = write!(s, "L {:.3} {:.3} ", p.x, p.y);
            }
            PathEl::QuadTo(c, p) => {
                let _ = write!(s, "Q {:.3} {:.3} {:.3} {:.3} ", c.x, c.y, p.x, p.y);
            }
            PathEl::CurveTo(c1, c2, p) => {
                let _ = write!(
                    s,
                    "C {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} ",
                    c1.x, c1.y, c2.x, c2.y, p.x, p.y
                );
            }
            PathEl::ClosePath => {
                s.push_str("Z ");
            }
        }
    }
    s
}

/// Exports the active page of `doc` to a print-ready PDF (`DeviceCMYK` or `DeviceRGB`).
pub fn export_pdf(doc: &Document, fonts: &FontEngine, use_cmyk: bool) -> Vec<u8> {
    export_pdf_with_options(doc, fonts, use_cmyk, 0.0, false)
}

/// Exports the active page to a print-ready PDF with optional Bleed (mm) and Trim/Crop Marks.
pub fn export_pdf_with_options(
    doc: &Document,
    fonts: &FontEngine,
    use_cmyk: bool,
    bleed_mm: f64,
    crop_marks: bool,
) -> Vec<u8> {
    let page = doc.active_page();
    let bleed = bleed_mm.max(0.0);
    let margin = if crop_marks { bleed + 6.0 } else { bleed };
    let media_w_mm = page.width_mm + margin * 2.0;
    let media_h_mm = page.height_mm + margin * 2.0;
    let w_pt = media_w_mm as f32 * MM_TO_PT;
    let h_pt = media_h_mm as f32 * MM_TO_PT;

    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let page_id = Ref::new(3);
    let content_id = Ref::new(4);

    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id).kids([page_id]).count(1);
    pdf.page(page_id)
        .parent(page_tree_id)
        .media_box(PdfRect::new(0.0, 0.0, w_pt, h_pt))
        .contents(content_id);

    let shift = Affine::translate((margin, margin));
    let mut content = Content::new();

    // Clip artwork to the bleed box (trim box expanded by bleed_mm)
    if margin > 0.0 {
        content.save_state();
        let bx = (margin - bleed) as f32 * MM_TO_PT;
        let by = (margin - bleed) as f32 * MM_TO_PT;
        let bw = (page.width_mm + bleed * 2.0) as f32 * MM_TO_PT;
        let bh = (page.height_mm + bleed * 2.0) as f32 * MM_TO_PT;
        content.rect(bx, by, bw, bh);
        content.clip_nonzero();
        content.end_path();
    }

    if let Some(bg) = page.background {
        let bx = (margin - bleed) as f32 * MM_TO_PT;
        let by = (margin - bleed) as f32 * MM_TO_PT;
        let bw = (page.width_mm + bleed * 2.0) as f32 * MM_TO_PT;
        let bh = (page.height_mm + bleed * 2.0) as f32 * MM_TO_PT;
        if use_cmyk {
            let (c, m, y, k) = bg.to_cmyk();
            content.set_fill_cmyk(c, m, y, k);
        } else {
            content.set_fill_rgb(bg.r as f32 / 255.0, bg.g as f32 / 255.0, bg.b as f32 / 255.0);
        }
        content.rect(bx, by, bw, bh);
        content.fill_nonzero();
    }

    for obj in doc.all_objects_iter() {
        write_pdf_object(obj, shift, media_h_mm, fonts, use_cmyk, &mut content);
    }

    if margin > 0.0 {
        content.restore_state();
    }

    if crop_marks {
        // Draw 4mm trim marks at the 4 corners of the trim box, offset 2mm outward
        let mark_len = 4.0_f32 * MM_TO_PT;
        let gap = (bleed.max(1.5) as f32) * MM_TO_PT;
        let x0 = margin as f32 * MM_TO_PT;
        let x1 = (margin + page.width_mm) as f32 * MM_TO_PT;
        let y0 = margin as f32 * MM_TO_PT;
        let y1 = (margin + page.height_mm) as f32 * MM_TO_PT;

        content.save_state();
        content.set_line_width(0.35);
        content.set_dash_pattern([], 0.0);
        if use_cmyk {
            content.set_stroke_cmyk(1.0, 1.0, 1.0, 1.0); // Registration black
        } else {
            content.set_stroke_rgb(0.0, 0.0, 0.0);
        }
        // Bottom-left
        content.move_to(x0 - gap - mark_len, y0);
        content.line_to(x0 - gap, y0);
        content.move_to(x0, y0 - gap - mark_len);
        content.line_to(x0, y0 - gap);
        // Bottom-right
        content.move_to(x1 + gap, y0);
        content.line_to(x1 + gap + mark_len, y0);
        content.move_to(x1, y0 - gap - mark_len);
        content.line_to(x1, y0 - gap);
        // Top-left
        content.move_to(x0 - gap - mark_len, y1);
        content.line_to(x0 - gap, y1);
        content.move_to(x0, y1 + gap);
        content.line_to(x0, y1 + gap + mark_len);
        // Top-right
        content.move_to(x1 + gap, y1);
        content.line_to(x1 + gap + mark_len, y1);
        content.move_to(x1, y1 + gap);
        content.line_to(x1, y1 + gap + mark_len);
        content.stroke();
        content.restore_state();
    }

    pdf.stream(content_id, &content.finish());
    pdf.finish()
}

pub(crate) fn write_pdf_object(
    obj: &VectorObject,
    parent_aff: Affine,
    page_h_mm: f64,
    fonts: &FontEngine,
    use_cmyk: bool,
    content: &mut Content,
) {
    if !obj.visible {
        return;
    }
    let aff = parent_aff * obj.affine();
    if let ShapeKind::Group(children) = &obj.shape {
        for c in children {
            write_pdf_object(c, aff, page_h_mm, fonts, use_cmyk, content);
        }
        return;
    }

    if let Some(bs_obj) = build_block_shadow_object(obj, fonts) {
        write_pdf_object(&bs_obj, parent_aff, page_h_mm, fonts, use_cmyk, content);
    }

    let live_contours = if obj.contour.is_some() {
        build_live_contour_objects(obj, fonts)
    } else {
        Vec::new()
    };
    if let Some(ref ce) = obj.contour {
        if ce.direction == ContourDirection::Outside {
            for c_obj in &live_contours {
                write_pdf_object(c_obj, parent_aff, page_h_mm, fonts, use_cmyk, content);
            }
        }
    }

    let mut path = match &obj.shape {
        ShapeKind::Text(td) => fonts.text_to_local_path(td),
        _ => obj.shape.to_local_path(),
    };
    path.apply_affine(aff);

    let fill_color = obj.style.fill.as_ref().map(|f| match f {
        FillStyle::Solid(c) => *c,
        FillStyle::Fountain(ff) => ff.start_color,
        FillStyle::Pattern(pat) => pat.background,
        FillStyle::Mesh(m) => m.sample(0.5, 0.5),
    });
    let stroke_style = obj.style.stroke.as_ref().filter(|s| s.width_mm > 0.0);

    if fill_color.is_none() && stroke_style.is_none() {
        return;
    }

    if let Some(fc) = fill_color {
        if use_cmyk {
            let (c, m, y, k) = fc.to_cmyk();
            content.set_fill_cmyk(c, m, y, k);
        } else {
            content.set_fill_rgb(fc.r as f32 / 255.0, fc.g as f32 / 255.0, fc.b as f32 / 255.0);
        }
    }

    if let Some(st) = stroke_style {
        content.set_line_width(st.width_mm as f32 * MM_TO_PT);
        let pdf_cap = match st.cap {
            LineCap::Butt => pdf_writer::types::LineCapStyle::ButtCap,
            LineCap::Round => pdf_writer::types::LineCapStyle::RoundCap,
            LineCap::Square => pdf_writer::types::LineCapStyle::ProjectingSquareCap,
        };
        content.set_line_cap(pdf_cap);
        let pdf_join = match st.join {
            LineJoin::Miter => pdf_writer::types::LineJoinStyle::MiterJoin,
            LineJoin::Round => pdf_writer::types::LineJoinStyle::RoundJoin,
            LineJoin::Bevel => pdf_writer::types::LineJoinStyle::BevelJoin,
        };
        content.set_line_join(pdf_join);
        if !st.dash_pattern.is_empty() {
            let dashes: Vec<f32> = st.dash_pattern.iter().map(|&v| v as f32 * MM_TO_PT).collect();
            content.set_dash_pattern(dashes, 0.0);
        } else {
            content.set_dash_pattern([], 0.0);
        }
        if use_cmyk {
            let (c, m, y, k) = st.color.to_cmyk();
            content.set_stroke_cmyk(c, m, y, k);
        } else {
            content.set_stroke_rgb(
                st.color.r as f32 / 255.0,
                st.color.g as f32 / 255.0,
                st.color.b as f32 / 255.0,
            );
        }
    }

    let to_pdf = |p: Point| -> (f32, f32) {
        (p.x as f32 * MM_TO_PT, (page_h_mm - p.y) as f32 * MM_TO_PT)
    };

    let emit_path = |content: &mut Content, p: &BezPath| {
        for el in p.elements() {
            match *el {
                PathEl::MoveTo(pt) => {
                    let (x, y) = to_pdf(pt);
                    content.move_to(x, y);
                }
                PathEl::LineTo(pt) => {
                    let (x, y) = to_pdf(pt);
                    content.line_to(x, y);
                }
                PathEl::QuadTo(c, pt) => {
                    let (cx, cy) = to_pdf(c);
                    let (px, py) = to_pdf(pt);
                    content.cubic_to(cx, cy, cx, cy, px, py);
                }
                PathEl::CurveTo(c1, c2, pt) => {
                    let (x1, y1) = to_pdf(c1);
                    let (x2, y2) = to_pdf(c2);
                    let (px, py) = to_pdf(pt);
                    content.cubic_to(x1, y1, x2, y2, px, py);
                }
                PathEl::ClosePath => {
                    content.close_path();
                }
            }
        }
    };

    let behind = stroke_style.map(|s| s.behind_fill).unwrap_or(false);
    match (fill_color.is_some(), stroke_style.is_some(), behind) {
        (true, true, true) => {
            emit_path(content, &path);
            content.stroke();
            emit_path(content, &path);
            content.fill_even_odd();
        }
        (true, true, false) => {
            emit_path(content, &path);
            content.fill_even_odd_and_stroke();
        }
        (true, false, _) => {
            emit_path(content, &path);
            content.fill_even_odd();
        }
        (false, true, _) => {
            emit_path(content, &path);
            content.stroke();
        }
        (false, false, _) => {}
    }

    if let Some(st) = stroke_style {
        if let Some(ah) = build_stroke_arrowheads(&path, st, st.width_mm) {
            if use_cmyk {
                let (c, m, y, k) = st.color.to_cmyk();
                content.set_fill_cmyk(c, m, y, k);
            } else {
                content.set_fill_rgb(
                    st.color.r as f32 / 255.0,
                    st.color.g as f32 / 255.0,
                    st.color.b as f32 / 255.0,
                );
            }
            emit_path(content, &ah);
            content.fill_nonzero();
        }
    }

    if let Some(ref ce) = obj.contour {
        if ce.direction == ContourDirection::Inside {
            for c_obj in &live_contours {
                write_pdf_object(c_obj, parent_aff, page_h_mm, fonts, use_cmyk, content);
            }
        }
    }
}

/// Exports the active page of `doc` to an AutoCAD R12/R2000 ASCII `.dxf` string (in mm)
/// ready for cutting plotters, laser cutters, and CNC routers.
pub fn export_dxf(doc: &Document, fonts: &FontEngine) -> String {
    let page = doc.active_page();
    let page_h = page.height_mm;
    let mut out = String::new();
    out.push_str("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n");
    out.push_str("0\nSECTION\n2\nENTITIES\n");

    fn emit_dxf_obj(
        obj: &VectorObject,
        parent_aff: Affine,
        page_h: f64,
        layer_name: &str,
        fonts: &FontEngine,
        out: &mut String,
    ) {
        if !obj.visible {
            return;
        }
        let aff = parent_aff * obj.affine();
        if let ShapeKind::Group(ref children) = obj.shape {
            for c in children {
                emit_dxf_obj(c, aff, page_h, layer_name, fonts, out);
            }
            return;
        }
        if matches!(obj.shape, ShapeKind::Bitmap(_)) {
            return;
        }
        let mut path = match &obj.shape {
            ShapeKind::Text(td) => fonts.text_to_local_path(td),
            _ => obj.shape.to_local_path(),
        };
        path.apply_affine(aff);

        let mut pts: Vec<Point> = Vec::new();
        let flush_poly = |pts: &mut Vec<Point>, closed: bool, out: &mut String| {
            if pts.len() >= 2 {
                let _ = write!(
                    out,
                    "0\nLWPOLYLINE\n8\n{}\n90\n{}\n70\n{}\n",
                    layer_name,
                    pts.len(),
                    if closed { 1 } else { 0 }
                );
                for p in pts.iter() {
                    let _ = write!(out, "10\n{:.4}\n20\n{:.4}\n", p.x, page_h - p.y);
                }
            }
            pts.clear();
        };

        kurbo::flatten(path.elements().iter().copied(), 0.15, |el| match el {
            PathEl::MoveTo(p) => {
                flush_poly(&mut pts, false, out);
                pts.push(p);
            }
            PathEl::LineTo(p) => {
                pts.push(p);
            }
            PathEl::ClosePath => {
                flush_poly(&mut pts, true, out);
            }
            _ => {}
        });
        flush_poly(&mut pts, false, out);
    }

    for layer in &page.layers {
        if !layer.visible {
            continue;
        }
        let lname: String = layer
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .collect();
        let lname = if lname.is_empty() { "0".to_string() } else { lname };
        for obj in &layer.objects {
            emit_dxf_obj(obj, Affine::IDENTITY, page_h, &lname, fonts, &mut out);
        }
    }

    out.push_str("0\nENDSEC\n0\nEOF\n");
    out
}

/// Imports an ASCII AutoCAD `.dxf` string (`LINE`, `LWPOLYLINE`, `POLYLINE`/`VERTEX`, `CIRCLE`, `ARC`)
/// into `VectorObject` curves (in mm), flipping CAD Y-up coordinates into page Y-down coordinates.
pub fn import_dxf(dxf_text: &str, page_height_mm: f64) -> Result<Vec<VectorObject>, String> {
    let lines: Vec<&str> = dxf_text.lines().map(|l| l.trim()).collect();
    let mut pairs: Vec<(i32, &str)> = Vec::with_capacity(lines.len() / 2);
    let mut idx = 0;
    while idx + 1 < lines.len() {
        if let Ok(code) = lines[idx].parse::<i32>() {
            pairs.push((code, lines[idx + 1]));
            idx += 2;
        } else {
            idx += 1;
        }
    }

    let mut paths: Vec<(String, BezPath)> = Vec::new();
    let mut i = 0usize;
    let mut in_entities = false;

    while i < pairs.len() {
        let (code, val) = pairs[i];
        if code == 2 && val.eq_ignore_ascii_case("ENTITIES") {
            in_entities = true;
            i += 1;
            continue;
        }
        if code == 0 && val.eq_ignore_ascii_case("ENDSEC") {
            in_entities = false;
            i += 1;
            continue;
        }
        if !in_entities || code != 0 {
            i += 1;
            continue;
        }

        let etype = val.to_ascii_uppercase();
        i += 1;
        let mut fields: Vec<(i32, &str)> = Vec::new();
        while i < pairs.len() && pairs[i].0 != 0 {
            fields.push(pairs[i]);
            i += 1;
        }

        let get_f64 = |c: i32| -> Option<f64> {
            fields
                .iter()
                .find(|(fc, _)| *fc == c)
                .and_then(|(_, v)| v.parse::<f64>().ok())
        };
        let get_i32 = |c: i32| -> i32 {
            fields
                .iter()
                .find(|(fc, _)| *fc == c)
                .and_then(|(_, v)| v.parse::<i32>().ok())
                .unwrap_or(0)
        };

        match etype.as_str() {
            "LINE" => {
                if let (Some(x0), Some(y0), Some(x1), Some(y1)) =
                    (get_f64(10), get_f64(20), get_f64(11), get_f64(21))
                {
                    let mut bez = BezPath::new();
                    bez.move_to(Point::new(x0, page_height_mm - y0));
                    bez.line_to(Point::new(x1, page_height_mm - y1));
                    paths.push(("DXF Line".to_string(), bez));
                }
            }
            "LWPOLYLINE" => {
                let closed = (get_i32(70) & 1) != 0;
                let mut pts: Vec<Point> = Vec::new();
                let mut cur_x: Option<f64> = None;
                for (fc, fv) in &fields {
                    if *fc == 10 {
                        cur_x = fv.parse::<f64>().ok();
                    } else if *fc == 20 {
                        if let (Some(x), Ok(y)) = (cur_x.take(), fv.parse::<f64>()) {
                            pts.push(Point::new(x, page_height_mm - y));
                        }
                    }
                }
                if pts.len() >= 2 {
                    let mut bez = BezPath::new();
                    bez.move_to(pts[0]);
                    for &p in &pts[1..] {
                        bez.line_to(p);
                    }
                    if closed {
                        bez.close_path();
                    }
                    paths.push(("DXF Polyline".to_string(), bez));
                }
            }
            "POLYLINE" => {
                let closed = (get_i32(70) & 1) != 0;
                let mut pts: Vec<Point> = Vec::new();
                while i < pairs.len() {
                    if pairs[i].0 == 0 && pairs[i].1.eq_ignore_ascii_case("SEQEND") {
                        i += 1;
                        break;
                    }
                    if pairs[i].0 == 0 && pairs[i].1.eq_ignore_ascii_case("VERTEX") {
                        i += 1;
                        let mut vx = None;
                        let mut vy = None;
                        while i < pairs.len() && pairs[i].0 != 0 {
                            if pairs[i].0 == 10 {
                                vx = pairs[i].1.parse::<f64>().ok();
                            } else if pairs[i].0 == 20 {
                                vy = pairs[i].1.parse::<f64>().ok();
                            }
                            i += 1;
                        }
                        if let (Some(x), Some(y)) = (vx, vy) {
                            pts.push(Point::new(x, page_height_mm - y));
                        }
                    } else {
                        i += 1;
                    }
                }
                if pts.len() >= 2 {
                    let mut bez = BezPath::new();
                    bez.move_to(pts[0]);
                    for &p in &pts[1..] {
                        bez.line_to(p);
                    }
                    if closed {
                        bez.close_path();
                    }
                    paths.push(("DXF Polyline".to_string(), bez));
                }
            }
            "CIRCLE" => {
                if let (Some(cx), Some(cy), Some(r)) = (get_f64(10), get_f64(20), get_f64(40)) {
                    if r > 0.01 {
                        let steps = 48usize;
                        let mut bez = BezPath::new();
                        for s in 0..steps {
                            let a = (s as f64 / steps as f64) * std::f64::consts::TAU;
                            let p = Point::new(cx + a.cos() * r, page_height_mm - (cy + a.sin() * r));
                            if s == 0 {
                                bez.move_to(p);
                            } else {
                                bez.line_to(p);
                            }
                        }
                        bez.close_path();
                        paths.push(("DXF Circle".to_string(), bez));
                    }
                }
            }
            "ARC" => {
                if let (Some(cx), Some(cy), Some(r), Some(a0), Some(a1)) =
                    (get_f64(10), get_f64(20), get_f64(40), get_f64(50), get_f64(51))
                {
                    if r > 0.01 {
                        let mut sweep = a1 - a0;
                        if sweep <= 0.0 {
                            sweep += 360.0;
                        }
                        let steps = ((sweep / 6.0).ceil() as usize).clamp(4, 72);
                        let mut bez = BezPath::new();
                        for s in 0..=steps {
                            let a = (a0 + sweep * (s as f64 / steps as f64)).to_radians();
                            let p = Point::new(cx + a.cos() * r, page_height_mm - (cy + a.sin() * r));
                            if s == 0 {
                                bez.move_to(p);
                            } else {
                                bez.line_to(p);
                            }
                        }
                        paths.push(("DXF Arc".to_string(), bez));
                    }
                }
            }
            _ => {}
        }
    }

    if paths.is_empty() {
        return Err("No supported DXF vector entities found (LINE, LWPOLYLINE, POLYLINE, CIRCLE, ARC).".to_string());
    }

    let mut objects = Vec::with_capacity(paths.len());
    for (name, mut bez) in paths {
        let b = bez.bounding_box();
        let cx = (b.x0 + b.x1) * 0.5;
        let cy = (b.y0 + b.y1) * 0.5;
        bez.apply_affine(Affine::translate((-cx, -cy)));
        let vp = VectorPath::from_kurbo(&bez);
        let mut obj = VectorObject::new(name, ShapeKind::Path(vp), cx, cy);
        obj.style.fill = None;
        obj.style.stroke = Some(StrokeStyle::solid(Color::BLACK, 0.25));
        objects.push(obj);
    }
    Ok(objects)
}

/// Exports the active page of `doc` as an Encapsulated PostScript (`.eps`) string
/// compatible with print shops, screen-printing rippers, and legacy vector workflows.
pub fn export_eps(doc: &Document, fonts: &FontEngine) -> String {
    let page = doc.active_page();
    let w_pt = (page.width_mm * MM_TO_PT as f64).round() as i32;
    let h_pt = (page.height_mm * MM_TO_PT as f64).round() as i32;
    let page_h = page.height_mm;
    let mut out = String::new();
    let _ = writeln!(out, "%!PS-Adobe-3.0 EPSF-3.0");
    let _ = writeln!(out, "%%Title: {}", doc.name);
    let _ = writeln!(out, "%%Creator: Vector Dekorin");
    let _ = writeln!(out, "%%BoundingBox: 0 0 {} {}", w_pt, h_pt);
    let _ = writeln!(out, "%%HiResBoundingBox: 0 0 {:.2} {:.2}", page.width_mm * MM_TO_PT as f64, page.height_mm * MM_TO_PT as f64);
    let _ = writeln!(out, "%%LanguageLevel: 3");
    let _ = writeln!(out, "%%EndComments");

    if let Some(bg) = page.background {
        let _ = writeln!(
            out,
            "{:.4} {:.4} {:.4} setrgbcolor\n0 0 {:.2} {:.2} rectfill",
            bg.r as f32 / 255.0,
            bg.g as f32 / 255.0,
            bg.b as f32 / 255.0,
            page.width_mm * MM_TO_PT as f64,
            page.height_mm * MM_TO_PT as f64
        );
    }

    fn emit_eps_obj(
        obj: &VectorObject,
        parent_aff: Affine,
        page_h: f64,
        fonts: &FontEngine,
        out: &mut String,
    ) {
        if !obj.visible {
            return;
        }
        let aff = parent_aff * obj.affine();
        if let ShapeKind::Group(ref children) = obj.shape {
            for c in children {
                emit_eps_obj(c, aff, page_h, fonts, out);
            }
            return;
        }
        if matches!(obj.shape, ShapeKind::Bitmap(_)) {
            return;
        }
        let mut path = match &obj.shape {
            ShapeKind::Text(td) => fonts.text_to_local_path(td),
            _ => obj.shape.to_local_path(),
        };
        path.apply_affine(aff);

        let to_ps = |p: Point| -> (f64, f64) {
            (p.x * MM_TO_PT as f64, (page_h - p.y) * MM_TO_PT as f64)
        };
        let emit_path = |out: &mut String, p: &BezPath| {
            let _ = writeln!(out, "newpath");
            for el in p.elements() {
                match *el {
                    PathEl::MoveTo(pt) => {
                        let (x, y) = to_ps(pt);
                        let _ = writeln!(out, "{:.3} {:.3} moveto", x, y);
                    }
                    PathEl::LineTo(pt) => {
                        let (x, y) = to_ps(pt);
                        let _ = writeln!(out, "{:.3} {:.3} lineto", x, y);
                    }
                    PathEl::QuadTo(c, pt) => {
                        let (cx, cy) = to_ps(c);
                        let (px, py) = to_ps(pt);
                        let _ = writeln!(out, "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} curveto", cx, cy, cx, cy, px, py);
                    }
                    PathEl::CurveTo(c1, c2, pt) => {
                        let (x1, y1) = to_ps(c1);
                        let (x2, y2) = to_ps(c2);
                        let (px, py) = to_ps(pt);
                        let _ = writeln!(out, "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} curveto", x1, y1, x2, y2, px, py);
                    }
                    PathEl::ClosePath => {
                        let _ = writeln!(out, "closepath");
                    }
                }
            }
        };

        let fill_color = obj.style.fill.as_ref().map(|f| match f {
            FillStyle::Solid(c) => *c,
            FillStyle::Fountain(ff) => ff.start_color,
            FillStyle::Pattern(pat) => pat.background,
            FillStyle::Mesh(m) => m.sample(0.5, 0.5),
        });
        let stroke_opt = obj.style.stroke.as_ref().filter(|s| s.width_mm > 0.0);

        if let Some(fc) = fill_color {
            let (c, m, y, k) = fc.to_cmyk();
            let _ = writeln!(out, "{:.4} {:.4} {:.4} {:.4} setcmykcolor", c, m, y, k);
            emit_path(out, &path);
            let _ = writeln!(out, "eofill");
        }
        if let Some(st) = stroke_opt {
            let (c, m, y, k) = st.color.to_cmyk();
            let _ = writeln!(out, "{:.4} {:.4} {:.4} {:.4} setcmykcolor", c, m, y, k);
            let _ = writeln!(out, "{:.3} setlinewidth", st.width_mm * MM_TO_PT as f64);
            let cap_id = match st.cap {
                LineCap::Butt => 0,
                LineCap::Round => 1,
                LineCap::Square => 2,
            };
            let join_id = match st.join {
                LineJoin::Miter => 0,
                LineJoin::Round => 1,
                LineJoin::Bevel => 2,
            };
            let _ = writeln!(out, "{} setlinecap {} setlinejoin", cap_id, join_id);
            if !st.dash_pattern.is_empty() {
                let d: Vec<String> = st
                    .dash_pattern
                    .iter()
                    .map(|v| format!("{:.2}", v * MM_TO_PT as f64))
                    .collect();
                let _ = writeln!(out, "[{}] 0 setdash", d.join(" "));
            } else {
                let _ = writeln!(out, "[] 0 setdash");
            }
            emit_path(out, &path);
            let _ = writeln!(out, "stroke");
        }
    }

    for obj in doc.all_objects_iter() {
        emit_eps_obj(obj, Affine::IDENTITY, page_h, fonts, &mut out);
    }

    out.push_str("%%EOF\n");
    out
}
