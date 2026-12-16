use crate::theme::PaletteMode;
use iced::Element;
use minstudio_ui::StudioTheme;

/// MinDesign v2 Volumetric Flowing Aurora Ribbons shader (Signature: Sapphire Ink `#0284C7 -> #38BDF8`).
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
