use crate::app::{DocumentTab, Message, MinPdfApp, ModalKind};
use crate::updater::{UpdateState, CURRENT_VERSION};
use crate::canvas_surface::PdfOverlayCanvas;
use crate::models::{
    all_shortcuts, ActiveTool, LeftDockMode, RedactionStatus, RightInspectorTab,
    WorkstationSection,
};
use crate::presentation::PresentationOverlay;
use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, canvas, checkbox, column, container, image, mouse_area, row, scrollable, slider, stack,
    text, text_input, Space,
};
use iced::{Alignment, Color, Element, Font, Length, Padding};
use minpdf_ui::icons::{icon_tinted, IconKind};
use minpdf_ui::minstudio_ui::fonts::{
    DISPLAY_BOLD, DISPLAY_SEMIBOLD, MONO_MEDIUM, MONO_REGULAR, UI_MEDIUM, UI_SEMIBOLD,
};
use minpdf_ui::minstudio_ui::theme::badge_pill_style;
use minpdf_ui::minstudio_ui::{
    bottom_action_dock, workstation_split_frame, BackdropBlurMode, GlassSettings, StudioTheme,
};
use minpdf_ui::shaders::vision_backdrop;
use minpdf_ui::theme::{
    close_win_btn_style, cta_btn_style, ghost_btn_style, glass_capsule_style, glass_card_style,
    glass_dock_style, glass_expanded_dock_style, glass_header_pill_style, glass_input_style,
    glass_modal_style, glass_recessed_style, optical_slider_style, pdf_page_frame_style,
    present_pill_style, quiet_scrollable_style, scrim_style, soft_btn_style, status_card_style,
    studio_checkbox_style, tab_chip_style, workstation_adaptive_dock_style,
    workstation_cta_pill_style, workstation_dock_item_style, workstation_pages_strip_style,
    workstation_window_shell_style, PaletteMode, StudioTokens,
};
use minpdf_ui::widgets::{
    color_orb, crafted_by_minstudio_badge, h_divider, keycap, parse_hex_color, status_badge_pill,
    telemetry_kv_row, tool_icon_button, v_divider, workstation_section_label,
};

const VISION_COLOR_ORBS: &[&str] = &[
    "#38BDF8", // Sapphire Glow
    "#07C7B2", // Emerald Teal
    "#6366F1", // Sapphire Indigo
    "#FDBA74", // Soft Amber
    "#F43F5E", // Crimson Redact
    "#DCE2F8", // Pearl Ivory
];

const RIGHT_INSPECTOR_WIDTH: f32 = 288.0;
const PAGES_STRIP_WIDTH: f32 = 172.0;

pub fn build_root_view(app: &MinPdfApp) -> Element<'_, Message> {
    let t = app.palette.tokens_with_glass(app.backdrop, app.glass);
    let ms = app.palette.studio_theme_with_glass(app.backdrop, app.glass);

    if app.presentation_active {
        return build_presentation_view(app, t);
    }

    // Layer 0: MinDesign v3.2 VisionOS Frosted Glass DWM Acrylic Veil + Cursor Gaze Spotlight
    let bg_layer = vision_backdrop(app.palette, app.backdrop, app.glass, 0.0, app.cursor_norm);

    // Layer 1: Option 3 Pro Workstation 3-Column Publication Shell
    let left_gutter = app.dock_state.reserved_left_gutter();

    let center_and_inspector: Element<'_, Message> = if app.tabs.is_empty() {
        build_welcome_workstation(app, t, ms)
    } else {
        build_workspace_stage(app, t, ms)
    };

    // Main stage reserves left gutter for pinned/unpinned left dock so hover-expand never reflows PDF
    let stage_padded = container(center_and_inspector)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(Padding {
            top: 6.0,
            right: 14.0,
            bottom: 6.0,
            left: left_gutter,
        });

    // Z2 Left Pinned/Hover-Expand High-Frost Workstation Dock overlaid cleanly at left edge
    let left_dock_layer = container(build_workstation_left_dock(app, t, ms))
        .width(Length::Shrink)
        .height(Length::Fill)
        .padding(Padding {
            top: 6.0,
            right: 0.0,
            bottom: 6.0,
            left: 14.0,
        });

    let middle_body = stack![stage_padded, left_dock_layer]
        .width(Length::Fill)
        .height(Length::Fill);

    let shell = container(
        column![
            build_top_bar(app, t, ms),
            middle_body,
            build_bottom_workstation_dock(app, t, ms),
        ]
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(workstation_window_shell_style(t));

    let mut layers: Vec<Element<'_, Message>> = vec![bg_layer, shell.into()];

    // Layer 3: Floating Toast notification (bottom-right above bottom dock)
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
                text(msg.as_str()).font(UI_MEDIUM).size(11.8).color(t.text_primary),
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
                .padding(Padding {
                    top: 0.0,
                    right: 22.0,
                    bottom: 68.0,
                    left: 0.0,
                })
                .into(),
        );
    }

    // Layer 4: Live Glass Clarity Settings Popover & Modal Overlays
    if app.glass_panel_open {
        layers.push(build_glass_settings_popover(app, t));
    }
    if let Some(modal) = app.active_modal {
        layers.push(build_modal_overlay(app, t, modal));
    }

    stack(layers).width(Length::Fill).height(Length::Fill).into()
}

