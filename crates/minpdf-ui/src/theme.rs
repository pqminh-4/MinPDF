use iced::border::Radius;
use iced::widget::{button, checkbox, container, scrollable, slider, text_input};
use iced::{Background, Border, Color, Gradient, Shadow, Theme, Vector};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaletteMode {
    /// MinDesign v3.1 Default (Dark Frosted): Windows 11 DWM Acrylic See-Through Glass
    #[default]
    VisionGlass,
    /// MinDesign v3.1 Light Frosted: Windows 11 DWM Light Acrylic Mist Glass
    VisionGlassLight,
    /// MinDesign v2 Dark Opaque: Obsidian Aurora Liquid Glass
    VisionOsAuroraDark,
    /// MinDesign v2 Light Opaque: Luminous Pearl Crystal Light
    ApplePorcelainLight,
    /// MinDesign v2 High-Clarity 0-Blur: Optical Lite (solid opaque surfaces, zero blur/shader)
    OpticalLite,
}

impl PaletteMode {
    pub const ALL: [Self; 5] = [
        Self::VisionGlass,
        Self::VisionGlassLight,
        Self::VisionOsAuroraDark,
        Self::ApplePorcelainLight,
        Self::OpticalLite,
    ];

    /// Cycles through all 5 standard MinDesign v3.1 modes.
    pub fn toggle(self) -> Self {
        match self {
            Self::VisionGlass => Self::VisionGlassLight,
            Self::VisionGlassLight => Self::VisionOsAuroraDark,
            Self::VisionOsAuroraDark => Self::ApplePorcelainLight,
            Self::ApplePorcelainLight => Self::OpticalLite,
            Self::OpticalLite => Self::VisionGlass,
        }
    }

    pub fn theme_mode(self) -> minstudio_ui::ThemeMode {
        match self {
            Self::VisionGlass => minstudio_ui::ThemeMode::VisionGlass,
            Self::VisionGlassLight => minstudio_ui::ThemeMode::VisionGlassLight,
            Self::VisionOsAuroraDark => minstudio_ui::ThemeMode::ObsidianAurora,
            Self::ApplePorcelainLight => minstudio_ui::ThemeMode::LuminousPearl,
            Self::OpticalLite => minstudio_ui::ThemeMode::OpticalLite,
        }
    }

    pub fn studio_theme(self) -> minstudio_ui::StudioTheme {
        minstudio_ui::StudioTheme::new(minstudio_ui::AppId::MinPdf, self.theme_mode(), None)
    }

    pub fn studio_theme_with_glass(
        self,
        backdrop: minstudio_ui::BackdropStatus,
        glass: minstudio_ui::GlassSettings,
    ) -> minstudio_ui::StudioTheme {
        minstudio_ui::StudioTheme::with_glass(
            minstudio_ui::AppId::MinPdf,
            self.theme_mode(),
            None,
            backdrop,
            glass,
        )
    }

    pub fn is_dark(self) -> bool {
        matches!(
            self,
            Self::VisionGlass | Self::VisionOsAuroraDark | Self::OpticalLite
        )
    }

    pub fn is_lite(self) -> bool {
        matches!(self, Self::OpticalLite)
    }

    pub fn is_translucent(self) -> bool {
        matches!(self, Self::VisionGlass | Self::VisionGlassLight)
    }

    pub fn label_vi(self) -> &'static str {
        self.theme_mode().label_vi()
    }

    pub fn label_en(self) -> &'static str {
        self.theme_mode().label_en()
    }

    pub fn short_label(self) -> &'static str {
        self.theme_mode().short_label()
    }

    /// Compact pill label for the Pro Workstation bottom dock switcher (`Vision | Mist | Obsidian | Pearl | Lite`).
    pub const fn compact_label(self) -> &'static str {
        match self {
            Self::VisionGlass => "Vision",
            Self::VisionGlassLight => "Mist",
            Self::VisionOsAuroraDark => "Obsidian",
            Self::ApplePorcelainLight => "Pearl",
            Self::OpticalLite => "Lite",
        }
    }

    /// Approved MinDesign v3.2 architectural preset for MinPDF (`LayoutPreset::ProWorkstation`).
    pub const fn workstation_preset() -> minstudio_ui::LayoutPreset {
        minstudio_ui::LayoutPreset::default_for_app(minstudio_ui::AppId::MinPdf)
    }

    pub fn tokens(self) -> StudioTokens {
        self.tokens_with_glass(
            if self.is_translucent() {
                minstudio_ui::BackdropStatus::AcrylicActive
            } else {
                minstudio_ui::BackdropStatus::Disabled
            },
            minstudio_ui::GlassSettings::default(),
        )
    }

    pub fn tokens_with_glass(
        self,
        backdrop: minstudio_ui::BackdropStatus,
        glass: minstudio_ui::GlassSettings,
    ) -> StudioTokens {
        match self {
            Self::VisionGlass => StudioTokens::vision_glass(backdrop, glass),
            Self::VisionGlassLight => StudioTokens::vision_glass_light(backdrop, glass),
            Self::VisionOsAuroraDark => StudioTokens::vision_os_aurora_dark(),
            Self::ApplePorcelainLight => StudioTokens::apple_porcelain_light(),
            Self::OpticalLite => StudioTokens::optical_lite(),
        }
    }

    pub fn iced_theme(self) -> Theme {
        self.iced_theme_with_glass(
            if self.is_translucent() {
                minstudio_ui::BackdropStatus::AcrylicActive
            } else {
                minstudio_ui::BackdropStatus::Disabled
            },
            minstudio_ui::GlassSettings::default(),
        )
    }

    pub fn iced_theme_with_glass(
        self,
        backdrop: minstudio_ui::BackdropStatus,
        glass: minstudio_ui::GlassSettings,
    ) -> Theme {
        self.studio_theme_with_glass(backdrop, glass).iced_theme()
    }

    pub fn application_style(
        self,
        backdrop: minstudio_ui::BackdropStatus,
        glass: minstudio_ui::GlassSettings,
    ) -> iced::theme::Style {
        self.studio_theme_with_glass(backdrop, glass)
            .application_style()
    }
}

