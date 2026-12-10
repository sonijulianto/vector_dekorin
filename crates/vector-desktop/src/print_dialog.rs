use std::process::Command;

use egui::{Color32, ColorImage, Key, Pos2, Rect, Stroke, TextureHandle, TextureOptions, Vec2};
use vector_core::{
    export_tiled_pdf, Document, FontEngine, Orientation, PageMargins, PaperSize, PrintArea,
    PrintPosition, PrintSettings,
};
use vector_render::render_bounds_rgba;

pub struct PrintDialogState {
    pub open: bool,
    pub settings: PrintSettings,
    pub printers: Vec<String>,
    pub selected_printer: String,
    pub printers_loaded: bool,
    preview_texture: Option<TextureHandle>,
    preview_dirty: bool,
    last_area: PrintArea,
}

impl Default for PrintDialogState {
    fn default() -> Self {
        Self {
            open: false,
            settings: PrintSettings::default(),
            printers: Vec::new(),
            selected_printer: "Default Printer".to_string(),
            printers_loaded: false,
            preview_texture: None,
            preview_dirty: true,
            last_area: PrintArea::AllObjects,
        }
    }
}

impl PrintDialogState {
    pub fn open_dialog(&mut self) {
        self.open = true;
        self.preview_dirty = true;
        if !self.printers_loaded {
            self.printers = discover_system_printers();
            self.printers_loaded = true;
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        doc: &Document,
        fonts: &FontEngine,
        status_message: &mut String,
    ) {
        if !self.open {
            return;
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.open = false;
            return;
        }

        let src = self.settings.source_bounds_mm(doc, fonts);
        if self.preview_dirty || self.preview_texture.is_none() || self.last_area != self.settings.area {
            let (w, h, rgba) = render_bounds_rgba(doc, fonts, src, 560);
            let img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            match &mut self.preview_texture {
                Some(tex) => tex.set(img, TextureOptions::LINEAR),
                None => {
                    self.preview_texture =
                        Some(ctx.load_texture("print_preview_tex", img, TextureOptions::LINEAR));
                }
            }
            self.last_area = self.settings.area;
            self.preview_dirty = false;
        }

        let layout = self.settings.compute_layout(src.width(), src.height());
        let mut open = true;
        let mut action: Option<&'static str> = None;

        egui::Window::new("Print — Vector Dekorin")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    // Left column: Print Settings (compact fixed width, NO vertical ui.separator()!)
                    ui.vertical(|ui| {
                        ui.set_width(310.0);
                        ui.label(egui::RichText::new("Printer & Paper").strong());
                        ui.horizontal(|ui| {
                            ui.label("Printer:");
                            egui::ComboBox::from_id_salt("print_printer_combo")
                                .width(210.0)
                                .selected_text(&self.selected_printer)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.selected_printer,
                                        "Default Printer".to_string(),
                                        "Default Printer",
                                    );
                                    for p in &self.printers {
                                        ui.selectable_value(&mut self.selected_printer, p.clone(), p);
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            ui.label("Paper:");
                            egui::ComboBox::from_id_salt("print_paper_combo")
                                .width(210.0)
                                .selected_text(self.settings.paper.label())
                                .show_ui(ui, |ui| {
                                    for ps in [
                                        PaperSize::A4,
                                        PaperSize::F4,
                                        PaperSize::Letter,
                                        PaperSize::A3,
                                    ] {
                                        ui.selectable_value(&mut self.settings.paper, ps, ps.label());
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            ui.label("Orientation:");
                            ui.selectable_value(
                                &mut self.settings.orientation,
                                Orientation::Portrait,
                                "Portrait",
                            );
                            ui.selectable_value(
                                &mut self.settings.orientation,
                                Orientation::Landscape,
                                "Landscape",
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("Copies:");
                            ui.add(egui::DragValue::new(&mut self.settings.copies).range(1..=99));
                            ui.checkbox(&mut self.settings.use_cmyk, "CMYK");
                        });

                        ui.add_space(6.0);
                        ui.label(egui::RichText::new("Margins (Word-style)").strong());
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(self.settings.margins == PageMargins::NONE, "None")
                                .clicked()
                            {
                                self.settings.margins = PageMargins::NONE;
                            }
                            if ui
                                .selectable_label(self.settings.margins == PageMargins::NARROW, "Narrow 5")
                                .clicked()
                            {
                                self.settings.margins = PageMargins::NARROW;
                            }
                            if ui
                                .selectable_label(self.settings.margins == PageMargins::NORMAL, "Normal 10")
                                .clicked()
                            {
                                self.settings.margins = PageMargins::NORMAL;
                            }
                            if ui
                                .selectable_label(self.settings.margins == PageMargins::WIDE, "Wide 20")
                                .clicked()
                            {
                                self.settings.margins = PageMargins::WIDE;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut self.settings.margins.top_mm)
                                    .speed(0.5)
                                    .range(0.0..=50.0)
                                    .prefix("T:")
                                    .suffix("mm"),
                            );
                            ui.add(
                                egui::DragValue::new(&mut self.settings.margins.bottom_mm)
                                    .speed(0.5)
                                    .range(0.0..=50.0)
                                    .prefix("B:")
                                    .suffix("mm"),
                            );
                            ui.add(
                                egui::DragValue::new(&mut self.settings.margins.left_mm)
                                    .speed(0.5)
                                    .range(0.0..=50.0)
                                    .prefix("L:")
                                    .suffix("mm"),
                            );
                            ui.add(
                                egui::DragValue::new(&mut self.settings.margins.right_mm)
                                    .speed(0.5)
                                    .range(0.0..=50.0)
                                    .prefix("R:")
                                    .suffix("mm"),
                            );
                        });

                        ui.add_space(6.0);
                        ui.label(egui::RichText::new("Area & Tiling (Split Multi-A4)").strong());
                        ui.horizontal(|ui| {
                            ui.label("Area:");
                            ui.selectable_value(
                                &mut self.settings.area,
                                PrintArea::AllObjects,
                                "All Objects",
                            );
                            ui.selectable_value(
                                &mut self.settings.area,
                                PrintArea::CurrentPage,
                                "Current Page",
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("Position:");
                            egui::ComboBox::from_id_salt("print_pos_combo")
                                .width(200.0)
                                .selected_text(self.settings.position.label())
                                .show_ui(ui, |ui| {
                                    for pos in [
                                        PrintPosition::TopLeft,
                                        PrintPosition::Center,
                                        PrintPosition::TopRight,
                                        PrintPosition::BottomLeft,
                                        PrintPosition::BottomRight,
                                    ] {
                                        ui.selectable_value(&mut self.settings.position, pos, pos.label());
                                    }
                                });
                        });

                        ui.checkbox(
                            &mut self.settings.tile_pages,
                            "Print Tiled Pages (Split Multi-A4)",
                        );
                        if self.settings.tile_pages {
                            ui.horizontal(|ui| {
                                ui.label("Overlap:");
                                ui.add(
                                    egui::DragValue::new(&mut self.settings.tile_overlap_mm)
                                        .speed(0.5)
                                        .range(0.0..=30.0)
                                        .suffix(" mm"),
                                );
                                ui.checkbox(&mut self.settings.tile_marks, "Tile Marks");
                            });
                        }

                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Artwork: {:.0} × {:.0} mm | Printable: {:.0} × {:.0} mm\nOutput: {} × {} = {} sheet(s) ({:.0} × {:.0} mm)",
                                src.width(),
                                src.height(),
                                layout.print_w_mm,
                                layout.print_h_mm,
                                layout.cols,
                                layout.rows,
                                layout.total_sheets(),
                                layout.sheet_w_mm,
                                layout.sheet_h_mm,
                            ))
                            .small(),
                        );
                    });

                    ui.add_space(12.0);

                    // Right column: Real Visual Tiled Print Preview
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "Live Print Preview ({} × {} = {} lembar)",
                                layout.cols,
                                layout.rows,
                                layout.total_sheets()
                            ))
                            .strong(),
                        );
                        let preview_size = Vec2::new(340.0, 290.0);
                        let (rect, _) = ui.allocate_exact_size(preview_size, egui::Sense::hover());
                        draw_tiled_preview(
                            ui,
                            rect,
                            src.width(),
                            src.height(),
                            &layout,
                            self.preview_texture.as_ref(),
                        );
                    });
                });

                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Print Now").clicked() {
                        action = Some("print");
                    }
                    if ui.button("Open in Preview").clicked() {
                        action = Some("preview");
                    }
                    if ui.button("Save Tiled PDF...").clicked() {
                        action = Some("save_pdf");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Cancel (Esc)").clicked() {
                            action = Some("cancel");
                        }
                    });
                });
            });

        if !open || action == Some("cancel") {
            self.open = false;
            return;
        }

        match action {
            Some("print") => {
                let pdf = export_tiled_pdf(doc, fonts, &self.settings);
                match send_pdf_to_printer(&pdf, &self.selected_printer, self.settings.copies) {
                    Ok(msg) => *status_message = msg,
                    Err(e) => *status_message = format!("Print error: {}", e),
                }
                self.open = false;
            }
            Some("preview") => {
                let pdf = export_tiled_pdf(doc, fonts, &self.settings);
                match open_pdf_in_preview(&pdf, &doc.name) {
                    Ok(msg) => *status_message = msg,
                    Err(e) => *status_message = format!("Preview error: {}", e),
                }
                self.open = false;
            }
            Some("save_pdf") => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("PDF Document", &["pdf"])
                    .set_file_name(format!("{}_tiled.pdf", doc.name))
                    .save_file()
                {
                    let pdf = export_tiled_pdf(doc, fonts, &self.settings);
                    match std::fs::write(&path, pdf) {
                        Ok(_) => {
                            *status_message = format!(
                                "Saved tiled PDF ({} pages): {}",
                                layout.total_sheets(),
                                path.display()
                            );
                        }
                        Err(e) => *status_message = format!("Save error: {}", e),
                    }
                    self.open = false;
                }
            }
            _ => {}
        }
    }
}

