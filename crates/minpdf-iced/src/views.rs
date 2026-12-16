use crate::app::{Message, MinPdfApp, ModalKind};
use crate::canvas_surface::PdfOverlayCanvas;
use crate::models::{all_shortcuts, ActiveTool, LeftDockMode, PaperTheme, RightPopoverMode};
use crate::presentation::PresentationOverlay;
use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, canvas, checkbox, column, container, image, mouse_area, row, scrollable, slider, stack,
    text, text_input, Space,
};
use iced::{Alignment, Color, Element, Font, Length, Padding};
use minpdf_ui::icons::{icon_tinted, IconKind};
use minpdf_ui::minstudio_ui::fonts::{DISPLAY_BOLD, DISPLAY_SEMIBOLD, MONO_MEDIUM};
use minpdf_ui::minstudio_ui::theme::badge_pill_style;
use minpdf_ui::shaders::aurora_backdrop;
use minpdf_ui::theme::{
    close_win_btn_style, cta_btn_style, ghost_btn_style, glass_capsule_style, glass_card_style,
    glass_dock_style, glass_input_style, glass_modal_style, glass_recessed_style,
    optical_slider_style, pdf_page_frame_style, present_pill_style, quiet_scrollable_style,
    scrim_style, soft_btn_style, studio_checkbox_style, tab_chip_style, PaletteMode, StudioTokens,
};
use minpdf_ui::widgets::{
    color_orb, crafted_by_minstudio_badge, h_divider, keycap, mode_cycle_pill, parse_hex_color,
    tool_icon_button, v_divider,
};

const VISION_COLOR_ORBS: &[&str] = &[
    "#38BDF8", // Glacial Cyan (Demo 1 signature)
    "#07C7B2", // Emerald Teal
    "#BDC2FF", // Twilight Periwinkle
    "#FDBA74", // Soft Apricot / Amber
    "#C4E7FF", // Ice Mist
    "#DCE2F8", // Pearl Ivory
];