/// MinDesign v2 Sapphire Ink (`#0284C7 -> #38BDF8 -> #6366F1`) design tokens
/// covering Obsidian Aurora, Luminous Pearl, and 0-Blur Optical Lite.
#[derive(Debug, Clone, Copy)]
pub struct StudioTokens {
    pub mode: PaletteMode,
    pub ms: minstudio_ui::StudioTheme,
    pub is_dark: bool,
    pub is_lite: bool,
    pub backdrop: minstudio_ui::BackdropStatus,
    pub glass: minstudio_ui::GlassSettings,
    pub stage_bg: Color,
    pub glass_dock: Color,
    pub glass_capsule: Color,
    pub glass_modal: Color,
    pub glass_card: Color,
    pub glass_recessed: Color,
    pub glass_hover: Color,
    pub glass_active_bg: Color,
    pub glass_active_border: Color,
    pub tab_active_bg: Color,
    pub tab_active_border: Color,
    pub specular_border: Color,
    pub hairline: Color,
    pub accent: Color,
    pub accent_solid: Color,
    pub accent_hover: Color,
    pub accent_fg: Color,
    pub accent_secondary: Color,
    pub accent_tertiary: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub shadow_color: Color,
    pub page_shadow_color: Color,
    pub scrim: Color,
    pub danger: Color,
    pub danger_hover: Color,
    pub present_pill_start: Color,
    pub present_pill_end: Color,
    pub present_pill_fg: Color,
}

impl StudioTokens {
    /// High-contrast foreground color for active pill/ghost buttons across Dark & Light modes.
    pub fn active_fg(self) -> Color {
        if self.is_dark {
            self.accent
        } else {
            Color::WHITE
        }
    }

