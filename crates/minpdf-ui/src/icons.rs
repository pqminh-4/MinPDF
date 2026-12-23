use iced::widget::svg;
use iced::{Color, Element, Length};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconKind {
    // Core Studio Tools
    Pointer,
    Hand,
    Highlighter,
    Underline,
    Strikethrough,
    PenLine,
    TypeBox,
    Square,
    ArrowUpRight,
    StickyNote,
    Stamp,
    Eraser,
    Crop,

    // Top Chrome & Window Controls
    Undo,
    Redo,
    Save,
    Search,
    Sparkles,
    Play,
    Sun,
    Moon,
    SunMoon,
    Keyboard,
    Plus,
    Minus,
    Close,
    Minimize,
    Maximize,
    Settings,

    // Docks, Navigation & Organization
    LayoutGrid,
    Bookmark,
    AnnotationsList,
    PanelLeft,
    PanelRight,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    RotateCcw,
    RotateCw,
    Trash,
    FilePlus,
    Layers,
    Upload,
    Download,
    Copy,
    FolderOpen,
    Check,
    CheckCircle,
    ShieldCheck,
    Cpu,
    Zap,
    AlertTriangle,
    ExternalLink,
    RefreshCw,
    User,
    Users,
    Sliders,
    Crosshair,
    ScreenDark,
    FileText,
    EyeOff,
    Pin,
}

