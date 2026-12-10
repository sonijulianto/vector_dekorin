use qrcode::{Color as QrColor, QrCode};

use crate::color::Color;
use crate::path::{Node, SubPath, VectorPath};
use crate::shape::{FillStyle, ShapeKind, VectorObject};

/// Generates a 100% vector QR Code (`ShapeKind::Path`, optionally grouped with a white quiet-zone background).
pub fn generate_qr_code_object(
    content: &str,
    size_mm: f64,
    fg_color: Color,
    include_bg: bool,
    cx: f64,
    cy: f64,
) -> Result<VectorObject, String> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err("QR Code text cannot be empty".to_string());
    }
    let code = QrCode::new(trimmed.as_bytes()).map_err(|e| format!("QR encode error: {}", e))?;
    let modules = code.width();
    let quiet = 2usize;
    let total_cells = modules + quiet * 2;
    let size = size_mm.clamp(10.0, 500.0);
    let cell = size / total_cells as f64;
    let half = size * 0.5;

    let mut subpaths: Vec<SubPath> = Vec::new();
    for y in 0..modules {
        let mut x = 0;
        while x < modules {
            if code[(x, y)] == QrColor::Dark {
                // Merge horizontally adjacent dark modules into a single wider rectangle for cleaner vector paths!
                let x_start = x;
                while x < modules && code[(x, y)] == QrColor::Dark {
                    x += 1;
                }
                let rx0 = -half + (x_start + quiet) as f64 * cell;
                let rx1 = -half + (x + quiet) as f64 * cell;
                let ry0 = -half + (y + quiet) as f64 * cell;
                let ry1 = ry0 + cell;
                subpaths.push(SubPath {
                    nodes: vec![
                        Node::corner(rx0, ry0),
                        Node::corner(rx1, ry0),
                        Node::corner(rx1, ry1),
                        Node::corner(rx0, ry1),
                    ],
                    closed: true,
                });
            } else {
                x += 1;
            }
        }
    }

    let mut qr_path = VectorObject::new(
        "QR Modules",
        ShapeKind::Path(VectorPath { subpaths }),
        0.0,
        0.0,
    );
    qr_path.style.fill = Some(FillStyle::Solid(fg_color));
    qr_path.style.stroke = None;

    if include_bg {
        let mut bg = VectorObject::new("QR Background", ShapeKind::rect(size, size), 0.0, 0.0);
        bg.style.fill = Some(FillStyle::Solid(Color::WHITE));
        bg.style.stroke = None;
        let mut group = VectorObject::new(
            format!("QR Code ({})", &trimmed.chars().take(18).collect::<String>()),
            ShapeKind::Group(vec![bg, qr_path]),
            cx,
            cy,
        );
        group.style.stroke = None;
        Ok(group)
    } else {
        qr_path.name = format!("QR Code ({})", &trimmed.chars().take(18).collect::<String>());
        qr_path.translate(cx, cy);
        Ok(qr_path)
    }
}

fn code39_pattern(ch: char) -> Option<&'static str> {
    // 9 elements per char: alternating Bar, Space, Bar, Space, Bar, Space, Bar, Space, Bar ('n'=narrow, 'w'=wide)
    match ch {
        '0' => Some("nnnwwnwnn"),
        '1' => Some("wnnwnnnnw"),
        '2' => Some("nnwwnnnnw"),
        '3' => Some("wnwwnnnnn"),
        '4' => Some("nnnwwnnnw"),
        '5' => Some("wnnwwnnnn"),
        '6' => Some("nnwwwnnnn"),
        '7' => Some("nnnwnnwnw"),
        '8' => Some("wnnwnnwnn"),
        '9' => Some("nnwwnnwnn"),
        'A' => Some("wnnnnwnnw"),
        'B' => Some("nnwnnwnnw"),
        'C' => Some("wnwnnwnnn"),
        'D' => Some("nnnnwwnnw"),
        'E' => Some("wnnnwwnnn"),
        'F' => Some("nnwnwwnnn"),
        'G' => Some("nnnnnwwnw"),
        'H' => Some("wnnnnwwnn"),
        'I' => Some("nnwnnwwnn"),
        'J' => Some("nnnnwwwnn"),
        'K' => Some("wnnnnnnww"),
        'L' => Some("nnwnnnnww"),
        'M' => Some("wnwnnnnwn"),
        'N' => Some("nnnnwnnww"),
        'O' => Some("wnnnwnnwn"),
        'P' => Some("nnwnwnnwn"),
        'Q' => Some("nnnnnnwww"),
        'R' => Some("wnnnnnwwn"),
        'S' => Some("nnwnnnwwn"),
        'T' => Some("nnnnwnwwn"),
        'U' => Some("wwnnnnnnw"),
        'V' => Some("nwwnnnnnw"),
        'W' => Some("wwwnnnnnn"),
        'X' => Some("nwnnwnnnw"),
        'Y' => Some("wwnnwnnnn"),
        'Z' => Some("nwwnwnnnn"),
        '-' => Some("nwnnnnwnw"),
        '.' => Some("wwnnnnwnn"),
        ' ' => Some("nwwnnnwnn"),
        '$' => Some("nwnwnwnnn"),
        '/' => Some("nwnwnnnwn"),
        '+' => Some("nwnnnwnwn"),
        '%' => Some("nnnwnwnwn"),
        '*' => Some("nwnnwnwnn"),
        _ => None,
    }
}