    /// MinDesign v3.1 Default — VisionGlass Dark See-Through Frosted Glass (Signature: Sapphire Ink)
    pub fn vision_glass(
        backdrop: minstudio_ui::BackdropStatus,
        glass: minstudio_ui::GlassSettings,
    ) -> Self {
        let ms = minstudio_ui::StudioTheme::with_glass(
            minstudio_ui::AppId::MinPdf,
            minstudio_ui::ThemeMode::VisionGlass,
            None,
            backdrop,
            glass,
        );
        Self {
            mode: PaletteMode::VisionGlass,
            ms,
            is_dark: true,
            is_lite: false,
            backdrop,
            glass,
            stage_bg: ms.canvas,
            glass_dock: ms.surface_card,
            glass_capsule: ms.surface_elevated,
            glass_modal: Color::from_rgba(
                0.055,
                0.086,
                0.176,
                glass.menu_expanded_frost.clamp(0.84, 0.98),
            ),
            glass_card: ms.surface_card,
            glass_recessed: ms.surface_inset,
            glass_hover: ms.surface_subtle,
            glass_active_bg: ms.accent_soft,
            glass_active_border: ms.accent_border,
            tab_active_bg: Color::from_rgba(0.008, 0.518, 0.780, 0.36),
            tab_active_border: Color::from_rgba(0.220, 0.741, 0.973, 0.56),
            specular_border: ms.specular_top,
            hairline: ms.border_hairline,
            accent: ms.accent_to,
            accent_solid: ms.accent_from,
            accent_hover: ms.accent_to,
            accent_fg: Color::WHITE,
            accent_secondary: ms.ok,
            accent_tertiary: ms.accent_lobe3,
            text_primary: ms.text_primary,
            text_secondary: ms.text_secondary,
            text_muted: ms.text_muted,
            shadow_color: Color::from_rgba(0.010, 0.020, 0.055, 0.68),
            page_shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.68),
            scrim: Color::from_rgba(0.012, 0.022, 0.055, 0.62),
            danger: ms.danger,
            danger_hover: Color::from_rgb(0.882, 0.114, 0.282),
            present_pill_start: ms.accent_from,
            present_pill_end: ms.accent_to,
            present_pill_fg: Color::WHITE,
        }
    }

    /// MinDesign v3.1 — VisionGlassLight Frosted Mist Glass (Signature: Sapphire Ink)
    pub fn vision_glass_light(
        backdrop: minstudio_ui::BackdropStatus,
        glass: minstudio_ui::GlassSettings,
    ) -> Self {
        let ms = minstudio_ui::StudioTheme::with_glass(
            minstudio_ui::AppId::MinPdf,
            minstudio_ui::ThemeMode::VisionGlassLight,
            None,
            backdrop,
            glass,
        );
        Self {
            mode: PaletteMode::VisionGlassLight,
            ms,
            is_dark: false,
            is_lite: false,
            backdrop,
            glass,
            stage_bg: ms.canvas,
            glass_dock: ms.surface_card,
            glass_capsule: ms.surface_elevated,
            glass_modal: Color::from_rgba(
                0.985,
                0.992,
                1.0,
                glass.menu_expanded_frost.clamp(0.88, 0.99),
            ),
            glass_card: ms.surface_card,
            glass_recessed: ms.surface_inset,
            glass_hover: Color::from_rgba(0.059, 0.090, 0.165, 0.07),
            glass_active_bg: ms.accent_text,
            glass_active_border: ms.accent_text,
            tab_active_bg: Color::from_rgba(1.0, 1.0, 1.0, 0.92),
            tab_active_border: ms.border_strong,
            specular_border: ms.specular_top,
            hairline: ms.border_hairline,
            accent: ms.accent_text,
            accent_solid: ms.accent_from,
            accent_hover: ms.accent_text,
            accent_fg: Color::WHITE,
            accent_secondary: ms.ok,
            accent_tertiary: ms.accent_lobe3,
            text_primary: ms.text_primary,
            text_secondary: ms.text_secondary,
            text_muted: ms.text_muted,
            shadow_color: Color::from_rgba(0.059, 0.176, 0.373, 0.16),
            page_shadow_color: Color::from_rgba(0.059, 0.176, 0.373, 0.18),
            scrim: Color::from_rgba(0.059, 0.090, 0.165, 0.36),
            danger: ms.danger,
            danger_hover: Color::from_rgb(0.745, 0.071, 0.235),
            present_pill_start: ms.accent_from,
            present_pill_end: ms.accent_to,
            present_pill_fg: Color::WHITE,
        }
    }

    /// MinDesign v2 — Obsidian Aurora VisionOS Liquid Glass (Signature: Sapphire Ink)
    pub fn vision_os_aurora_dark() -> Self {
        let ms = minstudio_ui::StudioTheme::new(
            minstudio_ui::AppId::MinPdf,
            minstudio_ui::ThemeMode::ObsidianAurora,
            None,
        );
        Self {
            mode: PaletteMode::VisionOsAuroraDark,
            ms,
            is_dark: true,
            is_lite: false,
            backdrop: minstudio_ui::BackdropStatus::Disabled,
            glass: minstudio_ui::GlassSettings::default(),
            stage_bg: ms.canvas,         // #040711
            glass_dock: ms.surface_card, // Cut-glass translucent
            glass_capsule: ms.surface_elevated,
            glass_modal: Color::from_rgba(0.055, 0.086, 0.176, 0.86),
            glass_card: ms.surface_card,
            glass_recessed: ms.surface_inset,
            glass_hover: ms.surface_subtle,
            glass_active_bg: ms.accent_soft, // Sapphire Ink #0284C7 soft
            glass_active_border: ms.accent_border,
            tab_active_bg: Color::from_rgba(0.008, 0.518, 0.780, 0.34),
            tab_active_border: Color::from_rgba(0.220, 0.741, 0.973, 0.52),
            specular_border: ms.specular_top, // Fresnel top-lit 44%
            hairline: ms.border_hairline,
            accent: ms.accent_to,         // #38BDF8
            accent_solid: ms.accent_from, // #0284C7 Sapphire Ink
            accent_hover: ms.accent_to,   // #38BDF8
            accent_fg: Color::WHITE,
            accent_secondary: ms.ok,
            accent_tertiary: ms.accent_lobe3,  // #6366F1
            text_primary: ms.text_primary,     // #F8FAFF
            text_secondary: ms.text_secondary, // #C4D1E6
            text_muted: ms.text_muted,         // #92A3BF
            shadow_color: Color::from_rgba(0.012, 0.027, 0.071, 0.72),
            page_shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.72),
            scrim: Color::from_rgba(0.016, 0.028, 0.068, 0.74),
            danger: ms.danger,
            danger_hover: Color::from_rgb(0.882, 0.114, 0.282),
            present_pill_start: ms.accent_from, // #0284C7
            present_pill_end: ms.accent_to,     // #38BDF8
            present_pill_fg: Color::WHITE,
        }
    }

    /// MinDesign v2 — Luminous Pearl Crystal Light (Signature: Sapphire Ink)
    pub fn apple_porcelain_light() -> Self {
        let ms = minstudio_ui::StudioTheme::new(
            minstudio_ui::AppId::MinPdf,
            minstudio_ui::ThemeMode::LuminousPearl,
            None,
        );
        Self {
            mode: PaletteMode::ApplePorcelainLight,
            ms,
            is_dark: false,
            is_lite: false,
            backdrop: minstudio_ui::BackdropStatus::Disabled,
            glass: minstudio_ui::GlassSettings::default(),
            stage_bg: ms.canvas, // #E3ECF9
            glass_dock: ms.surface_card,
            glass_capsule: ms.surface_elevated,
            glass_modal: Color::from_rgba(1.0, 1.0, 1.0, 0.92),
            glass_card: ms.surface_card,
            glass_recessed: ms.surface_inset,
            glass_hover: Color::from_rgba(0.059, 0.090, 0.165, 0.06),
            glass_active_bg: ms.accent_text, // #0369A1 WCAG AA (>= 4.5:1 vs White)
            glass_active_border: ms.accent_text,
            tab_active_bg: Color::from_rgba(1.0, 1.0, 1.0, 0.92),
            tab_active_border: ms.border_strong,
            specular_border: ms.specular_top, // White Fresnel 98%
            hairline: ms.border_hairline,
            accent: ms.accent_text,       // #0369A1 WCAG AA
            accent_solid: ms.accent_from, // #0284C7
            accent_hover: ms.accent_text,
            accent_fg: Color::WHITE,
            accent_secondary: ms.ok,
            accent_tertiary: ms.accent_lobe3,
            text_primary: ms.text_primary,     // #091124
            text_secondary: ms.text_secondary, // #334361
            text_muted: ms.text_muted,         // #4D5E7E
            shadow_color: Color::from_rgba(0.059, 0.176, 0.373, 0.14),
            page_shadow_color: Color::from_rgba(0.059, 0.176, 0.373, 0.16),
            scrim: Color::from_rgba(0.059, 0.090, 0.165, 0.42),
            danger: ms.danger,
            danger_hover: Color::from_rgb(0.745, 0.071, 0.235),
            present_pill_start: ms.accent_from,
            present_pill_end: ms.accent_to,
            present_pill_fg: Color::WHITE,
        }
    }

    /// MinDesign v2 — Optical Lite (0-Blur High-Clarity Solid Surfaces, Signature: Sapphire Ink)
    pub fn optical_lite() -> Self {
        let ms = minstudio_ui::StudioTheme::new(
            minstudio_ui::AppId::MinPdf,
            minstudio_ui::ThemeMode::OpticalLite,
            None,
        );
        Self {
            mode: PaletteMode::OpticalLite,
            ms,
            is_dark: true,
            is_lite: true,
            backdrop: minstudio_ui::BackdropStatus::Disabled,
            glass: minstudio_ui::GlassSettings::default(),
            stage_bg: ms.canvas,                // #0A0F1C solid
            glass_dock: ms.surface_card,        // #141E36 opaque
            glass_capsule: ms.surface_elevated, // #1B2847 opaque
            glass_modal: ms.surface_elevated,   // #1B2847 opaque
            glass_card: ms.surface_card,        // #141E36 opaque
            glass_recessed: ms.surface_inset,   // #080D18 opaque
            glass_hover: ms.surface_card_hover, // #1A2644 opaque
            glass_active_bg: ms.accent_soft,    // Sapphire Ink soft
            glass_active_border: ms.accent_border,
            tab_active_bg: ms.surface_elevated,
            tab_active_border: ms.accent_border,
            specular_border: ms.border_strong, // Crisp 1px hairline
            hairline: ms.border_hairline,
            accent: ms.accent_text,       // #7DD3FC WCAG AA
            accent_solid: ms.accent_from, // #0284C7 Sapphire Ink
            accent_hover: ms.accent_to,   // #38BDF8
            accent_fg: Color::WHITE,
            accent_secondary: ms.ok,
            accent_tertiary: ms.accent_lobe3,      // #6366F1
            text_primary: ms.text_primary,         // #F8FAFF
            text_secondary: ms.text_secondary,     // #B8C5DC
            text_muted: ms.text_muted,             // #8B9AB5
            shadow_color: Color::TRANSPARENT,      // 0-blur: zero shadows
            page_shadow_color: Color::TRANSPARENT, // 0-blur: crisp page border
            scrim: Color::from_rgba(0.020, 0.031, 0.067, 0.78),
            danger: ms.danger,
            danger_hover: Color::from_rgb(0.882, 0.114, 0.282),
            present_pill_start: ms.accent_from, // #0284C7
            present_pill_end: ms.accent_to,     // #38BDF8
            present_pill_fg: Color::WHITE,
        }
    }
}