pub fn build_root_view(app: &MinPdfApp) -> Element<'_, Message> {
    let t = app.palette.tokens();

    if app.presentation_active {
        return build_presentation_view(app, t);
    }

    // Layer 0: Real wgpu WGSL 3-lobe VisionOS Liquid Glass Aurora / Apple Porcelain Frost backdrop
    let bg_layer = aurora_backdrop(app.palette);

    // Layer 1 + 2: Main shell
    let main_shell: Element<'_, Message> = if app.tabs.is_empty() {
        column![build_top_bar(app, t), build_welcome_studio(app, t)]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        column![build_top_bar(app, t), build_workspace_stage(app, t)]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };

    let mut layers: Vec<Element<'_, Message>> = vec![bg_layer, main_shell];

    // Layer 3: Floating Toast notification (bottom-right)
    if let Some(msg) = &app.toast {
        let toast_pill = container(
            row![
                container(Space::new().width(7).height(7)).style(move |_| container::Style {
                    background: Some(iced::Background::Color(t.accent)),
                    border: iced::Border {
                        radius: 999.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                text(msg.as_str()).size(12.0).color(t.text_primary),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([8, 14]))
        .style(glass_capsule_style(t));

        layers.push(
            container(toast_pill)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Right)
                .align_y(Vertical::Bottom)
                .padding(Padding { top: 0.0, right: 22.0, bottom: 22.0, left: 0.0 })
                .into(),
        );
    }

    // Layer 4: Modal Overlays (Command Palette Ctrl+K, Shortcuts ?, Rust Studio Tools Alt+C)
    if let Some(modal) = app.active_modal {
        layers.push(build_modal_overlay(app, t, modal));
    }

    stack(layers).width(Length::Fill).height(Length::Fill).into()
}

// ============================================================================
// UNIFIED FLOATING TOP HEADER BAR (Matches Demo 1 & Demo 4 1:1!)
// ============================================================================
fn build_top_bar(app: &MinPdfApp, t: StudioTokens) -> Element<'_, Message> {
    let has_doc = !app.tabs.is_empty();
    let logo_sz = if has_doc { 24.0 } else { 26.0 };
    let logo_img = image(app.logo_handle.clone())
        .width(Length::Fixed(logo_sz))
        .height(Length::Fixed(logo_sz));

    // Left: Jewel Logo + Title (Be Vietnam Pro) + Sapphire Ink Pill / Frosted Document Tabs
    let ms = app.palette.studio_theme();
    let mut left_row = row![
        logo_img,
        text(if has_doc { "MinPDF" } else { "MinPDF Studio" })
            .size(13.5)
            .font(DISPLAY_SEMIBOLD)
            .color(t.text_primary),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if !has_doc {
        left_row = left_row.push(
            container(
                text("v3.0 · Sapphire Ink")
                    .font(MONO_MEDIUM)
                    .size(10.0)
                    .color(ms.accent_text),
            )
            .padding(Padding::from([2, 8]))
            .style(badge_pill_style(ms.accent_soft, ms.accent_border, ms.accent_text)),
        );
    }

    if has_doc {
        left_row = left_row.push(Space::new().width(4));
        for (idx, tab) in app.tabs.iter().enumerate() {
            let active = idx == app.active_tab_idx;
            let short_name = truncate_label(&tab.name, 16);
            let mut chip_content = row![].spacing(6).align_y(Alignment::Center);
            if active || tab.is_dirty {
                let dot_color = if tab.is_dirty { t.accent_secondary } else { t.accent };
                chip_content = chip_content.push(
                    container(Space::new().width(6).height(6)).style(move |_| container::Style {
                        background: Some(iced::Background::Color(dot_color)),
                        border: iced::Border {
                            radius: 999.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                );
            }
            chip_content = chip_content.push(
                text(short_name)
                    .size(12.0)
                    .color(if active { t.text_primary } else { t.text_secondary }),
            );
            chip_content = chip_content.push(
                button(icon_tinted(IconKind::Close, 10.5, t.text_muted))
                    .padding(Padding::from([2, 3]))
                    .style(ghost_btn_style(t, false, 6.0))
                    .on_press(Message::CloseTab(idx)),
            );

            left_row = left_row.push(
                button(chip_content)
                    .padding(Padding::from([5, 10]))
                    .style(tab_chip_style(t, active))
                    .on_press(Message::SelectTab(idx)),
            );
        }

        left_row = left_row.push(
            button(icon_tinted(IconKind::Plus, 14.0, t.text_secondary))
                .padding(Padding::from([5, 6]))
                .style(ghost_btn_style(t, false, 8.0))
                .on_press(Message::OpenFileDialog),
        );
    }

    // Center: Sculptural Floating Tool Capsule (Demo 1 & Demo 4 signature!)
    let center_el: Element<'_, Message> = if has_doc {
        let vi = app.is_vietnamese;
        let tools_row = row![
            tool_icon_button(t, IconKind::Pointer, ActiveTool::Select.label(vi), app.tool == ActiveTool::Select, Message::SelectTool(ActiveTool::Select)),
            tool_icon_button(t, IconKind::Hand, ActiveTool::Hand.label(vi), app.tool == ActiveTool::Hand, Message::SelectTool(ActiveTool::Hand)),
            v_divider(t, 16.0),
            tool_icon_button(t, IconKind::Highlighter, ActiveTool::Highlight.label(vi), app.tool == ActiveTool::Highlight, Message::SelectTool(ActiveTool::Highlight)),
            tool_icon_button(t, IconKind::Underline, ActiveTool::Underline.label(vi), app.tool == ActiveTool::Underline, Message::SelectTool(ActiveTool::Underline)),
            tool_icon_button(t, IconKind::PenLine, ActiveTool::Ink.label(vi), app.tool == ActiveTool::Ink, Message::SelectTool(ActiveTool::Ink)),
            tool_icon_button(t, IconKind::TypeBox, ActiveTool::AddText.label(vi), app.tool == ActiveTool::AddText, Message::SelectTool(ActiveTool::AddText)),
            v_divider(t, 16.0),
            tool_icon_button(t, IconKind::Square, ActiveTool::Rect.label(vi), app.tool == ActiveTool::Rect, Message::SelectTool(ActiveTool::Rect)),
            tool_icon_button(t, IconKind::ArrowUpRight, ActiveTool::Arrow.label(vi), app.tool == ActiveTool::Arrow, Message::SelectTool(ActiveTool::Arrow)),
            tool_icon_button(t, IconKind::StickyNote, ActiveTool::Note.label(vi), app.tool == ActiveTool::Note, Message::SelectTool(ActiveTool::Note)),
            tool_icon_button(t, IconKind::Stamp, ActiveTool::Stamp.label(vi), app.tool == ActiveTool::Stamp, Message::SelectTool(ActiveTool::Stamp)),
            tool_icon_button(t, IconKind::Eraser, ActiveTool::Eraser.label(vi), app.tool == ActiveTool::Eraser, Message::SelectTool(ActiveTool::Eraser)),
            tool_icon_button(t, IconKind::Crop, ActiveTool::Crop.label(vi), app.tool == ActiveTool::Crop, Message::SelectTool(ActiveTool::Crop)),
        ]
        .spacing(2)
        .align_y(Alignment::Center);

        container(tools_row)
            .padding(Padding::from([4, 7]))
            .style(glass_capsule_style(t))
            .into()
    } else {
        Space::new().width(Length::Shrink).into()
    };

    // Right: Save/Search icon pills, Glowing `Trình chiếu F5` Pill, 3-Mode Switcher & Window Controls
    let mut right_row = row![].spacing(5).align_y(Alignment::Center);
    if has_doc {
        right_row = right_row.push(tool_icon_button(
            t,
            IconKind::Save,
            if app.is_vietnamese { "Lưu PDF (Ctrl+S)" } else { "Save PDF (Ctrl+S)" },
            false,
            Message::SaveActivePdf,
        ));
        right_row = right_row.push(tool_icon_button(
            t,
            IconKind::Search,
            if app.is_vietnamese { "Tìm kiếm trong PDF (Ctrl+F)" } else { "Search in PDF (Ctrl+F)" },
            app.right_popover_mode == RightPopoverMode::Search,
            Message::OpenSearch,
        ));

        right_row = right_row.push(
            button(
                row![
                    icon_tinted(IconKind::Play, 12.0, t.present_pill_fg),
                    text(if app.is_vietnamese { "Trình chiếu F5" } else { "Present F5" })
                        .size(11.5)
                        .font(Font {
                            weight: iced::font::Weight::Semibold,
                            ..Font::DEFAULT
                        })
                        .color(t.present_pill_fg),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([6, 11]))
            .style(present_pill_style(t))
            .on_press(Message::StartPresentation),
        );
    }

    // 3-Mode Theme Switcher (Obsidian / Pearl / Optical Lite 0-Blur) + Tools + Shortcuts + Language Pill
    right_row = right_row.push(
        container(
            row![
                mode_cycle_pill(t, app.is_vietnamese, Message::TogglePalette),
                v_divider(t, 14.0),
                button(icon_tinted(IconKind::Sparkles, 13.5, t.accent))
                    .padding(Padding::from([5, 7]))
                    .style(ghost_btn_style(t, false, 999.0))
                    .on_press(Message::OpenModal(ModalKind::RustTools)),
                button(icon_tinted(IconKind::Keyboard, 13.5, t.text_secondary))
                    .padding(Padding::from([5, 7]))
                    .style(ghost_btn_style(t, false, 999.0))
                    .on_press(Message::OpenModal(ModalKind::Shortcuts)),
                button(
                    text(if app.is_vietnamese { "VI" } else { "EN" })
                        .size(10.5)
                        .font(MONO_MEDIUM)
                        .color(t.text_secondary),
                )
                .padding(Padding::from([5, 7]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::ToggleLanguage),
            ]
            .spacing(2)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([2, 4]))
        .style(glass_capsule_style(t)),
    );

    // Frameless Native Window Controls
    right_row = right_row.push(v_divider(t, 16.0));
    right_row = right_row.push(
        button(icon_tinted(IconKind::Minimize, 11.0, t.text_secondary))
            .padding(Padding::from([6, 8]))
            .style(ghost_btn_style(t, false, 8.0))
            .on_press(Message::WindowMinimize),
    );
    right_row = right_row.push(
        button(icon_tinted(IconKind::Maximize, 10.5, t.text_secondary))
            .padding(Padding::from([6, 8]))
            .style(ghost_btn_style(t, false, 8.0))
            .on_press(Message::WindowMaximize),
    );
    right_row = right_row.push(
        button(icon_tinted(IconKind::Close, 11.5, t.text_secondary))
            .padding(Padding::from([6, 8]))
            .style(close_win_btn_style(t))
            .on_press(Message::WindowClose),
    );

    let bar_content = row![
        left_row,
        Space::new().width(Length::Fill),
        center_el,
        Space::new().width(Length::Fill),
        right_row,
    ]
    .align_y(Alignment::Center)
    .spacing(6);

    let bar = container(bar_content)
        .width(Length::Fill)
        .padding(Padding::from([7, 12]))
        .style(glass_dock_style(t, 16.0));

    // Allow dragging the frameless window from the top chrome margin
    container(mouse_area(bar).on_press(Message::WindowDrag))
        .padding(Padding { top: 10.0, right: 14.0, bottom: 4.0, left: 14.0 })
        .into()
}

// ============================================================================
// WELCOME STUDIO (VisionOS Liquid Glass & Porcelain Crystal Hub)
// ============================================================================
fn build_welcome_studio(app: &MinPdfApp, t: StudioTokens) -> Element<'_, Message> {
    let vi = app.is_vietnamese;
    let hero_badge = container(
        row![
            container(Space::new().width(7).height(7)).style(move |_| container::Style {
                background: Some(iced::Background::Color(t.accent)),
                border: iced::Border {
                    radius: 999.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
            text("MinPDF 3.0  •  Rust wgpu 120fps  •  PDFium C++")
                .size(11.0)
                .font(Font::MONOSPACE)
                .color(t.text_secondary),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([5, 13]))
    .style(glass_recessed_style(t, 999.0));

    let hero_brand = row![
        image(app.logo_handle.clone()).width(58).height(58),
        column![
            text("MinPDF Studio")
                .size(30.0)
                .font(DISPLAY_BOLD)
                .color(t.text_primary),
            text(match app.palette {
                PaletteMode::VisionOsAuroraDark => "OBSIDIAN AURORA  •  SAPPHIRE INK  •  RUST NATIVE",
                PaletteMode::ApplePorcelainLight => "LUMINOUS PEARL  •  SAPPHIRE INK  •  RUST NATIVE",
                PaletteMode::OpticalLite => "OPTICAL LITE (0-BLUR)  •  SAPPHIRE INK  •  RUST NATIVE",
            })
            .size(10.5)
            .font(MONO_MEDIUM)
            .color(t.text_muted),
        ]
        .spacing(4),
    ]
    .spacing(16)
    .align_y(Alignment::Center);

    let drop_portal = button(
        container(
            column![
                container(icon_tinted(IconKind::Upload, 22.0, t.accent))
                    .width(52)
                    .height(52)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center)
                    .style(glass_card_style(t, 16.0)),
                text(if vi {
                    "Kéo thả tệp PDF vào đây hoặc nhấp để mở"
                } else {
                    "Drop a PDF file here or click to open"
                })
                .size(15.0)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(t.text_primary),
                text(if vi {
                    "Hiển thị 120fps bằng PDFium & wgpu  •  Lưu vector Form XObject  •  100% ngoại tuyến"
                } else {
                    "120fps PDFium & wgpu rendering  •  Lossless Form XObject save  •  100% private offline"
                })
                .size(12.0)
                .color(t.text_secondary),
                row![
                    keycap(t, "Ctrl+O"),
                    keycap(t, "Ctrl+K"),
                    keycap(t, if vi { "F5 Trình chiếu" } else { "F5 Present" }),
                    keycap(t, if vi { "? Phím tắt" } else { "? Shortcuts" }),
                ]
                .spacing(8),
            ]
            .spacing(11)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([34, 24]))
        .align_x(Horizontal::Center)
        .style(glass_recessed_style(t, 18.0)),
    )
    .padding(0)
    .style(ghost_btn_style(t, false, 18.0))
    .on_press(Message::OpenFileDialog);

    let left_hero = container(
        column![
            hero_badge,
            hero_brand,
            drop_portal,
            row![
                button(
                    row![
                        icon_tinted(IconKind::Upload, 14.5, t.accent_fg),
                        text(if vi { "Mở tệp PDF" } else { "Open PDF" })
                            .size(13.0)
                            .font(Font {
                                weight: iced::font::Weight::Semibold,
                                ..Font::DEFAULT
                            })
                            .color(t.accent_fg),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([10, 18]))
                .style(cta_btn_style(t))
                .on_press(Message::OpenFileDialog),
                button(
                    row![
                        icon_tinted(IconKind::Sparkles, 14.0, t.accent),
                        text(if vi { "Tạo PDF mẫu 3 trang" } else { "3-Page Sample PDF" })
                            .size(12.5)
                            .color(t.text_primary),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([10, 15]))
                .style(soft_btn_style(t))
                .on_press(Message::OpenSamplePdf),
                button(
                    row![
                        icon_tinted(IconKind::Layers, 14.0, t.text_secondary),
                        text(if vi { "Gộp nhiều PDF" } else { "Merge PDFs" })
                            .size(12.5)
                            .color(t.text_primary),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([10, 15]))
                .style(soft_btn_style(t))
                .on_press(Message::MergeExternalPdfs),
            ]
            .spacing(10),
        ]
        .spacing(20),
    )
    .width(Length::FillPortion(7))
    .padding(32)
    .style(glass_dock_style(t, 24.0));

    // Right Bento: Quick Native Actions + Recent Files
    let bento_card = |kind: IconKind, title: &'static str, sub: &'static str, msg: Message| {
        button(
            column![
                icon_tinted(kind, 16.0, t.accent),
                text(title)
                    .size(12.5)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::DEFAULT
                    })
                    .color(t.text_primary),
                text(sub).size(11.0).color(t.text_muted),
            ]
            .spacing(4),
        )
        .width(Length::Fill)
        .padding(14)
        .style(soft_btn_style(t))
        .on_press(msg)
    };

    let quick_tools = container(
        column![
            row![
                text(if vi { "TÁC VỤ STUDIO NATIVE" } else { "NATIVE STUDIO ACTIONS" })
                    .size(10.5)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::DEFAULT
                    })
                    .color(t.text_secondary),
                Space::new().width(Length::Fill),
                text("RUST + PDFIUM")
                    .size(10.0)
                    .font(Font::MONOSPACE)
                    .color(t.text_muted),
            ],
            row![
                bento_card(IconKind::Layers, if vi { "Gộp nhiều PDF" } else { "Merge PDFs" }, "Rust lopdf", Message::MergeExternalPdfs),
                bento_card(IconKind::Sparkles, if vi { "PDF Mẫu Tương Tác" } else { "Sample PDF" }, "Unicode CIDFont", Message::OpenSamplePdf),
            ]
            .spacing(10),
            row![
                bento_card(
                    IconKind::SunMoon,
                    if vi { "Đổi 3 Chế Độ Giao Diện" } else { "Cycle 3 Theme Modes" },
                    "Obsidian · Pearl · Lite",
                    Message::TogglePalette,
                ),
                bento_card(IconKind::Keyboard, if vi { "Bảng Phím Tắt" } else { "Shortcuts" }, "Ctrl+/  hoặc  ?", Message::OpenModal(ModalKind::Shortcuts)),
            ]
            .spacing(10),
        ]
        .spacing(12),
    )
    .padding(22)
    .style(glass_dock_style(t, 22.0));

    let mut recent_col = column![text(if vi { "TÀI LIỆU GẦN ĐÂY" } else { "RECENT DOCUMENTS" })
        .size(10.5)
        .font(Font {
            weight: iced::font::Weight::Semibold,
            ..Font::DEFAULT
        })
        .color(t.text_secondary)]
    .spacing(8);

    if app.recent_files.is_empty() {
        recent_col = recent_col.push(
            text(if vi {
                "Tệp PDF bạn mở gần đây sẽ hiển thị tại đây để mở lại chỉ với 1 nhấp."
            } else {
                "Recently opened PDFs will appear here for one-click access."
            })
            .size(12.0)
            .color(t.text_muted),
        );
    } else {
        for r in app.recent_files.iter().take(4) {
            let p = r.file_path.clone();
            recent_col = recent_col.push(
                button(
                    column![
                        text(truncate_label(&r.file_name, 34))
                            .size(12.5)
                            .color(t.text_primary),
                        text(format!("{} trang", r.page_count))
                            .size(10.5)
                            .font(Font::MONOSPACE)
                            .color(t.text_muted),
                    ]
                    .spacing(2),
                )
                .width(Length::Fill)
                .padding(Padding::from([8, 10]))
                .style(ghost_btn_style(t, false, 10.0))
                .on_press(Message::OpenRecentPath(p)),
            );
        }
    }

    let recent_box = container(recent_col)
        .width(Length::Fill)
        .height(Length::Fixed(200.0))
        .padding(22)
        .style(glass_dock_style(t, 22.0));

    let right_bento = column![quick_tools, recent_box]
        .width(Length::FillPortion(5))
        .spacing(16);

    let grid = container(
        column![
            row![left_hero, right_bento]
                .spacing(22)
                .align_y(Alignment::Center),
            crafted_by_minstudio_badge(t),
        ]
        .spacing(18)
        .align_x(Alignment::Center),
    )
    .max_width(1080.0);

    container(grid)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding(Padding { top: 16.0, right: 32.0, bottom: 32.0, left: 32.0 })
        .into()
}

// ============================================================================
// ACTIVE PDF SPATIAL WORKSPACE (Demo 1 VisionOS & Demo 4 Porcelain!)
// Full-bleed PDF Canvas + Detached Left Rail + Compact Top-Right Contextual Card + Bottom Zoom HUD
// ============================================================================
fn build_workspace_stage(app: &MinPdfApp, t: StudioTokens) -> Element<'_, Message> {
    let Some(tab) = app.active_tab() else {
        return Space::new().into();
    };

    // 1. Center Full-Bleed Scrollable PDF Stage
    let visible_pages: Vec<(usize, &crate::models::PageDesc)> = tab
        .pages
        .iter()
        .filter(|p| !p.deleted)
        .enumerate()
        .collect();

    let base_scale = tab.zoom * 1.02;
    let is_dark_paper = app.paper_theme.is_dark_paper();

    let mut pages_col = column![].spacing(26).align_x(Alignment::Center);
    for (vis_idx, desc) in &visible_pages {
        let page_num = vis_idx + 1;
        let total_rot = (desc.rotation_delta + tab.view_rotation_delta).rem_euclid(360);
        let swap = total_rot == 90 || total_rot == 270;
        let logical_w = ((if swap { desc.height_pt } else { desc.width_pt }) as f32 * base_scale).max(200.0);
        let logical_h = ((if swap { desc.width_pt } else { desc.height_pt }) as f32 * base_scale).max(260.0);

        let bitmap_el: Element<'_, Message> = if let Some(rendered) = tab.rendered_pages.get(&page_num) {
            image(rendered.handle.clone())
                .width(Length::Fixed(logical_w))
                .height(Length::Fixed(logical_h))
                .content_fit(iced::ContentFit::Fill)
                .into()
        } else {
            container(
                text(format!("Đang kết xuất trang {}...", page_num))
                    .size(12.0)
                    .color(t.text_muted),
            )
            .width(Length::Fixed(logical_w))
            .height(Length::Fixed(logical_h))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
        };

        let search_rects: Vec<crate::models::NormRect> = tab
            .search_matches
            .iter()
            .filter(|m| m.page_number == page_num)
            .flat_map(|m| m.rects.clone())
            .collect();

        let sel_rects: Vec<crate::models::NormRect> = app
            .quick_selection
            .as_ref()
            .filter(|q| q.page_number == page_num)
            .map(|q| q.rects.clone())
            .unwrap_or_default();

        // Leak-free slice references via owned vec? Better: pass references from app/tab directly!
        let overlay = canvas(PdfOverlayCanvas {
            page_number: page_num,
            tool: app.tool,
            stroke_color: &app.stroke_color,
            stroke_width: app.stroke_width,
            opacity: app.tool_opacity,
            dashed: app.tool_dashed,
            is_dark_paper,
            selected_id: tab.selected_item_id,
            annotations: &tab.annotations,
            text_edits: &tab.text_edits,
            search_rects: if search_rects.is_empty() { &[] } else { &tab.cached_search_rects_for_page(page_num) },
            selection_rects: if sel_rects.is_empty() {
                &[]
            } else {
                app.quick_selection
                    .as_ref()
                    .map(|q| q.rects.as_slice())
                    .unwrap_or(&[])
            },
        })
        .width(Length::Fixed(logical_w))
        .height(Length::Fixed(logical_h));

        let interactive_overlay: Element<'_, Message> =
            Element::from(overlay).map(Message::CanvasAction);

        let page_stack = stack![bitmap_el, interactive_overlay];
        let page_frame = container(page_stack)
            .padding(1)
            .style(pdf_page_frame_style(t, is_dark_paper));

        pages_col = pages_col.push(page_frame);
    }

    let left_pad = if app.left_dock_open { 226.0 } else { 52.0 };
    let right_pad = if app.should_show_right_card() { 260.0 } else { 52.0 };

    let pdf_stage = scrollable(
        container(pages_col)
            .width(Length::Fill)
            .center_x(Length::Fill)
            .padding(Padding {
                top: 22.0,
                right: right_pad,
                bottom: 92.0,
                left: left_pad,
            }),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(quiet_scrollable_style(t));

    let mut layers: Vec<Element<'_, Message>> = vec![pdf_stage.into()];

    // 2. Detached Floating Left Dock (Thumbnails / Bookmarks / Annotations)
    if app.left_dock_open {
        layers.push(build_left_dock(app, t, tab));
    } else {
        let collapsed_btn = container(
            button(icon_tinted(IconKind::PanelLeft, 15.0, t.text_secondary))
                .padding(8)
                .style(ghost_btn_style(t, false, 10.0))
                .on_press(Message::ToggleLeftDock),
        )
        .style(glass_dock_style(t, 12.0));

        layers.push(
            container(collapsed_btn)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Left)
                .align_y(Vertical::Top)
                .padding(Padding { top: 14.0, right: 0.0, bottom: 0.0, left: 14.0 })
                .into(),
        );
    }

    // 3. Compact Detached Top-Right Contextual Card (Demo 1 signature — NO full-height wall!)
    if app.should_show_right_card() {
        layers.push(build_compact_right_card(app, t, tab));
    }

    // 4. Floating Inline Quick-Action Pill over selected text (Demo 1 & Demo 4!)
    if app.quick_selection.is_some() {
        layers.push(build_quick_selection_pill(app, t));
    }

    // 5. Detached Floating Bottom Zoom & Smart Dark Paper HUD Pill
    layers.push(build_bottom_zoom_hud(app, t, tab));

    stack(layers).width(Length::Fill).height(Length::Fill).into()
}

fn build_left_dock<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    tab: &'a crate::app::DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let total_pages = tab.visible_page_count();

    let header = row![
        text(if vi { "TRANG" } else { "PAGES" })
            .size(10.5)
            .font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            })
            .color(t.text_muted),
        Space::new().width(Length::Fill),
        text(format!("{} / {}", tab.current_page, total_pages))
            .size(11.0)
            .font(Font::MONOSPACE)
            .color(t.text_secondary),
        button(icon_tinted(IconKind::PanelLeft, 14.0, t.text_muted))
            .padding(4)
            .style(ghost_btn_style(t, false, 7.0))
            .on_press(Message::ToggleLeftDock),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mode_tabs = container(
        row![
            button(icon_tinted(
                IconKind::LayoutGrid,
                13.5,
                if app.left_dock_mode == LeftDockMode::Thumbnails {
                    if t.is_dark { t.accent } else { Color::WHITE }
                } else {
                    t.text_secondary
                }
            ))
            .width(Length::Fill)
            .padding(Padding::from([5, 0]))
            .style(ghost_btn_style(t, app.left_dock_mode == LeftDockMode::Thumbnails, 8.0))
            .on_press(Message::SetLeftDockMode(LeftDockMode::Thumbnails)),
            button(icon_tinted(
                IconKind::Bookmark,
                13.5,
                if app.left_dock_mode == LeftDockMode::Bookmarks {
                    if t.is_dark { t.accent } else { Color::WHITE }
                } else {
                    t.text_secondary
                }
            ))
            .width(Length::Fill)
            .padding(Padding::from([5, 0]))
            .style(ghost_btn_style(t, app.left_dock_mode == LeftDockMode::Bookmarks, 8.0))
            .on_press(Message::SetLeftDockMode(LeftDockMode::Bookmarks)),
            button(icon_tinted(
                IconKind::AnnotationsList,
                13.5,
                if app.left_dock_mode == LeftDockMode::Annotations {
                    if t.is_dark { t.accent } else { Color::WHITE }
                } else {
                    t.text_secondary
                }
            ))
            .width(Length::Fill)
            .padding(Padding::from([5, 0]))
            .style(ghost_btn_style(t, app.left_dock_mode == LeftDockMode::Annotations, 8.0))
            .on_press(Message::SetLeftDockMode(LeftDockMode::Annotations)),
        ]
        .spacing(2),
    )
    .padding(3)
    .style(glass_recessed_style(t, 10.0));

    let body: Element<'a, Message> = match app.left_dock_mode {
        LeftDockMode::Thumbnails => {
            let mut list = column![].spacing(12).align_x(Alignment::Center);
            for (idx, _) in tab.pages.iter().filter(|p| !p.deleted).enumerate() {
                let page_num = idx + 1;
                let is_cur = page_num == tab.current_page;
                let thumb_el: Element<'a, Message> = if let Some(h) = tab.thumbnails.get(&page_num) {
                    image(h.clone())
                        .width(Length::Fixed(132.0))
                        .height(Length::Fixed(178.0))
                        .content_fit(iced::ContentFit::Contain)
                        .into()
                } else {
                    container(text(format!("{page_num}")).size(12.0).color(t.text_muted))
                        .width(132)
                        .height(178)
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                        .style(glass_recessed_style(t, 6.0))
                        .into()
                };

                let thumb_frame = container(thumb_el).padding(2).style(move |_| container::Style {
                    text_color: None,
                    background: Some(iced::Background::Color(Color::WHITE)),
                    border: iced::Border {
                        color: if is_cur { t.accent } else { t.hairline },
                        width: if is_cur { 2.0 } else { 1.0 },
                        radius: 8.0.into(),
                    },
                    shadow: if t.is_lite {
                        iced::Shadow::default()
                    } else {
                        iced::Shadow {
                            color: if is_cur {
                                Color::from_rgba(t.accent.r, t.accent.g, t.accent.b, 0.32)
                            } else {
                                t.shadow_color
                            },
                            offset: iced::Vector::new(0.0, 4.0),
                            blur_radius: 12.0,
                        }
                    },
                    snap: t.is_lite,
                });

                let label_row = row![
                    text(if vi {
                        format!("Trang {page_num}")
                    } else {
                        format!("Page {page_num}")
                    })
                    .size(11.0)
                    .color(if is_cur { t.accent } else { t.text_secondary }),
                    Space::new().width(Length::Fill),
                    button(icon_tinted(IconKind::RotateCw, 11.0, t.text_muted))
                        .padding(3)
                        .style(ghost_btn_style(t, false, 6.0))
                        .on_press(Message::RotatePage(page_num)),
                    button(icon_tinted(IconKind::Close, 10.5, t.text_muted))
                        .padding(3)
                        .style(ghost_btn_style(t, false, 6.0))
                        .on_press(Message::DeletePage(page_num)),
                ]
                .width(Length::Fixed(138.0))
                .align_y(Alignment::Center);

                list = list.push(
                    button(column![thumb_frame, label_row].spacing(6).align_x(Alignment::Center))
                        .padding(Padding::from([6, 6]))
                        .style(ghost_btn_style(t, false, 12.0))
                        .on_press(Message::GoToPage(page_num)),
                );
            }
            scrollable(list).height(Length::Fill).style(quiet_scrollable_style(t)).into()
        }
        LeftDockMode::Bookmarks => {
            let mut list = column![button(
                text(if vi { "+ Gắn dấu trang này" } else { "+ Add Bookmark" })
                    .size(11.5)
                    .color(t.text_primary)
            )
            .width(Length::Fill)
            .padding(Padding::from([7, 10]))
            .style(soft_btn_style(t))
            .on_press(Message::AddQuickBookmark)]
            .spacing(6);

            for bm in &tab.bookmarks {
                list = list.push(
                    button(
                        row![
                            text(truncate_label(&bm.title, 20)).size(11.5).color(t.text_primary),
                            Space::new().width(Length::Fill),
                            text(format!("p.{}", bm.page_number))
                                .size(10.0)
                                .font(Font::MONOSPACE)
                                .color(t.text_muted),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding {
                        top: 6.0,
                        right: 8.0,
                        bottom: 6.0,
                        left: 8.0 + (bm.depth.min(4) as f32 * 10.0),
                    })
                    .style(ghost_btn_style(t, false, 8.0))
                    .on_press(Message::GoToPage(bm.page_number)),
                );
            }
            scrollable(list).height(Length::Fill).style(quiet_scrollable_style(t)).into()
        }
        LeftDockMode::Annotations => {
            let mut list = column![].spacing(6);
            if tab.annotations.is_empty() && tab.text_edits.is_empty() {
                list = list.push(
                    text(if vi {
                        "Chưa có chú thích nào trên tài liệu."
                    } else {
                        "No annotations yet."
                    })
                    .size(11.5)
                    .color(t.text_muted),
                );
            } else {
                for ann in &tab.annotations {
                    list = list.push(
                        container(
                            row![
                                column![
                                    text(format!("{} • p.{}", ann.kind.to_uppercase(), ann.page_number))
                                        .size(10.0)
                                        .font(Font::MONOSPACE)
                                        .color(t.accent),
                                    text(if ann.text.is_empty() {
                                        "Vector overlay"
                                    } else {
                                        ann.text.as_str()
                                    })
                                    .size(11.5)
                                    .color(t.text_primary),
                                ]
                                .spacing(2),
                                Space::new().width(Length::Fill),
                                button(icon_tinted(IconKind::Close, 10.5, t.text_muted))
                                    .padding(3)
                                    .style(ghost_btn_style(t, false, 6.0))
                                    .on_press(Message::DeleteAnnotation(ann.id)),
                            ]
                            .align_y(Alignment::Center),
                        )
                        .padding(Padding::from([7, 9]))
                        .style(glass_recessed_style(t, 10.0)),
                    );
                }
            }
            scrollable(list).height(Length::Fill).style(quiet_scrollable_style(t)).into()
        }
    };

    let footer = button(
        row![
            icon_tinted(IconKind::FilePlus, 13.5, t.text_secondary),
            text(if vi { "Chèn trang A4" } else { "Insert Blank A4" })
                .size(11.5)
                .color(t.text_secondary),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([7, 10]))
    .style(ghost_btn_style(t, false, 9.0))
    .on_press(Message::InsertBlankPage);

    let dock = container(
        column![header, mode_tabs, body, h_divider(t), footer].spacing(10),
    )
    .width(Length::Fixed(196.0))
    .height(Length::Fill)
    .padding(12)
    .style(glass_dock_style(t, 18.0));

    container(dock)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Left)
        .padding(Padding { top: 12.0, right: 0.0, bottom: 16.0, left: 14.0 })
        .into()
}

/// Signature Compact Detached Top-Right Contextual Card from Demo 1 (ZERO full-height right wall!)
fn build_compact_right_card<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    tab: &'a crate::app::DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;

    let card_body: Element<'a, Message> = if app.right_popover_mode == RightPopoverMode::Search {
        let mut results_col = column![].spacing(5);
        for m in tab.search_matches.iter().take(8) {
            results_col = results_col.push(
                button(
                    column![
                        text(format!("Trang {}", m.page_number))
                            .size(10.0)
                            .font(Font::MONOSPACE)
                            .color(t.accent),
                        text(truncate_label(&m.snippet, 34))
                            .size(11.0)
                            .color(t.text_primary),
                    ]
                    .spacing(2),
                )
                .width(Length::Fill)
                .padding(Padding::from([6, 8]))
                .style(ghost_btn_style(t, false, 8.0))
                .on_press(Message::GoToPage(m.page_number)),
            );
        }

        column![
            row![
                text(if vi { "TÌM KIẾM TRONG PDF" } else { "SEARCH IN PDF" })
                    .size(10.5)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::DEFAULT
                    })
                    .color(t.text_secondary),
                Space::new().width(Length::Fill),
                button(icon_tinted(IconKind::Close, 11.5, t.text_muted))
                    .padding(3)
                    .style(ghost_btn_style(t, false, 6.0))
                    .on_press(Message::CloseRightPopover),
            ]
            .align_y(Alignment::Center),
            row![
                text_input(
                    if vi { "Nhập từ khóa (Enter)..." } else { "Search text..." },
                    &app.search_query,
                )
                .size(12.0)
                .padding(Padding::from([7, 10]))
                .style(glass_input_style(t))
                .on_input(Message::SearchQueryChanged)
                .on_submit(Message::RunSearch),
                button(icon_tinted(IconKind::Search, 13.5, t.accent_fg))
                    .padding(Padding::from([7, 10]))
                    .style(cta_btn_style(t))
                    .on_press(Message::RunSearch),
            ]
            .spacing(6),
            text(format!(
                "{} {}",
                tab.search_matches.len(),
                if vi { "kết quả (F3 tiếp)" } else { "matches (F3 next)" }
            ))
            .size(10.5)
            .font(Font::MONOSPACE)
            .color(t.text_muted),
            scrollable(results_col)
                .height(Length::Fixed(190.0))
                .style(quiet_scrollable_style(t)),
        ]
        .spacing(10)
        .into()
    } else if app.tool.shows_text_popover() || tab.selected_text_edit().is_some() {
        let mut orbs = row![].spacing(8).align_y(Alignment::Center);
        for &hex in VISION_COLOR_ORBS {
            let sel = app.text_color.eq_ignore_ascii_case(hex);
            orbs = orbs.push(color_orb(
                t,
                parse_hex_color(hex),
                sel,
                22.0,
                Message::SetTextColor(hex.to_string()),
            ));
        }

        let selected_text_val = tab
            .selected_text_edit()
            .map(|e| e.text.as_str())
            .unwrap_or("");

        column![
            row![
                text(if vi { "KIỂU CHỮ UNICODE" } else { "UNICODE TYPOGRAPHY" })
                    .size(10.5)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::DEFAULT
                    })
                    .color(t.text_secondary),
                Space::new().width(Length::Fill),
                icon_tinted(IconKind::TypeBox, 13.5, t.accent),
            ]
            .align_y(Alignment::Center),
            orbs,
            column![
                row![
                    text(if vi { "Cỡ chữ" } else { "Font Size" })
                        .size(11.5)
                        .color(t.text_secondary),
                    Space::new().width(Length::Fill),
                    text(format!("{:.0} pt", app.text_font_size))
                        .size(11.0)
                        .font(Font::MONOSPACE)
                        .color(t.accent),
                ],
                slider(8.0..=44.0, app.text_font_size, Message::SetTextFontSize)
                    .step(1.0_f32)
                    .style(optical_slider_style(t, t.accent)),
            ]
            .spacing(4),
            row![
                button(
                    container(text("B").size(12.5).font(Font {
                        weight: iced::font::Weight::Bold,
                        ..Font::DEFAULT
                    }))
                    .width(Length::Fill)
                    .center_x(Length::Fill),
                )
                .width(Length::Fill)
                .padding(Padding::from([5, 0]))
                .style(ghost_btn_style(t, app.text_bold, 8.0))
                .on_press(Message::ToggleTextBold),
                button(
                    container(text("Mono").size(11.5).font(MONO_MEDIUM))
                        .width(Length::Fill)
                        .center_x(Length::Fill),
                )
                .width(Length::Fill)
                .padding(Padding::from([5, 0]))
                .style(ghost_btn_style(t, app.text_mono, 8.0))
                .on_press(Message::ToggleTextMono),
            ]
            .spacing(6),
            text_input(
                if vi { "Nhấp lên trang để thêm chữ..." } else { "Click page to add text..." },
                selected_text_val,
            )
            .size(12.0)
            .padding(Padding::from([7, 10]))
            .style(glass_input_style(t))
            .on_input(Message::EditSelectedTextContent),
        ]
        .spacing(11)
        .into()
    } else {
        // Default Contextual Card: Demo 1 `MÀU SẮC & NÉT VẼ` (6 jewel orbs + cyan & emerald sliders!)
        let mut orbs = row![].spacing(8).align_y(Alignment::Center);
        for &hex in VISION_COLOR_ORBS {
            let sel = app.stroke_color.eq_ignore_ascii_case(hex);
            orbs = orbs.push(color_orb(
                t,
                parse_hex_color(hex),
                sel,
                22.0,
                Message::SetStrokeColor(hex.to_string()),
            ));
        }

        column![
            row![
                text(if vi { "MÀU SẮC & NÉT VẼ" } else { "COLOR & STROKE" })
                    .size(10.5)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::DEFAULT
                    })
                    .color(t.text_secondary),
                Space::new().width(Length::Fill),
                icon_tinted(IconKind::Sliders, 13.5, t.text_muted),
            ]
            .align_y(Alignment::Center),
            orbs,
            column![
                row![
                    text(if vi { "Độ đậm nét" } else { "Stroke Width" })
                        .size(11.5)
                        .color(t.text_secondary),
                    Space::new().width(Length::Fill),
                    text(format!("{:.1} px", app.stroke_width))
                        .size(11.0)
                        .font(Font::MONOSPACE)
                        .color(t.accent),
                ],
                slider(1.0..=14.0, app.stroke_width, Message::SetStrokeWidth)
                    .step(0.5_f32)
                    .style(optical_slider_style(t, t.accent)),
            ]
            .spacing(4),
            column![
                row![
                    text(if vi { "Độ mờ (Opacity)" } else { "Opacity" })
                        .size(11.5)
                        .color(t.text_secondary),
                    Space::new().width(Length::Fill),
                    text(format!("{:.0}%", app.tool_opacity * 100.0))
                        .size(11.0)
                        .font(Font::MONOSPACE)
                        .color(t.accent_secondary),
                ],
                slider(0.15..=1.0, app.tool_opacity, Message::SetToolOpacity)
                    .step(0.05_f32)
                    .style(optical_slider_style(t, t.accent_secondary)),
            ]
            .spacing(4),
            checkbox(app.tool_dashed)
                .label(if vi { "Nét đứt (Dashed)" } else { "Dashed line" })
                .size(15.0)
                .text_size(11.5)
                .style(studio_checkbox_style(t))
                .on_toggle(Message::SetToolDashed),
        ]
        .spacing(12)
        .into()
    };

    let card = container(card_body)
        .width(Length::Fixed(236.0))
        .padding(16)
        .style(glass_dock_style(t, 18.0));

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Right)
        .align_y(Vertical::Top)
        .padding(Padding { top: 14.0, right: 16.0, bottom: 0.0, left: 0.0 })
        .into()
}