/// Generates a 100% vector Code-39 Barcode (`0-9 A-Z - . $ / + % SPACE`).
pub fn generate_barcode_object(
    content: &str,
    width_mm: f64,
    height_mm: f64,
    fg_color: Color,
    include_bg: bool,
    cx: f64,
    cy: f64,
) -> Result<VectorObject, String> {
    let upper = content.trim().to_uppercase();
    if upper.is_empty() {
        return Err("Barcode text cannot be empty".to_string());
    }
    let mut encoded = String::with_capacity(upper.len() + 2);
    encoded.push('*');
    for ch in upper.chars() {
        if code39_pattern(ch).is_some() && ch != '*' {
            encoded.push(ch);
        }
    }
    encoded.push('*');
    if encoded.len() <= 2 {
        return Err("No valid Code-39 characters (use A-Z, 0-9, -, ., space)".to_string());
    }

    // Wide bar = 2.5 units, narrow = 1.0 unit, inter-char gap = 1.0 unit, quiet zone = 4 units each side
    let wide = 2.5_f64;
    let quiet_units = 4.0_f64;
    let mut bars: Vec<(f64, f64)> = Vec::new();
    let mut cursor = quiet_units;

    for (ci, ch) in encoded.chars().enumerate() {
        if let Some(pat) = code39_pattern(ch) {
            for (i, sym) in pat.chars().enumerate() {
                let w = if sym == 'w' { wide } else { 1.0 };
                if i % 2 == 0 {
                    bars.push((cursor, cursor + w));
                }
                cursor += w;
            }
            if ci + 1 < encoded.len() {
                cursor += 1.0; // inter-character narrow space
            }
        }
    }
    let total_units = cursor + quiet_units;
    let w_mm = width_mm.clamp(15.0, 500.0);
    let h_mm = height_mm.clamp(8.0, 200.0);
    let unit_mm = w_mm / total_units;
    let half_w = w_mm * 0.5;
    let half_h = h_mm * 0.5;
    let pad_y = (h_mm * 0.1).min(3.0);

    let subpaths: Vec<SubPath> = bars
        .into_iter()
        .map(|(u0, u1)| {
            let x0 = -half_w + u0 * unit_mm;
            let x1 = -half_w + u1 * unit_mm;
            let y0 = -half_h + pad_y;
            let y1 = half_h - pad_y;
            SubPath {
                nodes: vec![
                    Node::corner(x0, y0),
                    Node::corner(x1, y0),
                    Node::corner(x1, y1),
                    Node::corner(x0, y1),
                ],
                closed: true,
            }
        })
        .collect();

    let mut bar_path = VectorObject::new(
        "Barcode Bars",
        ShapeKind::Path(VectorPath { subpaths }),
        0.0,
        0.0,
    );
    bar_path.style.fill = Some(FillStyle::Solid(fg_color));
    bar_path.style.stroke = None;

    if include_bg {
        let mut bg = VectorObject::new("Barcode Background", ShapeKind::rect(w_mm, h_mm), 0.0, 0.0);
        bg.style.fill = Some(FillStyle::Solid(Color::WHITE));
        bg.style.stroke = None;
        let mut group = VectorObject::new(
            format!("Barcode ({})", upper),
            ShapeKind::Group(vec![bg, bar_path]),
            cx,
            cy,
        );
        group.style.stroke = None;
        Ok(group)
    } else {
        bar_path.name = format!("Barcode ({})", upper);
        bar_path.translate(cx, cy);
        Ok(bar_path)
    }
}