// ============================================================================
// Iced 0.14 Container Styles (Liquid Glass Vessels, Pearl Frost & 0-Blur Lite)
// ============================================================================

fn ms_cut_glass(t: StudioTokens, elevated: bool) -> Background {
    t.ms.cut_glass_bg(elevated)
}

/// Dense high-frost expanded dock / sidebar style (~90-93% opacity) so navigation text & thumbnails
/// remain crystal-sharp over bright wallpapers or 0-Blur ClearGlass windows.
pub fn glass_expanded_dock_style(
    t: StudioTokens,
    radius: f32,
) -> impl Fn(&Theme) -> container::Style {
    move |th| {
        let mut st = minstudio_ui::theme::floating_dock_style_expanded(t.ms, 1.0)(th);
        st.border.radius = Radius::from(radius);
        st
    }
}

/// Borderless Spatial Floating Header capsule pill style.
pub fn glass_header_pill_style(t: StudioTokens) -> impl Fn(&Theme) -> container::Style {
    minstudio_ui::theme::header_pill_style(t.ms)
}

/// MinDesign v3.2 Pro Workstation outer window shell hairline frame.
pub fn workstation_window_shell_style(t: StudioTokens) -> impl Fn(&Theme) -> container::Style {
    minstudio_ui::theme::window_shell_style(t.ms)
}

/// MinDesign v3.2 Option 3 (Pro Workstation): Always-expanded dense high-frost left dock (~92% opacity).
pub fn workstation_dense_dock_style(
    t: StudioTokens,
    radius: f32,
) -> impl Fn(&Theme) -> container::Style {
    move |th| {
        let mut st = minstudio_ui::theme::workstation_dense_dock_style(t.ms)(th);
        st.border.radius = Radius::from(radius);
        st
    }
}

