//! Generates the "Mobil Dekorin GT" illustration as a native .vdek document
//! plus a PNG preview. Run with:
//!     cargo run -p vector-render --example car

use std::f64::consts::PI;
use std::fs;
use std::path::PathBuf;

use kurbo::{Affine, BezPath, Point};
use vector_core::{
    Color, ColorStop, CornerStyle, Document, FillStyle, FontEngine, FountainFill, FountainKind,
    Layer, LineCap, LineJoin, ShapeKind, StrokeStyle, Style, TextAlign, TextData, VectorObject,
    VectorPath,
};

fn col(hex: u32) -> Color {
    Color::rgb(((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8)
}

fn rgba(hex: u32, a: u8) -> Color {
    let c = col(hex);
    Color::rgba(c.r, c.g, c.b, a)
}

fn linear(angle_deg: f64, stops: &[(f32, Color)]) -> FillStyle {
    let cs: Vec<ColorStop> = stops
        .iter()
        .map(|(offset, color)| ColorStop { offset: *offset, color: *color })
        .collect();
    FillStyle::Fountain(FountainFill {
        kind: FountainKind::Linear,
        start_color: cs[0].color,
        end_color: cs[cs.len() - 1].color,
        angle_deg,
        start_pt: None,
        end_pt: None,
        stops: cs,
    })
}

fn radial(stops: &[(f32, Color)]) -> FillStyle {
    let cs: Vec<ColorStop> = stops
        .iter()
        .map(|(offset, color)| ColorStop { offset: *offset, color: *color })
        .collect();
    FillStyle::Fountain(FountainFill {
        kind: FountainKind::Radial,
        start_color: cs[0].color,
        end_color: cs[cs.len() - 1].color,
        angle_deg: 0.0,
        start_pt: None,
        end_pt: None,
        stops: cs,
    })
}

fn stroke_style(color: Color, width: f64) -> StrokeStyle {
    let mut s = StrokeStyle::solid(color, width);
    s.cap = LineCap::Round;
    s.join = LineJoin::Round;
    s
}

fn styled(mut o: VectorObject, fill: Option<FillStyle>, stroke: Option<StrokeStyle>) -> VectorObject {
    o.style = Style {
        fill,
        stroke,
        opacity: 1.0,
        shadow: None,
        transparency: None,
    };
    o
}

fn ellipse(name: &str, cx: f64, cy: f64, w: f64, h: f64) -> VectorObject {
    VectorObject::new(name, ShapeKind::ellipse(w, h), cx, cy)
}

fn rounded(name: &str, cx: f64, cy: f64, w: f64, h: f64, r: f64) -> VectorObject {
    VectorObject::new(
        name,
        ShapeKind::Rectangle {
            width: w,
            height: h,
            corner_radius: r,
            corner_style: CornerStyle::Round,
        },
        cx,
        cy,
    )
}

fn path_obj(name: &str, build: impl FnOnce(&mut BezPath)) -> VectorObject {
    let mut b = BezPath::new();
    build(&mut b);
    let vp = VectorPath::from_kurbo(&b);
    VectorObject::new(name, ShapeKind::Path(vp), 0.0, 0.0)
}

fn rotate_about(o: &mut VectorObject, cx: f64, cy: f64, deg: f64) {
    let rot = Affine::translate((cx, cy))
        * Affine::rotate(deg.to_radians())
        * Affine::translate((-cx, -cy));
    o.set_affine(rot * o.affine());
}

fn sparkle(name: &str, cx: f64, cy: f64, r: f64) -> VectorObject {
    let mut b = BezPath::new();
    for i in 0..8 {
        let a = -PI / 2.0 + i as f64 * PI / 4.0;
        let rr = if i % 2 == 0 { r } else { r * 0.26 };
        let p = Point::new(cx + a.cos() * rr, cy + a.sin() * rr);
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    b.close_path();
    styled(
        VectorObject::new(name, ShapeKind::Path(VectorPath::from_kurbo(&b)), 0.0, 0.0),
        Some(FillStyle::Solid(col(0xFFE8A5))),
        None,
    )
}

fn text_at_left(
    fonts: &FontEngine,
    content: &str,
    size_mm: f64,
    bold: bool,
    color: Color,
    tracking: f64,
    left_mm: f64,
    top_mm: f64,
) -> VectorObject {
    let td = TextData {
        content: content.to_string(),
        font_family: fonts.default_family(),
        font_size_mm: size_mm,
        bold,
        italic: false,
        align: TextAlign::Left,
        line_height: 1.15,
        letter_spacing_mm: tracking,
        frame_width_mm: None,
        on_path: None,
    };
    let mut o = VectorObject::new(content, ShapeKind::Text(td), 0.0, 0.0);
    o.style = Style {
        fill: Some(FillStyle::Solid(color)),
        stroke: None,
        opacity: 1.0,
        shadow: None,
        transparency: None,
    };
    let b = fonts.object_world_bounds(&o);
    o.translate(left_mm - b.x0, top_mm - b.y0);
    o
}

fn main() {
    let fonts = FontEngine::default();
    let mut doc = Document::new_with_size("Mobil Dekorin GT", 297.0, 210.0);
    doc.pages[0].name = "Mobil Dekorin GT".to_string();
    doc.pages[0].background = Some(col(0xF6F0E4));

    let mut backdrop: Vec<VectorObject> = Vec::new();
    let mut car: Vec<VectorObject> = Vec::new();
    let mut details: Vec<VectorObject> = Vec::new();
    let mut typo: Vec<VectorObject> = Vec::new();

    // ------------------------------------------------------------------
    // BACKDROP
    // ------------------------------------------------------------------
    // Sunset halo disc + fine outer ring (drawn first: everything else in the
    // composition sits in front of it).
    backdrop.push(styled(
        ellipse("Sunset Halo Ring", 187.0, 100.0, 138.0, 138.0),
        None,
        Some(stroke_style(rgba(0xE4B25B, 150), 0.9)),
    ));
    backdrop.push(styled(
        ellipse("Sunset Disc", 187.0, 100.0, 124.0, 124.0),
        Some(linear(
            112.0,
            &[
                (0.0, col(0xFFE6A0)),
                (0.5, col(0xFCC153)),
                (1.0, col(0xEF9A2E)),
            ],
        )),
        None,
    ));
    backdrop.push(styled(
        ellipse("Sunset Inner Glow", 166.0, 76.0, 48.0, 48.0),
        Some(FillStyle::Solid(rgba(0xFFF3C9, 42))),
        None,
    ));

    // Small sparkles.
    backdrop.push(sparkle("Sparkle Large", 241.0, 52.0, 5.2));
    backdrop.push(sparkle("Sparkle Small", 255.0, 67.0, 2.6));
    backdrop.push(sparkle("Sparkle Tiny", 224.0, 43.0, 2.1));

    // Motion accents behind the car.
    for (i, (cx, cy, w)) in [(32.5, 104.0, 19.0), (30.0, 112.0, 26.0), (33.0, 120.0, 21.0)]
        .into_iter()
        .enumerate()
    {
        backdrop.push(styled(
            rounded(&format!("Motion Line {}", i + 1), cx, cy, w, 2.2, 1.1),
            Some(FillStyle::Solid(rgba(0xF2B84F, 170))),
            None,
        ));
    }

    // Ground slab + soft shadows (in front of the sun disc).
    backdrop.push(styled(
        rounded("Ground Slab", 148.5, 166.0, 246.0, 7.5, 3.75),
        Some(FillStyle::Solid(col(0xE5D8C1))),
        None,
    ));
    backdrop.push(styled(
        ellipse("Ground Shadow", 149.0, 159.4, 203.0, 16.0),
        Some(FillStyle::Solid(rgba(0x182433, 44))),
        None,
    ));
    backdrop.push(styled(
        ellipse("Rear Contact Shadow", 87.0, 161.3, 49.0, 7.5),
        Some(FillStyle::Solid(rgba(0x111823, 58))),
        None,
    ));
    backdrop.push(styled(
        ellipse("Front Contact Shadow", 215.0, 161.3, 49.0, 7.5),
        Some(FillStyle::Solid(rgba(0x111823, 58))),
        None,
    ));

    // ------------------------------------------------------------------
    // CAR BODY
    // ------------------------------------------------------------------
    let body = path_obj("Car Body Silhouette", |b| {
        b.move_to(Point::new(51.0, 149.0));
        b.curve_to(
            Point::new(45.5, 148.0),
            Point::new(42.0, 143.0),
            Point::new(42.5, 136.5),
        );
        b.curve_to(
            Point::new(43.2, 125.5),
            Point::new(48.5, 114.5),
            Point::new(58.5, 107.0),
        );
        b.curve_to(
            Point::new(65.0, 102.5),
            Point::new(72.0, 100.0),
            Point::new(80.0, 94.0),
        );
        b.curve_to(
            Point::new(89.0, 86.5),
            Point::new(96.0, 81.5),
            Point::new(106.0, 79.2),
        );
        b.curve_to(
            Point::new(118.0, 76.3),
            Point::new(138.0, 75.5),
            Point::new(152.0, 76.2),
        );
        b.curve_to(
            Point::new(166.0, 77.0),
            Point::new(178.0, 81.0),
            Point::new(188.0, 87.0),
        );
        b.curve_to(
            Point::new(201.0, 95.5),
            Point::new(210.0, 106.0),
            Point::new(219.0, 112.8),
        );
        b.curve_to(
            Point::new(231.0, 115.5),
            Point::new(244.0, 116.8),
            Point::new(252.0, 122.0),
        );
        b.curve_to(
            Point::new(257.5, 126.0),
            Point::new(260.5, 134.0),
            Point::new(258.2, 141.5),
        );
        b.curve_to(
            Point::new(256.5, 147.0),
            Point::new(252.0, 150.0),
            Point::new(245.0, 150.5),
        );
        b.line_to(Point::new(51.0, 149.0));
        b.close_path();
    });
    car.push(styled(
        body,
        Some(linear(
            68.0,
            &[
                (0.0, col(0xFF947A)),
                (0.24, col(0xF96250)),
                (0.6, col(0xDB3C3D)),
                (1.0, col(0x9B2233)),
            ],
        )),
        Some(stroke_style(col(0x891D2B), 0.75)),
    ));

    // A curved gloss line that traces the lit top edge of the body.
    car.push(styled(
        path_obj("Roof Gloss", |b| {
            b.move_to(Point::new(60.0, 105.8));
            b.curve_to(
                Point::new(67.0, 101.0),
                Point::new(75.5, 96.5),
                Point::new(84.0, 91.0),
            );
            b.curve_to(
                Point::new(96.0, 83.0),
                Point::new(106.5, 79.8),
                Point::new(124.0, 78.3),
            );
            b.curve_to(
                Point::new(139.0, 76.8),
                Point::new(151.0, 77.0),
                Point::new(164.0, 78.8),
            );
            b.curve_to(
                Point::new(177.0, 81.5),
                Point::new(187.0, 87.5),
                Point::new(196.0, 94.0),
            );
            b.curve_to(
                Point::new(207.0, 101.8),
                Point::new(227.0, 113.7),
                Point::new(244.0, 117.8),
            );
        }),
        None,
        Some(stroke_style(rgba(0xFFE1D4, 125), 1.15)),
    ));

    // Lower-body shoulder shade.
    car.push(styled(
        path_obj("Lower Body Sheen", |b| {
            b.move_to(Point::new(60.0, 140.5));
            b.curve_to(
                Point::new(117.0, 143.8),
                Point::new(184.0, 143.5),
                Point::new(246.0, 139.0),
            );
        }),
        None,
        Some(stroke_style(rgba(0x7B1D2A, 80), 1.0)),
    ));

    // Rocker panel / side skirt.
    car.push(styled(
        rounded("Rocker Panel", 153.0, 146.5, 73.0, 4.3, 2.15),
        Some(FillStyle::Solid(col(0x8E2432))),
        None,
    ));

    // ------------------------------------------------------------------
    // GLASS + PILLAR
    // ------------------------------------------------------------------
    car.push(styled(
        path_obj("Main Glass House", |b| {
            b.move_to(Point::new(93.5, 99.5));
            b.curve_to(
                Point::new(95.0, 92.0),
                Point::new(100.0, 86.0),
                Point::new(108.0, 82.5),
            );
            b.curve_to(
                Point::new(119.0, 79.0),
                Point::new(134.0, 78.0),
                Point::new(147.0, 78.5),
            );
            b.curve_to(
                Point::new(158.0, 79.5),
                Point::new(168.0, 83.5),
                Point::new(176.0, 89.0),
            );
            b.curve_to(
                Point::new(183.0, 94.0),
                Point::new(188.0, 99.0),
                Point::new(195.0, 104.0),
            );
            b.curve_to(
                Point::new(180.0, 103.0),
                Point::new(160.0, 101.5),
                Point::new(140.0, 101.3),
            );
            b.curve_to(
                Point::new(117.0, 101.0),
                Point::new(103.0, 100.5),
                Point::new(93.5, 99.5),
            );
            b.close_path();
        }),
        Some(linear(
            95.0,
            &[
                (0.0, col(0x3B6478)),
                (0.42, col(0x1C3448)),
                (1.0, col(0x09141F)),
            ],
        )),
        Some(stroke_style(rgba(0x3A1A24, 220), 0.65)),
    ));

    // Glass reflections.
    car.push(styled(
        path_obj("Glass Reflection A", |b| {
            b.move_to(Point::new(102.0, 97.2));
            b.curve_to(
                Point::new(108.0, 90.5),
                Point::new(113.0, 85.5),
                Point::new(120.0, 81.9),
            );
            b.line_to(Point::new(128.0, 81.3));
            b.line_to(Point::new(112.0, 97.6));
            b.close_path();
        }),
        Some(FillStyle::Solid(rgba(0xDDF4FF, 56))),
        None,
    ));
    car.push(styled(
        path_obj("Glass Reflection B", |b| {
            b.move_to(Point::new(141.0, 96.2));
            b.line_to(Point::new(158.0, 81.0));
            b.line_to(Point::new(166.0, 82.3));
            b.line_to(Point::new(148.0, 97.4));
            b.close_path();
        }),
        Some(FillStyle::Solid(rgba(0xDDF4FF, 34))),
        None,
    ));

    // B-pillar.
    car.push(styled(
        path_obj("B Pillar", |b| {
            b.move_to(Point::new(135.8, 79.4));
            b.line_to(Point::new(144.6, 79.8));
            b.line_to(Point::new(138.8, 101.7));
            b.line_to(Point::new(131.6, 101.4));
            b.close_path();
        }),
        Some(linear(
            5.0,
            &[(0.0, col(0xB73A43)), (1.0, col(0x7B1B2B))],
        )),
        None,
    ));

    // ------------------------------------------------------------------
    // DOOR / PANEL DETAILS
    // ------------------------------------------------------------------
    car.push(styled(
        path_obj("Door Seam Rear", |b| {
            b.move_to(Point::new(131.8, 101.8));
            b.curve_to(
                Point::new(135.2, 116.0),
                Point::new(136.0, 133.0),
                Point::new(130.0, 148.4),
            );
        }),
        None,
        Some(stroke_style(rgba(0x7E1F2C, 130), 0.7)),
    ));
    car.push(styled(
        path_obj("Door Seam Front", |b| {
            b.move_to(Point::new(195.6, 104.5));
            b.curve_to(
                Point::new(201.0, 118.0),
                Point::new(203.2, 133.0),
                Point::new(198.7, 147.6),
            );
        }),
        None,
        Some(stroke_style(rgba(0x7E1F2C, 115), 0.7)),
    ));

    let mut handle = rounded("Door Handle", 167.0, 118.3, 12.0, 2.4, 1.2);
    rotate_about(&mut handle, 167.0, 118.3, -5.0);
    car.push(styled(
        handle,
        Some(FillStyle::Solid(rgba(0xFFE2D5, 225))),
        Some(stroke_style(rgba(0x8A2130, 90), 0.3)),
    ));

    // Charge port + small lightning bolt on the rear quarter.
    car.push(styled(
        ellipse("Charge Port Ring", 61.0, 121.5, 7.6, 7.6),
        Some(FillStyle::Solid(col(0x8B1F2E))),
        Some(stroke_style(rgba(0xFFD8C5, 120), 0.6)),
    ));
    car.push(styled(
        path_obj("Charge Bolt", |b| {
            b.move_to(Point::new(61.7, 118.6));
            b.line_to(Point::new(59.0, 121.9));
            b.line_to(Point::new(60.9, 121.9));
            b.line_to(Point::new(60.2, 124.5));
            b.line_to(Point::new(63.4, 120.8));
            b.line_to(Point::new(61.4, 120.8));
            b.close_path();
        }),
        Some(FillStyle::Solid(col(0xFFE08A))),
        None,
    ));

    // ------------------------------------------------------------------
    // LIGHTS & TRIMS
    // ------------------------------------------------------------------
    details.push(styled(
        ellipse("Headlight Glow", 245.5, 123.5, 28.0, 13.0),
        Some(FillStyle::Solid(rgba(0xFFF4B8, 66))),
        None,
    ));
    details.push(styled(
        path_obj("Headlight Blade", |b| {
            b.move_to(Point::new(235.0, 119.2));
            b.curve_to(
                Point::new(243.0, 119.4),
                Point::new(251.5, 122.8),
                Point::new(256.5, 128.8),
            );
            b.curve_to(
                Point::new(251.5, 128.6),
                Point::new(245.0, 126.4),
                Point::new(238.0, 122.2),
            );
            b.curve_to(
                Point::new(236.4, 121.2),
                Point::new(235.3, 120.4),
                Point::new(235.0, 119.2),
            );
            b.close_path();
        }),
        Some(linear(
            25.0,
            &[(0.0, col(0xFFFDE2)), (0.55, col(0xFFE69B)), (1.0, col(0xF8B93F))],
        )),
        Some(stroke_style(col(0x8D6B22), 0.45)),
    ));
    // Headlamp inner slit.
    details.push(styled(
        path_obj("Headlight Core", |b| {
            b.move_to(Point::new(239.5, 120.9));
            b.curve_to(
                Point::new(245.0, 121.4),
                Point::new(250.0, 123.6),
                Point::new(253.8, 127.0),
            );
        }),
        None,
        Some(stroke_style(rgba(0xFFFFFF, 230), 1.15)),
    ));

    // Rear lamp.
    car.push(styled(
        rounded("Tail Lamp", 46.1, 128.6, 4.0, 15.5, 2.0),
        Some(linear(
            90.0,
            &[(0.0, col(0xFF7C86)), (0.45, col(0xF63E55)), (1.0, col(0xB91F3C))],
        )),
        Some(stroke_style(rgba(0x6F1730, 200), 0.45)),
    ));
    details.push(styled(
        rounded("Tail Lamp Core", 45.8, 128.7, 1.25, 10.6, 0.625),
        Some(FillStyle::Solid(rgba(0xFFD8D4, 170))),
        None,
    ));

    // Front lower intake + rear diffuser.
    let mut intake = rounded("Front Lower Intake", 244.1, 142.9, 23.0, 3.7, 1.85);
    rotate_about(&mut intake, 244.1, 142.9, 8.0);
    details.push(styled(
        intake,
        Some(FillStyle::Solid(col(0x202833))),
        None,
    ));
    let mut fog = ellipse("Fog Lamp", 253.2, 139.6, 2.6, 2.6);
    rotate_about(&mut fog, 253.2, 139.6, 0.0);
    details.push(styled(
        fog,
        Some(FillStyle::Solid(col(0xFFE9A6))),
        None,
    ));
    details.push(styled(
        rounded("Rear Diffuser", 60.0, 146.4, 21.0, 3.2, 1.6),
        Some(FillStyle::Solid(col(0x252B36))),
        None,
    ));
    details.push(styled(
        rounded("Front Splitter", 248.0, 148.4, 19.0, 2.3, 1.15),
        Some(FillStyle::Solid(col(0x252B36))),
        None,
    ));

    // Side mirror (stalk + body).
    details.push(styled(
        path_obj("Mirror Stalk", |b| {
            b.move_to(Point::new(188.0, 104.0));
            b.curve_to(
                Point::new(190.0, 103.2),
                Point::new(192.0, 101.8),
                Point::new(193.5, 100.4),
            );
        }),
        None,
        Some(stroke_style(col(0x691722), 1.6)),
    ));
    let mut mirror = rounded("Side Mirror", 197.0, 100.2, 12.2, 5.7, 2.85);
    rotate_about(&mut mirror, 197.0, 100.2, -16.0);
    details.push(styled(
        mirror,
        Some(linear(
            90.0,
            &[(0.0, col(0xF56654)), (1.0, col(0xB42836))],
        )),
        Some(stroke_style(rgba(0x5E1A26, 160), 0.45)),
    ));
    let mut mirror_glint = rounded("Mirror Glint", 195.4, 99.0, 6.5, 1.0, 0.5);
    rotate_about(&mut mirror_glint, 197.0, 100.2, -16.0);
    details.push(styled(
        mirror_glint,
        Some(FillStyle::Solid(rgba(0xFFE8DB, 180))),
        None,
    ));

    // Rear-quarter GT decal.
    details.push(text_at_left(
        &fonts,
        "GT",
        5.3,
        true,
        rgba(0xFFE4D5, 235),
        0.35,
        103.5,
        113.2,
    ));
    details.push(text_at_left(
        &fonts,
        "DEKORIN",
        1.65,
        true,
        rgba(0xFFE4D5, 205),
        0.18,
        103.8,
        121.2,
    ));

    // ------------------------------------------------------------------
    // WHEELS
    // ------------------------------------------------------------------
    for (name, cx, cy) in [("Rear", 88.0_f64, 141.5_f64), ("Front", 215.0_f64, 141.5_f64)] {
        // Wheel arch (upper half disc).
        let r_a = 25.0_f64;
        let k = 0.552_284_749_8 * r_a;
        let arch = path_obj(&format!("{} Wheel Arch", name), |b| {
            b.move_to(Point::new(cx - r_a, cy));
            b.curve_to(
                Point::new(cx - r_a, cy - k),
                Point::new(cx - k, cy - r_a),
                Point::new(cx, cy - r_a),
            );
            b.curve_to(
                Point::new(cx + k, cy - r_a),
                Point::new(cx + r_a, cy - k),
                Point::new(cx + r_a, cy),
            );
            // Round the lower edge inwards so it tucks behind the tyre
            // instead of showing a flat horizontal "mud flap".
            b.curve_to(
                Point::new(cx + r_a, cy + 4.0),
                Point::new(cx + 18.5, cy + 15.0),
                Point::new(cx, cy + 17.0),
            );
            b.curve_to(
                Point::new(cx - 18.5, cy + 15.0),
                Point::new(cx - r_a, cy + 4.0),
                Point::new(cx - r_a, cy),
            );
            b.close_path();
        });
        car.push(styled(
            arch,
            Some(FillStyle::Solid(col(0x151B25))),
            Some(stroke_style(rgba(0x0D1219, 255), 0.8)),
        ));

        // Tyre.
        car.push(styled(
            ellipse(&format!("{} Tyre", name), cx, cy, 43.0, 43.0),
            Some(radial(&[
                (0.0, col(0x3D4858)),
                (0.55, col(0x1A212C)),
                (1.0, col(0x080B11)),
            ])),
            Some(stroke_style(rgba(0x05080D, 255), 0.6)),
        ));
        // Side-wall highlight.
        car.push(styled(
            ellipse(&format!("{} Tyre Highlight", name), cx, cy, 38.4, 38.4),
            None,
            Some(stroke_style(rgba(0xD5E4F5, 24), 0.7)),
        ));
        // Rim lip.
        car.push(styled(
            ellipse(&format!("{} Rim Lip", name), cx, cy, 29.4, 29.4),
            Some(linear(
                135.0,
                &[(0.0, col(0xF1F6FB)), (0.55, col(0xC2CEDA)), (1.0, col(0x7E8E9F))],
            )),
            Some(stroke_style(rgba(0x3F4B59, 220), 0.55)),
        ));
        // Dark rim well.
        car.push(styled(
            ellipse(&format!("{} Rim Well", name), cx, cy, 23.3, 23.3),
            Some(FillStyle::Solid(col(0x1A232F))),
            None,
        ));
        // Brake caliper peeking between the spokes.
        let mut caliper = rounded(&format!("{} Brake Caliper", name), cx, cy - 7.2, 3.1, 8.2, 1.4);
        rotate_about(&mut caliper, cx, cy, 28.0);
        car.push(styled(
            caliper,
            Some(FillStyle::Solid(col(0xF35B49))),
            None,
        ));
        // Five spokes.
        for i in 0..5 {
            let spoke_cx = cx;
            let spoke_cy = cy - 6.25;
            let mut spoke = rounded(
                &format!("{} Spoke {}", name, i + 1),
                spoke_cx,
                spoke_cy,
                3.7,
                10.5,
                1.85,
            );
            rotate_about(&mut spoke, cx, cy, i as f64 * 72.0);
            car.push(styled(
                spoke,
                Some(linear(
                    20.0,
                    &[(0.0, col(0xF6FAFD)), (1.0, col(0xAAB8C8))],
                )),
                Some(stroke_style(rgba(0x4B5868, 120), 0.3)),
            ));
        }
        // Hub cap.
        car.push(styled(
            ellipse(&format!("{} Hub Cap", name), cx, cy, 6.8, 6.8),
            Some(radial(&[
                (0.0, col(0xFFFDF4)),
                (0.7, col(0xBECBD8)),
                (1.0, col(0x687786)),
            ])),
            Some(stroke_style(rgba(0x2E3945, 160), 0.3)),
        ));
        car.push(styled(
            ellipse(&format!("{} Hub Dot", name), cx, cy, 2.2, 2.2),
            Some(FillStyle::Solid(col(0x334454))),
            None,
        ));
    }

    // ------------------------------------------------------------------
    // TYPOGRAPHY
    // ------------------------------------------------------------------
    typo.push(text_at_left(
        &fonts,
        "DEKORIN MOTORWORKS",
        2.55,
        true,
        col(0xD44936),
        0.6,
        26.0,
        16.5,
    ));
    typo.push(text_at_left(
        &fonts,
        "DEKORIN GT",
        14.5,
        true,
        col(0x1B2431),
        0.15,
        25.2,
        22.0,
    ));
    typo.push(styled(
        rounded("Title Accent", 33.5, 40.0, 16.0, 1.5, 0.75),
        Some(FillStyle::Solid(col(0xEA5C47))),
        None,
    ));
    typo.push(text_at_left(
        &fonts,
        "ELECTRIC GRAND TOURER",
        2.75,
        false,
        col(0x5F6B7A),
        0.48,
        45.5,
        39.0,
    ));

    // Top right meta block.
    let meta = text_at_left(
        &fonts,
        "STUDIO SHEET   /   01",
        2.45,
        true,
        col(0x1B2431),
        0.5,
        0.0,
        16.8,
    );
    typo.push(meta);
    // Position the meta block from its measured width (right aligned to 271 mm).
    let last = typo.last_mut().unwrap();
    let w = fonts.object_world_bounds(last).width();
    last.translate(271.0 - w, 0.0);

    // Footer.
    typo.push(styled(
        rounded("Footer Rule", 148.5, 193.8, 245.0, 0.45, 0.22),
        Some(FillStyle::Solid(rgba(0x8B7A65, 90))),
        None,
    ));
    typo.push(text_at_left(
        &fonts,
        "VECTOR ILLUSTRATION  ·  SIDE PROFILE",
        2.25,
        false,
        col(0x6B6358),
        0.45,
        26.0,
        197.1,
    ));
    let foot = text_at_left(
        &fonts,
        "DEKORIN.DESIGN  /  2026",
        2.25,
        true,
        col(0x3B3B3B),
        0.45,
        0.0,
        197.1,
    );
    typo.push(foot);
    let last = typo.last_mut().unwrap();
    let w = fonts.object_world_bounds(last).width();
    last.translate(271.0 - w, 0.0);

    // ------------------------------------------------------------------
    // ASSEMBLE DOCUMENT
    // ------------------------------------------------------------------
    let mut backdrop_layer = Layer::new("Backdrop");
    backdrop_layer.objects = backdrop;
    let mut car_layer = Layer::new("Car — Body & Wheels");
    car_layer.objects = car;
    let mut detail_layer = Layer::new("Details & Lighting");
    detail_layer.objects = details;
    let mut typo_layer = Layer::new("Typography");
    typo_layer.objects = typo;
    doc.pages[0].layers = vec![backdrop_layer, car_layer, detail_layer, typo_layer];
    doc.active_layer_index = 0;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf();
    let out_dir = root.join("designs");
    fs::create_dir_all(&out_dir).unwrap();
    let vdek_path = out_dir.join("mobil-dekorin.vdek");
    let png_path = out_dir.join("mobil-dekorin.png");

    let json = doc.to_vdek_json().unwrap();
    fs::write(&vdek_path, json).unwrap();
    let png = vector_render::export_png_bytes(&doc, &fonts, 300.0, false).unwrap();
    fs::write(&png_path, png).unwrap();

    let objects: usize = doc.pages[0].layers.iter().map(|l| l.objects.len()).sum();
    println!("wrote {} ({} objects)", vdek_path.display(), objects);
    println!("wrote {}", png_path.display());
}
