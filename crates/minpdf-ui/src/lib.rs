pub mod icons;
pub mod shaders;
pub mod theme;
pub mod widgets;

pub use icons::{icon, icon_tinted, IconKind};
pub use minstudio_ui;
pub use shaders::{aurora_backdrop, vision_backdrop};
pub use theme::{PaletteMode, StudioTokens};

/// Embedded brand 3D MinPDF logo PNG shared by both `minpdf-iced` and `minpdf-setup-iced`.
pub const LOGO_PNG_BYTES: &[u8] = include_bytes!("../../assets/brand/minpdf-logo-512.png");

/// MinDesign v3 core 7 Vietnamese fonts (Be Vietnam Pro · Inter · JetBrains Mono),
/// omitting 4 unused weights to save ~941 KiB per binary.
pub const ALL_MINSTUDIO_FONTS: &[&[u8]] = minstudio_ui::fonts::CORE_FONT_BYTES;