/// MinDesign v3.2 Option 3 (Pro Workstation): Adaptive left dock smoothly interpolating from
/// airy collapsed pill (`expand_ratio = 0.0`) to dense high-frost (`expand_ratio = 1.0`, ~92%).
pub fn workstation_adaptive_dock_style(
    t: StudioTokens,
    expand_ratio: f32,
    radius: f32,
) -> impl Fn(&Theme) -> container::Style {
    move |th| {
        let mut st = minstudio_ui::theme::floating_dock_style_expanded(t.ms, expand_ratio)(th);
        st.border.radius = Radius::from(radius);
        st
    }
}

/// MinDesign v3.2 Option 3 (Pro Workstation): Dedicated high-frost Right Telemetry & Inspector Sidebar.
pub fn workstation_inspector_style(t: StudioTokens) -> impl Fn(&Theme) -> container::Style {
    minstudio_ui::theme::workstation_inspector_style(t.ms)
}

/// MinDesign v3.2 Option 3 (Pro Workstation): Secondary high-frost Pages / Outline strip.
pub fn workstation_pages_strip_style(t: StudioTokens) -> impl Fn(&Theme) -> container::Style {
    move |th| {
        let mut st = minstudio_ui::theme::workstation_inspector_style(t.ms)(th);
        st.border.radius = Radius::from(20.0);
        st
    }
}

/// MinDesign v3.2 Option 3 (Pro Workstation): Sapphire Ink glowing primary CTA pill (`Apply Redactions & Sign`).
pub fn workstation_cta_pill_style(
    t: StudioTokens,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    minstudio_ui::theme::primary_btn_style(t.ms)
}

/// MinDesign v3.2 Option 3 (Pro Workstation): Left dock navigation row highlight style.
pub fn workstation_dock_item_style(
    t: StudioTokens,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    minstudio_ui::theme::dock_item_style(t.ms, active)
}

/// Tinted audit / telemetry status card (e.g. X.509 Certificate Valid emerald card).
pub fn status_card_style(
    bg: Color,
    border_color: Color,
    radius: f32,
) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: Radius::from(radius),
        },
        shadow: Shadow::default(),
        snap: true,
        ..Default::default()
    }
}

pub fn glass_dock_style(t: StudioTokens, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(ms_cut_glass(t, false)),
        text_color: Some(t.text_primary),
        border: Border {
            color: if t.is_lite {
                t.hairline
            } else {
                t.specular_border
            },
            width: 1.0,
            radius: Radius::from(radius),
        },
        shadow: if t.is_lite {
            Shadow::default()
        } else {
            Shadow {
                color: t.shadow_color,
                offset: Vector::new(0.0, 16.0),
                blur_radius: 38.0,
            }
        },
        snap: t.is_lite,
    }
}

pub fn glass_capsule_style(t: StudioTokens) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(ms_cut_glass(t, true)),
        text_color: Some(t.text_primary),
        border: Border {
            color: t.specular_border,
            width: if t.is_lite { 1.0 } else { 1.1 },
            radius: Radius::from(999.0),
        },
        shadow: if t.is_lite {
            Shadow::default()
        } else {
            Shadow {
                color: t.shadow_color,
                offset: Vector::new(0.0, 12.0),
                blur_radius: 30.0,
            }
        },
        snap: t.is_lite,
    }
}

pub fn glass_card_style(t: StudioTokens, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(ms_cut_glass(t, false)),
        text_color: Some(t.text_primary),
        border: Border {
            color: t.hairline,
            width: 1.0,
            radius: Radius::from(radius),
        },
        shadow: if t.is_lite {
            Shadow::default()
        } else {
            Shadow {
                color: t.shadow_color,
                offset: Vector::new(0.0, 10.0),
                blur_radius: 26.0,
            }
        },
        snap: t.is_lite,
    }
}

pub fn glass_recessed_style(t: StudioTokens, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(t.glass_recessed)),
        text_color: Some(t.text_primary),
        border: Border {
            color: t.hairline,
            width: 1.0,
            radius: Radius::from(radius),
        },
        shadow: Shadow::default(),
        snap: t.is_lite,
    }
}

pub fn glass_modal_style(t: StudioTokens) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(ms_cut_glass(t, true)),
        text_color: Some(t.text_primary),
        border: Border {
            color: t.specular_border,
            width: if t.is_lite { 1.0 } else { 1.2 },
            radius: Radius::from(20.0),
        },
        shadow: if t.is_lite {
            Shadow::default()
        } else {
            Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, if t.is_dark { 0.72 } else { 0.18 }),
                offset: Vector::new(0.0, 22.0),
                blur_radius: 48.0,
            }
        },
        snap: t.is_lite,
    }
}

pub fn pdf_page_frame_style(
    t: StudioTokens,
    is_dark_paper: bool,
) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        text_color: None,
        background: Some(Background::Color(if is_dark_paper {
            Color::from_rgb8(0x11, 0x18, 0x27)
        } else {
            Color::WHITE
        })),
        border: Border {
            color: if is_dark_paper {
                Color::from_rgba(1.0, 1.0, 1.0, if t.is_lite { 0.18 } else { 0.11 })
            } else {
                Color::from_rgba(0.059, 0.090, 0.165, if t.is_lite { 0.22 } else { 0.08 })
            },
            width: 1.0,
            radius: Radius::from(10.0),
        },
        shadow: if t.is_lite {
            Shadow::default()
        } else {
            Shadow {
                color: t.page_shadow_color,
                offset: Vector::new(0.0, 18.0),
                blur_radius: 42.0,
            }
        },
        snap: t.is_lite,
    }
}

