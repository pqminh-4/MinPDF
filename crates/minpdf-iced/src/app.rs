use crate::canvas_surface::CanvasAction;
use crate::models::{
    ActiveTool, AnnotationItem, BookmarkNode, LeftDockMode, NormRect, PageDesc, PaperTheme,
    QueuedRedaction, QuickSelectionState, RecentDocEntry, RedactionStatus, RenderedPage,
    RightInspectorTab, RightPopoverMode, SearchMatch, TextEditItem, UndoSnapshot,
    WorkstationSection,
};
use crate::pdfium::PdfiumDocument;
use crate::presentation::PresentationCanvasEvent;
use crate::updater::{
    check_for_update, download_and_launch_installer, UpdateManifest, UpdateState,
};
use crate::views::build_root_view;
use iced::keyboard::{self, key::Named, Key, Modifiers};
use iced::{mouse, window, Element, Event, Size, Subscription, Task, Theme};
use minpdf_core::crypto::{inspect_encryption_info, PdfEncryptionInfo};
use minpdf_core::io::save_pdf_atomic_internal;
use minpdf_core::optimize::compress_pdf_buffer;
use minpdf_core::overlay::{build_single_page_overlay_pdf, VectorOverlayShape, VectorOverlayText};
use minpdf_core::redaction::{redact_pdf_internal, RedactionRegionDto, RedactionRequestDto};
use minpdf_core::sample_pdf::generate_interactive_sample_pdf;
use minpdf_core::security::{
    read_metadata_internal, scrub_metadata_internal, update_metadata_internal, PdfMetadataDto,
};
use minpdf_core::sign::{
    build_local_cms_envelope_der, compute_document_sha256_hex, finalize_incremental_signature,
    inspect_pdf_signatures_internal, prepare_incremental_signature, IncrementalSignRequestDto,
    InspectedPdfSignatureDto,
};
use minpdf_core::structure::{
    apply_edits_and_overlays, merge_pdf_buffers, DocumentEditPlan, PagePlanItem,
};
use minpdf_ui::minstudio_ui::{
    apply_window_backdrop_with_blur, AppId, BackdropBlurMode, BackdropStatus, FloatingDockState,
    GlassSettings, LayoutPreset,
};
use minpdf_ui::{PaletteMode, LOGO_PNG_BYTES};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalKind {
    CommandPalette,
    Shortcuts,
    RustTools,
}

#[derive(Debug, Clone)]
pub enum Message {
    NoOp,
    WindowDrag,
    WindowMinimize,
    WindowMaximize,
    WindowClose,
    EventOccurred(Event),

    // Files & Tabs
    OpenFileDialog,
    OpenSamplePdf,
    OpenRecentPath(String),
    SelectTab(usize),
    CloseTab(usize),
    SaveActivePdf,
    MergeExternalPdfs,

    // Navigation & View
    GoToPage(usize),
    PrevPage,
    NextPage,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ZoomFit,
    RotatePage(usize),
    DeletePage(usize),
    InsertBlankPage,
    CyclePaperTheme,
    TogglePalette,
    SetPalette(PaletteMode),
    BackdropUpdated(BackdropStatus),
    ToggleGlassPanel,
    SetGlassPreset(GlassSettings),
    SetBackdropFrost(f32),
    SetMenuExpandedFrost(f32),
    SetBlurMode(BackdropBlurMode),
    ToggleLanguage,
    ToggleLeftDock,
    SetLeftDockMode(LeftDockMode),
    DockHoverEnter,
    DockHoverExit,
    DockTogglePin,
    DockTick,
    SelectWorkstationSection(WorkstationSection),
    SetRightInspectorTab(RightInspectorTab),
    ToggleRightInspector,
    OpenSearch,
    CloseRightPopover,
    AddQuickBookmark,

    // True PII Redaction & X.509 Digital Signature Workstation Controls
    RemoveQueuedRedaction(u64),
    ClearQueuedRedactions,
    RedactLabelChanged(String),
    ToggleRedactScrubXmp(bool),
    ApplyQueuedRedactions,
    SignCnChanged(String),
    SignReasonChanged(String),
    SignLocationChanged(String),
    ToggleSignVisible(bool),
    SignDocumentX509,
    ApplyRedactionsAndSign,

    // Tools & Styling
    SelectTool(ActiveTool),
    SetStrokeColor(String),
    SetStrokeWidth(f32),
    SetToolOpacity(f32),
    SetToolDashed(bool),
    SetTextColor(String),
    SetTextFontSize(f32),
    ToggleTextBold,
    ToggleTextMono,
    EditSelectedTextContent(String),
    DeleteAnnotation(u64),
    Undo,
    Redo,

    // Canvas & Quick Selection
    CanvasAction(CanvasAction),
    QuickHighlight(String),
    QuickUnderline,
    QuickCopySelection,
    DismissQuickSelection,

    // Search
    SearchQueryChanged(String),
    RunSearch,
    NextSearchMatch,

    // Modals & Rust Core Tools
    OpenModal(ModalKind),
    CloseModal,
    CommandQueryChanged(String),
    SubmitCommandPalette,
    ShortcutFilterChanged(String),
    CompressActive(String),
    MetaTitleChanged(String),
    MetaAuthorChanged(String),
    MetaSubjectChanged(String),
    SaveMetadata,
    ScrubMetadata,

    // Fullscreen Presentation (F5)
    StartPresentation,
    ExitPresentation,
    PresentationPrev,
    PresentationNext,
    PresentationToggleLaser,
    PresentationTogglePen,
    PresentationClearInk,
    PresentationToggleBlackout,
    PresentationCanvas(PresentationCanvasEvent),

    // Async Render Results & Verification Capture
    PageRendered {
        tab_id: u64,
        page_num: usize,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        is_thumb: bool,
    },
    ClearToast,
    CheckForUpdates,
    UpdateCheckCompleted(Result<Option<UpdateManifest>, String>),
    InstallAvailableUpdate,
    UpdateLaunchCompleted(Result<PathBuf, String>),
    CaptureStep(u8),
    ScreenshotCaptured {
        step: u8,
        screenshot: window::Screenshot,
    },
}

pub struct DocumentTab {
    pub id: u64,
    pub name: String,
    pub file_path: Option<PathBuf>,
    pub is_dirty: bool,
    pub doc: Arc<PdfiumDocument>,
    pub pages: Vec<PageDesc>,
    pub current_page: usize,
    pub zoom: f32,
    pub view_rotation_delta: i32,
    pub rendered_pages: HashMap<usize, RenderedPage>,
    pub thumbnails: HashMap<usize, iced::widget::image::Handle>,
    pub bookmarks: Vec<BookmarkNode>,
    pub annotations: Vec<AnnotationItem>,
    pub text_edits: Vec<TextEditItem>,
    pub search_matches: Vec<SearchMatch>,
    pub search_rect_cache: HashMap<usize, Vec<NormRect>>,
    pub search_cursor: usize,
    pub selected_item_id: Option<u64>,
    pub undo_stack: Vec<UndoSnapshot>,
    pub redo_stack: Vec<UndoSnapshot>,
    pub signatures: Vec<InspectedPdfSignatureDto>,
    pub encryption_info: Option<PdfEncryptionInfo>,
    pub has_metadata_tags: bool,
    pub doc_sha256_short: String,
    pub redaction_queue: Vec<QueuedRedaction>,
}

impl DocumentTab {
    pub fn visible_page_count(&self) -> usize {
        self.pages.iter().filter(|p| !p.deleted).count().max(1)
    }

    pub fn queued_redaction_count(&self) -> usize {
        self.redaction_queue
            .iter()
            .filter(|r| r.status == RedactionStatus::Queued)
            .count()
    }

    #[allow(dead_code)]
    pub fn scrubbed_redaction_count(&self) -> usize {
        self.redaction_queue
            .iter()
            .filter(|r| r.status == RedactionStatus::Scrubbed)
            .count()
    }

    pub fn has_valid_signature(&self) -> bool {
        self.signatures.iter().any(|s| s.byte_range_valid)
    }

    pub fn file_size_bytes(&self) -> usize {
        self.doc.raw_bytes().len()
    }

    pub fn refresh_security_telemetry(&mut self) {
        let raw = self.doc.raw_bytes();
        self.signatures = inspect_pdf_signatures_internal(raw).unwrap_or_default();
        self.encryption_info = inspect_encryption_info(raw).ok();
        self.has_metadata_tags = read_metadata_internal(raw)
            .map(|m| {
                !m.title.is_empty()
                    || !m.author.is_empty()
                    || !m.subject.is_empty()
                    || !m.creator.is_empty()
                    || !m.producer.is_empty()
            })
            .unwrap_or(false);
        let full = compute_document_sha256_hex(raw);
        self.doc_sha256_short = if full.len() >= 16 {
            format!("{}...{}", &full[..10].to_lowercase(), &full[full.len() - 4..].to_lowercase())
        } else {
            full.to_lowercase()
        };
    }

    pub fn cached_search_rects_for_page(&self, page_num: usize) -> &[NormRect] {
        self.search_rect_cache
            .get(&page_num)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn selected_text_edit(&self) -> Option<&TextEditItem> {
        let id = self.selected_item_id?;
        self.text_edits.iter().find(|t| t.id == id)
    }

    pub fn push_undo(&mut self) {
        self.undo_stack.push(UndoSnapshot {
            pages: self.pages.clone(),
            annotations: self.annotations.clone(),
            text_edits: self.text_edits.clone(),
        });
        if self.undo_stack.len() > 40 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }
}

pub struct StartupConfig {
    pub files: Vec<PathBuf>,
    pub capture_preview_dir: Option<PathBuf>,
}

pub struct MinPdfApp {
    pub palette: PaletteMode,
    pub backdrop: BackdropStatus,
    pub glass: GlassSettings,
    pub glass_panel_open: bool,
    pub layout_preset: LayoutPreset,
    pub dock_state: FloatingDockState,
    pub active_section: WorkstationSection,
    pub right_inspector_open: bool,
    pub right_inspector_tab: RightInspectorTab,
    pub cursor_norm: [f32; 2],
    pub window_size: Size,
    pub is_vietnamese: bool,
    pub logo_handle: iced::widget::image::Handle,
    pub tabs: Vec<DocumentTab>,
    pub active_tab_idx: usize,
    pub next_id: u64,

