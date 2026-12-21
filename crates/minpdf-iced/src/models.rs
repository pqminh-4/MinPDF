use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveTool {
    #[default]
    Select,
    Hand,
    Highlight,
    Underline,
    Ink,
    AddText,
    Rect,
    Arrow,
    Note,
    Stamp,
    Eraser,
    Crop,
    Redact,
}

impl ActiveTool {
    pub fn label(self, vi: bool) -> &'static str {
        match (self, vi) {
            (Self::Select, true) => "Chọn chữ",
            (Self::Select, false) => "Select",
            (Self::Hand, true) => "Bàn tay kéo trang",
            (Self::Hand, false) => "Hand Pan",
            (Self::Highlight, true) => "Đánh dấu sáng",
            (Self::Highlight, false) => "Highlight",
            (Self::Underline, true) => "Gạch chân",
            (Self::Underline, false) => "Underline",
            (Self::Ink, true) => "Bút vẽ tự do",
            (Self::Ink, false) => "Freehand Ink",
            (Self::AddText, true) => "Thêm văn bản",
            (Self::AddText, false) => "Add Text",
            (Self::Rect, true) => "Hình chữ nhật",
            (Self::Rect, false) => "Rectangle",
            (Self::Arrow, true) => "Mũi tên",
            (Self::Arrow, false) => "Arrow",
            (Self::Note, true) => "Ghi chú dán",
            (Self::Note, false) => "Sticky Note",
            (Self::Stamp, true) => "Đóng con dấu",
            (Self::Stamp, false) => "Stamp",
            (Self::Eraser, true) => "Cục tẩy",
            (Self::Eraser, false) => "Eraser",
            (Self::Crop, true) => "Cắt lề trang",
            (Self::Crop, false) => "Crop Page",
            (Self::Redact, true) => "Che kín PII thật",
            (Self::Redact, false) => "True Redact",
        }
    }

    pub fn shows_stroke_popover(self) -> bool {
        matches!(
            self,
            Self::Highlight
                | Self::Underline
                | Self::Ink
                | Self::Rect
                | Self::Arrow
                | Self::Note
                | Self::Stamp
        )
    }

    pub fn shows_text_popover(self) -> bool {
        matches!(self, Self::AddText)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaperTheme {
    #[default]
    Original,
    Obsidian,
    Sepia,
    Slate,
}

impl PaperTheme {
    pub fn label(self, vi: bool) -> &'static str {
        match (self, vi) {
            (Self::Original, true) => "Giấy sáng",
            (Self::Original, false) => "Light Paper",
            (Self::Obsidian, _) => "Obsidian Paper",
            (Self::Sepia, _) => "Sepia",
            (Self::Slate, _) => "Slate",
        }
    }

    pub fn is_dark_paper(self) -> bool {
        matches!(self, Self::Obsidian | Self::Slate)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LeftDockMode {
    #[default]
    Thumbnails,
    Bookmarks,
    Annotations,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RightPopoverMode {
    #[default]
    Auto,
    Search,
    Closed,
}

/// Option 3 (Pro Workstation): Left high-frost workspace dock navigation sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkstationSection {
    #[default]
    Reader,
    Thumbnails,
    Annotate,
    SignX509,
    TrueRedact,
}

/// Option 3 (Pro Workstation): Right Telemetry & Inspector sidebar active view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RightInspectorTab {
    #[default]
    Audit,
    SignX509,
    Redact,
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RedactionStatus {
    Queued,
    Scrubbed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueuedRedaction {
    pub id: u64,
    pub page_number: usize,
    pub label: String,
    pub rect: NormRect,
    pub status: RedactionStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnotationItem {
    pub id: u64,
    pub page_number: usize, // 1-based logical
    pub kind: String,       // highlight | underline | strikeout | ink | rect | arrow | note | stamp
    pub color_hex: String,
    pub opacity: f32,
    pub stroke_width: f32,
    pub dashed: bool,
    pub rect: Option<NormRect>,
    pub quad_rects: Vec<NormRect>,
    pub points: Vec<[f32; 2]>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextEditItem {
    pub id: u64,
    pub page_number: usize,
    pub rect: NormRect,
    pub text: String,
    pub font_size: f32,
    pub bold: bool,
    pub mono: bool,
    pub color_hex: String,
    pub opacity: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageDesc {
    pub source_page: Option<usize>, // 1-based original PDF page, or None for blank page
    pub rotation_delta: i32,
    pub width_pt: f64,
    pub height_pt: f64,
    pub deleted: bool,
    pub crop_margins: Option<[f64; 4]>,
}

#[derive(Debug, Clone)]
pub struct BookmarkNode {
    pub title: String,
    pub page_number: usize,
    pub depth: usize,
}

#[derive(Debug, Clone)]
pub struct SearchMatch {
    pub page_number: usize,
    pub snippet: String,
    pub rects: Vec<NormRect>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoSnapshot {
    pub pages: Vec<PageDesc>,
    pub annotations: Vec<AnnotationItem>,
    pub text_edits: Vec<TextEditItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentDocEntry {
    pub file_name: String,
    pub file_path: String,
    pub page_count: usize,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    pub handle: iced::widget::image::Handle,
}

#[derive(Debug, Clone)]
pub struct QuickSelectionState {
    pub page_number: usize,
    pub text: String,
    pub rects: Vec<NormRect>,
}

#[derive(Debug, Clone)]
pub struct ShortcutRow {
    pub category: &'static str,
    pub action: &'static str,
    pub keys: &'static str,
}

pub fn all_shortcuts(vi: bool) -> Vec<ShortcutRow> {
    if vi {
        vec![
            ShortcutRow { category: "Tệp & Tab", action: "Mở tệp PDF mới", keys: "Ctrl+O" },
            ShortcutRow { category: "Tệp & Tab", action: "Lưu PDF nguyên tử", keys: "Ctrl+S" },
            ShortcutRow { category: "Tệp & Tab", action: "Đóng tab hiện tại", keys: "Ctrl+W" },
            ShortcutRow { category: "Điều hướng", action: "Bảng lệnh nhanh (Command Palette)", keys: "Ctrl+K" },
            ShortcutRow { category: "Điều hướng", action: "Tìm kiếm trong PDF", keys: "Ctrl+F" },
            ShortcutRow { category: "Điều hướng", action: "Kết quả tìm kiếm kế tiếp", keys: "F3" },
            ShortcutRow { category: "Điều hướng", action: "Trang trước / Trang sau", keys: "[  /  ]" },
            ShortcutRow { category: "Hiển thị", action: "Phóng to / Thu nhỏ / 100%", keys: "Ctrl++ / Ctrl+- / Ctrl+0" },
            ShortcutRow { category: "Hiển thị", action: "Bật/Tắt Giấy tối Smart Obsidian", keys: "Ctrl+Shift+D" },
            ShortcutRow { category: "Hiển thị", action: "Đóng/Mở thanh trang thu nhỏ", keys: "Ctrl+B" },
            ShortcutRow { category: "Hiển thị", action: "Đóng/Mở thanh thanh tra phải", keys: "Ctrl+I" },
            ShortcutRow { category: "Trình chiếu", action: "Bắt đầu Trình chiếu toàn màn hình", keys: "F5" },
            ShortcutRow { category: "Trình chiếu", action: "Đèn Laser / Bút vẽ / Xóa / Màn đen", keys: "L  /  P  /  C  /  B" },
            ShortcutRow { category: "Chú thích", action: "Chọn / Bàn tay / Highlight / Gạch chân", keys: "V  /  H  /  M  /  U" },
            ShortcutRow { category: "Chú thích", action: "Bút vẽ / Thêm chữ / Hình khối / Ghi chú", keys: "P  /  T  /  R  /  N" },
            ShortcutRow { category: "Chú thích", action: "Mũi tên / Con dấu / Cục tẩy / Cắt lề / Che PII", keys: "A  /  S  /  E  /  C  /  X" },
            ShortcutRow { category: "Chỉnh sửa", action: "Hoàn tác / Làm lại / Xóa chọn", keys: "Ctrl+Z / Ctrl+Y / Del" },
            ShortcutRow { category: "Công cụ Rust", action: "Nén, Gộp & Metadata Unicode", keys: "Alt+C" },
            ShortcutRow { category: "Trợ giúp", action: "Mở Bảng tra cứu phím tắt", keys: "?  hoặc  Ctrl+/" },
        ]
    } else {
        vec![
            ShortcutRow { category: "File & Tabs", action: "Open PDF file", keys: "Ctrl+O" },
            ShortcutRow { category: "File & Tabs", action: "Atomic Save PDF", keys: "Ctrl+S" },
            ShortcutRow { category: "File & Tabs", action: "Close active tab", keys: "Ctrl+W" },
            ShortcutRow { category: "Navigation", action: "Command Palette", keys: "Ctrl+K" },
            ShortcutRow { category: "Navigation", action: "Find in PDF", keys: "Ctrl+F" },
            ShortcutRow { category: "Navigation", action: "Next search match", keys: "F3" },
            ShortcutRow { category: "Navigation", action: "Previous / Next page", keys: "[  /  ]" },
            ShortcutRow { category: "View", action: "Zoom In / Out / Reset", keys: "Ctrl++ / Ctrl+- / Ctrl+0" },
            ShortcutRow { category: "View", action: "Toggle Smart Dark Obsidian Paper", keys: "Ctrl+Shift+D" },
            ShortcutRow { category: "View", action: "Toggle Left Thumbnails Rail", keys: "Ctrl+B" },
            ShortcutRow { category: "View", action: "Toggle Right Telemetry Inspector", keys: "Ctrl+I" },
            ShortcutRow { category: "Present", action: "Start Fullscreen Presentation", keys: "F5" },
            ShortcutRow { category: "Present", action: "Laser / Live Pen / Clear / Blackout", keys: "L  /  P  /  C  /  B" },
            ShortcutRow { category: "Annotate", action: "Select / Hand / Highlight / Underline", keys: "V  /  H  /  M  /  U" },
            ShortcutRow { category: "Annotate", action: "Ink / Add Text / Rect / Sticky Note", keys: "P  /  T  /  R  /  N" },
            ShortcutRow { category: "Annotate", action: "Arrow / Stamp / Eraser / Crop / True Redact", keys: "A  /  S  /  E  /  C  /  X" },
            ShortcutRow { category: "Edit", action: "Undo / Redo / Delete Selected", keys: "Ctrl+Z / Ctrl+Y / Del" },
            ShortcutRow { category: "Rust Studio", action: "Compress, Merge & Metadata", keys: "Alt+C" },
            ShortcutRow { category: "Help", action: "Keyboard Shortcuts Cheat Sheet", keys: "?  or  Ctrl+/" },
        ]
    }
}
