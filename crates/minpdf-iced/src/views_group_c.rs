//! Modular Group C UI Views & Modals for MinPDF Studio v3.2:
//! - Visual Page Organizer (`ModalKind::PageOrganizer`)
//! - Watermark & Header/Footer/Bates Studio (`ModalKind::WatermarkBates`)
//! - Visual e-Signature Vault (`ModalKind::SignatureVault`)
//! - Offline Vietnamese + English WinRT OCR & Sandwich PDF Studio (`ModalKind::OcrStudio`)
//! - Native AcroForm Studio Inspector (`RightInspectorTab::Forms`)
//! - Embedded Attachments Left-Dock Panel (`LeftDockMode::Attachments`)
//! - Export Studio Card (PNG/JPG/WebP 150/300/600 DPI, Images->PDF, MD/HTML/TXT, Native Print)

use crate::app::{DocumentTab, Message, MinPdfApp};
use crate::canvas_surface::SignaturePadCanvas;
use iced::alignment::Horizontal;
use iced::widget::{
    button, canvas, checkbox, column, container, image, row, scrollable, text, text_input, Space,
};
use iced::{Alignment, Color, Element, Length, Padding};
use minpdf_core::forms::AcroFieldKind;
use minpdf_ui::icons::{icon_tinted, IconKind};
use minpdf_ui::minstudio_ui::fonts::{
    DISPLAY_SEMIBOLD, MONO_MEDIUM, MONO_REGULAR, UI_MEDIUM, UI_SEMIBOLD,
};
use minpdf_ui::minstudio_ui::StudioTheme;
use minpdf_ui::theme::{
    cta_btn_style, danger_btn_style, ghost_btn_style, glass_input_style, glass_modal_style,
    glass_recessed_style, quiet_scrollable_style, soft_btn_style, status_card_style,
    studio_checkbox_style, StudioTokens,
};
use minpdf_ui::widgets::{h_divider, workstation_section_label};

pub fn build_attachments_dock_view<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    tab: &'a DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let mut list = column![button(
        text(if vi {
            "+ Đính kèm tệp"
        } else {
            "+ Attach File"
        })
        .font(UI_MEDIUM)
        .size(11.0)
        .color(t.text_primary),
    )
    .width(Length::Fill)
    .padding(Padding::from([6, 9]))
    .style(soft_btn_style(t))
    .on_press(Message::AddAttachmentDialog)]
    .spacing(6);

    if tab.attachments.is_empty() {
        list = list.push(
            text(if vi {
                "Chưa có tệp đính kèm (/EmbeddedFiles)."
            } else {
                "No embedded file attachments."
            })
            .size(10.8)
            .color(t.text_muted),
        );
    } else {
        for att in &tab.attachments {
            let kb = (att.size_bytes as f64) / 1024.0;
            list = list.push(
                container(
                    column![
                        text(att.name.as_str())
                            .font(UI_MEDIUM)
                            .size(10.8)
                            .color(t.text_primary),
                        row![
                            text(format!("{kb:.1} KB"))
                                .font(MONO_REGULAR)
                                .size(9.3)
                                .color(t.text_muted),
                            Space::new().width(Length::Fill),
                            button(
                                text(if vi { "Lưu" } else { "Save" })
                                    .font(MONO_MEDIUM)
                                    .size(9.3)
                                    .color(t.accent),
                            )
                            .padding(Padding::from([2, 6]))
                            .style(ghost_btn_style(t, false, 6.0))
                            .on_press(Message::ExtractAttachment(att.filespec_obj_num)),
                            button(icon_tinted(IconKind::Close, 9.5, t.text_muted))
                                .padding(2)
                                .style(ghost_btn_style(t, false, 6.0))
                                .on_press(Message::RemoveAttachment(att.filespec_obj_num)),
                        ]
                        .spacing(3)
                        .align_y(Alignment::Center),
                    ]
                    .spacing(3),
                )
                .width(Length::Fill)
                .padding(Padding::from([6, 8]))
                .style(glass_recessed_style(t, 8.0)),
            );
        }
    }

    scrollable(list)
        .height(Length::Fill)
        .style(quiet_scrollable_style(t))
        .into()
}

