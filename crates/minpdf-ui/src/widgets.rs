use crate::icons::{icon_tinted, IconKind};
use crate::theme::{
    color_orb_style, ghost_btn_style, glass_recessed_style, keycap_style, PaletteMode, StudioTokens,
};
use iced::widget::{button, container, row, text, tooltip, Space};
use iced::{Alignment, Color, Element, Length, Padding};
use minstudio_ui::chrome::minstudio_logo;
use minstudio_ui::fonts::{UI_MEDIUM, UI_SEMIBOLD};

/// Crisp 1.5px stroke icon button inside a floating glass capsule (zero boxy pill soup).
pub fn tool_icon_button<'a, Message: Clone + 'a>(
    t: StudioTokens,
    kind: IconKind,
    tip: &'a str,
    active: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let fg = if active {
        if t.is_dark {
            t.accent
        } else {
            Color::WHITE
        }
    } else {
        t.text_secondary
    };

    let btn = button(
        container(icon_tinted(kind, 15.5, fg))
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(30.0))
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center),
    )
    .padding(0)
    .style(ghost_btn_style(t, active, 999.0))
    .on_press(on_press);

    tooltip(
        btn,
        container(text(tip).size(11.5).color(t.text_primary))
            .padding(Padding::from([5, 10]))
            .style(crate::theme::glass_modal_style(t)),
        tooltip::Position::Bottom,
    )
    .gap(8.0)
    .into()
}

/// Subtle vertical 1px hairline divider inside glass capsules.
pub fn v_divider<'a, Message: 'a>(t: StudioTokens, height: f32) -> Element<'a, Message> {
    container(Space::new().width(1).height(height))
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(t.hairline)),
            ..Default::default()
        })
        .into()
}

/// Horizontal 1px hairline divider.
pub fn h_divider<'a, Message: 'a>(t: StudioTokens) -> Element<'a, Message> {
    container(Space::new().width(Length::Fill).height(1))
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(t.hairline)),
            ..Default::default()
        })
        .into()
}

/// Jewel circular color swatch orb (for VisionOS / Porcelain color palettes).
pub fn color_orb<'a, Message: Clone + 'a>(
    t: StudioTokens,
    color: Color,
    selected: bool,
    size: f32,
    on_press: Message,
) -> Element<'a, Message> {
    let ring = if t.is_dark {
        Color::WHITE
    } else {
        t.accent
    };
    button(Space::new().width(size).height(size))
        .padding(0)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(color_orb_style(color, selected, ring))
        .on_press(on_press)
        .into()
}

/// Tactile monospace keycap chip (`Ctrl+K`, `F5`, `?`).
pub fn keycap<'a, Message: 'a>(t: StudioTokens, label: &'a str) -> Element<'a, Message> {
    container(
        text(label)
            .size(10.5)
            .font(iced::Font::MONOSPACE)
            .color(t.text_secondary),
    )
    .padding(Padding::from([3, 7]))
    .style(keycap_style(t))
    .into()
}

pub fn parse_hex_color(hex: &str) -> Color {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        ) {
            return Color::from_rgb8(r, g, b);
        }
    }
    Color::from_rgb8(0x38, 0xBD, 0xF8)
}

/// 3-mode MinDesign v2 titlebar switcher pill (`Obsidian` -> `Pearl` -> `Lite` 0-Blur).
pub fn mode_cycle_pill<'a, Message: Clone + 'a>(
    t: StudioTokens,
    vi: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let kind = match t.mode {
        PaletteMode::VisionOsAuroraDark => IconKind::Moon,
        PaletteMode::ApplePorcelainLight => IconKind::Sun,
        PaletteMode::OpticalLite => IconKind::Zap,
    };
    let tip = match (t.mode, vi) {
        (PaletteMode::VisionOsAuroraDark, true) => "Obsidian Aurora (Tối) · Nhấn để chuyển sang Luminous Pearl",
        (PaletteMode::VisionOsAuroraDark, false) => "Obsidian Aurora (Dark) · Click for Luminous Pearl",
        (PaletteMode::ApplePorcelainLight, true) => "Luminous Pearl (Sáng) · Nhấn để chuyển sang Optical Lite (0-Blur)",
        (PaletteMode::ApplePorcelainLight, false) => "Luminous Pearl (Light) · Click for Optical Lite (0-Blur)",
        (PaletteMode::OpticalLite, true) => "Optical Lite (0-Blur sắc nét) · Nhấn để quay lại Obsidian Aurora",
        (PaletteMode::OpticalLite, false) => "Optical Lite (0-Blur crisp) · Click for Obsidian Aurora",
    };

    let btn = button(
        row![
            icon_tinted(kind, 13.0, t.accent),
            text(t.mode.short_label())
                .font(UI_SEMIBOLD)
                .size(11.0)
                .color(t.text_primary),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([5, 9]))
    .style(ghost_btn_style(t, false, 999.0))
    .on_press(on_press);

    tooltip(
        btn,
        container(text(tip).font(UI_MEDIUM).size(11.0).color(t.text_primary))
            .padding(Padding::from([5, 10]))
            .style(crate::theme::glass_modal_style(t)),
        tooltip::Position::Bottom,
    )
    .gap(8.0)
    .into()
}

/// Unified MinStudio Origami M signature attribution pill: `Crafted by MinStudio · Quốc Minh`.
pub fn crafted_by_minstudio_badge<'a, Message: 'a>(t: StudioTokens) -> Element<'a, Message> {
    container(
        row![
            minstudio_logo(17.0),
            text("Crafted by MinStudio · Quốc Minh")
                .font(UI_MEDIUM)
                .size(11.0)
                .color(t.text_secondary),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([6, 11]))
    .style(glass_recessed_style(t, 999.0))
    .into()
}