fn draw_tiled_preview(
    ui: &egui::Ui,
    rect: Rect,
    doc_w_mm: f64,
    doc_h_mm: f64,
    layout: &vector_core::TileLayout,
    preview_tex: Option<&TextureHandle>,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_rgb(28, 29, 34));
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(65, 68, 76)));

    let total_w = layout.total_w_mm.max(doc_w_mm).max(10.0);
    let total_h = layout.total_h_mm.max(doc_h_mm).max(10.0);

    let pad = 14.0_f32;
    let avail_w = (rect.width() - pad * 2.0).max(10.0);
    let avail_h = (rect.height() - pad * 2.0).max(10.0);
    let scale = (avail_w / total_w as f32).min(avail_h / total_h as f32);

    let ox = rect.center().x - (total_w as f32 * scale) / 2.0;
    let oy = rect.center().y - (total_h as f32 * scale) / 2.0;
    let to_screen = |x_mm: f64, y_mm: f64| -> Pos2 {
        Pos2::new(ox + x_mm as f32 * scale, oy + y_mm as f32 * scale)
    };

    // 1. White paper sheet backgrounds (printable area per tile)
    for r in 0..layout.rows {
        for c in 0..layout.cols {
            let tx = c as f64 * layout.step_x_mm;
            let ty = r as f64 * layout.step_y_mm;
            let tile_rect = Rect::from_min_max(
                to_screen(tx, ty),
                to_screen(tx + layout.print_w_mm, ty + layout.print_h_mm),
            );
            painter.rect_filled(tile_rect, 0.0, Color32::WHITE);
        }
    }

    // 2. Real rendered artwork
    let doc_rect = Rect::from_min_max(
        to_screen(layout.doc_origin_x_mm, layout.doc_origin_y_mm),
        to_screen(
            layout.doc_origin_x_mm + doc_w_mm,
            layout.doc_origin_y_mm + doc_h_mm,
        ),
    );
    if let Some(tex) = preview_tex {
        painter.image(
            tex.id(),
            doc_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    painter.rect_stroke(
        doc_rect,
        0.0,
        Stroke::new(1.2_f32, Color32::from_rgb(76, 175, 80)),
    );

    // 3. Tiled printable sheet borders & page number badges
    let mut page_num = 1usize;
    for r in 0..layout.rows {
        for c in 0..layout.cols {
            let tx = c as f64 * layout.step_x_mm;
            let ty = r as f64 * layout.step_y_mm;
            let tile_rect = Rect::from_min_max(
                to_screen(tx, ty),
                to_screen(tx + layout.print_w_mm, ty + layout.print_h_mm),
            );
            painter.rect_stroke(
                tile_rect,
                0.0,
                Stroke::new(1.2_f32, Color32::from_rgb(33, 150, 243)),
            );
            let badge = Rect::from_min_size(tile_rect.min + Vec2::new(2.0, 2.0), Vec2::new(16.0, 13.0));
            painter.rect_filled(badge, 2.0, Color32::from_rgba_unmultiplied(33, 150, 243, 220));
            painter.text(
                badge.center(),
                egui::Align2::CENTER_CENTER,
                format!("{}", page_num),
                egui::FontId::proportional(9.0),
                Color32::WHITE,
            );
            page_num += 1;
        }
    }
}

fn discover_system_printers() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("lpstat").arg("-a").output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                return text
                    .lines()
                    .filter_map(|line| line.split_whitespace().next())
                    .map(|s| s.to_string())
                    .collect();
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(out) = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Get-Printer | Select-Object -ExpandProperty Name",
            ])
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                return text
                    .lines()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
        }
    }
    Vec::new()
}

