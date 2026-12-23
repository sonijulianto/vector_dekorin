use egui::{Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

use crate::tools::ToolKind;

/// Draws a CorelDRAW-style custom vector icon button in the left Toolbox.
/// When `has_flyout` is true, renders the tiny bottom-right triangle indicator.
pub fn toolbox_icon_button(
    ui: &mut Ui,
    tool: ToolKind,
    selected: bool,
    has_flyout: bool,
) -> Response {
    let size = Vec2::splat(32.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());

    let bg = if selected {
        Color32::from_rgb(46, 125, 50)
    } else if response.hovered() {
        Color32::from_rgb(66, 70, 80)
    } else {
        Color32::from_rgb(50, 52, 58)
    };
    let border = if selected {
        Color32::from_rgb(129, 199, 132)
    } else {
        Color32::from_rgb(70, 73, 82)
    };

    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, bg);
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, border));

    let icon_rect = rect.shrink(6.0);
    let fg = Color32::from_rgb(238, 240, 245);
    let accent = if selected {
        Color32::from_rgb(255, 241, 118)
    } else {
        Color32::from_rgb(102, 187, 106)
    };
    let blue = Color32::from_rgb(100, 181, 246);

    draw_tool_glyph(painter, icon_rect, tool, fg, accent, blue);

    if has_flyout {
        let tri = vec![
            Pos2::new(rect.max.x - 7.0, rect.max.y - 2.0),
            Pos2::new(rect.max.x - 2.0, rect.max.y - 2.0),
            Pos2::new(rect.max.x - 2.0, rect.max.y - 7.0),
        ];
        painter.add(Shape::convex_polygon(
            tri,
            if selected {
                Color32::from_rgb(255, 241, 118)
            } else {
                Color32::from_rgb(210, 215, 224)
            },
            Stroke::NONE,
        ));
    }

    let tip = if has_flyout {
        format!("{}\n(Right-click or click corner for more tools)", tool.label())
    } else {
        tool.label().to_string()
    };
    response.on_hover_text(tip)
}

/// Draws a single row inside a Toolbox Flyout popup (mini vector icon + tool label).
pub fn flyout_tool_row(ui: &mut Ui, tool: ToolKind, selected: bool) -> Response {
    let size = Vec2::new(196.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());

    let bg = if selected {
        Color32::from_rgb(46, 125, 50)
    } else if response.hovered() {
        Color32::from_rgb(62, 66, 76)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, 3.0, bg);
    }

    let icon_rect = Rect::from_min_size(rect.min + Vec2::new(5.0, 4.0), Vec2::splat(20.0));
    let fg = Color32::from_rgb(238, 240, 245);
    let accent = if selected {
        Color32::from_rgb(255, 241, 118)
    } else {
        Color32::from_rgb(102, 187, 106)
    };
    let blue = Color32::from_rgb(100, 181, 246);
    draw_tool_glyph(painter, icon_rect, tool, fg, accent, blue);

    painter.text(
        Pos2::new(rect.min.x + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        tool.label(),
        egui::FontId::proportional(11.5),
        fg,
    );

    response
}

