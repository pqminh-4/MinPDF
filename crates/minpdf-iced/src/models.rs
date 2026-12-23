use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveTool {
    #[default]
    Select,
    Hand,
    MarqueeZoom,
    EditOriginalText,
    Highlight,
    Underline,
    Strikeout,
    Squiggly,
    Ink,
    AddText,
    Rect,
    Ellipse,
    Line,
    Polygon,
    Arrow,
    Callout,
    Note,
    Stamp,
    MeasureDistance,
    MeasurePerimeter,
    MeasureArea,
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
            (Self::MarqueeZoom, true) => "Phóng vùng chọn (Z)",
            (Self::MarqueeZoom, false) => "Marquee Zoom (Z)",
            (Self::EditOriginalText, true) => "Sửa chữ gốc PDF",
            (Self::EditOriginalText, false) => "Edit PDF Text",
            (Self::Highlight, true) => "Đánh dấu sáng",
            (Self::Highlight, false) => "Highlight",
            (Self::Underline, true) => "Gạch chân",
            (Self::Underline, false) => "Underline",
            (Self::Strikeout, true) => "Gạch ngang",
            (Self::Strikeout, false) => "Strikeout",
            (Self::Squiggly, true) => "Gạch lượn sóng",
            (Self::Squiggly, false) => "Squiggly",
            (Self::Ink, true) => "Bút vẽ tự do",
            (Self::Ink, false) => "Freehand Ink",
            (Self::AddText, true) => "Thêm văn bản",
            (Self::AddText, false) => "Add Text",
            (Self::Rect, true) => "Hình chữ nhật",
            (Self::Rect, false) => "Rectangle",
            (Self::Ellipse, true) => "Hình elip / tròn",
            (Self::Ellipse, false) => "Ellipse",
            (Self::Line, true) => "Đường thẳng",
            (Self::Line, false) => "Line",
            (Self::Polygon, true) => "Đa giác",
            (Self::Polygon, false) => "Polygon",
            (Self::Arrow, true) => "Mũi tên",
            (Self::Arrow, false) => "Arrow",
            (Self::Callout, true) => "Chú thích chỉ mũi tên",
            (Self::Callout, false) => "Callout",
            (Self::Note, true) => "Ghi chú dán",
            (Self::Note, false) => "Sticky Note",
            (Self::Stamp, true) => "Đóng con dấu",
            (Self::Stamp, false) => "Stamp",
            (Self::MeasureDistance, true) => "Đo khoảng cách",
            (Self::MeasureDistance, false) => "Measure Distance",
            (Self::MeasurePerimeter, true) => "Đo chu vi",
            (Self::MeasurePerimeter, false) => "Measure Perimeter",
            (Self::MeasureArea, true) => "Đo diện tích",
            (Self::MeasureArea, false) => "Measure Area",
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
                | Self::Strikeout
                | Self::Squiggly
                | Self::Ink
                | Self::Rect
                | Self::Ellipse
                | Self::Line
                | Self::Polygon
                | Self::Arrow
                | Self::Callout
                | Self::Note
                | Self::Stamp
                | Self::MeasureDistance
                | Self::MeasurePerimeter
                | Self::MeasureArea
        )
    }

    pub fn shows_text_popover(self) -> bool {
        matches!(self, Self::AddText | Self::EditOriginalText)
    }

    pub fn is_measurement(self) -> bool {
        matches!(
            self,
            Self::MeasureDistance | Self::MeasurePerimeter | Self::MeasureArea
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewLayoutMode {
    #[default]
    Continuous,
    SinglePage,
    TwoPageSpread,
}

impl ViewLayoutMode {
    pub fn label(self, vi: bool) -> &'static str {
        match (self, vi) {
            (Self::Continuous, true) => "Cuộn liên tục",
            (Self::Continuous, false) => "Continuous",
            (Self::SinglePage, true) => "Từng trang",
            (Self::SinglePage, false) => "Single Page",
            (Self::TwoPageSpread, true) => "2 Trang đôi",
            (Self::TwoPageSpread, false) => "2-Page Spread",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Continuous => Self::SinglePage,
            Self::SinglePage => Self::TwoPageSpread,
            Self::TwoPageSpread => Self::Continuous,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MeasureUnit {
    #[default]
    Mm,
    Cm,
    M,
    In,
    Pt,
}

impl MeasureUnit {
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::M => "m",
            Self::In => "in",
            Self::Pt => "pt",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Mm => Self::Cm,
            Self::Cm => Self::M,
            Self::M => Self::In,
            Self::In => Self::Pt,
            Self::Pt => Self::Mm,
        }
    }

    /// Converts PDF points (1/72 in) multiplied by user calibration `scale_ratio` into this unit.
    pub fn convert_pt(self, pt: f64, scale_ratio: f64) -> f64 {
        let s = scale_ratio.clamp(0.01, 1000.0);
        let mm = pt * (25.4 / 72.0) * s;
        match self {
            Self::Mm => mm,
            Self::Cm => mm / 10.0,
            Self::M => mm / 1000.0,
            Self::In => (pt / 72.0) * s,
            Self::Pt => pt * s,
        }
    }

    /// Converts PDF square points (`pt^2`) into squared units (`mm²`, `cm²`, `m²`, `in²`, `pt²`).
    pub fn area_from_pt2(self, pt2: f64, scale_ratio: f64) -> f64 {
        let linear = self.convert_pt(1.0, scale_ratio);
        pt2 * linear * linear
    }
}

/// Computes calibrated Euclidean polyline length or Shoelace polygon area in PDF points.
pub fn compute_measurement_label(
    kind: &str,
    points: &[[f32; 2]],
    page_w_pt: f64,
    page_h_pt: f64,
    unit: MeasureUnit,
    scale_ratio: f64,
) -> String {
    if points.len() < 2 {
        return String::new();
    }
    let to_pt = |p: [f32; 2]| (p[0] as f64 * page_w_pt, p[1] as f64 * page_h_pt);
    match kind {
        "measure_area" => {
            // Shoelace formula
            let mut sum = 0.0f64;
            let n = points.len();
            for i in 0..n {
                let (x1, y1) = to_pt(points[i]);
                let (x2, y2) = to_pt(points[(i + 1) % n]);
                sum += x1 * y2 - x2 * y1;
            }
            let area_pt2 = sum.abs() * 0.5;
            let val = unit.area_from_pt2(area_pt2, scale_ratio);
            format!("{val:.2} {}²", unit.suffix())
        }
        "measure_perimeter" => {
            let mut total_pt = 0.0f64;
            for seg in points.windows(2) {
                let (x1, y1) = to_pt(seg[0]);
                let (x2, y2) = to_pt(seg[1]);
                total_pt += ((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt();
            }
            let val = unit.convert_pt(total_pt, scale_ratio);
            format!("P = {val:.1} {}", unit.suffix())
        }
        _ => {
            let (x1, y1) = to_pt(points[0]);
            let (x2, y2) = to_pt(points[points.len() - 1]);
            let dist_pt = ((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt();
            let val = unit.convert_pt(dist_pt, scale_ratio);
            format!("{val:.1} {}", unit.suffix())
        }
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
    Attachments,
}

/// Pending action awaiting user confirmation when a document has unsaved edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirtyConfirmAction {
    CloseTab(usize),
    CloseWindow,
    InstallUpdate,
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
    Forms,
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
pub struct AnnotationReplyItem {
    pub id: u64,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub created_at: String,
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
    #[serde(default)]
    pub native_obj_num: Option<u32>,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub replies: Vec<AnnotationReplyItem>,
    #[serde(default)]
    pub image_bytes: Option<Vec<u8>>,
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
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub strike: bool,
    #[serde(default)]
    pub align: String,
    #[serde(default = "default_te_line_height")]
    pub line_height: f32,
    #[serde(default)]
    pub letter_spacing: f32,
    #[serde(default)]
    pub bg_color_hex: Option<String>,
    #[serde(default)]
    pub border_color_hex: Option<String>,
    #[serde(default)]
    pub border_width: f32,
    #[serde(default)]
    pub padding: f32,
    #[serde(default)]
    pub rotation_deg: f32,
    #[serde(default)]
    pub font_path: Option<String>,
    /// When set, saving silently purges original PDF text operators inside this rect (`draw_redaction_boxes: false`).
    #[serde(default)]
    pub erase_orig_rect: Option<NormRect>,
}

fn default_te_line_height() -> f32 {
    1.32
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
    pub revision: u64,
    pub pages: Vec<PageDesc>,
    pub annotations: Vec<AnnotationItem>,
    pub text_edits: Vec<TextEditItem>,
    pub redaction_queue: Vec<QueuedRedaction>,
    #[serde(default)]
    pub deleted_native_annot_ids: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedAppSettings {
    pub palette: String,
    pub blur_mode: String,
    pub backdrop_frost: f32,
    pub menu_expanded_frost: f32,
    pub is_vietnamese: bool,
    pub paper_theme: String,
    pub dock_pinned: bool,
    #[serde(default)]
    pub flatten_on_save: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentDocEntry {
    pub file_name: String,
    pub file_path: String,
    pub page_count: usize,
}

#[derive(Debug, Clone)]
pub struct RenderedPage {
    pub byte_size: usize,
    pub last_used: u64,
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
            ShortcutRow {
                category: "Tệp & Tab",
                action: "Mở tệp PDF mới",
                keys: "Ctrl+O",
            },
            ShortcutRow {
                category: "Tệp & Tab",
                action: "Lưu PDF nguyên tử",
                keys: "Ctrl+S",
            },
            ShortcutRow {
                category: "Tệp & Tab",
                action: "Lưu thành tệp mới (Save As)",
                keys: "Ctrl+Shift+S",
            },
            ShortcutRow {
                category: "Tệp & Tab",
                action: "In PDF bản địa (Windows GDI)",
                keys: "Ctrl+P",
            },
            ShortcutRow {
                category: "Tệp & Tab",
                action: "Đóng tab hiện tại",
                keys: "Ctrl+W",
            },
            ShortcutRow {
                category: "Điều hướng",
                action: "Bảng lệnh nhanh (Command Palette)",
                keys: "Ctrl+K",
            },
            ShortcutRow {
                category: "Điều hướng",
                action: "Tìm kiếm (Regex / Case / Whole-Word)",
                keys: "Ctrl+F",
            },
            ShortcutRow {
                category: "Điều hướng",
                action: "Kết quả tìm kiếm kế tiếp",
                keys: "F3",
            },
            ShortcutRow {
                category: "Điều hướng",
                action: "Trang trước / Trang sau",
                keys: "[  /  ]",
            },
            ShortcutRow {
                category: "Hiển thị",
                action: "Phóng to / Thu nhỏ / 100% / Vùng chọn",
                keys: "Ctrl++ / - / 0 / Z",
            },
            ShortcutRow {
                category: "Hiển thị",
                action: "Khớp chiều rộng / Khớp cả trang",
                keys: "Ctrl+Shift+1 / 2",
            },
            ShortcutRow {
                category: "Hiển thị",
                action: "So sánh chia đôi (Split-View)",
                keys: "Ctrl+\\",
            },
            ShortcutRow {
                category: "Hiển thị",
                action: "Xoay hiển thị tạm Trái / Phải",
                keys: "Ctrl+Shift+L / R",
            },
            ShortcutRow {
                category: "Hiển thị",
                action: "Bật/Tắt Giấy tối Smart Obsidian",
                keys: "Ctrl+Shift+D",
            },
            ShortcutRow {
                category: "Hiển thị",
                action: "Đóng/Mở thanh trang thu nhỏ",
                keys: "Ctrl+B",
            },
            ShortcutRow {
                category: "Hiển thị",
                action: "Đóng/Mở thanh thanh tra phải",
                keys: "Ctrl+I",
            },
            ShortcutRow {
                category: "Trình chiếu",
                action: "Bắt đầu Trình chiếu toàn màn hình",
                keys: "F5",
            },
            ShortcutRow {
                category: "Trình chiếu",
                action: "Laser / Bút / Lưới Slide / Xóa / Màn đen",
                keys: "L / P / G / C / B",
            },
            ShortcutRow {
                category: "Chú thích",
                action: "Chọn / Bàn tay / Highlight / Gạch chân / Gạch ngang",
                keys: "V / H / M / U / K",
            },
            ShortcutRow {
                category: "Chú thích",
                action: "Bút vẽ / Thêm chữ / Hình khối / Ghi chú",
                keys: "P  /  T  /  R  /  N",
            },
            ShortcutRow {
                category: "Chú thích",
                action: "Mũi tên / Con dấu / Cục tẩy / Cắt lề / Che PII",
                keys: "A  /  S  /  E  /  C  /  X",
            },
            ShortcutRow {
                category: "Chỉnh sửa",
                action: "Hoàn tác / Làm lại / Nhân bản / Xóa chọn",
                keys: "Ctrl+Z / Y / D / Del",
            },
            ShortcutRow {
                category: "Công cụ Rust",
                action: "Nén, Gộp, Xuất & Metadata Unicode",
                keys: "Alt+C",
            },
            ShortcutRow {
                category: "Trợ giúp",
                action: "Mở Bảng tra cứu phím tắt",
                keys: "?  hoặc  Ctrl+/",
            },
        ]
    } else {
        vec![
            ShortcutRow {
                category: "File & Tabs",
                action: "Open PDF file",
                keys: "Ctrl+O",
            },
            ShortcutRow {
                category: "File & Tabs",
                action: "Atomic Save PDF",
                keys: "Ctrl+S",
            },
            ShortcutRow {
                category: "File & Tabs",
                action: "Save As New File",
                keys: "Ctrl+Shift+S",
            },
            ShortcutRow {
                category: "File & Tabs",
                action: "Native Print (Windows GDI)",
                keys: "Ctrl+P",
            },
            ShortcutRow {
                category: "File & Tabs",
                action: "Close active tab",
                keys: "Ctrl+W",
            },
            ShortcutRow {
                category: "Navigation",
                action: "Command Palette",
                keys: "Ctrl+K",
            },
            ShortcutRow {
                category: "Navigation",
                action: "Find (Regex / Case / Whole-Word)",
                keys: "Ctrl+F",
            },
            ShortcutRow {
                category: "Navigation",
                action: "Next search match",
                keys: "F3",
            },
            ShortcutRow {
                category: "Navigation",
                action: "Previous / Next page",
                keys: "[  /  ]",
            },
            ShortcutRow {
                category: "View",
                action: "Zoom In / Out / Reset / Marquee",
                keys: "Ctrl++ / - / 0 / Z",
            },
            ShortcutRow {
                category: "View",
                action: "Fit Width / Fit Page",
                keys: "Ctrl+Shift+1 / 2",
            },
            ShortcutRow {
                category: "View",
                action: "Side-by-Side Split-View",
                keys: "Ctrl+\\",
            },
            ShortcutRow {
                category: "View",
                action: "Temporary View Rotate Left / Right",
                keys: "Ctrl+Shift+L / R",
            },
            ShortcutRow {
                category: "View",
                action: "Toggle Smart Dark Obsidian Paper",
                keys: "Ctrl+Shift+D",
            },
            ShortcutRow {
                category: "View",
                action: "Toggle Left Thumbnails Rail",
                keys: "Ctrl+B",
            },
            ShortcutRow {
                category: "View",
                action: "Toggle Right Telemetry Inspector",
                keys: "Ctrl+I",
            },
            ShortcutRow {
                category: "Present",
                action: "Start Fullscreen Presentation",
                keys: "F5",
            },
            ShortcutRow {
                category: "Present",
                action: "Laser / Pen / Slide Grid / Clear / Blackout",
                keys: "L / P / G / C / B",
            },
            ShortcutRow {
                category: "Annotate",
                action: "Select / Hand / Highlight / Underline / Strikeout",
                keys: "V / H / M / U / K",
            },
            ShortcutRow {
                category: "Annotate",
                action: "Ink / Add Text / Rect / Sticky Note",
                keys: "P  /  T  /  R  /  N",
            },
            ShortcutRow {
                category: "Annotate",
                action: "Arrow / Stamp / Eraser / Crop / True Redact",
                keys: "A  /  S  /  E  /  C  /  X",
            },
            ShortcutRow {
                category: "Edit",
                action: "Undo / Redo / Duplicate / Delete",
                keys: "Ctrl+Z / Y / D / Del",
            },
            ShortcutRow {
                category: "Rust Studio",
                action: "Compress, Merge, Export & Metadata",
                keys: "Alt+C",
            },
            ShortcutRow {
                category: "Help",
                action: "Keyboard Shortcuts Cheat Sheet",
                keys: "?  or  Ctrl+/",
            },
        ]
    }
}