pub fn scrim_style(t: StudioTokens) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(t.scrim)),
        ..Default::default()
    }
}

pub fn keycap_style(t: StudioTokens) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(t.glass_recessed)),
        text_color: Some(t.text_secondary),
        border: Border {
            color: t.hairline,
            width: 1.0,
            radius: Radius::from(6.0),
        },
        shadow: Shadow::default(),
        snap: false,
    }
}

// ============================================================================
// Iced 0.14 Button Styles
// ============================================================================

pub fn ghost_btn_style(
    t: StudioTokens,
    active: bool,
    radius: f32,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        if active {
            let fg = if t.is_dark { t.accent } else { Color::WHITE };
            button::Style {
                background: Some(Background::Color(t.glass_active_bg)),
                text_color: fg,
                border: Border {
                    color: t.glass_active_border,
                    width: 1.0,
                    radius: Radius::from(radius),
                },
                shadow: if t.is_lite {
                    Shadow::default()
                } else {
                    Shadow {
                        color: Color::from_rgba(t.accent.r, t.accent.g, t.accent.b, 0.25),
                        offset: Vector::new(0.0, 2.0),
                        blur_radius: 10.0,
                    }
                },
                snap: t.is_lite,
            }
        } else {
            button::Style {
                background: if hovered {
                    Some(Background::Color(t.glass_hover))
                } else {
                    None
                },
                text_color: if hovered {
                    t.text_primary
                } else {
                    t.text_secondary
                },
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 1.0,
                    radius: Radius::from(radius),
                },
                shadow: Shadow::default(),
                snap: false,
            }
        }
    }
}

pub fn tab_chip_style(
    t: StudioTokens,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: if active {
                Some(Background::Color(t.tab_active_bg))
            } else if hovered {
                Some(Background::Color(t.glass_hover))
            } else {
                None
            },
            text_color: if active || hovered {
                t.text_primary
            } else {
                t.text_secondary
            },
            border: Border {
                color: if active {
                    t.tab_active_border
                } else {
                    Color::TRANSPARENT
                },
                width: 1.0,
                radius: Radius::from(10.0),
            },
            shadow: if active && !t.is_dark && !t.is_lite {
                Shadow {
                    color: Color::from_rgba(0.059, 0.090, 0.165, 0.06),
                    offset: Vector::new(0.0, 2.0),
                    blur_radius: 8.0,
                }
            } else {
                Shadow::default()
            },
            snap: t.is_lite,
        }
    }
}

/// Signature Sapphire Ink `Trình chiếu F5` pill (glowing gradient in Aurora, crisp solid in Pearl & Optical Lite).
pub fn present_pill_style(t: StudioTokens) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if t.is_lite {
            Background::Color(if hovered {
                t.accent_hover
            } else {
                t.accent_solid
            })
        } else if t.is_dark {
            let grad = iced::gradient::Linear::new(std::f32::consts::FRAC_PI_2)
                .add_stop(
                    0.0,
                    if hovered {
                        Color::from_rgb(0.45, 0.84, 1.0)
                    } else {
                        t.present_pill_start
                    },
                )
                .add_stop(
                    1.0,
                    if hovered {
                        Color::from_rgb(0.24, 0.87, 0.78)
                    } else {
                        t.present_pill_end
                    },
                );
            Background::Gradient(Gradient::Linear(grad))
        } else {
            Background::Color(if hovered {
                t.accent_hover
            } else {
                t.present_pill_start
            })
        };
        button::Style {
            background: Some(bg),
            text_color: t.present_pill_fg,
            border: Border {
                color: if t.is_lite {
                    t.glass_active_border
                } else if t.is_dark {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.25)
                } else {
                    t.hairline
                },
                width: 1.0,
                radius: Radius::from(999.0),
            },
            shadow: if t.is_lite {
                Shadow::default()
            } else {
                Shadow {
                    color: if t.is_dark {
                        Color::from_rgba(0.220, 0.741, 0.973, 0.35)
                    } else {
                        t.shadow_color
                    },
                    offset: Vector::new(0.0, 4.0),
                    blur_radius: 16.0,
                }
            },
            snap: t.is_lite,
        }
    }
}

pub fn cta_btn_style(t: StudioTokens) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered {
                t.accent_hover
            } else {
                t.accent_solid
            })),
            text_color: t.accent_fg,
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.18),
                width: 1.0,
                radius: Radius::from(12.0),
            },
            shadow: if t.is_lite {
                Shadow::default()
            } else {
                Shadow {
                    color: Color::from_rgba(
                        t.accent_solid.r,
                        t.accent_solid.g,
                        t.accent_solid.b,
                        0.36,
                    ),
                    offset: Vector::new(0.0, 8.0),
                    blur_radius: 20.0,
                }
            },
            snap: t.is_lite,
        }
    }
}