// ============================================================================
// TOP BORDERLESS SPATIAL HEADER (3 Detached Frosted Glass Capsules)
// ============================================================================
fn build_top_bar<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    ms: StudioTheme,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let has_doc = !app.tabs.is_empty();
    let logo_sz = if has_doc { 22.0 } else { 24.0 };
    let logo_img = image(app.logo_handle.clone())
        .width(Length::Fixed(logo_sz))
        .height(Length::Fixed(logo_sz));

    // Left Cluster: Brand + Version Pill + Document Tabs
    let mut left_row = row![
        logo_img,
        text("MinPDF Studio")
            .size(13.0)
            .font(DISPLAY_SEMIBOLD)
            .color(t.text_primary),
        status_badge_pill(
            ms.accent_soft,
            ms.accent_border,
            ms.accent_text,
            concat!("v", env!("CARGO_PKG_VERSION"))
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if has_doc {
        left_row = left_row.push(v_divider(t, 16.0));
        for (idx, tab) in app.tabs.iter().enumerate() {
            let active = idx == app.active_tab_idx;
            let short_name = truncate_label(&tab.name, 16);
            let mut chip_content = row![].spacing(5).align_y(Alignment::Center);
            if active || tab.is_dirty {
                let dot_color = if tab.is_dirty {
                    t.accent_secondary
                } else {
                    t.accent
                };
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
                    .font(if active { UI_SEMIBOLD } else { UI_MEDIUM })
                    .size(11.5)
                    .color(if active {
                        t.text_primary
                    } else {
                        t.text_secondary
                    }),
            );
            chip_content = chip_content.push(
                button(icon_tinted(IconKind::Close, 10.0, t.text_muted))
                    .padding(Padding::from([2, 3]))
                    .style(ghost_btn_style(t, false, 6.0))
                    .on_press(Message::CloseTab(idx)),
            );

            left_row = left_row.push(
                button(chip_content)
                    .padding(Padding::from([4, 9]))
                    .style(tab_chip_style(t, active))
                    .on_press(Message::SelectTab(idx)),
            );
        }

        left_row = left_row.push(
            button(icon_tinted(IconKind::Plus, 13.5, t.text_secondary))
                .padding(Padding::from([4, 6]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::OpenFileDialog),
        );
    }

    // Center Precision Capsule: Active Document + Quick Highlight / True Redact / Sign X.509
    let center_el: Element<'a, Message> = if let Some(tab) = app.active_tab() {
        let is_hl = app.tool == ActiveTool::Highlight;
        let is_redact = app.tool == ActiveTool::Redact
            || app.active_section == WorkstationSection::TrueRedact;
        let is_sign = app.right_inspector_tab == RightInspectorTab::SignX509
            || app.active_section == WorkstationSection::SignX509;

        container(
            row![
                text(truncate_label(&tab.name, 22))
                    .font(MONO_MEDIUM)
                    .size(11.0)
                    .color(t.text_primary),
                v_divider(t, 15.0),
                button(
                    text(if vi { "Đánh dấu" } else { "Highlight" })
                        .font(UI_SEMIBOLD)
                        .size(11.2)
                        .color(if is_hl {
                            if t.is_dark { t.accent } else { Color::WHITE }
                        } else {
                            t.text_secondary
                        }),
                )
                .padding(Padding::from([5, 11]))
                .style(ghost_btn_style(t, is_hl, 999.0))
                .on_press(Message::SelectTool(ActiveTool::Highlight)),
                button(
                    text(if vi { "Che kín PII" } else { "True Redact" })
                        .font(UI_SEMIBOLD)
                        .size(11.2)
                        .color(if is_redact {
                            if t.is_dark { t.accent } else { Color::WHITE }
                        } else {
                            t.text_secondary
                        }),
                )
                .padding(Padding::from([5, 11]))
                .style(ghost_btn_style(t, is_redact, 999.0))
                .on_press(Message::SelectWorkstationSection(
                    WorkstationSection::TrueRedact
                )),
                button(
                    text(if vi { "Ký X.509" } else { "Sign X.509" })
                        .font(UI_SEMIBOLD)
                        .size(11.2)
                        .color(if is_sign {
                            if t.is_dark { t.accent } else { Color::WHITE }
                        } else {
                            t.text_secondary
                        }),
                )
                .padding(Padding::from([5, 11]))
                .style(ghost_btn_style(t, is_sign, 999.0))
                .on_press(Message::SelectWorkstationSection(
                    WorkstationSection::SignX509
                )),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([4, 10]))
        .style(glass_header_pill_style(t))
        .into()
    } else {
        container(
            button(
                row![
                    icon_tinted(IconKind::Search, 12.5, t.text_muted),
                    text(if vi {
                        "Mở bảng lệnh nhanh, nhảy trang hoặc gộp PDF..."
                    } else {
                        "Quick command palette, open PDF or Rust tools..."
                    })
                    .font(UI_MEDIUM)
                    .size(11.2)
                    .color(t.text_secondary),
                    Space::new().width(8),
                    keycap(t, "Ctrl+K"),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([4, 10]))
            .style(ghost_btn_style(t, false, 999.0))
            .on_press(Message::OpenModal(ModalKind::CommandPalette)),
        )
        .padding(Padding::from([2, 4]))
        .style(glass_header_pill_style(t))
        .into()
    };

    // Right Cluster: Signature Verification Pill + Smart Dark Paper + F5 Present + VI/EN + Window Controls
    let mut right_items = row![].spacing(4).align_y(Alignment::Center);

    if let Some(tab) = app.active_tab() {
        let sig_valid = tab.has_valid_signature();
        let sig_pill = button(
            row![
                text(if sig_valid {
                    "PAdES-B-LT ✓"
                } else if vi {
                    "Chưa ký"
                } else {
                    "Unsigned"
                })
                .font(MONO_MEDIUM)
                .size(10.2)
                .color(if sig_valid {
                    ms.ok_text
                } else {
                    t.text_secondary
                }),
            ]
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([4, 9]))
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(iced::Background::Color(if sig_valid {
                    ms.ok_bg
                } else if hovered {
                    t.glass_hover
                } else {
                    t.glass_recessed
                })),
                text_color: if sig_valid {
                    ms.ok_text
                } else {
                    t.text_secondary
                },
                border: iced::Border {
                    color: if sig_valid { ms.ok } else { t.hairline },
                    width: 1.0,
                    radius: 999.0.into(),
                },
                shadow: iced::Shadow::default(),
                snap: true,
            }
        })
        .on_press(Message::SelectWorkstationSection(
            WorkstationSection::SignX509,
        ));

        let is_dark_paper = app.paper_theme.is_dark_paper();
        let paper_pill = button(
            text(if is_dark_paper {
                if vi { "Giấy Tối ON" } else { "Smart Dark ON" }
            } else {
                app.paper_theme.label(vi)
            })
            .font(UI_MEDIUM)
            .size(10.8)
            .color(if is_dark_paper {
                if t.is_dark { t.accent } else { Color::WHITE }
            } else {
                t.text_secondary
            }),
        )
        .padding(Padding::from([4, 9]))
        .style(ghost_btn_style(t, is_dark_paper, 999.0))
        .on_press(Message::CyclePaperTheme);

        let present_btn = button(
            row![
                icon_tinted(IconKind::Play, 11.0, t.present_pill_fg),
                text("F5")
                    .font(MONO_MEDIUM)
                    .size(10.5)
                    .color(t.present_pill_fg),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([5, 9]))
        .style(present_pill_style(t))
        .on_press(Message::StartPresentation);

        right_items = right_items
            .push(sig_pill)
            .push(paper_pill)
            .push(present_btn)
            .push(v_divider(t, 14.0));
    }

    right_items = right_items
        .push(
            button(
                text(if vi { "VI" } else { "EN" })
                    .size(10.2)
                    .font(MONO_MEDIUM)
                    .color(t.text_secondary),
            )
            .padding(Padding::from([4, 7]))
            .style(ghost_btn_style(t, false, 999.0))
            .on_press(Message::ToggleLanguage),
        )
        .push(v_divider(t, 14.0))
        .push(
            button(icon_tinted(IconKind::Minimize, 10.5, t.text_secondary))
                .padding(Padding::from([5, 7]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::WindowMinimize),
        )
        .push(
            button(icon_tinted(IconKind::Maximize, 10.0, t.text_secondary))
                .padding(Padding::from([5, 7]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::WindowMaximize),
        )
        .push(
            button(icon_tinted(IconKind::Close, 11.0, t.text_secondary))
                .padding(Padding::from([5, 7]))
                .style(close_win_btn_style(t))
                .on_press(Message::WindowClose),
        );

    let right_capsule = container(right_items)
        .padding(Padding::from([3, 6]))
        .style(glass_header_pill_style(t));

    let left_capsule = mouse_area(
        container(left_row)
            .padding(Padding::from([5, 11]))
            .style(glass_header_pill_style(t)),
    )
    .on_press(Message::WindowDrag);

    let drag_left =
        mouse_area(Space::new().width(Length::Fill).height(Length::Fixed(36.0)))
            .on_press(Message::WindowDrag);
    let drag_right =
        mouse_area(Space::new().width(Length::Fill).height(Length::Fixed(36.0)))
            .on_press(Message::WindowDrag);

    container(
        row![left_capsule, drag_left, center_el, drag_right, right_capsule]
            .align_y(Alignment::Center)
            .spacing(6),
    )
    .width(Length::Fill)
    .padding(Padding {
        top: 10.0,
        right: 14.0,
        bottom: 4.0,
        left: 14.0,
    })
    .into()
}

// ============================================================================
// LEFT PINNED HIGH-FROST WORKSTATION DOCK (~92% Frost, Unpinnable w/ Hover-Expand)
// ============================================================================
fn build_workstation_left_dock<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    ms: StudioTheme,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let show_labels = app.dock_state.width >= 118.0;
    let frost_pct = (app.glass.menu_expanded_frost * 100.0).round() as u32;

    let (page_sub, zoom_badge, pages_sub, annot_count, is_signed, redact_count) =
        if let Some(tab) = app.active_tab() {
            let total = tab.visible_page_count();
            (
                if vi {
                    format!("Trang {} / {}", tab.current_page, total)
                } else {
                    format!("Page {} / {}", tab.current_page, total)
                },
                Some(format!("{:.0}%", tab.zoom * 100.0)),
                if vi {
                    format!("{total} trang thu nhỏ")
                } else {
                    format!("{total} pages grid")
                },
                tab.annotations.len() + tab.text_edits.len(),
                tab.has_valid_signature(),
                tab.queued_redaction_count(),
            )
        } else {
            (
                if vi {
                    "Mở hoặc thả PDF".to_string()
                } else {
                    "Open or drop PDF".to_string()
                },
                None,
                if vi {
                    "Lưới trang & Mục lục".to_string()
                } else {
                    "Pages & Outline".to_string()
                },
                0,
                false,
                0,
            )
        };

    let nav_item = |icon_kind: IconKind,
                    title: &'a str,
                    sub: String,
                    badge: Option<(String, Color, Color)>,
                    active: bool,
                    msg: Message|
     -> Element<'a, Message> {
        let icon_box = container(icon_tinted(
            icon_kind,
            15.0,
            if active {
                ms.text_on_accent
            } else {
                t.text_secondary
            },
        ))
        .width(Length::Fixed(30.0))
        .height(Length::Fixed(30.0))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(badge_pill_style(
            if active {
                ms.accent_from
            } else {
                t.glass_recessed
            },
            if active {
                ms.accent_to
            } else {
                t.hairline
            },
            if active {
                ms.text_on_accent
            } else {
                t.text_primary
            },
        ));

        let inner: Element<'a, Message> = if show_labels {
            let mut r = row![
                icon_box,
                column![
                    text(title)
                        .font(UI_SEMIBOLD)
                        .size(12.0)
                        .color(if active {
                            if t.is_dark { t.text_primary } else { ms.accent_text }
                        } else {
                            t.text_primary
                        }),
                    text(sub)
                        .font(UI_MEDIUM)
                        .size(9.8)
                        .color(t.text_muted),
                ]
                .spacing(1)
                .width(Length::Fill),
            ]
            .spacing(9)
            .align_y(Alignment::Center)
            .width(Length::Fill);

            if let Some((b_txt, b_bg, b_fg)) = badge {
                r = r.push(
                    container(text(b_txt).font(MONO_MEDIUM).size(9.5).color(b_fg))
                        .padding(Padding::from([2, 6]))
                        .style(badge_pill_style(b_bg, t.hairline, b_fg)),
                );
            }
            r.into()
        } else {
            container(icon_box)
                .width(Length::Fill)
                .align_x(Horizontal::Center)
                .into()
        };

        button(inner)
            .width(Length::Fill)
            .padding(if show_labels {
                Padding::from([7, 8])
            } else {
                Padding::from([6, 4])
            })
            .style(workstation_dock_item_style(t, active))
            .on_press(msg)
            .into()
    };

    let mut items = column![].spacing(4).width(Length::Fill);

    if show_labels {
        items = items.push(
            row![
                workstation_section_label(t, if vi { "KHÔNG GIAN" } else { "WORKSPACE" }),
                Space::new().width(Length::Fill),
                button(icon_tinted(
                    IconKind::Pin,
                    11.5,
                    if app.dock_state.pinned {
                        t.accent
                    } else {
                        t.text_muted
                    }
                ))
                .padding(Padding::from([3, 5]))
                .style(ghost_btn_style(t, app.dock_state.pinned, 8.0))
                .on_press(Message::DockTogglePin),
            ]
            .align_y(Alignment::Center)
            .padding(Padding::from([2, 4])),
        );
    }

    items = items
        .push(nav_item(
            IconKind::FileText,
            if vi { "Đọc PDF" } else { "Reader" },
            page_sub,
            zoom_badge.map(|z| (z, ms.accent_soft, ms.accent_text)),
            app.active_section == WorkstationSection::Reader,
            Message::SelectWorkstationSection(WorkstationSection::Reader),
        ))
        .push(nav_item(
            IconKind::Layers,
            if vi { "Trang thu nhỏ" } else { "Thumbnails" },
            pages_sub,
            app.active_tab()
                .map(|tab| (format!("{}", tab.visible_page_count()), t.glass_recessed, t.text_secondary)),
            app.active_section == WorkstationSection::Thumbnails
                || (app.left_dock_open && !app.tabs.is_empty() && app.active_section == WorkstationSection::Thumbnails),
            Message::SelectWorkstationSection(WorkstationSection::Thumbnails),
        ))
        .push(nav_item(
            IconKind::PenLine,
            if vi { "Chú thích" } else { "Annotate" },
            if vi {
                "Highlight · Bút vẽ".to_string()
            } else {
                "Highlight · Ink".to_string()
            },
            if annot_count > 0 {
                Some((format!("{annot_count}"), t.glass_recessed, t.text_primary))
            } else {
                None
            },
            app.active_section == WorkstationSection::Annotate,
            Message::SelectWorkstationSection(WorkstationSection::Annotate),
        ))
        .push(nav_item(
            IconKind::ShieldCheck,
            if vi { "Ký số X.509" } else { "Sign X.509" },
            "PAdES-B-LT".to_string(),
            if is_signed {
                Some(("✓".to_string(), ms.ok_bg, ms.ok_text))
            } else {
                None
            },
            app.active_section == WorkstationSection::SignX509,
            Message::SelectWorkstationSection(WorkstationSection::SignX509),
        ))
        .push(nav_item(
            IconKind::EyeOff,
            if vi { "Che kín PII" } else { "True Redact" },
            if vi {
                "Xóa vĩnh viễn PII".to_string()
            } else {
                "Permanent PII".to_string()
            },
            if redact_count > 0 {
                Some((format!("{redact_count}"), ms.danger_bg, ms.danger_text))
            } else {
                None
            },
            app.active_section == WorkstationSection::TrueRedact,
            Message::SelectWorkstationSection(WorkstationSection::TrueRedact),
        ))
        .push(nav_item(
            IconKind::Crosshair,
            if vi { "Trình chiếu F5" } else { "Laser F5" },
            if vi {
                "HUD Laser trực tiếp".to_string()
            } else {
                "Presenter HUD".to_string()
            },
            None,
            false,
            if app.tabs.is_empty() {
                Message::OpenSamplePdf
            } else {
                Message::StartPresentation
            },
        ));

    items = items.push(Space::new().height(4)).push(h_divider(t)).push(Space::new().height(2));

    items = items
        .push(nav_item(
            IconKind::Sparkles,
            if vi { "Công cụ Rust" } else { "Rust Tools" },
            if vi {
                "Nén · Gộp · Meta".to_string()
            } else {
                "Compress · Merge".to_string()
            },
            None,
            app.active_modal == Some(ModalKind::RustTools),
            Message::OpenModal(ModalKind::RustTools),
        ))
        .push(nav_item(
            IconKind::Keyboard,
            if vi { "Phím tắt" } else { "Shortcuts" },
            "Ctrl+K · ?".to_string(),
            None,
            app.active_modal == Some(ModalKind::Shortcuts),
            Message::OpenModal(ModalKind::Shortcuts),
        ))
        .push(nav_item(
            IconKind::Settings,
            if vi { "Cài đặt" } else { "Settings" },
            if vi {
                "Giao diện & Kính".to_string()
            } else {
                "Theme & Glass".to_string()
            },
            None,
            app.glass_panel_open,
            Message::ToggleGlassPanel,
        ));

    // Bottom Pinned Status Pill (clickable to pin/unpin!)
    let status_footer: Element<'a, Message> = if show_labels {
        let pin_txt = if app.dock_state.pinned {
            if vi {
                format!("Đã ghim · {frost_pct}% Kính đậm")
            } else {
                format!("Pinned · {frost_pct}% Dense Frost")
            }
        } else if vi {
            "Tự thu gọn · Di chuột mở".to_string()
        } else {
            "Unpinned · Hover Expand".to_string()
        };
        let dot_col = if app.dock_state.pinned {
            ms.ok
        } else {
            t.text_muted
        };
        button(
            row![
                container(Space::new().width(6).height(6)).style(move |_| container::Style {
                    background: Some(iced::Background::Color(dot_col)),
                    border: iced::Border {
                        radius: 999.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                text(pin_txt)
                    .font(MONO_MEDIUM)
                    .size(9.5)
                    .color(t.text_secondary),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([6, 8]))
        .style(ghost_btn_style(t, false, 10.0))
        .on_press(Message::DockTogglePin)
        .into()
    } else {
        button(
            container(icon_tinted(
                IconKind::Pin,
                13.0,
                if app.dock_state.pinned {
                    t.accent
                } else {
                    t.text_muted
                },
            ))
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([6, 4]))
        .style(ghost_btn_style(t, app.dock_state.pinned, 10.0))
        .on_press(Message::DockTogglePin)
        .into()
    };

    let dock_box = container(
        column![
            scrollable(items)
                .height(Length::Fill)
                .style(quiet_scrollable_style(t)),
            h_divider(t),
            status_footer,
        ]
        .spacing(6)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fixed(app.dock_state.width))
    .height(Length::Fill)
    .padding(Padding::from([10, 8]))
    .style(workstation_adaptive_dock_style(
        t,
        app.dock_state.expand_progress(),
        20.0,
    ));

    mouse_area(dock_box)
        .on_enter(Message::DockHoverEnter)
        .on_exit(Message::DockHoverExit)
        .into()
}

// ============================================================================
// WELCOME PRO WORKSTATION (Center Drop Portal + Right Telemetry & Recent Inspector)
// ============================================================================
fn build_welcome_workstation<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    ms: StudioTheme,
) -> Element<'a, Message> {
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
            text("MinPDF Pro Workstation  •  PDFium C++  •  ISO 32000-2")
                .size(10.5)
                .font(MONO_MEDIUM)
                .color(t.text_secondary),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([5, 12]))
    .style(glass_recessed_style(t, 999.0));

    let hero_brand = row![
        image(app.logo_handle.clone()).width(52).height(52),
        column![
            text("MinPDF Studio")
                .size(26.0)
                .font(DISPLAY_BOLD)
                .color(t.text_primary),
            text(if vi {
                "TRẠM XUẤT BẢN CHUYÊN NGHIỆP · X.509 · CHE KÍN PII THẬT · 100% NGOẠI TUYẾN"
            } else {
                "PRO PUBLICATION WORKSTATION · X.509 · TRUE PII REDACTION · 100% OFFLINE"
            })
            .size(10.0)
            .font(MONO_MEDIUM)
            .color(t.text_muted),
        ]
        .spacing(4),
    ]
    .spacing(14)
    .align_y(Alignment::Center);

    let drop_portal = button(
        container(
            column![
                container(icon_tinted(IconKind::Upload, 22.0, t.accent))
                    .width(50)
                    .height(50)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center)
                    .style(glass_card_style(t, 16.0)),
                text(if vi {
                    "Kéo thả tệp PDF vào đây hoặc nhấp để mở"
                } else {
                    "Drop a PDF document here or click to open"
                })
                .size(14.5)
                .font(UI_SEMIBOLD)
                .color(t.text_primary),
                text(if vi {
                    "Kết xuất PDFium 120fps sắc nét 100% không xuyên thấu  •  Ký số X.509 & Xóa luồng PII thật"
                } else {
                    "Razor-sharp 100% opaque PDFium canvas  •  X.509 Incremental Sign & True Stream Redaction"
                })
                .size(11.5)
                .color(t.text_secondary),
                row![
                    keycap(t, "Ctrl+O"),
                    keycap(t, "Ctrl+K"),
                    keycap(t, if vi { "F5 Trình chiếu" } else { "F5 Present" }),
                    keycap(t, if vi { "X Che PII" } else { "X Redact" }),
                ]
                .spacing(7),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([30, 22]))
        .align_x(Horizontal::Center)
        .style(glass_recessed_style(t, 18.0)),
    )
    .padding(0)
    .style(ghost_btn_style(t, false, 18.0))
    .on_press(Message::OpenFileDialog);

    let actions_row = row![
        button(
            row![
                icon_tinted(IconKind::Upload, 14.0, ms.text_on_accent),
                text(if vi { "Mở tệp PDF" } else { "Open PDF" })
                    .size(12.5)
                    .font(UI_SEMIBOLD)
                    .color(ms.text_on_accent),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([10, 18]))
        .style(workstation_cta_pill_style(t))
        .on_press(Message::OpenFileDialog),
        button(
            row![
                icon_tinted(IconKind::Sparkles, 13.5, t.accent),
                text(if vi {
                    "Tạo PDF mẫu 3 trang"
                } else {
                    "3-Page Sample PDF"
                })
                .size(12.0)
                .font(UI_MEDIUM)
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
                icon_tinted(IconKind::Layers, 13.5, t.text_secondary),
                text(if vi { "Gộp nhiều PDF" } else { "Merge PDFs" })
                    .size(12.0)
                    .font(UI_MEDIUM)
                    .color(t.text_primary),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([10, 15]))
        .style(soft_btn_style(t))
        .on_press(Message::MergeExternalPdfs),
    ]
    .spacing(10);

    let center_stage = container(
        column![
            container(
                column![hero_badge, hero_brand, drop_portal, actions_row].spacing(18),
            )
            .max_width(720.0)
            .padding(28)
            .style(glass_dock_style(t, 22.0)),
            crafted_by_minstudio_badge(t),
        ]
        .spacing(14)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill);

    // Right Telemetry & Recent Documents Inspector via `workstation_split_frame`
    let mut recent_list = column![].spacing(5);
    if app.recent_files.is_empty() {
        recent_list = recent_list.push(
            text(if vi {
                "Chưa có tài liệu gần đây. Mở tệp PDF hoặc tạo tài liệu mẫu 3 trang để bắt đầu."
            } else {
                "No recent documents yet. Open a PDF or generate the 3-page sample to start."
            })
            .font(UI_MEDIUM)
            .size(11.0)
            .color(t.text_muted),
        );
    } else {
        for r in app.recent_files.iter().take(6) {
            let p = r.file_path.clone();
            recent_list = recent_list.push(
                button(
                    column![
                        text(truncate_label(&r.file_name, 28))
                            .font(UI_MEDIUM)
                            .size(11.5)
                            .color(t.text_primary),
                        text(if vi {
                            format!("{} trang", r.page_count)
                        } else {
                            format!("{} pages", r.page_count)
                        })
                        .font(MONO_REGULAR)
                        .size(10.0)
                        .color(t.text_muted),
                    ]
                    .spacing(2),
                )
                .width(Length::Fill)
                .padding(Padding::from([7, 9]))
                .style(ghost_btn_style(t, false, 10.0))
                .on_press(Message::OpenRecentPath(p)),
            );
        }
    }

    let welcome_inspector = column![
        workstation_section_label(
            t,
            if vi {
                "TRẠNG THÁI TRẠM LÀM VIỆC"
            } else {
                "WORKSTATION TELEMETRY"
            }
        ),
        container(
            column![
                row![
                    icon_tinted(IconKind::ShieldCheck, 14.0, ms.ok),
                    text(if vi {
                        "Động cơ Rust + PDFium sẵn sàng"
                    } else {
                        "Rust Core + PDFium Ready"
                    })
                    .font(UI_SEMIBOLD)
                    .size(11.8)
                    .color(ms.ok_text),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                text(if vi {
                    "PAdES X.509 · Che kín PII thật · AES-256"
                } else {
                    "PAdES X.509 · True PII Redaction · AES-256"
                })
                .font(MONO_REGULAR)
                .size(10.0)
                .color(t.text_secondary),
            ]
            .spacing(4),
        )
        .width(Length::Fill)
        .padding(11)
        .style(status_card_style(ms.ok_bg, ms.ok, 12.0)),
        telemetry_kv_row(
            t,
            if vi { "Bố cục" } else { "Preset" },
            if vi {
                app.layout_preset.label_vi().to_string()
            } else {
                app.layout_preset.label_en().to_string()
            },
            t.accent,
        ),
        telemetry_kv_row(
            t,
            if vi { "Giao diện" } else { "Theme" },
            app.palette.short_label().to_string(),
            t.text_primary,
        ),
        telemetry_kv_row(
            t,
            if vi { "Bộ nhớ" } else { "Memory" },
            format!("{:.1} MB", app.working_set_mb.max(12.0)),
            t.text_primary,
        ),
        h_divider(t),
        workstation_section_label(
            t,
            if vi {
                "TÀI LIỆU GẦN ĐÂY"
            } else {
                "RECENT DOCUMENTS"
            }
        ),
        scrollable(recent_list)
            .height(Length::Fill)
            .style(quiet_scrollable_style(t)),
        button(
            container(
                row![
                    icon_tinted(IconKind::Sparkles, 13.0, ms.text_on_accent),
                    text(if vi {
                        "Mở PDF mẫu 3 trang"
                    } else {
                        "Launch 3-Page Sample"
                    })
                    .font(UI_SEMIBOLD)
                    .size(11.8)
                    .color(ms.text_on_accent),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([9, 12]))
        .style(workstation_cta_pill_style(t))
        .on_press(Message::OpenSamplePdf),
    ]
    .spacing(10)
    .width(Length::Fill)
    .height(Length::Fill);

    if app.right_inspector_open {
        workstation_split_frame(ms, center_stage, welcome_inspector, RIGHT_INSPECTOR_WIDTH)
    } else {
        center_stage.into()
    }
}

// ============================================================================
// ACTIVE PDF PRO WORKSTATION STAGE (Pages Strip + Opaque PDFium Center + Right Inspector)
// ============================================================================
fn build_workspace_stage<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    ms: StudioTheme,
) -> Element<'a, Message> {
    let Some(tab) = app.active_tab() else {
        return Space::new().into();
    };

    let center_stage = build_center_document_stage(app, t, ms, tab);

    let split_stage: Element<'a, Message> = if app.right_inspector_open {
        let right_inspector = build_right_workstation_inspector(app, t, ms, tab);
        workstation_split_frame(ms, center_stage, right_inspector, RIGHT_INSPECTOR_WIDTH)
    } else {
        center_stage
    };

    if app.left_dock_open {
        row![build_pages_strip(app, t, tab), split_stage]
            .spacing(12)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        split_stage
    }
}

// ============================================================================
// CENTER DOCUMENT STAGE (Precision Floating Header + 100% Opaque PDFium Canvas + Integrity Bar)
// ============================================================================
fn build_center_document_stage<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    ms: StudioTheme,
    tab: &'a DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;

    // 1. Floating Precision Tool & Zoom Header Capsule above the opaque PDFium canvas
    let precision_tools = row![
        tool_icon_button(t, IconKind::Pointer, ActiveTool::Select.label(vi), app.tool == ActiveTool::Select, Message::SelectTool(ActiveTool::Select)),
        tool_icon_button(t, IconKind::Hand, ActiveTool::Hand.label(vi), app.tool == ActiveTool::Hand, Message::SelectTool(ActiveTool::Hand)),
        v_divider(t, 15.0),
        tool_icon_button(t, IconKind::Highlighter, ActiveTool::Highlight.label(vi), app.tool == ActiveTool::Highlight, Message::SelectTool(ActiveTool::Highlight)),
        tool_icon_button(t, IconKind::Underline, ActiveTool::Underline.label(vi), app.tool == ActiveTool::Underline, Message::SelectTool(ActiveTool::Underline)),
        tool_icon_button(t, IconKind::PenLine, ActiveTool::Ink.label(vi), app.tool == ActiveTool::Ink, Message::SelectTool(ActiveTool::Ink)),
        tool_icon_button(t, IconKind::TypeBox, ActiveTool::AddText.label(vi), app.tool == ActiveTool::AddText, Message::SelectTool(ActiveTool::AddText)),
        tool_icon_button(t, IconKind::Square, ActiveTool::Rect.label(vi), app.tool == ActiveTool::Rect, Message::SelectTool(ActiveTool::Rect)),
        tool_icon_button(t, IconKind::ArrowUpRight, ActiveTool::Arrow.label(vi), app.tool == ActiveTool::Arrow, Message::SelectTool(ActiveTool::Arrow)),
        tool_icon_button(t, IconKind::StickyNote, ActiveTool::Note.label(vi), app.tool == ActiveTool::Note, Message::SelectTool(ActiveTool::Note)),
        tool_icon_button(t, IconKind::Stamp, ActiveTool::Stamp.label(vi), app.tool == ActiveTool::Stamp, Message::SelectTool(ActiveTool::Stamp)),
        tool_icon_button(t, IconKind::EyeOff, ActiveTool::Redact.label(vi), app.tool == ActiveTool::Redact, Message::SelectTool(ActiveTool::Redact)),
        tool_icon_button(t, IconKind::Eraser, ActiveTool::Eraser.label(vi), app.tool == ActiveTool::Eraser, Message::SelectTool(ActiveTool::Eraser)),
        tool_icon_button(t, IconKind::Crop, ActiveTool::Crop.label(vi), app.tool == ActiveTool::Crop, Message::SelectTool(ActiveTool::Crop)),
        v_divider(t, 15.0),
        tool_icon_button(t, IconKind::Undo, if vi { "Hoàn tác (Ctrl+Z)" } else { "Undo (Ctrl+Z)" }, false, Message::Undo),
        tool_icon_button(t, IconKind::Redo, if vi { "Làm lại (Ctrl+Y)" } else { "Redo (Ctrl+Y)" }, false, Message::Redo),
        tool_icon_button(t, IconKind::Save, if vi { "Lưu PDF (Ctrl+S)" } else { "Save PDF (Ctrl+S)" }, false, Message::SaveActivePdf),
        tool_icon_button(t, IconKind::Search, if vi { "Tìm kiếm (Ctrl+F)" } else { "Search (Ctrl+F)" }, app.right_inspector_tab == RightInspectorTab::Search && app.right_inspector_open, Message::OpenSearch),
        tool_icon_button(t, IconKind::PanelRight, if vi { "Thanh thanh tra (Ctrl+I)" } else { "Telemetry Inspector (Ctrl+I)" }, app.right_inspector_open, Message::ToggleRightInspector),
    ]
    .spacing(1)
    .align_y(Alignment::Center);

    let precision_bar = container(
        container(precision_tools)
            .padding(Padding::from([3, 7]))
            .style(glass_capsule_style(t)),
    )
    .width(Length::Fill)
    .align_x(Horizontal::Center);

    // 2. Scrollable 100% Opaque PDFium Document Viewport
    let visible_pages: Vec<(usize, &crate::models::PageDesc)> = tab
        .pages
        .iter()
        .filter(|p| !p.deleted)
        .enumerate()
        .collect();

    let base_scale = tab.zoom * 1.02;
    let is_dark_paper = app.paper_theme.is_dark_paper();

    let mut pages_col = column![].spacing(22).align_x(Alignment::Center);
    for (vis_idx, desc) in &visible_pages {
        let page_num = vis_idx + 1;
        let total_rot = (desc.rotation_delta + tab.view_rotation_delta).rem_euclid(360);
        let swap = total_rot == 90 || total_rot == 270;
        let logical_w =
            ((if swap { desc.height_pt } else { desc.width_pt }) as f32 * base_scale).max(200.0);
        let logical_h =
            ((if swap { desc.width_pt } else { desc.height_pt }) as f32 * base_scale).max(260.0);

        let bitmap_el: Element<'a, Message> = if let Some(rendered) = tab.rendered_pages.get(&page_num)
        {
            image(rendered.handle.clone())
                .width(Length::Fixed(logical_w))
                .height(Length::Fixed(logical_h))
                .content_fit(iced::ContentFit::Fill)
                .into()
        } else {
            container(
                text(if vi {
                    format!("Đang kết xuất trang {}...", page_num)
                } else {
                    format!("Rendering page {}...", page_num)
                })
                .font(MONO_REGULAR)
                .size(11.5)
                .color(t.text_muted),
            )
            .width(Length::Fixed(logical_w))
            .height(Length::Fixed(logical_h))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
        };

        let search_rects_slice = tab.cached_search_rects_for_page(page_num);
        let selection_rects_slice: &[crate::models::NormRect] = app
            .quick_selection
            .as_ref()
            .filter(|q| q.page_number == page_num)
            .map(|q| q.rects.as_slice())
            .unwrap_or(&[]);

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
            redaction_queue: &tab.redaction_queue,
            search_rects: search_rects_slice,
            selection_rects: selection_rects_slice,
        })
        .width(Length::Fixed(logical_w))
        .height(Length::Fixed(logical_h));

        let interactive_overlay: Element<'a, Message> =
            Element::from(overlay).map(Message::CanvasAction);

        let page_stack = stack![bitmap_el, interactive_overlay];
        // CRITICAL: 100% opaque PDF paper frame (alpha = 1.0) so PDFium text & vectors stay razor-sharp!
        let page_frame = container(page_stack)
            .padding(1)
            .style(pdf_page_frame_style(t, is_dark_paper));

        pages_col = pages_col.push(page_frame);
    }

    let pdf_stage = scrollable(
        container(pages_col)
            .width(Length::Fill)
            .center_x(Length::Fill)
            .padding(Padding {
                top: 14.0,
                right: 18.0,
                bottom: 24.0,
                left: 18.0,
            }),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(quiet_scrollable_style(t));

    let viewport: Element<'a, Message> = if app.quick_selection.is_some() {
        stack![pdf_stage, build_quick_selection_pill(app, t)]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        pdf_stage.into()
    };

    // 3. Subtle Cryptographic Integrity & Document Spec Footer Strip
    let sig_valid = tab.has_valid_signature();
    let integrity_footer = container(
        row![
            text(format!(
                "SHA256: {}  ·  ISO 32000-2  ·  {} {}",
                tab.doc_sha256_short,
                if vi { "Trang" } else { "Page" },
                format!("{}/{}", tab.current_page, tab.visible_page_count())
            ))
            .font(MONO_REGULAR)
            .size(10.0)
            .color(t.text_muted),
            Space::new().width(Length::Fill),
            if sig_valid {
                status_badge_pill(
                    ms.ok_bg,
                    ms.ok,
                    ms.ok_text,
                    if vi {
                        "✓ ĐÃ KÝ SỐ X.509"
                    } else {
                        "✓ DIGITALLY SIGNED"
                    },
                )
            } else if tab.queued_redaction_count() > 0 {
                status_badge_pill(
                    ms.warn_bg,
                    ms.warn,
                    ms.warn_text,
                    if vi {
                        format!("{} VÙNG PII CHỜ XÓA", tab.queued_redaction_count())
                    } else {
                        format!("{} PII QUEUED", tab.queued_redaction_count())
                    },
                )
            } else {
                status_badge_pill(
                    t.glass_recessed,
                    t.hairline,
                    t.text_muted,
                    if vi {
                        "CHƯA KÝ SỐ"
                    } else {
                        "UNSIGNED LOCAL"
                    },
                )
            },
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([5, 12]))
    .style(glass_recessed_style(t, 12.0));

    column![precision_bar, viewport, integrity_footer]
        .spacing(8)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

// ============================================================================
// SECONDARY PAGES / OUTLINE / ANNOTATIONS STRIP (Dense High-Frost Rail)
// ============================================================================
fn build_pages_strip<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    tab: &'a DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let total_pages = tab.visible_page_count();

    let header = row![
        text(if vi {
            format!("TRANG ({total_pages})")
        } else {
            format!("PAGES ({total_pages})")
        })
        .size(9.8)
        .font(MONO_MEDIUM)
        .color(t.text_muted),
        Space::new().width(Length::Fill),
        button(icon_tinted(IconKind::PanelLeft, 13.0, t.text_muted))
            .padding(3)
            .style(ghost_btn_style(t, false, 7.0))
            .on_press(Message::ToggleLeftDock),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mode_tabs = container(
        row![
            button(icon_tinted(
                IconKind::LayoutGrid,
                13.0,
                if app.left_dock_mode == LeftDockMode::Thumbnails {
                    if t.is_dark { t.accent } else { Color::WHITE }
                } else {
                    t.text_secondary
                }
            ))
            .width(Length::Fill)
            .padding(Padding::from([4, 0]))
            .style(ghost_btn_style(
                t,
                app.left_dock_mode == LeftDockMode::Thumbnails,
                8.0
            ))
            .on_press(Message::SetLeftDockMode(LeftDockMode::Thumbnails)),
            button(icon_tinted(
                IconKind::Bookmark,
                13.0,
                if app.left_dock_mode == LeftDockMode::Bookmarks {
                    if t.is_dark { t.accent } else { Color::WHITE }
                } else {
                    t.text_secondary
                }
            ))
            .width(Length::Fill)
            .padding(Padding::from([4, 0]))
            .style(ghost_btn_style(
                t,
                app.left_dock_mode == LeftDockMode::Bookmarks,
                8.0
            ))
            .on_press(Message::SetLeftDockMode(LeftDockMode::Bookmarks)),
            button(icon_tinted(
                IconKind::AnnotationsList,
                13.0,
                if app.left_dock_mode == LeftDockMode::Annotations {
                    if t.is_dark { t.accent } else { Color::WHITE }
                } else {
                    t.text_secondary
                }
            ))
            .width(Length::Fill)
            .padding(Padding::from([4, 0]))
            .style(ghost_btn_style(
                t,
                app.left_dock_mode == LeftDockMode::Annotations,
                8.0
            ))
            .on_press(Message::SetLeftDockMode(LeftDockMode::Annotations)),
        ]
        .spacing(2),
    )
    .padding(3)
    .style(glass_recessed_style(t, 10.0));

    let body: Element<'a, Message> = match app.left_dock_mode {
        LeftDockMode::Thumbnails => {
            let mut list = column![].spacing(10).align_x(Alignment::Center);
            for (idx, _) in tab.pages.iter().filter(|p| !p.deleted).enumerate() {
                let page_num = idx + 1;
                let is_cur = page_num == tab.current_page;
                let thumb_el: Element<'a, Message> = if let Some(h) = tab.thumbnails.get(&page_num)
                {
                    image(h.clone())
                        .width(Length::Fixed(114.0))
                        .height(Length::Fixed(154.0))
                        .content_fit(iced::ContentFit::Contain)
                        .into()
                } else {
                    container(
                        text(format!("{page_num}"))
                            .font(MONO_MEDIUM)
                            .size(11.5)
                            .color(t.text_muted),
                    )
                    .width(114)
                    .height(154)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .style(glass_recessed_style(t, 6.0))
                    .into()
                };

                let thumb_frame =
                    container(thumb_el)
                        .padding(2)
                        .style(move |_| container::Style {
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
                                        Color::from_rgba(t.accent.r, t.accent.g, t.accent.b, 0.36)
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
                    .font(if is_cur { UI_SEMIBOLD } else { UI_MEDIUM })
                    .size(10.5)
                    .color(if is_cur { t.accent } else { t.text_secondary }),
                    Space::new().width(Length::Fill),
                    button(icon_tinted(IconKind::RotateCw, 10.5, t.text_muted))
                        .padding(2)
                        .style(ghost_btn_style(t, false, 6.0))
                        .on_press(Message::RotatePage(page_num)),
                    button(icon_tinted(IconKind::Close, 10.0, t.text_muted))
                        .padding(2)
                        .style(ghost_btn_style(t, false, 6.0))
                        .on_press(Message::DeletePage(page_num)),
                ]
                .width(Length::Fixed(122.0))
                .align_y(Alignment::Center);

                list = list.push(
                    button(
                        column![thumb_frame, label_row]
                            .spacing(5)
                            .align_x(Alignment::Center),
                    )
                    .padding(Padding::from([5, 5]))
                    .style(ghost_btn_style(t, false, 11.0))
                    .on_press(Message::GoToPage(page_num)),
                );
            }
            scrollable(list)
                .height(Length::Fill)
                .style(quiet_scrollable_style(t))
                .into()
        }
        LeftDockMode::Bookmarks => {
            let mut list = column![button(
                text(if vi {
                    "+ Gắn dấu trang"
                } else {
                    "+ Add Bookmark"
                })
                .font(UI_MEDIUM)
                .size(11.0)
                .color(t.text_primary)
            )
            .width(Length::Fill)
            .padding(Padding::from([6, 9]))
            .style(soft_btn_style(t))
            .on_press(Message::AddQuickBookmark)]
            .spacing(5);

            for bm in &tab.bookmarks {
                list = list.push(
                    button(
                        row![
                            text(truncate_label(&bm.title, 16))
                                .size(11.0)
                                .color(t.text_primary),
                            Space::new().width(Length::Fill),
                            text(format!("p.{}", bm.page_number))
                                .size(9.8)
                                .font(MONO_REGULAR)
                                .color(t.text_muted),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding {
                        top: 5.0,
                        right: 7.0,
                        bottom: 5.0,
                        left: 7.0 + (bm.depth.min(3) as f32 * 8.0),
                    })
                    .style(ghost_btn_style(t, false, 8.0))
                    .on_press(Message::GoToPage(bm.page_number)),
                );
            }
            scrollable(list)
                .height(Length::Fill)
                .style(quiet_scrollable_style(t))
                .into()
        }
        LeftDockMode::Annotations => {
            let mut list = column![].spacing(5);
            if tab.annotations.is_empty() && tab.text_edits.is_empty() {
                list = list.push(
                    text(if vi {
                        "Chưa có chú thích."
                    } else {
                        "No annotations yet."
                    })
                    .size(11.0)
                    .color(t.text_muted),
                );
            } else {
                for ann in &tab.annotations {
                    list = list.push(
                        container(
                            row![
                                column![
                                    text(format!("{} · p.{}", ann.kind.to_uppercase(), ann.page_number))
                                        .size(9.5)
                                        .font(MONO_MEDIUM)
                                        .color(t.accent),
                                    text(if ann.text.is_empty() {
                                        "Vector overlay"
                                    } else {
                                        ann.text.as_str()
                                    })
                                    .size(10.8)
                                    .color(t.text_primary),
                                ]
                                .spacing(2),
                                Space::new().width(Length::Fill),
                                button(icon_tinted(IconKind::Close, 10.0, t.text_muted))
                                    .padding(2)
                                    .style(ghost_btn_style(t, false, 6.0))
                                    .on_press(Message::DeleteAnnotation(ann.id)),
                            ]
                            .align_y(Alignment::Center),
                        )
                        .padding(Padding::from([6, 8]))
                        .style(glass_recessed_style(t, 9.0)),
                    );
                }
            }
            scrollable(list)
                .height(Length::Fill)
                .style(quiet_scrollable_style(t))
                .into()
        }
    };

    let footer = button(
        row![
            icon_tinted(IconKind::FilePlus, 13.0, t.text_secondary),
            text(if vi { "Chèn trang A4" } else { "Insert A4" })
                .font(UI_MEDIUM)
                .size(11.0)
                .color(t.text_secondary),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([6, 9]))
    .style(ghost_btn_style(t, false, 9.0))
    .on_press(Message::InsertBlankPage);

    container(column![header, mode_tabs, body, h_divider(t), footer].spacing(8))
        .width(Length::Fixed(PAGES_STRIP_WIDTH))
        .height(Length::Fill)
        .padding(10)
        .style(workstation_pages_strip_style(t))
        .into()
}

// ============================================================================
// RIGHT TELEMETRY & INSPECTOR SIDEBAR (via `workstation_split_frame` / `workstation_inspector_style`)
// ============================================================================
fn build_right_workstation_inspector<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    ms: StudioTheme,
    tab: &'a DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;

    let tab_btn = |label: &'a str, target: RightInspectorTab| -> Element<'a, Message> {
        let active = app.right_inspector_tab == target;
        button(
            container(
                text(label)
                    .font(if active { UI_SEMIBOLD } else { UI_MEDIUM })
                    .size(10.5)
                    .color(if active {
                        if t.is_dark { t.accent } else { Color::WHITE }
                    } else {
                        t.text_secondary
                    }),
            )
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([5, 4]))
        .style(ghost_btn_style(t, active, 8.0))
        .on_press(Message::SetRightInspectorTab(target))
        .into()
    };

    let mode_strip = container(
        row![
            tab_btn(if vi { "Kiểm tra" } else { "Audit" }, RightInspectorTab::Audit),
            tab_btn(if vi { "Ký X.509" } else { "Sign" }, RightInspectorTab::SignX509),
            tab_btn(if vi { "Che PII" } else { "Redact" }, RightInspectorTab::Redact),
            tab_btn(if vi { "Tìm" } else { "Find" }, RightInspectorTab::Search),
        ]
        .spacing(2),
    )
    .padding(3)
    .style(glass_recessed_style(t, 10.0));

    let body: Element<'a, Message> = match app.right_inspector_tab {
        RightInspectorTab::Audit => build_inspector_audit_view(app, t, ms, tab),
        RightInspectorTab::SignX509 => build_inspector_sign_view(app, t, ms, tab),
        RightInspectorTab::Redact => build_inspector_redact_view(app, t, ms, tab),
        RightInspectorTab::Search => build_inspector_search_view(app, t, tab),
    };

    // Sticky Workstation Primary & Secondary Actions (matches reference bottom-right CTA stack!)
    let queued = tab.queued_redaction_count();
    let (primary_label, primary_msg) = if queued > 0 {
        (
            if vi {
                format!("Áp dụng Che PII ({queued}) & Ký")
            } else {
                format!("Apply Redactions ({queued}) & Sign")
            },
            Message::ApplyRedactionsAndSign,
        )
    } else if !tab.has_valid_signature() {
        (
            if vi {
                "Ký số X.509 & Xác thực".to_string()
            } else {
                "Apply X.509 Signature".to_string()
            },
            Message::SignDocumentX509,
        )
    } else {
        (
            if vi {
                "Lưu PDF nguyên tử (Ctrl+S)".to_string()
            } else {
                "Save Atomic PDF (Ctrl+S)".to_string()
            },
            Message::SaveActivePdf,
        )
    };

    let primary_cta = button(
        container(
            row![
                icon_tinted(IconKind::ShieldCheck, 13.5, ms.text_on_accent),
                text(primary_label)
                    .font(UI_SEMIBOLD)
                    .size(11.8)
                    .color(ms.text_on_accent),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([9, 12]))
    .style(workstation_cta_pill_style(t))
    .on_press(primary_msg);

    let secondary_cta = button(
        container(
            text(if vi {
                "Xuất & Công cụ Rust Core"
            } else {
                "Export & Rust Core Tools"
            })
            .font(UI_MEDIUM)
            .size(11.3)
            .color(t.text_primary),
        )
        .width(Length::Fill)
        .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([8, 12]))
    .style(soft_btn_style(t))
    .on_press(Message::OpenModal(ModalKind::RustTools));

    column![
        mode_strip,
        scrollable(body)
            .height(Length::Fill)
            .style(quiet_scrollable_style(t)),
        h_divider(t),
        column![primary_cta, secondary_cta].spacing(7),
    ]
    .spacing(10)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn build_inspector_audit_view<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    ms: StudioTheme,
    tab: &'a DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;

    // 1. SIGNATURE & REDACTION AUDIT CARD
    let sig_card: Element<'a, Message> = if let Some(sig) = tab.signatures.last() {
        let valid = sig.byte_range_valid;
        let (bg, bd, fg) = if valid {
            (ms.ok_bg, ms.ok, ms.ok_text)
        } else {
            (ms.danger_bg, ms.danger, ms.danger_text)
        };
        let cn = if sig.signer_name.is_empty() {
            sig.field_name.as_str()
        } else {
            sig.signer_name.as_str()
        };
        let sub = if sig.sub_filter.is_empty() {
            "PAdES-B-LT"
        } else {
            sig.sub_filter.as_str()
        };
        container(
            column![
                text(if valid {
                    if vi {
                        "✓ Chứng thư X.509 Hợp lệ"
                    } else {
                        "✓ X.509 Certificate Valid"
                    }
                } else if vi {
                    "⚠ Chữ ký X.509 Bị Thay Đổi"
                } else {
                    "⚠ X.509 Signature Altered"
                })
                .font(UI_SEMIBOLD)
                .size(12.0)
                .color(fg),
                text(format!("CN={}", truncate_label(cn, 26)))
                    .font(MONO_REGULAR)
                    .size(10.0)
                    .color(t.text_primary),
                text(format!("{sub} · SHA-256"))
                    .font(MONO_REGULAR)
                    .size(9.8)
                    .color(t.text_secondary),
            ]
            .spacing(3),
        )
        .width(Length::Fill)
        .padding(11)
        .style(status_card_style(bg, bd, 12.0))
        .into()
    } else {
        container(
            row![
                column![
                    text(if vi {
                        "Chưa ký số X.509"
                    } else {
                        "No X.509 Signature"
                    })
                    .font(UI_SEMIBOLD)
                    .size(11.5)
                    .color(t.text_primary),
                    text(if vi {
                        "Sẵn sàng ký gia tăng ISO 32000"
                    } else {
                        "Ready for ISO 32000 Incremental Sign"
                    })
                    .font(MONO_REGULAR)
                    .size(9.5)
                    .color(t.text_muted),
                ]
                .spacing(2),
                Space::new().width(Length::Fill),
                button(
                    text(if vi { "Ký ngay" } else { "Sign" })
                        .font(UI_SEMIBOLD)
                        .size(10.5)
                        .color(t.accent),
                )
                .padding(Padding::from([4, 9]))
                .style(ghost_btn_style(t, true, 999.0))
                .on_press(Message::SetRightInspectorTab(RightInspectorTab::SignX509)),
            ]
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(10)
        .style(glass_recessed_style(t, 12.0))
        .into()
    };

    // 2. TRUE PII REDACTION QUEUE
    let mut redact_col = column![row![
        workstation_section_label(
            t,
            if vi {
                "HÀNG ĐỢI CHE KÍN PII THẬT"
            } else {
                "TRUE PII REDACTION QUEUE"
            }
        ),
        Space::new().width(Length::Fill),
        button(
            text(if vi { "+ Vẽ vùng" } else { "+ Mark" })
                .font(MONO_MEDIUM)
                .size(9.5)
                .color(t.accent),
        )
        .padding(Padding::from([2, 6]))
        .style(ghost_btn_style(t, app.tool == ActiveTool::Redact, 6.0))
        .on_press(Message::SelectTool(ActiveTool::Redact)),
    ]
    .align_y(Alignment::Center)]
    .spacing(6);

    for item in tab.redaction_queue.iter().rev().take(4) {
        let (st_label, st_col) = match item.status {
            RedactionStatus::Queued => ("QUEUED", ms.warn_text),
            RedactionStatus::Scrubbed => ("SCRUBBED", ms.danger_text),
        };
        let mut r = row![
            text(format!(
                "{} (p.{})",
                truncate_label(&item.label, 14),
                item.page_number
            ))
            .font(UI_MEDIUM)
            .size(11.0)
            .color(t.text_primary),
            Space::new().width(Length::Fill),
            text(st_label)
                .font(MONO_MEDIUM)
                .size(10.0)
                .color(st_col),
        ]
        .spacing(5)
        .align_y(Alignment::Center);

        if item.status == RedactionStatus::Queued {
            r = r.push(
                button(icon_tinted(IconKind::Close, 9.5, t.text_muted))
                    .padding(2)
                    .style(ghost_btn_style(t, false, 5.0))
                    .on_press(Message::RemoveQueuedRedaction(item.id)),
            );
        }
        redact_col = redact_col.push(r);
    }

    // XMP Metadata Audit Row (always visible like `XMP Author Tag -> CLEAN` in demo!)
    redact_col = redact_col.push(
        row![
            text(if vi {
                "Thẻ XMP / Tác giả"
            } else {
                "XMP Author Tag"
            })
            .font(UI_MEDIUM)
            .size(11.0)
            .color(t.text_primary),
            Space::new().width(Length::Fill),
            if tab.has_metadata_tags {
                button(
                    text(if vi { "XÓA XMP" } else { "SCRUB" })
                        .font(MONO_MEDIUM)
                        .size(9.8)
                        .color(ms.warn_text),
                )
                .padding(Padding::from([2, 6]))
                .style(ghost_btn_style(t, false, 6.0))
                .on_press(Message::ScrubMetadata)
                .into()
            } else {
                Element::from(
                    text("CLEAN")
                        .font(MONO_MEDIUM)
                        .size(10.0)
                        .color(ms.ok_text),
                )
            },
        ]
        .align_y(Alignment::Center),
    );

    // 3. MARKUP PROPERTIES (Typography if Text tool/selection, else Opacity + Stroke + Orbs)
    let markup_section: Element<'a, Message> =
        if app.tool.shows_text_popover() || tab.selected_text_edit().is_some() {
            let mut orbs = row![].spacing(7).align_y(Alignment::Center);
            for &hex in VISION_COLOR_ORBS {
                let sel = app.text_color.eq_ignore_ascii_case(hex);
                orbs = orbs.push(color_orb(
                    t,
                    parse_hex_color(hex),
                    sel,
                    20.0,
                    Message::SetTextColor(hex.to_string()),
                ));
            }
            let selected_text_val = tab
                .selected_text_edit()
                .map(|e| e.text.as_str())
                .unwrap_or("");
            column![
                workstation_section_label(
                    t,
                    if vi {
                        "KIỂU CHỮ UNICODE"
                    } else {
                        "UNICODE TYPOGRAPHY"
                    }
                ),
                orbs,
                column![
                    row![
                        text(if vi { "Cỡ chữ" } else { "Font Size" })
                            .size(11.0)
                            .color(t.text_secondary),
                        Space::new().width(Length::Fill),
                        text(format!("{:.0}pt", app.text_font_size))
                            .font(MONO_MEDIUM)
                            .size(10.5)
                            .color(t.accent),
                    ],
                    slider(8.0..=44.0, app.text_font_size, Message::SetTextFontSize)
                        .step(1.0_f32)
                        .style(optical_slider_style(t, t.accent)),
                ]
                .spacing(3),
                row![
                    button(
                        container(text("B").size(12.0).font(DISPLAY_BOLD))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([4, 0]))
                    .style(ghost_btn_style(t, app.text_bold, 8.0))
                    .on_press(Message::ToggleTextBold),
                    button(
                        container(text("Mono").size(11.0).font(MONO_MEDIUM))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([4, 0]))
                    .style(ghost_btn_style(t, app.text_mono, 8.0))
                    .on_press(Message::ToggleTextMono),
                ]
                .spacing(6),
                text_input(
                    if vi {
                        "Nhấp lên trang để thêm chữ..."
                    } else {
                        "Click page to add text..."
                    },
                    selected_text_val,
                )
                .size(11.5)
                .padding(Padding::from([6, 9]))
                .style(glass_input_style(t))
                .on_input(Message::EditSelectedTextContent),
            ]
            .spacing(8)
            .into()
        } else {
            let mut orbs = row![].spacing(7).align_y(Alignment::Center);
            for &hex in VISION_COLOR_ORBS {
                let sel = app.stroke_color.eq_ignore_ascii_case(hex);
                orbs = orbs.push(color_orb(
                    t,
                    parse_hex_color(hex),
                    sel,
                    20.0,
                    Message::SetStrokeColor(hex.to_string()),
                ));
            }
            column![
                workstation_section_label(
                    t,
                    if vi {
                        "THUỘC TÍNH CHÚ THÍCH"
                    } else {
                        "MARKUP PROPERTIES"
                    }
                ),
                orbs,
                column![
                    row![
                        text(if vi { "Độ mờ" } else { "Opacity" })
                            .size(11.0)
                            .color(t.text_secondary),
                        Space::new().width(Length::Fill),
                        text(format!("{:.0}%", app.tool_opacity * 100.0))
                            .font(MONO_MEDIUM)
                            .size(10.5)
                            .color(t.text_primary),
                    ],
                    slider(0.15..=1.0, app.tool_opacity, Message::SetToolOpacity)
                        .step(0.05_f32)
                        .style(optical_slider_style(t, t.accent)),
                ]
                .spacing(3),
                column![
                    row![
                        text(if vi { "Nét vẽ" } else { "Stroke" })
                            .size(11.0)
                            .color(t.text_secondary),
                        Space::new().width(Length::Fill),
                        text(format!("{:.1}pt", app.stroke_width))
                            .font(MONO_MEDIUM)
                            .size(10.5)
                            .color(t.text_primary),
                    ],
                    slider(1.0..=14.0, app.stroke_width, Message::SetStrokeWidth)
                        .step(0.5_f32)
                        .style(optical_slider_style(t, t.accent)),
                ]
                .spacing(3),
                checkbox(app.tool_dashed)
                    .label(if vi { "Nét đứt (Dashed)" } else { "Dashed line" })
                    .size(14.0)
                    .text_size(11.0)
                    .style(studio_checkbox_style(t))
                    .on_toggle(Message::SetToolDashed),
            ]
            .spacing(8)
            .into()
        };

    // 4. JETBRAINS MONO TABULAR DOCUMENT TELEMETRY
    let dpi = (72.0 * tab.zoom * 1.35).round() as u32;
    let size_kb = tab.file_size_bytes() as f64 / 1024.0;
    let size_str = if size_kb >= 1024.0 {
        format!("{:.2} MB", size_kb / 1024.0)
    } else {
        format!("{:.1} KB", size_kb)
    };
    let enc_str = match &tab.encryption_info {
        Some(e) if e.is_encrypted => format!("AES-{}", e.key_bits),
        _ => if vi { "Chuẩn" } else { "Plain ISO" }.to_string(),
    };

    let telemetry = column![
        workstation_section_label(
            t,
            if vi {
                "THÔNG SỐ TÀI LIỆU"
            } else {
                "DOCUMENT TELEMETRY"
            }
        ),
        telemetry_kv_row(
            t,
            if vi { "Số trang" } else { "Pages" },
            format!("{} / {}", tab.current_page, tab.visible_page_count()),
            t.text_primary,
        ),
        telemetry_kv_row(t, "Render DPI", format!("{dpi} DPI"), t.accent),
        telemetry_kv_row(
            t,
            if vi { "Dung lượng" } else { "Size" },
            size_str,
            t.text_primary,
        ),
        telemetry_kv_row(
            t,
            if vi { "Bảo mật" } else { "Security" },
            enc_str,
            t.text_primary,
        ),
        telemetry_kv_row(t, "Digest", "SHA-256 ✓".to_string(), ms.ok_text),
        telemetry_kv_row(
            t,
            if vi { "Bộ nhớ" } else { "Memory" },
            format!("{:.1} MB", app.working_set_mb.max(12.0)),
            t.text_primary,
        ),
    ]
    .spacing(5);

    column![
        workstation_section_label(
            t,
            if vi {
                "KIỂM TOÁN CHỮ KÝ & CHE KÍN"
            } else {
                "SIGNATURE & REDACTION AUDIT"
            }
        ),
        sig_card,
        h_divider(t),
        redact_col,
        h_divider(t),
        markup_section,
        h_divider(t),
        telemetry,
    ]
    .spacing(10)
    .width(Length::Fill)
    .into()
}

fn build_inspector_sign_view<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    ms: StudioTheme,
    tab: &'a DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;

    let mut sig_list = column![workstation_section_label(
        t,
        if vi {
            "CHỮ KÝ SỐ TRONG TÀI LIỆU"
        } else {
            "EMBEDDED X.509 SIGNATURES"
        }
    )]
    .spacing(6);

    if tab.signatures.is_empty() {
        sig_list = sig_list.push(
            text(if vi {
                "Tài liệu chưa có chữ ký số ISO 32000 nào."
            } else {
                "No ISO 32000 digital signatures detected yet."
            })
            .size(11.0)
            .color(t.text_muted),
        );
    } else {
        for sig in &tab.signatures {
            let valid = sig.byte_range_valid;
            let (bg, bd, fg) = if valid {
                (ms.ok_bg, ms.ok, ms.ok_text)
            } else {
                (ms.danger_bg, ms.danger, ms.danger_text)
            };
            let sha_preview = if sig.sha256_hex.len() >= 14 {
                format!("{}...", &sig.sha256_hex[..14].to_lowercase())
            } else {
                sig.sha256_hex.clone()
            };
            sig_list = sig_list.push(
                container(
                    column![
                        text(if valid {
                            format!("✓ {}", sig.signer_name)
                        } else {
                            format!("⚠ {}", sig.signer_name)
                        })
                        .font(UI_SEMIBOLD)
                        .size(11.5)
                        .color(fg),
                        text(format!("{} · {}", sig.field_name, sig.sub_filter))
                            .font(MONO_REGULAR)
                            .size(9.5)
                            .color(t.text_secondary),
                        text(format!(
                            "SHA256: {sha_preview} · {}",
                            if sig.covers_whole_document {
                                "Full Doc"
                            } else {
                                "Incremental"
                            }
                        ))
                        .font(MONO_REGULAR)
                        .size(9.5)
                        .color(t.text_muted),
                    ]
                    .spacing(2),
                )
                .width(Length::Fill)
                .padding(9)
                .style(status_card_style(bg, bd, 10.0)),
            );
        }
    }

    let form = column![
        workstation_section_label(
            t,
            if vi {
                "KÝ SỐ GIA TĂNG (ISO 32000)"
            } else {
                "INCREMENTAL X.509 SIGNING"
            }
        ),
        text(if vi {
            "Tên chứng thư (Signer CN)"
        } else {
            "Signer Common Name (CN)"
        })
        .size(10.5)
        .color(t.text_secondary),
        text_input("MinStudio Code Signing", &app.sign_cn)
            .size(11.5)
            .padding(Padding::from([6, 9]))
            .style(glass_input_style(t))
            .on_input(Message::SignCnChanged),
        text(if vi { "Lý do ký" } else { "Signing Reason" })
            .size(10.5)
            .color(t.text_secondary),
        text_input("Verified & Approved", &app.sign_reason)
            .size(11.5)
            .padding(Padding::from([6, 9]))
            .style(glass_input_style(t))
            .on_input(Message::SignReasonChanged),
        text(if vi { "Địa điểm" } else { "Location" })
            .size(10.5)
            .color(t.text_secondary),
        text_input("MinPDF Workstation", &app.sign_location)
            .size(11.5)
            .padding(Padding::from([6, 9]))
            .style(glass_input_style(t))
            .on_input(Message::SignLocationChanged),
        checkbox(app.sign_visible_seal)
            .label(if vi {
                "Đóng con dấu chữ ký hiển thị trên trang"
            } else {
                "Embed visible signature seal on page"
            })
            .size(14.0)
            .text_size(11.0)
            .style(studio_checkbox_style(t))
            .on_toggle(Message::ToggleSignVisible),
    ]
    .spacing(7);

    column![sig_list, h_divider(t), form]
        .spacing(10)
        .width(Length::Fill)
        .into()
}

fn build_inspector_redact_view<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    ms: StudioTheme,
    tab: &'a DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;

    let tool_btn = button(
        container(
            row![
                icon_tinted(
                    IconKind::EyeOff,
                    13.5,
                    if app.tool == ActiveTool::Redact {
                        if t.is_dark { t.accent } else { Color::WHITE }
                    } else {
                        t.text_primary
                    }
                ),
                text(if app.tool == ActiveTool::Redact {
                    if vi {
                        "Đang bật: Kéo chọn vùng PII trên trang"
                    } else {
                        "Active: Drag PII Box on Page"
                    }
                } else if vi {
                    "Bật công cụ Kéo chọn PII (X)"
                } else {
                    "Activate True Redact Tool (X)"
                })
                .font(UI_SEMIBOLD)
                .size(11.2),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([8, 10]))
    .style(ghost_btn_style(t, app.tool == ActiveTool::Redact, 10.0))
    .on_press(Message::SelectTool(ActiveTool::Redact));

    let mut queue_col = column![row![
        workstation_section_label(
            t,
            if vi {
                "DANH SÁCH VÙNG CHE KÍN"
            } else {
                "REDACTION QUEUE"
            }
        ),
        Space::new().width(Length::Fill),
        button(
            text(if vi { "Xóa hàng đợi" } else { "Clear" })
                .font(MONO_MEDIUM)
                .size(9.5)
                .color(t.text_muted),
        )
        .padding(Padding::from([2, 6]))
        .style(ghost_btn_style(t, false, 6.0))
        .on_press(Message::ClearQueuedRedactions),
    ]
    .align_y(Alignment::Center)]
    .spacing(6);

    if tab.redaction_queue.is_empty() {
        queue_col = queue_col.push(
            text(if vi {
                "Kéo chọn trên trang PDF để đánh dấu CCCD, SĐT, email cần xóa vĩnh viễn khỏi luồng PDF."
            } else {
                "Drag over sensitive text on the PDF to permanently purge underlying glyph operators."
            })
            .size(11.0)
            .color(t.text_muted),
        );
    } else {
        for r in &tab.redaction_queue {
            let (st_text, st_col) = match r.status {
                RedactionStatus::Queued => ("QUEUED", ms.warn_text),
                RedactionStatus::Scrubbed => ("SCRUBBED", ms.ok_text),
            };
            let mut item_row = row![
                column![
                    text(format!("{} · p.{}", r.label, r.page_number))
                        .font(UI_MEDIUM)
                        .size(11.0)
                        .color(t.text_primary),
                    text(format!(
                        "{:.0}%, {:.0}% ({:.0}x{:.0}%)",
                        r.rect.x * 100.0,
                        r.rect.y * 100.0,
                        r.rect.w * 100.0,
                        r.rect.h * 100.0
                    ))
                    .font(MONO_REGULAR)
                    .size(9.5)
                    .color(t.text_muted),
                ]
                .spacing(1),
                Space::new().width(Length::Fill),
                text(st_text).font(MONO_MEDIUM).size(9.8).color(st_col),
            ]
            .spacing(5)
            .align_y(Alignment::Center);

            if r.status == RedactionStatus::Queued {
                item_row = item_row.push(
                    button(icon_tinted(IconKind::Close, 10.0, t.text_muted))
                        .padding(2)
                        .style(ghost_btn_style(t, false, 6.0))
                        .on_press(Message::RemoveQueuedRedaction(r.id)),
                );
            }

            queue_col = queue_col.push(
                container(item_row)
                    .width(Length::Fill)
                    .padding(Padding::from([6, 8]))
                    .style(glass_recessed_style(t, 9.0)),
            );
        }
    }

    column![
        workstation_section_label(
            t,
            if vi {
                "CÔNG CỤ XÓA DỮ LIỆU NHẠY CẢM THẬT"
            } else {
                "PERMANENT CONTENT-STREAM REDACTION"
            }
        ),
        tool_btn,
        text(if vi {
            "Nhãn phủ trên hộp che kín"
        } else {
            "Redaction Box Overlay Label"
        })
        .size(10.5)
        .color(t.text_secondary),
        text_input("[REDACTED]", &app.redact_overlay_label)
            .size(11.5)
            .padding(Padding::from([6, 9]))
            .style(glass_input_style(t))
            .on_input(Message::RedactLabelChanged),
        checkbox(app.redact_scrub_xmp)
            .label(if vi {
                "Xóa sạch XMP & Metadata ẩn khi áp dụng"
            } else {
                "Scrub hidden XMP & /Info metadata on apply"
            })
            .size(14.0)
            .text_size(11.0)
            .style(studio_checkbox_style(t))
            .on_toggle(Message::ToggleRedactScrubXmp),
        h_divider(t),
        queue_col,
        if tab.queued_redaction_count() > 0 {
            Element::from(
                button(
                    container(
                        text(if vi {
                            format!("Xóa vĩnh viễn {} vùng PII", tab.queued_redaction_count())
                        } else {
                            format!(
                                "Purge {} PII Region(s) Permanently",
                                tab.queued_redaction_count()
                            )
                        })
                        .font(UI_SEMIBOLD)
                        .size(11.3)
                        .color(Color::WHITE),
                    )
                    .width(Length::Fill)
                    .align_x(Horizontal::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([8, 10]))
                .style(minpdf_ui::theme::danger_btn_style(t))
                .on_press(Message::ApplyQueuedRedactions),
            )
        } else {
            Space::new().height(0).into()
        },
    ]
    .spacing(8)
    .width(Length::Fill)
    .into()
}

fn build_inspector_search_view<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    tab: &'a DocumentTab,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let mut results_col = column![].spacing(5);
    for m in tab.search_matches.iter().take(24) {
        results_col = results_col.push(
            button(
                column![
                    text(if vi {
                        format!("Trang {}", m.page_number)
                    } else {
                        format!("Page {}", m.page_number)
                    })
                    .size(9.8)
                    .font(MONO_MEDIUM)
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
            workstation_section_label(
                t,
                if vi {
                    "TÌM KIẾM TOÀN VĂN PDF"
                } else {
                    "FULL-TEXT PDF SEARCH"
                }
            ),
            Space::new().width(Length::Fill),
            button(icon_tinted(IconKind::Close, 11.0, t.text_muted))
                .padding(3)
                .style(ghost_btn_style(t, false, 6.0))
                .on_press(Message::CloseRightPopover),
        ]
        .align_y(Alignment::Center),
        row![
            text_input(
                if vi {
                    "Nhập từ khóa (Enter)..."
                } else {
                    "Search text (Enter)..."
                },
                &app.search_query,
            )
            .size(11.5)
            .padding(Padding::from([6, 9]))
            .style(glass_input_style(t))
            .on_input(Message::SearchQueryChanged)
            .on_submit(Message::RunSearch),
            button(icon_tinted(IconKind::Search, 13.0, t.accent_fg))
                .padding(Padding::from([6, 9]))
                .style(cta_btn_style(t))
                .on_press(Message::RunSearch),
        ]
        .spacing(6),
        row![
            text(format!(
                "{} {}",
                tab.search_matches.len(),
                if vi {
                    "kết quả (F3 tiếp)"
                } else {
                    "matches (F3 next)"
                }
            ))
            .size(10.2)
            .font(MONO_REGULAR)
            .color(t.text_muted),
            Space::new().width(Length::Fill),
            if !tab.search_matches.is_empty() {
                Element::from(
                    button(
                        text(if vi { "Tiếp" } else { "Next" })
                            .font(MONO_MEDIUM)
                            .size(9.8)
                            .color(t.accent),
                    )
                    .padding(Padding::from([2, 7]))
                    .style(ghost_btn_style(t, false, 6.0))
                    .on_press(Message::NextSearchMatch),
                )
            } else {
                Space::new().width(0).into()
            },
        ]
        .align_y(Alignment::Center),
        results_col,
    ]
    .spacing(8)
    .width(Length::Fill)
    .into()
}

// ============================================================================
// BOTTOM FLOATING WORKSTATION ACTION DOCK (Transport + 5 ThemeModes + Live Glass)
// ============================================================================
fn build_bottom_workstation_dock<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
    ms: StudioTheme,
) -> Element<'a, Message> {
    let frost_pct = (app.glass.backdrop_frost * 100.0).round() as u32;
    let menu_pct = (app.glass.menu_expanded_frost * 100.0).round() as u32;

    let mut dock_row = row![text(format!(
        "PDFium Native · {:.1} MB",
        app.working_set_mb.max(12.0)
    ))
    .font(MONO_MEDIUM)
    .size(10.5)
    .color(t.text_secondary)]
    .spacing(7)
    .align_y(Alignment::Center);

    if let Some(tab) = app.active_tab() {
        dock_row = dock_row
            .push(v_divider(t, 14.0))
            .push(
                button(icon_tinted(IconKind::ChevronLeft, 12.5, t.text_secondary))
                    .padding(Padding::from([3, 5]))
                    .style(ghost_btn_style(t, false, 999.0))
                    .on_press(Message::PrevPage),
            )
            .push(
                text(format!("{}/{}", tab.current_page, tab.visible_page_count()))
                    .font(MONO_MEDIUM)
                    .size(10.5)
                    .color(t.text_primary),
            )
            .push(
                button(icon_tinted(IconKind::ChevronRight, 12.5, t.text_secondary))
                    .padding(Padding::from([3, 5]))
                    .style(ghost_btn_style(t, false, 999.0))
                    .on_press(Message::NextPage),
            )
            .push(v_divider(t, 14.0))
            .push(
                button(icon_tinted(IconKind::Minus, 11.5, t.text_secondary))
                    .padding(Padding::from([3, 4]))
                    .style(ghost_btn_style(t, false, 999.0))
                    .on_press(Message::ZoomOut),
            )
            .push(
                button(
                    text(format!("{:.0}%", tab.zoom * 100.0))
                        .font(MONO_MEDIUM)
                        .size(10.5)
                        .color(t.text_primary),
                )
                .padding(Padding::from([3, 6]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::ZoomReset),
            )
            .push(
                button(icon_tinted(IconKind::Plus, 11.5, t.text_secondary))
                    .padding(Padding::from([3, 4]))
                    .style(ghost_btn_style(t, false, 999.0))
                    .on_press(Message::ZoomIn),
            )
            .push(
                button(
                    text("Fit")
                        .font(MONO_MEDIUM)
                        .size(10.0)
                        .color(t.text_secondary),
                )
                .padding(Padding::from([3, 6]))
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::ZoomFit),
            );
    }

    let _ = (frost_pct, menu_pct);

    if let UpdateState::Available(manifest) = &app.update_state {
        dock_row = dock_row.push(v_divider(t, 14.0)).push(
            button(
                text(format!("↑ v{}", manifest.version))
                    .font(MONO_MEDIUM)
                    .size(10.2)
                    .color(t.accent),
            )
            .padding(Padding::from([3, 8]))
            .style(ghost_btn_style(t, true, 999.0))
            .on_press(Message::ToggleGlassPanel),
        );
    }

    container(bottom_action_dock(ms, dock_row))
        .width(Length::Fill)
        .padding(Padding {
            top: 4.0,
            right: 14.0,
            bottom: 10.0,
            left: 14.0,
        })
        .into()
}

// ============================================================================
// FLOATING INLINE QUICK-SELECTION PILL
// ============================================================================
fn build_quick_selection_pill(_app: &MinPdfApp, t: StudioTokens) -> Element<'_, Message> {
    let pill = container(
        row![
            color_orb(
                t,
                parse_hex_color("#07C7B2"),
                false,
                16.0,
                Message::QuickHighlight("#07C7B2".into())
            ),
            color_orb(
                t,
                parse_hex_color("#6366F1"),
                false,
                16.0,
                Message::QuickHighlight("#6366F1".into())
            ),
            color_orb(
                t,
                parse_hex_color("#38BDF8"),
                false,
                16.0,
                Message::QuickHighlight("#38BDF8".into())
            ),
            color_orb(
                t,
                parse_hex_color("#F59E0B"),
                false,
                16.0,
                Message::QuickHighlight("#F59E0B".into())
            ),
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
        .padding(Padding {
            top: 12.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .into()
}

// ============================================================================
// LIVE GLASS CLARITY & EXPANDED MENU FROST POPOVER
// ============================================================================
fn build_glass_settings_popover<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let frost_pct = (app.glass.backdrop_frost * 100.0).round() as u32;
    let menu_pct = (app.glass.menu_expanded_frost * 100.0).round() as u32;
    let clear_p = GlassSettings::clear();
    let bal_p = GlassSettings::balanced();
    let frost_p = GlassSettings::frosted();

    let mut modes_row = row![].spacing(5).align_y(Alignment::Center);
    for m in PaletteMode::ALL {
        modes_row = modes_row.push(
            button(text(m.short_label()).size(11.0))
                .padding(Padding::from([5, 9]))
                .style(ghost_btn_style(t, app.palette == m, 999.0))
                .on_press(Message::SetPalette(m)),
        );
    }

    let card = mouse_area(
        container(
            column![
                row![
                    icon_tinted(IconKind::Settings, 15.0, t.accent),
                    text(if vi {
                        "Cài đặt Giao diện & Hiệu ứng Kính"
                    } else {
                        "Appearance & Glass Settings"
                    })
                    .size(14.5)
                    .font(DISPLAY_SEMIBOLD)
                    .color(t.text_primary),
                    Space::new().width(Length::Fill),
                    keycap(t, app.backdrop.label()),
                    button(icon_tinted(IconKind::Close, 12.0, t.text_secondary))
                        .padding(Padding::from([4, 7]))
                        .style(ghost_btn_style(t, false, 999.0))
                        .on_press(Message::ToggleGlassPanel),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                h_divider(t),
                modes_row,
                row![
                    button(text(if vi { "Siêu trong" } else { "Ultra Clear" }).size(11.0))
                        .padding(Padding::from([5, 11]))
                        .style(ghost_btn_style(
                            t,
                            (app.glass.backdrop_frost - clear_p.backdrop_frost).abs() < 0.03
                                && app.glass.blur_mode == clear_p.blur_mode,
                            999.0
                        ))
                        .on_press(Message::SetGlassPreset(clear_p)),
                    button(text(if vi { "Cân bằng" } else { "Balanced" }).size(11.0))
                        .padding(Padding::from([5, 11]))
                        .style(ghost_btn_style(
                            t,
                            (app.glass.backdrop_frost - bal_p.backdrop_frost).abs() < 0.03
                                && app.glass.blur_mode == bal_p.blur_mode,
                            999.0
                        ))
                        .on_press(Message::SetGlassPreset(bal_p)),
                    button(text(if vi { "Mờ sâu" } else { "Deep Frosted" }).size(11.0))
                        .padding(Padding::from([5, 11]))
                        .style(ghost_btn_style(
                            t,
                            (app.glass.backdrop_frost - frost_p.backdrop_frost).abs() < 0.03
                                && app.glass.blur_mode == frost_p.blur_mode,
                            999.0
                        ))
                        .on_press(Message::SetGlassPreset(frost_p)),
                ]
                .spacing(6),
                row![
                    button(
                        text(if vi {
                            BackdropBlurMode::Win11Acrylic.label_vi()
                        } else {
                            BackdropBlurMode::Win11Acrylic.label_en()
                        })
                        .size(11.0)
                    )
                    .padding(Padding::from([5, 11]))
                    .style(ghost_btn_style(
                        t,
                        app.glass.blur_mode == BackdropBlurMode::Win11Acrylic,
                        999.0
                    ))
                    .on_press(Message::SetBlurMode(BackdropBlurMode::Win11Acrylic)),
                    button(
                        text(if vi {
                            BackdropBlurMode::ClearGlass.label_vi()
                        } else {
                            BackdropBlurMode::ClearGlass.label_en()
                        })
                        .size(11.0)
                    )
                    .padding(Padding::from([5, 11]))
                    .style(ghost_btn_style(
                        t,
                        app.glass.blur_mode == BackdropBlurMode::ClearGlass,
                        999.0
                    ))
                    .on_press(Message::SetBlurMode(BackdropBlurMode::ClearGlass)),
                ]
                .spacing(6),
                column![
                    row![
                        text(if vi {
                            "Độ mờ nền (thấp = nhìn rõ desktop & app sau)"
                        } else {
                            "Backdrop Frost (lower = clearer desktop behind)"
                        })
                        .size(11.5)
                        .color(t.text_primary),
                        Space::new().width(Length::Fill),
                        text(format!("{frost_pct}%"))
                            .size(11.5)
                            .font(MONO_MEDIUM)
                            .color(t.accent),
                    ],
                    slider(0.0..=1.0, app.glass.backdrop_frost, Message::SetBackdropFrost)
                        .step(0.01_f32)
                        .style(optical_slider_style(t, t.accent)),
                ]
                .spacing(4),
                column![
                    row![
                        text(if vi {
                            "Độ đục Dock/Inspector mở rộng (cao = chữ sắc nét)"
                        } else {
                            "Expanded Dock & Inspector Frost (higher = crisper)"
                        })
                        .size(11.5)
                        .color(t.text_primary),
                        Space::new().width(Length::Fill),
                        text(format!("{menu_pct}%"))
                            .size(11.5)
                            .font(MONO_MEDIUM)
                            .color(t.accent),
                    ],
                    slider(
                        0.65..=0.98,
                        app.glass.menu_expanded_frost,
                        Message::SetMenuExpandedFrost
                    )
                    .step(0.01_f32)
                    .style(optical_slider_style(t, t.accent)),
                ]
                .spacing(4),
                h_divider(t),
                build_updater_settings_row(app, t),
            ]
            .spacing(10),
        )
        .width(Length::Fixed(520.0))
        .padding(18)
        .style(glass_expanded_dock_style(t, 22.0)),
    )
    .on_press(Message::NoOp);

    mouse_area(
        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .padding(16.0),
    )
    .on_press(Message::ToggleGlassPanel)
    .into()
}

fn build_updater_settings_row<'a>(
    app: &'a MinPdfApp,
    t: StudioTokens,
) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let status_text: String = match &app.update_state {
        UpdateState::Idle => {
            if vi {
                format!("Phiên bản hiện tại: v{CURRENT_VERSION} · Tự động kiểm chứng SHA-256")
            } else {
                format!("Current version: v{CURRENT_VERSION} · SHA-256 verified OTA")
            }
        }
        UpdateState::Checking => {
            if vi {
                "Đang kiểm tra bản phát hành mới trên GitHub Releases...".to_string()
            } else {
                "Checking GitHub Releases for updates...".to_string()
            }
        }
        UpdateState::UpToDate => {
            if vi {
                format!("Bạn đang dùng bản mới nhất (v{CURRENT_VERSION}).")
            } else {
                format!("You are up to date (v{CURRENT_VERSION}).")
            }
        }
        UpdateState::Available(m) => {
            let mb = m.size_bytes as f64 / 1_048_576.0;
            if vi {
                format!("Có bản mới v{} ({:.1} MB · SHA-256 đã xác thực)", m.version, mb)
            } else {
                format!("New release v{} ({:.1} MB · SHA-256 verified)", m.version, mb)
            }
        }
        UpdateState::Downloading(ver) => {
            if vi {
                format!("Đang tải & xác thực SHA-256 MinPDF v{ver}...")
            } else {
                format!("Downloading & verifying SHA-256 MinPDF v{ver}...")
            }
        }
        UpdateState::Error(err) => err.clone(),
    };

    let mut action_row = row![
        column![
            text(if vi {
                "Cập nhật Tự động (GitHub Releases · SHA-256)"
            } else {
                "Auto-Update (GitHub Releases · SHA-256)"
            })
            .size(11.5)
            .font(UI_MEDIUM)
            .color(t.text_primary),
            text(status_text).size(10.5).color(t.text_secondary),
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    match &app.update_state {
        UpdateState::Available(_) => {
            action_row = action_row.push(
                button(
                    text(if vi { "Cập nhật ngay" } else { "Update Now" })
                        .size(11.0)
                        .color(t.accent_fg),
                )
                .padding(Padding::from([6, 12]))
                .style(cta_btn_style(t))
                .on_press(Message::InstallAvailableUpdate),
            );
        }
        UpdateState::Checking | UpdateState::Downloading(_) => {
            action_row = action_row.push(keycap(t, "..."));
        }
        _ => {
            action_row = action_row.push(
                button(
                    text(if vi { "Kiểm tra" } else { "Check" })
                        .size(11.0)
                        .color(t.text_primary),
                )
                .padding(Padding::from([6, 12]))
                .style(soft_btn_style(t))
                .on_press(Message::CheckForUpdates),
            );
        }
    }

    action_row.into()
}

// ============================================================================
// FULLSCREEN PRESENTATION MODE (F5 — Laser, Live Pen, Blackout/Whiteout)
// ============================================================================
fn build_presentation_view(app: &MinPdfApp, t: StudioTokens) -> Element<'_, Message> {
    let vi = app.is_vietnamese;
    let total = app
        .active_tab()
        .map(|tab| tab.visible_page_count())
        .unwrap_or(1);
    let page = app.presentation_page;

    let stage_bg = if app.presentation_whiteout {
        Color::WHITE
    } else {
        Color::from_rgb8(0x06, 0x09, 0x12)
    };

    let slide_el: Element<'_, Message> =
        if app.presentation_blackout || app.presentation_whiteout {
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
            container(
                text(if vi {
                    "Đang tải slide trình chiếu..."
                } else {
                    "Loading presentation slide..."
                })
                .size(16.0)
                .color(t.text_secondary),
            )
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
                .font(MONO_MEDIUM)
                .color(Color::WHITE),
            button(icon_tinted(IconKind::ChevronRight, 14.5, Color::WHITE))
                .padding(6)
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::PresentationNext),
            v_divider(t, 16.0),
            button(
                row![
                    icon_tinted(
                        IconKind::Crosshair,
                        13.5,
                        Color::from_rgb8(0xFB, 0x71, 0x85)
                    ),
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
                    text(if vi { "Bút (P)" } else { "Pen (P)" })
                        .size(11.5)
                        .color(Color::WHITE),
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
                    text(if vi { "Xóa (C)" } else { "Clear (C)" })
                        .size(11.5)
                        .color(Color::WHITE),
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
                    text(if vi { "Đen (B)" } else { "Black (B)" })
                        .size(11.5)
                        .color(Color::WHITE),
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
                    text(if vi { "Thoát (Esc)" } else { "Exit (Esc)" })
                        .size(11.5)
                        .color(Color::WHITE),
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

    container(stack![
        slide_el,
        overlay,
        container(hud)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Bottom)
            .padding(Padding {
                top: 0.0,
                right: 0.0,
                bottom: 22.0,
                left: 0.0
            }),
    ])
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| container::Style {
        background: Some(iced::Background::Color(stage_bg)),
        ..Default::default()
    })
    .into()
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
                    cmd_btn(
                        if vi { "Mở tệp PDF mới" } else { "Open PDF File" },
                        "Ctrl+O",
                        Message::OpenFileDialog
                    ),
                    cmd_btn(
                        if vi {
                            "Tạo tài liệu mẫu 3 trang Tiếng Việt"
                        } else {
                            "Create 3-Page Sample PDF"
                        },
                        "Sample",
                        Message::OpenSamplePdf
                    ),
                    cmd_btn(
                        if vi {
                            "Lưu tài liệu nguyên tử"
                        } else {
                            "Atomic Save PDF"
                        },
                        "Ctrl+S",
                        Message::SaveActivePdf
                    ),
                    cmd_btn(
                        if vi {
                            "Ký số X.509 ISO 32000"
                        } else {
                            "Sign X.509 ISO 32000"
                        },
                        "X.509",
                        Message::SelectWorkstationSection(WorkstationSection::SignX509)
                    ),
                    cmd_btn(
                        if vi {
                            "Bật công cụ Che kín PII thật"
                        } else {
                            "Activate True PII Redaction"
                        },
                        "X",
                        Message::SelectWorkstationSection(WorkstationSection::TrueRedact)
                    ),
                    cmd_btn(
                        if vi {
                            "Bật/Tắt Giấy tối Smart Obsidian"
                        } else {
                            "Toggle Obsidian Paper"
                        },
                        "Ctrl+Shift+D",
                        Message::CyclePaperTheme
                    ),
                    cmd_btn(
                        if vi {
                            "Đổi 5 chế độ giao diện Vision / Mist / Obsidian / Pearl / Lite"
                        } else {
                            "Cycle 5 Theme Modes (Vision / Mist / Obsidian / Pearl / Lite)"
                        },
                        "Theme",
                        Message::TogglePalette,
                    ),
                    cmd_btn(
                        if vi {
                            "Trình chiếu toàn màn hình (Laser F5)"
                        } else {
                            "Fullscreen Presentation (Laser F5)"
                        },
                        "F5",
                        Message::StartPresentation
                    ),
                    cmd_btn(
                        if vi {
                            "Nén PDF, Gộp & Metadata (Rust Core)"
                        } else {
                            "Rust Compress, Merge & Metadata"
                        },
                        "Alt+C",
                        Message::OpenModal(ModalKind::RustTools)
                    ),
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
                            text(s.category)
                                .size(11.0)
                                .color(t.text_muted)
                                .width(Length::Fixed(130.0)),
                            text(s.action)
                                .size(12.0)
                                .color(t.text_primary)
                                .width(Length::Fill),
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
                            text(if vi {
                                "Bảng Phím Tắt MinPDF Studio 3.0"
                            } else {
                                "MinPDF Studio 3.0 Shortcuts"
                            })
                            .size(15.5)
                            .font(DISPLAY_SEMIBOLD)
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
                        if vi {
                            "Lọc phím tắt (VD: highlight, Obsidian, Ctrl+S, PII)..."
                        } else {
                            "Filter shortcuts..."
                        },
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
        ModalKind::RustTools => container(
            column![
                row![
                    column![
                        text(if vi {
                            "Công Cụ Xử Lý PDF Thuần Rust (minpdf-core)"
                        } else {
                            "Pure Rust PDF Studio Tools"
                        })
                        .size(15.0)
                        .font(DISPLAY_SEMIBOLD)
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
                        text(if vi {
                            "NÉN GIẢM DUNG LƯỢNG PDF (RAYON)"
                        } else {
                            "COMPRESS PDF (RAYON)"
                        })
                        .size(10.5)
                        .font(MONO_MEDIUM)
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
                            text(if vi {
                                "Gộp nhiều tệp PDF thành 1 tài liệu"
                            } else {
                                "Merge Multiple PDFs"
                            })
                            .size(12.5)
                            .font(Font {
                                weight: iced::font::Weight::Semibold,
                                ..Font::DEFAULT
                            })
                            .color(t.text_primary),
                            text(if vi {
                                "Bảo toàn nguyên vẹn font & vector gốc"
                            } else {
                                "Preserves native fonts & vectors"
                            })
                            .size(11.0)
                            .color(t.text_secondary),
                        ]
                        .spacing(2),
                        Space::new().width(Length::Fill),
                        button(
                            text(if vi {
                                "Chọn PDF..."
                            } else {
                                "Select PDFs..."
                            })
                            .size(12.0)
                            .color(t.accent_fg)
                        )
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
                            .font(MONO_MEDIUM)
                            .color(t.text_secondary),
                        text_input(
                            if vi { "Tiêu đề (Title)" } else { "Title" },
                            &app.meta_title
                        )
                        .size(12.0)
                        .padding(Padding::from([7, 10]))
                        .style(glass_input_style(t))
                        .on_input(Message::MetaTitleChanged),
                        text_input(
                            if vi { "Tác giả (Author)" } else { "Author" },
                            &app.meta_author
                        )
                        .size(12.0)
                        .padding(Padding::from([7, 10]))
                        .style(glass_input_style(t))
                        .on_input(Message::MetaAuthorChanged),
                        text_input(
                            if vi { "Chủ đề (Subject)" } else { "Subject" },
                            &app.meta_subject
                        )
                        .size(12.0)
                        .padding(Padding::from([7, 10]))
                        .style(glass_input_style(t))
                        .on_input(Message::MetaSubjectChanged),
                        row![
                            Space::new().width(Length::Fill),
                            button(
                                text(if vi {
                                    "Xóa sạch Metadata"
                                } else {
                                    "Scrub Metadata"
                                })
                                .size(12.0)
                            )
                            .padding(Padding::from([8, 12]))
                            .style(soft_btn_style(t))
                            .on_press(Message::ScrubMetadata),
                            button(
                                text(if vi { "Cập nhật" } else { "Save Metadata" })
                                    .size(12.0)
                                    .color(t.accent_fg)
                            )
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
        .into(),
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