pub fn build_inspector_forms_view<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    _ms: StudioTheme,
    tab: &'a DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let mut fields_col = column![workstation_section_label(
        t,
        if vi {
            "BIỂU MẪU ACROFORM HIỆN CÓ"
        } else {
            "ACTIVE ACROFORM FIELDS"
        }
    )]
    .spacing(6);

    if tab.form_fields.is_empty() {
        fields_col = fields_col.push(
            text(if vi {
                "Tài liệu chưa có trường AcroForm. Hãy dùng Trình thiết kế bên dưới để tạo trường mới!"
            } else {
                "No AcroForm fields detected. Use the Form Field Designer below to add fields!"
            })
            .size(10.8)
            .color(t.text_muted),
        );
    } else {
        for f in &tab.form_fields {
            let fname = f.name.clone();
            let row_el: Element<'a, Message> = match f.kind {
                AcroFieldKind::Checkbox | AcroFieldKind::Radio => checkbox(f.checked)
                    .label(format!("{} (p.{})", f.name, f.page_number))
                    .size(14.0)
                    .text_size(11.0)
                    .style(studio_checkbox_style(t))
                    .on_toggle(move |checked| Message::FormFieldCheckToggled {
                        name: fname.clone(),
                        checked,
                    })
                    .into(),
                _ => column![
                    text(format!("{} · p.{}", f.name, f.page_number))
                        .font(MONO_MEDIUM)
                        .size(9.6)
                        .color(t.text_secondary),
                    text_input(
                        if f.options.is_empty() {
                            if vi {
                                "Nhập giá trị..."
                            } else {
                                "Enter value..."
                            }
                        } else {
                            "Choice value..."
                        },
                        &f.value,
                    )
                    .size(11.2)
                    .padding(Padding::from([5, 8]))
                    .style(glass_input_style(t))
                    .on_input(move |value| Message::FormFieldTextChanged {
                        name: fname.clone(),
                        value,
                    }),
                ]
                .spacing(2)
                .into(),
            };
            fields_col = fields_col.push(
                container(row_el)
                    .width(Length::Fill)
                    .padding(Padding::from([6, 8]))
                    .style(glass_recessed_style(t, 8.0)),
            );
        }

        fields_col = fields_col.push(
            row![
                button(
                    text(if vi { "Lưu Form" } else { "Save Form" })
                        .size(10.8)
                        .color(t.active_fg()),
                )
                .width(Length::Fill)
                .padding(Padding::from([6, 8]))
                .style(ghost_btn_style(t, true, 8.0))
                .on_press(Message::SaveAcroForm { flatten: false }),
                button(
                    text(if vi { "Làm phẳng" } else { "Flatten" })
                        .size(10.8)
                        .color(t.text_primary),
                )
                .width(Length::Fill)
                .padding(Padding::from([6, 8]))
                .style(soft_btn_style(t))
                .on_press(Message::SaveAcroForm { flatten: true }),
            ]
            .spacing(5),
        );
    }

    let json_row = row![
        button(
            text(if vi { "Xuất JSON" } else { "Export JSON" })
                .size(10.2)
                .color(t.text_primary),
        )
        .width(Length::Fill)
        .padding(Padding::from([5, 7]))
        .style(soft_btn_style(t))
        .on_press(Message::ExportAcroFormJson),
        button(
            text(if vi { "Nhập JSON" } else { "Import JSON" })
                .size(10.2)
                .color(t.text_primary),
        )
        .width(Length::Fill)
        .padding(Padding::from([5, 7]))
        .style(soft_btn_style(t))
        .on_press(Message::ImportAcroFormJsonDialog),
    ]
    .spacing(5);

    let kind_btn = |lbl: &'a str, k: AcroFieldKind| {
        let act = app.new_form_kind == k;
        button(text(lbl).font(MONO_MEDIUM).size(9.2).color(if act {
            t.active_fg()
        } else {
            t.text_secondary
        }))
        .width(Length::Fill)
        .padding(Padding::from([4, 4]))
        .style(ghost_btn_style(t, act, 6.0))
        .on_press(Message::NewFormKindSelected(k))
    };

    let designer = column![
        workstation_section_label(
            t,
            if vi {
                "THIẾT KẾ TRƯỜNG FORM MỚI"
            } else {
                "FORM FIELD DESIGNER"
            }
        ),
        text_input(
            if vi {
                "Tên trường (VD: HoTen)"
            } else {
                "Field name (e.g. FullName)"
            },
            &app.new_form_name,
        )
        .size(11.0)
        .padding(Padding::from([5, 8]))
        .style(glass_input_style(t))
        .on_input(Message::NewFormNameChanged),
        row![
            kind_btn("Text", AcroFieldKind::Text),
            kind_btn("Check", AcroFieldKind::Checkbox),
            kind_btn("Drop", AcroFieldKind::Choice),
            kind_btn("Sig", AcroFieldKind::Signature),
        ]
        .spacing(3),
        if app.new_form_kind == AcroFieldKind::Choice {
            Element::from(
                text_input(
                    if vi {
                        "Tùy chọn (phẩy ngăn cách)"
                    } else {
                        "Options (comma separated)"
                    },
                    &app.new_form_options,
                )
                .size(10.8)
                .padding(Padding::from([5, 8]))
                .style(glass_input_style(t))
                .on_input(Message::NewFormOptionsChanged),
            )
        } else {
            Space::new().height(0).into()
        },
        button(
            container(
                text(if vi {
                    "+ Thêm trường lên trang hiện tại"
                } else {
                    "+ Add Field to Current Page"
                })
                .font(UI_SEMIBOLD)
                .size(10.8)
                .color(t.accent_fg),
            )
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([7, 10]))
        .style(cta_btn_style(t))
        .on_press(Message::AddDesignedFormField),
    ]
    .spacing(6);

    column![fields_col, json_row, h_divider(t), designer]
        .spacing(9)
        .width(Length::Fill)
        .into()
}