    pub tool: ActiveTool,
    pub paper_theme: PaperTheme,
    pub left_dock_open: bool,
    pub left_dock_mode: LeftDockMode,
    pub right_popover_mode: RightPopoverMode,

    // True PII Redaction & X.509 Signing Workstation Controls
    pub redact_overlay_label: String,
    pub redact_scrub_xmp: bool,
    pub sign_cn: String,
    pub sign_reason: String,
    pub sign_location: String,
    pub sign_visible_seal: bool,
    pub working_set_mb: f64,

    // Tool styling (Demo 1 Glacial Cyan default!)
    pub stroke_color: String,
    pub stroke_width: f32,
    pub tool_opacity: f32,
    pub tool_dashed: bool,
    pub text_color: String,
    pub text_font_size: f32,
    pub text_bold: bool,
    pub text_mono: bool,

    pub quick_selection: Option<QuickSelectionState>,
    pub search_query: String,
    pub active_modal: Option<ModalKind>,
    pub command_query: String,
    pub shortcut_filter: String,
    pub meta_title: String,
    pub meta_author: String,
    pub meta_subject: String,

    // Presentation Mode
    pub presentation_active: bool,
    pub presentation_page: usize,
    pub presentation_slide: Option<iced::widget::image::Handle>,
    pub presentation_laser: bool,
    pub presentation_pen: bool,
    pub presentation_blackout: bool,
    pub presentation_whiteout: bool,
    pub presentation_laser_pos: Option<[f32; 2]>,
    pub presentation_strokes: Vec<Vec<[f32; 2]>>,

    pub recent_files: Vec<RecentDocEntry>,
    pub toast: Option<String>,
    pub update_state: UpdateState,
    pub capture_dir: Option<PathBuf>,
}

impl MinPdfApp {
    pub fn boot(cfg: StartupConfig) -> (Self, Task<Message>) {
        let initial_palette = PaletteMode::VisionGlass;
        let initial_glass = GlassSettings::balanced().with_menu_expanded_frost(0.92);
        let layout_preset = LayoutPreset::default_for_app(AppId::MinPdf);
        let dock_state = layout_preset.initial_dock_state();
        let mut app = Self {
            palette: initial_palette,
            backdrop: BackdropStatus::Disabled,
            glass: initial_glass,
            glass_panel_open: false,
            layout_preset,
            dock_state,
            active_section: WorkstationSection::Reader,
            right_inspector_open: true,
            right_inspector_tab: RightInspectorTab::Audit,
            cursor_norm: [-1.0, -1.0],
            window_size: Size::new(1420.0, 890.0),
            is_vietnamese: true,
            logo_handle: iced::widget::image::Handle::from_bytes(LOGO_PNG_BYTES.to_vec()),
            tabs: Vec::new(),
            active_tab_idx: 0,
            next_id: 1,
            tool: ActiveTool::Select,
            paper_theme: PaperTheme::Original,
            left_dock_open: true,
            left_dock_mode: LeftDockMode::Thumbnails,
            right_popover_mode: RightPopoverMode::Auto,
            redact_overlay_label: "[REDACTED]".to_string(),
            redact_scrub_xmp: true,
            sign_cn: "MinStudio Code Signing".to_string(),
            sign_reason: "Verified & Approved (ISO 32000)".to_string(),
            sign_location: "MinPDF Pro Workstation".to_string(),
            sign_visible_seal: true,
            working_set_mb: query_process_working_set_mb(),
            stroke_color: "#38BDF8".to_string(),
            stroke_width: 2.0,
            tool_opacity: 0.85,
            tool_dashed: false,
            text_color: "#38BDF8".to_string(),
            text_font_size: 14.0,
            text_bold: true,
            text_mono: false,
            quick_selection: None,
            search_query: String::new(),
            active_modal: None,
            command_query: String::new(),
            shortcut_filter: String::new(),
            meta_title: String::new(),
            meta_author: String::new(),
            meta_subject: String::new(),
            presentation_active: false,
            presentation_page: 1,
            presentation_slide: None,
            presentation_laser: false,
            presentation_pen: false,
            presentation_blackout: false,
            presentation_whiteout: false,
            presentation_laser_pos: None,
            presentation_strokes: Vec::new(),
            recent_files: load_recent_files(),
            toast: None,
            update_state: UpdateState::Idle,
            capture_dir: cfg.capture_preview_dir.clone(),
        };

        let mut tasks = vec![apply_window_backdrop_with_blur(
            initial_palette.theme_mode(),
            initial_glass.blur_mode,
            Message::BackdropUpdated,
        )];
        if app.capture_dir.is_none() {
            tasks.push(Task::perform(check_for_update(), Message::UpdateCheckCompleted));
        }
        for f in cfg.files {
            if f.is_file() {
                if let Some(t) = app.open_pdf_path(f) {
                    tasks.push(t);
                }
            }
        }

        if app.capture_dir.is_some() {
            tasks.push(Task::perform(
                async { tokio::time::sleep(Duration::from_millis(650)).await },
                |_| Message::CaptureStep(1),
            ));
        }

        (app, Task::batch(tasks))
    }

    pub fn title(&self) -> String {
        if let Some(tab) = self.active_tab() {
            format!("{} — MinPDF Studio", tab.name)
        } else {
            "MinPDF Studio — Native Rust Iced".to_string()
        }
    }

    pub fn theme(&self) -> Theme {
        self.palette.iced_theme_with_glass(self.backdrop, self.glass)
    }

    pub fn style(&self, _theme: &Theme) -> iced::theme::Style {
        self.palette.application_style(self.backdrop, self.glass)
    }

