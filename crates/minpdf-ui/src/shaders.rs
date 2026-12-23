use crate::theme::PaletteMode;
use iced::Element;
use minstudio_ui::{BackdropStatus, GlassSettings};

pub fn aurora_backdrop<'a, Message: 'a>(mode: PaletteMode) -> Element<'a, Message> {
    minstudio_ui::shaders::aurora_backdrop(mode.studio_theme())
}

pub fn vision_backdrop<'a, Message: 'a>(
    mode: PaletteMode,
    backdrop: BackdropStatus,
    glass: GlassSettings,
    time_sec: f32,
    cursor_norm: [f32; 2],
) -> Element<'a, Message> {
    let theme = mode.studio_theme_with_glass(backdrop, glass);
    minstudio_ui::shaders::vision_backdrop(theme, time_sec, cursor_norm)
}
