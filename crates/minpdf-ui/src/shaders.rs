use crate::theme::PaletteMode;
use iced::Element;
use minstudio_ui::{BackdropStatus, GlassSettings, StudioTheme};

/// MinDesign v3.1 VisionOS Frosted Translucent Veil & Volumetric Aurora shader (Signature: Sapphire Ink).
/// Automatically degrades to a 0-blur solid canvas surface in `PaletteMode::OpticalLite`.
#[derive(Debug, Clone, Copy)]
pub struct AuroraShader {
    pub mode: PaletteMode,
}

impl AuroraShader {
    pub fn studio_theme(self) -> StudioTheme {
        self.mode.studio_theme()
    }
}

pub fn aurora_backdrop<'a, Message: 'a>(mode: PaletteMode) -> Element<'a, Message> {
    let theme = AuroraShader { mode }.studio_theme();
    minstudio_ui::shaders::aurora_backdrop(theme)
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
