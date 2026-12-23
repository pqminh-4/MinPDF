//! Group C message handlers & async worker pipelines for `MinPdfApp`:
//! - Native Windows GDI Print (`Ctrl+P`)
//! - Export PNG/JPG/WebP (Single & ZIP), Images -> PDF, Markdown / HTML / Plain Text
//! - Split-View, View Layout Modes (Continuous / Single / 2-Page Spread), Fit Width/Page, Temp View Rotate
//! - Search Flags (Case / Whole-Word / Regex), Typography + OS Font Picker, Duplicate (`Ctrl+D`), Insert Image, Measurements
//! - Embedded Attachments (`/Names /EmbeddedFiles`)
//! - Visual Page Organizer (Reorder, Duplicate, Insert External PDF)
//! - Watermark & Header/Footer/Bates Studio
//! - Native AcroForm Studio (Fill, Design, Export/Import JSON, Flatten)
//! - Visual e-Signature Vault (Draw, Type, Upload + Auto White-BG Removal, Stamp)
//! - Offline Vietnamese + English WinRT OCR & Sandwich PDF (`3 Tr`)

use crate::app::{Message, MinPdfApp, ModalKind};
use crate::models::{AnnotationItem, NormRect, PageDesc, PaperTheme, RightInspectorTab};
use crate::ocr::{
    fallback_ocr_pack_dir, inspect_ocr_environment, recognize_rgba_page_winrt,
    verify_and_install_fallback_pack,
};
use crate::pdfium::PdfiumDocument;
use crate::print::{print_pdf_with_native_dialog, PrintJobOptions};
use crate::vault::{
    import_signature_image_auto_transparent, rasterize_drawn_signature_png, save_signature_vault,
    SavedVisualSignature,
};
use iced::Task;
use image::{ImageFormat, RgbaImage};
use minpdf_core::export_import::{
    add_embedded_attachment, build_zip_archive, export_pages_to_html, export_pages_to_markdown,
    extract_embedded_attachment, images_to_pdf_buffer, remove_embedded_attachment, ImagePageFit,
    ImageToPdfInput,
};
use minpdf_core::forms::{
    add_acroform_field, export_acroform_json, fill_acroform_fields, parse_acroform_json,
    AcroFormFillValue, NewAcroFormFieldDto,
};
use minpdf_core::layout_stamps::{
    apply_header_footer_bates, apply_watermark_to_pdf, HeaderFooterBatesRequest, WatermarkRequest,
};
use minpdf_core::overlay::embed_sandwich_ocr_text_layer;
use minpdf_core::structure::merge_pdf_buffers_with_passwords;
use minpdf_ui::widgets::parse_hex_color;
use std::fs;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

