use crate::app::{DocumentTab, Message, MinPdfApp, ModalKind};
use crate::canvas_surface::PdfOverlayCanvas;
use crate::models::{
    all_shortcuts, ActiveTool, DirtyConfirmAction, LeftDockMode, RedactionStatus,
    RightInspectorTab, ViewLayoutMode, WorkstationSection,
};
use crate::presentation::PresentationOverlay;
use crate::updater::{UpdateState, CURRENT_VERSION};
use crate::views_group_c::{
    build_attachments_dock_view, build_export_studio_card, build_inspector_forms_view,
    build_ocr_studio_modal, build_page_organizer_modal, build_signature_vault_modal,
    build_watermark_bates_modal,
};
use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, canvas, checkbox, column, container, image, mouse_area, row, scrollable, slider, stack,
    text, text_input, Space,
};
use iced::{Alignment, Color, Element, Font, Length, Padding};
use minpdf_core::sign::{SignatureVerificationStatus, SigningKeyAlgorithm};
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
    studio_checkbox_style, workstation_adaptive_dock_style, workstation_cta_pill_style,
    workstation_dock_item_style, workstation_pages_strip_style, workstation_window_shell_style,
    PaletteMode, StudioTokens,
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
                text(msg.as_str())
                    .font(UI_MEDIUM)
                    .size(11.8)
                    .color(t.text_primary),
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

    stack(layers)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