pub fn build_export_studio_card<'a>(app: &'a MinPdfApp, t: StudioTokens) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    container(
        column![
            text(if vi {
                "IN BẢN ĐỊA WINDOWS GDI & XUẤT ĐA ĐỊNH DẠNG"
            } else {
                "WINDOWS GDI PRINT & MULTI-FORMAT EXPORT"
            })
            .size(10.5)
            .font(MONO_MEDIUM)
            .color(t.accent),
            row![
                button(
                    text(if vi {
                        "In PDF (Ctrl+P)"
                    } else {
                        "Print PDF (Ctrl+P)"
                    })
                    .size(11.5)
                    .color(t.accent_fg),
                )
                .padding(Padding::from([7, 12]))
                .style(cta_btn_style(t))
                .on_press(Message::PrintActivePdf),
                button(
                    text(if vi {
                        "Ảnh → PDF"
                    } else {
                        "Images → PDF"
                    })
                    .size(11.5)
                    .color(t.text_primary),
                )
                .padding(Padding::from([7, 12]))
                .style(soft_btn_style(t))
                .on_press(Message::ImagesToPdfDialog),
                button(text("PNG 300 DPI").size(11.2).color(t.text_primary))
                    .padding(Padding::from([7, 10]))
                    .style(soft_btn_style(t))
                    .on_press(Message::ExportImages {
                        format: "png".into(),
                        dpi: 300,
                    }),
                button(text("JPG 150 DPI").size(11.2).color(t.text_primary))
                    .padding(Padding::from([7, 10]))
                    .style(soft_btn_style(t))
                    .on_press(Message::ExportImages {
                        format: "jpg".into(),
                        dpi: 150,
                    }),
                button(text("WebP 300 DPI").size(11.2).color(t.text_primary))
                    .padding(Padding::from([7, 10]))
                    .style(soft_btn_style(t))
                    .on_press(Message::ExportImages {
                        format: "webp".into(),
                        dpi: 300,
                    }),
            ]
            .spacing(6),
            row![
                button(text("Markdown (.md)").size(11.2).color(t.text_primary))
                    .padding(Padding::from([6, 11]))
                    .style(soft_btn_style(t))
                    .on_press(Message::ExportTextFormat("md".into())),
                button(text("HTML5 (.html)").size(11.2).color(t.text_primary))
                    .padding(Padding::from([6, 11]))
                    .style(soft_btn_style(t))
                    .on_press(Message::ExportTextFormat("html".into())),
                button(text("Plain Text (.txt)").size(11.2).color(t.text_primary))
                    .padding(Padding::from([6, 11]))
                    .style(soft_btn_style(t))
                    .on_press(Message::ExportTextFormat("txt".into())),
            ]
            .spacing(6),
        ]
        .spacing(8),
    )
    .padding(14)
    .style(glass_recessed_style(t, 14.0))
    .into()
}