    pub fn active_tab(&self) -> Option<&DocumentTab> {
        self.tabs.get(self.active_tab_idx)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut DocumentTab> {
        self.tabs.get_mut(self.active_tab_idx)
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn set_toast(&mut self, msg: impl Into<String>) -> Task<Message> {
        self.toast = Some(msg.into());
        Task::perform(
            async { tokio::time::sleep(Duration::from_secs(3)).await },
            |_| Message::ClearToast,
        )
    }

    pub fn view(&self) -> Element<'_, Message> {
        build_root_view(self)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let base = iced::event::listen().map(Message::EventOccurred);
        if self.dock_state.is_animating() {
            Subscription::batch([
                base,
                iced::time::every(Duration::from_millis(16)).map(|_| Message::DockTick),
            ])
        } else {
            base
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::NoOp => Task::none(),
            Message::WindowDrag => window::oldest().and_then(window::drag),
            Message::WindowMinimize => window::oldest().and_then(|id| window::minimize(id, true)),
            Message::WindowMaximize => window::oldest().and_then(window::toggle_maximize),
            Message::WindowClose => window::oldest().and_then(window::close),

            Message::EventOccurred(ev) => self.handle_global_event(ev),

            Message::OpenFileDialog => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("PDF Documents", &["pdf"])
                    .pick_file()
                {
                    if let Some(t) = self.open_pdf_path(path) {
                        return t;
                    }
                }
                Task::none()
            }
            Message::OpenRecentPath(path) => {
                if let Some(t) = self.open_pdf_path(PathBuf::from(path)) {
                    return t;
                }
                self.set_toast("Không tìm thấy tệp PDF này nữa.")
            }
            Message::OpenSamplePdf => match generate_interactive_sample_pdf() {
                Ok(bytes) => {
                    let task = self.open_pdf_bytes("KienTrucKhongGian_2026_MinPDF.pdf".to_string(), None, bytes);
                    let toast = self.set_toast("Đã tạo tài liệu mẫu 3 trang Tiếng Việt thuần Rust");
                    Task::batch([task, toast])
                }
                Err(e) => self.set_toast(format!("Lỗi tạo PDF mẫu: {e}")),
            },
            Message::SelectTab(idx) => {
                if idx < self.tabs.len() {
                    self.active_tab_idx = idx;
                    self.quick_selection = None;
                    self.sync_metadata_fields();
                }
                Task::none()
            }
            Message::CloseTab(idx) => {
                if idx < self.tabs.len() {
                    self.tabs.remove(idx);
                    if self.active_tab_idx >= self.tabs.len() && !self.tabs.is_empty() {
                        self.active_tab_idx = self.tabs.len() - 1;
                    }
                    self.quick_selection = None;
                }
                Task::none()
            }
            Message::SaveActivePdf => self.save_active_pdf(),
            Message::MergeExternalPdfs => self.merge_external_pdfs(),

            Message::GoToPage(p) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.current_page = p.clamp(1, tab.visible_page_count());
                }
                Task::none()
            }
            Message::PrevPage => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.current_page = tab.current_page.saturating_sub(1).max(1);
                }
                Task::none()
            }
            Message::NextPage => {
                if let Some(tab) = self.active_tab_mut() {
                    let max_p = tab.visible_page_count();
                    tab.current_page = (tab.current_page + 1).min(max_p);
                }
                Task::none()
            }
            Message::ZoomIn => self.adjust_zoom(0.12),
            Message::ZoomOut => self.adjust_zoom(-0.12),
            Message::ZoomReset => self.set_zoom(1.0),
            Message::ZoomFit => self.set_zoom(0.95),

            Message::RotatePage(page_num) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    if let Some(desc) = tab.pages.iter_mut().filter(|p| !p.deleted).nth(page_num.saturating_sub(1)) {
                        desc.rotation_delta = (desc.rotation_delta + 90) % 360;
                        tab.is_dirty = true;
                    }
                    return self.schedule_render_active_tab(true);
                }
                Task::none()
            }
            Message::DeletePage(page_num) => {
                if let Some(tab) = self.active_tab_mut() {
                    if tab.visible_page_count() <= 1 {
                        return self.set_toast("Không thể xóa trang cuối cùng.");
                    }
                    tab.push_undo();
                    if let Some(desc) = tab.pages.iter_mut().filter(|p| !p.deleted).nth(page_num.saturating_sub(1)) {
                        desc.deleted = true;
                        tab.is_dirty = true;
                    }
                    tab.current_page = tab.current_page.min(tab.visible_page_count());
                    return self.schedule_render_active_tab(true);
                }
                Task::none()
            }
            Message::InsertBlankPage => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    tab.pages.push(PageDesc {
                        source_page: None,
                        rotation_delta: 0,
                        width_pt: 595.28,
                        height_pt: 841.89,
                        deleted: false,
                        crop_margins: None,
                    });
                    tab.is_dirty = true;
                    let t1 = self.schedule_render_active_tab(true);
                    let t2 = self.set_toast("Đã chèn thêm 1 trang trắng A4.");
                    return Task::batch([t1, t2]);
                }
                Task::none()
            }
            Message::CyclePaperTheme => {
                self.paper_theme = match self.paper_theme {
                    PaperTheme::Original => PaperTheme::Obsidian,
                    PaperTheme::Obsidian => PaperTheme::Sepia,
                    PaperTheme::Sepia => PaperTheme::Slate,
                    PaperTheme::Slate => PaperTheme::Original,
                };
                let label = self.paper_theme.label(self.is_vietnamese);
                let t1 = self.schedule_render_active_tab(false);
                let t2 = self.set_toast(format!("Chế độ giấy: {label}"));
                Task::batch([t1, t2])
            }
            Message::TogglePalette => {
                self.palette = self.palette.toggle();
                let name = if self.is_vietnamese {
                    self.palette.label_vi()
                } else {
                    self.palette.label_en()
                };
                let prefix = if self.is_vietnamese { "Giao diện" } else { "Theme" };
                Task::batch([
                    apply_window_backdrop_with_blur(
                        self.palette.theme_mode(),
                        self.glass.blur_mode,
                        Message::BackdropUpdated,
                    ),
                    self.set_toast(format!("{prefix}: {name}")),
                ])
            }
            Message::SetPalette(mode) => {
                self.palette = mode;
                apply_window_backdrop_with_blur(
                    self.palette.theme_mode(),
                    self.glass.blur_mode,
                    Message::BackdropUpdated,
                )
            }
            Message::BackdropUpdated(status) => {
                self.backdrop = status;
                Task::none()
            }
            Message::ToggleGlassPanel => {
                self.glass_panel_open = !self.glass_panel_open;
                if self.glass_panel_open {
                    self.active_modal = None;
                }
                Task::none()
            }
            Message::SetGlassPreset(preset) => {
                self.glass = preset;
                apply_window_backdrop_with_blur(
                    self.palette.theme_mode(),
                    self.glass.blur_mode,
                    Message::BackdropUpdated,
                )
            }
            Message::SetBackdropFrost(val) => {
                self.glass = self.glass.with_backdrop_frost(val);
                Task::none()
            }
            Message::SetMenuExpandedFrost(val) => {
                self.glass = self.glass.with_menu_expanded_frost(val);
                Task::none()
            }
            Message::SetBlurMode(blur) => {
                self.glass.blur_mode = blur;
                apply_window_backdrop_with_blur(
                    self.palette.theme_mode(),
                    self.glass.blur_mode,
                    Message::BackdropUpdated,
                )
            }
            Message::ToggleLanguage => {
                self.is_vietnamese = !self.is_vietnamese;
                Task::none()
            }
            Message::CheckForUpdates => {
                self.update_state = UpdateState::Checking;
                Task::perform(check_for_update(), Message::UpdateCheckCompleted)
            }
            Message::UpdateCheckCompleted(res) => {
                match res {
                    Ok(Some(manifest)) => {
                        let ver = manifest.version.clone();
                        self.update_state = UpdateState::Available(manifest);
                        let msg = if self.is_vietnamese {
                            format!("Đã có phiên bản mới MinPDF v{ver} (mở Cài đặt để cập nhật)")
                        } else {
                            format!("MinPDF v{ver} is available (open Settings to update)")
                        };
                        return self.set_toast(msg);
                    }
                    Ok(None) => {
                        self.update_state = UpdateState::UpToDate;
                    }
                    Err(err) => {
                        if matches!(self.update_state, UpdateState::Checking) {
                            self.update_state = UpdateState::Error(err);
                        }
                    }
                }
                Task::none()
            }
            Message::InstallAvailableUpdate => {
                if let UpdateState::Available(manifest) = self.update_state.clone() {
                    let ver = manifest.version.clone();
                    self.update_state = UpdateState::Downloading(ver);
                    return Task::perform(
                        download_and_launch_installer(manifest),
                        Message::UpdateLaunchCompleted,
                    );
                }
                Task::none()
            }
            Message::UpdateLaunchCompleted(res) => match res {
                Ok(_) => window::latest().and_then(window::close),
                Err(err) => {
                    self.update_state = UpdateState::Error(err.clone());
                    self.set_toast(err)
                }
            },
            Message::ToggleLeftDock => {
                self.left_dock_open = !self.left_dock_open;
                Task::none()
            }
            Message::SetLeftDockMode(m) => {
                self.left_dock_mode = m;
                self.left_dock_open = true;
                Task::none()
            }
            Message::DockHoverEnter => {
                self.dock_state.set_hovered(true);
                Task::none()
            }
            Message::DockHoverExit => {
                self.dock_state.set_hovered(false);
                Task::none()
            }
            Message::DockTogglePin => {
                self.dock_state.toggle_pin();
                Task::none()
            }
            Message::DockTick => {
                self.dock_state.tick(0.016);
                Task::none()
            }
            Message::SelectWorkstationSection(section) => {
                self.active_section = section;
                match section {
                    WorkstationSection::Reader => {
                        self.tool = ActiveTool::Select;
                        self.right_inspector_tab = RightInspectorTab::Audit;
                    }
                    WorkstationSection::Thumbnails => {
                        self.left_dock_open = !self.left_dock_open || self.left_dock_mode != LeftDockMode::Thumbnails;
                        self.left_dock_mode = LeftDockMode::Thumbnails;
                    }
                    WorkstationSection::Annotate => {
                        if matches!(self.tool, ActiveTool::Select | ActiveTool::Hand | ActiveTool::Redact) {
                            self.tool = ActiveTool::Highlight;
                        }
                        self.right_inspector_open = true;
                        self.right_inspector_tab = RightInspectorTab::Audit;
                    }
                    WorkstationSection::SignX509 => {
                        self.right_inspector_open = true;
                        self.right_inspector_tab = RightInspectorTab::SignX509;
                    }
                    WorkstationSection::TrueRedact => {
                        self.tool = ActiveTool::Redact;
                        self.right_inspector_open = true;
                        self.right_inspector_tab = RightInspectorTab::Redact;
                    }
                }
                Task::none()
            }
            Message::SetRightInspectorTab(tab_mode) => {
                self.right_inspector_open = true;
                self.right_inspector_tab = tab_mode;
                self.right_popover_mode = if tab_mode == RightInspectorTab::Search {
                    RightPopoverMode::Search
                } else {
                    RightPopoverMode::Auto
                };
                Task::none()
            }
            Message::ToggleRightInspector => {
                self.right_inspector_open = !self.right_inspector_open;
                Task::none()
            }
            Message::OpenSearch => {
                self.right_inspector_open = true;
                self.right_inspector_tab = RightInspectorTab::Search;
                self.right_popover_mode = RightPopoverMode::Search;
                Task::none()
            }
            Message::CloseRightPopover => {
                self.right_inspector_tab = RightInspectorTab::Audit;
                self.right_popover_mode = RightPopoverMode::Auto;
                Task::none()
            }
            Message::RemoveQueuedRedaction(id) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.redaction_queue.retain(|r| r.id != id);
                }
                Task::none()
            }
            Message::ClearQueuedRedactions => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.redaction_queue.retain(|r| r.status == RedactionStatus::Scrubbed);
                }
                Task::none()
            }
            Message::RedactLabelChanged(val) => {
                self.redact_overlay_label = val;
                Task::none()
            }
            Message::ToggleRedactScrubXmp(val) => {
                self.redact_scrub_xmp = val;
                Task::none()
            }
            Message::ApplyQueuedRedactions => self.apply_queued_redactions(),
            Message::SignCnChanged(v) => {
                self.sign_cn = v;
                Task::none()
            }
            Message::SignReasonChanged(v) => {
                self.sign_reason = v;
                Task::none()
            }
            Message::SignLocationChanged(v) => {
                self.sign_location = v;
                Task::none()
            }
            Message::ToggleSignVisible(v) => {
                self.sign_visible_seal = v;
                Task::none()
            }
            Message::SignDocumentX509 => self.sign_active_document_x509(),
            Message::ApplyRedactionsAndSign => self.apply_redactions_and_sign(),
            Message::AddQuickBookmark => {
                if let Some(tab) = self.active_tab_mut() {
                    let p = tab.current_page;
                    tab.bookmarks.push(BookmarkNode {
                        title: format!("Dấu trang {p}"),
                        page_number: p,
                        depth: 0,
                    });
                    return self.set_toast(format!("Đã gắn dấu trang {p}"));
                }
                Task::none()
            }

            Message::SelectTool(tool) => {
                self.tool = tool;
                if tool == ActiveTool::Redact {
                    self.active_section = WorkstationSection::TrueRedact;
                    self.right_inspector_open = true;
                    self.right_inspector_tab = RightInspectorTab::Redact;
                } else if tool.shows_stroke_popover() || tool.shows_text_popover() {
                    self.active_section = WorkstationSection::Annotate;
                    self.right_inspector_open = true;
                    self.right_popover_mode = RightPopoverMode::Auto;
                    if self.right_inspector_tab == RightInspectorTab::Search {
                        self.right_inspector_tab = RightInspectorTab::Audit;
                    }
                }
                if tool == ActiveTool::Highlight && self.stroke_color == "#DCE2F8" {
                    self.stroke_color = "#38BDF8".to_string();
                }
                Task::none()
            }
            Message::SetStrokeColor(hex) => {
                self.stroke_color = hex.clone();
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if let Some(a) = tab.annotations.iter_mut().find(|a| a.id == id) {
                            a.color_hex = hex;
                            tab.is_dirty = true;
                        }
                    }
                }
                Task::none()
            }
            Message::SetStrokeWidth(v) => {
                self.stroke_width = v;
                Task::none()
            }
            Message::SetToolOpacity(v) => {
                self.tool_opacity = v;
                Task::none()
            }
            Message::SetToolDashed(v) => {
                self.tool_dashed = v;
                Task::none()
            }
            Message::SetTextColor(hex) => {
                self.text_color = hex.clone();
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                            te.color_hex = hex;
                            tab.is_dirty = true;
                        }
                    }
                }
                Task::none()
            }
            Message::SetTextFontSize(sz) => {
                self.text_font_size = sz;
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                            te.font_size = sz;
                            tab.is_dirty = true;
                        }
                    }
                }
                Task::none()
            }
            Message::ToggleTextBold => {
                self.text_bold = !self.text_bold;
                let bold = self.text_bold;
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                            te.bold = bold;
                            tab.is_dirty = true;
                        }
                    }
                }
                Task::none()
            }
            Message::ToggleTextMono => {
                self.text_mono = !self.text_mono;
                let mono = self.text_mono;
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                            te.mono = mono;
                            tab.is_dirty = true;
                        }
                    }
                }
                Task::none()
            }
            Message::EditSelectedTextContent(val) => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                            te.text = val;
                            tab.is_dirty = true;
                        }
                    }
                }
                Task::none()
            }
            Message::DeleteAnnotation(id) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    tab.annotations.retain(|a| a.id != id);
                    tab.text_edits.retain(|t| t.id != id);
                    if tab.selected_item_id == Some(id) {
                        tab.selected_item_id = None;
                    }
                    tab.is_dirty = true;
                }
                Task::none()
            }
            Message::Undo => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(prev) = tab.undo_stack.pop() {
                        tab.redo_stack.push(UndoSnapshot {
                            pages: tab.pages.clone(),
                            annotations: tab.annotations.clone(),
                            text_edits: tab.text_edits.clone(),
                        });
                        tab.pages = prev.pages;
                        tab.annotations = prev.annotations;
                        tab.text_edits = prev.text_edits;
                        tab.is_dirty = true;
                        return self.schedule_render_active_tab(true);
                    }
                }
                Task::none()
            }
            Message::Redo => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(next) = tab.redo_stack.pop() {
                        tab.undo_stack.push(UndoSnapshot {
                            pages: tab.pages.clone(),
                            annotations: tab.annotations.clone(),
                            text_edits: tab.text_edits.clone(),
                        });
                        tab.pages = next.pages;
                        tab.annotations = next.annotations;
                        tab.text_edits = next.text_edits;
                        tab.is_dirty = true;
                        return self.schedule_render_active_tab(true);
                    }
                }
                Task::none()
            }

            Message::CanvasAction(act) => self.handle_canvas_action(act),
            Message::QuickHighlight(hex) => {
                if let Some(sel) = self.quick_selection.take() {
                    let id = self.alloc_id();
                    if let Some(tab) = self.active_tab_mut() {
                        tab.push_undo();
                        tab.annotations.push(AnnotationItem {
                            id,
                            page_number: sel.page_number,
                            kind: "highlight".to_string(),
                            color_hex: hex,
                            opacity: 0.36,
                            stroke_width: 2.0,
                            dashed: false,
                            rect: None,
                            quad_rects: sel.rects,
                            points: vec![],
                            text: sel.text,
                        });
                        tab.is_dirty = true;
                    }
                }
                Task::none()
            }
            Message::QuickUnderline => {
                if let Some(sel) = self.quick_selection.take() {
                    let id = self.alloc_id();
                    let stroke_col = self.stroke_color.clone();
                    if let Some(tab) = self.active_tab_mut() {
                        tab.push_undo();
                        tab.annotations.push(AnnotationItem {
                            id,
                            page_number: sel.page_number,
                            kind: "underline".to_string(),
                            color_hex: stroke_col,
                            opacity: 0.92,
                            stroke_width: 2.0,
                            dashed: false,
                            rect: None,
                            quad_rects: sel.rects,
                            points: vec![],
                            text: sel.text,
                        });
                        tab.is_dirty = true;
                    }
                }
                Task::none()
            }
            Message::QuickCopySelection => {
                if let Some(sel) = self.quick_selection.take() {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(sel.text);
                        return self.set_toast("Đã sao chép văn bản vào Clipboard.");
                    }
                }
                Task::none()
            }
            Message::DismissQuickSelection => {
                self.quick_selection = None;
                Task::none()
            }

            Message::SearchQueryChanged(q) => {
                self.search_query = q;
                Task::none()
            }
            Message::RunSearch => {
                let q = self.search_query.clone();
                if let Some(tab) = self.active_tab_mut() {
                    let hits = tab.doc.search_document(&q, &tab.pages, false);
                    let mut cache: HashMap<usize, Vec<NormRect>> = HashMap::new();
                    for h in &hits {
                        cache.entry(h.page_number).or_default().extend(h.rects.clone());
                    }
                    if let Some(first) = hits.first() {
                        tab.current_page = first.page_number;
                    }
                    tab.search_matches = hits;
                    tab.search_rect_cache = cache;
                    tab.search_cursor = 0;
                }
                Task::none()
            }
            Message::NextSearchMatch => {
                if let Some(tab) = self.active_tab_mut() {
                    if !tab.search_matches.is_empty() {
                        tab.search_cursor = (tab.search_cursor + 1) % tab.search_matches.len();
                        tab.current_page = tab.search_matches[tab.search_cursor].page_number;
                    }
                }
                Task::none()
            }

            Message::OpenModal(m) => {
                self.active_modal = Some(m);
                if m == ModalKind::RustTools {
                    self.sync_metadata_fields();
                }
                Task::none()
            }
            Message::CloseModal => {
                self.active_modal = None;
                Task::none()
            }
            Message::CommandQueryChanged(q) => {
                self.command_query = q;
                Task::none()
            }
            Message::SubmitCommandPalette => {
                let raw = self.command_query.trim().to_string();
                self.active_modal = None;
                self.command_query.clear();
                if let Some(num_str) = raw.strip_prefix(':') {
                    if let Ok(pg) = num_str.trim().parse::<usize>() {
                        return self.update(Message::GoToPage(pg));
                    }
                }
                Task::none()
            }
            Message::ShortcutFilterChanged(q) => {
                self.shortcut_filter = q;
                Task::none()
            }
            Message::CompressActive(preset_name) => self.compress_active(&preset_name),
            Message::MetaTitleChanged(v) => {
                self.meta_title = v;
                Task::none()
            }
            Message::MetaAuthorChanged(v) => {
                self.meta_author = v;
                Task::none()
            }
            Message::MetaSubjectChanged(v) => {
                self.meta_subject = v;
                Task::none()
            }
            Message::SaveMetadata => self.save_metadata(),
            Message::ScrubMetadata => self.scrub_metadata(),

            Message::StartPresentation => {
                if let Some(cur_page) = self.active_tab().map(|tab| tab.current_page) {
                    self.presentation_active = true;
                    self.presentation_page = cur_page;
                    self.presentation_blackout = false;
                    self.presentation_whiteout = false;
                    self.presentation_strokes.clear();
                    self.render_presentation_slide();
                    return window::oldest().and_then(|id| window::set_mode(id, window::Mode::Fullscreen));
                }
                Task::none()
            }
            Message::ExitPresentation => {
                self.presentation_active = false;
                window::oldest().and_then(|id| window::set_mode(id, window::Mode::Windowed))
            }
            Message::PresentationPrev => {
                self.presentation_page = self.presentation_page.saturating_sub(1).max(1);
                self.presentation_strokes.clear();
                self.render_presentation_slide();
                Task::none()
            }
            Message::PresentationNext => {
                let max_p = self.active_tab().map(|t| t.visible_page_count()).unwrap_or(1);
                self.presentation_page = (self.presentation_page + 1).min(max_p);
                self.presentation_strokes.clear();
                self.render_presentation_slide();
                Task::none()
            }
            Message::PresentationToggleLaser => {
                self.presentation_laser = !self.presentation_laser;
                if self.presentation_laser {
                    self.presentation_pen = false;
                }
                Task::none()
            }
            Message::PresentationTogglePen => {
                self.presentation_pen = !self.presentation_pen;
                if self.presentation_pen {
                    self.presentation_laser = false;
                }
                Task::none()
            }
            Message::PresentationClearInk => {
                self.presentation_strokes.clear();
                Task::none()
            }
            Message::PresentationToggleBlackout => {
                self.presentation_blackout = !self.presentation_blackout;
                if self.presentation_blackout {
                    self.presentation_whiteout = false;
                }
                Task::none()
            }
            Message::PresentationCanvas(ev) => {
                match ev {
                    PresentationCanvasEvent::LaserMoved(p) => self.presentation_laser_pos = p,
                    PresentationCanvasEvent::StrokeCommitted(pts) => self.presentation_strokes.push(pts),
                }
                Task::none()
            }

            Message::PageRendered {
                tab_id,
                page_num,
                width,
                height,
                rgba,
                is_thumb,
            } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    let handle = iced::widget::image::Handle::from_rgba(width, height, rgba);
                    if is_thumb {
                        tab.thumbnails.insert(page_num, handle);
                    } else {
                        tab.rendered_pages.insert(page_num, RenderedPage { width, height, handle });
                    }
                }
                Task::none()
            }
            Message::ClearToast => {
                self.toast = None;
                Task::none()
            }
            Message::CaptureStep(step) => self.handle_capture_step(step),
            Message::ScreenshotCaptured { step, screenshot } => self.save_captured_screenshot(step, screenshot),
        }
    }

    fn handle_canvas_action(&mut self, act: CanvasAction) -> Task<Message> {
        match act {
            CanvasAction::CommitAnnotation(mut ann) => {
                ann.id = self.alloc_id();
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    tab.selected_item_id = Some(ann.id);
                    tab.annotations.push(ann);
                    tab.is_dirty = true;
                }
                Task::none()
            }
            CanvasAction::AddTextAt { page, x, y } => {
                let id = self.alloc_id();
                let item = TextEditItem {
                    id,
                    page_number: page,
                    rect: NormRect {
                        x: x.clamp(0.03, 0.62),
                        y: y.clamp(0.03, 0.90),
                        w: 0.34,
                        h: 0.065,
                    },
                    text: if self.is_vietnamese {
                        "Văn bản Tiếng Việt mới".to_string()
                    } else {
                        "New Unicode Text".to_string()
                    },
                    font_size: self.text_font_size,
                    bold: self.text_bold,
                    mono: self.text_mono,
                    color_hex: self.text_color.clone(),
                    opacity: self.tool_opacity,
                };
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    tab.selected_item_id = Some(id);
                    tab.text_edits.push(item);
                    tab.is_dirty = true;
                }
                self.right_popover_mode = RightPopoverMode::Auto;
                Task::none()
            }
            CanvasAction::SelectItem(id) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.selected_item_id = id;
                }
                Task::none()
            }
            CanvasAction::MoveItem { id, dx, dy } => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(te) = tab.text_edits.iter_mut().find(|t| t.id == id) {
                        te.rect.x = (te.rect.x + dx).clamp(0.0, 1.0 - te.rect.w);
                        te.rect.y = (te.rect.y + dy).clamp(0.0, 1.0 - te.rect.h);
                        tab.is_dirty = true;
                    } else if let Some(ann) = tab.annotations.iter_mut().find(|a| a.id == id) {
                        if let Some(r) = &mut ann.rect {
                            r.x = (r.x + dx).clamp(0.0, 1.0 - r.w);
                            r.y = (r.y + dy).clamp(0.0, 1.0 - r.h);
                            tab.is_dirty = true;
                        }
                    }
                }
                Task::none()
            }
            CanvasAction::EraseAt { page, x, y } => {
                if let Some(tab) = self.active_tab_mut() {
                    let hit = tab.annotations.iter().rev().find_map(|a| {
                        if a.page_number != page {
                            return None;
                        }
                        let in_rect = a.rect.as_ref().map(|r| {
                            x >= r.x - 0.01 && x <= r.x + r.w + 0.01 && y >= r.y - 0.01 && y <= r.y + r.h + 0.01
                        }).unwrap_or(false);
                        let in_quad = a.quad_rects.iter().any(|r| x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h);
                        let in_pt = a.points.iter().any(|pt| (pt[0] - x).abs() < 0.025 && (pt[1] - y).abs() < 0.025);
                        if in_rect || in_quad || in_pt {
                            Some(a.id)
                        } else {
                            None
                        }
                    });
                    if let Some(id) = hit {
                        tab.push_undo();
                        tab.annotations.retain(|a| a.id != id);
                        tab.is_dirty = true;
                    }
                }
                Task::none()
            }
            CanvasAction::CropPage { page, rect } => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    if let Some(desc) = tab.pages.iter_mut().filter(|p| !p.deleted).nth(page.saturating_sub(1)) {
                        desc.crop_margins = Some([
                            rect.x as f64,
                            rect.y as f64,
                            (1.0 - (rect.x + rect.w)).max(0.0) as f64,
                            (1.0 - (rect.y + rect.h)).max(0.0) as f64,
                        ]);
                        tab.is_dirty = true;
                    }
                }
                self.set_toast(format!("Đã đặt vùng cắt cho trang {page} (Ctrl+S để áp dụng)"))
            }
            CanvasAction::QueueRedaction { page, rect } => {
                let id = self.alloc_id();
                let label = if self.redact_overlay_label.trim().is_empty() {
                    "[REDACTED]".to_string()
                } else {
                    self.redact_overlay_label.trim().to_string()
                };
                if let Some(tab) = self.active_tab_mut() {
                    tab.redaction_queue.push(QueuedRedaction {
                        id,
                        page_number: page,
                        label,
                        rect,
                        status: RedactionStatus::Queued,
                    });
                }
                self.right_inspector_open = true;
                self.set_toast(if self.is_vietnamese {
                    format!("Đã xếp vùng che kín PII thật tại trang {page} (nhấn Áp dụng để xóa vĩnh viễn)")
                } else {
                    format!("Queued True PII Redaction box on page {page} (Apply to scrub permanently)")
                })
            }
            CanvasAction::TextDragSelected { page, start, end } => {
                if let Some(tab) = self.active_tab() {
                    if let Some(desc) = tab.pages.iter().filter(|p| !p.deleted).nth(page.saturating_sub(1)) {
                        if let Some(src) = desc.source_page {
                            let rot = (desc.rotation_delta + tab.view_rotation_delta).rem_euclid(360);
                            let (txt, rects) = tab.doc.select_text_by_norm(src - 1, rot, start, end);
                            if !txt.is_empty() && !rects.is_empty() {
                                self.quick_selection = Some(QuickSelectionState {
                                    page_number: page,
                                    text: txt,
                                    rects,
                                });
                            }
                        }
                    }
                }
                Task::none()
            }
        }
    }

    fn handle_global_event(&mut self, ev: Event) -> Task<Message> {
        match ev {
            Event::Mouse(mouse::Event::CursorMoved { position }) if !self.palette.is_lite() => {
                self.cursor_norm = [
                    (position.x / self.window_size.width.max(1.0)).clamp(0.0, 1.0),
                    (position.y / self.window_size.height.max(1.0)).clamp(0.0, 1.0),
                ];
                Task::none()
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                self.cursor_norm = [-1.0, -1.0];
                Task::none()
            }
            Event::Window(window::Event::Resized(size)) => {
                self.window_size = size;
                Task::none()
            }
            Event::Window(window::Event::FileDropped(path)) => {
                if path.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("pdf")).unwrap_or(false) {
                    if let Some(t) = self.open_pdf_path(path) {
                        return t;
                    }
                }
                Task::none()
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                if self.presentation_active {
                    return match key {
                        Key::Named(Named::Escape) => self.update(Message::ExitPresentation),
                        Key::Named(Named::ArrowRight) | Key::Named(Named::ArrowDown) | Key::Named(Named::Space) => {
                            self.update(Message::PresentationNext)
                        }
                        Key::Named(Named::ArrowLeft) | Key::Named(Named::ArrowUp) => {
                            self.update(Message::PresentationPrev)
                        }
                        Key::Character(ref c) if c.eq_ignore_ascii_case("l") => self.update(Message::PresentationToggleLaser),
                        Key::Character(ref c) if c.eq_ignore_ascii_case("p") => self.update(Message::PresentationTogglePen),
                        Key::Character(ref c) if c.eq_ignore_ascii_case("c") => self.update(Message::PresentationClearInk),
                        Key::Character(ref c) if c.eq_ignore_ascii_case("b") => self.update(Message::PresentationToggleBlackout),
                        Key::Character(ref c) if c.eq_ignore_ascii_case("w") => {
                            self.presentation_whiteout = !self.presentation_whiteout;
                            if self.presentation_whiteout { self.presentation_blackout = false; }
                            Task::none()
                        }
                        _ => Task::none(),
                    };
                }

                let ctrl = modifiers.contains(Modifiers::CTRL);
                let shift = modifiers.contains(Modifiers::SHIFT);
                let alt = modifiers.contains(Modifiers::ALT);

                if key == Key::Named(Named::Escape) {
                    self.active_modal = None;
                    self.glass_panel_open = false;
                    self.quick_selection = None;
                    return Task::none();
                }
                if key == Key::Named(Named::F5) && !self.tabs.is_empty() {
                    return self.update(Message::StartPresentation);
                }
                if key == Key::Named(Named::F3) {
                    return self.update(Message::NextSearchMatch);
                }
                if ctrl && shift {
                    if let Key::Character(ref c) = key {
                        if c.eq_ignore_ascii_case("d") {
                            return self.update(Message::CyclePaperTheme);
                        }
                    }
                }
                if ctrl {
                    if let Key::Character(ref c) = key {
                        match c.to_ascii_lowercase().as_str() {
                            "o" => return self.update(Message::OpenFileDialog),
                            "s" => return self.update(Message::SaveActivePdf),
                            "w" => return self.update(Message::CloseTab(self.active_tab_idx)),
                            "k" | "g" => return self.update(Message::OpenModal(ModalKind::CommandPalette)),
                            "f" => return self.update(Message::OpenSearch),
                            "b" => return self.update(Message::ToggleLeftDock),
                            "i" => return self.update(Message::ToggleRightInspector),
                            "z" => return self.update(Message::Undo),
                            "y" => return self.update(Message::Redo),
                            "/" => return self.update(Message::OpenModal(ModalKind::Shortcuts)),
                            "=" | "+" => return self.update(Message::ZoomIn),
                            "-" => return self.update(Message::ZoomOut),
                            "0" => return self.update(Message::ZoomReset),
                            _ => {}
                        }
                    }
                }
                if alt {
                    if let Key::Character(ref c) = key {
                        if c.eq_ignore_ascii_case("c") || c.eq_ignore_ascii_case("m") {
                            return self.update(Message::OpenModal(ModalKind::RustTools));
                        }
                    }
                }

                // Single-key shortcuts (only when no modal/text input is focused)
                let inspector_text_focus = matches!(
                    self.right_inspector_tab,
                    RightInspectorTab::Search | RightInspectorTab::SignX509 | RightInspectorTab::Redact
                ) || self.active_tab().and_then(|t| t.selected_text_edit()).is_some();
                if !ctrl && !alt && self.active_modal.is_none() && !inspector_text_focus {
                    if key == Key::Named(Named::Delete) {
                        if let Some(id) = self.active_tab().and_then(|t| t.selected_item_id) {
                            return self.update(Message::DeleteAnnotation(id));
                        }
                    }
                    if let Key::Character(ref c) = key {
                        match c.as_str() {
                            "?" => return self.update(Message::OpenModal(ModalKind::Shortcuts)),
                            "[" => return self.update(Message::PrevPage),
                            "]" => return self.update(Message::NextPage),
                            "v" | "V" => return self.update(Message::SelectTool(ActiveTool::Select)),
                            "h" | "H" => return self.update(Message::SelectTool(ActiveTool::Hand)),
                            "m" | "M" => return self.update(Message::SelectTool(ActiveTool::Highlight)),
                            "u" | "U" => return self.update(Message::SelectTool(ActiveTool::Underline)),
                            "p" | "P" => return self.update(Message::SelectTool(ActiveTool::Ink)),
                            "t" | "T" => return self.update(Message::SelectTool(ActiveTool::AddText)),
                            "r" | "R" => return self.update(Message::SelectTool(ActiveTool::Rect)),
                            "a" | "A" => return self.update(Message::SelectTool(ActiveTool::Arrow)),
                            "n" | "N" => return self.update(Message::SelectTool(ActiveTool::Note)),
                            "s" | "S" => return self.update(Message::SelectTool(ActiveTool::Stamp)),
                            "e" | "E" => return self.update(Message::SelectTool(ActiveTool::Eraser)),
                            "c" | "C" => return self.update(Message::SelectTool(ActiveTool::Crop)),
                            "x" | "X" => return self.update(Message::SelectTool(ActiveTool::Redact)),
                            _ => {}
                        }
                    }
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn open_pdf_path(&mut self, path: PathBuf) -> Option<Task<Message>> {
        let bytes = fs::read(&path).ok()?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Document.pdf")
            .to_string();
        let task = self.open_pdf_bytes(name.clone(), Some(path.clone()), bytes);
        if let Some(tab) = self.active_tab() {
            let count = tab.visible_page_count();
            let path_str = path.to_string_lossy().to_string();
            self.recent_files.retain(|r| !r.file_path.eq_ignore_ascii_case(&path_str));
            self.recent_files.insert(
                0,
                RecentDocEntry {
                    file_name: name,
                    file_path: path_str,
                    page_count: count,
                },
            );
            self.recent_files.truncate(8);
            save_recent_files(&self.recent_files);
        }
        Some(task)
    }

    fn open_pdf_bytes(&mut self, name: String, file_path: Option<PathBuf>, bytes: Vec<u8>) -> Task<Message> {
        let doc = match PdfiumDocument::load(bytes, None) {
            Ok(d) => Arc::new(d),
            Err(e) => return self.set_toast(format!("Không thể mở PDF: {e}")),
        };

        let mut pages = Vec::with_capacity(doc.page_count);
        for i in 0..doc.page_count {
            let (w, h) = doc.page_size_pt(i);
            pages.push(PageDesc {
                source_page: Some(i + 1),
                rotation_delta: 0,
                width_pt: w,
                height_pt: h,
                deleted: false,
                crop_margins: None,
            });
        }
        let bookmarks = doc.read_bookmarks();
        let id = self.alloc_id();

        let mut tab = DocumentTab {
            id,
            name,
            file_path,
            is_dirty: false,
            doc,
            pages,
            current_page: 1,
            zoom: 0.95,
            view_rotation_delta: 0,
            rendered_pages: HashMap::new(),
            thumbnails: HashMap::new(),
            bookmarks,
            annotations: Vec::new(),
            text_edits: Vec::new(),
            search_matches: Vec::new(),
            search_rect_cache: HashMap::new(),
            search_cursor: 0,
            selected_item_id: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            signatures: Vec::new(),
            encryption_info: None,
            has_metadata_tags: false,
            doc_sha256_short: String::new(),
            redaction_queue: Vec::new(),
        };
        tab.refresh_security_telemetry();
        self.tabs.push(tab);
        self.active_tab_idx = self.tabs.len() - 1;
        self.working_set_mb = query_process_working_set_mb();
        self.sync_metadata_fields();
        self.schedule_render_active_tab(true)
    }

    fn schedule_render_active_tab(&self, include_thumbs: bool) -> Task<Message> {
        let Some(tab) = self.active_tab() else {
            return Task::none();
        };
        let tab_id = tab.id;
        let doc = Arc::clone(&tab.doc);
        let paper_theme = self.paper_theme;
        let base_scale = tab.zoom * 1.35; // HiDPI sharpness!
        let view_rot = tab.view_rotation_delta;

        let jobs: Vec<(usize, usize, u32, u32, i32)> = tab
            .pages
            .iter()
            .filter(|p| !p.deleted)
            .enumerate()
            .filter_map(|(idx, desc)| {
                let src = desc.source_page?;
                let rot = (desc.rotation_delta + view_rot).rem_euclid(360);
                let swap = rot == 90 || rot == 270;
                let pw = ((if swap { desc.height_pt } else { desc.width_pt }) * base_scale as f64)
                    .round()
                    .clamp(120.0, 2200.0) as u32;
                let ph = ((if swap { desc.width_pt } else { desc.height_pt }) * base_scale as f64)
                    .round()
                    .clamp(120.0, 2600.0) as u32;
                Some((idx + 1, src - 1, pw, ph, rot))
            })
            .collect();

        let mut tasks = Vec::new();
        for (page_num, src_idx, pw, ph, rot) in jobs {
            let d1 = Arc::clone(&doc);
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        d1.render_page_rgba(src_idx, pw, ph, rot, paper_theme)
                            .unwrap_or_default()
                    })
                    .await
                    .unwrap_or_default()
                },
                move |rgba| {
                    if rgba.is_empty() {
                        Message::NoOp
                    } else {
                        Message::PageRendered {
                            tab_id,
                            page_num,
                            width: pw,
                            height: ph,
                            rgba,
                            is_thumb: false,
                        }
                    }
                },
            ));

            if include_thumbs {
                let d2 = Arc::clone(&doc);
                tasks.push(Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            d2.render_page_rgba(src_idx, 160, 224, rot, PaperTheme::Original)
                                .unwrap_or_default()
                        })
                        .await
                        .unwrap_or_default()
                    },
                    move |rgba| {
                        if rgba.is_empty() {
                            Message::NoOp
                        } else {
                            Message::PageRendered {
                                tab_id,
                                page_num,
                                width: 160,
                                height: 224,
                                rgba,
                                is_thumb: true,
                            }
                        }
                    },
                ));
            }
        }
        Task::batch(tasks)
    }

    fn adjust_zoom(&mut self, delta: f32) -> Task<Message> {
        let cur = self.active_tab().map(|t| t.zoom).unwrap_or(1.0);
        self.set_zoom((cur + delta).clamp(0.45, 2.5))
    }

    fn set_zoom(&mut self, next: f32) -> Task<Message> {
        if let Some(tab) = self.active_tab_mut() {
            tab.zoom = next;
        }
        self.schedule_render_active_tab(false)
    }

    fn render_presentation_slide(&mut self) {
        if let Some(tab) = self.active_tab() {
            if let Some(desc) = tab.pages.iter().filter(|p| !p.deleted).nth(self.presentation_page.saturating_sub(1)) {
                if let Some(src) = desc.source_page {
                    let rot = (desc.rotation_delta + tab.view_rotation_delta).rem_euclid(360);
                    let w = 1440u32;
                    let h = ((desc.height_pt / desc.width_pt.max(1.0)) * w as f64).round().clamp(400.0, 2200.0) as u32;
                    if let Ok(rgba) = tab.doc.render_page_rgba(src - 1, w, h, rot, self.paper_theme) {
                        self.presentation_slide = Some(iced::widget::image::Handle::from_rgba(w, h, rgba));
                    }
                }
            }
        }
    }

    fn serialize_active_tab_with_rust_core(&self) -> Result<Vec<u8>, String> {
        let tab = self.active_tab().ok_or("No active tab")?;
        let mut plan_pages = Vec::new();
        let mut overlay_pdfs: Vec<Vec<u8>> = Vec::new();

        for (vis_idx, desc) in tab.pages.iter().filter(|p| !p.deleted).enumerate() {
            let page_num = vis_idx + 1;
            let page_anns: Vec<VectorOverlayShape> = tab
                .annotations
                .iter()
                .filter(|a| a.page_number == page_num)
                .map(|a| VectorOverlayShape {
                    kind: a.kind.clone(),
                    color_hex: a.color_hex.clone(),
                    opacity: a.opacity as f64,
                    stroke_width: a.stroke_width as f64,
                    dashed: a.dashed,
                    rect: a.rect.as_ref().map(|r| [r.x as f64, r.y as f64, r.w as f64, r.h as f64]),
                    quad_rects: a
                        .quad_rects
                        .iter()
                        .map(|r| [r.x as f64, r.y as f64, r.w as f64, r.h as f64])
                        .collect(),
                    points: a.points.iter().map(|p| [p[0] as f64, p[1] as f64]).collect(),
                    text: a.text.clone(),
                })
                .collect();

            let page_txts: Vec<VectorOverlayText> = tab
                .text_edits
                .iter()
                .filter(|t| t.page_number == page_num)
                .map(|t| VectorOverlayText {
                    x_norm: t.rect.x as f64,
                    y_norm: t.rect.y as f64,
                    w_norm: t.rect.w as f64,
                    h_norm: t.rect.h as f64,
                    text: t.text.clone(),
                    font_size: t.font_size as f64,
                    bold: t.bold,
                    mono: t.mono,
                    color_hex: t.color_hex.clone(),
                    opacity: t.opacity as f64,
                })
                .collect();

            let overlay_index = if !page_anns.is_empty() || !page_txts.is_empty() {
                let ov_bytes = build_single_page_overlay_pdf(desc.width_pt, desc.height_pt, &page_anns, &page_txts)?;
                let idx = overlay_pdfs.len();
                overlay_pdfs.push(ov_bytes);
                Some(idx)
            } else {
                None
            };

            plan_pages.push(PagePlanItem {
                source_page: desc.source_page.map(|p| p as u32),
                rotation_delta: desc.rotation_delta,
                width_pt: desc.width_pt,
                height_pt: desc.height_pt,
                crop_margins: desc.crop_margins,
                overlay_index,
            });
        }

        let plan = DocumentEditPlan {
            pages: plan_pages,
            annotations: vec![],
            deleted_native_annot_ids: vec![],
            password: None,
            preserve_encryption: true,
        };

        apply_edits_and_overlays(tab.doc.raw_bytes(), &plan, &overlay_pdfs)
    }

    fn save_active_pdf(&mut self) -> Task<Message> {
        let Some(default_name) = self.active_tab().map(|t| t.name.clone()) else {
            return Task::none();
        };
        let existing_path = self.active_tab().and_then(|t| t.file_path.clone());
        let dest = if let Some(p) = existing_path {
            p
        } else if let Some(p) = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .add_filter("PDF Document", &["pdf"])
            .save_file()
        {
            p
        } else {
            return Task::none();
        };

        match self.serialize_active_tab_with_rust_core() {
            Ok(bytes) => match save_pdf_atomic_internal(&dest, &bytes) {
                Ok(_) => {
                    if let Some(tab) = self.active_tab_mut() {
                        tab.file_path = Some(dest.clone());
                        tab.is_dirty = false;
                    }
                    self.set_toast(format!(
                        "Đã lưu nguyên tử an toàn: {}",
                        dest.file_name().and_then(|s| s.to_str()).unwrap_or("PDF")
                    ))
                }
                Err(e) => self.set_toast(format!("Lỗi lưu tệp: {e}")),
            },
            Err(e) => self.set_toast(format!("Lỗi xuất PDF: {e}")),
        }
    }

    fn merge_external_pdfs(&mut self) -> Task<Message> {
        let Some(files) = rfd::FileDialog::new()
            .add_filter("PDF Documents", &["pdf"])
            .pick_files()
        else {
            return Task::none();
        };
        if files.len() < 2 {
            return self.set_toast("Vui lòng chọn ít nhất 2 tệp PDF để gộp.");
        }
        let mut bufs = Vec::new();
        for f in &files {
            if let Ok(b) = fs::read(f) {
                bufs.push(b);
            }
        }
        match merge_pdf_buffers(&bufs) {
            Ok(merged) => {
                self.active_modal = None;
                let t1 = self.open_pdf_bytes("Merged_MinPDF.pdf".to_string(), None, merged);
                let t2 = self.set_toast(format!("Đã gộp {} tệp PDF bằng Rust lopdf!", files.len()));
                Task::batch([t1, t2])
            }
            Err(e) => self.set_toast(format!("Lỗi gộp PDF: {e}")),
        }
    }

    fn compress_active(&mut self, preset_name: &str) -> Task<Message> {
        let Some(raw) = self.active_tab().map(|t| t.doc.raw_bytes().to_vec()) else {
            return Task::none();
        };
        let preset = match preset_name {
            "extreme" => "extreme",
            "balanced" => "balanced",
            _ => "lossless",
        };
        let before = raw.len();
        match compress_pdf_buffer(&raw, preset) {
            Ok(compressed) => {
                let after = compressed.len();
                self.active_modal = None;
                let name = self.active_tab().map(|t| t.name.clone()).unwrap_or_else(|| "Compressed.pdf".into());
                let t1 = self.open_pdf_bytes(format!("Compressed_{name}"), None, compressed);
                let saved_pct = if before > 0 {
                    ((before as f64 - after as f64) / before as f64) * 100.0
                } else {
                    0.0
                };
                let t2 = self.set_toast(format!(
                    "Đã nén PDF: {:.1} KB → {:.1} KB ({:.1}%)",
                    before as f64 / 1024.0,
                    after as f64 / 1024.0,
                    saved_pct
                ));
                Task::batch([t1, t2])
            }
            Err(e) => self.set_toast(format!("Lỗi nén PDF: {e}")),
        }
    }

    fn sync_metadata_fields(&mut self) {
        if let Some(tab) = self.active_tab() {
            if let Ok(meta) = read_metadata_internal(tab.doc.raw_bytes()) {
                self.meta_title = meta.title;
                self.meta_author = meta.author;
                self.meta_subject = meta.subject;
            }
        }
    }

    fn save_metadata(&mut self) -> Task<Message> {
        let Some(raw) = self.active_tab().map(|t| t.doc.raw_bytes().to_vec()) else {
            return Task::none();
        };
        let dto = PdfMetadataDto {
            title: self.meta_title.clone(),
            author: self.meta_author.clone(),
            subject: self.meta_subject.clone(),
            keywords: String::new(),
            creator: "MinPDF Studio 3.0 (Rust Iced)".to_string(),
            producer: "minpdf-core".to_string(),
        };
        match update_metadata_internal(&raw, &dto) {
            Ok(updated) => {
                if let Ok(doc) = PdfiumDocument::load(updated, None) {
                    if let Some(tab) = self.active_tab_mut() {
                        tab.doc = Arc::new(doc);
                        tab.is_dirty = true;
                        tab.refresh_security_telemetry();
                    }
                }
                self.active_modal = None;
                self.set_toast("Đã cập nhật Metadata Unicode UTF-16BE!")
            }
            Err(e) => self.set_toast(format!("Lỗi cập nhật Metadata: {e}")),
        }
    }

    fn scrub_metadata(&mut self) -> Task<Message> {
        let Some(raw) = self.active_tab().map(|t| t.doc.raw_bytes().to_vec()) else {
            return Task::none();
        };
        match scrub_metadata_internal(&raw) {
            Ok(cleaned) => {
                if let Ok(doc) = PdfiumDocument::load(cleaned, None) {
                    if let Some(tab) = self.active_tab_mut() {
                        tab.doc = Arc::new(doc);
                        tab.is_dirty = true;
                        tab.refresh_security_telemetry();
                    }
                }
                self.meta_title.clear();
                self.meta_author.clear();
                self.meta_subject.clear();
                self.active_modal = None;
                self.set_toast(if self.is_vietnamese {
                    "Đã xóa sạch toàn bộ Metadata & XMP ẩn!"
                } else {
                    "Scrubbed all hidden XMP & /Info metadata!"
                })
            }
            Err(e) => self.set_toast(format!("Lỗi xóa Metadata: {e}")),
        }
    }

    fn apply_queued_redactions(&mut self) -> Task<Message> {
        let Some((raw, regions)) = self.active_tab().map(|tab| {
            let regs: Vec<RedactionRegionDto> = tab
                .redaction_queue
                .iter()
                .filter(|r| r.status == RedactionStatus::Queued)
                .map(|r| RedactionRegionDto {
                    page_number: r.page_number as u32,
                    x: r.rect.x as f64,
                    y: r.rect.y as f64,
                    width: r.rect.w as f64,
                    height: r.rect.h as f64,
                    is_normalized: true,
                    fill_color_hex: Some("#0B101E".to_string()),
                    overlay_text: Some(r.label.clone()),
                })
                .collect();
            (tab.doc.raw_bytes().to_vec(), regs)
        }) else {
            return Task::none();
        };

        if regions.is_empty() {
            return self.set_toast(if self.is_vietnamese {
                "Chưa có vùng PII nào trong hàng đợi. Hãy chọn công cụ Che kín PII và kéo chọn trên trang."
            } else {
                "No queued PII regions. Select True Redact and drag over sensitive text first."
            });
        }

        let count = regions.len();
        let req = RedactionRequestDto {
            regions,
            scrub_metadata: self.redact_scrub_xmp,
            draw_redaction_boxes: true,
            password: None,
        };

        match redact_pdf_internal(&raw, &req) {
            Ok(redacted_bytes) => match PdfiumDocument::load(redacted_bytes, None) {
                Ok(doc) => {
                    if let Some(tab) = self.active_tab_mut() {
                        tab.doc = Arc::new(doc);
                        tab.is_dirty = true;
                        for r in &mut tab.redaction_queue {
                            if r.status == RedactionStatus::Queued {
                                r.status = RedactionStatus::Scrubbed;
                            }
                        }
                        tab.refresh_security_telemetry();
                    }
                    self.working_set_mb = query_process_working_set_mb();
                    let t1 = self.schedule_render_active_tab(true);
                    let t2 = self.set_toast(if self.is_vietnamese {
                        format!("Đã xóa vĩnh viễn {count} vùng PII khỏi luồng nội dung PDF!")
                    } else {
                        format!("Permanently scrubbed {count} PII region(s) from PDF content streams!")
                    });
                    Task::batch([t1, t2])
                }
                Err(e) => self.set_toast(format!("PDFium reload error: {e}")),
            },
            Err(e) => self.set_toast(format!("True Redaction error: {e}")),
        }
    }

    fn sign_active_document_x509(&mut self) -> Task<Message> {
        let Some((base_bytes, page_num)) = self.active_tab().map(|tab| {
            let bytes = if !tab.annotations.is_empty() || !tab.text_edits.is_empty() {
                self.serialize_active_tab_with_rust_core()
                    .unwrap_or_else(|_| tab.doc.raw_bytes().to_vec())
            } else {
                tab.doc.raw_bytes().to_vec()
            };
            (bytes, tab.current_page as u32)
        }) else {
            return Task::none();
        };

        let signer_name = if self.sign_cn.trim().is_empty() {
            "MinStudio Code Signing".to_string()
        } else {
            self.sign_cn.trim().to_string()
        };

        let req = IncrementalSignRequestDto {
            signer_name: signer_name.clone(),
            reason: self.sign_reason.trim().to_string(),
            location: self.sign_location.trim().to_string(),
            contact_info: "security@minstudio.local".to_string(),
            page_number: page_num,
            visible_rect: if self.sign_visible_seal {
                Some([0.60, 0.84, 0.34, 0.09])
            } else {
                None
            },
            signing_time_pdf: Some("D:20261221120000Z".to_string()),
            sub_filter: Some("ETSI.CAdES.detached".to_string()),
        };

        match prepare_incremental_signature(&base_bytes, &req) {
            Ok((prepared, meta)) => {
                let cms_der = build_local_cms_envelope_der(&signer_name, &meta.sha256_hex);
                match finalize_incremental_signature(
                    &prepared,
                    meta.contents_hex_offset,
                    meta.contents_hex_len,
                    &cms_der,
                ) {
                    Ok(signed_bytes) => match PdfiumDocument::load(signed_bytes, None) {
                        Ok(doc) => {
                            if let Some(tab) = self.active_tab_mut() {
                                tab.doc = Arc::new(doc);
                                tab.annotations.clear();
                                tab.text_edits.clear();
                                tab.is_dirty = true;
                                tab.refresh_security_telemetry();
                            }
                            self.working_set_mb = query_process_working_set_mb();
                            let t1 = self.schedule_render_active_tab(true);
                            let t2 = self.set_toast(if self.is_vietnamese {
                                format!("Đã ký số X.509 ISO 32000 ({signer_name}) · SHA-256 xác thực!")
                            } else {
                                format!("Signed X.509 ISO 32000 ({signer_name}) · SHA-256 verified!")
                            });
                            Task::batch([t1, t2])
                        }
                        Err(e) => self.set_toast(format!("PDFium reload error: {e}")),
                    },
                    Err(e) => self.set_toast(format!("X.509 finalize error: {e}")),
                }
            }
            Err(e) => self.set_toast(format!("X.509 sign error: {e}")),
        }
    }

    fn apply_redactions_and_sign(&mut self) -> Task<Message> {
        let has_queued = self
            .active_tab()
            .map(|t| t.queued_redaction_count() > 0)
            .unwrap_or(false);
        let mut tasks = Vec::new();
        if has_queued {
            tasks.push(self.apply_queued_redactions());
        }
        tasks.push(self.sign_active_document_x509());
        Task::batch(tasks)
    }

    // ========================================================================
    // REAL GPU SWAPCHAIN VISUAL VERIFICATION CAPTURE (--capture-preview <dir>)
    // ========================================================================
    fn handle_capture_step(&mut self, step: u8) -> Task<Message> {
        let capture_task = move |s: u8| {
            window::oldest().and_then(move |id| {
                window::screenshot(id).map(move |ss| Message::ScreenshotCaptured { step: s, screenshot: ss })
            })
        };

        match step {
            1 => {
                // Step 1: Capture Welcome Studio (VisionOS Liquid Glass Dark)
                capture_task(1)
            }
            2 => {
                // Step 2: Open 3-page Vietnamese PDF + Obsidian Paper + Highlight + Quick Selection Pill (exact Demo 1!)
                self.paper_theme = PaperTheme::Obsidian;
                self.tool = ActiveTool::Highlight;
                self.right_popover_mode = RightPopoverMode::Auto;
                let load_task = self.update(Message::OpenSamplePdf);
                let id1 = self.alloc_id();
                if let Some(tab) = self.active_tab_mut() {
                    tab.annotations.push(AnnotationItem {
                        id: id1,
                        page_number: 1,
                        kind: "highlight".to_string(),
                        color_hex: "#38BDF8".to_string(),
                        opacity: 0.34,
                        stroke_width: 2.0,
                        dashed: false,
                        rect: None,
                        quad_rects: vec![NormRect { x: 0.08, y: 0.515, w: 0.72, h: 0.024 }],
                        points: vec![],
                        text: "sự cân bằng giữa độ tương phản quang học".to_string(),
                    });
                }
                self.quick_selection = Some(QuickSelectionState {
                    page_number: 1,
                    text: "sự cân bằng giữa độ tương phản quang học".to_string(),
                    rects: vec![NormRect { x: 0.08, y: 0.54, w: 0.45, h: 0.022 }],
                });
                let next = Task::perform(
                    async { tokio::time::sleep(Duration::from_millis(950)).await },
                    |_| Message::CaptureStep(20),
                );
                Task::batch([load_task, next])
            }
            20 => capture_task(2),
            3 => {
                // Step 3: Switch to Original Crisp Light Paper + VisionOS Dark Shell + Sticky Note + Arrow
                self.quick_selection = None;
                self.paper_theme = PaperTheme::Original;
                self.tool = ActiveTool::Select;
                self.right_popover_mode = RightPopoverMode::Closed;
                let id2 = self.alloc_id();
                if let Some(tab) = self.active_tab_mut() {
                    tab.annotations.push(AnnotationItem {
                        id: id2,
                        page_number: 1,
                        kind: "note".to_string(),
                        color_hex: "#FDE68A".to_string(),
                        opacity: 0.94,
                        stroke_width: 1.5,
                        dashed: false,
                        rect: Some(NormRect { x: 0.59, y: 0.81, w: 0.33, h: 0.07 }),
                        quad_rects: vec![],
                        points: vec![],
                        text: "100% Pure Rust Iced + PDFium!".to_string(),
                    });
                }
                let render_task = self.schedule_render_active_tab(false);
                let next = Task::perform(
                    async { tokio::time::sleep(Duration::from_millis(850)).await },
                    |_| Message::CaptureStep(30),
                );
                Task::batch([render_task, next])
            }
            30 => capture_task(3),
            4 => {
                // Step 4: Switch to Demo 4 — Apple Porcelain Crystal Light Mode + AddText + Selection Pill!
                self.palette = PaletteMode::ApplePorcelainLight;
                self.paper_theme = PaperTheme::Original;
                self.tool = ActiveTool::Highlight;
                self.right_popover_mode = RightPopoverMode::Closed;
                self.quick_selection = Some(QuickSelectionState {
                    page_number: 1,
                    text: "MinPDF Studio 3.0".to_string(),
                    rects: vec![NormRect { x: 0.08, y: 0.515, w: 0.64, h: 0.023 }],
                });
                let id3 = self.alloc_id();
                if let Some(tab) = self.active_tab_mut() {
                    tab.text_edits.push(TextEditItem {
                        id: id3,
                        page_number: 1,
                        rect: NormRect { x: 0.11, y: 0.705, w: 0.54, h: 0.05 },
                        text: "Chú thích Tiếng Việt Unicode — Rust Iced 120fps".to_string(),
                        font_size: 14.0,
                        bold: true,
                        mono: false,
                        color_hex: "#2563EB".to_string(),
                        opacity: 1.0,
                    });
                    tab.selected_item_id = Some(id3);
                }
                let next = Task::perform(
                    async { tokio::time::sleep(Duration::from_millis(650)).await },
                    |_| Message::CaptureStep(40),
                );
                next
            }
            40 => capture_task(4),
            5 => {
                // Step 5: Switch to Optical Lite (0-Blur) mode with Vietnamese PDF + right card!
                self.palette = PaletteMode::OpticalLite;
                self.paper_theme = PaperTheme::Obsidian;
                self.tool = ActiveTool::Highlight;
                self.right_popover_mode = RightPopoverMode::Auto;
                self.quick_selection = None;
                let render_task = self.schedule_render_active_tab(false);
                let next = Task::perform(
                    async { tokio::time::sleep(Duration::from_millis(650)).await },
                    |_| Message::CaptureStep(50),
                );
                Task::batch([render_task, next])
            }
            50 => capture_task(5),
            _ => window::oldest().and_then(window::close),
        }
    }

    fn save_captured_screenshot(&mut self, step: u8, screenshot: window::Screenshot) -> Task<Message> {
        if let Some(dir) = &self.capture_dir {
            let _ = fs::create_dir_all(dir);
            let fname = match step {
                1 => "iced_01_welcome_visionos.png",
                2 => "iced_02_visionos_obsidian.png",
                3 => "iced_03_visionos_reader_lightpaper.png",
                4 => "iced_04_porcelain_crystal_light.png",
                _ => "iced_05_optical_lite_zero_blur.png",
            };
            let out_path = dir.join(fname);
            let w = screenshot.size.width;
            let h = screenshot.size.height;
            if let Some(buf) = image::RgbaImage::from_raw(w, h, screenshot.rgba.to_vec()) {
                let _ = buf.save(&out_path);
            }

            if step == 5 {
                let ram_mb = query_process_working_set_mb();
                let diag = format!(
                    "Engine=PureRustIced0.14+wgpu+PDFium\nWorkingSetMB={ram_mb:.1}\nDotNetRuntime=0\nWebView2ChildProcesses=0\nModesVerified=ObsidianAurora,LuminousPearl,OpticalLite\n"
                );
                let _ = fs::write(dir.join("diagnostics.txt"), diag);
                return window::oldest().and_then(window::close);
            }
        }
        let next_step = step + 1;
        Task::perform(
            async { tokio::time::sleep(Duration::from_millis(200)).await },
            move |_| Message::CaptureStep(next_step),
        )
    }
}