fn draw_tool_glyph(
    painter: &egui::Painter,
    r: Rect,
    tool: ToolKind,
    fg: Color32,
    accent: Color32,
    blue: Color32,
) {
    let p = |u: f32, v: f32| -> Pos2 { Pos2::new(r.min.x + u * r.width(), r.min.y + v * r.height()) };
    let stroke = Stroke::new(1.5_f32, fg);

    match tool {
        ToolKind::Pick => {
            let pts = vec![
                p(0.18, 0.10),
                p(0.18, 0.84),
                p(0.38, 0.66),
                p(0.54, 0.92),
                p(0.66, 0.86),
                p(0.50, 0.60),
                p(0.78, 0.60),
            ];
            painter.add(Shape::convex_polygon(pts, fg, Stroke::new(0.8_f32, Color32::BLACK)));
        }
        ToolKind::Shape => {
            // Curve + editable Bézier node + mini pointer
            let curve = vec![p(0.10, 0.82), p(0.28, 0.45), p(0.60, 0.30), p(0.92, 0.25)];
            painter.add(Shape::line(curve, Stroke::new(1.5_f32, blue)));
            let node = Rect::from_center_size(p(0.52, 0.34), Vec2::splat(5.5));
            painter.rect_filled(node, 0.0, accent);
            painter.rect_stroke(node, 0.0, Stroke::new(1.0_f32, Color32::BLACK));
            let arrow = vec![p(0.16, 0.10), p(0.16, 0.46), p(0.42, 0.36)];
            painter.add(Shape::convex_polygon(arrow, fg, Stroke::NONE));
        }
        ToolKind::Smooth => {
            // Smooth brush circle gliding over a clean curved wave
            let wave = vec![p(0.10, 0.78), p(0.35, 0.42), p(0.65, 0.62), p(0.90, 0.28)];
            painter.add(Shape::line(wave, Stroke::new(1.8_f32, fg)));
            painter.circle_stroke(p(0.54, 0.50), r.width() * 0.28, Stroke::new(1.5_f32, accent));
        }
        ToolKind::Roughen => {
            // Jagged sawtooth edge + brush circle
            let jag = vec![
                p(0.08, 0.76),
                p(0.24, 0.48),
                p(0.38, 0.74),
                p(0.54, 0.38),
                p(0.68, 0.68),
                p(0.86, 0.30),
            ];
            painter.add(Shape::line(jag, Stroke::new(1.6_f32, accent)));
            painter.circle_stroke(p(0.50, 0.52), r.width() * 0.26, Stroke::new(1.3_f32, fg));
        }
        ToolKind::Crop => {
            // Classic overlapping crop brackets
            painter.line_segment([p(0.26, 0.08), p(0.26, 0.74)], stroke);
            painter.line_segment([p(0.26, 0.74), p(0.92, 0.74)], stroke);
            painter.line_segment([p(0.08, 0.26), p(0.74, 0.26)], Stroke::new(1.5_f32, accent));
            painter.line_segment([p(0.74, 0.26), p(0.74, 0.92)], Stroke::new(1.5_f32, accent));
        }
        ToolKind::Knife => {
            // Angled blade + handle slicing a cut line
            let blade = vec![p(0.14, 0.84), p(0.48, 0.42), p(0.60, 0.54), p(0.26, 0.86)];
            painter.add(Shape::convex_polygon(
                blade,
                Color32::from_rgb(215, 222, 232),
                Stroke::new(1.0_f32, fg),
            ));
            let handle = vec![p(0.48, 0.42), p(0.76, 0.14), p(0.88, 0.26), p(0.60, 0.54)];
            painter.add(Shape::convex_polygon(handle, accent, Stroke::new(1.0_f32, fg)));
            painter.line_segment(
                [p(0.10, 0.88), p(0.45, 0.88)],
                Stroke::new(1.3_f32, Color32::from_rgb(244, 67, 54)),
            );
        }
        ToolKind::VirtualSegmentDelete => {
            // Two intersecting curves with a red X on the deleted segment
            painter.line_segment([p(0.12, 0.72), p(0.88, 0.28)], Stroke::new(1.5_f32, fg));
            painter.line_segment([p(0.28, 0.14), p(0.72, 0.86)], Stroke::new(1.5_f32, blue));
            let red = Stroke::new(1.8_f32, Color32::from_rgb(244, 67, 54));
            painter.line_segment([p(0.58, 0.18), p(0.82, 0.42)], red);
            painter.line_segment([p(0.82, 0.18), p(0.58, 0.42)], red);
        }
        ToolKind::Eraser => {
            // Two-tone angled eraser block
            let top = vec![p(0.44, 0.20), p(0.84, 0.42), p(0.62, 0.72), p(0.22, 0.50)];
            painter.add(Shape::convex_polygon(
                top,
                Color32::from_rgb(240, 128, 150),
                Stroke::new(1.1_f32, fg),
            ));
            let bot = vec![p(0.22, 0.50), p(0.62, 0.72), p(0.48, 0.86), p(0.14, 0.68)];
            painter.add(Shape::convex_polygon(
                bot,
                Color32::from_rgb(220, 224, 232),
                Stroke::new(1.1_f32, fg),
            ));
        }
        ToolKind::SmartFill => {
            // Overlapping shapes with highlighted smart-filled center
            let r1 = Rect::from_min_max(p(0.10, 0.14), p(0.68, 0.72));
            let r2 = Rect::from_min_max(p(0.32, 0.28), p(0.90, 0.86));
            let inter = Rect::from_min_max(p(0.32, 0.28), p(0.68, 0.72));
            painter.rect_filled(inter, 1.0, accent);
            painter.rect_stroke(r1, 1.0, stroke);
            painter.rect_stroke(r2, 1.0, Stroke::new(1.4_f32, blue));
        }
        ToolKind::Zoom => {
            let c = p(0.42, 0.42);
            let rad = r.width() * 0.30;
            painter.circle_stroke(c, rad, stroke);
            painter.line_segment([p(0.64, 0.64), p(0.90, 0.90)], Stroke::new(2.2_f32, fg));
            // Tiny '+' inside lens
            painter.line_segment([p(0.30, 0.42), p(0.54, 0.42)], Stroke::new(1.2_f32, accent));
            painter.line_segment([p(0.42, 0.30), p(0.42, 0.54)], Stroke::new(1.2_f32, accent));
        }
        ToolKind::Freehand => {
            let pts = vec![
                p(0.08, 0.78),
                p(0.26, 0.22),
                p(0.50, 0.50),
                p(0.74, 0.78),
                p(0.92, 0.22),
            ];
            painter.add(Shape::line(pts, stroke));
            painter.circle_filled(p(0.08, 0.78), 2.2, accent);
            painter.circle_filled(p(0.92, 0.22), 2.2, accent);
        }
        ToolKind::TwoPointLine => {
            painter.line_segment([p(0.14, 0.84), p(0.86, 0.16)], Stroke::new(1.8_f32, fg));
            painter.rect_filled(Rect::from_center_size(p(0.14, 0.84), Vec2::splat(4.5)), 0.0, accent);
            painter.rect_filled(Rect::from_center_size(p(0.86, 0.16), Vec2::splat(4.5)), 0.0, accent);
        }
        ToolKind::BSpline => {
            // Smooth S-curve with floating control-point diamond
            let pts = vec![p(0.12, 0.82), p(0.32, 0.42), p(0.68, 0.58), p(0.88, 0.18)];
            painter.add(Shape::line(pts, Stroke::new(1.8_f32, fg)));
            painter.line_segment([p(0.12, 0.82), p(0.32, 0.18)], Stroke::new(0.9_f32, blue));
            painter.line_segment([p(0.32, 0.18), p(0.88, 0.18)], Stroke::new(0.9_f32, blue));
            painter.circle_filled(p(0.32, 0.18), 2.3, accent);
        }
        ToolKind::CalligraphicPen => {
            // Classic tilted calligraphy nib + thick-to-thin ink swoosh
            let nib = vec![p(0.56, 0.10), p(0.88, 0.28), p(0.46, 0.72), p(0.28, 0.62)];
            painter.add(Shape::convex_polygon(nib, fg, Stroke::new(1.0_f32, Color32::BLACK)));
            painter.line_segment(
                [p(0.36, 0.67), p(0.64, 0.34)],
                Stroke::new(1.1_f32, Color32::BLACK),
            );
            let ink = vec![p(0.10, 0.88), p(0.32, 0.72), p(0.62, 0.82), p(0.88, 0.70)];
            painter.add(Shape::line(ink, Stroke::new(2.4_f32, accent)));
        }
        ToolKind::Pen => {
            // Fountain pen nib
            let nib = vec![p(0.15, 0.15), p(0.75, 0.35), p(0.88, 0.72), p(0.72, 0.88), p(0.35, 0.75)];
            painter.add(Shape::closed_line(nib, stroke));
            painter.line_segment([p(0.15, 0.15), p(0.52, 0.52)], Stroke::new(1.2_f32, fg));
            painter.circle_filled(p(0.55, 0.55), 2.2, accent);
        }
        ToolKind::Rectangle => {
            let rr = Rect::from_min_max(p(0.10, 0.20), p(0.90, 0.80));
            painter.rect_stroke(rr, 1.0, stroke);
            painter.rect_filled(Rect::from_center_size(p(0.90, 0.80), Vec2::splat(4.0)), 0.0, accent);
        }
        ToolKind::Ellipse => {
            let c = p(0.50, 0.50);
            let rx = r.width() * 0.42;
            let ry = r.height() * 0.32;
            let pts: Vec<Pos2> = (0..=28)
                .map(|i| {
                    let a = (i as f32 / 28.0) * std::f32::consts::TAU;
                    Pos2::new(c.x + a.cos() * rx, c.y + a.sin() * ry)
                })
                .collect();
            painter.add(Shape::line(pts, stroke));
            painter.circle_filled(p(0.84, 0.68), 2.2, accent);
        }
        ToolKind::Polygon => {
            let c = p(0.50, 0.52);
            let rad = r.width() * 0.42;
            let pts: Vec<Pos2> = (0..5)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2
                        + (i as f32 / 5.0) * std::f32::consts::TAU;
                    Pos2::new(c.x + a.cos() * rad, c.y + a.sin() * rad)
                })
                .collect();
            painter.add(Shape::closed_line(pts, stroke));
        }
        ToolKind::Spiral => {
            let c = p(0.50, 0.50);
            let max_r = r.width() * 0.44;
            let steps = 42;
            let revs = 2.6_f32;
            let pts: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let t = i as f32 / steps as f32;
                    let a = t * revs * std::f32::consts::TAU;
                    let rad = t * max_r;
                    Pos2::new(c.x + a.cos() * rad, c.y + a.sin() * rad)
                })
                .collect();
            painter.add(Shape::line(pts, stroke));
            painter.circle_filled(c, 1.8, accent);
        }
        ToolKind::CommonShape => {
            let arrow = vec![
                p(0.10, 0.34),
                p(0.54, 0.34),
                p(0.54, 0.14),
                p(0.92, 0.50),
                p(0.54, 0.86),
                p(0.54, 0.66),
                p(0.10, 0.66),
            ];
            painter.add(Shape::closed_line(arrow, stroke));
            painter.circle_filled(p(0.88, 0.50), 2.0, accent);
        }
        ToolKind::Text => {
            // Bold vector 'A'
            painter.line_segment([p(0.16, 0.86), p(0.50, 0.12)], Stroke::new(2.0_f32, fg));
            painter.line_segment([p(0.50, 0.12), p(0.84, 0.86)], Stroke::new(2.0_f32, fg));
            painter.line_segment([p(0.28, 0.62), p(0.72, 0.62)], Stroke::new(1.8_f32, accent));
        }
        ToolKind::Table => {
            let outer = Rect::from_min_max(p(0.10, 0.14), p(0.90, 0.86));
            let header = Rect::from_min_max(p(0.10, 0.14), p(0.90, 0.38));
            painter.rect_filled(header, 0.0, Color32::from_rgba_unmultiplied(76, 175, 80, 120));
            painter.rect_stroke(outer, 0.0, Stroke::new(1.3_f32, fg));
            let g = Stroke::new(1.0_f32, fg);
            painter.line_segment([p(0.10, 0.38), p(0.90, 0.38)], g);
            painter.line_segment([p(0.10, 0.62), p(0.90, 0.62)], g);
            painter.line_segment([p(0.37, 0.14), p(0.37, 0.86)], g);
            painter.line_segment([p(0.63, 0.14), p(0.63, 0.86)], g);
        }
        ToolKind::Dimension => {
            // Double-headed dimension line + perpendicular witness ticks
            let s = Stroke::new(1.4_f32, fg);
            painter.line_segment([p(0.14, 0.24), p(0.14, 0.76)], s);
            painter.line_segment([p(0.86, 0.24), p(0.86, 0.76)], s);
            painter.line_segment([p(0.14, 0.50), p(0.86, 0.50)], Stroke::new(1.5_f32, accent));
            // Left & right arrowheads
            painter.line_segment([p(0.14, 0.50), p(0.28, 0.38)], Stroke::new(1.4_f32, accent));
            painter.line_segment([p(0.14, 0.50), p(0.28, 0.62)], Stroke::new(1.4_f32, accent));
            painter.line_segment([p(0.86, 0.50), p(0.72, 0.38)], Stroke::new(1.4_f32, accent));
            painter.line_segment([p(0.86, 0.50), p(0.72, 0.62)], Stroke::new(1.4_f32, accent));
        }
        ToolKind::Connector => {
            // Right-angle elbow connector linking two boxes with an arrow
            let b1 = Rect::from_min_max(p(0.08, 0.14), p(0.34, 0.40));
            let b2 = Rect::from_min_max(p(0.66, 0.60), p(0.92, 0.86));
            painter.rect_stroke(b1, 1.0, Stroke::new(1.2_f32, fg));
            painter.rect_stroke(b2, 1.0, Stroke::new(1.2_f32, fg));
            let elbow = vec![p(0.34, 0.27), p(0.50, 0.27), p(0.50, 0.73), p(0.66, 0.73)];
            painter.add(Shape::line(elbow, Stroke::new(1.6_f32, accent)));
            painter.circle_filled(p(0.64, 0.73), 2.0, accent);
        }
        ToolKind::Contour => {
            let outer = Rect::from_min_max(p(0.08, 0.08), p(0.92, 0.92));
            let mid = Rect::from_min_max(p(0.24, 0.24), p(0.76, 0.76));
            let inner = Rect::from_min_max(p(0.40, 0.40), p(0.60, 0.60));
            painter.rect_stroke(outer, 2.0, Stroke::new(1.3_f32, accent));
            painter.rect_stroke(mid, 1.5, Stroke::new(1.3_f32, blue));
            painter.rect_filled(inner, 1.0, fg);
        }
        ToolKind::DropShadow => {
            // Offset dark shadow behind a bright front square
            let sh = Rect::from_min_max(p(0.32, 0.34), p(0.90, 0.90));
            let fg_box = Rect::from_min_max(p(0.10, 0.10), p(0.68, 0.68));
            painter.rect_filled(sh, 2.0, Color32::from_rgba_unmultiplied(15, 18, 24, 210));
            painter.rect_stroke(sh, 2.0, Stroke::new(1.1_f32, accent));
            painter.rect_filled(fg_box, 1.5, fg);
        }
        ToolKind::Envelope => {
            // A warped 4-node frame with movable envelope handles.
            let frame = vec![p(0.14, 0.22), p(0.68, 0.08), p(0.90, 0.72), p(0.36, 0.90)];
            painter.add(Shape::convex_polygon(
                frame.clone(),
                Color32::TRANSPARENT,
                Stroke::new(1.5_f32, blue),
            ));
            let inner = vec![p(0.36, 0.38), p(0.62, 0.30), p(0.70, 0.62), p(0.46, 0.72)];
            painter.add(Shape::convex_polygon(
                inner,
                Color32::TRANSPARENT,
                Stroke::new(1.0_f32, accent),
            ));
            for q in frame {
                let sq = Rect::from_center_size(q, Vec2::splat(5.0));
                painter.rect_filled(sq, 0.0, Color32::WHITE);
                painter.rect_stroke(sq, 0.0, Stroke::new(1.0_f32, Color32::BLACK));
            }
        }
        ToolKind::InteractiveFill => {
            let box_r = Rect::from_min_max(p(0.12, 0.12), p(0.88, 0.88));
            painter.rect_filled(
                Rect::from_min_max(p(0.12, 0.12), p(0.50, 0.88)),
                1.0,
                blue,
            );
            painter.rect_filled(
                Rect::from_min_max(p(0.50, 0.12), p(0.88, 0.88)),
                1.0,
                Color32::from_rgb(200, 210, 225),
            );
            painter.rect_stroke(box_r, 1.0, Stroke::new(1.2_f32, fg));
            // Gradient handle line
            painter.line_segment([p(0.22, 0.76), p(0.78, 0.24)], Stroke::new(1.5_f32, Color32::BLACK));
            painter.rect_filled(Rect::from_center_size(p(0.22, 0.76), Vec2::splat(4.5)), 0.0, accent);
            painter.rect_filled(Rect::from_center_size(p(0.78, 0.24), Vec2::splat(4.5)), 0.0, Color32::WHITE);
        }
        ToolKind::Transparency => {
            // Classic CorelDRAW checkerboard fade square
            let box_r = Rect::from_min_max(p(0.12, 0.12), p(0.88, 0.88));
            let cell = 0.76 / 4.0;
            for r in 0..4 {
                for c in 0..4 {
                    let x0 = 0.12 + c as f32 * cell;
                    let y0 = 0.12 + r as f32 * cell;
                    let cr = Rect::from_min_max(p(x0, y0), p(x0 + cell, y0 + cell));
                    let dark = (r + c) % 2 == 0;
                    let alpha = ((1.0 - (c as f32 / 3.5)) * 210.0 + 40.0) as u8;
                    let col = if dark {
                        Color32::from_rgba_unmultiplied(230, 234, 242, alpha)
                    } else {
                        Color32::from_rgba_unmultiplied(80, 86, 98, alpha)
                    };
                    painter.rect_filled(cr, 0.0, col);
                }
            }
            painter.rect_stroke(box_r, 1.0, Stroke::new(1.2_f32, fg));
        }
        ToolKind::Eyedropper => {
            // Angled pipette tube + bulb + droplet
            painter.line_segment([p(0.24, 0.76), p(0.66, 0.34)], Stroke::new(3.0_f32, fg));
            painter.line_segment([p(0.58, 0.26), p(0.74, 0.42)], Stroke::new(2.0_f32, accent));
            painter.circle_filled(p(0.76, 0.24), 4.0, blue);
            painter.circle_filled(p(0.16, 0.86), 2.5, accent);
        }
        ToolKind::AttributesEyedropper => {
            // Pipette + mini attribute swatch stack
            painter.line_segment([p(0.20, 0.78), p(0.58, 0.40)], Stroke::new(2.8_f32, fg));
            painter.circle_filled(p(0.68, 0.30), 3.6, accent);
            painter.rect_filled(Rect::from_min_max(p(0.56, 0.62), p(0.90, 0.74)), 1.0, blue);
            painter.rect_filled(Rect::from_min_max(p(0.56, 0.78), p(0.90, 0.90)), 1.0, accent);
        }
    }
}