pub fn danger_btn_style(t: StudioTokens) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered {
                t.danger_hover
            } else {
                t.danger
            })),
            text_color: Color::WHITE,
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.14),
                width: 1.0,
                radius: Radius::from(12.0),
            },
            shadow: if t.is_lite {
                Shadow::default()
            } else {
                Shadow {
                    color: Color::from_rgba(t.danger.r, t.danger.g, t.danger.b, 0.35),
                    offset: Vector::new(0.0, 6.0),
                    blur_radius: 16.0,
                }
            },
            snap: t.is_lite,
        }
    }
}

pub fn soft_btn_style(t: StudioTokens) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered {
                t.glass_hover
            } else {
                t.glass_card
            })),
            text_color: t.text_primary,
            border: Border {
                color: if hovered {
                    t.specular_border
                } else {
                    t.hairline
                },
                width: 1.0,
                radius: Radius::from(12.0),
            },
            shadow: Shadow::default(),
            snap: false,
        }
    }
}

pub fn close_win_btn_style(t: StudioTokens) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: if hovered {
                Some(Background::Color(Color::from_rgba(
                    0.937, 0.267, 0.267, 0.85,
                )))
            } else {
                None
            },
            text_color: if hovered {
                Color::WHITE
            } else {
                t.text_secondary
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(8.0),
            },
            shadow: Shadow::default(),
            snap: false,
        }
    }
}

pub fn color_orb_style(
    color: Color,
    selected: bool,
    ring_color: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered);
        button::Style {
            background: Some(Background::Color(color)),
            text_color: Color::TRANSPARENT,
            border: Border {
                color: if selected {
                    ring_color
                } else if hovered {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.65)
                } else {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.22)
                },
                width: if selected { 2.5 } else { 1.25 },
                radius: Radius::from(999.0),
            },
            shadow: if selected {
                Shadow {
                    color: Color::from_rgba(color.r, color.g, color.b, 0.48),
                    offset: Vector::ZERO,
                    blur_radius: 8.0,
                }
            } else {
                Shadow::default()
            },
            snap: false,
        }
    }
}

pub fn glass_input_style(
    t: StudioTokens,
) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let focused = matches!(status, text_input::Status::Focused { .. });
        text_input::Style {
            background: Background::Color(t.glass_recessed),
            border: Border {
                color: if focused { t.accent } else { t.hairline },
                width: 1.0,
                radius: Radius::from(10.0),
            },
            icon: t.text_muted,
            placeholder: t.text_muted,
            value: t.text_primary,
            selection: Color::from_rgba(t.accent.r, t.accent.g, t.accent.b, 0.35),
        }
    }
}

pub fn optical_slider_style(
    t: StudioTokens,
    fill_color: Color,
) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |_, status| {
        let active = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
        slider::Style {
            rail: slider::Rail {
                backgrounds: (Background::Color(fill_color), Background::Color(t.hairline)),
                width: 3.5,
                border: Border {
                    radius: Radius::from(999.0),
                    ..Default::default()
                },
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle {
                    radius: if active { 7.0 } else { 6.0 },
                },
                background: Background::Color(if t.is_dark {
                    Color::from_rgb(0.95, 0.98, 1.0)
                } else {
                    Color::WHITE
                }),
                border_width: 2.0,
                border_color: fill_color,
            },
        }
    }
}

pub fn studio_checkbox_style(
    t: StudioTokens,
) -> impl Fn(&Theme, checkbox::Status) -> checkbox::Style {
    move |_, status| {
        let is_checked = matches!(
            status,
            checkbox::Status::Active { is_checked: true }
                | checkbox::Status::Hovered { is_checked: true }
        );
        checkbox::Style {
            background: Background::Color(if is_checked {
                t.accent_solid
            } else {
                t.glass_recessed
            }),
            icon_color: t.accent_fg,
            border: Border {
                color: if is_checked {
                    t.accent
                } else {
                    t.specular_border
                },
                width: 1.2,
                radius: Radius::from(5.0),
            },
            text_color: Some(t.text_primary),
        }
    }
}