impl IconKind {
    pub const ALL: &'static [IconKind] = &[
        Self::Pointer,
        Self::Hand,
        Self::Highlighter,
        Self::Underline,
        Self::Strikethrough,
        Self::PenLine,
        Self::TypeBox,
        Self::Square,
        Self::ArrowUpRight,
        Self::StickyNote,
        Self::Stamp,
        Self::Eraser,
        Self::Crop,
        Self::Undo,
        Self::Redo,
        Self::Save,
        Self::Search,
        Self::Sparkles,
        Self::Play,
        Self::Sun,
        Self::Moon,
        Self::SunMoon,
        Self::Keyboard,
        Self::Plus,
        Self::Minus,
        Self::Close,
        Self::Minimize,
        Self::Maximize,
        Self::Settings,
        Self::LayoutGrid,
        Self::Bookmark,
        Self::AnnotationsList,
        Self::PanelLeft,
        Self::PanelRight,
        Self::ChevronLeft,
        Self::ChevronRight,
        Self::ChevronDown,
        Self::ChevronUp,
        Self::RotateCcw,
        Self::RotateCw,
        Self::Trash,
        Self::FilePlus,
        Self::Layers,
        Self::Upload,
        Self::Download,
        Self::Copy,
        Self::FolderOpen,
        Self::Check,
        Self::CheckCircle,
        Self::ShieldCheck,
        Self::Cpu,
        Self::Zap,
        Self::AlertTriangle,
        Self::ExternalLink,
        Self::RefreshCw,
        Self::User,
        Self::Users,
        Self::Sliders,
        Self::Crosshair,
        Self::ScreenDark,
        Self::FileText,
        Self::EyeOff,
        Self::Pin,
    ];

    /// Clean 24x24 Lucide / Apple SF Symbols 1.65px open-stroke SVG markup.
    pub fn svg_markup(self) -> String {
        let paths: &[&str] = match self {
            Self::Pointer => &["M5 3.5L18.8 11.4L12.6 13.1L9.8 19.3Z"],
            Self::Hand => &[
                "M18 11V6.5a1.5 1.5 0 0 0-3 0V10",
                "M15 10V4.5a1.5 1.5 0 0 0-3 0V10",
                "M12 10V5.5a1.5 1.5 0 0 0-3 0V12.5",
                "M18 9.5a1.5 1.5 0 0 1 3 0V14a7 7 0 0 1-7 7h-2.5c-2.3 0-3.9-.9-5.2-2.3L3.4 15.6a1.6 1.6 0 0 1 2.3-2.2L9 15.2",
            ],
            Self::Highlighter => &[
                "M9 11L4 16v4h6l4.5-4.5",
                "M20.5 11.5l-4 4a1.5 1.5 0 0 1-2.1 0L9.5 10.6a1.5 1.5 0 0 1 0-2.1l4-4",
                "M3 20h18",
            ],
            Self::Underline => &["M6.5 4v6.5a5.5 5.5 0 0 0 11 0V4", "M4.5 20h15"],
            Self::Strikethrough => &[
                "M16 4H9.5a3.5 3.5 0 0 0 0 7h5a3.5 3.5 0 0 1 0 7H6",
                "M4 12h16",
            ],
            Self::PenLine => &[
                "M12 20h8.5",
                "M16.4 3.6a2.1 2.1 0 0 1 3 3L7.6 18.4l-4.1 1.1 1.1-4.1Z",
            ],
            Self::TypeBox => &[
                "M4 6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2Z",
                "M8.5 9h7",
                "M12 9v7",
            ],
            Self::Square => &[
                "M3.5 6A2.5 2.5 0 0 1 6 3.5h12A2.5 2.5 0 0 1 20.5 6v12a2.5 2.5 0 0 1-2.5 2.5H6A2.5 2.5 0 0 1 3.5 18Z",
            ],
            Self::ArrowUpRight => &["M6.5 17.5L17.5 6.5", "M8.5 6.5h9v9"],
            Self::StickyNote => &[
                "M15.5 3.5h-10a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h13a2 2 0 0 0 2-2v-10Z",
                "M15 3.5V8a1 1 0 0 0 1 1h4.5",
            ],
            Self::Stamp => &[
                "M4.5 21h15",
                "M4.5 17.5v-2a2 2 0 0 1 2-2h11a2 2 0 0 1 2 2v2Z",
                "M10 13.5v-4c0-1.5-1-2.1-1-3.7a3 3 0 0 1 6 0c0 1.6-1 2.2-1 3.7v4",
            ],
            Self::Eraser => &[
                "M7.5 20.5l-4.2-4.2a2.2 2.2 0 0 1 0-3.1l9.4-9.4a2.2 2.2 0 0 1 3.1 0l4.9 4.9a2.2 2.2 0 0 1 0 3.1L12 20.5Z",
                "M12 20.5h9",
                "M6.2 10.5l7.6 7.6",
            ],
            Self::Crop => &[
                "M6.5 2.5V16a1.5 1.5 0 0 0 1.5 1.5h13.5",
                "M17.5 21.5V8a1.5 1.5 0 0 0-1.5-1.5H2.5",
            ],
            Self::Undo => &[
                "M4 7.5v5h5",
                "M20 17.5A8.5 8.5 0 0 0 11.5 9c-3.1 0-5.8 1.5-7.3 3.5",
            ],
            Self::Redo => &[
                "M20 7.5v5h-5",
                "M4 17.5A8.5 8.5 0 0 1 12.5 9c3.1 0 5.8 1.5 7.3 3.5",
            ],
            Self::Save => &[
                "M5 3.5h11l4.5 4.5v11a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 19V5A1.5 1.5 0 0 1 5 3.5Z",
                "M7.5 20.5v-7h9v7",
                "M7.5 3.5V8h7",
            ],
            Self::Search => &["M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 1 0 0-13Z", "M15.4 15.4l5.1 5.1"],
            Self::Sparkles => &[
                "M11 3l1.9 5.6 5.6 1.9-5.6 1.9L11 18l-1.9-5.6L3.5 10.5l5.6-1.9Z",
                "M18.5 15.5l.8 2.2 2.2.8-2.2.8-.8 2.2-.8-2.2-2.2-.8 2.2-.8Z",
            ],
            Self::Play => &["M6.5 4.5l13 7.5-13 7.5Z"],
            Self::Sun => &[
                "M12 8a4 4 0 1 0 0 8 4 4 0 1 0 0-8Z",
                "M12 2.5v2",
                "M12 19.5v2",
                "M4.9 4.9l1.4 1.4",
                "M17.7 17.7l1.4 1.4",
                "M2.5 12h2",
                "M19.5 12h2",
                "M4.9 19.1l1.4-1.4",
                "M17.7 6.3l1.4-1.4",
            ],
            Self::Moon => &["M19.5 14.5A7.8 7.8 0 1 1 9.5 4.5a6.2 6.2 0 0 0 10 10Z"],
            Self::SunMoon => &[
                "M12 8a2.8 2.8 0 0 0 4 4 4 4 0 1 1-4-4Z",
                "M12 2.5v2",
                "M12 19.5v2",
                "M4.9 4.9l1.4 1.4",
                "M17.7 17.7l1.4 1.4",
                "M2.5 12h2",
                "M19.5 12h2",
            ],
            Self::Keyboard => &[
                "M3 6.5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z",
                "M7 9.5h.2",
                "M11 9.5h.2",
                "M15 9.5h.2",
                "M8.5 15.5h7",
            ],
            Self::Plus => &["M12 5v14", "M5 12h14"],
            Self::Minus => &["M5 11.4h14v1.2H5Z"],
            Self::Close => &["M6 6l12 12", "M18 6L6 18"],
            Self::Minimize => &["M5 11.4h14v1.2H5Z"],
            Self::Maximize => &["M5.5 5.5h13v13h-13Z"],
            Self::Settings => &[
                "M12 9a3 3 0 1 0 0 6 3 3 0 1 0 0-6Z",
                "M12 3v2.5",
                "M12 18.5V21",
                "M3 12h2.5",
                "M18.5 12H21",
                "M5.6 5.6l1.8 1.8",
                "M16.6 16.6l1.8 1.8",
                "M18.4 5.6l-1.8 1.8",
                "M7.4 16.6l-1.8 1.8",
            ],
            Self::LayoutGrid => &[
                "M4 5a1 1 0 0 1 1-1h4.5a1 1 0 0 1 1 1v4.5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1Z",
                "M13.5 5a1 1 0 0 1 1-1H19a1 1 0 0 1 1 1v4.5a1 1 0 0 1-1 1h-4.5a1 1 0 0 1-1-1Z",
                "M4 14.5a1 1 0 0 1 1-1h4.5a1 1 0 0 1 1 1V19a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1Z",
                "M13.5 14.5a1 1 0 0 1 1-1H19a1 1 0 0 1 1 1V19a1 1 0 0 1-1 1h-4.5a1 1 0 0 1-1-1Z",
            ],
            Self::Bookmark => &["M6 4a1.5 1.5 0 0 1 1.5-1.5h9A1.5 1.5 0 0 1 18 4v17l-6-4-6 4Z"],
            Self::AnnotationsList => &[
                "M4 6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v8.5a2 2 0 0 1-2 2H9l-4.5 4v-4A1 1 0 0 1 4 15.5Z",
                "M8 9h8",
                "M8 12.5h5",
            ],
            Self::PanelLeft => &[
                "M3.5 5.5a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2v13a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z",
                "M9 3.5v17",
            ],
            Self::PanelRight => &[
                "M3.5 5.5a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2v13a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z",
                "M15 3.5v17",
            ],
            Self::ChevronLeft => &["M15 5.5L8.5 12 15 18.5"],
            Self::ChevronRight => &["M9 5.5L15.5 12 9 18.5"],
            Self::ChevronDown => &["M6 9l6 6 6-6"],
            Self::ChevronUp => &["M6 15l6-6 6 6"],
            Self::RotateCcw => &["M3.5 12a8.5 8.5 0 1 0 3-6.5l-3 3", "M3.5 3.5v5h5"],
            Self::RotateCw => &["M20.5 12a8.5 8.5 0 1 1-3-6.5l3 3", "M20.5 3.5v5h-5"],
            Self::Trash => &[
                "M4 6.5h16",
                "M9 6.5v-2a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2",
                "M6 6.5l1 12.7a1.5 1.5 0 0 0 1.5 1.3h7a1.5 1.5 0 0 0 1.5-1.3l1-12.7",
                "M10 10.5v6",
                "M14 10.5v6",
            ],
            Self::FilePlus => &[
                "M14.5 3h-8a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2V8Z",
                "M14 3v5h5.5",
                "M12 11.5v6",
                "M9 14.5h6",
            ],
            Self::Layers => &[
                "M12 3L2.5 8 12 13l9.5-5Z",
                "M2.5 12.5L12 17.5l9.5-5",
                "M2.5 16.8L12 21.5l9.5-4.7",
            ],
            Self::Upload => &[
                "M12 15.5V4",
                "M7.5 8.5L12 4l4.5 4.5",
                "M4 15.5V18a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2.5",
            ],
            Self::Download => &[
                "M12 4v11.5",
                "M7.5 11L12 15.5 16.5 11",
                "M4 16v2.5a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V16",
            ],
            Self::Copy => &[
                "M8.5 8.5h10A1.5 1.5 0 0 1 20 10v8.5a1.5 1.5 0 0 1-1.5 1.5H10a1.5 1.5 0 0 1-1.5-1.5Z",
                "M5.5 15.5H5A1.5 1.5 0 0 1 3.5 14V5.5A1.5 1.5 0 0 1 5 4h8.5A1.5 1.5 0 0 1 15 5.5V6",
            ],
            Self::FolderOpen => &[
                "M3 7a2 2 0 0 1 2-2h4.5l2 2.5H19a2 2 0 0 1 2 2V11",
                "M3 11h18l-1.8 7.5a2 2 0 0 1-1.9 1.5H5.2a2 2 0 0 1-1.9-1.7Z",
            ],
            Self::Check => &["M5 12.5l4.8 4.8L19.2 7.2"],
            Self::CheckCircle => &[
                "M12 3a9 9 0 1 0 0 18 9 9 0 1 0 0-18Z",
                "M8.5 12.3l2.4 2.4 4.9-5.1",
            ],
            Self::ShieldCheck => &[
                "M12 3L4.5 6v5.5c0 4.8 3.2 8.5 7.5 10 4.3-1.5 7.5-5.2 7.5-10V6Z",
                "M8.8 12.2l2.2 2.2 4.5-4.6",
            ],
            Self::Cpu => &[
                "M6 6h12v12H6Z",
                "M9.5 9.5h5v5h-5Z",
                "M9 3v3",
                "M15 3v3",
                "M9 18v3",
                "M15 18v3",
                "M3 9h3",
                "M3 15h3",
                "M18 9h3",
                "M18 15h3",
            ],
            Self::Zap => &["M13.2 2.8L4.5 13.5h7l-.7 7.7 8.7-10.7h-7Z"],
            Self::AlertTriangle => &[
                "M10.3 4.5L2.8 17.8a1.8 1.8 0 0 0 1.6 2.7h15.2a1.8 1.8 0 0 0 1.6-2.7L13.7 4.5a1.9 1.9 0 0 0-3.4 0Z",
                "M12 9.5v4.3",
                "M12 17h.2",
            ],
            Self::ExternalLink => &[
                "M14 4h6v6",
                "M10.5 13.5L20 4",
                "M18 13.5v5a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6h5",
            ],
            Self::RefreshCw => &[
                "M20 11A8 8 0 0 0 6.2 5.8L4 8",
                "M4 4v4h4",
                "M4 13a8 8 0 0 0 13.8 5.2L20 16",
                "M20 20v-4h-4",
            ],
            Self::User => &["M12 4.5a3.8 3.8 0 1 0 0 7.6 3.8 3.8 0 1 0 0-7.6Z", "M5 20a7 7 0 0 1 14 0"],
            Self::Users => &[
                "M9.5 5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 1 0 0-7Z",
                "M3 19.5a6.5 6.5 0 0 1 13 0",
                "M16 5.5a3 3 0 0 1 0 6",
                "M17.5 14.5a5.5 5.5 0 0 1 3.5 5",
            ],
            Self::Sliders => &[
                "M4 7h6",
                "M14 7h6",
                "M10 5v4",
                "M4 17h10",
                "M18 17h2",
                "M14 15v4",
            ],
            Self::Crosshair => &[
                "M12 4a8 8 0 1 0 0 16 8 8 0 1 0 0-16Z",
                "M12 2v4",
                "M12 18v4",
                "M2 12h4",
                "M18 12h4",
            ],
            Self::ScreenDark => &[
                "M3 5.5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z",
                "M8 21h8",
                "M12 17.5V21",
                "M6.5 7l11 7",
            ],
            Self::FileText => &[
                "M14.5 3H6.5A2 2 0 0 0 4.5 5v14a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2V8Z",
                "M14 3v5h5.5",
                "M8.5 13h7",
                "M8.5 16.5h5",
            ],
            Self::EyeOff => &[
                "M2.5 12s3.5-6.5 9.5-6.5c1.7 0 3.2.5 4.5 1.2",
                "M21.5 12s-3.5 6.5-9.5 6.5c-1.7 0-3.2-.5-4.5-1.2",
                "M9.8 9.8a3.2 3.2 0 0 0 4.4 4.4",
                "M3.5 3.5l17 17",
            ],
            Self::Pin => &[
                "M12 17v4.5",
                "M8.5 4h7l-1 6 3 3v1.5h-11V13l3-3Z",
            ],
        };

        let mut svg_str = String::from(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">"##,
        );
        for d in paths {
            svg_str.push_str(r#"<path d=""#);
            svg_str.push_str(d);
            svg_str.push_str(r#""/>"#);
        }
        svg_str.push_str("</svg>");
        svg_str
    }
}

static ICON_HANDLE_CACHE: OnceLock<HashMap<IconKind, svg::Handle>> = OnceLock::new();

pub fn cached_icon_handle(kind: IconKind) -> svg::Handle {
    let map = ICON_HANDLE_CACHE.get_or_init(|| {
        IconKind::ALL
            .iter()
            .map(|&k| (k, svg::Handle::from_memory(k.svg_markup().into_bytes())))
            .collect()
    });
    map.get(&kind)
        .cloned()
        .unwrap_or_else(|| svg::Handle::from_memory(kind.svg_markup().into_bytes()))
}

pub fn icon<'a, Message: 'a>(kind: IconKind, size: f32) -> Element<'a, Message> {
    svg(cached_icon_handle(kind))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .into()
}

pub fn icon_tinted<'a, Message: 'a>(
    kind: IconKind,
    size: f32,
    color: Color,
) -> Element<'a, Message> {
    svg(cached_icon_handle(kind))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_60_lucide_svgs_are_well_formed() {
        assert_eq!(IconKind::ALL.len(), 63);
        for &k in IconKind::ALL {
            let xml = k.svg_markup();
            assert!(
                xml.starts_with("<svg ") && xml.ends_with("</svg>"),
                "bad svg for {k:?}"
            );
            assert!(xml.contains("<path d=\""), "empty paths for {k:?}");
        }
    }

    #[test]
    fn cached_icon_handle_reuses_handle_across_calls() {
        let h1 = cached_icon_handle(IconKind::Save);
        let h2 = cached_icon_handle(IconKind::Save);
        assert_eq!(h1.id(), h2.id(), "SVG handle must be cached with stable ID");
    }
}