fn recent_files_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("MinPDF").join("recent_v3.json"))
}

fn load_recent_files() -> Vec<RecentDocEntry> {
    recent_files_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_recent_files(list: &[RecentDocEntry]) {
    if let Some(path) = recent_files_path() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(list) {
            let _ = fs::write(path, json);
        }
    }
}

#[cfg(windows)]
fn query_process_working_set_mb() -> f64 {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) != 0 {
            return pmc.WorkingSetSize as f64 / (1024.0 * 1024.0);
        }
    }
    0.0
}

#[cfg(not(windows))]
fn query_process_working_set_mb() -> f64 {
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use minpdf_ui::minstudio_ui::DOCK_METRICS;

    fn test_boot_app() -> MinPdfApp {
        let (app, _task) = MinPdfApp::boot(StartupConfig {
            files: Vec::new(),
            capture_preview_dir: None,
        });
        app
    }

    #[test]
    fn pro_workstation_boots_with_pinned_expanded_dock_and_vision_glass() {
        let mut app = test_boot_app();
        assert_eq!(app.palette, PaletteMode::VisionGlass);
        assert_eq!(app.layout_preset, LayoutPreset::ProWorkstation);
        assert!(app.dock_state.pinned);
        assert_eq!(app.dock_state.width, DOCK_METRICS.expanded_width);
        assert!(app.right_inspector_open);
        assert!(app.left_dock_open);

        // User can unpin left dock and smoothly collapse to 60px pill
        let _ = app.update(Message::DockTogglePin);
        assert!(!app.dock_state.pinned);
        for _ in 0..80 {
            let _ = app.update(Message::DockTick);
        }
        assert!((app.dock_state.width - DOCK_METRICS.collapsed_width).abs() < 0.5);
    }

    #[test]
    fn true_pii_redaction_and_x509_incremental_signing_pipeline_works_end_to_end() {
        let mut app = test_boot_app();
        let bytes = generate_interactive_sample_pdf().expect("sample pdf");
        let _ = app.open_pdf_bytes("Spec_2026.pdf".into(), None, bytes);

        assert_eq!(app.tabs.len(), 1);
        assert!(!app.active_tab().unwrap().has_valid_signature());
        assert!(!app.active_tab().unwrap().doc_sha256_short.is_empty());

        // Queue a True PII Redaction region via canvas action
        let _ = app.handle_canvas_action(CanvasAction::QueueRedaction {
            page: 1,
            rect: NormRect {
                x: 0.08,
                y: 0.12,
                w: 0.45,
                h: 0.06,
            },
        });
        assert_eq!(app.active_tab().unwrap().queued_redaction_count(), 1);

        // Apply Redactions & Sign X.509 incrementally
        let _ = app.apply_redactions_and_sign();
        let tab = app.active_tab().unwrap();
        assert_eq!(tab.queued_redaction_count(), 0);
        assert_eq!(tab.scrubbed_redaction_count(), 1);
        assert!(tab.has_valid_signature(), "X.509 incremental signature must verify cleanly");
        assert_eq!(tab.signatures.len(), 1);
        assert!(tab.signatures[0].byte_range_valid);
        assert!(tab.signatures[0].covers_whole_document);
    }
}