fn send_pdf_to_printer(pdf: &[u8], printer: &str, copies: u32) -> Result<String, String> {
    let tmp_path = std::env::temp_dir().join("vector_dekorin_print.pdf");
    std::fs::write(&tmp_path, pdf).map_err(|e| e.to_string())?;

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let mut cmd = Command::new("lpr");
        if printer != "Default Printer" && !printer.is_empty() {
            cmd.arg("-P").arg(printer);
        }
        cmd.arg("-#").arg(copies.max(1).to_string());
        cmd.arg(&tmp_path);
        let status = cmd.status().map_err(|e| e.to_string())?;
        if status.success() {
            Ok(format!("Sent to printer: {}", printer))
        } else {
            Err("lpr returned non-zero status".to_string())
        }
    }

    #[cfg(target_os = "windows")]
    {
        let _ = (printer, copies);
        Command::new("cmd")
            .args(["/C", "start", "", &tmp_path.to_string_lossy()])
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok("Opened PDF for printing".to_string())
    }
}

fn open_pdf_in_preview(pdf: &[u8], doc_name: &str) -> Result<String, String> {
    let safe_name = doc_name.replace(['/', '\\', ' '], "_");
    let tmp_path = std::env::temp_dir().join(format!("{}_print_preview.pdf", safe_name));
    std::fs::write(&tmp_path, pdf).map_err(|e| e.to_string())?;

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg("-a")
            .arg("Preview")
            .arg(&tmp_path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(format!("Opened in Preview: {}", tmp_path.display()))
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", &tmp_path.to_string_lossy()])
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(format!("Opened PDF preview: {}", tmp_path.display()))
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(&tmp_path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(format!("Opened PDF preview: {}", tmp_path.display()))
    }
}
