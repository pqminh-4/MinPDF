pub mod icons;
pub mod shaders;
pub mod theme;
pub mod widgets;

pub use icons::{icon, icon_tinted, IconKind};
pub use minstudio_ui;
pub use shaders::{aurora_backdrop, AuroraShader};
pub use theme::{PaletteMode, StudioTokens};

/// Embedded brand 3D MinPDF logo PNG shared by both `minpdf-iced` and `minpdf-setup-iced`.
pub const LOGO_PNG_BYTES: &[u8] = include_bytes!("../../../public/minpdf-logo-512.png");

/// MinDesign v2 unified Vietnamese font suite (Be Vietnam Pro · Inter · JetBrains Mono).
pub const ALL_MINSTUDIO_FONTS: &[&[u8]] = minstudio_ui::fonts::ALL_FONT_BYTES;
pub const UI_FONT_SANS_REGULAR: &[u8] = minstudio_ui::fonts::INTER_REGULAR;
pub const UI_FONT_SANS_BOLD: &[u8] = minstudio_ui::fonts::BE_VIETNAM_PRO_BOLD;
pub const UI_FONT_MONO_REGULAR: &[u8] = minstudio_ui::fonts::JETBRAINS_MONO_REGULAR;