// ============================================================================
// TOP BORDERLESS SPATIAL HEADER (3 Detached Frosted Glass Capsules)
// ============================================================================
fn build_top_bar<'a>(app: &'a MinPdfApp, t: StudioTokens, ms: StudioTheme) -> Element<'a, Message> {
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
        let mut tabs_row = row![].spacing(4).align_y(Alignment::Center);
        for (idx, tab) in app.tabs.iter().enumerate() {
            let active = idx == app.active_tab_idx;
            let short_name = truncate_label(&tab.name, 14);
            let mut select_content = row![].spacing(5).align_y(Alignment::Center);
            if active || tab.is_dirty {
                let dot_color = if tab.is_dirty {
                    t.accent_secondary
                } else {
                    t.accent
                };
                select_content = select_content.push(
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
            select_content = select_content.push(
                text(short_name)
                    .font(if active { UI_SEMIBOLD } else { UI_MEDIUM })
                    .size(11.3)
                    .color(if active {
                        t.text_primary
                    } else {
                        t.text_secondary
                    }),
            );

            // Avoid nested button-inside-button: styled outer chip with sibling Select + Close buttons!
            let tab_chip = container(
                row![
                    button(select_content)
                        .padding(Padding::from([3, 6]))
                        .style(ghost_btn_style(t, false, 8.0))
                        .on_press(Message::SelectTab(idx)),
                    button(icon_tinted(IconKind::Close, 10.0, t.text_muted))
                        .padding(Padding::from([3, 4]))
                        .style(ghost_btn_style(t, false, 6.0))
                        .on_press(Message::CloseTab(idx)),
                ]
                .spacing(2)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([1, 3]))
            .style(move |_| container::Style {
                background: if active {
                    Some(iced::Background::Color(t.tab_active_bg))
                } else {
                    None
                },
                border: iced::Border {
                    color: if active {
                        t.tab_active_border
                    } else {
                        Color::TRANSPARENT
                    },
                    width: 1.0,
                    radius: 10.0.into(),
                },
                ..Default::default()
            });

            tabs_row = tabs_row.push(tab_chip);
        }

        let max_tabs_w = (app.window_size.width * 0.30).clamp(150.0, 440.0);
        let tabs_scroll = scrollable(tabs_row)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(3).scroller_width(3),
            ))
            .width(Length::Shrink)
            .style(quiet_scrollable_style(t));

        left_row = left_row.push(container(tabs_scroll).max_width(max_tabs_w));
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
        let is_redact =
            app.tool == ActiveTool::Redact || app.active_section == WorkstationSection::TrueRedact;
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
                            if t.is_dark {
                                t.accent
                            } else {
                                Color::WHITE
                            }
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
                            if t.is_dark {
                                t.accent
                            } else {
                                Color::WHITE
                            }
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
                            if t.is_dark {
                                t.accent
                            } else {
                                Color::WHITE
                            }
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
            row![text(if sig_valid {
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
            }),]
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
                if vi {
                    "Giấy Tối ON"
                } else {
                    "Smart Dark ON"
                }
            } else {
                app.paper_theme.label(vi)
            })
            .font(UI_MEDIUM)
            .size(10.8)
            .color(if is_dark_paper {
                if t.is_dark {
                    t.accent
                } else {
                    Color::WHITE
                }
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

    let drag_left = mouse_area(Space::new().width(Length::Fill).height(Length::Fixed(36.0)))
        .on_press(Message::WindowDrag);
    let drag_right = mouse_area(Space::new().width(Length::Fill).height(Length::Fixed(36.0)))
        .on_press(Message::WindowDrag);

    container(
        row![
            left_capsule,
            drag_left,
            center_el,
            drag_right,
            right_capsule
        ]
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
    let show_labels = app.dock_state.width >= 175.0;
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
            if active { ms.accent_to } else { t.hairline },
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
                    text(title).font(UI_SEMIBOLD).size(12.0).color(if active {
                        if t.is_dark {
                            t.text_primary
                        } else {
                            ms.accent_text
                        }
                    } else {
                        t.text_primary
                    }),
                    text(sub).font(UI_MEDIUM).size(9.8).color(t.text_muted),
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
            app.active_tab().map(|tab| {
                (
                    format!("{}", tab.visible_page_count()),
                    t.glass_recessed,
                    t.text_secondary,
                )
            }),
            app.active_section == WorkstationSection::Thumbnails,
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

    items = items
        .push(Space::new().height(4))
        .push(h_divider(t))
        .push(Space::new().height(2));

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
                text(if vi {
                    "Gộp nhiều PDF"
                } else {
                    "Merge PDFs"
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
        .on_press(Message::MergeExternalPdfs),
    ]
    .spacing(10);

    let center_stage = container(
        column![
            container(column![hero_badge, hero_brand, drop_portal, actions_row].spacing(18),)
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

    // Responsive layout guard: at narrow widths (< 1160px), yield the secondary Pages Strip when
    // the Right Inspector is open so the PDF canvas and toolbar never get squeezed off-screen.
    let show_pages_strip =
        app.left_dock_open && (app.window_size.width >= 1160.0 || !app.right_inspector_open);

    if show_pages_strip {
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
        tool_icon_button(
            t,
            IconKind::Pointer,
            ActiveTool::Select.label(vi),
            app.tool == ActiveTool::Select,
            Message::SelectTool(ActiveTool::Select)
        ),
        tool_icon_button(
            t,
            IconKind::Hand,
            ActiveTool::Hand.label(vi),
            app.tool == ActiveTool::Hand,
            Message::SelectTool(ActiveTool::Hand)
        ),
        tool_icon_button(
            t,
            IconKind::Search,
            ActiveTool::MarqueeZoom.label(vi),
            app.tool == ActiveTool::MarqueeZoom,
            Message::SelectTool(ActiveTool::MarqueeZoom)
        ),
        v_divider(t, 15.0),
        tool_icon_button(
            t,
            IconKind::Highlighter,
            ActiveTool::Highlight.label(vi),
            app.tool == ActiveTool::Highlight,
            Message::SelectTool(ActiveTool::Highlight)
        ),
        tool_icon_button(
            t,
            IconKind::Underline,
            ActiveTool::Underline.label(vi),
            app.tool == ActiveTool::Underline,
            Message::SelectTool(ActiveTool::Underline)
        ),
        tool_icon_button(
            t,
            IconKind::Strikethrough,
            ActiveTool::Strikeout.label(vi),
            app.tool == ActiveTool::Strikeout,
            Message::SelectTool(ActiveTool::Strikeout)
        ),
        tool_icon_button(
            t,
            IconKind::PenLine,
            ActiveTool::Ink.label(vi),
            app.tool == ActiveTool::Ink,
            Message::SelectTool(ActiveTool::Ink)
        ),
        tool_icon_button(
            t,
            IconKind::TypeBox,
            ActiveTool::AddText.label(vi),
            app.tool == ActiveTool::AddText,
            Message::SelectTool(ActiveTool::AddText)
        ),
        button(
            text(if vi { "Sửa chữ" } else { "Edit Txt" })
                .font(MONO_MEDIUM)
                .size(9.4)
                .color(if app.tool == ActiveTool::EditOriginalText {
                    t.active_fg()
                } else {
                    t.text_secondary
                }),
        )
        .padding(Padding::from([4, 6]))
        .style(ghost_btn_style(
            t,
            app.tool == ActiveTool::EditOriginalText,
            7.0
        ))
        .on_press(Message::SelectTool(ActiveTool::EditOriginalText)),
        tool_icon_button(
            t,
            IconKind::Square,
            ActiveTool::Rect.label(vi),
            app.tool == ActiveTool::Rect,
            Message::SelectTool(ActiveTool::Rect)
        ),
        tool_icon_button(
            t,
            IconKind::ArrowUpRight,
            ActiveTool::Arrow.label(vi),
            app.tool == ActiveTool::Arrow,
            Message::SelectTool(ActiveTool::Arrow)
        ),
        tool_icon_button(
            t,
            IconKind::StickyNote,
            ActiveTool::Note.label(vi),
            app.tool == ActiveTool::Note,
            Message::SelectTool(ActiveTool::Note)
        ),
        tool_icon_button(
            t,
            IconKind::Stamp,
            ActiveTool::Stamp.label(vi),
            app.tool == ActiveTool::Stamp,
            Message::SelectTool(ActiveTool::Stamp)
        ),
        tool_icon_button(
            t,
            IconKind::EyeOff,
            ActiveTool::Redact.label(vi),
            app.tool == ActiveTool::Redact,
            Message::SelectTool(ActiveTool::Redact)
        ),
        tool_icon_button(
            t,
            IconKind::Eraser,
            ActiveTool::Eraser.label(vi),
            app.tool == ActiveTool::Eraser,
            Message::SelectTool(ActiveTool::Eraser)
        ),
        tool_icon_button(
            t,
            IconKind::Crop,
            ActiveTool::Crop.label(vi),
            app.tool == ActiveTool::Crop,
            Message::SelectTool(ActiveTool::Crop)
        ),
        v_divider(t, 15.0),
        button(text("OCR").font(MONO_MEDIUM).size(9.5).color(t.accent))
            .padding(Padding::from([4, 7]))
            .style(ghost_btn_style(
                t,
                app.active_modal == Some(ModalKind::OcrStudio),
                7.0
            ))
            .on_press(Message::OpenModal(ModalKind::OcrStudio)),
        button(
            text(if vi { "Trang" } else { "Pages" })
                .font(MONO_MEDIUM)
                .size(9.5)
                .color(t.text_secondary)
        )
        .padding(Padding::from([4, 7]))
        .style(ghost_btn_style(
            t,
            app.active_modal == Some(ModalKind::PageOrganizer),
            7.0
        ))
        .on_press(Message::OpenModal(ModalKind::PageOrganizer)),
        button(
            text("WM")
                .font(MONO_MEDIUM)
                .size(9.5)
                .color(t.text_secondary)
        )
        .padding(Padding::from([4, 6]))
        .style(ghost_btn_style(
            t,
            app.active_modal == Some(ModalKind::WatermarkBates),
            7.0
        ))
        .on_press(Message::OpenModal(ModalKind::WatermarkBates)),
        button(text("✍").size(11.0).color(t.text_secondary))
            .padding(Padding::from([3, 6]))
            .style(ghost_btn_style(
                t,
                app.active_modal == Some(ModalKind::SignatureVault),
                7.0
            ))
            .on_press(Message::OpenModal(ModalKind::SignatureVault)),
        button(
            text(if vi { "Đo" } else { "Meas" })
                .font(MONO_MEDIUM)
                .size(9.4)
                .color(if app.tool.is_measurement() {
                    t.active_fg()
                } else {
                    t.text_secondary
                })
        )
        .padding(Padding::from([4, 6]))
        .style(ghost_btn_style(t, app.tool.is_measurement(), 7.0))
        .on_press(Message::SelectTool(ActiveTool::MeasureDistance)),
        button(
            text(app.view_layout_mode.label(vi))
                .font(MONO_MEDIUM)
                .size(9.2)
                .color(t.text_secondary),
        )
        .padding(Padding::from([4, 6]))
        .style(ghost_btn_style(
            t,
            app.view_layout_mode != ViewLayoutMode::Continuous,
            7.0
        ))
        .on_press(Message::CycleViewLayoutMode),
        button(
            text("Split")
                .font(MONO_MEDIUM)
                .size(9.2)
                .color(if app.split_view_active {
                    t.active_fg()
                } else {
                    t.text_secondary
                })
        )
        .padding(Padding::from([4, 6]))
        .style(ghost_btn_style(t, app.split_view_active, 7.0))
        .on_press(Message::ToggleSplitView),
        v_divider(t, 15.0),
        tool_icon_button(
            t,
            IconKind::Undo,
            if vi {
                "Hoàn tác (Ctrl+Z)"
            } else {
                "Undo (Ctrl+Z)"
            },
            false,
            Message::Undo
        ),
        tool_icon_button(
            t,
            IconKind::Redo,
            if vi {
                "Làm lại (Ctrl+Y)"
            } else {
                "Redo (Ctrl+Y)"
            },
            false,
            Message::Redo
        ),
        tool_icon_button(
            t,
            IconKind::Save,
            if vi {
                "Lưu PDF (Ctrl+S)"
            } else {
                "Save PDF (Ctrl+S)"
            },
            false,
            Message::SaveActivePdf
        ),
        tool_icon_button(
            t,
            IconKind::Search,
            if vi {
                "Tìm kiếm (Ctrl+F)"
            } else {
                "Search (Ctrl+F)"
            },
            app.right_inspector_tab == RightInspectorTab::Search && app.right_inspector_open,
            Message::OpenSearch
        ),
        tool_icon_button(
            t,
            IconKind::PanelRight,
            if vi {
                "Thanh thanh tra (Ctrl+I)"
            } else {
                "Telemetry Inspector (Ctrl+I)"
            },
            app.right_inspector_open,
            Message::ToggleRightInspector
        ),
    ]
    .spacing(1)
    .align_y(Alignment::Center);

    let precision_bar = container(
        container(
            scrollable(precision_tools)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new().width(2).scroller_width(2),
                ))
                .style(quiet_scrollable_style(t)),
        )
        .padding(Padding::from([3, 7]))
        .style(glass_capsule_style(t)),
    )
    .width(Length::Fill)
    .align_x(Horizontal::Center);

    // 2. Scrollable 100% Opaque PDFium Document Viewport (with real Id + on_scroll tracking!)
    let visible_pages: Vec<(usize, &crate::models::PageDesc)> = tab
        .pages
        .iter()
        .filter(|p| !p.deleted)
        .enumerate()
        .collect();
    let metrics = tab.page_visual_metrics();
    let is_dark_paper = app.paper_theme.is_dark_paper();

    let mut pages_col = column![].spacing(22).align_x(Alignment::Center);
    let mut rendered_frames: Vec<Element<'a, Message>> = Vec::new();
    for ((vis_idx, desc), metric) in visible_pages.iter().zip(metrics.iter()) {
        let page_num = vis_idx + 1;
        if app.view_layout_mode == ViewLayoutMode::SinglePage && page_num != tab.current_page {
            continue;
        }
        let logical_w = if app.view_layout_mode == ViewLayoutMode::TwoPageSpread {
            (metric.logical_w * 0.68).max(180.0)
        } else {
            metric.logical_w
        };
        let logical_h = if app.view_layout_mode == ViewLayoutMode::TwoPageSpread {
            (metric.logical_h * 0.68).max(220.0)
        } else {
            metric.logical_h
        };

        let bitmap_el: Element<'a, Message> = if desc.source_page.is_none() {
            // Blank A4 page renders immediately as clean opaque paper (never stuck loading!)
            let paper_bg = match app.paper_theme {
                crate::models::PaperTheme::Original => Color::WHITE,
                crate::models::PaperTheme::Sepia => Color::from_rgb8(0xF5, 0xEE, 0xD8),
                crate::models::PaperTheme::Obsidian => Color::from_rgb8(0x0F, 0x16, 0x26),
                crate::models::PaperTheme::Slate => Color::from_rgb8(0x18, 0x21, 0x31),
            };
            container(
                Space::new()
                    .width(Length::Fixed(logical_w))
                    .height(Length::Fixed(logical_h)),
            )
            .width(Length::Fixed(logical_w))
            .height(Length::Fixed(logical_h))
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(paper_bg)),
                ..Default::default()
            })
            .into()
        } else if let Some(rendered) = tab.rendered_pages.get(&page_num) {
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
            page_w_pt: desc.width_pt,
            page_h_pt: desc.height_pt,
            measure_unit: app.measure_unit,
            measure_scale: app.measure_scale(),
            tool: app.tool,
            stroke_color: &app.stroke_color,
            active_stamp_label: &app.stamp_label,
            stroke_width: app.stroke_width,
            opacity: app.tool_opacity,
            dashed: app.tool_dashed,
            is_dark_paper,
            crop_margins: desc.crop_margins,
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

        rendered_frames.push(page_frame.into());
    }

    if app.view_layout_mode == ViewLayoutMode::TwoPageSpread {
        let mut iter = rendered_frames.into_iter();
        while let Some(left_p) = iter.next() {
            if let Some(right_p) = iter.next() {
                pages_col =
                    pages_col.push(row![left_p, right_p].spacing(18).align_y(Alignment::Start));
            } else {
                pages_col = pages_col.push(left_p);
            }
        }
    } else {
        for frame in rendered_frames {
            pages_col = pages_col.push(frame);
        }
    }

    let primary_stage = scrollable(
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
    .id(app.pdf_scroll_id.clone())
    .on_scroll(Message::PdfViewportScrolled)
    .width(Length::Fill)
    .height(Length::Fill)
    .style(quiet_scrollable_style(t));

    // Side-by-Side Split-View Comparison (`Ctrl+\`) synced to current page!
    let pdf_stage: Element<'a, Message> = if app.split_view_active {
        if let Some(sec_tab) = app.split_second_tab_idx.and_then(|i| app.tabs.get(i)) {
            let target_p = tab.current_page.clamp(1, sec_tab.visible_page_count());
            let mut tab_picker = row![
                text(format!(
                    "SPLIT: {} (p.{target_p})",
                    truncate_label(&sec_tab.name, 18)
                ))
                .font(MONO_MEDIUM)
                .size(10.0)
                .color(t.accent),
                Space::new().width(Length::Fill),
            ]
            .spacing(4)
            .align_y(Alignment::Center);
            for (ti, candidate) in app.tabs.iter().enumerate() {
                let is_sec = app.split_second_tab_idx == Some(ti);
                tab_picker = tab_picker.push(
                    button(
                        text(format!("#{}", ti + 1))
                            .font(MONO_MEDIUM)
                            .size(9.5)
                            .color(if is_sec { t.active_fg() } else { t.text_muted }),
                    )
                    .padding(Padding::from([2, 6]))
                    .style(ghost_btn_style(t, is_sec, 6.0))
                    .on_press(Message::SelectSplitSecondTab(ti)),
                );
                let _ = candidate;
            }
            let sec_preview: Element<'a, Message> =
                if let Some(rp) = sec_tab.rendered_pages.get(&target_p) {
                    image(rp.handle.clone())
                        .width(Length::Fill)
                        .content_fit(iced::ContentFit::Contain)
                        .into()
                } else if let Some(th) = sec_tab.thumbnails.get(&target_p) {
                    image(th.clone())
                        .width(Length::Fill)
                        .content_fit(iced::ContentFit::Contain)
                        .into()
                } else {
                    container(
                        text(if vi {
                            "Chuyển sang tab đó 1 lần để nạp cache trang so sánh"
                        } else {
                            "Visit tab once to warm comparison page cache"
                        })
                        .size(11.0)
                        .color(t.text_muted),
                    )
                    .padding(16)
                    .center_x(Length::Fill)
                    .into()
                };
            let right_split = container(
                column![
                    tab_picker,
                    scrollable(
                        container(sec_preview)
                            .padding(4)
                            .style(pdf_page_frame_style(t, is_dark_paper))
                    )
                    .height(Length::Fill)
                    .style(quiet_scrollable_style(t)),
                ]
                .spacing(6),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(8)
            .style(glass_recessed_style(t, 12.0));

            row![primary_stage, right_split]
                .spacing(10)
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        } else {
            primary_stage.into()
        }
    } else {
        primary_stage.into()
    };

    let viewport: Element<'a, Message> = if app.quick_selection.is_some() {
        stack![pdf_stage, build_quick_selection_pill(app, t)]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        pdf_stage
    };

    // 3. Subtle Cryptographic Integrity & Document Spec Footer Strip
    let sig_valid = tab.has_valid_signature();
    let integrity_footer = container(
        row![
            text(format!(
                "SHA256: {}  ·  ISO 32000-2  ·  {} {}/{}",
                tab.doc_sha256_short,
                if vi { "Trang" } else { "Page" },
                tab.current_page,
                tab.visible_page_count()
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
                    if t.is_dark {
                        t.accent
                    } else {
                        Color::WHITE
                    }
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
                    if t.is_dark {
                        t.accent
                    } else {
                        Color::WHITE
                    }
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
                    if t.is_dark {
                        t.accent
                    } else {
                        Color::WHITE
                    }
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
            button(text("📎").size(11.5).color(
                if app.left_dock_mode == LeftDockMode::Attachments {
                    t.active_fg()
                } else {
                    t.text_secondary
                }
            ),)
            .width(Length::Fill)
            .padding(Padding::from([4, 0]))
            .style(ghost_btn_style(
                t,
                app.left_dock_mode == LeftDockMode::Attachments,
                8.0
            ))
            .on_press(Message::SetLeftDockMode(LeftDockMode::Attachments)),
        ]
        .spacing(2),
    )
    .padding(3)
    .style(glass_recessed_style(t, 10.0));

    let body: Element<'a, Message> = match app.left_dock_mode {
        LeftDockMode::Thumbnails => {
            let mut list = column![].spacing(10).align_x(Alignment::Center);
            for (idx, desc) in tab.pages.iter().filter(|p| !p.deleted).enumerate() {
                let page_num = idx + 1;
                let is_cur = page_num == tab.current_page;
                let rot = (desc.rotation_delta + tab.view_rotation_delta).rem_euclid(360);
                let swap = rot == 90 || rot == 270;
                let aspect = ((if swap { desc.width_pt } else { desc.height_pt })
                    / (if swap { desc.height_pt } else { desc.width_pt }).max(1.0))
                .clamp(0.5, 1.8) as f32;
                let (box_w, box_h) = if aspect >= 1.0 {
                    (114.0_f32, (114.0 * aspect).min(156.0))
                } else {
                    (118.0_f32, (118.0 * aspect).max(76.0))
                };

                let thumb_el: Element<'a, Message> = if desc.source_page.is_none() {
                    container(
                        text(if vi { "A4" } else { "Blank" })
                            .font(MONO_MEDIUM)
                            .size(10.0)
                            .color(t.text_muted),
                    )
                    .width(Length::Fixed(box_w))
                    .height(Length::Fixed(box_h))
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .into()
                } else if let Some(h) = tab.thumbnails.get(&page_num) {
                    image(h.clone())
                        .width(Length::Fixed(box_w))
                        .height(Length::Fixed(box_h))
                        .content_fit(iced::ContentFit::Contain)
                        .into()
                } else {
                    container(
                        text(format!("{page_num}"))
                            .font(MONO_MEDIUM)
                            .size(11.5)
                            .color(t.text_muted),
                    )
                    .width(Length::Fixed(box_w))
                    .height(Length::Fixed(box_h))
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .style(glass_recessed_style(t, 6.0))
                    .into()
                };

                let thumb_frame = container(thumb_el)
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

                // Avoid nested button-inside-button: thumbnail preview is clickable to jump,
                // and rotate/delete controls sit cleanly as sibling buttons below!
                let thumb_btn = button(thumb_frame)
                    .padding(0)
                    .style(ghost_btn_style(t, false, 10.0))
                    .on_press(Message::GoToPage(page_num));

                let label_row = row![
                    button(
                        text(if vi {
                            format!("Trang {page_num}")
                        } else {
                            format!("Page {page_num}")
                        })
                        .font(if is_cur { UI_SEMIBOLD } else { UI_MEDIUM })
                        .size(10.5)
                        .color(if is_cur {
                            t.accent
                        } else {
                            t.text_secondary
                        }),
                    )
                    .padding(Padding::from([2, 3]))
                    .style(ghost_btn_style(t, false, 6.0))
                    .on_press(Message::GoToPage(page_num)),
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
                    container(
                        column![thumb_btn, label_row]
                            .spacing(5)
                            .align_x(Alignment::Center),
                    )
                    .padding(Padding::from([4, 4])),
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

            for (idx, bm) in tab.bookmarks.iter().enumerate() {
                if app.bookmark_rename_idx == Some(idx) {
                    list = list.push(
                        row![
                            text_input(
                                if vi {
                                    "Tên dấu trang..."
                                } else {
                                    "Bookmark title..."
                                },
                                &app.bookmark_rename_draft,
                            )
                            .size(10.8)
                            .padding(Padding::from([4, 6]))
                            .style(glass_input_style(t))
                            .on_input(Message::BookmarkRenameDraftChanged)
                            .on_submit(Message::CommitRenameBookmark),
                            button(icon_tinted(IconKind::Check, 11.0, t.accent))
                                .padding(4)
                                .style(ghost_btn_style(t, false, 6.0))
                                .on_press(Message::CommitRenameBookmark),
                        ]
                        .spacing(3)
                        .align_y(Alignment::Center),
                    );
                } else {
                    list = list.push(
                        row![
                            button(
                                row![
                                    text(truncate_label(&bm.title, 12))
                                        .size(10.8)
                                        .color(t.text_primary),
                                    Space::new().width(Length::Fill),
                                    text(format!("p.{}", bm.page_number))
                                        .size(9.5)
                                        .font(MONO_REGULAR)
                                        .color(t.text_muted),
                                ]
                                .align_y(Alignment::Center),
                            )
                            .width(Length::Fill)
                            .padding(Padding {
                                top: 4.0,
                                right: 5.0,
                                bottom: 4.0,
                                left: 6.0 + (bm.depth.min(2) as f32 * 6.0),
                            })
                            .style(ghost_btn_style(t, false, 7.0))
                            .on_press(Message::GoToPage(bm.page_number)),
                            button(icon_tinted(IconKind::ChevronUp, 9.5, t.text_muted))
                                .padding(2)
                                .style(ghost_btn_style(t, false, 5.0))
                                .on_press(Message::MoveBookmark { idx, delta: -1 }),
                            button(icon_tinted(IconKind::ChevronDown, 9.5, t.text_muted))
                                .padding(2)
                                .style(ghost_btn_style(t, false, 5.0))
                                .on_press(Message::MoveBookmark { idx, delta: 1 }),
                            button(icon_tinted(IconKind::PenLine, 9.5, t.text_muted))
                                .padding(2)
                                .style(ghost_btn_style(t, false, 5.0))
                                .on_press(Message::StartRenameBookmark(idx)),
                            button(icon_tinted(IconKind::Close, 9.5, t.text_muted))
                                .padding(2)
                                .style(ghost_btn_style(t, false, 5.0))
                                .on_press(Message::DeleteBookmark(idx)),
                        ]
                        .spacing(1)
                        .align_y(Alignment::Center),
                    );
                }
            }
            scrollable(list)
                .height(Length::Fill)
                .style(quiet_scrollable_style(t))
                .into()
        }
        LeftDockMode::Annotations => {
            let filter_q = app.annot_filter_query.trim().to_lowercase();
            let mut list = column![
                text_input(
                    if vi {
                        "Lọc chú thích..."
                    } else {
                        "Filter annotations..."
                    },
                    &app.annot_filter_query,
                )
                .size(10.5)
                .padding(Padding::from([4, 7]))
                .style(glass_input_style(t))
                .on_input(Message::AnnotFilterChanged),
                row![
                    button(
                        text("MD")
                            .font(MONO_MEDIUM)
                            .size(9.2)
                            .color(t.text_secondary)
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([3, 6]))
                    .style(soft_btn_style(t))
                    .on_press(Message::ExportAnnotationsFormat("md".into())),
                    button(
                        text("JSON")
                            .font(MONO_MEDIUM)
                            .size(9.2)
                            .color(t.text_secondary)
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([3, 6]))
                    .style(soft_btn_style(t))
                    .on_press(Message::ExportAnnotationsFormat("json".into())),
                ]
                .spacing(4),
            ]
            .spacing(5);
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
                    if !filter_q.is_empty()
                        && !ann.text.to_lowercase().contains(&filter_q)
                        && !ann.kind.to_lowercase().contains(&filter_q)
                    {
                        continue;
                    }
                    let is_sel = tab.selected_item_id == Some(ann.id);
                    let mut card_col = column![row![
                        button(
                            column![
                                text(format!(
                                    "{} · p.{}{}",
                                    ann.kind.to_uppercase(),
                                    ann.page_number,
                                    if ann.native_obj_num.is_some() {
                                        " · ISO"
                                    } else {
                                        ""
                                    }
                                ))
                                .size(9.2)
                                .font(MONO_MEDIUM)
                                .color(t.accent),
                                text(if ann.text.is_empty() {
                                    "ISO 32000 Annot"
                                } else {
                                    ann.text.as_str()
                                })
                                .size(10.6)
                                .color(t.text_primary),
                            ]
                            .spacing(2),
                        )
                        .width(Length::Fill)
                        .padding(0)
                        .style(ghost_btn_style(t, false, 6.0))
                        .on_press(Message::SelectAnnotationItem {
                            id: ann.id,
                            page: ann.page_number,
                        }),
                        button(icon_tinted(IconKind::Close, 10.0, t.text_muted))
                            .padding(2)
                            .style(ghost_btn_style(t, false, 6.0))
                            .on_press(Message::DeleteAnnotation(ann.id)),
                    ]
                    .align_y(Alignment::Center)]
                    .spacing(4);

                    for rep in &ann.replies {
                        card_col = card_col.push(
                            container(
                                column![
                                    text(format!("↳ {}", rep.author))
                                        .font(MONO_MEDIUM)
                                        .size(8.8)
                                        .color(t.text_muted),
                                    text(rep.text.as_str()).size(10.0).color(t.text_secondary),
                                ]
                                .spacing(1),
                            )
                            .width(Length::Fill)
                            .padding(Padding::from([3, 6]))
                            .style(glass_recessed_style(t, 6.0)),
                        );
                    }

                    if is_sel {
                        card_col = card_col.push(
                            row![
                                text_input(
                                    if vi {
                                        "Phản hồi /IRT..."
                                    } else {
                                        "Add reply..."
                                    },
                                    &app.reply_draft,
                                )
                                .size(10.2)
                                .padding(Padding::from([4, 6]))
                                .style(glass_input_style(t))
                                .on_input(Message::ReplyDraftChanged)
                                .on_submit(Message::AddAnnotationReply(ann.id)),
                                button(text("+").size(11.0).color(t.active_fg()))
                                    .padding(Padding::from([3, 7]))
                                    .style(ghost_btn_style(t, true, 6.0))
                                    .on_press(Message::AddAnnotationReply(ann.id)),
                            ]
                            .spacing(3)
                            .align_y(Alignment::Center),
                        );
                    }

                    list = list.push(
                        container(card_col)
                            .width(Length::Fill)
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
        LeftDockMode::Attachments => build_attachments_dock_view(app, t, tab),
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
                        if t.is_dark {
                            t.accent
                        } else {
                            Color::WHITE
                        }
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
            tab_btn(if vi { "Kiểm" } else { "Audit" }, RightInspectorTab::Audit),
            tab_btn(if vi { "Ký" } else { "Sign" }, RightInspectorTab::SignX509),
            tab_btn(if vi { "PII" } else { "Redact" }, RightInspectorTab::Redact),
            tab_btn(if vi { "Tìm" } else { "Find" }, RightInspectorTab::Search),
            tab_btn("Form", RightInspectorTab::Forms),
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
        RightInspectorTab::Forms => build_inspector_forms_view(app, t, ms, tab),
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

    // 1. SIGNATURE & REDACTION AUDIT CARD (Truthful 4-state cryptographic status!)
    let sig_card: Element<'a, Message> = if let Some(sig) = tab.signatures.last() {
        let (badge_title, bg, bd, fg) = signature_status_badge(sig.verification_status, ms, vi);
        let cn = if !sig.cert_subject.is_empty() {
            sig.cert_subject.as_str()
        } else if !sig.signer_name.is_empty() {
            sig.signer_name.as_str()
        } else {
            sig.field_name.as_str()
        };
        let sub = if sig.sub_filter.is_empty() {
            "PAdES-B-B"
        } else {
            sig.sub_filter.as_str()
        };
        let alg_line = if sig.cert_algorithm.is_empty() {
            format!("{sub} · SHA-256")
        } else {
            format!("{sub} · {}", sig.cert_algorithm)
        };
        container(
            column![
                text(badge_title).font(UI_SEMIBOLD).size(11.8).color(fg),
                text(format!("CN={}", truncate_label(cn, 26)))
                    .font(MONO_REGULAR)
                    .size(10.0)
                    .color(t.text_primary),
                text(alg_line)
                    .font(MONO_REGULAR)
                    .size(9.6)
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
                        .color(t.active_fg()),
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
                .color(if app.tool == ActiveTool::Redact {
                    t.active_fg()
                } else {
                    t.accent
                }),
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
            text(st_label).font(MONO_MEDIUM).size(10.0).color(st_col),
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
                Element::from(text("CLEAN").font(MONO_MEDIUM).size(10.0).color(ms.ok_text))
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
                    .style(ghost_btn_style(t, app.text_bold, 7.0))
                    .on_press(Message::ToggleTextBold),
                    button(
                        container(text("I").size(12.0).font(UI_SEMIBOLD))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([4, 0]))
                    .style(ghost_btn_style(t, app.text_italic, 7.0))
                    .on_press(Message::ToggleTextItalic),
                    button(
                        container(text("U").size(12.0).font(UI_SEMIBOLD))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([4, 0]))
                    .style(ghost_btn_style(t, app.text_underline, 7.0))
                    .on_press(Message::ToggleTextUnderline),
                    button(
                        container(text("S").size(12.0).font(UI_SEMIBOLD))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([4, 0]))
                    .style(ghost_btn_style(t, app.text_strike, 7.0))
                    .on_press(Message::ToggleTextStrike),
                    button(
                        container(text("Mono").size(10.0).font(MONO_MEDIUM))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([4, 0]))
                    .style(ghost_btn_style(t, app.text_mono, 7.0))
                    .on_press(Message::ToggleTextMono),
                ]
                .spacing(4),
                row![
                    button(
                        text(format!("Align: {}", app.text_align))
                            .font(MONO_MEDIUM)
                            .size(9.5)
                    )
                    .padding(Padding::from([3, 7]))
                    .style(soft_btn_style(t))
                    .on_press(Message::CycleTextAlign),
                    button(text("Box BG").font(MONO_MEDIUM).size(9.5))
                        .padding(Padding::from([3, 7]))
                        .style(soft_btn_style(t))
                        .on_press(Message::ToggleTextBgFill),
                    button(text("↻15°").font(MONO_MEDIUM).size(9.5))
                        .padding(Padding::from([3, 6]))
                        .style(soft_btn_style(t))
                        .on_press(Message::TextRotationDelta(15.0)),
                    button(text("Dup").font(MONO_MEDIUM).size(9.5))
                        .padding(Padding::from([3, 6]))
                        .style(soft_btn_style(t))
                        .on_press(Message::DuplicateSelectedItem),
                ]
                .spacing(4),
                {
                    let mut font_row =
                        row![button(text("Built-in").font(MONO_MEDIUM).size(9.2).color(
                            if app.active_font_path.is_none() {
                                t.active_fg()
                            } else {
                                t.text_secondary
                            }
                        ),)
                        .padding(Padding::from([3, 6]))
                        .style(ghost_btn_style(t, app.active_font_path.is_none(), 6.0))
                        .on_press(Message::SelectTextSystemFont(None))]
                        .spacing(4);
                    for sf in app.system_fonts.iter().take(6) {
                        let is_act =
                            app.active_font_path.as_deref() == Some(sf.default_path.as_str());
                        font_row = font_row.push(
                            button(text(truncate_label(&sf.family, 10)).size(9.5).color(
                                if is_act {
                                    t.active_fg()
                                } else {
                                    t.text_secondary
                                },
                            ))
                            .padding(Padding::from([3, 6]))
                            .style(ghost_btn_style(t, is_act, 6.0))
                            .on_press(Message::SelectTextSystemFont(Some(sf.default_path.clone()))),
                        );
                    }
                    scrollable(font_row)
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::new().width(2).scroller_width(2),
                        ))
                        .style(quiet_scrollable_style(t))
                },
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
            let mut prop_col = column![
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
                    .label(if vi {
                        "Nét đứt (Dashed)"
                    } else {
                        "Dashed line"
                    })
                    .size(14.0)
                    .text_size(11.0)
                    .style(studio_checkbox_style(t))
                    .on_toggle(Message::SetToolDashed),
                checkbox(app.flatten_on_save)
                    .label(if vi {
                        "Làm phẳng chú thích khi Lưu (Flatten)"
                    } else {
                        "Flatten annotations on Save"
                    })
                    .size(14.0)
                    .text_size(11.0)
                    .style(studio_checkbox_style(t))
                    .on_toggle(Message::ToggleFlattenOnSave),
                row![
                    button(text("Squig").font(MONO_MEDIUM).size(9.0))
                        .padding(Padding::from([3, 5]))
                        .style(ghost_btn_style(t, app.tool == ActiveTool::Squiggly, 6.0))
                        .on_press(Message::SelectTool(ActiveTool::Squiggly)),
                    button(text("Ellip").font(MONO_MEDIUM).size(9.0))
                        .padding(Padding::from([3, 5]))
                        .style(ghost_btn_style(t, app.tool == ActiveTool::Ellipse, 6.0))
                        .on_press(Message::SelectTool(ActiveTool::Ellipse)),
                    button(text("Line").font(MONO_MEDIUM).size(9.0))
                        .padding(Padding::from([3, 5]))
                        .style(ghost_btn_style(t, app.tool == ActiveTool::Line, 6.0))
                        .on_press(Message::SelectTool(ActiveTool::Line)),
                    button(text("Poly").font(MONO_MEDIUM).size(9.0))
                        .padding(Padding::from([3, 5]))
                        .style(ghost_btn_style(t, app.tool == ActiveTool::Polygon, 6.0))
                        .on_press(Message::SelectTool(ActiveTool::Polygon)),
                    button(text("Call").font(MONO_MEDIUM).size(9.0))
                        .padding(Padding::from([3, 5]))
                        .style(ghost_btn_style(t, app.tool == ActiveTool::Callout, 6.0))
                        .on_press(Message::SelectTool(ActiveTool::Callout)),
                ]
                .spacing(3),
                row![
                    button(
                        text(if vi { "Đo KC" } else { "Dist" })
                            .font(MONO_MEDIUM)
                            .size(9.0)
                    )
                    .padding(Padding::from([3, 5]))
                    .style(ghost_btn_style(
                        t,
                        app.tool == ActiveTool::MeasureDistance,
                        6.0
                    ))
                    .on_press(Message::SelectTool(ActiveTool::MeasureDistance)),
                    button(
                        text(if vi { "Chu vi" } else { "Perim" })
                            .font(MONO_MEDIUM)
                            .size(9.0)
                    )
                    .padding(Padding::from([3, 5]))
                    .style(ghost_btn_style(
                        t,
                        app.tool == ActiveTool::MeasurePerimeter,
                        6.0
                    ))
                    .on_press(Message::SelectTool(ActiveTool::MeasurePerimeter)),
                    button(
                        text(if vi { "Diện tích" } else { "Area" })
                            .font(MONO_MEDIUM)
                            .size(9.0)
                    )
                    .padding(Padding::from([3, 5]))
                    .style(ghost_btn_style(t, app.tool == ActiveTool::MeasureArea, 6.0))
                    .on_press(Message::SelectTool(ActiveTool::MeasureArea)),
                    button(
                        text(app.measure_unit.suffix())
                            .font(MONO_MEDIUM)
                            .size(9.2)
                            .color(t.accent)
                    )
                    .padding(Padding::from([3, 6]))
                    .style(soft_btn_style(t))
                    .on_press(Message::CycleMeasureUnit),
                    button(
                        text(if vi { "+Ảnh" } else { "+Img" })
                            .font(MONO_MEDIUM)
                            .size(9.0)
                    )
                    .padding(Padding::from([3, 5]))
                    .style(soft_btn_style(t))
                    .on_press(Message::InsertImageOverlayDialog),
                ]
                .spacing(3),
                if app.tool.is_measurement() {
                    Element::from(
                        row![
                            text(if vi { "Tỷ lệ đo:" } else { "Scale:" })
                                .size(10.2)
                                .color(t.text_secondary),
                            text_input("1.0", &app.measure_scale_input)
                                .width(Length::Fixed(64.0))
                                .size(10.5)
                                .padding(Padding::from([3, 6]))
                                .style(glass_input_style(t))
                                .on_input(Message::MeasureScaleChanged),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                } else {
                    Space::new().height(0).into()
                },
            ]
            .spacing(8);

            // Editable Sticky Note content OR Stamp Presets + Custom Stamp text!
            let sel_ann = tab.selected_annotation();
            if app.tool == ActiveTool::Stamp || sel_ann.is_some_and(|a| a.kind == "stamp") {
                let mut preset_row = row![].spacing(4);
                for preset in ["ĐÃ DUYỆT", "APPROVED", "CONFIDENTIAL", "DRAFT"] {
                    let act = app.stamp_label.eq_ignore_ascii_case(preset);
                    preset_row = preset_row.push(
                        button(text(preset).font(MONO_MEDIUM).size(9.0).color(if act {
                            t.active_fg()
                        } else {
                            t.text_secondary
                        }))
                        .padding(Padding::from([3, 5]))
                        .style(ghost_btn_style(t, act, 6.0))
                        .on_press(Message::SetStampLabel(preset.to_string())),
                    );
                }
                let stamp_val = sel_ann
                    .filter(|a| a.kind == "stamp")
                    .map(|a| a.text.as_str())
                    .unwrap_or(app.stamp_label.as_str());
                prop_col = prop_col.push(preset_row).push(
                    text_input(
                        if vi {
                            "Nội dung con dấu..."
                        } else {
                            "Custom stamp text..."
                        },
                        stamp_val,
                    )
                    .size(11.2)
                    .padding(Padding::from([5, 8]))
                    .style(glass_input_style(t))
                    .on_input(Message::SetStampLabel),
                );
            } else if let Some(ann) = sel_ann.filter(|a| a.kind == "note") {
                prop_col = prop_col.push(
                    text_input(
                        if vi {
                            "Nội dung ghi chú dán..."
                        } else {
                            "Sticky note text..."
                        },
                        &ann.text,
                    )
                    .size(11.2)
                    .padding(Padding::from([5, 8]))
                    .style(glass_input_style(t))
                    .on_input(Message::EditSelectedAnnotationText),
                );
            }

            prop_col.into()
        };

    // 4. JETBRAINS MONO TABULAR DOCUMENT TELEMETRY
    let dpi = (72.0 * tab.zoom * app.scale_factor).round() as u32;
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
        telemetry_kv_row(t, "SHA-256", tab.doc_sha256_short.clone(), t.text_secondary,),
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
            let (badge_title, bg, bd, fg) = signature_status_badge(sig.verification_status, ms, vi);
            let fp_preview = if sig.cert_fingerprint_sha256.len() >= 14 {
                format!("{}...", sig.cert_fingerprint_sha256[..14].to_lowercase())
            } else if sig.sha256_hex.len() >= 14 {
                format!("{}...", sig.sha256_hex[..14].to_lowercase())
            } else {
                "—".to_string()
            };
            let subj = if !sig.cert_subject.is_empty() {
                sig.cert_subject.as_str()
            } else {
                sig.signer_name.as_str()
            };
            let issuer = if !sig.cert_issuer.is_empty() {
                sig.cert_issuer.as_str()
            } else {
                "—"
            };
            sig_list = sig_list.push(
                container(
                    column![
                        text(badge_title).font(UI_SEMIBOLD).size(11.2).color(fg),
                        text(format!("CN={subj} · {}", sig.cert_algorithm))
                            .font(UI_MEDIUM)
                            .size(10.5)
                            .color(t.text_primary),
                        text(format!("Issuer: {issuer} · {}", sig.sub_filter))
                            .font(MONO_REGULAR)
                            .size(9.3)
                            .color(t.text_secondary),
                        text(format!("FP: {fp_preview}"))
                            .font(MONO_REGULAR)
                            .size(9.2)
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

    // X.509 Certificate Manager (.p12/.pfx Import OR Self-Signed RSA-2048 / ECDSA-P256 Generator)
    let mut cert_mgr = column![workstation_section_label(
        t,
        if vi {
            "CHỨNG THƯ SỐ X.509 (.P12 / TỰ KÝ)"
        } else {
            "X.509 SIGNING CERTIFICATE (.P12 / SELF-SIGNED)"
        }
    )]
    .spacing(6);

    if let Some(ref id) = app.active_signing_identity {
        let fp_short = if id.fingerprint_sha256.len() >= 12 {
            &id.fingerprint_sha256[..12]
        } else {
            &id.fingerprint_sha256
        };
        cert_mgr = cert_mgr.push(
            container(
                column![
                    text(format!("✓ {} ({})", id.subject_cn, id.algorithm))
                        .font(UI_SEMIBOLD)
                        .size(11.0)
                        .color(ms.ok_text),
                    text(format!(
                        "{} · FP:{fp_short}",
                        if id.is_self_signed {
                            if vi {
                                "Tự ký"
                            } else {
                                "Self-Signed"
                            }
                        } else {
                            id.issuer_cn.as_str()
                        }
                    ))
                    .font(MONO_REGULAR)
                    .size(9.3)
                    .color(t.text_secondary),
                ]
                .spacing(2),
            )
            .width(Length::Fill)
            .padding(8)
            .style(status_card_style(ms.ok_bg, ms.ok, 9.0)),
        );
    }

    cert_mgr = cert_mgr.push(
        text_input(
            if vi {
                "Tổ chức chứng thư (O=)"
            } else {
                "Certificate Organization (O=)"
            },
            &app.cert_gen_org,
        )
        .size(10.8)
        .padding(Padding::from([5, 8]))
        .style(glass_input_style(t))
        .on_input(Message::CertOrgChanged),
    );

    cert_mgr = cert_mgr.push(
        row![
            button(
                text(if vi { "Nạp .p12/.pfx" } else { "Import .p12" })
                    .size(10.5)
                    .color(t.text_primary),
            )
            .width(Length::Fill)
            .padding(Padding::from([5, 8]))
            .style(soft_btn_style(t))
            .on_press(Message::ImportP12CertDialog),
            button(
                text(if vi {
                    "Tạo Tự Ký"
                } else {
                    "Gen Self-Sign"
                })
                .size(10.5)
                .color(t.active_fg()),
            )
            .width(Length::Fill)
            .padding(Padding::from([5, 8]))
            .style(ghost_btn_style(t, true, 8.0))
            .on_press(Message::GenerateSelfSignedCert),
        ]
        .spacing(5),
    );

    cert_mgr = cert_mgr.push(
        row![
            button(text("ECDSA-P256").font(MONO_MEDIUM).size(9.5).color(
                if app.cert_gen_algo == SigningKeyAlgorithm::EcdsaP256 {
                    t.active_fg()
                } else {
                    t.text_secondary
                }
            ),)
            .width(Length::Fill)
            .padding(Padding::from([4, 6]))
            .style(ghost_btn_style(
                t,
                app.cert_gen_algo == SigningKeyAlgorithm::EcdsaP256,
                7.0
            ))
            .on_press(Message::CertAlgoSelected(SigningKeyAlgorithm::EcdsaP256)),
            button(text("RSA-2048").font(MONO_MEDIUM).size(9.5).color(
                if app.cert_gen_algo == SigningKeyAlgorithm::Rsa2048 {
                    t.active_fg()
                } else {
                    t.text_secondary
                }
            ),)
            .width(Length::Fill)
            .padding(Padding::from([4, 6]))
            .style(ghost_btn_style(
                t,
                app.cert_gen_algo == SigningKeyAlgorithm::Rsa2048,
                7.0
            ))
            .on_press(Message::CertAlgoSelected(SigningKeyAlgorithm::Rsa2048)),
            button(
                text(if vi { "Xuất .p12" } else { "Export" })
                    .font(MONO_MEDIUM)
                    .size(9.5)
                    .color(t.text_secondary),
            )
            .padding(Padding::from([4, 7]))
            .style(soft_btn_style(t))
            .on_press(Message::ExportP12Cert),
        ]
        .spacing(4),
    );

    if app.pending_p12_path.is_some() || app.active_signing_identity.is_some() {
        cert_mgr = cert_mgr.push(
            row![
                text_input(
                    if vi {
                        "Mật khẩu .p12/.pfx"
                    } else {
                        ".p12/.pfx password"
                    },
                    &app.cert_p12_password,
                )
                .secure(true)
                .size(10.8)
                .padding(Padding::from([5, 8]))
                .style(glass_input_style(t))
                .on_input(Message::CertP12PasswordChanged)
                .on_submit(Message::UnlockPendingP12),
                button(
                    text(if vi { "Mở" } else { "Unlock" })
                        .size(10.5)
                        .color(t.active_fg()),
                )
                .padding(Padding::from([5, 8]))
                .style(ghost_btn_style(t, true, 7.0))
                .on_press(Message::UnlockPendingP12),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }

    let form = column![
        cert_mgr,
        h_divider(t),
        workstation_section_label(
            t,
            if vi {
                "KÝ SỐ GIA TĂNG (PAdES-B-B)"
            } else {
                "INCREMENTAL PAdES-B-B SIGNING"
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
                        if t.is_dark {
                            t.accent
                        } else {
                            Color::WHITE
                        }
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
        container(
            column![
                text(if vi {
                    "QUÉT PII TỰ ĐỘNG (EMAIL / SĐT / CCCD / THẺ)"
                } else {
                    "1-CLICK PII AUTO-SCANNER (REGEX)"
                })
                .font(MONO_MEDIUM)
                .size(9.5)
                .color(t.accent),
                text_input(
                    if vi {
                        "Regex tùy chỉnh (tùy chọn, VD: HD-\\d{4})"
                    } else {
                        "Custom regex (optional, e.g. INV-\\d{4})"
                    },
                    &app.pii_custom_regex,
                )
                .size(10.8)
                .padding(Padding::from([5, 8]))
                .style(glass_input_style(t))
                .on_input(Message::PiiRegexChanged),
                row![
                    button(
                        text(if vi {
                            "Quét PII tự động"
                        } else {
                            "Auto-Scan PII"
                        })
                        .font(UI_SEMIBOLD)
                        .size(10.8)
                        .color(t.active_fg()),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([6, 8]))
                    .style(ghost_btn_style(t, true, 8.0))
                    .on_press(Message::ScanPiiDocument),
                    button(
                        text(if vi { "+ KQ Tìm" } else { "+ Find Hits" })
                            .font(UI_MEDIUM)
                            .size(10.5)
                            .color(t.text_primary),
                    )
                    .padding(Padding::from([6, 8]))
                    .style(soft_btn_style(t))
                    .on_press(Message::QueueAllSearchMatches),
                ]
                .spacing(5),
            ]
            .spacing(6),
        )
        .width(Length::Fill)
        .padding(9)
        .style(glass_recessed_style(t, 10.0)),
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
            button(
                text("Aa")
                    .font(MONO_MEDIUM)
                    .size(9.8)
                    .color(if app.search_case_sensitive {
                        t.active_fg()
                    } else {
                        t.text_secondary
                    }),
            )
            .padding(Padding::from([3, 7]))
            .style(ghost_btn_style(t, app.search_case_sensitive, 6.0))
            .on_press(Message::SearchToggleCase(!app.search_case_sensitive)),
            button(
                text(if vi { "Nguyên từ" } else { "Whole Word" })
                    .font(MONO_MEDIUM)
                    .size(9.5)
                    .color(if app.search_whole_word {
                        t.active_fg()
                    } else {
                        t.text_secondary
                    }),
            )
            .padding(Padding::from([3, 7]))
            .style(ghost_btn_style(t, app.search_whole_word, 6.0))
            .on_press(Message::SearchToggleWholeWord(!app.search_whole_word)),
            button(
                text(".* Regex")
                    .font(MONO_MEDIUM)
                    .size(9.5)
                    .color(if app.search_use_regex {
                        t.active_fg()
                    } else {
                        t.text_secondary
                    }),
            )
            .padding(Padding::from([3, 7]))
            .style(ghost_btn_style(t, app.search_use_regex, 6.0))
            .on_press(Message::SearchToggleRegex(!app.search_use_regex)),
        ]
        .spacing(4),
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
    let mut dock_row = row![text(if let Some(busy) = &app.busy_label {
        busy.clone()
    } else {
        format!("PDFium Native · {:.1} MB", app.working_set_mb.max(12.0))
    })
    .font(MONO_MEDIUM)
    .size(10.5)
    .color(if app.busy_label.is_some() {
        t.accent
    } else {
        t.text_secondary
    })]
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

    if let UpdateState::Available(manifest) = &app.update_state {
        dock_row = dock_row.push(v_divider(t, 14.0)).push(
            button(
                text(format!("↑ v{}", manifest.version))
                    .font(MONO_MEDIUM)
                    .size(10.2)
                    .color(t.active_fg()),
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
fn build_glass_settings_popover<'a>(app: &'a MinPdfApp, t: StudioTokens) -> Element<'a, Message> {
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
                    slider(
                        0.0..=1.0,
                        app.glass.backdrop_frost,
                        Message::SetBackdropFrost
                    )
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

fn build_updater_settings_row<'a>(app: &'a MinPdfApp, t: StudioTokens) -> Element<'a, Message> {
    let vi = app.is_vietnamese;
    let mut release_notes: Option<&'a str> = None;
    let status_text: String = match &app.update_state {
        UpdateState::Idle => {
            if vi {
                format!(
                    "Phiên bản hiện tại: v{CURRENT_VERSION} · Tự động kiểm chứng Ed25519 + SHA-256"
                )
            } else {
                format!("Current version: v{CURRENT_VERSION} · Ed25519 + SHA-256 verified OTA")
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
            let notes = if vi {
                m.notes_vi.trim()
            } else {
                m.notes_en.trim()
            };
            if !notes.is_empty() {
                release_notes = Some(notes);
            }
            let sig_note = if m.has_ed25519_signature() {
                if vi {
                    "Ed25519 đã xác thực · kiểm SHA-256 khi tải"
                } else {
                    "Ed25519 verified · SHA-256 checked on download"
                }
            } else if vi {
                "sẽ kiểm SHA-256 khi tải"
            } else {
                "SHA-256 verified on download"
            };
            if vi {
                format!("Có bản mới v{} ({:.1} MB · {sig_note})", m.version, mb)
            } else {
                format!("New release v{} ({:.1} MB · {sig_note})", m.version, mb)
            }
        }
        UpdateState::Downloading(ver) => {
            if vi {
                format!("Đang tải & kiểm chứng SHA-256 MinPDF v{ver}...")
            } else {
                format!("Downloading & verifying SHA-256 MinPDF v{ver}...")
            }
        }
        UpdateState::Error(err) => err.clone(),
    };

    let mut info_col = column![
        text(if vi {
            "Cập nhật Tự động (GitHub Releases · Ed25519 + SHA-256)"
        } else {
            "Auto-Update (GitHub Releases · Ed25519 + SHA-256)"
        })
        .size(11.5)
        .font(UI_MEDIUM)
        .color(t.text_primary),
        text(status_text).size(10.5).color(t.text_secondary),
    ]
    .spacing(2)
    .width(Length::Fill);

    if let Some(notes) = release_notes {
        info_col = info_col.push(text(notes).size(10.0).color(t.text_muted));
    }

    let mut action_row = row![info_col].spacing(8).align_y(Alignment::Center);

    match &app.update_state {
        UpdateState::Available(_) => {
            action_row = action_row.push(
                button(
                    text(if vi {
                        "Cập nhật ngay"
                    } else {
                        "Update Now"
                    })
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

    // Compute exact aspect-fitted slide bounds inside fullscreen stage so PresentationOverlay
    // coordinates align 1:1 with the slide content instead of floating over letterbox bars.
    let (slide_w, slide_h) = app
        .active_tab()
        .and_then(|tab| {
            tab.pages
                .iter()
                .filter(|p| !p.deleted)
                .nth(page.saturating_sub(1))
                .map(|desc| {
                    let rot = (desc.rotation_delta + tab.view_rotation_delta).rem_euclid(360);
                    let swap = rot == 90 || rot == 270;
                    let pw = (if swap { desc.height_pt } else { desc.width_pt }).max(1.0) as f32;
                    let ph = (if swap { desc.width_pt } else { desc.height_pt }).max(1.0) as f32;
                    let avail_w = (app.window_size.width - 48.0).max(320.0);
                    let avail_h = (app.window_size.height - 96.0).max(240.0);
                    let scale = (avail_w / pw).min(avail_h / ph);
                    ((pw * scale).max(120.0), (ph * scale).max(120.0))
                })
        })
        .unwrap_or((
            (app.window_size.width - 48.0).max(320.0),
            (app.window_size.height - 96.0).max(240.0),
        ));

    let overlay: Element<'_, Message> = Element::from(
        canvas(PresentationOverlay {
            laser_enabled: app.presentation_laser,
            pen_enabled: app.presentation_pen,
            laser_pos: app.presentation_laser_pos,
            laser_trail: &app.presentation_laser_trail,
            laser_color_hex: &app.presentation_laser_color,
            pen_color_hex: &app.presentation_pen_color,
            strokes: &app.presentation_strokes,
        })
        .width(Length::Fixed(slide_w))
        .height(Length::Fixed(slide_h)),
    )
    .map(Message::PresentationCanvas);

    let slide_stage: Element<'_, Message> = if app.presentation_grid_open {
        let mut grid_col = column![].spacing(12);
        if let Some(tab) = app.active_tab() {
            let pages_vis: Vec<usize> = (1..=tab.visible_page_count()).collect();
            for chunk in pages_vis.chunks(4) {
                let mut r = row![].spacing(12);
                for &pnum in chunk {
                    let is_cur = pnum == page;
                    let thumb_view: Element<'_, Message> =
                        if let Some(h) = tab.thumbnails.get(&pnum) {
                            image(h.clone())
                                .width(Length::Fixed(150.0))
                                .height(Length::Fixed(110.0))
                                .content_fit(iced::ContentFit::Contain)
                                .into()
                        } else {
                            container(
                                text(format!("Slide {pnum}"))
                                    .font(MONO_MEDIUM)
                                    .size(12.0)
                                    .color(Color::WHITE),
                            )
                            .width(Length::Fixed(150.0))
                            .height(Length::Fixed(110.0))
                            .center_x(Length::Fill)
                            .center_y(Length::Fill)
                            .into()
                        };
                    r = r.push(
                        button(
                            column![
                                thumb_view,
                                text(format!("{pnum} / {total}"))
                                    .font(MONO_MEDIUM)
                                    .size(10.5)
                                    .color(if is_cur { t.accent } else { Color::WHITE }),
                            ]
                            .spacing(4)
                            .align_x(Alignment::Center),
                        )
                        .padding(8)
                        .style(ghost_btn_style(t, is_cur, 10.0))
                        .on_press(Message::PresentationJumpTo(pnum)),
                    );
                }
                grid_col = grid_col.push(r);
            }
        }
        container(
            scrollable(grid_col)
                .height(Length::Fill)
                .style(quiet_scrollable_style(t)),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(40)
        .center_x(Length::Fill)
        .into()
    } else if app.presentation_blackout || app.presentation_whiteout {
        Space::new().width(Length::Fill).height(Length::Fill).into()
    } else if let Some(handle) = &app.presentation_slide {
        container(stack![
            image(handle.clone())
                .width(Length::Fixed(slide_w))
                .height(Length::Fixed(slide_h))
                .content_fit(iced::ContentFit::Fill),
            overlay,
        ])
        .width(Length::Fill)
        .height(Length::Fill)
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

    let mins = app.presentation_elapsed_secs / 60;
    let secs = app.presentation_elapsed_secs % 60;
    let progress_frac = (page as f32 / total.max(1) as f32).clamp(0.0, 1.0);
    let progress_w = (app.window_size.width * progress_frac).max(2.0);
    let show_hud = app.presentation_hud_idle_secs < 4
        || app.presentation_grid_open
        || app.presentation_pen
        || app.presentation_laser;

    let hud = container(
        row![
            button(icon_tinted(IconKind::ChevronLeft, 14.0, Color::WHITE))
                .padding(5)
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::PresentationPrev),
            text(format!("{page}/{total} · {mins:02}:{secs:02}"))
                .size(11.5)
                .font(MONO_MEDIUM)
                .color(Color::WHITE),
            button(icon_tinted(IconKind::ChevronRight, 14.0, Color::WHITE))
                .padding(5)
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::PresentationNext),
            v_divider(t, 14.0),
            button(
                row![
                    icon_tinted(
                        IconKind::Crosshair,
                        13.0,
                        parse_hex_color(&app.presentation_laser_color)
                    ),
                    text("L").size(11.0).color(Color::WHITE),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([4, 8]))
            .style(ghost_btn_style(t, app.presentation_laser, 999.0))
            .on_press(Message::PresentationToggleLaser),
            button(
                row![
                    icon_tinted(
                        IconKind::PenLine,
                        13.0,
                        parse_hex_color(&app.presentation_pen_color)
                    ),
                    text("P").size(11.0).color(Color::WHITE),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([4, 8]))
            .style(ghost_btn_style(t, app.presentation_pen, 999.0))
            .on_press(Message::PresentationTogglePen),
            button(
                text("●")
                    .size(11.0)
                    .color(Color::from_rgb8(0xF4, 0x3F, 0x5E))
            )
            .padding(Padding::from([3, 5]))
            .style(ghost_btn_style(t, false, 999.0))
            .on_press(if app.presentation_pen {
                Message::PresentationSetPenColor("#F43F5E".into())
            } else {
                Message::PresentationSetLaserColor("#F43F5E".into())
            }),
            button(
                text("●")
                    .size(11.0)
                    .color(Color::from_rgb8(0x38, 0xBD, 0xF8))
            )
            .padding(Padding::from([3, 5]))
            .style(ghost_btn_style(t, false, 999.0))
            .on_press(if app.presentation_pen {
                Message::PresentationSetPenColor("#38BDF8".into())
            } else {
                Message::PresentationSetLaserColor("#38BDF8".into())
            }),
            button(
                text("●")
                    .size(11.0)
                    .color(Color::from_rgb8(0x10, 0xB9, 0x81))
            )
            .padding(Padding::from([3, 5]))
            .style(ghost_btn_style(t, false, 999.0))
            .on_press(if app.presentation_pen {
                Message::PresentationSetPenColor("#10B981".into())
            } else {
                Message::PresentationSetLaserColor("#10B981".into())
            }),
            button(
                text(if vi { "Lưới (G)" } else { "Grid (G)" })
                    .size(10.8)
                    .color(Color::WHITE)
            )
            .padding(Padding::from([4, 8]))
            .style(ghost_btn_style(t, app.presentation_grid_open, 999.0))
            .on_press(Message::PresentationToggleGrid),
            button(
                text(app.presentation_transition.label(vi))
                    .size(10.5)
                    .color(Color::WHITE)
            )
            .padding(Padding::from([4, 8]))
            .style(ghost_btn_style(t, false, 999.0))
            .on_press(Message::PresentationCycleTransition),
            button(
                text(if app.presentation_autoplay {
                    "Auto ON"
                } else {
                    "Auto"
                })
                .size(10.5)
                .color(Color::WHITE)
            )
            .padding(Padding::from([4, 8]))
            .style(ghost_btn_style(t, app.presentation_autoplay, 999.0))
            .on_press(Message::PresentationToggleAutoPlay),
            button(text("Loop").size(10.5).color(Color::WHITE))
                .padding(Padding::from([4, 7]))
                .style(ghost_btn_style(t, app.presentation_loop, 999.0))
                .on_press(Message::PresentationToggleLoop),
            button(icon_tinted(IconKind::Trash, 12.5, Color::WHITE))
                .padding(5)
                .style(ghost_btn_style(t, false, 999.0))
                .on_press(Message::PresentationClearInk),
            button(icon_tinted(IconKind::ScreenDark, 12.5, Color::WHITE))
                .padding(5)
                .style(ghost_btn_style(t, app.presentation_blackout, 999.0))
                .on_press(Message::PresentationToggleBlackout),
            v_divider(t, 14.0),
            button(
                row![
                    icon_tinted(IconKind::Close, 12.0, Color::WHITE),
                    text("Esc").size(11.0).color(Color::WHITE),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([4, 9]))
            .style(ghost_btn_style(t, false, 999.0))
            .on_press(Message::ExitPresentation),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([6, 12]))
    .style(glass_capsule_style(if t.is_lite {
        StudioTokens::optical_lite()
    } else {
        StudioTokens::vision_os_aurora_dark()
    }));

    let progress_bar = container(
        container(
            Space::new()
                .width(Length::Fixed(progress_w))
                .height(Length::Fixed(3.0)),
        )
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(t.accent)),
            ..Default::default()
        }),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Horizontal::Left)
    .align_y(Vertical::Bottom);

    let mut stage_layers: Vec<Element<'_, Message>> = vec![slide_stage, progress_bar.into()];
    if show_hud {
        stage_layers.push(
            container(hud)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Bottom)
                .padding(Padding {
                    top: 0.0,
                    right: 0.0,
                    bottom: 22.0,
                    left: 0.0,
                })
                .into(),
        );
    }

    container(iced::widget::Stack::with_children(stage_layers))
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
            let filter = app.command_query.trim().to_lowercase();
            let mut cmd_list = column![].spacing(4);
            for (keys, label_vi, label_en, msg) in app.command_palette_entries() {
                let label = if vi { label_vi } else { label_en };
                if !filter.is_empty()
                    && !filter.starts_with(':')
                    && !label_vi.to_lowercase().contains(&filter)
                    && !label_en.to_lowercase().contains(&filter)
                    && !keys.to_lowercase().contains(&filter)
                {
                    continue;
                }
                cmd_list = cmd_list.push(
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
                    .on_press(Message::RunPaletteCommand(Box::new(msg))),
                );
            }

            container(
                column![
                    text_input(
                        if vi {
                            "Gõ :số_trang (VD :2) để nhảy trang, hoặc lọc lệnh nhanh..."
                        } else {
                            "Type :page (e.g. :2) to jump, or filter quick commands..."
                        },
                        &app.command_query,
                    )
                    .size(13.0)
                    .padding(Padding::from([10, 12]))
                    .style(glass_input_style(t))
                    .on_input(Message::CommandQueryChanged)
                    .on_submit(Message::SubmitCommandPalette),
                    scrollable(cmd_list)
                        .height(Length::Shrink)
                        .style(quiet_scrollable_style(t)),
                ]
                .spacing(8),
            )
            .width(Length::Fixed(520.0))
            .max_height((app.window_size.height - 96.0).max(280.0))
            .padding(16)
            .style(glass_modal_style(t))
            .into()
        }
        ModalKind::UnlockPdf => {
            let doc_name = app
                .unlock_pending
                .as_ref()
                .map(|(n, _, _)| n.as_str())
                .unwrap_or("Encrypted PDF");
            let mut col = column![
                row![
                    icon_tinted(IconKind::ShieldCheck, 18.0, t.accent),
                    text(if vi {
                        "Mở khóa tài liệu PDF được mã hóa"
                    } else {
                        "Unlock Password-Protected PDF"
                    })
                    .size(15.0)
                    .font(DISPLAY_SEMIBOLD)
                    .color(t.text_primary),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text(doc_name)
                    .font(MONO_MEDIUM)
                    .size(11.5)
                    .color(t.text_secondary),
                text_input(
                    if vi {
                        "Nhập mật khẩu mở tệp PDF..."
                    } else {
                        "Enter PDF password..."
                    },
                    &app.unlock_password_input,
                )
                .secure(true)
                .size(12.5)
                .padding(Padding::from([9, 12]))
                .style(glass_input_style(t))
                .on_input(Message::UnlockPasswordChanged)
                .on_submit(Message::SubmitUnlockPdf),
            ]
            .spacing(12);
            if let Some(ref err) = app.unlock_error {
                col = col.push(
                    text(err.as_str())
                        .size(11.5)
                        .color(t.ms.danger_text),
                );
            }
            col = col.push(
                row![
                    button(
                        text(if vi { "Hủy" } else { "Cancel" })
                            .size(12.0)
                            .color(t.text_primary),
                    )
                    .padding(Padding::from([8, 14]))
                    .style(soft_btn_style(t))
                    .on_press(Message::CloseModal),
                    Space::new().width(Length::Fill),
                    button(
                        text(if vi { "Mở khóa PDF" } else { "Unlock PDF" })
                            .size(12.0)
                            .color(t.accent_fg),
                    )
                    .padding(Padding::from([8, 16]))
                    .style(cta_btn_style(t))
                    .on_press(Message::SubmitUnlockPdf),
                ]
                .spacing(8),
            );
            container(col)
                .width(Length::Fixed(430.0))
                .padding(20)
                .style(glass_modal_style(t))
                .into()
        }
        ModalKind::ConfirmUnsaved(action) => {
            let (title, body) = match action {
                DirtyConfirmAction::CloseTab(_) => (
                    if vi { "Tài liệu chưa được lưu" } else { "Unsaved Document Changes" },
                    if vi {
                        "Tab hiện tại có thay đổi chưa lưu. Bạn muốn lưu trước khi đóng không?"
                    } else {
                        "This tab has unsaved changes. Would you like to save before closing?"
                    },
                ),
                DirtyConfirmAction::CloseWindow => (
                    if vi { "Có tài liệu chưa lưu" } else { "Unsaved Documents Open" },
                    if vi {
                        "Một hoặc nhiều tab đang có thay đổi chưa lưu. Bạn muốn lưu trước khi thoát MinPDF không?"
                    } else {
                        "One or more open tabs have unsaved edits. Save before exiting MinPDF?"
                    },
                ),
                DirtyConfirmAction::InstallUpdate => (
                    if vi { "Lưu trước khi cập nhật?" } else { "Save Before Updating?" },
                    if vi {
                        "Cài bản cập nhật sẽ đóng MinPDF. Bạn muốn lưu các tài liệu chưa lưu trước không?"
                    } else {
                        "Installing the update will close MinPDF. Save your unsaved documents first?"
                    },
                ),
            };
            container(
                column![
                    row![
                        icon_tinted(IconKind::AlertTriangle, 18.0, t.ms.warn),
                        text(title)
                            .size(15.0)
                            .font(DISPLAY_SEMIBOLD)
                            .color(t.text_primary),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(body).size(12.2).color(t.text_secondary),
                    row![
                        button(
                            text(if vi { "Hủy" } else { "Cancel" })
                                .size(12.0)
                                .color(t.text_primary),
                        )
                        .padding(Padding::from([8, 14]))
                        .style(soft_btn_style(t))
                        .on_press(Message::ConfirmUnsavedCancel),
                        Space::new().width(Length::Fill),
                        button(
                            text(if vi { "Bỏ thay đổi" } else { "Discard" })
                                .size(12.0)
                                .color(Color::WHITE),
                        )
                        .padding(Padding::from([8, 14]))
                        .style(minpdf_ui::theme::danger_btn_style(t))
                        .on_press(Message::ConfirmUnsavedDiscardAndProceed),
                        button(
                            text(if vi { "Lưu & Tiếp tục" } else { "Save & Continue" })
                                .size(12.0)
                                .color(t.accent_fg),
                        )
                        .padding(Padding::from([8, 14]))
                        .style(cta_btn_style(t))
                        .on_press(Message::ConfirmUnsavedSaveAndProceed),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                ]
                .spacing(14),
            )
            .width(Length::Fixed(460.0))
            .padding(20)
            .style(glass_modal_style(t))
            .into()
        }
        ModalKind::PageOrganizer => build_page_organizer_modal(app, t),
        ModalKind::WatermarkBates => build_watermark_bates_modal(app, t),
        ModalKind::SignatureVault => build_signature_vault_modal(app, t),
        ModalKind::OcrStudio => {
            let ms = app.palette.studio_theme_with_glass(app.backdrop, app.glass);
            build_ocr_studio_modal(app, t, ms)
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
                                concat!("Bảng Phím Tắt MinPDF Studio v", env!("CARGO_PKG_VERSION"))
                            } else {
                                concat!("MinPDF Studio v", env!("CARGO_PKG_VERSION"), " Shortcuts")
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
            scrollable(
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
                build_export_studio_card(app, t),
                container(
                    column![
                        text(if vi {
                            "TÁCH & TRÍCH XUẤT TRANG PDF (SPLIT / EXTRACT)"
                        } else {
                            "SPLIT & EXTRACT PDF PAGES"
                        })
                        .size(10.5)
                        .font(MONO_MEDIUM)
                        .color(t.accent),
                        row![
                            text_input(
                                if vi {
                                    "Dải trang (VD: 1-3, 5)"
                                } else {
                                    "Page range (e.g. 1-3, 5)"
                                },
                                &app.split_range_input,
                            )
                            .size(12.0)
                            .padding(Padding::from([7, 10]))
                            .style(glass_input_style(t))
                            .on_input(Message::SplitRangeChanged),
                            button(
                                text(if vi { "Trích trang" } else { "Extract" })
                                    .size(12.0)
                                    .color(t.accent_fg),
                            )
                            .padding(Padding::from([8, 14]))
                            .style(cta_btn_style(t))
                            .on_press(Message::ExtractPagesByRange),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        row![
                            text(if vi { "Tách mỗi (N trang):" } else { "Split every N pages:" })
                                .size(11.5)
                                .color(t.text_secondary),
                            text_input("1", &app.split_every_n_input)
                                .size(12.0)
                                .width(Length::Fixed(64.0))
                                .padding(Padding::from([7, 10]))
                                .style(glass_input_style(t))
                                .on_input(Message::SplitEveryNChanged),
                            Space::new().width(Length::Fill),
                            button(
                                text(if vi {
                                    "Tách ra thư mục..."
                                } else {
                                    "Split to Folder..."
                                })
                                .size(12.0),
                            )
                            .padding(Padding::from([8, 12]))
                            .style(soft_btn_style(t))
                            .on_press(Message::SplitPdfEveryN),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    ]
                    .spacing(8),
                )
                .padding(14)
                .style(glass_recessed_style(t, 14.0)),
                container(
                    column![
                        text(if vi {
                            "BẢO MẬT MÃ HÓA AES-256 (ISO 32000-2 R=6)"
                        } else {
                            "AES-256 ENCRYPTION & PERMISSIONS (ISO 32000-2 R=6)"
                        })
                        .size(10.5)
                        .font(MONO_MEDIUM)
                        .color(t.accent),
                        row![
                            text_input(
                                if vi {
                                    "Mật khẩu mở tệp (User)"
                                } else {
                                    "Open password (User)"
                                },
                                &app.sec_user_pwd,
                            )
                            .secure(true)
                            .size(12.0)
                            .padding(Padding::from([7, 10]))
                            .style(glass_input_style(t))
                            .on_input(Message::SecUserPwdChanged),
                            text_input(
                                if vi {
                                    "Mật khẩu quản trị (Owner)"
                                } else {
                                    "Permissions password (Owner)"
                                },
                                &app.sec_owner_pwd,
                            )
                            .secure(true)
                            .size(12.0)
                            .padding(Padding::from([7, 10]))
                            .style(glass_input_style(t))
                            .on_input(Message::SecOwnerPwdChanged),
                        ]
                        .spacing(8),
                        row![
                            checkbox(app.sec_perm_print)
                                .label(if vi { "Cho phép In" } else { "Print" })
                                .size(14.0)
                                .text_size(11.5)
                                .style(studio_checkbox_style(t))
                                .on_toggle(Message::SecTogglePrint),
                            checkbox(app.sec_perm_copy)
                                .label(if vi { "Sao chép" } else { "Copy" })
                                .size(14.0)
                                .text_size(11.5)
                                .style(studio_checkbox_style(t))
                                .on_toggle(Message::SecToggleCopy),
                            checkbox(app.sec_perm_modify)
                                .label(if vi { "Sửa trang" } else { "Modify" })
                                .size(14.0)
                                .text_size(11.5)
                                .style(studio_checkbox_style(t))
                                .on_toggle(Message::SecToggleModify),
                            checkbox(app.sec_perm_annotate)
                                .label(if vi { "Chú thích" } else { "Annotate" })
                                .size(14.0)
                                .text_size(11.5)
                                .style(studio_checkbox_style(t))
                                .on_toggle(Message::SecToggleAnnotate),
                        ]
                        .spacing(12),
                        row![
                            Space::new().width(Length::Fill),
                            button(
                                text(if vi {
                                    "Gỡ mật khẩu"
                                } else {
                                    "Remove Password"
                                })
                                .size(12.0),
                            )
                            .padding(Padding::from([8, 12]))
                            .style(soft_btn_style(t))
                            .on_press(Message::RemovePdfEncryption),
                            button(
                                text(if vi {
                                    "Mã hóa AES-256"
                                } else {
                                    "Encrypt AES-256"
                                })
                                .size(12.0)
                                .color(t.accent_fg),
                            )
                            .padding(Padding::from([8, 14]))
                            .style(cta_btn_style(t))
                            .on_press(Message::ApplyAes256Encryption),
                        ]
                        .spacing(8),
                    ]
                    .spacing(8),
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
                        text_input(
                            if vi { "Từ khóa (Keywords)" } else { "Keywords" },
                            &app.meta_keywords
                        )
                        .size(12.0)
                        .padding(Padding::from([7, 10]))
                        .style(glass_input_style(t))
                        .on_input(Message::MetaKeywordsChanged),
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
            .style(quiet_scrollable_style(t)),
        )
        .width(Length::Fixed(540.0))
        .max_height((app.window_size.height - 90.0).max(320.0))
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

fn signature_status_badge(
    status: SignatureVerificationStatus,
    ms: StudioTheme,
    vi: bool,
) -> (&'static str, Color, Color, Color) {
    match status {
        SignatureVerificationStatus::TrustedValid => (
            if vi {
                "✓ Chứng thư X.509 Hợp lệ (CA)"
            } else {
                "✓ X.509 Valid (CA-Issued)"
            },
            ms.ok_bg,
            ms.ok,
            ms.ok_text,
        ),
        SignatureVerificationStatus::SelfSignedValid => (
            if vi {
                "✓ Hợp lệ (Chứng thư tự ký X.509)"
            } else {
                "✓ Valid (Self-Signed X.509)"
            },
            ms.ok_bg,
            ms.ok,
            ms.ok_text,
        ),
        SignatureVerificationStatus::ModifiedAfterSigning => (
            if vi {
                "⚠ Đã sửa đổi sau khi ký"
            } else {
                "⚠ Modified After Signing"
            },
            ms.warn_bg,
            ms.warn,
            ms.warn_text,
        ),
        SignatureVerificationStatus::LegacyUnverified => (
            if vi {
                "⚠ Chữ ký cũ (Không xác thực CMS)"
            } else {
                "⚠ Legacy (Unverified CMS)"
            },
            ms.warn_bg,
            ms.warn,
            ms.warn_text,
        ),
        SignatureVerificationStatus::Invalid => (
            if vi {
                "✕ Chữ ký Không Hợp Lệ / Bị Giả Mạo"
            } else {
                "✕ Signature Invalid / Tampered"
            },
            ms.danger_bg,
            ms.danger,
            ms.danger_text,
        ),
    }
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}
