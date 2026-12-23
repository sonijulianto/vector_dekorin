pub mod arrange;
pub mod barcode;
pub mod color;
pub mod command;
pub mod document;
pub mod effects;
pub mod envelope;
pub mod io;
pub mod node_edit;
pub mod path;
pub mod print;
pub mod shape;
pub mod shaping;
pub mod text;

pub use arrange::{
    align_objects, analyze_document_preflight, apply_print_merge_to_document,
    apply_transform_repeat, build_imposition_sheet, build_selected_only_document,
    collect_document_colors, create_symmetry_group, distribute_objects, extract_powerclip,
    group_objects, hsl_to_rgb, mirror_objects, parse_csv_merge, powerclip_inside, reorder_object,
    replace_document_color, replace_document_text, rgb_to_hsl, shift_document_color_harmony,
    ungroup_object, AlignMode, CsvMergeData, DistributeMode, DocumentPreflightReport, OrderOp,
    SymmetryMode, TransformRepeatOp,
};
pub use barcode::{generate_barcode_object, generate_qr_code_object};
pub use color::{cmyk_palette, default_palette, parse_gpl_palette, Color};
pub use command::History;
pub use document::{Document, Guideline, GuidelineOrientation, Layer, Page, SnapSettings, Unit};
pub use envelope::{
    apply_envelope_preset, apply_envelope_to_object, ensure_envelope, envelope_bounds,
    envelope_is_current, map_envelope_point, reset_envelope_grid, uniform_grid, EnvelopeData,
    ENVELOPE_COLS, ENVELOPE_ROWS,
};
pub use effects::{
    apply_envelope_warp, attach_text_to_path, break_block_shadow_apart, break_contour_apart,
    build_block_shadow_object, build_calligraphic_stroke_path, build_common_shape_object,
    build_common_shape_path, build_live_contour_objects, build_parallel_dimension_object,
    build_spiral_object, build_spiral_path, build_table_object, convert_outline_to_object,
    create_blend, create_contour, detach_text_from_path, fit_text_to_path, join_open_curves,
    reduce_path_nodes, reverse_path_direction, sculpt_object_with_brush, simplify_freehand_to_path,
    toggle_path_closed, CommonShapePreset, EnvelopePreset, SpiralKind,
};
pub use io::{
    apply_bitmap_effect, export_dxf, export_eps, export_pdf, export_pdf_with_options, export_svg,
    import_bitmap, import_cdr, import_dxf, import_svg, trace_bitmap_object, BitmapAdjustOp,
    TraceMode,
};
pub use node_edit::{
    align_nodes, break_subpath_at_node, close_subpath, curve_segments_at_nodes,
    distribute_nodes, join_selected_nodes, set_node_kind, straighten_segments_at_nodes,
    NodeAlign,
};
pub use path::{Node, NodeKind, SubPath, VectorPath};
pub use print::{
    export_tiled_pdf, Orientation, PageMargins, PaperSize, PrintArea, PrintPosition, PrintSettings,
    TileLayout,
};
pub use shape::{
    build_stroke_arrowheads, ArrowheadStyle, BitmapData, BlockShadow, ColorStop, ContourCorner,
    ContourDirection, ContourEffect, CornerStyle, DropShadow, EllipseMode, FillStyle,
    FountainFill, FountainKind, FountainTransparency, LineCap, LineJoin, MeshFill, PatternFill,
    PatternKind, ShapeKind, StrokeStyle, Style, TextAlign, TextData, TextOnPath, VectorObject,
};
pub use shaping::{
    apply_shaping, crop_active_page, erase_stroke_active_page, knife_cut_active_page,
    smart_fill_at, virtual_segment_delete_at, ShapingOp,
};
pub use text::FontEngine;

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{Point, Shape};

    #[test]
    fn default_document_is_a4_mm() {
        let doc = Document::default();
        assert_eq!(doc.unit, Unit::Millimeters);
        assert_eq!(doc.pages.len(), 1);
        assert_eq!(doc.active_page().width_mm, 210.0);
        assert_eq!(doc.active_page().height_mm, 297.0);
    }

    #[test]
    fn hit_test_and_transform_work() {
        let mut obj = VectorObject::new("Rect 1", ShapeKind::rect(40.0, 20.0), 100.0, 100.0);
        obj.style.fill = Some(FillStyle::Solid(Color::BLUE));

        assert!(obj.hit_test(Point::new(100.0, 100.0), 1.0));
        assert!(!obj.hit_test(Point::new(150.0, 150.0), 1.0));

        obj.translate(50.0, 50.0);
        assert!(obj.hit_test(Point::new(150.0, 150.0), 1.0));
    }

    #[test]
    fn vdek_roundtrip_serialization() {
        let mut doc = Document::default();
        let obj = VectorObject::new("Ellipse 1", ShapeKind::ellipse(30.0, 30.0), 50.0, 60.0);
        doc.active_layer_mut().objects.push(obj);

        let json = doc.to_vdek_json().expect("serialize");
        let parsed = Document::from_vdek_json(&json).expect("deserialize");
        assert_eq!(doc, parsed);
    }

    #[test]
    fn undo_redo_restores_state() {
        let mut doc = Document::default();
        let mut history = History::default();

        let prev = doc.clone();
        doc.active_layer_mut().objects.push(VectorObject::new(
            "Rect",
            ShapeKind::rect(10.0, 10.0),
            10.0,
            10.0,
        ));
        history.push_snapshot("Add Rectangle", prev);

        assert_eq!(doc.active_page().layers[0].objects.len(), 1);
        assert!(history.undo(&mut doc));
        assert_eq!(doc.active_page().layers[0].objects.len(), 0);
        assert!(history.redo(&mut doc));
        assert_eq!(doc.active_page().layers[0].objects.len(), 1);
    }

    #[test]
    fn convert_to_curves_and_shaping_work() {
        let mut r1 = VectorObject::new("R1", ShapeKind::rect(20.0, 20.0), 50.0, 50.0);
        assert!(r1.convert_to_curves());
        assert!(matches!(r1.shape, ShapeKind::Path(_)));

        let r2 = VectorObject::new("R2", ShapeKind::rect(20.0, 20.0), 60.0, 50.0);
        let welded = apply_shaping(&[r1, r2], ShapingOp::Weld).expect("weld");
        assert_eq!(welded.len(), 1);
        let bounds = welded[0].world_bounds();
        assert!((bounds.width() - 30.0).abs() < 0.5);
    }

    #[test]
    fn group_ungroup_and_align_work() {
        let mut doc = Document::default();
        let a = VectorObject::new("A", ShapeKind::rect(10.0, 10.0), 20.0, 20.0);
        let b = VectorObject::new("B", ShapeKind::rect(10.0, 10.0), 80.0, 40.0);
        let id_a = a.id;
        let id_b = b.id;
        doc.active_layer_mut().objects.extend([a, b]);

        assert!(align_objects(&mut doc, &[id_a, id_b], AlignMode::Left));
        let ba = doc.find_object(id_a).unwrap().world_bounds();
        let bb = doc.find_object(id_b).unwrap().world_bounds();
        assert!((ba.x0 - bb.x0).abs() < 1e-4);

        let gid = group_objects(&mut doc, &[id_a, id_b]).expect("group");
        assert_eq!(doc.active_page().layers[0].objects.len(), 1);
        let ungrouped = ungroup_object(&mut doc, gid);
        assert_eq!(ungrouped.len(), 2);
        assert_eq!(doc.active_page().layers[0].objects.len(), 2);
    }

    #[test]
    fn powerclip_inside_and_extract_work() {
        let mut doc = Document::default();
        let container = VectorObject::new("Container", ShapeKind::ellipse(60.0, 60.0), 100.0, 100.0);
        let content = VectorObject::new("Content", ShapeKind::rect(30.0, 30.0), 110.0, 110.0);
        let cid = container.id;
        let inner_id = content.id;
        doc.active_layer_mut().objects.extend([content, container]);

        assert!(powerclip_inside(&mut doc, &[inner_id], cid));
        assert_eq!(doc.active_page().layers[0].objects.len(), 1);
        assert_eq!(doc.find_object(cid).unwrap().powerclip_contents.len(), 1);

        let extracted = extract_powerclip(&mut doc, cid);
        assert_eq!(extracted, vec![inner_id]);
        assert_eq!(doc.active_page().layers[0].objects.len(), 2);
    }

    #[test]
    fn cmyk_and_svg_pdf_export_work() {
        let c = Color::from_cmyk(1.0, 0.0, 0.0, 0.0);
        assert_eq!(c, Color::rgb(0, 255, 255));
        let (cc, cm, cy, ck) = c.to_cmyk();
        assert!((cc - 1.0).abs() < 1e-3 && cm < 1e-3 && cy < 1e-3 && ck < 1e-3);

        let mut doc = Document::default();
        let mut rect = VectorObject::new("R", ShapeKind::rect(40.0, 20.0), 50.0, 50.0);
        rect.style.fill = Some(FillStyle::Solid(c));
        doc.active_layer_mut().objects.push(rect);

        let fonts = FontEngine::default();
        let svg = export_svg(&doc, &fonts);
        assert!(svg.contains("<svg") && svg.contains("<path"));

        let pdf = export_pdf(&doc, &fonts, true);
        assert!(pdf.starts_with(b"%PDF"));
    }

    #[test]
    fn polygon_contour_and_freehand_work() {
        let star = VectorObject::new(
            "Star",
            ShapeKind::Polygon {
                width: 40.0,
                height: 40.0,
                sides: 5,
                inner_ratio: 0.45,
            },
            100.0,
            100.0,
        );
        let contours = create_contour(&star, ContourDirection::Outside, 2, 2.0);
        assert_eq!(contours.len(), 2);
        assert!(contours[1].world_bounds().width() > star.world_bounds().width());

        let pts = vec![
            Point::new(0.0, 0.0),
            Point::new(10.0, 2.0),
            Point::new(20.0, 10.0),
            Point::new(30.0, 12.0),
        ];
        let (vp, _) = simplify_freehand_to_path(&pts, 0.5).expect("freehand");
        assert!(!vp.subpaths.is_empty());

        let mut line_vp = VectorPath {
            subpaths: vec![SubPath {
                nodes: vec![Node::corner(0.0, 0.0), Node::corner(20.0, 0.0)],
                closed: false,
            }],
        };
        let inserted = line_vp.insert_node_nearest(Point::new(10.0, 0.2), 1.0);
        assert_eq!(inserted, Some((0, 1)));
        assert_eq!(line_vp.subpaths[0].nodes.len(), 3);
    }

    #[test]
    fn multistop_fountain_fill_sample_and_reverse() {
        let mut ff = FountainFill {
            kind: FountainKind::Linear,
            start_color: Color::RED,
            end_color: Color::BLUE,
            angle_deg: 0.0,
            start_pt: None,
            end_pt: None,
            stops: vec![
                ColorStop { offset: 0.0, color: Color::rgb(0, 0, 0) },
                ColorStop { offset: 0.5, color: Color::rgb(100, 100, 100) },
                ColorStop { offset: 1.0, color: Color::rgb(200, 200, 200) },
            ],
        };
        assert_eq!(ff.sample_color(0.25), Color::rgb(50, 50, 50));
        ff.reverse();
        assert_eq!(ff.effective_stops()[0].color, Color::rgb(200, 200, 200));
        assert_eq!(ff.effective_stops()[2].color, Color::rgb(0, 0, 0));
    }

    #[test]
    fn print_tiling_splits_oversized_document_into_multiple_a4() {
        let mut settings = PrintSettings::default();
        settings.paper = PaperSize::A4;
        settings.orientation = Orientation::Portrait;
        settings.tile_pages = true;
        settings.tile_overlap_mm = 5.0;

        // A3 (297 x 420 mm) printed on A4 Portrait (210 x 297 mm) -> 2 x 2 = 4 A4 sheets
        let layout = settings.compute_layout(297.0, 420.0);
        assert_eq!(layout.cols, 2);
        assert_eq!(layout.rows, 2);
        assert_eq!(layout.total_sheets(), 4);

        // Landscape A4 (297 x 210 mm) with 0mm margins for A3 (297 x 420 mm) -> 1 col
        settings.orientation = Orientation::Landscape;
        settings.margins = PageMargins::NONE;
        let layout_land = settings.compute_layout(297.0, 420.0);
        assert_eq!(layout_land.cols, 1);
        assert!(layout_land.rows >= 2);

        // With 10mm Normal margins, printable width is 277mm < 297mm -> 2 cols
        settings.margins = PageMargins::NORMAL;
        let layout_margin = settings.compute_layout(297.0, 420.0);
        assert_eq!(layout_margin.cols, 2);

        let mut doc = Document::default();
        doc.active_page_mut().width_mm = 297.0;
        doc.active_page_mut().height_mm = 420.0;
        let fonts = FontEngine::default();
        let pdf = export_tiled_pdf(&doc, &fonts, &settings);
        assert!(pdf.starts_with(b"%PDF"));
    }

    #[test]
    fn smart_fill_and_crop_work() {
        let mut doc = Document::default();
        let fonts = FontEngine::default();
        let c1 = VectorObject::new("C1", ShapeKind::ellipse(40.0, 40.0), 50.0, 50.0);
        let c2 = VectorObject::new("C2", ShapeKind::ellipse(40.0, 40.0), 70.0, 50.0);
        doc.active_layer_mut().objects.extend([c1, c2]);

        // Click inside the overlapping lens at (60, 50)
        let lens = smart_fill_at(&doc, &fonts, Point::new(60.0, 50.0), Color::RED, None)
            .expect("smart fill lens");
        assert!(lens.world_bounds().width() < 25.0);

        // Crop to left half (0..55)
        assert!(crop_active_page(&mut doc, &fonts, kurbo::Rect::new(0.0, 0.0, 55.0, 100.0)));
        for obj in doc.all_objects_iter() {
            assert!(obj.world_bounds().x1 <= 55.5);
        }

        // Mirror horizontal preserves combined bounds
        let ids: Vec<_> = doc.all_objects_iter().map(|o| o.id).collect();
        assert!(mirror_objects(&mut doc, &ids, &fonts, true));
    }

    #[test]
    fn distribute_spacing_and_centers_work() {
        let mut doc = Document::default();
        let fonts = FontEngine::default();
        let r1 = VectorObject::new("R1", ShapeKind::rect(10.0, 10.0), 15.0, 20.0); // x: 10..20
        let r2 = VectorObject::new("R2", ShapeKind::rect(20.0, 10.0), 40.0, 25.0); // x: 30..50
        let r3 = VectorObject::new("R3", ShapeKind::rect(10.0, 10.0), 105.0, 80.0); // x: 100..110
        let ids = vec![r1.id, r2.id, r3.id];
        doc.active_layer_mut().objects.extend([r1, r2, r3]);

        // Horizontal spacing: span = 110 - 10 = 100, total_w = 40 -> gap = 30
        // r2 should move to x0 = 20 + 30 = 50 (x1 = 70), gap to r3 = 100 - 70 = 30
        assert!(distribute_objects(&mut doc, &ids, &fonts, DistributeMode::SpacingH));
        let b2 = doc.find_object(ids[1]).unwrap().world_bounds();
        assert!((b2.x0 - 50.0).abs() < 1e-4);
        assert!((b2.x1 - 70.0).abs() < 1e-4);

        // Vertical centers: y centers 20 and 80 -> middle should move to 50
        assert!(distribute_objects(&mut doc, &ids, &fonts, DistributeMode::CenterV));
        let b2v = doc.find_object(ids[1]).unwrap().world_bounds();
        assert!((((b2v.y0 + b2v.y1) * 0.5) - 50.0).abs() < 1e-4);
    }

    #[test]
    fn dashed_outline_and_line_cap_export_work() {
        let mut doc = Document::default();
        let mut rect = VectorObject::new("CutLine", ShapeKind::rect(40.0, 20.0), 60.0, 60.0);
        rect.style.stroke = Some(StrokeStyle {
            color: Color::RED,
            width_mm: 0.5,
            dash_pattern: vec![4.0, 2.5],
            cap: LineCap::Round,
            join: LineJoin::Round,
            behind_fill: true,
            scale_with_object: true,
            start_arrow: ArrowheadStyle::None,
            end_arrow: ArrowheadStyle::Triangle,
        });
        doc.active_layer_mut().objects.push(rect);

        let json = doc.to_vdek_json().expect("serialize");
        let parsed = Document::from_vdek_json(&json).expect("deserialize");
        assert_eq!(doc, parsed);

        let fonts = FontEngine::default();
        let svg = export_svg(&doc, &fonts);
        assert!(svg.contains(r#"stroke-linecap="round""#));
        assert!(svg.contains(r#"stroke-dasharray="4.00,2.50""#));

        let pdf = export_pdf(&doc, &fonts, false);
        assert!(pdf.starts_with(b"%PDF"));
    }

    #[test]
    fn corner_styles_and_ellipse_pie_arc_work() {
        let scalloped = ShapeKind::Rectangle {
            width: 40.0,
            height: 30.0,
            corner_radius: 6.0,
            corner_style: CornerStyle::Scalloped,
        };
        assert!(!scalloped.to_local_path().elements().is_empty());

        let chamfered = ShapeKind::Rectangle {
            width: 40.0,
            height: 30.0,
            corner_radius: 6.0,
            corner_style: CornerStyle::Chamfered,
        };
        assert!(chamfered.to_local_path().elements().len() >= 9);

        let pie = ShapeKind::Ellipse {
            width: 40.0,
            height: 40.0,
            start_angle_deg: 0.0,
            end_angle_deg: 270.0,
            mode: EllipseMode::Pie,
        };
        let pie_path = pie.to_local_path();
        assert!(matches!(pie_path.elements().last(), Some(kurbo::PathEl::ClosePath)));

        let arc = ShapeKind::Ellipse {
            width: 40.0,
            height: 40.0,
            start_angle_deg: 0.0,
            end_angle_deg: 180.0,
            mode: EllipseMode::Arc,
        };
        let arc_path = arc.to_local_path();
        assert!(!matches!(arc_path.elements().last(), Some(kurbo::PathEl::ClosePath)));
    }

    #[test]
    fn transform_repeat_grid_and_rotate_work() {
        let mut doc = Document::default();
        let fonts = FontEngine::default();
        let r = VectorObject::new("Sticker", ShapeKind::rect(20.0, 10.0), 20.0, 20.0);
        let id = r.id;
        doc.active_layer_mut().objects.push(r);

        // 3x2 grid with 5mm gaps -> creates 5 new copies (6 total)
        let created = apply_transform_repeat(
            &mut doc,
            &[id],
            &fonts,
            TransformRepeatOp::Grid {
                cols: 3,
                rows: 2,
                gap_x_mm: 5.0,
                gap_y_mm: 5.0,
            },
        );
        assert_eq!(created.len(), 5);
        assert_eq!(doc.active_page().layers[0].objects.len(), 6);

        // Circular rotate: 3 copies at 90 deg
        let rot_ids = apply_transform_repeat(
            &mut doc,
            &[id],
            &fonts,
            TransformRepeatOp::Rotate {
                angle_deg: 90.0,
                pivot_offset_x_mm: 0.0,
                pivot_offset_y_mm: 20.0,
                copies: 3,
            },
        );
        assert_eq!(rot_ids.len(), 3);
    }

    #[test]
    fn find_and_replace_color_works() {
        let mut doc = Document::default();
        let mut r1 = VectorObject::new("R1", ShapeKind::rect(20.0, 20.0), 30.0, 30.0);
        r1.style.fill = Some(FillStyle::Solid(Color::RED));
        r1.style.stroke = Some(StrokeStyle::solid(Color::BLUE, 0.5));
        let mut r2 = VectorObject::new("R2", ShapeKind::rect(20.0, 20.0), 60.0, 30.0);
        r2.style.fill = Some(FillStyle::Solid(Color::RED));
        let id1 = r1.id;
        let id2 = r2.id;
        doc.active_layer_mut().objects.extend([r1, r2]);

        let used = collect_document_colors(&doc);
        assert!(used.contains(&Color::RED));
        assert!(used.contains(&Color::BLUE));

        let n = replace_document_color(&mut doc, Color::RED, Color::GREEN, true, false);
        assert_eq!(n, 2);
        assert_eq!(doc.find_object(id1).unwrap().style.solid_color(), Some(Color::GREEN));
        assert_eq!(doc.find_object(id2).unwrap().style.solid_color(), Some(Color::GREEN));
        // Outline remained blue
        assert_eq!(doc.find_object(id1).unwrap().style.stroke.as_ref().unwrap().color, Color::BLUE);
    }

    #[test]
    fn blend_and_envelope_warp_work() {
        let fonts = FontEngine::default();
        let mut a = VectorObject::new("Sq", ShapeKind::rect(20.0, 20.0), 30.0, 50.0);
        a.style.fill = Some(FillStyle::Solid(Color::RED));
        let mut b = VectorObject::new("Cir", ShapeKind::ellipse(30.0, 30.0), 120.0, 50.0);
        b.style.fill = Some(FillStyle::Solid(Color::BLUE));

        let blend = create_blend(&a, &b, &fonts, 5).expect("blend");
        if let ShapeKind::Group(ref steps) = blend.shape {
            assert_eq!(steps.len(), 5);
        } else {
            panic!("expected Group for blend");
        }

        let warped = apply_envelope_warp(&a, &fonts, EnvelopePreset::ArcUp, 0.6).expect("warp");
        assert!(matches!(warped.shape, ShapeKind::Path(_)));
        assert!(warped.world_bounds().height() > a.world_bounds().height());

        let persp = apply_envelope_warp(&a, &fonts, EnvelopePreset::PerspectiveTop, 0.7).expect("persp");
        assert!(matches!(persp.shape, ShapeKind::Path(_)));
    }

    #[test]
    fn selected_only_and_pdf_bleed_crop_marks_work() {
        let mut doc = Document::default();
        let fonts = FontEngine::default();
        let r1 = VectorObject::new("Keep", ShapeKind::rect(30.0, 20.0), 80.0, 90.0);
        let r2 = VectorObject::new("Skip", ShapeKind::rect(50.0, 50.0), 160.0, 200.0);
        let id1 = r1.id;
        doc.active_layer_mut().objects.extend([r1, r2]);

        let sub = build_selected_only_document(&doc, &[id1], &fonts, 2.0).expect("selected doc");
        assert_eq!(sub.active_page().layers[0].objects.len(), 1);
        assert!((sub.active_page().width_mm - 34.0).abs() < 0.5);
        assert!((sub.active_page().height_mm - 24.0).abs() < 0.5);

        let pdf = export_pdf_with_options(&sub, &fonts, true, 3.0, true);
        assert!(pdf.starts_with(b"%PDF"));
    }

    #[test]
    fn fountain_transparency_sampling_and_roundtrip_work() {
        let mut doc = Document::default();
        let mut r = VectorObject::new("FadeRect", ShapeKind::rect(40.0, 20.0), 50.0, 50.0);
        let ft = FountainTransparency {
            kind: FountainKind::Linear,
            start_opacity: 1.0,
            end_opacity: 0.0,
            angle_deg: 0.0,
            start_pt: None,
            end_pt: None,
        };
        let b = r.shape.local_bounds();
        assert!((ft.sample_opacity(Point::new(-20.0, 0.0), b) - 1.0).abs() < 1e-4);
        assert!((ft.sample_opacity(Point::new(0.0, 0.0), b) - 0.5).abs() < 1e-4);
        assert!((ft.sample_opacity(Point::new(20.0, 0.0), b) - 0.0).abs() < 1e-4);

        r.style.transparency = Some(ft);
        doc.active_layer_mut().objects.push(r);
        let json = doc.to_vdek_json().expect("serialize");
        let parsed = Document::from_vdek_json(&json).expect("deserialize");
        assert_eq!(doc, parsed);
    }

    #[test]
    fn knife_eraser_and_virtual_segment_delete_work() {
        let fonts = FontEngine::default();

        // 1. Knife splits a 40x20 rect vertically into 2 separate objects
        let mut doc = Document::default();
        let rect = VectorObject::new("Box", ShapeKind::rect(40.0, 20.0), 50.0, 50.0);
        doc.active_layer_mut().objects.push(rect);
        let parts = knife_cut_active_page(&mut doc, &fonts, &[], Point::new(50.0, 20.0), Point::new(50.0, 80.0));
        assert_eq!(parts.len(), 2);
        assert_eq!(doc.active_page().layers[0].objects.len(), 2);

        // 2. Eraser removes material from left part
        assert!(erase_stroke_active_page(
            &mut doc,
            &fonts,
            &[parts[0]],
            &[Point::new(35.0, 50.0), Point::new(45.0, 50.0)],
            4.0,
        ));

        // 3. Virtual Segment Delete trims the protruding top arc of an overlapping circle
        let mut doc2 = Document::default();
        let c1 = VectorObject::new("C1", ShapeKind::ellipse(40.0, 40.0), 50.0, 50.0);
        let c2 = VectorObject::new("C2", ShapeKind::ellipse(40.0, 40.0), 70.0, 50.0);
        doc2.active_layer_mut().objects.extend([c1, c2]);
        // Click on the right-most edge of C1 at (70, 50) which is inside C2, bounded by the 2 intersections
        assert!(virtual_segment_delete_at(&mut doc2, &fonts, Point::new(70.0, 50.0), 3.0));
        assert!(matches!(doc2.active_page().layers[0].objects[0].shape, ShapeKind::Path(_)));
    }

    #[test]
    fn block_shadow_and_calligraphic_pen_work() {
        let fonts = FontEngine::default();
        let mut doc = Document::default();
        let mut rect = VectorObject::new("Logo", ShapeKind::rect(30.0, 20.0), 50.0, 50.0);
        rect.block_shadow = Some(BlockShadow {
            color: Color::BLACK,
            offset_x_mm: 6.0,
            offset_y_mm: 6.0,
        });
        let id = rect.id;
        doc.active_layer_mut().objects.push(rect);

        let bs = build_block_shadow_object(doc.find_object(id).unwrap(), &fonts).expect("bs");
        assert!(bs.world_bounds().x1 > 70.0);
        assert!(break_block_shadow_apart(&mut doc, id, &fonts).is_some());
        assert_eq!(doc.active_page().layers[0].objects.len(), 2);

        let pts = vec![
            Point::new(10.0, 10.0),
            Point::new(25.0, 12.0),
            Point::new(35.0, 30.0),
        ];
        let (vp, _) = build_calligraphic_stroke_path(&pts, 6.0, 45.0).expect("calligraphy");
        assert!(!vp.subpaths.is_empty());
    }

    #[test]
    fn qr_code_and_barcode_generators_work() {
        let qr = generate_qr_code_object("https://dekorin.id", 40.0, Color::BLACK, true, 100.0, 100.0)
            .expect("qr");
        assert!((qr.world_bounds().width() - 40.0).abs() < 0.5);

        let bc = generate_barcode_object("VD-2026", 60.0, 20.0, Color::BLACK, true, 100.0, 150.0)
            .expect("barcode");
        assert!((bc.world_bounds().width() - 60.0).abs() < 0.5);
    }

    #[test]
    fn dimension_and_table_builders_work() {
        let dim = build_parallel_dimension_object(
            Point::new(20.0, 40.0),
            Point::new(80.0, 40.0),
            Unit::Millimeters,
            "Arial",
        )
        .expect("dim");
        assert!(dim.name.contains("60.0 mm"));

        let table = build_table_object(4, 3, 120.0, 45.0, 100.0, 100.0);
        if let ShapeKind::Group(ref cells) = table.shape {
            assert_eq!(cells.len(), 12);
        } else {
            panic!("expected Group for Table");
        }
    }

    #[test]
    fn paragraph_text_word_wrapping_works() {
        let fonts = FontEngine::default();
        let td = TextData {
            content: "Vector Dekorin adalah aplikasi desain grafis vektor desktop".to_string(),
            font_family: fonts.default_family(),
            font_size_mm: 6.0,
            bold: false,
            italic: false,
            align: TextAlign::Left,
            line_height: 1.25,
            letter_spacing_mm: 0.0,
            frame_width_mm: Some(45.0),
            on_path: None,
        };
        let path = fonts.text_to_local_path(&td);
        let b = path.bounding_box();
        // Wrapped paragraph should stay within ~48mm width and span multiple lines (> 12mm height)
        assert!(b.width() <= 50.0);
        assert!(b.height() > 10.0);
    }

    #[test]
    fn bitmap_effects_and_adjustments_work() {
        let mut bd = BitmapData {
            width_px: 2,
            height_px: 2,
            width_mm: 20.0,
            height_mm: 20.0,
            rgba: vec![
                200, 100, 50, 255, 200, 100, 50, 255, 200, 100, 50, 255, 200, 100, 50, 255,
            ],
        };
        apply_bitmap_effect(&mut bd, BitmapAdjustOp::Grayscale);
        assert_eq!(bd.rgba[0], bd.rgba[1]);
        assert_eq!(bd.rgba[1], bd.rgba[2]);
        let gray = bd.rgba[0];

        apply_bitmap_effect(&mut bd, BitmapAdjustOp::Invert);
        assert_eq!(bd.rgba[0], 255 - gray);

        apply_bitmap_effect(&mut bd, BitmapAdjustOp::Blur { radius: 1 });
        assert_eq!(bd.rgba.len(), 16);
    }

    #[test]
    fn pattern_fill_roundtrip_color_replace_and_svg_export_work() {
        let mut doc = Document::default();
        let mut rect = VectorObject::new(
            "Pattern Box",
            ShapeKind::Rectangle {
                width: 60.0,
                height: 40.0,
                corner_radius: 0.0,
                corner_style: CornerStyle::Round,
            },
            100.0,
            100.0,
        );
        rect.style.fill = Some(FillStyle::Pattern(PatternFill {
            kind: PatternKind::PolkaDots,
            foreground: Color::RED,
            background: Color::WHITE,
            scale_mm: 8.0,
            angle_deg: 30.0,
            line_weight: 0.25,
        }));
        doc.active_layer_mut().objects.push(rect);

        let json = doc.to_vdek_json().expect("serialize");
        let mut loaded = Document::from_vdek_json(&json).expect("deserialize");
        let colors = collect_document_colors(&loaded);
        assert!(colors.contains(&Color::RED));
        assert!(colors.contains(&Color::WHITE));

        let replaced = replace_document_color(&mut loaded, Color::RED, Color::BLUE, true, false);
        assert_eq!(replaced, 1);

        let svg = export_svg(&loaded, &FontEngine::default());
        assert!(svg.contains("<pattern "));
        assert!(svg.contains("url(#pat_"));
    }

    #[test]
    fn common_shapes_and_spiral_builders_work() {
        for preset in CommonShapePreset::ALL {
            let obj = build_common_shape_object(preset, 40.0, 30.0, 100.0, 100.0);
            let b = obj.world_bounds();
            assert!(b.width() > 20.0 && b.height() > 15.0, "failed preset {:?}", preset);
        }

        let sp_sym = build_spiral_object(SpiralKind::Symmetrical, 4, 50.0, 50.0, 50.0, 100.0, 100.0);
        assert!(sp_sym.style.fill.is_none());
        assert!(sp_sym.world_bounds().width() > 40.0);

        let sp_log = build_spiral_object(SpiralKind::Logarithmic, 5, 70.0, 60.0, 40.0, 100.0, 100.0);
        assert!(sp_log.world_bounds().width() > 45.0);
    }

    #[test]
    fn sculpt_smooth_and_roughen_brush_work() {
        let fonts = FontEngine::default();
        let mut rect = VectorObject::new("Box", ShapeKind::rect(60.0, 40.0), 100.0, 100.0);
        let hit_rough = sculpt_object_with_brush(&mut rect, &fonts, Point::new(70.0, 100.0), 15.0, 0.7, true);
        assert!(hit_rough);
        assert!(matches!(rect.shape, ShapeKind::Path(_)));

        let hit_smooth = sculpt_object_with_brush(&mut rect, &fonts, Point::new(70.0, 100.0), 15.0, 0.7, false);
        assert!(hit_smooth);
    }

    #[test]
    fn print_merge_csv_replaces_placeholders_across_pages() {
        let mut doc = Document::default();
        let txt = VectorObject::new(
            "Title",
            ShapeKind::Text(TextData {
                content: "Sertifikat untuk <<Nama>> (#<<No>>)".to_string(),
                font_family: "Arial".to_string(),
                font_size_mm: 10.0,
                bold: true,
                italic: false,
                align: TextAlign::Center,
                line_height: 1.2,
                letter_spacing_mm: 0.0,
                frame_width_mm: None,
                on_path: None,
            }),
            100.0,
            100.0,
        );
        doc.active_layer_mut().objects.push(txt);

        let csv = parse_csv_merge("Nama,No\nSoni Julianto,001\nBudi Santoso,002\n");
        assert_eq!(csv.headers, vec!["Nama", "No"]);
        assert_eq!(csv.rows.len(), 2);

        let merged = apply_print_merge_to_document(&doc, &csv);
        assert_eq!(merged.pages.len(), 2);
        if let ShapeKind::Text(ref td) = merged.pages[0].layers[0].objects[0].shape {
            assert_eq!(td.content, "Sertifikat untuk Soni Julianto (#001)");
        } else {
            panic!("expected text");
        }
        if let ShapeKind::Text(ref td) = merged.pages[1].layers[0].objects[0].shape {
            assert_eq!(td.content, "Sertifikat untuk Budi Santoso (#002)");
        } else {
            panic!("expected text");
        }
    }

    #[test]
    fn color_harmony_hue_saturation_shift_works() {
        let mut doc = Document::default();
        let mut rect = VectorObject::new("R", ShapeKind::rect(40.0, 40.0), 100.0, 100.0);
        rect.style.fill = Some(FillStyle::Solid(Color::rgb(255, 0, 0)));
        doc.active_layer_mut().objects.push(rect);

        let changed = shift_document_color_harmony(&mut doc, 120.0, 0.0, 0.0);
        assert!(changed >= 1);
        if let Some(FillStyle::Solid(c)) = doc.active_layer_mut().objects[0].style.fill {
            // Red (+120 deg hue) -> Green
            assert!(c.g > 200 && c.r < 30 && c.b < 30, "got {:?}", c);
        } else {
            panic!("expected solid fill");
        }
    }

    #[test]
    fn dxf_export_and_page_background_bleed_work() {
        let mut doc = Document::default();
        doc.active_page_mut().background = Some(Color::rgb(245, 240, 220));
        doc.active_page_mut().bleed_mm = 3.0;
        doc.active_page_mut().show_bleed = true;
        doc.active_page_mut().safe_margin_mm = 6.0;
        doc.active_page_mut().show_safe_margin = true;

        let rect = VectorObject::new("Cut Box", ShapeKind::rect(50.0, 30.0), 100.0, 100.0);
        doc.active_layer_mut().objects.push(rect);

        let json = doc.to_vdek_json().expect("serialize");
        let loaded = Document::from_vdek_json(&json).expect("deserialize");
        assert_eq!(loaded.active_page().background, Some(Color::rgb(245, 240, 220)));
        assert!(loaded.active_page().show_bleed);
        assert!(loaded.active_page().show_safe_margin);

        let svg = export_svg(&loaded, &FontEngine::default());
        assert!(svg.contains("#F5F0DC"));

        let dxf = export_dxf(&loaded, &FontEngine::default());
        assert!(dxf.contains("LWPOLYLINE"));
        assert!(dxf.contains("EOF"));
    }

    #[test]
    fn dxf_import_find_replace_text_and_preflight_work() {
        let mut doc = Document::default();
        let rect = VectorObject::new("Box", ShapeKind::rect(40.0, 20.0), 80.0, 60.0);
        doc.active_layer_mut().objects.push(rect);
        let dxf = export_dxf(&doc, &FontEngine::default());
        let imported = import_dxf(&dxf, 297.0).expect("import dxf");
        assert_eq!(imported.len(), 1);
        assert!((imported[0].world_bounds().width() - 40.0).abs() < 1.0);

        let txt = VectorObject::new(
            "Year",
            ShapeKind::Text(TextData {
                content: "Event 2025 Dekorin 2025".to_string(),
                font_family: "Arial".to_string(),
                font_size_mm: 10.0,
                bold: false,
                italic: false,
                align: TextAlign::Left,
                line_height: 1.2,
                letter_spacing_mm: 0.0,
                frame_width_mm: None,
                on_path: None,
            }),
            100.0,
            100.0,
        );
        doc.active_layer_mut().objects.push(txt);
        let replaced = replace_document_text(&mut doc, "2025", "2026", false, true);
        assert_eq!(replaced, 2);

        let report = analyze_document_preflight(&doc);
        assert_eq!(report.text_count, 1);
        assert_eq!(report.curve_count, 1);
        assert!(!report.warnings.is_empty());
    }

    #[test]
    fn mesh_fill_bilinear_sampling_and_export_work() {
        let mesh = MeshFill {
            top_left: Color::rgb(255, 0, 0),
            top_right: Color::rgb(0, 255, 0),
            bottom_left: Color::rgb(0, 0, 255),
            bottom_right: Color::rgb(255, 255, 0),
        };
        assert_eq!(mesh.sample(0.0, 0.0), Color::rgb(255, 0, 0));
        assert_eq!(mesh.sample(1.0, 1.0), Color::rgb(255, 255, 0));
        let mid = mesh.sample(0.5, 0.5);
        assert!(mid.r > 100 && mid.g > 100);

        let mut doc = Document::default();
        let mut rect = VectorObject::new("Mesh Box", ShapeKind::rect(50.0, 40.0), 100.0, 100.0);
        rect.style.fill = Some(FillStyle::Mesh(mesh));
        doc.active_layer_mut().objects.push(rect);

        let svg = export_svg(&doc, &FontEngine::default());
        assert!(svg.contains("url(#mesh_"));
    }

    #[test]
    fn history_jump_symmetry_curve_cleanup_and_gpl_palette_work() {
        // 1. History jump
        let mut doc = Document::default();
        let mut hist = History::default();
        for i in 0..3 {
            let prev = doc.clone();
            doc.active_layer_mut()
                .objects
                .push(VectorObject::new(format!("R{}", i), ShapeKind::rect(10.0, 10.0), 50.0, 50.0));
            hist.push_snapshot(format!("Add R{}", i), prev);
        }
        assert_eq!(hist.undo_labels().len(), 3);
        assert_eq!(hist.undo_steps(2, &mut doc), 2);
        assert_eq!(doc.active_layer_mut().objects.len(), 1);
        assert_eq!(hist.redo_labels().len(), 2);
        assert_eq!(hist.redo_steps(1, &mut doc), 1);
        assert_eq!(doc.active_layer_mut().objects.len(), 2);

        // 2. Symmetry
        let base = VectorObject::new("Petal", ShapeKind::ellipse(10.0, 20.0), 100.0, 100.0);
        let mandala = create_symmetry_group(&base, SymmetryMode::Radial6, 2.0);
        if let ShapeKind::Group(ref children) = mandala.shape {
            assert_eq!(children.len(), 6);
        } else {
            panic!("expected Group");
        }

        // 3. Curve cleanup
        let mut curve = VectorObject::new(
            "Poly",
            ShapeKind::Path(VectorPath {
                subpaths: vec![SubPath {
                    nodes: (0..20).map(|i| Node::corner(i as f64, 0.0)).collect(),
                    closed: false,
                }],
            }),
            50.0,
            50.0,
        );
        let (before, after) = reduce_path_nodes(&mut curve, 0.5).expect("reduce");
        assert_eq!(before, 20);
        assert!(after < before);
        assert!(toggle_path_closed(&mut curve));
        assert!(reverse_path_direction(&mut curve));

        // 4. GPL palette parser
        let gpl = "GIMP Palette\nName: Dekorin\n#\n255 0 0 Brand Red\n0 174 239 Cyan\n";
        let pal = parse_gpl_palette(gpl);
        assert_eq!(pal.len(), 2);
        assert_eq!(pal[0].0, "Brand Red");
        assert_eq!(pal[0].1, Color::rgb(255, 0, 0));
    }

    #[test]
    fn eps_outline_to_obj_join_curves_imposition_and_bitmap_fx_work() {
        let fonts = FontEngine::default();
        let mut doc = Document::new_with_size("Card", 90.0, 55.0);
        let mut card = VectorObject::new("Card BG", ShapeKind::rect(86.0, 51.0), 45.0, 27.5);
        card.style.stroke = Some(StrokeStyle::solid(Color::BLACK, 2.0));
        doc.active_layer_mut().objects.push(card.clone());

        // 1. EPS export
        let eps = export_eps(&doc, &fonts);
        assert!(eps.contains("%!PS-Adobe-3.0 EPSF-3.0"));
        assert!(eps.contains("%%EOF"));

        // 2. Convert Outline to Object
        let out_obj = convert_outline_to_object(&card, &fonts).expect("outline to object");
        assert!(out_obj.style.fill.is_some());
        assert!(out_obj.style.stroke.is_none());

        // 3. Join open curves
        let l1 = VectorObject::new(
            "L1",
            ShapeKind::Path(VectorPath {
                subpaths: vec![SubPath {
                    nodes: vec![Node::corner(0.0, 0.0), Node::corner(20.0, 0.0)],
                    closed: false,
                }],
            }),
            10.0,
            10.0,
        );
        let l2 = VectorObject::new(
            "L2",
            ShapeKind::Path(VectorPath {
                subpaths: vec![SubPath {
                    nodes: vec![Node::corner(20.0, 0.0), Node::corner(20.0, 15.0)],
                    closed: false,
                }],
            }),
            10.0,
            10.0,
        );
        let joined = join_open_curves(&[l1, l2], 1.0).expect("join");
        if let ShapeKind::Path(ref vp) = joined.shape {
            assert_eq!(vp.subpaths[0].nodes.len(), 3);
        }

        // 4. Imposition sheet (A3+ 329x483mm)
        let (_sheet, cols, rows, total) =
            build_imposition_sheet(&doc, 329.0, 483.0, 3.0, 5.0, true, &[], &fonts)
                .expect("imposition");
        assert!(cols >= 3 && rows >= 8 && total == cols * rows);

        // 5. Extra Bitmap effects (Posterize, Duotone, Vignette)
        let mut bd = BitmapData {
            width_px: 4,
            height_px: 4,
            width_mm: 20.0,
            height_mm: 20.0,
            rgba: vec![128, 128, 128, 255].repeat(16),
        };
        apply_bitmap_effect(&mut bd, BitmapAdjustOp::Posterize { levels: 3 });
        apply_bitmap_effect(
            &mut bd,
            BitmapAdjustOp::Duotone {
                dark: Color::rgb(10, 20, 60),
                light: Color::rgb(255, 220, 120),
            },
        );
        apply_bitmap_effect(&mut bd, BitmapAdjustOp::Vignette { strength: 0.5 });
        assert_eq!(bd.rgba.len(), 64);
    }
}