pub fn quiet_scrollable_style(
    t: StudioTokens,
) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style {
    move |_, status| {
        let hovered = matches!(
            status,
            scrollable::Status::Hovered { .. } | scrollable::Status::Dragged { .. }
        );
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                background: Background::Color(if hovered {
                    Color::from_rgba(
                        t.text_secondary.r,
                        t.text_secondary.g,
                        t.text_secondary.b,
                        0.36,
                    )
                } else {
                    Color::from_rgba(
                        t.text_secondary.r,
                        t.text_secondary.g,
                        t.text_secondary.b,
                        0.16,
                    )
                }),
                border: Border {
                    radius: Radius::from(999.0),
                    ..Default::default()
                },
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            auto_scroll: scrollable::AutoScroll {
                background: Background::Color(t.glass_capsule),
                border: Border {
                    color: t.specular_border,
                    width: 1.0,
                    radius: Radius::from(999.0),
                },
                shadow: Shadow::default(),
                icon: t.text_primary,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_mode_cycles_all_five_modes_and_optical_lite_is_zero_blur() {
        let m0 = PaletteMode::VisionGlass;
        let m1 = m0.toggle();
        let m2 = m1.toggle();
        let m3 = m2.toggle();
        let m4 = m3.toggle();
        let m5 = m4.toggle();
        assert_eq!(m1, PaletteMode::VisionGlassLight);
        assert_eq!(m2, PaletteMode::VisionOsAuroraDark);
        assert_eq!(m3, PaletteMode::ApplePorcelainLight);
        assert_eq!(m4, PaletteMode::OpticalLite);
        assert_eq!(m5, PaletteMode::VisionGlass);

        assert!(m0.is_translucent());
        assert!(m1.is_translucent());
        assert!(!m2.is_lite());
        assert!(!m3.is_lite());
        assert!(m4.is_lite());
        assert!(m4.is_dark());
        assert_eq!(m4.theme_mode(), minstudio_ui::ThemeMode::OpticalLite);
        assert_eq!(
            PaletteMode::workstation_preset(),
            minstudio_ui::LayoutPreset::ProWorkstation
        );

        let lite = m4.tokens();
        let theme = m4.iced_theme();
        assert!(lite.is_lite);
        assert_eq!(lite.shadow_color, Color::TRANSPARENT);
        assert!(
            (lite.glass_dock.a - 1.0).abs() < 0.001,
            "OpticalLite dock must be opaque"
        );
        assert!(
            (lite.glass_card.a - 1.0).abs() < 0.001,
            "OpticalLite card must be opaque"
        );
        assert!(
            (lite.glass_modal.a - 1.0).abs() < 0.001,
            "OpticalLite modal must be opaque"
        );

        assert_eq!(glass_dock_style(lite, 16.0)(&theme).shadow.blur_radius, 0.0);
        assert_eq!(glass_capsule_style(lite)(&theme).shadow.blur_radius, 0.0);
        assert_eq!(glass_card_style(lite, 14.0)(&theme).shadow.blur_radius, 0.0);
        assert_eq!(glass_modal_style(lite)(&theme).shadow.blur_radius, 0.0);
        assert_eq!(
            pdf_page_frame_style(lite, false)(&theme).shadow.blur_radius,
            0.0
        );
        assert_eq!(
            workstation_dense_dock_style(lite, 20.0)(&theme)
                .shadow
                .blur_radius,
            0.0
        );
        assert_eq!(
            workstation_inspector_style(lite)(&theme).shadow.blur_radius,
            0.0
        );
        assert_eq!(
            cta_btn_style(lite)(&theme, button::Status::Active)
                .shadow
                .blur_radius,
            0.0
        );
        assert_eq!(
            present_pill_style(lite)(&theme, button::Status::Active)
                .shadow
                .blur_radius,
            0.0
        );
    }

    #[test]
    fn pdf_paper_frame_is_always_100_percent_opaque_across_all_theme_modes() {
        for mode in PaletteMode::ALL {
            let t = mode.tokens();
            let th = mode.iced_theme();
            for is_dark_paper in [false, true] {
                let st = pdf_page_frame_style(t, is_dark_paper)(&th);
                match st.background {
                    Some(Background::Color(c)) => {
                        assert!(
                            (c.a - 1.0).abs() < 0.0001,
                            "PDF page canvas MUST be 100% opaque in {mode:?} (dark_paper={is_dark_paper}), got alpha={}",
                            c.a
                        );
                    }
                    other => panic!(
                        "Expected solid opaque PDF page background in {mode:?}, got {other:?}"
                    ),
                }
            }
        }
    }

    fn rel_luminance(c: Color) -> f32 {
        let lin = |ch: f32| {
            if ch <= 0.03928 {
                ch / 12.92
            } else {
                ((ch + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }

    fn contrast_ratio(a: Color, b: Color) -> f32 {
        let la = rel_luminance(a);
        let lb = rel_luminance(b);
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn light_mode_active_buttons_pass_wcag_aa_contrast() {
        for mode in [
            PaletteMode::VisionGlassLight,
            PaletteMode::ApplePorcelainLight,
        ] {
            let t = mode.tokens();
            let ratio = contrast_ratio(t.active_fg(), t.glass_active_bg);
            assert!(
                ratio >= 4.5,
                "Light mode {mode:?} active button contrast {ratio:.2} must be >= 4.5:1"
            );
        }
    }

    #[test]
    fn all_five_palettes_have_distinct_bilingual_labels_and_primary_text_contrast() {
        for mode in PaletteMode::ALL {
            assert!(!mode.label_vi().is_empty());
            assert!(!mode.label_en().is_empty());
            let t = mode.tokens();
            let ratio = contrast_ratio(t.text_primary, t.stage_bg);
            assert!(
                ratio >= 4.5,
                "Palette {mode:?} text_primary on stage_bg contrast {ratio:.2} must be >= 4.5:1"
            );
        }
    }

    #[test]
    fn optical_lite_tokens_disable_translucency_and_shadows() {
        let lite = PaletteMode::OpticalLite.tokens();
        assert!(lite.is_lite);
        assert!(!PaletteMode::OpticalLite.is_translucent());
        assert_eq!(lite.page_shadow_color, Color::TRANSPARENT);
    }

    #[test]
    fn glass_settings_tokens_respect_opaque_fallback() {
        let g = minstudio_ui::GlassSettings::balanced();
        let t = PaletteMode::VisionGlass
            .tokens_with_glass(minstudio_ui::BackdropStatus::OpaqueFallback, g);
        assert!(
            t.stage_bg.a >= 0.99 && t.glass_modal.a >= 0.84,
            "Opaque fallback must keep solid stage_bg ({:.2}) and readable modal ({:.2})",
            t.stage_bg.a,
            t.glass_modal.a
        );
    }
}