pub fn build_page_organizer_modal<'a>(app: &'a MinPdfApp, t: StudioTokens) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let mut grid = column![].spacing(8);

    if let Some(tab) = app.active_tab() {
        let vis: Vec<(usize, &crate::models::PageDesc)> = tab
            .pages
            .iter()
            .filter(|p| !p.deleted)
            .enumerate()
            .collect();
        for chunk in vis.chunks(4) {
            let mut r = row![].spacing(10);
            for (idx, desc) in chunk {
                let pnum = idx + 1;
                let preview: Element<'a, Message> = if let Some(h) = tab.thumbnails.get(&pnum) {
                    image(h.clone())
                        .width(Length::Fixed(108.0))
                        .height(Length::Fixed(138.0))
                        .content_fit(iced::ContentFit::Contain)
                        .into()
                } else {
                    container(
                        text(if desc.source_page.is_none() {
                            "A4"
                        } else {
                            "PDF"
                        })
                        .font(MONO_MEDIUM)
                        .size(12.0)
                        .color(t.text_muted),
                    )
                    .width(Length::Fixed(108.0))
                    .height(Length::Fixed(138.0))
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .style(glass_recessed_style(t, 6.0))
                    .into()
                };
                let card = container(
                    column![
                        preview,
                        text(format!("{} {pnum}", if vi { "Trang" } else { "Page" }))
                            .font(UI_SEMIBOLD)
                            .size(11.0)
                            .color(t.text_primary),
                        row![
                            button(text("◀").size(10.0))
                                .padding(Padding::from([2, 5]))
                                .style(soft_btn_style(t))
                                .on_press(Message::MovePageOrder {
                                    page_num: pnum,
                                    delta: -1,
                                }),
                            button(text("▶").size(10.0))
                                .padding(Padding::from([2, 5]))
                                .style(soft_btn_style(t))
                                .on_press(Message::MovePageOrder {
                                    page_num: pnum,
                                    delta: 1,
                                }),
                            button(text("⧉").size(10.0))
                                .padding(Padding::from([2, 5]))
                                .style(soft_btn_style(t))
                                .on_press(Message::DuplicatePage(pnum)),
                            button(icon_tinted(IconKind::RotateCw, 10.0, t.text_primary))
                                .padding(Padding::from([3, 5]))
                                .style(soft_btn_style(t))
                                .on_press(Message::RotatePage(pnum)),
                            button(icon_tinted(IconKind::Close, 10.0, t.ms.danger_text))
                                .padding(Padding::from([3, 5]))
                                .style(ghost_btn_style(t, false, 6.0))
                                .on_press(Message::DeletePage(pnum)),
                        ]
                        .spacing(3),
                    ]
                    .spacing(6)
                    .align_x(Alignment::Center),
                )
                .padding(8)
                .style(glass_recessed_style(t, 10.0));
                r = r.push(card);
            }
            grid = grid.push(r);
        }
    }

    container(
        column![
            row![
                text(if vi {
                    "Trình Sắp Xếp & Tổ Chức Trang (Page Organizer)"
                } else {
                    "Visual Page Organizer"
                })
                .size(16.0)
                .font(DISPLAY_SEMIBOLD)
                .color(t.text_primary),
                Space::new().width(Length::Fill),
                button(
                    text(if vi {
                        "+ Trang trắng A4"
                    } else {
                        "+ Blank A4"
                    })
                    .size(11.2)
                    .color(t.text_primary),
                )
                .padding(Padding::from([6, 10]))
                .style(soft_btn_style(t))
                .on_press(Message::InsertBlankPage),
                button(
                    text(if vi {
                        "+ Chèn PDF ngoài"
                    } else {
                        "+ Insert External PDF"
                    })
                    .size(11.2)
                    .color(t.accent_fg),
                )
                .padding(Padding::from([6, 10]))
                .style(cta_btn_style(t))
                .on_press(Message::InsertExternalPdfPagesDialog),
                button(icon_tinted(IconKind::Close, 14.0, t.text_muted))
                    .padding(6)
                    .style(ghost_btn_style(t, false, 8.0))
                    .on_press(Message::CloseModal),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            scrollable(grid)
                .height(Length::Fixed(420.0))
                .style(quiet_scrollable_style(t)),
        ]
        .spacing(12),
    )
    .width(Length::Fixed(660.0))
    .padding(18)
    .style(glass_modal_style(t))
    .into()
}

