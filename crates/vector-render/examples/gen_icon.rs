use std::fs;
use std::path::Path;

use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode,
    Stroke, Transform,
};

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> tiny_skia::Path {
    let mut pb = PathBuilder::new();
    let r = r.min(w / 2.0).min(h / 2.0);
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish().unwrap()
}

fn main() {
    let size = 1024u32;
    let mut pixmap = Pixmap::new(size, size).unwrap();

    // 1. macOS squircle-like rounded background (dark slate gradient)
    let bg_path = rounded_rect(64.0, 64.0, 896.0, 896.0, 210.0);
    let mut bg_paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    bg_paint.shader = LinearGradient::new(
        Point::from_xy(64.0, 64.0),
        Point::from_xy(960.0, 960.0),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(44, 48, 58, 255)),
            GradientStop::new(1.0, Color::from_rgba8(22, 24, 30, 255)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    pixmap.fill_path(&bg_path, &bg_paint, FillRule::Winding, Transform::identity(), None);

    // Subtle green-cyan border ring
    let mut border_paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    border_paint.set_color_rgba8(76, 175, 80, 180);
    let border_stroke = Stroke {
        width: 14.0,
        ..Default::default()
    };
    pixmap.stroke_path(
        &bg_path,
        &border_paint,
        &border_stroke,
        Transform::identity(),
        None,
    );

    // 2. Stylized 'V' + Vector Pen Nib emblem (CorelDRAW-inspired green-to-cyan gradient)
    let mut nib_pb = PathBuilder::new();
    nib_pb.move_to(512.0, 190.0);
    nib_pb.line_to(770.0, 610.0);
    nib_pb.line_to(620.0, 825.0);
    nib_pb.line_to(404.0, 825.0);
    nib_pb.line_to(254.0, 610.0);
    nib_pb.close();
    let nib_path = nib_pb.finish().unwrap();

    let mut nib_paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    nib_paint.shader = LinearGradient::new(
        Point::from_xy(254.0, 190.0),
        Point::from_xy(770.0, 825.0),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(102, 187, 106, 255)),
            GradientStop::new(0.55, Color::from_rgba8(38, 166, 154, 255)),
            GradientStop::new(1.0, Color::from_rgba8(30, 136, 229, 255)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    pixmap.fill_path(&nib_path, &nib_paint, FillRule::Winding, Transform::identity(), None);

    // Nib center slit & breather hole
    let mut slit_pb = PathBuilder::new();
    slit_pb.move_to(512.0, 190.0);
    slit_pb.line_to(512.0, 515.0);
    let slit_path = slit_pb.finish().unwrap();
    let mut dark_paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    dark_paint.set_color_rgba8(24, 26, 32, 255);
    let slit_stroke = Stroke {
        width: 24.0,
        ..Default::default()
    };
    pixmap.stroke_path(&slit_path, &dark_paint, &slit_stroke, Transform::identity(), None);

    let hole = PathBuilder::from_circle(512.0, 540.0, 48.0).unwrap();
    pixmap.fill_path(&hole, &dark_paint, FillRule::Winding, Transform::identity(), None);

    // 3. Bézier handle bar across the top tip (signature vector graphics motif)
    let mut bar_pb = PathBuilder::new();
    bar_pb.move_to(240.0, 260.0);
    bar_pb.line_to(784.0, 260.0);
    let bar_path = bar_pb.finish().unwrap();
    let mut white_paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    white_paint.set_color_rgba8(240, 244, 250, 230);
    let bar_stroke = Stroke {
        width: 14.0,
        ..Default::default()
    };
    pixmap.stroke_path(&bar_path, &white_paint, &bar_stroke, Transform::identity(), None);

    for cx in [240.0, 784.0] {
        let dot = PathBuilder::from_circle(cx, 260.0, 32.0).unwrap();
        pixmap.fill_path(&dot, &white_paint, FillRule::Winding, Transform::identity(), None);
    }
    let top_node = rounded_rect(476.0, 224.0, 72.0, 72.0, 10.0);
    pixmap.fill_path(&top_node, &white_paint, FillRule::Winding, Transform::identity(), None);

    let assets_dir = Path::new("assets");
    fs::create_dir_all(assets_dir).unwrap();

    // Save 1024x1024 PNG
    let img = image::RgbaImage::from_raw(size, size, pixmap.data().to_vec()).unwrap();
    let dyn_img = image::DynamicImage::ImageRgba8(img);
    dyn_img
        .save_with_format(assets_dir.join("icon.png"), image::ImageFormat::Png)
        .unwrap();

    // Save 256x256 ICO for Windows .exe
    let ico_img = dyn_img.resize(256, 256, image::imageops::FilterType::Lanczos3);
    ico_img
        .save_with_format(assets_dir.join("icon.ico"), image::ImageFormat::Ico)
        .unwrap();

    println!("Generated assets/icon.png and assets/icon.ico");
}