impl MinPdfApp {
    pub(crate) fn reload_active_tab_bytes(
        &mut self,
        tab_id: u64,
        new_bytes: Vec<u8>,
        toast_msg: String,
    ) -> Task<Message> {
        let pwd = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(|t| t.password.clone());
        match PdfiumDocument::load(new_bytes, pwd.as_deref()) {
            Ok(doc) => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.doc = Arc::new(doc);
                    tab.reset_pages_from_doc();
                    tab.mark_edited();
                    tab.signed_clean_revision = None;
                    tab.refresh_security_telemetry();
                }
                let t1 = self.schedule_render_active_tab(true, true);
                let t2 = self.set_toast(toast_msg);
                Task::batch([t1, t2])
            }
            Err(e) => {
                let msg = self.tr(
                    &format!("Lỗi nạp lại tài liệu PDF: {e}"),
                    &format!("Failed reloading transformed PDF: {e}"),
                );
                self.set_toast(msg)
            }
        }
    }

    pub(crate) fn handle_group_c_message(&mut self, msg: Message) -> Task<Message> {
        match msg {
            // ── 5A: Native Windows GDI Print ─────────────────────────────────────────
            Message::PrintActivePdf => {
                let Some((doc, pages, title)) = self
                    .active_tab()
                    .map(|t| (Arc::clone(&t.doc), t.pages.clone(), t.name.clone()))
                else {
                    return Task::none();
                };
                self.busy_label = Some(self.tr(
                    "Đang mở hộp thoại in Windows...",
                    "Opening Windows Print dialog...",
                ));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            print_pdf_with_native_dialog(
                                &doc,
                                &pages,
                                &PrintJobOptions {
                                    doc_title: title,
                                    page_numbers_1based: Vec::new(),
                                    fit_to_page: true,
                                    auto_rotate: true,
                                    target_dpi: 300,
                                },
                            )
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Print worker failed: {e}")))
                    },
                    Message::PrintCompleted,
                )
            }
            Message::PrintCompleted(res) => {
                self.busy_label = None;
                match res {
                    Ok(0) => Task::none(),
                    Ok(n) => {
                        let m = self.tr(
                            &format!("Đã gửi {n} trang tới máy in Windows (300 DPI)."),
                            &format!("Sent {n} page(s) to Windows print spooler (300 DPI)."),
                        );
                        self.set_toast(m)
                    }
                    Err(e) => {
                        let m = self.tr(&format!("Lỗi in PDF: {e}"), &format!("Print error: {e}"));
                        self.set_toast(m)
                    }
                }
            }

            // ── 5A: Export PDF -> PNG / JPG / WebP (Single or ZIP) ───────────────────
            Message::ExportImages { format, dpi } => {
                let Some((doc, pages, name)) = self
                    .active_tab()
                    .map(|t| (Arc::clone(&t.doc), t.pages.clone(), t.name.clone()))
                else {
                    return Task::none();
                };
                let vis_pages: Vec<PageDesc> = pages.into_iter().filter(|p| !p.deleted).collect();
                if vis_pages.is_empty() {
                    return Task::none();
                }
                let stem = name.trim_end_matches(".pdf").trim_end_matches(".PDF");
                let ext = format.to_ascii_lowercase();
                let is_multi = vis_pages.len() > 1;
                let default_file = if is_multi {
                    format!("{stem}_{dpi}dpi_{ext}.zip")
                } else {
                    format!("{stem}_p1_{dpi}dpi.{ext}")
                };
                let Some(dest) = rfd::FileDialog::new()
                    .set_file_name(&default_file)
                    .save_file()
                else {
                    return Task::none();
                };
                self.busy_label = Some(self.tr(
                    &format!("Đang xuất ảnh {} ({dpi} DPI)...", ext.to_uppercase()),
                    &format!("Exporting {} images ({dpi} DPI)...", ext.to_uppercase()),
                ));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || -> Result<String, String> {
                            let img_fmt = match ext.as_str() {
                                "jpg" | "jpeg" => ImageFormat::Jpeg,
                                "webp" => ImageFormat::WebP,
                                _ => ImageFormat::Png,
                            };
                            let mut rendered_entries: Vec<(String, Vec<u8>)> = Vec::new();
                            for (i, desc) in vis_pages.iter().enumerate() {
                                let rot = desc.rotation_delta.rem_euclid(360);
                                let swap = rot == 90 || rot == 270;
                                let w_pt = if swap { desc.height_pt } else { desc.width_pt };
                                let h_pt = if swap { desc.width_pt } else { desc.height_pt };
                                let pw = ((w_pt / 72.0) * dpi as f64).round().clamp(240.0, 5000.0)
                                    as u32;
                                let ph = ((h_pt / 72.0) * dpi as f64).round().clamp(240.0, 5000.0)
                                    as u32;
                                let (rw, rh, rgba) = if let Some(src) = desc.source_page {
                                    doc.render_page_rgba(
                                        src - 1,
                                        pw,
                                        ph,
                                        rot,
                                        PaperTheme::Original,
                                    )?
                                } else {
                                    (pw, ph, vec![255u8; (pw * ph * 4) as usize])
                                };
                                let rgba_img = RgbaImage::from_raw(rw, rh, rgba)
                                    .ok_or_else(|| "Failed wrapping rendered RGBA".to_string())?;
                                let mut buf = Vec::new();
                                if img_fmt == ImageFormat::Jpeg {
                                    image::DynamicImage::ImageRgba8(rgba_img)
                                        .to_rgb8()
                                        .write_to(&mut Cursor::new(&mut buf), ImageFormat::Jpeg)
                                        .map_err(|e| format!("JPEG encode failed: {e}"))?;
                                } else {
                                    rgba_img
                                        .write_to(&mut Cursor::new(&mut buf), img_fmt)
                                        .map_err(|e| format!("Image encode failed: {e}"))?;
                                }
                                rendered_entries.push((format!("page_{:03}.{ext}", i + 1), buf));
                            }
                            if rendered_entries.len() == 1 {
                                fs::write(&dest, &rendered_entries[0].1)
                                    .map_err(|e| format!("Write image failed: {e}"))?;
                            } else {
                                let zip = build_zip_archive(&rendered_entries)?;
                                fs::write(&dest, &zip)
                                    .map_err(|e| format!("Write ZIP failed: {e}"))?;
                            }
                            Ok(format!(
                                "{} ({} trang)",
                                dest.file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("export"),
                                rendered_entries.len()
                            ))
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Export worker error: {e}")))
                    },
                    Message::ExportOpCompleted,
                )
            }
            Message::ImagesToPdfDialog => {
                let Some(paths) = rfd::FileDialog::new()
                    .add_filter("Images (PNG, JPG, WebP)", &["png", "jpg", "jpeg", "webp"])
                    .pick_files()
                else {
                    return Task::none();
                };
                if paths.is_empty() {
                    return Task::none();
                }
                let mut inputs = Vec::new();
                for p in &paths {
                    match fs::read(p) {
                        Ok(bytes) => inputs.push(ImageToPdfInput {
                            bytes,
                            fit: ImagePageFit::FitA4,
                            margin_pt: 24.0,
                        }),
                        Err(e) => {
                            let m = self.tr(
                                &format!("Không đọc được ảnh {}: {e}", p.display()),
                                &format!("Failed reading image {}: {e}", p.display()),
                            );
                            return self.set_toast(m);
                        }
                    }
                }
                match images_to_pdf_buffer(&inputs) {
                    Ok(pdf) => {
                        self.active_modal = None;
                        let (_, t1) =
                            self.open_pdf_bytes("Images_Combined.pdf".to_string(), None, pdf);
                        let msg = self.tr(
                            &format!("Đã tạo PDF từ {} ảnh PNG/JPG/WebP!", inputs.len()),
                            &format!("Created PDF from {} image(s)!", inputs.len()),
                        );
                        Task::batch([t1, self.set_toast(msg)])
                    }
                    Err(e) => {
                        let m = self.tr(
                            &format!("Lỗi tạo PDF từ ảnh: {e}"),
                            &format!("Images->PDF error: {e}"),
                        );
                        self.set_toast(m)
                    }
                }
            }
            Message::ExportTextFormat(fmt) => {
                let Some((doc, pages, ocr_map, title)) = self.active_tab().map(|t| {
                    (
                        Arc::clone(&t.doc),
                        t.pages.clone(),
                        t.ocr_text_by_page.clone(),
                        t.name.clone(),
                    )
                }) else {
                    return Task::none();
                };
                let stem = title.trim_end_matches(".pdf").trim_end_matches(".PDF");
                let ext = match fmt.as_str() {
                    "md" => "md",
                    "html" => "html",
                    _ => "txt",
                };
                let Some(dest) = rfd::FileDialog::new()
                    .set_file_name(format!("{stem}.{ext}"))
                    .save_file()
                else {
                    return Task::none();
                };
                let pages_txt = doc.extract_all_pages_text(&pages, &ocr_map);
                let out_str = match ext {
                    "md" => export_pages_to_markdown(stem, &pages_txt),
                    "html" => export_pages_to_html(stem, &pages_txt),
                    _ => pages_txt
                        .into_iter()
                        .map(|(p, t)| format!("=== Page {p} ===\n{t}\n"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                };
                match fs::write(&dest, out_str) {
                    Ok(_) => {
                        let fname = dest
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("export");
                        let m = self.tr(
                            &format!("Đã xuất nội dung văn bản: {fname}"),
                            &format!("Exported document text: {fname}"),
                        );
                        self.set_toast(m)
                    }
                    Err(e) => self.set_toast(format!("Export failed: {e}")),
                }
            }
            Message::ExportOpCompleted(res) => {
                self.busy_label = None;
                match res {
                    Ok(summary) => {
                        let m = self.tr(
                            &format!("Đã xuất thành công: {summary}"),
                            &format!("Exported successfully: {summary}"),
                        );
                        self.set_toast(m)
                    }
                    Err(e) => {
                        let m =
                            self.tr(&format!("Lỗi xuất tệp: {e}"), &format!("Export error: {e}"));
                        self.set_toast(m)
                    }
                }
            }

            // ── 5A: Split-View, View Modes, Fit Width/Page, Temp Rotate, Search Flags ─
            Message::ToggleSplitView => {
                if self.tabs.len() < 2 {
                    self.split_view_active = false;
                    let m = self.tr(
                        "Mở ít nhất 2 tab PDF để bật Split-View so sánh song song!",
                        "Open at least 2 PDF tabs to enable side-by-side Split-View!",
                    );
                    return self.set_toast(m);
                }
                self.split_view_active = !self.split_view_active;
                if self.split_view_active {
                    let other = (0..self.tabs.len())
                        .find(|&i| i != self.active_tab_idx)
                        .unwrap_or(0);
                    self.split_second_tab_idx = Some(other);
                    let m = self.tr(
                        "Đã bật Split-View so sánh 2 tài liệu song song (Ctrl+\\).",
                        "Enabled side-by-side Split-View comparison (Ctrl+\\).",
                    );
                    return self.set_toast(m);
                }
                Task::none()
            }
            Message::SelectSplitSecondTab(idx) => {
                if idx < self.tabs.len() {
                    self.split_second_tab_idx = Some(idx);
                }
                Task::none()
            }
            Message::CycleViewLayoutMode => {
                self.view_layout_mode = self.view_layout_mode.next();
                let lbl = self.view_layout_mode.label(self.is_vietnamese);
                let m = self.tr(&format!("Chế độ xem: {lbl}"), &format!("View mode: {lbl}"));
                self.set_toast(m)
            }
            Message::FitWidth => self.update(Message::ZoomFit),
            Message::FitPage => {
                let target_zoom = self
                    .active_tab()
                    .and_then(|tab| {
                        tab.pages
                            .iter()
                            .filter(|p| !p.deleted)
                            .nth(tab.current_page.saturating_sub(1))
                            .map(|d| {
                                let rot =
                                    (d.rotation_delta + tab.view_rotation_delta).rem_euclid(360);
                                let (pw, ph) = if rot == 90 || rot == 270 {
                                    (d.height_pt as f32, d.width_pt as f32)
                                } else {
                                    (d.width_pt as f32, d.height_pt as f32)
                                };
                                let reserved_w = self.dock_state.reserved_left_gutter()
                                    + if self.left_dock_open { 184.0 } else { 0.0 }
                                    + if self.right_inspector_open {
                                        300.0
                                    } else {
                                        0.0
                                    }
                                    + 72.0;
                                let avail_w = (self.window_size.width - reserved_w).max(320.0);
                                let avail_h = (self.window_size.height - 150.0).max(280.0);
                                let zw = avail_w / (pw.max(200.0) * 1.02);
                                let zh = avail_h / (ph.max(200.0) * 1.02);
                                zw.min(zh).clamp(0.45, 2.2)
                            })
                    })
                    .unwrap_or(0.85);
                let new_z = target_zoom;
                if let Some(tab) = self.active_tab_mut() {
                    tab.zoom = new_z;
                }
                self.schedule_render_active_tab(false, true)
            }
            Message::RotateViewTemp(delta) => {
                let deg = if let Some(tab) = self.active_tab_mut() {
                    tab.view_rotation_delta = (tab.view_rotation_delta + delta).rem_euclid(360);
                    tab.view_rotation_delta
                } else {
                    return Task::none();
                };
                let t1 = self.schedule_render_active_tab(false, true);
                let m = self.tr(
                    &format!("Xoay góc nhìn tạm thời: {deg}° (không sửa tệp gốc)"),
                    &format!("Temporary view rotation: {deg}° (file unmodified)"),
                );
                Task::batch([t1, self.set_toast(m)])
            }
            Message::SearchToggleCase(v) => {
                self.search_case_sensitive = v;
                if !self.search_query.trim().is_empty() {
                    return self.update(Message::RunSearch);
                }
                Task::none()
            }
            Message::SearchToggleWholeWord(v) => {
                self.search_whole_word = v;
                if !self.search_query.trim().is_empty() {
                    return self.update(Message::RunSearch);
                }
                Task::none()
            }
            Message::SearchToggleRegex(v) => {
                self.search_use_regex = v;
                if !self.search_query.trim().is_empty() {
                    return self.update(Message::RunSearch);
                }
                Task::none()
            }

            // ── 5B: Duplicate, Insert Image, Measurements, Typography & OS Fonts ─────
            Message::DuplicateSelectedItem => {
                let new_id = self.alloc_id();
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(sel_id) = tab.selected_item_id {
                        if let Some(te) = tab.text_edits.iter().find(|t| t.id == sel_id).cloned() {
                            tab.push_undo();
                            let mut dup = te;
                            dup.id = new_id;
                            dup.erase_orig_rect = None;
                            dup.rect.x = (dup.rect.x + 0.025).min(0.95 - dup.rect.w);
                            dup.rect.y = (dup.rect.y + 0.025).min(0.95 - dup.rect.h);
                            tab.text_edits.push(dup);
                            tab.selected_item_id = Some(new_id);
                        } else if let Some(ann) =
                            tab.annotations.iter().find(|a| a.id == sel_id).cloned()
                        {
                            tab.push_undo();
                            let mut dup = ann;
                            dup.id = new_id;
                            dup.native_obj_num = None;
                            if let Some(r) = &mut dup.rect {
                                r.x = (r.x + 0.025).min(0.95 - r.w);
                                r.y = (r.y + 0.025).min(0.95 - r.h);
                            }
                            for r in &mut dup.quad_rects {
                                r.x = (r.x + 0.025).min(0.95 - r.w);
                                r.y = (r.y + 0.025).min(0.95 - r.h);
                            }
                            for pt in &mut dup.points {
                                pt[0] = (pt[0] + 0.025).min(0.98);
                                pt[1] = (pt[1] + 0.025).min(0.98);
                            }
                            tab.annotations.push(dup);
                            tab.selected_item_id = Some(new_id);
                        }
                    }
                }
                Task::none()
            }
            Message::InsertImageOverlayDialog => {
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("Image (PNG, JPG, WebP)", &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
                else {
                    return Task::none();
                };
                match fs::read(&path) {
                    Ok(bytes) => {
                        let fname = path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Image")
                            .to_string();
                        let id = self.alloc_id();
                        let cur_page = self.active_tab().map(|t| t.current_page).unwrap_or(1);
                        if let Some(tab) = self.active_tab_mut() {
                            tab.push_undo();
                            tab.annotations.push(AnnotationItem {
                                id,
                                page_number: cur_page,
                                kind: "image_stamp".to_string(),
                                color_hex: "#38BDF8".to_string(),
                                opacity: 1.0,
                                stroke_width: 1.5,
                                dashed: false,
                                rect: Some(NormRect {
                                    x: 0.25,
                                    y: 0.25,
                                    w: 0.32,
                                    h: 0.20,
                                }),
                                quad_rects: Vec::new(),
                                points: Vec::new(),
                                text: format!("🖼 {fname}"),
                                native_obj_num: None,
                                author: String::new(),
                                replies: Vec::new(),
                                image_bytes: Some(bytes),
                            });
                            tab.selected_item_id = Some(id);
                        }
                        let m = self.tr(
                            &format!(
                                "Đã chèn ảnh {fname} lên trang {cur_page} (kéo để di chuyển)."
                            ),
                            &format!(
                                "Inserted image {fname} on page {cur_page} (drag to position)."
                            ),
                        );
                        self.set_toast(m)
                    }
                    Err(e) => self.set_toast(format!("Image read failed: {e}")),
                }
            }
            Message::CycleMeasureUnit => {
                self.measure_unit = self.measure_unit.next();
                Task::none()
            }
            Message::MeasureScaleChanged(v) => {
                self.measure_scale_input = v;
                Task::none()
            }
            Message::ToggleTextItalic => {
                self.text_italic = !self.text_italic;
                let v = self.text_italic;
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            tab.push_undo();
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                te.italic = v;
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::ToggleTextUnderline => {
                self.text_underline = !self.text_underline;
                let v = self.text_underline;
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            tab.push_undo();
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                te.underline = v;
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::ToggleTextStrike => {
                self.text_strike = !self.text_strike;
                let v = self.text_strike;
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            tab.push_undo();
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                te.strike = v;
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::CycleTextAlign => {
                self.text_align = match self.text_align.as_str() {
                    "left" => "center".to_string(),
                    "center" => "right".to_string(),
                    _ => "left".to_string(),
                };
                let al = self.text_align.clone();
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            tab.push_undo();
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                te.align = al;
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::SelectTextSystemFont(path) => {
                self.active_font_path = path.clone();
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            tab.push_undo();
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                te.font_path = path;
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::ToggleTextBgFill => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            tab.push_undo();
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                if te.bg_color_hex.is_some() {
                                    te.bg_color_hex = None;
                                    te.border_color_hex = None;
                                    te.border_width = 0.0;
                                } else {
                                    te.bg_color_hex = Some("#FFFFFF".to_string());
                                    te.border_color_hex = Some("#94A3B8".to_string());
                                    te.border_width = 1.0;
                                }
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::TextRotationDelta(deg) => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            tab.push_undo();
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                te.rotation_deg = (te.rotation_deg + deg).rem_euclid(360.0);
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::AnnotFilterChanged(q) => {
                self.annot_filter_query = q;
                Task::none()
            }
            Message::ExportAnnotationsFormat(fmt) => {
                let Some((name, anns)) = self
                    .active_tab()
                    .map(|t| (t.name.clone(), t.annotations.clone()))
                else {
                    return Task::none();
                };
                let stem = name.trim_end_matches(".pdf").trim_end_matches(".PDF");
                let ext = if fmt == "json" { "json" } else { "md" };
                let Some(dest) = rfd::FileDialog::new()
                    .set_file_name(format!("{stem}_annotations.{ext}"))
                    .save_file()
                else {
                    return Task::none();
                };
                let content = if ext == "json" {
                    serde_json::to_string_pretty(&anns).unwrap_or_else(|_| "[]".into())
                } else {
                    let mut md = format!("# Annotations — {name}\n\n");
                    for a in &anns {
                        md.push_str(&format!(
                            "- **Page {} [{}]** ({}): {}\n",
                            a.page_number,
                            a.kind,
                            a.color_hex,
                            if a.text.trim().is_empty() {
                                "(shape)"
                            } else {
                                a.text.trim()
                            }
                        ));
                        for r in &a.replies {
                            md.push_str(&format!("  - *Reply ({})*: {}\n", r.author, r.text));
                        }
                    }
                    md
                };
                match fs::write(&dest, content) {
                    Ok(_) => {
                        let m = self.tr(
                            &format!("Đã xuất {} chú thích ({ext}).", anns.len()),
                            &format!("Exported {} annotation(s) ({ext}).", anns.len()),
                        );
                        self.set_toast(m)
                    }
                    Err(e) => self.set_toast(format!("Export failed: {e}")),
                }
            }

            // ── 5A: Embedded Attachments (`/Names /EmbeddedFiles`) ───────────────────
            Message::AddAttachmentDialog => {
                let Some((tab_id, raw, pwd)) = self
                    .active_tab()
                    .map(|t| (t.id, t.doc.raw_bytes().to_vec(), t.password.clone()))
                else {
                    return Task::none();
                };
                let Some(path) = rfd::FileDialog::new().pick_file() else {
                    return Task::none();
                };
                let fname = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("attachment.bin")
                    .to_string();
                let Ok(payload) = fs::read(&path) else {
                    return self.set_toast("Failed reading attachment file");
                };
                let toast_msg = self.tr(
                    &format!("Đã đính kèm tệp vào PDF: {fname}"),
                    &format!("Attached file into PDF: {fname}"),
                );
                self.busy_label =
                    Some(self.tr("Đang nhúng tệp đính kèm...", "Embedding attachment..."));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            add_embedded_attachment(&raw, pwd.as_deref(), &fname, "", &payload)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Attachment worker error: {e}")))
                    },
                    move |result| Message::AttachmentOpCompleted {
                        tab_id,
                        toast_msg,
                        result,
                    },
                )
            }
            Message::ExtractAttachment(obj_num) => {
                let Some((raw, pwd)) = self
                    .active_tab()
                    .map(|t| (t.doc.raw_bytes().to_vec(), t.password.clone()))
                else {
                    return Task::none();
                };
                match extract_embedded_attachment(&raw, pwd.as_deref(), obj_num) {
                    Ok((fname, data)) => {
                        if let Some(dest) = rfd::FileDialog::new().set_file_name(&fname).save_file()
                        {
                            match fs::write(&dest, data) {
                                Ok(_) => {
                                    let m = self.tr(
                                        &format!("Đã trích xuất tệp đính kèm: {fname}"),
                                        &format!("Extracted attachment: {fname}"),
                                    );
                                    return self.set_toast(m);
                                }
                                Err(e) => return self.set_toast(format!("Save failed: {e}")),
                            }
                        }
                        Task::none()
                    }
                    Err(e) => self.set_toast(format!("Extract attachment error: {e}")),
                }
            }
            Message::RemoveAttachment(obj_num) => {
                let Some((tab_id, raw, pwd)) = self
                    .active_tab()
                    .map(|t| (t.id, t.doc.raw_bytes().to_vec(), t.password.clone()))
                else {
                    return Task::none();
                };
                let toast_msg = self.tr(
                    "Đã gỡ tệp đính kèm khỏi PDF.",
                    "Removed embedded attachment.",
                );
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            remove_embedded_attachment(&raw, pwd.as_deref(), obj_num)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Attachment worker error: {e}")))
                    },
                    move |result| Message::AttachmentOpCompleted {
                        tab_id,
                        toast_msg,
                        result,
                    },
                )
            }
            Message::AttachmentOpCompleted {
                tab_id,
                toast_msg,
                result,
            } => {
                self.busy_label = None;
                match result {
                    Ok(bytes) => self.reload_active_tab_bytes(tab_id, bytes, toast_msg),
                    Err(e) => self.set_toast(format!("Attachment error: {e}")),
                }
            }

            // ── 5C: Visual Page Organizer ────────────────────────────────────────────
            Message::MovePageOrder { page_num, delta } => {
                let moved = if let Some(tab) = self.active_tab_mut() {
                    let vis_indices: Vec<usize> = tab
                        .pages
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| !p.deleted)
                        .map(|(i, _)| i)
                        .collect();
                    let cur_pos = page_num.saturating_sub(1);
                    let target_pos = cur_pos as isize + delta;
                    if cur_pos < vis_indices.len()
                        && target_pos >= 0
                        && (target_pos as usize) < vis_indices.len()
                    {
                        tab.push_undo();
                        let a = vis_indices[cur_pos];
                        let b = vis_indices[target_pos as usize];
                        tab.pages.swap(a, b);
                        let p_a = cur_pos + 1;
                        let p_b = target_pos as usize + 1;
                        for ann in &mut tab.annotations {
                            if ann.page_number == p_a {
                                ann.page_number = p_b;
                            } else if ann.page_number == p_b {
                                ann.page_number = p_a;
                            }
                        }
                        for te in &mut tab.text_edits {
                            if te.page_number == p_a {
                                te.page_number = p_b;
                            } else if te.page_number == p_b {
                                te.page_number = p_a;
                            }
                        }
                        tab.current_page = p_b;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if moved {
                    return self.schedule_render_active_tab(true, true);
                }
                Task::none()
            }
            Message::DuplicatePage(page_num) => {
                let duplicated = if let Some(tab) = self.active_tab_mut() {
                    let vis_indices: Vec<usize> = tab
                        .pages
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| !p.deleted)
                        .map(|(i, _)| i)
                        .collect();
                    let pos = page_num.saturating_sub(1);
                    if let Some(&real_idx) = vis_indices.get(pos) {
                        tab.push_undo();
                        let copy = tab.pages[real_idx].clone();
                        tab.pages.insert(real_idx + 1, copy);
                        for ann in &mut tab.annotations {
                            if ann.page_number > page_num {
                                ann.page_number += 1;
                            }
                        }
                        for te in &mut tab.text_edits {
                            if te.page_number > page_num {
                                te.page_number += 1;
                            }
                        }
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if duplicated {
                    let t1 = self.schedule_render_active_tab(true, true);
                    let m = self.tr(
                        &format!("Đã nhân bản trang {page_num}."),
                        &format!("Duplicated page {page_num}."),
                    );
                    return Task::batch([t1, self.set_toast(m)]);
                }
                Task::none()
            }
            Message::InsertExternalPdfPagesDialog => {
                let Some((tab_id, raw, pwd)) = self
                    .active_tab()
                    .map(|t| (t.id, t.doc.raw_bytes().to_vec(), t.password.clone()))
                else {
                    return Task::none();
                };
                let Some(ext_path) = rfd::FileDialog::new()
                    .add_filter("PDF", &["pdf"])
                    .pick_file()
                else {
                    return Task::none();
                };
                let Ok(ext_bytes) = fs::read(&ext_path) else {
                    return self.set_toast("Failed reading external PDF");
                };
                let toast_msg = self.tr(
                    "Đã chèn các trang từ tệp PDF ngoài vào cuối tài liệu!",
                    "Appended pages from external PDF!",
                );
                self.busy_label = Some(self.tr("Đang chèn trang PDF...", "Inserting PDF pages..."));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            merge_pdf_buffers_with_passwords(
                                &[raw, ext_bytes],
                                &[pwd.as_deref(), None],
                            )
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Insert PDF worker failed: {e}")))
                    },
                    move |result| Message::PdfTransformCompleted {
                        tab_id,
                        toast_msg,
                        result,
                    },
                )
            }

            // ── 5C: Watermark & Header/Footer/Bates Studio ───────────────────────────
            Message::WatermarkTextChanged(v) => {
                self.wm_text = v;
                Task::none()
            }
            Message::WatermarkOpacityDelta(d) => {
                self.wm_opacity = (self.wm_opacity + d).clamp(0.05, 0.90);
                Task::none()
            }
            Message::WatermarkAngleDelta(d) => {
                self.wm_angle = (self.wm_angle + d).clamp(-180.0, 180.0);
                Task::none()
            }
            Message::WatermarkToggleTile(v) => {
                self.wm_tile_grid = v;
                Task::none()
            }
            Message::WatermarkToggleOver(v) => {
                self.wm_over_content = v;
                Task::none()
            }
            Message::PickWatermarkImageDialog => {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Logo (PNG, JPG, WebP)", &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
                {
                    if let Ok(bytes) = fs::read(p) {
                        self.wm_image_bytes = Some(bytes);
                    }
                }
                Task::none()
            }
            Message::ClearWatermarkImage => {
                self.wm_image_bytes = None;
                Task::none()
            }
            Message::ApplyWatermarkNow => {
                let Some((tab_id, raw, pwd)) = self
                    .active_tab()
                    .map(|t| (t.id, t.doc.raw_bytes().to_vec(), t.password.clone()))
                else {
                    return Task::none();
                };
                let req = WatermarkRequest {
                    text: self.wm_text.clone(),
                    image_bytes: self.wm_image_bytes.clone(),
                    font_size: 44.0,
                    color_hex: self.stroke_color.clone(),
                    opacity: self.wm_opacity as f64,
                    angle_deg: self.wm_angle as f64,
                    tile_grid: self.wm_tile_grid,
                    over_content: self.wm_over_content,
                    page_numbers: Vec::new(),
                    password: pwd,
                };
                let toast_msg = self.tr(
                    "Đã áp dụng Watermark lên toàn bộ tài liệu!",
                    "Applied Watermark across document!",
                );
                self.busy_label =
                    Some(self.tr("Đang đóng dấu Watermark...", "Applying Watermark..."));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || apply_watermark_to_pdf(&raw, &req))
                            .await
                            .unwrap_or_else(|e| Err(format!("Watermark worker failed: {e}")))
                    },
                    move |result| Message::PdfTransformCompleted {
                        tab_id,
                        toast_msg,
                        result,
                    },
                )
            }
            Message::HfTopLeftChanged(v) => {
                self.hf_top_left = v;
                Task::none()
            }
            Message::HfTopRightChanged(v) => {
                self.hf_top_right = v;
                Task::none()
            }
            Message::HfBottomLeftChanged(v) => {
                self.hf_bottom_left = v;
                Task::none()
            }
            Message::HfBottomCenterChanged(v) => {
                self.hf_bottom_center = v;
                Task::none()
            }
            Message::HfBottomRightChanged(v) => {
                self.hf_bottom_right = v;
                Task::none()
            }
            Message::BatesPrefixChanged(v) => {
                self.bates_prefix = v;
                Task::none()
            }
            Message::BatesStartChanged(v) => {
                self.bates_start_input = v;
                Task::none()
            }
            Message::ApplyHeaderFooterBatesNow => {
                let Some((tab_id, raw, pwd)) = self
                    .active_tab()
                    .map(|t| (t.id, t.doc.raw_bytes().to_vec(), t.password.clone()))
                else {
                    return Task::none();
                };
                let bates_start = self.bates_start_input.trim().parse::<u64>().unwrap_or(1);
                let req = HeaderFooterBatesRequest {
                    top_left: self.hf_top_left.clone(),
                    top_center: String::new(),
                    top_right: self.hf_top_right.clone(),
                    bottom_left: self.hf_bottom_left.clone(),
                    bottom_center: self.hf_bottom_center.clone(),
                    bottom_right: self.hf_bottom_right.clone(),
                    font_size: 9.5,
                    color_hex: "#475569".to_string(),
                    margin_pt: 24.0,
                    bates_prefix: self.bates_prefix.clone(),
                    bates_start,
                    bates_digits: 6,
                    page_numbers: Vec::new(),
                    password: pwd,
                };
                let toast_msg = self.tr(
                    "Đã gắn Header/Footer & Số Bates thành công!",
                    "Applied Headers/Footers & Bates numbering!",
                );
                self.busy_label = Some(self.tr(
                    "Đang gắn Header/Footer/Bates...",
                    "Applying Header/Footer/Bates...",
                ));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || apply_header_footer_bates(&raw, &req))
                            .await
                            .unwrap_or_else(|e| Err(format!("Bates worker failed: {e}")))
                    },
                    move |result| Message::PdfTransformCompleted {
                        tab_id,
                        toast_msg,
                        result,
                    },
                )
            }
            Message::PdfTransformCompleted {
                tab_id,
                toast_msg,
                result,
            } => {
                self.busy_label = None;
                match result {
                    Ok(bytes) => {
                        self.active_modal = None;
                        self.reload_active_tab_bytes(tab_id, bytes, toast_msg)
                    }
                    Err(e) => self.set_toast(format!("PDF transform error: {e}")),
                }
            }

            // ── 5C: Native AcroForm Studio ───────────────────────────────────────────
            Message::FormFieldTextChanged { name, value } => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(f) = tab.form_fields.iter_mut().find(|f| f.name == name) {
                        f.value = value;
                    }
                }
                Task::none()
            }
            Message::FormFieldCheckToggled { name, checked } => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(f) = tab.form_fields.iter_mut().find(|f| f.name == name) {
                        f.checked = checked;
                        f.value = if checked {
                            f.on_state.clone()
                        } else {
                            "Off".to_string()
                        };
                    }
                }
                Task::none()
            }
            Message::SaveAcroForm { flatten } => {
                let Some((tab_id, raw, pwd, updates)) = self.active_tab().map(|t| {
                    let vals: Vec<AcroFormFillValue> = t
                        .form_fields
                        .iter()
                        .map(|f| AcroFormFillValue {
                            name: f.name.clone(),
                            value: f.value.clone(),
                            checked: f.checked,
                        })
                        .collect();
                    (t.id, t.doc.raw_bytes().to_vec(), t.password.clone(), vals)
                }) else {
                    return Task::none();
                };
                let toast_msg = if flatten {
                    self.tr(
                        "Đã làm phẳng (Flatten) biểu mẫu AcroForm!",
                        "Flattened AcroForm fields onto pages!",
                    )
                } else {
                    self.tr(
                        "Đã ghi dữ liệu AcroForm vào PDF!",
                        "Saved AcroForm values into PDF!",
                    )
                };
                self.busy_label = Some(self.tr("Đang xử lý AcroForm...", "Updating AcroForm..."));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            fill_acroform_fields(&raw, pwd.as_deref(), &updates, flatten)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("AcroForm worker failed: {e}")))
                    },
                    move |result| Message::PdfTransformCompleted {
                        tab_id,
                        toast_msg,
                        result,
                    },
                )
            }
            Message::ExportAcroFormJson => {
                let Some((name, fields)) = self
                    .active_tab()
                    .map(|t| (t.name.clone(), t.form_fields.clone()))
                else {
                    return Task::none();
                };
                let Ok(json) = export_acroform_json(&fields) else {
                    return self.set_toast("Failed serializing AcroForm JSON");
                };
                let stem = name.trim_end_matches(".pdf").trim_end_matches(".PDF");
                if let Some(dest) = rfd::FileDialog::new()
                    .set_file_name(format!("{stem}_form.json"))
                    .save_file()
                {
                    if fs::write(&dest, json).is_ok() {
                        let m = self.tr("Đã xuất dữ liệu Form JSON.", "Exported AcroForm JSON.");
                        return self.set_toast(m);
                    }
                }
                Task::none()
            }
            Message::ImportAcroFormJsonDialog => {
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .pick_file()
                else {
                    return Task::none();
                };
                let Ok(txt) = fs::read_to_string(&path) else {
                    return self.set_toast("Failed reading JSON");
                };
                match parse_acroform_json(&txt) {
                    Ok(vals) => {
                        let mut applied = 0usize;
                        if let Some(tab) = self.active_tab_mut() {
                            for v in vals {
                                if let Some(f) =
                                    tab.form_fields.iter_mut().find(|f| f.name == v.name)
                                {
                                    f.value = v.value;
                                    f.checked = v.checked;
                                    applied += 1;
                                }
                            }
                        }
                        let m = self.tr(
                            &format!("Đã nạp {applied} trường Form từ JSON (bấm Lưu Form để ghi vào PDF)."),
                            &format!("Imported {applied} form field(s) from JSON (click Save Form to commit)."),
                        );
                        self.set_toast(m)
                    }
                    Err(e) => self.set_toast(format!("JSON import error: {e}")),
                }
            }
            Message::NewFormNameChanged(v) => {
                self.new_form_name = v;
                Task::none()
            }
            Message::NewFormKindSelected(k) => {
                self.new_form_kind = k;
                Task::none()
            }
            Message::NewFormOptionsChanged(v) => {
                self.new_form_options = v;
                Task::none()
            }
            Message::AddDesignedFormField => {
                let Some((tab_id, raw, pwd, page_num, existing_count)) =
                    self.active_tab().map(|t| {
                        (
                            t.id,
                            t.doc.raw_bytes().to_vec(),
                            t.password.clone(),
                            t.current_page as u32,
                            t.form_fields.len(),
                        )
                    })
                else {
                    return Task::none();
                };
                let y = (0.14 + (existing_count % 10) as f64 * 0.068).min(0.86);
                let opts: Vec<String> = self
                    .new_form_options
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                let rect = match self.new_form_kind {
                    minpdf_core::forms::AcroFieldKind::Checkbox => [0.12, y, 0.036, 0.028],
                    _ => [0.12, y, 0.36, 0.042],
                };
                let dto = NewAcroFormFieldDto {
                    name: self.new_form_name.trim().to_string(),
                    kind: self.new_form_kind.clone(),
                    page_number: page_num,
                    rect_norm: rect,
                    default_value: String::new(),
                    options: opts,
                    multiline: false,
                };
                let toast_msg = self.tr(
                    &format!("Đã thêm trường Form '{}' lên trang {page_num}!", dto.name),
                    &format!("Added Form field '{}' on page {page_num}!", dto.name),
                );
                self.right_inspector_tab = RightInspectorTab::Forms;
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            add_acroform_field(&raw, pwd.as_deref(), &dto)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Form Designer error: {e}")))
                    },
                    move |result| Message::PdfTransformCompleted {
                        tab_id,
                        toast_msg,
                        result,
                    },
                )
            }

            // ── 5C: Visual e-Signature Vault ─────────────────────────────────────────
            Message::SigPadStrokeCommitted(pts) => {
                self.sig_pad_strokes.push(pts);
                Task::none()
            }
            Message::SigPadClear => {
                self.sig_pad_strokes.clear();
                Task::none()
            }
            Message::SigPadColorChanged(c) => {
                self.sig_pad_color = c;
                Task::none()
            }
            Message::SigVaultLabelChanged(v) => {
                self.sig_vault_label = v;
                Task::none()
            }
            Message::SigVaultTypedTextChanged(v) => {
                self.sig_vault_typed_text = v;
                Task::none()
            }
            Message::SigVaultSaveDrawn => {
                let col = parse_hex_color(&self.sig_pad_color);
                let rgb = [
                    (col.r * 255.0).round() as u8,
                    (col.g * 255.0).round() as u8,
                    (col.b * 255.0).round() as u8,
                ];
                match rasterize_drawn_signature_png(&self.sig_pad_strokes, rgb, 480, 160) {
                    Ok(png) => {
                        let id = self.alloc_id();
                        let label = if self.sig_vault_label.trim().is_empty() {
                            format!("Signature #{id}")
                        } else {
                            self.sig_vault_label.trim().to_string()
                        };
                        self.sig_vault.push(SavedVisualSignature {
                            id,
                            label: label.clone(),
                            kind: "drawn".to_string(),
                            png_bytes: png,
                            typed_text: String::new(),
                            ink_color_hex: self.sig_pad_color.clone(),
                        });
                        save_signature_vault(&self.sig_vault);
                        self.sig_pad_strokes.clear();
                        let m = self.tr(
                            &format!("Đã lưu chữ ký vẽ tay '{label}' vào Két!"),
                            &format!("Saved drawn signature '{label}' to Vault!"),
                        );
                        self.set_toast(m)
                    }
                    Err(e) => self.set_toast(e),
                }
            }
            Message::SigVaultSaveTyped => {
                let txt = self.sig_vault_typed_text.trim().to_string();
                if txt.is_empty() {
                    return self.set_toast("Type signature text first");
                }
                let id = self.alloc_id();
                let label = if self.sig_vault_label.trim().is_empty() {
                    txt.clone()
                } else {
                    self.sig_vault_label.trim().to_string()
                };
                self.sig_vault.push(SavedVisualSignature {
                    id,
                    label: label.clone(),
                    kind: "typed".to_string(),
                    png_bytes: Vec::new(),
                    typed_text: txt,
                    ink_color_hex: self.sig_pad_color.clone(),
                });
                save_signature_vault(&self.sig_vault);
                let m = self.tr(
                    &format!("Đã lưu chữ ký dạng chữ '{label}' vào Két!"),
                    &format!("Saved typed signature '{label}' to Vault!"),
                );
                self.set_toast(m)
            }
            Message::SigVaultUploadImage => {
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("Signature Image", &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
                else {
                    return Task::none();
                };
                let Ok(raw) = fs::read(&path) else {
                    return self.set_toast("Failed reading image");
                };
                match import_signature_image_auto_transparent(&raw) {
                    Ok(png) => {
                        let id = self.alloc_id();
                        let label = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Uploaded Signature")
                            .to_string();
                        self.sig_vault.push(SavedVisualSignature {
                            id,
                            label: label.clone(),
                            kind: "image".to_string(),
                            png_bytes: png,
                            typed_text: String::new(),
                            ink_color_hex: self.sig_pad_color.clone(),
                        });
                        save_signature_vault(&self.sig_vault);
                        let m = self.tr(
                            &format!("Đã nhập ảnh chữ ký '{label}' & tự tách nền trắng!"),
                            &format!("Imported signature '{label}' with auto white-BG removal!"),
                        );
                        self.set_toast(m)
                    }
                    Err(e) => self.set_toast(format!("Signature image error: {e}")),
                }
            }
            Message::SigVaultStampOntoPage(sig_id) => {
                let Some(sig) = self.sig_vault.iter().find(|s| s.id == sig_id).cloned() else {
                    return Task::none();
                };
                let ann_id = self.alloc_id();
                let cur_page = self.active_tab().map(|t| t.current_page).unwrap_or(1);
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    if sig.kind == "typed" {
                        tab.annotations.push(AnnotationItem {
                            id: ann_id,
                            page_number: cur_page,
                            kind: "stamp".to_string(),
                            color_hex: sig.ink_color_hex,
                            opacity: 0.96,
                            stroke_width: 1.5,
                            dashed: false,
                            rect: Some(NormRect {
                                x: 0.60,
                                y: 0.78,
                                w: 0.28,
                                h: 0.06,
                            }),
                            quad_rects: Vec::new(),
                            points: Vec::new(),
                            text: sig.typed_text,
                            native_obj_num: None,
                            author: String::new(),
                            replies: Vec::new(),
                            image_bytes: None,
                        });
                    } else {
                        tab.annotations.push(AnnotationItem {
                            id: ann_id,
                            page_number: cur_page,
                            kind: "image_stamp".to_string(),
                            color_hex: sig.ink_color_hex,
                            opacity: 1.0,
                            stroke_width: 1.4,
                            dashed: false,
                            rect: Some(NormRect {
                                x: 0.60,
                                y: 0.76,
                                w: 0.28,
                                h: 0.09,
                            }),
                            quad_rects: Vec::new(),
                            points: Vec::new(),
                            text: format!("✍ {}", sig.label),
                            native_obj_num: None,
                            author: String::new(),
                            replies: Vec::new(),
                            image_bytes: Some(sig.png_bytes),
                        });
                    }
                    tab.selected_item_id = Some(ann_id);
                }
                self.active_modal = None;
                let m = self.tr(
                    &format!(
                        "Đã dán chữ ký '{}' lên trang {cur_page} (kéo để chỉnh vị trí).",
                        sig.label
                    ),
                    &format!(
                        "Stamped signature '{}' onto page {cur_page} (drag to position).",
                        sig.label
                    ),
                );
                self.set_toast(m)
            }
            Message::SigVaultDelete(sig_id) => {
                self.sig_vault.retain(|s| s.id != sig_id);
                save_signature_vault(&self.sig_vault);
                Task::none()
            }

            // ── 5D: Offline Vietnamese + English WinRT OCR & Sandwich PDF ────────────
            Message::OcrLangChanged(lang) => {
                self.ocr_lang = lang;
                Task::none()
            }
            Message::RunOcrCurrentPage => self.launch_ocr_job(false),
            Message::RunOcrAllPages => self.launch_ocr_job(true),
            Message::CancelOcr => {
                self.ocr_cancel.store(true, Ordering::Relaxed);
                self.ocr_running = false;
                self.busy_label = None;
                let m = self.tr("Đã gửi tín hiệu hủy OCR.", "OCR cancellation requested.");
                self.set_toast(m)
            }
            Message::OcrCompleted { tab_id, result } => {
                self.ocr_running = false;
                self.busy_label = None;
                match result {
                    Ok(results) => {
                        let page_cnt = results.len();
                        let word_cnt: usize = results.iter().map(|r| r.words.len()).sum();
                        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                            for r in &results {
                                tab.ocr_text_by_page
                                    .insert(r.page_number as usize, r.full_text.clone());
                            }
                            tab.ocr_results = results;
                        }
                        let m = self.tr(
                            &format!("OCR WinRT hoàn tất: {page_cnt} trang · {word_cnt} từ! Bấm 'Nhúng Sandwich PDF' để tìm kiếm bằng Ctrl+F."),
                            &format!("WinRT OCR done: {page_cnt} page(s) · {word_cnt} words! Click 'Embed Sandwich PDF' for Ctrl+F search."),
                        );
                        self.set_toast(m)
                    }
                    Err(e) => {
                        let m = self.tr(&format!("Lỗi OCR: {e}"), &format!("OCR error: {e}"));
                        self.set_toast(m)
                    }
                }
            }
            Message::InstallFallbackOcrPackDialog => {
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("OCR Pack (.traineddata, .onnx)", &["traineddata", "onnx"])
                    .pick_file()
                else {
                    return Task::none();
                };
                let fname = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("vie.traineddata")
                    .to_string();
                let Ok(bytes) = fs::read(&path) else {
                    return self.set_toast("Failed reading OCR pack file");
                };
                let sha = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&bytes));
                let dest = fallback_ocr_pack_dir();
                match verify_and_install_fallback_pack(&dest, &fname, &bytes, &sha) {
                    Ok(_) => {
                        self.ocr_env = inspect_ocr_environment();
                        let m = self.tr(
                            &format!("Đã xác thực SHA-256 & cài gói OCR dự phòng: {fname}"),
                            &format!("Verified SHA-256 & installed fallback OCR pack: {fname}"),
                        );
                        self.set_toast(m)
                    }
                    Err(e) => self.set_toast(format!("OCR pack error: {e}")),
                }
            }
            Message::EmbedSandwichOcrNow => {
                let Some((tab_id, raw, pwd, layers)) = self.active_tab().map(|t| {
                    let ls: Vec<_> = t
                        .ocr_results
                        .iter()
                        .map(|r| r.to_sandwich_layer())
                        .collect();
                    (t.id, t.doc.raw_bytes().to_vec(), t.password.clone(), ls)
                }) else {
                    return Task::none();
                };
                if layers.is_empty() {
                    let m = self.tr(
                        "Hãy chạy nhận dạng OCR trước khi nhúng lớp chữ ẩn Sandwich PDF.",
                        "Run OCR first before embedding Sandwich PDF searchable text layer.",
                    );
                    return self.set_toast(m);
                }
                let count = layers.len();
                let toast_msg = self.tr(
                    &format!("Đã nhúng lớp chữ ẩn Sandwich PDF (3 Tr) cho {count} trang! Ctrl+F hoạt động ngay."),
                    &format!("Embedded searchable Sandwich PDF (3 Tr) layer on {count} page(s)!"),
                );
                self.busy_label = Some(self.tr(
                    "Đang nhúng lớp chữ Sandwich PDF...",
                    "Embedding Sandwich PDF layer...",
                ));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            embed_sandwich_ocr_text_layer(&raw, pwd.as_deref(), &layers)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Sandwich OCR worker failed: {e}")))
                    },
                    move |result| Message::PdfTransformCompleted {
                        tab_id,
                        toast_msg,
                        result,
                    },
                )
            }
            Message::ExportOcrMarkdown => {
                let Some((name, results)) = self
                    .active_tab()
                    .map(|t| (t.name.clone(), t.ocr_results.clone()))
                else {
                    return Task::none();
                };
                if results.is_empty() {
                    return self.set_toast("No OCR results yet");
                }
                let stem = name.trim_end_matches(".pdf").trim_end_matches(".PDF");
                let Some(dest) = rfd::FileDialog::new()
                    .set_file_name(format!("{stem}_ocr.md"))
                    .save_file()
                else {
                    return Task::none();
                };
                let pairs: Vec<(usize, String)> = results
                    .into_iter()
                    .map(|r| (r.page_number as usize, r.full_text))
                    .collect();
                let md = export_pages_to_markdown(&format!("{stem} (OCR)"), &pairs);
                match fs::write(&dest, md) {
                    Ok(_) => {
                        let m = self.tr(
                            "Đã xuất văn bản OCR sang Markdown.",
                            "Exported OCR text to Markdown.",
                        );
                        self.set_toast(m)
                    }
                    Err(e) => self.set_toast(format!("Save failed: {e}")),
                }
            }

            _ => Task::none(),
        }
    }

    fn launch_ocr_job(&mut self, all_pages: bool) -> Task<Message> {
        let Some((tab_id, doc, pages, cur_page)) = self
            .active_tab()
            .map(|t| (t.id, Arc::clone(&t.doc), t.pages.clone(), t.current_page))
        else {
            return Task::none();
        };
        let lang = self.ocr_lang.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.ocr_cancel = Arc::clone(&cancel);
        self.ocr_running = true;
        self.active_modal = Some(ModalKind::OcrStudio);
        self.busy_label = Some(self.tr(
            "Đang chạy OCR Tiếng Việt/Anh offline (Windows WinRT)...",
            "Running offline Windows WinRT OCR...",
        ));

        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let vis: Vec<(usize, PageDesc)> = pages
                        .into_iter()
                        .filter(|p| !p.deleted)
                        .enumerate()
                        .collect();
                    let targets: Vec<(usize, PageDesc)> = if all_pages {
                        vis
                    } else {
                        vis.into_iter()
                            .filter(|(idx, _)| idx + 1 == cur_page)
                            .collect()
                    };
                    let mut out = Vec::new();
                    for (idx, desc) in targets {
                        if cancel.load(Ordering::Relaxed) {
                            return Err("OCR cancelled by user".into());
                        }
                        let Some(src) = desc.source_page else {
                            continue;
                        };
                        let rot = desc.rotation_delta.rem_euclid(360);
                        let swap = rot == 90 || rot == 270;
                        let w_pt = if swap { desc.height_pt } else { desc.width_pt };
                        let h_pt = if swap { desc.width_pt } else { desc.height_pt };
                        // Render at crisp ~200 DPI for high-accuracy Vietnamese diacritic OCR
                        let pw = ((w_pt / 72.0) * 200.0).round().clamp(800.0, 2600.0) as u32;
                        let ph = ((h_pt / 72.0) * 200.0).round().clamp(800.0, 3200.0) as u32;
                        let (rw, rh, rgba) =
                            doc.render_page_rgba(src - 1, pw, ph, rot, PaperTheme::Original)?;
                        let page_res = recognize_rgba_page_winrt(
                            (idx + 1) as u32,
                            &rgba,
                            rw,
                            rh,
                            &lang,
                            &cancel,
                        )?;
                        out.push(page_res);
                    }
                    Ok(out)
                })
                .await
                .unwrap_or_else(|e| Err(format!("OCR worker failed: {e}")))
            },
            move |result| Message::OcrCompleted { tab_id, result },
        )
    }
}