pub fn build_watermark_bates_modal<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    container(
        column![
            row![
                text(if vi {
                    "Watermark, Header/Footer & Đánh Số Bates"
                } else {
                    "Watermark, Headers/Footers & Bates Numbering"
                })
                .size(15.5)
                .font(DISPLAY_SEMIBOLD)
                .color(t.text_primary),
                Space::new().width(Length::Fill),
                button(icon_tinted(IconKind::Close, 14.0, t.text_muted))
                    .padding(6)
                    .style(ghost_btn_style(t, false, 8.0))
                    .on_press(Message::CloseModal),
            ]
            .align_y(Alignment::Center),
            container(
                column![
                    text(if vi {
                        "WATERMARK CHỮ / LOGO"
                    } else {
                        "TEXT / LOGO WATERMARK"
                    })
                    .font(MONO_MEDIUM)
                    .size(10.2)
                    .color(t.accent),
                    text_input("BẢO MẬT / CONFIDENTIAL", &app.wm_text)
                        .size(12.0)
                        .padding(Padding::from([7, 10]))
                        .style(glass_input_style(t))
                        .on_input(Message::WatermarkTextChanged),
                    row![
                        text(format!(
                            "{}: {:.0}% · {}: {:.0}°",
                            if vi { "Độ mờ" } else { "Opacity" },
                            app.wm_opacity * 100.0,
                            if vi { "Góc" } else { "Angle" },
                            app.wm_angle
                        ))
                        .font(MONO_REGULAR)
                        .size(10.5)
                        .color(t.text_secondary),
                        Space::new().width(Length::Fill),
                        button(text("-10%").size(10.5))
                            .padding(Padding::from([3, 7]))
                            .style(soft_btn_style(t))
                            .on_press(Message::WatermarkOpacityDelta(-0.10)),
                        button(text("+10%").size(10.5))
                            .padding(Padding::from([3, 7]))
                            .style(soft_btn_style(t))
                            .on_press(Message::WatermarkOpacityDelta(0.10)),
                        button(text("↺ -15°").size(10.5))
                            .padding(Padding::from([3, 7]))
                            .style(soft_btn_style(t))
                            .on_press(Message::WatermarkAngleDelta(-15.0)),
                        button(text("↻ +15°").size(10.5))
                            .padding(Padding::from([3, 7]))
                            .style(soft_btn_style(t))
                            .on_press(Message::WatermarkAngleDelta(15.0)),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                    row![
                        checkbox(app.wm_tile_grid)
                            .label(if vi {
                                "Lưới lặp 3×3"
                            } else {
                                "3×3 Tile Grid"
                            })
                            .size(14.0)
                            .text_size(11.2)
                            .style(studio_checkbox_style(t))
                            .on_toggle(Message::WatermarkToggleTile),
                        checkbox(app.wm_over_content)
                            .label(if vi {
                                "Đè lên trên nội dung"
                            } else {
                                "Over page content"
                            })
                            .size(14.0)
                            .text_size(11.2)
                            .style(studio_checkbox_style(t))
                            .on_toggle(Message::WatermarkToggleOver),
                        Space::new().width(Length::Fill),
                        button(
                            text(if app.wm_image_bytes.is_some() {
                                if vi {
                                    "Xóa Logo"
                                } else {
                                    "Clear Logo"
                                }
                            } else if vi {
                                "Chọn ảnh Logo..."
                            } else {
                                "Pick Logo..."
                            })
                            .size(11.0),
                        )
                        .padding(Padding::from([5, 9]))
                        .style(soft_btn_style(t))
                        .on_press(if app.wm_image_bytes.is_some() {
                            Message::ClearWatermarkImage
                        } else {
                            Message::PickWatermarkImageDialog
                        }),
                        button(
                            text(if vi {
                                "Áp dụng Watermark"
                            } else {
                                "Apply Watermark"
                            })
                            .size(11.5)
                            .color(t.accent_fg),
                        )
                        .padding(Padding::from([6, 12]))
                        .style(cta_btn_style(t))
                        .on_press(Message::ApplyWatermarkNow),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                ]
                .spacing(8),
            )
            .padding(13)
            .style(glass_recessed_style(t, 12.0)),
            container(
                column![
                    text(if vi {
                        "HEADER / FOOTER & SỐ BATES ({page}, {total}, {date}, {bates})"
                    } else {
                        "HEADER / FOOTER & BATES ({page}, {total}, {date}, {bates})"
                    })
                    .font(MONO_MEDIUM)
                    .size(10.2)
                    .color(t.accent),
                    row![
                        text_input("Top Left", &app.hf_top_left)
                            .size(11.5)
                            .padding(Padding::from([6, 9]))
                            .style(glass_input_style(t))
                            .on_input(Message::HfTopLeftChanged),
                        text_input("Top Right ({date})", &app.hf_top_right)
                            .size(11.5)
                            .padding(Padding::from([6, 9]))
                            .style(glass_input_style(t))
                            .on_input(Message::HfTopRightChanged),
                    ]
                    .spacing(8),
                    row![
                        text_input("Bottom Left ({bates})", &app.hf_bottom_left)
                            .size(11.5)
                            .padding(Padding::from([6, 9]))
                            .style(glass_input_style(t))
                            .on_input(Message::HfBottomLeftChanged),
                        text_input(
                            "Bottom Center (Trang {page}/{total})",
                            &app.hf_bottom_center
                        )
                        .size(11.5)
                        .padding(Padding::from([6, 9]))
                        .style(glass_input_style(t))
                        .on_input(Message::HfBottomCenterChanged),
                        text_input("Bottom Right", &app.hf_bottom_right)
                            .size(11.5)
                            .padding(Padding::from([6, 9]))
                            .style(glass_input_style(t))
                            .on_input(Message::HfBottomRightChanged),
                    ]
                    .spacing(8),
                    row![
                        text(if vi {
                            "Tiền tố Bates:"
                        } else {
                            "Bates Prefix:"
                        })
                        .size(11.2)
                        .color(t.text_secondary),
                        text_input("MIN-", &app.bates_prefix)
                            .width(Length::Fixed(90.0))
                            .size(11.5)
                            .padding(Padding::from([5, 8]))
                            .style(glass_input_style(t))
                            .on_input(Message::BatesPrefixChanged),
                        text(if vi { "Số đầu:" } else { "Start #:" })
                            .size(11.2)
                            .color(t.text_secondary),
                        text_input("1", &app.bates_start_input)
                            .width(Length::Fixed(72.0))
                            .size(11.5)
                            .padding(Padding::from([5, 8]))
                            .style(glass_input_style(t))
                            .on_input(Message::BatesStartChanged),
                        Space::new().width(Length::Fill),
                        button(
                            text(if vi {
                                "Gắn Header/Footer/Bates"
                            } else {
                                "Apply Header/Bates"
                            })
                            .size(11.5)
                            .color(t.accent_fg),
                        )
                        .padding(Padding::from([6, 12]))
                        .style(cta_btn_style(t))
                        .on_press(Message::ApplyHeaderFooterBatesNow),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                ]
                .spacing(8),
            )
            .padding(13)
            .style(glass_recessed_style(t, 12.0)),
        ]
        .spacing(12),
    )
    .width(Length::Fixed(620.0))
    .padding(18)
    .style(glass_modal_style(t))
    .into()
}

pub fn build_signature_vault_modal<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let pad: Element<'a, Message> = Element::from(
        canvas(SignaturePadCanvas {
            strokes: &app.sig_pad_strokes,
            ink_color_hex: &app.sig_pad_color,
        })
        .width(Length::Fill)
        .height(Length::Fixed(130.0)),
    )
    .map(Message::SigPadStrokeCommitted);

    let mut saved_col = column![].spacing(6);
    if app.sig_vault.is_empty() {
        saved_col = saved_col.push(
            text(if vi {
                "Két chữ ký trống. Vẽ tay, gõ tên hoặc tải ảnh chữ ký để lưu dùng lại mãi mãi!"
            } else {
                "Vault is empty. Draw, type, or upload a signature image to save for 1-click stamping!"
            })
            .size(11.2)
            .color(t.text_muted),
        );
    } else {
        for sig in &app.sig_vault {
            saved_col = saved_col.push(
                container(
                    row![
                        column![
                            text(sig.label.as_str())
                                .font(UI_SEMIBOLD)
                                .size(11.8)
                                .color(t.text_primary),
                            text(format!("Kind: {}", sig.kind.to_uppercase()))
                                .font(MONO_REGULAR)
                                .size(9.5)
                                .color(t.text_muted),
                        ]
                        .spacing(2),
                        Space::new().width(Length::Fill),
                        button(
                            text(if vi { "Dán lên trang" } else { "Stamp Page" })
                                .size(11.0)
                                .color(t.accent_fg),
                        )
                        .padding(Padding::from([5, 11]))
                        .style(cta_btn_style(t))
                        .on_press(Message::SigVaultStampOntoPage(sig.id)),
                        button(icon_tinted(IconKind::Trash, 12.0, t.ms.danger_text))
                            .padding(5)
                            .style(ghost_btn_style(t, false, 6.0))
                            .on_press(Message::SigVaultDelete(sig.id)),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([8, 10]))
                .style(glass_recessed_style(t, 10.0)),
            );
        }
    }

    container(
        column![
            row![
                text(if vi {
                    "Két Chữ Ký Trực Quan (Visual e-Signature Vault)"
                } else {
                    "Visual e-Signature Vault"
                })
                .size(15.5)
                .font(DISPLAY_SEMIBOLD)
                .color(t.text_primary),
                Space::new().width(Length::Fill),
                button(icon_tinted(IconKind::Close, 14.0, t.text_muted))
                    .padding(6)
                    .style(ghost_btn_style(t, false, 8.0))
                    .on_press(Message::CloseModal),
            ]
            .align_y(Alignment::Center),
            row![
                text_input(
                    if vi {
                        "Nhãn chữ ký (VD: Giám đốc)"
                    } else {
                        "Signature label"
                    },
                    &app.sig_vault_label,
                )
                .size(11.5)
                .padding(Padding::from([6, 9]))
                .style(glass_input_style(t))
                .on_input(Message::SigVaultLabelChanged),
                button(text("Mực xanh đậm").size(10.5))
                    .padding(Padding::from([5, 8]))
                    .style(ghost_btn_style(t, app.sig_pad_color == "#0F1742", 7.0))
                    .on_press(Message::SigPadColorChanged("#0F1742".into())),
                button(text("Mực đen").size(10.5))
                    .padding(Padding::from([5, 8]))
                    .style(ghost_btn_style(t, app.sig_pad_color == "#111827", 7.0))
                    .on_press(Message::SigPadColorChanged("#111827".into())),
                button(text("Mực đỏ").size(10.5))
                    .padding(Padding::from([5, 8]))
                    .style(ghost_btn_style(t, app.sig_pad_color == "#BE123C", 7.0))
                    .on_press(Message::SigPadColorChanged("#BE123C".into())),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            container(pad)
                .width(Length::Fill)
                .padding(2)
                .style(glass_recessed_style(t, 10.0)),
            row![
                button(text(if vi { "Xóa bảng vẽ" } else { "Clear Pad" }).size(11.0))
                    .padding(Padding::from([6, 10]))
                    .style(soft_btn_style(t))
                    .on_press(Message::SigPadClear),
                button(
                    text(if vi {
                        "Lưu chữ ký vẽ tay"
                    } else {
                        "Save Drawn"
                    })
                    .size(11.2)
                    .color(t.accent_fg),
                )
                .padding(Padding::from([6, 11]))
                .style(cta_btn_style(t))
                .on_press(Message::SigVaultSaveDrawn),
                Space::new().width(Length::Fill),
                button(
                    text(if vi {
                        "Tải ảnh & Tự tách nền trắng"
                    } else {
                        "Upload & Auto-Remove White BG"
                    })
                    .size(11.0),
                )
                .padding(Padding::from([6, 10]))
                .style(soft_btn_style(t))
                .on_press(Message::SigVaultUploadImage),
            ]
            .spacing(6),
            row![
                text_input(
                    if vi {
                        "Hoặc gõ chữ ký nhanh..."
                    } else {
                        "Or type stylized signature..."
                    },
                    &app.sig_vault_typed_text,
                )
                .size(11.5)
                .padding(Padding::from([6, 9]))
                .style(glass_input_style(t))
                .on_input(Message::SigVaultTypedTextChanged),
                button(
                    text(if vi {
                        "Lưu dạng chữ"
                    } else {
                        "Save Typed"
                    })
                    .size(11.0)
                )
                .padding(Padding::from([6, 10]))
                .style(soft_btn_style(t))
                .on_press(Message::SigVaultSaveTyped),
            ]
            .spacing(6),
            h_divider(t),
            scrollable(saved_col)
                .height(Length::Fixed(150.0))
                .style(quiet_scrollable_style(t)),
        ]
        .spacing(10),
    )
    .width(Length::Fixed(580.0))
    .padding(18)
    .style(glass_modal_style(t))
    .into()
}

pub fn build_ocr_studio_modal<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    ms: StudioTheme,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let langs_str = if app.ocr_env.winrt_languages.is_empty() {
        if vi {
            "Chưa phát hiện gói Windows OCR"
        } else {
            "No Windows OCR language packs detected"
        }
        .to_string()
    } else {
        app.ocr_env.winrt_languages.join(", ")
    };

    let (status_bg, status_bd, status_fg) = if app.ocr_env.has_vietnamese || app.ocr_env.has_english
    {
        (ms.ok_bg, ms.ok, ms.ok_text)
    } else {
        (ms.warn_bg, ms.warn, ms.warn_text)
    };

    let preview_txt = app
        .active_tab()
        .map(|tab| {
            tab.ocr_results
                .iter()
                .map(|r| {
                    format!(
                        "── Trang {} ({} từ · {}) ──\n{}",
                        r.page_number,
                        r.words.len(),
                        r.engine_name,
                        r.full_text
                    )
                })
                .collect::<Vec<_>>()
                .join("\n\n")
        })
        .unwrap_or_default();

    let lang_btn = |lbl: &'a str, tag: &'a str| {
        let act = app.ocr_lang == tag;
        button(
            text(lbl)
                .size(11.0)
                .color(if act { t.active_fg() } else { t.text_secondary }),
        )
        .padding(Padding::from([5, 10]))
        .style(ghost_btn_style(t, act, 8.0))
        .on_press(Message::OcrLangChanged(tag.to_string()))
    };

    container(
        column![
            row![
                text(if vi {
                    "OCR Tiếng Việt + Anh Offline (Windows WinRT · Sandwich PDF)"
                } else {
                    "Offline Vietnamese + English OCR (Windows WinRT · Sandwich PDF)"
                })
                .size(15.0)
                .font(DISPLAY_SEMIBOLD)
                .color(t.text_primary),
                Space::new().width(Length::Fill),
                button(icon_tinted(IconKind::Close, 14.0, t.text_muted))
                    .padding(6)
                    .style(ghost_btn_style(t, false, 8.0))
                    .on_press(Message::CloseModal),
            ]
            .align_y(Alignment::Center),
            container(
                column![
                    text(format!(
                        "Windows.Media.Ocr (0 MB): {langs_str}"
                    ))
                    .font(MONO_MEDIUM)
                    .size(10.5)
                    .color(status_fg),
                    text(format!(
                        "Fallback Pack Dir: {} ({} pack)",
                        app.ocr_env.fallback_pack_dir.display(),
                        app.ocr_env.fallback_packs_present.len()
                    ))
                    .font(MONO_REGULAR)
                    .size(9.5)
                    .color(t.text_secondary),
                ]
                .spacing(3),
            )
            .width(Length::Fill)
            .padding(10)
            .style(status_card_style(status_bg, status_bd, 10.0)),
            row![
                lang_btn("Auto (VI+EN)", "auto"),
                lang_btn("Tiếng Việt (vi)", "vi"),
                lang_btn("English (en-US)", "en-US"),
                Space::new().width(Length::Fill),
                if app.ocr_running {
                    Element::from(
                        button(text(if vi { "Hủy OCR" } else { "Cancel OCR" }).size(11.2).color(Color::WHITE))
                            .padding(Padding::from([6, 12]))
                            .style(danger_btn_style(t))
                            .on_press(Message::CancelOcr),
                    )
                } else {
                    Element::from(
                        row![
                            button(
                                text(if vi { "OCR Trang này" } else { "OCR Current Page" })
                                    .size(11.2)
                                    .color(t.text_primary),
                            )
                            .padding(Padding::from([6, 11]))
                            .style(soft_btn_style(t))
                            .on_press(Message::RunOcrCurrentPage),
                            button(
                                text(if vi { "OCR Toàn bộ PDF" } else { "OCR All Pages" })
                                    .size(11.2)
                                    .color(t.accent_fg),
                            )
                            .padding(Padding::from([6, 12]))
                            .style(cta_btn_style(t))
                            .on_press(Message::RunOcrAllPages),
                        ]
                        .spacing(6),
                    )
                },
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            container(
                scrollable(
                    text(if preview_txt.is_empty() {
                        if vi {
                            "Chưa có kết quả OCR. Bấm 'OCR Trang này' hoặc 'OCR Toàn bộ PDF' để nhận diện chữ Tiếng Việt & Tiếng Anh trực tiếp trên máy (100% offline).".to_string()
                        } else {
                            "No OCR output yet. Click 'OCR Current Page' or 'OCR All Pages' to recognize scanned text 100% offline.".to_string()
                        }
                    } else {
                        preview_txt
                    })
                    .size(11.2)
                    .color(t.text_primary),
                )
                .height(Length::Fixed(210.0))
                .style(quiet_scrollable_style(t)),
            )
            .width(Length::Fill)
            .padding(10)
            .style(glass_recessed_style(t, 10.0)),
            row![
                button(
                    text(if vi { "Cài gói OCR (.traineddata)" } else { "Install Fallback Pack" })
                        .size(11.0)
                        .color(t.text_primary),
                )
                .padding(Padding::from([7, 10]))
                .style(soft_btn_style(t))
                .on_press(Message::InstallFallbackOcrPackDialog),
                button(
                    text(if vi { "Xuất OCR Markdown" } else { "Export OCR MD" })
                        .size(11.0)
                        .color(t.text_primary),
                )
                .padding(Padding::from([7, 10]))
                .style(soft_btn_style(t))
                .on_press(Message::ExportOcrMarkdown),
                Space::new().width(Length::Fill),
                button(
                    text(if vi {
                        "Nhúng lớp chữ Sandwich PDF (3 Tr · Ctrl+F)"
                    } else {
                        "Embed Searchable Sandwich PDF (3 Tr)"
                    })
                    .font(UI_SEMIBOLD)
                    .size(11.5)
                    .color(t.accent_fg),
                )
                .padding(Padding::from([8, 14]))
                .style(cta_btn_style(t))
                .on_press(Message::EmbedSandwichOcrNow),
            ]
            .spacing(8),
        ]
        .spacing(10),
    )
    .width(Length::Fixed(640.0))
    .padding(18)
    .style(glass_modal_style(t))
    .into()
}