/// Floating Inline Quick-Action Pill over selected text (Demo 1 & Demo 4 signature!)
fn build_quick_selection_pill(_app: &MinPdfApp, t: StudioTokens) -> Element<'_, Message> {
    let pill = container(
        row![
            color_orb(t, parse_hex_color("#07C7B2"), false, 16.0, Message::QuickHighlight("#07C7B2".into())),
            color_orb(t, parse_hex_color("#BDC2FF"), false, 16.0, Message::QuickHighlight("#BDC2FF".into())),
            color_orb(t, parse_hex_color("#38BDF8"), false, 16.0, Message::QuickHighlight("#38BDF8".into())),
            color_orb(t, parse_hex_color("#F59E0B"), false, 16.0, Message::QuickHighlight("#F59E0B".into())),
            v_divider(t, 15.0),
            button(icon_tinted(IconKind::Underline, 13.5, t.text_primary))
                .padding(Padding::from([4, 6]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::QuickUnderline),
            button(icon_tinted(IconKind::Copy, 13.5, t.text_primary))
                .padding(Padding::from([4, 6]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::QuickCopySelection),
            button(icon_tinted(IconKind::Close, 11.5, t.text_muted))
                .padding(Padding::from([4, 6]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::DismissQuickSelection),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([6, 12]))
    .style(glass_capsule_style(t));

    container(pill)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Top)
        .padding(Padding { top: 16.0, right: 0.0, bottom: 0.0, left: 0.0 })
        .into()
}

/// Floating Bottom Zoom & Paper Mode HUD Pill (Demo 1 & Demo 4!)
fn build_bottom_zoom_hud<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    tab: &'a crate::app::DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let is_obs = app.paper_theme == PaperTheme::Obsidian;

    let hud = container(
        row![
            button(icon_tinted(IconKind::ChevronLeft, 13.5, t.text_secondary))
                .padding(Padding::from([4, 6]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::PrevPage),
            text(format!("{} / {}", tab.current_page, tab.visible_page_count()))
                .size(12.0)
                .font(Font::MONOSPACE)
                .color(t.text_primary),
            button(icon_tinted(IconKind::ChevronRight, 13.5, t.text_secondary))
                .padding(Padding::from([4, 6]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::NextPage),
            v_divider(t, 14.0),
            button(icon_tinted(IconKind::Minus, 12.5, t.text_secondary))
                .padding(Padding::from([4, 5]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::ZoomOut),
            button(
                text(format!("{:.0}%", tab.zoom * 100.0))
                    .size(11.5)
                    .font(Font::MONOSPACE)
                    .color(t.text_primary),
            )
            .padding(Padding::from([4, 6]))
            .style(ghost_btn_style(t, false, 999.0))
            .on_press(Message::ZoomReset),
            button(icon_tinted(IconKind::Plus, 12.5, t.text_secondary))
                .padding(Padding::from([4, 5]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::ZoomIn),
            button(text("Fit").size(11.5).color(t.text_secondary))
                .padding(Padding::from([4, 8]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::ZoomFit),
            v_divider(t, 14.0),
            button(
                row![
                    container(Space::new().width(7).height(7)).style(move |_| container::Style {
                        background: Some(iced::Background::Color(if is_obs {
                            t.accent
                        } else {
                            t.text_muted
                        })),
                        border: iced::Border {
                            radius: 999.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                    text(app.paper_theme.label(vi))
                        .size(11.5)
                        .color(if is_obs { t.accent } else { t.text_secondary }),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([4, 10]))
            .style(ghost_btn_style(t, is_obs && t.is_dark, 999.0))
            .on_press(Message::CyclePaperTheme),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([5, 10]))
    .style(glass_capsule_style(t));

    container(hud)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Bottom)
        .padding(Padding { top: 0.0, right: 0.0, bottom: 18.0, left: 0.0 })
        .into()
}

// ============================================================================
// FULLSCREEN PRESENTATION MODE (F5 — Laser, Live Pen, Blackout/Whiteout)
// ============================================================================
fn build_presentation_view(app: &MinPdfApp, t: StudioTokens) -> Element<'_, Message> {
    let total = app.active_tab().map(|tab| tab.visible_page_count()).unwrap_or(1);
    let page = app.presentation_page;

    let stage_bg = if app.presentation_whiteout {
        Color::WHITE
    } else {
        Color::from_rgb8(0x06, 0x09, 0x12)
    };

    let slide_el: Element<'_, Message> = if app.presentation_blackout || app.presentation_whiteout {
        Space::new().width(Length::Fill).height(Length::Fill).into()
    } else if let Some(handle) = &app.presentation_slide {
        container(
            image(handle.clone())
                .width(Length::Fill)
                .height(Length::Fill)
                .content_fit(iced::ContentFit::Contain),
        )
        .padding(24)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else {
        container(text("Đang tải slide trình chiếu...").size(16.0).color(t.text_secondary))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
    };

    let overlay: Element<'_, Message> = Element::from(
        canvas(PresentationOverlay {
            laser_enabled: app.presentation_laser,
            pen_enabled: app.presentation_pen,
            laser_pos: app.presentation_laser_pos,
            strokes: &app.presentation_strokes,
        })
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .map(Message::PresentationCanvas);

    let hud = container(
        row![
            button(icon_tinted(IconKind::ChevronLeft, 14.5, Color::WHITE))
                .padding(6)
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::PresentationPrev),
            text(format!("{page} / {total}"))
                .size(12.5)
                .font(Font::MONOSPACE)
                .color(Color::WHITE),
            button(icon_tinted(IconKind::ChevronRight, 14.5, Color::WHITE))
                .padding(6)
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::PresentationNext),
            v_divider(t, 16.0),
            button(
                row![
                    icon_tinted(IconKind::Crosshair, 13.5, Color::from_rgb8(0xFB, 0x71, 0x85)),
                    text("Laser (L)").size(11.5).color(Color::WHITE),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5, 10]))
            .style(ghost_btn_style(t, app.presentation_laser, 999.0))
            .on_press(Message::PresentationToggleLaser),
            button(
                row![
                    icon_tinted(IconKind::PenLine, 13.5, t.accent),
                    text("Bút (P)").size(11.5).color(Color::WHITE),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5, 10]))
            .style(ghost_btn_style(t, app.presentation_pen, 999.0))
            .on_press(Message::PresentationTogglePen),
            button(
                row![
                    icon_tinted(IconKind::Trash, 13.0, Color::WHITE),
                    text("Xóa (C)").size(11.5).color(Color::WHITE),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5, 10]))
            .style(ghost_btn_style(t, false, 999.0))
            .on_press(Message::PresentationClearInk),
            button(
                row![
                    icon_tinted(IconKind::ScreenDark, 13.0, Color::WHITE),
                    text("Đen (B)").size(11.5).color(Color::WHITE),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5, 10]))
            .style(ghost_btn_style(t, app.presentation_blackout, 999.0))
            .on_press(Message::PresentationToggleBlackout),
            v_divider(t, 16.0),
            button(
                row![
                    icon_tinted(IconKind::Close, 12.5, Color::WHITE),
                    text("Thoát (Esc)").size(11.5).color(Color::WHITE),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5, 10]))
            .style(ghost_btn_style(t, false, 999.0))
            .on_press(Message::ExitPresentation),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([6, 12]))
    .style(glass_capsule_style(if t.is_lite {
        StudioTokens::optical_lite()
    } else {
        StudioTokens::vision_os_aurora_dark()
    }));

    let stage = container(stack![
        slide_el,
        overlay,
        container(hud)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Bottom)
            .padding(Padding { top: 0.0, right: 0.0, bottom: 22.0, left: 0.0 }),
    ])
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| container::Style {
        background: Some(iced::Background::Color(stage_bg)),
        ..Default::default()
    });

    stage.into()
}

// ============================================================================
// MODALS (Command Palette Ctrl+K, Shortcuts ?, Rust Studio Tools Alt+C)
// ============================================================================
fn build_modal_overlay(app: &MinPdfApp, t: StudioTokens, modal: ModalKind) -> Element<'_, Message> {
    let vi = app.is_vietnamese;
    let dialog: Element<'_, Message> = match modal {
        ModalKind::CommandPalette => {
            let cmd_btn = |label: &'static str, keys: &'static str, msg: Message| {
                button(
                    row![
                        text(label).size(12.5).color(t.text_primary),
                        Space::new().width(Length::Fill),
                        keycap(t, keys),
                    ]
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([8, 12]))
                .style(ghost_btn_style(t, false, 10.0))
                .on_press(msg)
            };

            container(
                column![
                    text_input(
                        if vi {
                            "Gõ :số_trang (VD :2) để nhảy trang, hoặc chọn lệnh nhanh..."
                        } else {
                            "Type :page (e.g. :2) to jump, or choose a quick command..."
                        },
                        &app.command_query,
                    )
                    .size(13.0)
                    .padding(Padding::from([10, 12]))
                    .style(glass_input_style(t))
                    .on_input(Message::CommandQueryChanged)
                    .on_submit(Message::SubmitCommandPalette),
                    cmd_btn(if vi { "Mở tệp PDF mới" } else { "Open PDF File" }, "Ctrl+O", Message::OpenFileDialog),
                    cmd_btn(if vi { "Tạo tài liệu mẫu 3 trang Tiếng Việt" } else { "Create 3-Page Sample PDF" }, "Sample", Message::OpenSamplePdf),
                    cmd_btn(if vi { "Lưu tài liệu nguyên tử" } else { "Atomic Save PDF" }, "Ctrl+S", Message::SaveActivePdf),
                    cmd_btn(if vi { "Bật/Tắt Giấy tối Smart Obsidian" } else { "Toggle Obsidian Paper" }, "Ctrl+Shift+D", Message::CyclePaperTheme),
                    cmd_btn(
                        if vi {
                            "Đổi chế độ: Obsidian Aurora / Luminous Pearl / Optical Lite"
                        } else {
                            "Cycle Mode: Obsidian Aurora / Luminous Pearl / Optical Lite"
                        },
                        "Theme",
                        Message::TogglePalette,
                    ),
                    cmd_btn(if vi { "Trình chiếu toàn màn hình" } else { "Fullscreen Presentation" }, "F5", Message::StartPresentation),
                    cmd_btn(if vi { "Nén PDF, Gộp & Metadata (Rust Core)" } else { "Rust Compress, Merge & Metadata" }, "Alt+C", Message::OpenModal(ModalKind::RustTools)),
                ]
                .spacing(6),
            )
            .width(Length::Fixed(520.0))
            .padding(16)
            .style(glass_modal_style(t))
            .into()
        }
        ModalKind::Shortcuts => {
            let filter = app.shortcut_filter.trim().to_lowercase();
            let mut list = column![].spacing(4);
            for s in all_shortcuts(vi) {
                if !filter.is_empty()
                    && !s.action.to_lowercase().contains(&filter)
                    && !s.keys.to_lowercase().contains(&filter)
                    && !s.category.to_lowercase().contains(&filter)
                {
                    continue;
                }
                list = list.push(
                    container(
                        row![
                            text(s.category).size(11.0).color(t.text_muted).width(Length::Fixed(130.0)),
                            text(s.action).size(12.0).color(t.text_primary).width(Length::Fill),
                            keycap(t, s.keys),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .padding(Padding::from([7, 8])),
                );
                list = list.push(h_divider(t));
            }

            container(
                column![
                    row![
                        column![
                            text(if vi { "Bảng Phím Tắt MinPDF Studio 3.0" } else { "MinPDF Studio 3.0 Shortcuts" })
                                .size(15.5)
                                .font(Font {
                                    weight: iced::font::Weight::Semibold,
                                    ..Font::DEFAULT
                                })
                                .color(t.text_primary),
                            text(if vi {
                                "Nhấn Ctrl+/ hoặc ? bất cứ lúc nào để mở bảng này"
                            } else {
                                "Press Ctrl+/ or ? anytime to toggle this cheat sheet"
                            })
                            .size(11.5)
                            .color(t.text_secondary),
                        ]
                        .spacing(2),
                        Space::new().width(Length::Fill),
                        button(icon_tinted(IconKind::Close, 13.0, t.text_secondary))
                            .padding(6)
                            .style(ghost_btn_style(t, false, 8.0))
                            .on_press(Message::CloseModal),
                    ]
                    .align_y(Alignment::Center),
                    text_input(
                        if vi { "Lọc phím tắt (VD: highlight, Obsidian, Ctrl+S)..." } else { "Filter shortcuts..." },
                        &app.shortcut_filter,
                    )
                    .size(12.0)
                    .padding(Padding::from([8, 10]))
                    .style(glass_input_style(t))
                    .on_input(Message::ShortcutFilterChanged),
                    scrollable(list)
                        .height(Length::Fixed(380.0))
                        .style(quiet_scrollable_style(t)),
                ]
                .spacing(12),
            )
            .width(Length::Fixed(680.0))
            .padding(22)
            .style(glass_modal_style(t))
            .into()
        }
        ModalKind::RustTools => {
            container(
                column![
                    row![
                        column![
                            text(if vi { "Công Cụ Xử Lý PDF Thuần Rust (minpdf-core)" } else { "Pure Rust PDF Studio Tools" })
                                .size(15.0)
                                .font(Font {
                                    weight: iced::font::Weight::Semibold,
                                    ..Font::DEFAULT
                                })
                                .color(t.text_primary),
                            text(if vi {
                                "Nén đa luồng Rayon, gộp nhiều PDF bằng lopdf & quản lý Metadata Unicode"
                            } else {
                                "Rayon parallel compression, lopdf merge & UTF-16BE Metadata"
                            })
                            .size(11.5)
                            .color(t.text_secondary),
                        ]
                        .spacing(2),
                        Space::new().width(Length::Fill),
                        button(icon_tinted(IconKind::Close, 13.0, t.text_secondary))
                            .padding(6)
                            .style(ghost_btn_style(t, false, 8.0))
                            .on_press(Message::CloseModal),
                    ]
                    .align_y(Alignment::Center),
                    container(
                        column![
                            text(if vi { "NÉN GIẢM DUNG LƯỢNG PDF (RAYON)" } else { "COMPRESS PDF (RAYON)" })
                                .size(10.5)
                                .font(Font {
                                    weight: iced::font::Weight::Semibold,
                                    ..Font::DEFAULT
                                })
                                .color(t.accent),
                            row![
                                button(text(if vi { "Nén cực đại" } else { "Extreme" }).size(12.0))
                                    .width(Length::Fill)
                                    .padding(Padding::from([8, 10]))
                                    .style(soft_btn_style(t))
                                    .on_press(Message::CompressActive("extreme".into())),
                                button(text(if vi { "Cân bằng" } else { "Balanced" }).size(12.0))
                                    .width(Length::Fill)
                                    .padding(Padding::from([8, 10]))
                                    .style(soft_btn_style(t))
                                    .on_press(Message::CompressActive("balanced".into())),
                                button(text(if vi { "Không suy hao" } else { "Lossless" }).size(12.0))
                                    .width(Length::Fill)
                                    .padding(Padding::from([8, 10]))
                                    .style(soft_btn_style(t))
                                    .on_press(Message::CompressActive("lossless".into())),
                            ]
                            .spacing(8),
                        ]
                        .spacing(10),
                    )
                    .padding(14)
                    .style(glass_recessed_style(t, 14.0)),
                    container(
                        row![
                            column![
                                text(if vi { "Gộp nhiều tệp PDF thành 1 tài liệu" } else { "Merge Multiple PDFs" })
                                    .size(12.5)
                                    .font(Font {
                                        weight: iced::font::Weight::Semibold,
                                        ..Font::DEFAULT
                                    })
                                    .color(t.text_primary),
                                text(if vi { "Bảo toàn nguyên vẹn font & vector gốc" } else { "Preserves native fonts & vectors" })
                                    .size(11.0)
                                    .color(t.text_secondary),
                            ]
                            .spacing(2),
                            Space::new().width(Length::Fill),
                            button(text(if vi { "Chọn PDF..." } else { "Select PDFs..." }).size(12.0).color(t.accent_fg))
                                .padding(Padding::from([8, 14]))
                                .style(cta_btn_style(t))
                                .on_press(Message::MergeExternalPdfs),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .padding(14)
                    .style(glass_recessed_style(t, 14.0)),
                    container(
                        column![
                            text("METADATA UNICODE (UTF-16BE)")
                                .size(10.5)
                                .font(Font {
                                    weight: iced::font::Weight::Semibold,
                                    ..Font::DEFAULT
                                })
                                .color(t.text_secondary),
                            text_input("Tiêu đề (Title)", &app.meta_title)
                                .size(12.0)
                                .padding(Padding::from([7, 10]))
                                .style(glass_input_style(t))
                                .on_input(Message::MetaTitleChanged),
                            text_input("Tác giả (Author)", &app.meta_author)
                                .size(12.0)
                                .padding(Padding::from([7, 10]))
                                .style(glass_input_style(t))
                                .on_input(Message::MetaAuthorChanged),
                            text_input("Chủ đề (Subject)", &app.meta_subject)
                                .size(12.0)
                                .padding(Padding::from([7, 10]))
                                .style(glass_input_style(t))
                                .on_input(Message::MetaSubjectChanged),
                            row![
                                Space::new().width(Length::Fill),
                                button(text(if vi { "Xóa sạch Metadata" } else { "Scrub Metadata" }).size(12.0))
                                    .padding(Padding::from([8, 12]))
                                    .style(soft_btn_style(t))
                                    .on_press(Message::ScrubMetadata),
                                button(text(if vi { "Cập nhật" } else { "Save Metadata" }).size(12.0).color(t.accent_fg))
                                    .padding(Padding::from([8, 14]))
                                    .style(cta_btn_style(t))
                                    .on_press(Message::SaveMetadata),
                            ]
                            .spacing(8),
                        ]
                        .spacing(8),
                    )
                    .padding(14)
                    .style(glass_recessed_style(t, 14.0)),
                ]
                .spacing(14),
            )
            .width(Length::Fixed(540.0))
            .padding(22)
            .style(glass_modal_style(t))
            .into()
        }
    };

    mouse_area(
        container(mouse_area(dialog).on_press(Message::NoOp))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(scrim_style(t)),
    )
    .on_press(Message::CloseModal)
    .into()
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}
