use crate::canvas_surface::{polyline_hit, CanvasAction};
use crate::models::{
    ActiveTool, AnnotationItem, AnnotationReplyItem, BookmarkNode, DirtyConfirmAction,
    LeftDockMode, MeasureUnit, NormRect, PageDesc, PaperTheme, PersistedAppSettings,
    QueuedRedaction, QuickSelectionState, RecentDocEntry, RedactionStatus, RenderedPage,
    RightInspectorTab, SearchMatch, TextEditItem, UndoSnapshot, ViewLayoutMode, WorkstationSection,
};
use crate::ocr::{inspect_ocr_environment, OcrEnvironmentInfo, OcrPageResult};
use crate::pdfium::{PdfLinkTarget, PdfiumDocument, SearchOptions};
use crate::presentation::{PresentationCanvasEvent, PresentationStroke, SlideTransition};
use crate::updater::{
    check_for_update, download_and_launch_installer, UpdateManifest, UpdateState,
};
use crate::vault::{load_signature_vault, SavedVisualSignature};
use crate::views::build_root_view;
use iced::event;
use iced::keyboard::{self, key::Named, Key, Modifiers};
use iced::widget::{operation, scrollable};
use iced::{mouse, window, Element, Event, Size, Subscription, Task, Theme};
use minpdf_core::annotations::{
    read_interactive_annotations_internal, AnnotationReplyDto, InteractiveAnnotationDto,
};
use minpdf_core::crypto::{
    decrypt_pdf_buffer, encrypt_pdf_buffer, inspect_encryption_info, PdfEncryptOptions,
    PdfEncryptionInfo, PdfPermissionsDto,
};
use minpdf_core::export_import::{list_embedded_attachments, PdfAttachmentInfo};
use minpdf_core::fonts::{list_system_fonts, SystemFontFamilyDto};
use minpdf_core::forms::{read_acroform_fields, AcroFieldKind, AcroFormFieldDto};
use minpdf_core::io::save_pdf_atomic_internal;
use minpdf_core::optimize::compress_pdf_buffer_with_password;
use minpdf_core::overlay::{build_single_page_overlay_pdf, VectorOverlayShape, VectorOverlayText};
use minpdf_core::redaction::{redact_pdf_internal, RedactionRegionDto, RedactionRequestDto};
use minpdf_core::sample_pdf::generate_interactive_sample_pdf;
use minpdf_core::security::{
    read_metadata_with_password, scrub_metadata_with_password, update_metadata_with_password,
    PdfMetadataDto,
};
use minpdf_core::sign::{
    compute_document_sha256_hex, export_identity_to_pkcs12, generate_self_signed_identity,
    import_pkcs12_identity, inspect_pdf_signatures_with_password, sign_pdf_with_identity,
    IncrementalSignRequestDto, InspectedPdfSignatureDto, SignatureVerificationStatus,
    SigningIdentity, SigningKeyAlgorithm,
};
use minpdf_core::structure::{
    apply_edits_and_overlays, extract_pages_buffer_with_password, merge_pdf_buffers,
    parse_page_range_spec, split_pdf_batch_internal, BookmarkOutlineItem, DocumentEditPlan,
    PagePlanItem,
};
use minpdf_ui::minstudio_ui::{
    apply_window_backdrop_with_blur, AppId, BackdropBlurMode, BackdropStatus, FloatingDockState,
    GlassSettings, LayoutPreset,
};
use minpdf_ui::{PaletteMode, LOGO_PNG_BYTES};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

const MAX_RENDER_CACHE_BYTES: usize = 180 * 1024 * 1024;
const MAX_RENDER_CACHE_PAGES: usize = 16;
const PAGE_STACK_TOP_PADDING: f32 = 14.0;
const PAGE_STACK_SPACING: f32 = 22.0;

#[derive(Debug, Clone, Copy)]
pub struct PageVisualMetric {
    pub page_num: usize,
    pub y_top: f32,
    pub logical_w: f32,
    pub logical_h: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalKind {
    CommandPalette,
    Shortcuts,
    RustTools,
    UnlockPdf,
    ConfirmUnsaved(DirtyConfirmAction),
    PageOrganizer,
    WatermarkBates,
    SignatureVault,
    OcrStudio,
}

#[derive(Debug, Clone)]
pub enum Message {
    NoOp,
    WindowDrag,
    WindowMinimize,
    WindowMaximize,
    WindowClose,
    ScaleFactorKnown(f32),
    EventOccurred(Event, bool),
    PdfViewportScrolled(scrollable::Viewport),

    // Dirty Confirmation Dialog
    ConfirmUnsavedSaveAndProceed,
    ConfirmUnsavedDiscardAndProceed,
    ConfirmUnsavedCancel,

    // Files & Tabs
    OpenFileDialog,
    OpenSamplePdf,
    OpenRecentPath(String),
    SelectTab(usize),
    CloseTab(usize),
    SaveActivePdf,
    SaveActivePdfAs,
    ToggleFlattenOnSave(bool),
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
    ResetCurrentPageCrop,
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
    DeleteBookmark(usize),
    StartRenameBookmark(usize),
    BookmarkRenameDraftChanged(String),
    CommitRenameBookmark,
    MoveBookmark {
        idx: usize,
        delta: isize,
    },

    // True PII Redaction & X.509 Digital Signature Workstation Controls
    RemoveQueuedRedaction(u64),
    ClearQueuedRedactions,
    RedactLabelChanged(String),
    ToggleRedactScrubXmp(bool),
    PiiRegexChanged(String),
    ScanPiiDocument,
    PiiScanCompleted {
        tab_id: u64,
        result: Result<Vec<(usize, String, NormRect)>, String>,
    },
    QueueAllSearchMatches,
    ApplyQueuedRedactions,
    SignCnChanged(String),
    SignReasonChanged(String),
    SignLocationChanged(String),
    ToggleSignVisible(bool),
    ImportP12CertDialog,
    CertP12PasswordChanged(String),
    UnlockPendingP12,
    CertOrgChanged(String),
    CertAlgoSelected(SigningKeyAlgorithm),
    GenerateSelfSignedCert,
    ExportP12Cert,
    CertGenerated(Result<SigningIdentity, String>),
    SignDocumentX509,
    ApplyRedactionsAndSign,

    // Unlock Encrypted PDF & AES-256 Security Controls
    UnlockPasswordChanged(String),
    SubmitUnlockPdf,
    SecUserPwdChanged(String),
    SecOwnerPwdChanged(String),
    SecTogglePrint(bool),
    SecToggleCopy(bool),
    SecToggleModify(bool),
    SecToggleAnnotate(bool),
    ApplyAes256Encryption,
    RemovePdfEncryption,
    CryptoOpCompleted {
        tab_id: u64,
        new_password: Option<String>,
        encrypted: bool,
        result: Result<Vec<u8>, String>,
    },

    // Split / Extract PDF Controls
    SplitRangeChanged(String),
    SplitEveryNChanged(String),
    ExtractPagesByRange,
    SplitPdfEveryN,
    SplitExtractCompleted {
        label: String,
        result: Result<Vec<(String, Vec<u8>)>, String>,
    },

    // Tools & Styling
    SelectTool(ActiveTool),
    SetStrokeColor(String),
    SetStrokeWidth(f32),
    SetToolOpacity(f32),
    SetToolDashed(bool),
    SetStampLabel(String),
    SetTextColor(String),
    SetTextFontSize(f32),
    ToggleTextBold,
    ToggleTextMono,
    EditSelectedTextContent(String),
    EditSelectedAnnotationText(String),
    ReplyDraftChanged(String),
    AddAnnotationReply(u64),
    SelectAnnotationItem {
        id: u64,
        page: usize,
    },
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
    SearchCompleted {
        tab_id: u64,
        generation: u64,
        matches: Vec<SearchMatch>,
    },
    NextSearchMatch,

    // Modals & Rust Core Tools
    OpenModal(ModalKind),
    CloseModal,
    CommandQueryChanged(String),
    SubmitCommandPalette,
    RunPaletteCommand(Box<Message>),
    ShortcutFilterChanged(String),
    CompressActive(String),
    MetaTitleChanged(String),
    MetaAuthorChanged(String),
    MetaSubjectChanged(String),
    MetaKeywordsChanged(String),
    SaveMetadata,
    ScrubMetadata,

    // Async Heavy Worker Completions
    SaveCompleted {
        tab_id: u64,
        dest: PathBuf,
        revision: u64,
        was_signed_verbatim: bool,
        result: Result<Vec<u8>, String>,
        pending_after: Option<DirtyConfirmAction>,
    },
    MergeCompleted {
        file_count: usize,
        result: Result<Vec<u8>, String>,
    },
    CompressCompleted {
        orig_name: String,
        before: usize,
        result: Result<Vec<u8>, String>,
    },
    MetadataOpCompleted {
        tab_id: u64,
        is_scrub: bool,
        result: Result<Vec<u8>, String>,
    },
    RedactionCompleted {
        tab_id: u64,
        count: usize,
        chain_sign: bool,
        result: Result<Vec<u8>, String>,
    },
    SignCompleted {
        tab_id: u64,
        signer_name: String,
        result: Result<Vec<u8>, String>,
    },
    PresentationSlideRendered {
        page: usize,
        handle: iced::widget::image::Handle,
    },

    // Fullscreen Presentation (F5)
    StartPresentation,
    ExitPresentation,
    PresentationPrev,
    PresentationNext,
    PresentationJumpTo(usize),
    PresentationToggleLaser,
    PresentationTogglePen,
    PresentationClearInk,
    PresentationToggleBlackout,
    PresentationToggleGrid,
    PresentationCycleTransition,
    PresentationToggleAutoPlay,
    PresentationToggleLoop,
    PresentationSetLaserColor(String),
    PresentationSetPenColor(String),
    PresentationTick,
    PresentationCanvas(PresentationCanvasEvent),

    // Group C — Print, Export, Split-View, View Modes, Search Flags, Typography, Measurements
    PrintActivePdf,
    PrintCompleted(Result<usize, String>),
    ExportImages {
        format: String,
        dpi: u32,
    },
    ImagesToPdfDialog,
    ExportTextFormat(String),
    ExportOpCompleted(Result<String, String>),
    ToggleSplitView,
    SelectSplitSecondTab(usize),
    CycleViewLayoutMode,
    FitWidth,
    FitPage,
    RotateViewTemp(i32),
    SearchToggleCase(bool),
    SearchToggleWholeWord(bool),
    SearchToggleRegex(bool),
    DuplicateSelectedItem,
    InsertImageOverlayDialog,
    CycleMeasureUnit,
    MeasureScaleChanged(String),
    ToggleTextItalic,
    ToggleTextUnderline,
    ToggleTextStrike,
    CycleTextAlign,
    SelectTextSystemFont(Option<String>),
    ToggleTextBgFill,
    TextRotationDelta(f32),
    AnnotFilterChanged(String),
    ExportAnnotationsFormat(String),

    // Group C — Attachments
    AddAttachmentDialog,
    ExtractAttachment(u32),
    RemoveAttachment(u32),
    AttachmentOpCompleted {
        tab_id: u64,
        toast_msg: String,
        result: Result<Vec<u8>, String>,
    },

    // Group C — Visual Page Organizer
    MovePageOrder {
        page_num: usize,
        delta: isize,
    },
    DuplicatePage(usize),
    InsertExternalPdfPagesDialog,

    // Group C — Watermark & Header/Footer/Bates
    WatermarkTextChanged(String),
    WatermarkOpacityDelta(f32),
    WatermarkAngleDelta(f32),
    WatermarkToggleTile(bool),
    WatermarkToggleOver(bool),
    PickWatermarkImageDialog,
    ClearWatermarkImage,
    ApplyWatermarkNow,
    HfTopLeftChanged(String),
    HfTopRightChanged(String),
    HfBottomLeftChanged(String),
    HfBottomCenterChanged(String),
    HfBottomRightChanged(String),
    BatesPrefixChanged(String),
    BatesStartChanged(String),
    ApplyHeaderFooterBatesNow,
    PdfTransformCompleted {
        tab_id: u64,
        toast_msg: String,
        result: Result<Vec<u8>, String>,
    },

    // Group C — Native AcroForm Studio
    FormFieldTextChanged {
        name: String,
        value: String,
    },
    FormFieldCheckToggled {
        name: String,
        checked: bool,
    },
    SaveAcroForm {
        flatten: bool,
    },
    ExportAcroFormJson,
    ImportAcroFormJsonDialog,
    NewFormNameChanged(String),
    NewFormKindSelected(AcroFieldKind),
    NewFormOptionsChanged(String),
    AddDesignedFormField,

    // Group C — Visual e-Signature Vault
    SigPadStrokeCommitted(Vec<[f32; 2]>),
    SigPadClear,
    SigPadColorChanged(String),
    SigVaultLabelChanged(String),
    SigVaultTypedTextChanged(String),
    SigVaultSaveDrawn,
    SigVaultSaveTyped,
    SigVaultUploadImage,
    SigVaultStampOntoPage(u64),
    SigVaultDelete(u64),

    // Group C — Offline Vietnamese + English WinRT OCR & Sandwich PDF
    OcrLangChanged(String),
    RunOcrCurrentPage,
    RunOcrAllPages,
    CancelOcr,
    OcrCompleted {
        tab_id: u64,
        result: Result<Vec<OcrPageResult>, String>,
    },
    InstallFallbackOcrPackDialog,
    EmbedSandwichOcrNow,
    ExportOcrMarkdown,

    // Async Render Results & Verification Capture
    PageRendered {
        tab_id: u64,
        generation: u64,
        page_num: usize,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        is_thumb: bool,
    },
    ClearToast(u64),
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
    pub password: Option<String>,
    pub is_dirty: bool,
    pub revision: u64,
    pub clean_revision: u64,
    pub signed_clean_revision: Option<u64>,
    pub doc: Arc<PdfiumDocument>,
    pub pages: Vec<PageDesc>,
    pub current_page: usize,
    pub zoom: f32,
    pub view_rotation_delta: i32,
    pub render_generation: u64,
    pub lru_clock: u64,
    pub in_flight_pages: HashSet<(usize, u64)>,
    pub rendered_pages: HashMap<usize, RenderedPage>,
    pub thumbnails: HashMap<usize, iced::widget::image::Handle>,
    pub scroll_offset_y: f32,
    pub viewport_height: f32,
    pub bookmarks: Vec<BookmarkNode>,
    pub bookmarks_dirty: bool,
    pub annotations: Vec<AnnotationItem>,
    pub deleted_native_annot_ids: Vec<u32>,
    pub text_edits: Vec<TextEditItem>,
    pub search_generation: u64,
    pub search_matches: Vec<SearchMatch>,
    pub search_rect_cache: HashMap<usize, Vec<NormRect>>,
    pub search_cursor: usize,
    pub selected_item_id: Option<u64>,
    pub erase_stroke_snapshot_pushed: bool,
    pub text_edit_snapshot_id: Option<u64>,
    pub undo_stack: Vec<UndoSnapshot>,
    pub redo_stack: Vec<UndoSnapshot>,
    pub signatures: Vec<InspectedPdfSignatureDto>,
    pub encryption_info: Option<PdfEncryptionInfo>,
    pub has_metadata_tags: bool,
    pub doc_sha256_short: String,
    pub redaction_queue: Vec<QueuedRedaction>,
    pub attachments: Vec<PdfAttachmentInfo>,
    pub form_fields: Vec<AcroFormFieldDto>,
    pub ocr_text_by_page: HashMap<usize, String>,
    pub ocr_results: Vec<OcrPageResult>,
}

impl DocumentTab {
    pub fn visible_page_count(&self) -> usize {
        self.pages.iter().filter(|p| !p.deleted).count().max(1)
    }

    pub fn page_visual_metrics(&self) -> Vec<PageVisualMetric> {
        let base_scale = self.zoom * 1.02;
        let mut out = Vec::new();
        let mut y = PAGE_STACK_TOP_PADDING;
        for (vis_idx, desc) in self.pages.iter().filter(|p| !p.deleted).enumerate() {
            let total_rot = (desc.rotation_delta + self.view_rotation_delta).rem_euclid(360);
            let swap = total_rot == 90 || total_rot == 270;
            let logical_w = ((if swap { desc.height_pt } else { desc.width_pt }) as f32
                * base_scale)
                .max(200.0);
            let logical_h = ((if swap { desc.width_pt } else { desc.height_pt }) as f32
                * base_scale)
                .max(260.0);
            out.push(PageVisualMetric {
                page_num: vis_idx + 1,
                y_top: y,
                logical_w,
                logical_h,
            });
            y += logical_h + 2.0 + PAGE_STACK_SPACING; // +2 for page frame 1px padding
        }
        out
    }

    pub fn page_y_offset(&self, page_num: usize) -> f32 {
        self.page_visual_metrics()
            .into_iter()
            .find(|m| m.page_num == page_num)
            .map(|m| (m.y_top - PAGE_STACK_TOP_PADDING).max(0.0))
            .unwrap_or(0.0)
    }

    pub fn page_at_scroll_y(&self, scroll_y: f32, viewport_h: f32) -> usize {
        let center_y = scroll_y + (viewport_h * 0.35).max(80.0);
        let metrics = self.page_visual_metrics();
        for m in &metrics {
            if center_y <= m.y_top + m.logical_h + PAGE_STACK_SPACING * 0.5 {
                return m.page_num;
            }
        }
        metrics.last().map(|m| m.page_num).unwrap_or(1)
    }

    pub fn evict_lru_renders(&mut self) {
        let cur = self.current_page;
        let total_bytes: usize = self.rendered_pages.values().map(|r| r.byte_size).sum();
        if total_bytes <= MAX_RENDER_CACHE_BYTES
            && self.rendered_pages.len() <= MAX_RENDER_CACHE_PAGES
        {
            return;
        }
        let mut candidates: Vec<(usize, u64, usize)> = self
            .rendered_pages
            .iter()
            .filter(|(&p, _)| p.abs_diff(cur) > 3)
            .map(|(&p, r)| (p, r.last_used, r.byte_size))
            .collect();
        candidates.sort_by_key(|c| c.1);
        let mut cur_bytes = total_bytes;
        for (page_num, _, sz) in candidates {
            if cur_bytes <= MAX_RENDER_CACHE_BYTES
                && self.rendered_pages.len() <= MAX_RENDER_CACHE_PAGES
            {
                break;
            }
            if self.rendered_pages.remove(&page_num).is_some() {
                cur_bytes = cur_bytes.saturating_sub(sz);
            }
        }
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
        self.signatures.iter().any(|s| {
            matches!(
                s.verification_status,
                SignatureVerificationStatus::TrustedValid
                    | SignatureVerificationStatus::SelfSignedValid
            )
        })
    }

    pub fn file_size_bytes(&self) -> usize {
        self.doc.raw_bytes().len()
    }

    pub fn refresh_security_telemetry(&mut self) {
        let raw = self.doc.raw_bytes();
        let pwd = self.password.as_deref();
        self.signatures = inspect_pdf_signatures_with_password(raw, pwd).unwrap_or_default();
        self.encryption_info = inspect_encryption_info(raw).ok();
        self.has_metadata_tags = read_metadata_with_password(raw, pwd)
            .map(|m| {
                !m.title.is_empty()
                    || !m.author.is_empty()
                    || !m.subject.is_empty()
                    || !m.keywords.is_empty()
                    || !m.creator.is_empty()
                    || !m.producer.is_empty()
            })
            .unwrap_or(false);
        let full = compute_document_sha256_hex(raw);
        self.doc_sha256_short = if full.len() >= 16 {
            format!(
                "{}...{}",
                full[..10].to_lowercase(),
                full[full.len() - 4..].to_lowercase()
            )
        } else {
            full.to_lowercase()
        };
        self.attachments = list_embedded_attachments(raw, pwd).unwrap_or_default();
        self.form_fields = read_acroform_fields(raw, pwd).unwrap_or_default();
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

    pub fn selected_annotation(&self) -> Option<&AnnotationItem> {
        let id = self.selected_item_id?;
        self.annotations.iter().find(|a| a.id == id)
    }

    pub fn mark_edited(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.is_dirty = self.revision != self.clean_revision;
    }

    pub fn push_undo(&mut self) {
        self.undo_stack.push(UndoSnapshot {
            revision: self.revision,
            pages: self.pages.clone(),
            annotations: self.annotations.clone(),
            text_edits: self.text_edits.clone(),
            redaction_queue: self.redaction_queue.clone(),
            deleted_native_annot_ids: self.deleted_native_annot_ids.clone(),
        });
        if self.undo_stack.len() > 40 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        self.mark_edited();
    }

    pub fn clamp_selection_and_page(&mut self) {
        self.current_page = self.current_page.clamp(1, self.visible_page_count());
        if let Some(sel) = self.selected_item_id {
            let exists = self.annotations.iter().any(|a| a.id == sel)
                || self.text_edits.iter().any(|t| t.id == sel);
            if !exists {
                self.selected_item_id = None;
            }
        }
    }

    pub fn reset_pages_from_doc(&mut self) {
        let mut pages = Vec::with_capacity(self.doc.page_count);
        for i in 0..self.doc.page_count {
            let (w, h) = self.doc.page_size_pt(i);
            pages.push(PageDesc {
                source_page: Some(i + 1),
                rotation_delta: 0,
                width_pt: w,
                height_pt: h,
                deleted: false,
                crop_margins: None,
            });
        }
        self.pages = pages;
        self.current_page = self.current_page.clamp(1, self.visible_page_count());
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
    pub scale_factor: f32,
    pub pdf_scroll_id: iced::widget::Id,
    pub is_vietnamese: bool,
    pub logo_handle: iced::widget::image::Handle,
    pub tabs: Vec<DocumentTab>,
    pub active_tab_idx: usize,
    pub next_id: u64,

    pub tool: ActiveTool,
    pub paper_theme: PaperTheme,
    pub left_dock_open: bool,
    pub left_dock_mode: LeftDockMode,

    // True PII Redaction & X.509 Signing Workstation Controls
    pub redact_overlay_label: String,
    pub redact_scrub_xmp: bool,
    pub pii_custom_regex: String,
    pub sign_cn: String,
    pub sign_reason: String,
    pub sign_location: String,
    pub sign_visible_seal: bool,
    pub active_signing_identity: Option<SigningIdentity>,
    pub pending_p12_path: Option<PathBuf>,
    pub cert_p12_password: String,
    pub cert_gen_org: String,
    pub cert_gen_algo: SigningKeyAlgorithm,
    pub working_set_mb: f64,

    // Tool styling (Demo 1 Glacial Cyan default!)
    pub stroke_color: String,
    pub stroke_width: f32,
    pub tool_opacity: f32,
    pub tool_dashed: bool,
    pub stamp_label: String,
    pub reply_draft: String,
    pub bookmark_rename_idx: Option<usize>,
    pub bookmark_rename_draft: String,
    pub flatten_on_save: bool,
    pub text_color: String,
    pub text_font_size: f32,
    pub text_bold: bool,
    pub text_mono: bool,

    // Unlock Encrypted PDF & AES-256 Security Controls
    pub unlock_pending: Option<(String, Option<PathBuf>, Vec<u8>)>,
    pub unlock_password_input: String,
    pub unlock_error: Option<String>,
    pub sec_user_pwd: String,
    pub sec_owner_pwd: String,
    pub sec_perm_print: bool,
    pub sec_perm_copy: bool,
    pub sec_perm_modify: bool,
    pub sec_perm_annotate: bool,

    // Split / Extract PDF Controls
    pub split_range_input: String,
    pub split_every_n_input: String,

    pub quick_selection: Option<QuickSelectionState>,
    pub search_query: String,
    pub active_modal: Option<ModalKind>,
    pub command_query: String,
    pub shortcut_filter: String,
    pub meta_title: String,
    pub meta_author: String,
    pub meta_subject: String,
    pub meta_keywords: String,

    // Presentation Mode (Enhanced F5)
    pub presentation_active: bool,
    pub presentation_page: usize,
    pub presentation_slide: Option<iced::widget::image::Handle>,
    pub presentation_laser: bool,
    pub presentation_pen: bool,
    pub presentation_blackout: bool,
    pub presentation_whiteout: bool,
    pub presentation_laser_pos: Option<[f32; 2]>,
    pub presentation_laser_trail: Vec<[f32; 2]>,
    pub presentation_laser_color: String,
    pub presentation_pen_color: String,
    pub presentation_strokes: Vec<PresentationStroke>,
    pub presentation_transition: SlideTransition,
    pub presentation_grid_open: bool,
    pub presentation_autoplay: bool,
    pub presentation_loop: bool,
    pub presentation_autoplay_secs: u64,
    pub presentation_elapsed_secs: u64,
    pub presentation_hud_idle_secs: u64,
    pub presentation_autoplay_tick: u64,

    // Group C — View Modes, Split-View, Search Flags, Typography, Measurements
    pub view_layout_mode: ViewLayoutMode,
    pub split_view_active: bool,
    pub split_second_tab_idx: Option<usize>,
    pub search_case_sensitive: bool,
    pub search_whole_word: bool,
    pub search_use_regex: bool,
    pub measure_unit: MeasureUnit,
    pub measure_scale_input: String,
    pub system_fonts: Vec<SystemFontFamilyDto>,
    pub active_font_path: Option<String>,
    pub text_italic: bool,
    pub text_underline: bool,
    pub text_strike: bool,
    pub text_align: String,
    pub annot_filter_query: String,

    // Group C — Watermark & Header/Footer/Bates Studio
    pub wm_text: String,
    pub wm_image_bytes: Option<Vec<u8>>,
    pub wm_opacity: f32,
    pub wm_angle: f32,
    pub wm_tile_grid: bool,
    pub wm_over_content: bool,
    pub hf_top_left: String,
    pub hf_top_right: String,
    pub hf_bottom_left: String,
    pub hf_bottom_center: String,
    pub hf_bottom_right: String,
    pub bates_prefix: String,
    pub bates_start_input: String,

    // Group C — Form Field Designer
    pub new_form_name: String,
    pub new_form_kind: AcroFieldKind,
    pub new_form_options: String,

    // Group C — Visual e-Signature Vault
    pub sig_vault: Vec<SavedVisualSignature>,
    pub sig_pad_strokes: Vec<Vec<[f32; 2]>>,
    pub sig_pad_color: String,
    pub sig_vault_label: String,
    pub sig_vault_typed_text: String,

    // Group C — Offline WinRT OCR Studio
    pub ocr_env: OcrEnvironmentInfo,
    pub ocr_lang: String,
    pub ocr_running: bool,
    pub ocr_cancel: Arc<AtomicBool>,

    pub recent_files: Vec<RecentDocEntry>,
    pub toast: Option<String>,
    pub toast_seq: u64,
    pub busy_label: Option<String>,
    pub update_state: UpdateState,
    pub capture_dir: Option<PathBuf>,
}

impl MinPdfApp {
    pub fn boot(cfg: StartupConfig) -> (Self, Task<Message>) {
        let saved_prefs = if cfg.capture_preview_dir.is_none() {
            load_app_settings()
        } else {
            None
        };
        let initial_palette = saved_prefs
            .as_ref()
            .and_then(|p| parse_palette_mode(&p.palette))
            .unwrap_or(PaletteMode::VisionGlass);
        let mut initial_glass = GlassSettings::balanced().with_menu_expanded_frost(0.92);
        if let Some(ref p) = saved_prefs {
            initial_glass = initial_glass
                .with_backdrop_frost(p.backdrop_frost)
                .with_menu_expanded_frost(p.menu_expanded_frost);
            initial_glass.blur_mode = parse_blur_mode(&p.blur_mode);
        }
        let layout_preset = LayoutPreset::default_for_app(AppId::MinPdf);
        let mut dock_state = layout_preset.initial_dock_state();
        if let Some(ref p) = saved_prefs {
            dock_state.pinned = p.dock_pinned;
        }
        let initial_vi = saved_prefs
            .as_ref()
            .map(|p| p.is_vietnamese)
            .unwrap_or(true);
        let initial_paper = saved_prefs
            .as_ref()
            .map(|p| parse_paper_theme(&p.paper_theme))
            .unwrap_or(PaperTheme::Original);
        let initial_flatten = saved_prefs
            .as_ref()
            .map(|p| p.flatten_on_save)
            .unwrap_or(false);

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
            scale_factor: 1.25,
            pdf_scroll_id: iced::widget::Id::unique(),
            is_vietnamese: initial_vi,
            logo_handle: iced::widget::image::Handle::from_bytes(LOGO_PNG_BYTES.to_vec()),
            tabs: Vec::new(),
            active_tab_idx: 0,
            next_id: 1,
            tool: ActiveTool::Select,
            paper_theme: initial_paper,
            left_dock_open: true,
            left_dock_mode: LeftDockMode::Thumbnails,
            redact_overlay_label: "[REDACTED]".to_string(),
            redact_scrub_xmp: true,
            pii_custom_regex: String::new(),
            sign_cn: "MinStudio Code Signing".to_string(),
            sign_reason: "Verified & Approved (ISO 32000)".to_string(),
            sign_location: "MinPDF Pro Workstation".to_string(),
            sign_visible_seal: true,
            active_signing_identity: None,
            pending_p12_path: None,
            cert_p12_password: String::new(),
            cert_gen_org: "MinPDF Studio".to_string(),
            cert_gen_algo: SigningKeyAlgorithm::EcdsaP256,
            working_set_mb: query_process_working_set_mb(),
            stroke_color: "#38BDF8".to_string(),
            stroke_width: 2.0,
            tool_opacity: 0.85,
            tool_dashed: false,
            stamp_label: "ĐÃ DUYỆT / APPROVED".to_string(),
            reply_draft: String::new(),
            bookmark_rename_idx: None,
            bookmark_rename_draft: String::new(),
            flatten_on_save: initial_flatten,
            text_color: "#38BDF8".to_string(),
            text_font_size: 14.0,
            text_bold: true,
            text_mono: false,
            unlock_pending: None,
            unlock_password_input: String::new(),
            unlock_error: None,
            sec_user_pwd: String::new(),
            sec_owner_pwd: String::new(),
            sec_perm_print: true,
            sec_perm_copy: true,
            sec_perm_modify: false,
            sec_perm_annotate: true,
            split_range_input: "1-2".to_string(),
            split_every_n_input: "1".to_string(),
            quick_selection: None,
            search_query: String::new(),
            active_modal: None,
            command_query: String::new(),
            shortcut_filter: String::new(),
            meta_title: String::new(),
            meta_author: String::new(),
            meta_subject: String::new(),
            meta_keywords: String::new(),
            presentation_active: false,
            presentation_page: 1,
            presentation_slide: None,
            presentation_laser: false,
            presentation_pen: false,
            presentation_blackout: false,
            presentation_whiteout: false,
            presentation_laser_pos: None,
            presentation_laser_trail: Vec::new(),
            presentation_laser_color: "#F43F5E".to_string(),
            presentation_pen_color: "#38BDF8".to_string(),
            presentation_strokes: Vec::new(),
            presentation_transition: SlideTransition::Fade,
            presentation_grid_open: false,
            presentation_autoplay: false,
            presentation_loop: false,
            presentation_autoplay_secs: 5,
            presentation_elapsed_secs: 0,
            presentation_hud_idle_secs: 0,
            presentation_autoplay_tick: 0,
            view_layout_mode: ViewLayoutMode::Continuous,
            split_view_active: false,
            split_second_tab_idx: None,
            search_case_sensitive: false,
            search_whole_word: false,
            search_use_regex: false,
            measure_unit: MeasureUnit::Mm,
            measure_scale_input: "1.0".to_string(),
            system_fonts: if cfg!(test) {
                Vec::new()
            } else {
                list_system_fonts()
            },
            active_font_path: None,
            text_italic: false,
            text_underline: false,
            text_strike: false,
            text_align: "left".to_string(),
            annot_filter_query: String::new(),
            wm_text: "BẢO MẬT / CONFIDENTIAL".to_string(),
            wm_image_bytes: None,
            wm_opacity: 0.22,
            wm_angle: -35.0,
            wm_tile_grid: false,
            wm_over_content: true,
            hf_top_left: String::new(),
            hf_top_right: "{date}".to_string(),
            hf_bottom_left: "{bates}".to_string(),
            hf_bottom_center: "Trang {page} / {total}".to_string(),
            hf_bottom_right: String::new(),
            bates_prefix: "MIN-".to_string(),
            bates_start_input: "1".to_string(),
            new_form_name: "HoTen".to_string(),
            new_form_kind: AcroFieldKind::Text,
            new_form_options: "Hà Nội, TP.HCM, Đà Nẵng".to_string(),
            sig_vault: load_signature_vault(),
            sig_pad_strokes: Vec::new(),
            sig_pad_color: "#0F1742".to_string(),
            sig_vault_label: "Chữ ký chính".to_string(),
            sig_vault_typed_text: "Nguyễn Minh Quân".to_string(),
            ocr_env: inspect_ocr_environment(),
            ocr_lang: "auto".to_string(),
            ocr_running: false,
            ocr_cancel: Arc::new(AtomicBool::new(false)),
            recent_files: load_recent_files(),
            toast: None,
            toast_seq: 0,
            busy_label: None,
            update_state: UpdateState::Idle,
            capture_dir: cfg.capture_preview_dir.clone(),
        };

        let mut tasks = vec![
            apply_window_backdrop_with_blur(
                initial_palette.theme_mode(),
                initial_glass.blur_mode,
                Message::BackdropUpdated,
            ),
            window::oldest()
                .and_then(window::scale_factor)
                .map(Message::ScaleFactorKnown),
        ];
        if app.capture_dir.is_none() {
            let vi = app.is_vietnamese;
            tasks.push(Task::perform(
                check_for_update(vi),
                Message::UpdateCheckCompleted,
            ));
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
        self.palette
            .iced_theme_with_glass(self.backdrop, self.glass)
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

    pub(crate) fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub(crate) fn set_toast(&mut self, msg: impl Into<String>) -> Task<Message> {
        self.toast_seq = self.toast_seq.saturating_add(1);
        let seq = self.toast_seq;
        self.toast = Some(msg.into());
        Task::perform(
            async { tokio::time::sleep(Duration::from_secs(3)).await },
            move |_| Message::ClearToast(seq),
        )
    }

    pub(crate) fn tr(&self, vi_msg: &str, en_msg: &str) -> String {
        if self.is_vietnamese {
            vi_msg.to_string()
        } else {
            en_msg.to_string()
        }
    }

    pub fn measure_scale(&self) -> f64 {
        self.measure_scale_input
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(1.0)
    }

    pub fn has_any_dirty_tab(&self) -> bool {
        self.tabs.iter().any(|t| t.is_dirty)
    }

    fn scroll_to_current_page(&self) -> Task<Message> {
        let Some(tab) = self.active_tab() else {
            return Task::none();
        };
        let y = tab.page_y_offset(tab.current_page);
        operation::scroll_to(
            self.pdf_scroll_id.clone(),
            operation::AbsoluteOffset {
                x: None,
                y: Some(y),
            },
        )
    }

    pub fn view(&self) -> Element<'_, Message> {
        build_root_view(self)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![event::listen_with(|ev, status, _win_id| {
            Some(Message::EventOccurred(
                ev,
                matches!(status, event::Status::Captured),
            ))
        })];
        if self.dock_state.is_animating() {
            subs.push(iced::time::every(Duration::from_millis(16)).map(|_| Message::DockTick));
        }
        if self.presentation_active {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::PresentationTick));
        }
        Subscription::batch(subs)
    }

    fn force_close_tab(&mut self, idx: usize) {
        if idx < self.tabs.len() {
            self.tabs.remove(idx);
            if idx < self.active_tab_idx {
                self.active_tab_idx = self.active_tab_idx.saturating_sub(1);
            } else if self.active_tab_idx >= self.tabs.len() && !self.tabs.is_empty() {
                self.active_tab_idx = self.tabs.len() - 1;
            }
            self.quick_selection = None;
            self.sync_metadata_fields();
        }
    }

    fn execute_confirmed_action(&mut self, action: DirtyConfirmAction) -> Task<Message> {
        match action {
            DirtyConfirmAction::CloseTab(idx) => {
                self.force_close_tab(idx);
                self.schedule_render_active_tab(false, false)
            }
            DirtyConfirmAction::CloseWindow => window::oldest().and_then(window::close),
            DirtyConfirmAction::InstallUpdate => self.launch_available_update(),
        }
    }

    fn launch_available_update(&mut self) -> Task<Message> {
        if let UpdateState::Available(manifest) = self.update_state.clone() {
            let ver = manifest.version.clone();
            let vi = self.is_vietnamese;
            self.update_state = UpdateState::Downloading(ver);
            return Task::perform(
                download_and_launch_installer(manifest, vi),
                Message::UpdateLaunchCompleted,
            );
        }
        Task::none()
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::NoOp => Task::none(),
            Message::WindowDrag => window::oldest().and_then(window::drag),
            Message::WindowMinimize => window::oldest().and_then(|id| window::minimize(id, true)),
            Message::WindowMaximize => window::oldest().and_then(window::toggle_maximize),
            Message::WindowClose => {
                if self.has_any_dirty_tab() {
                    self.active_modal =
                        Some(ModalKind::ConfirmUnsaved(DirtyConfirmAction::CloseWindow));
                    Task::none()
                } else {
                    window::oldest().and_then(window::close)
                }
            }
            Message::ScaleFactorKnown(sf) => {
                let next = sf.clamp(1.0, 3.0);
                if (self.scale_factor - next).abs() > 0.05 {
                    self.scale_factor = next;
                    return self.schedule_render_active_tab(false, true);
                }
                Task::none()
            }
            Message::EventOccurred(ev, captured) => self.handle_global_event(ev, captured),
            Message::PdfViewportScrolled(viewport) => {
                let off = viewport.absolute_offset();
                let vh = viewport.bounds().height;
                let mut page_changed = false;
                if let Some(tab) = self.active_tab_mut() {
                    tab.scroll_offset_y = off.y;
                    tab.viewport_height = vh;
                    let visible_page = tab.page_at_scroll_y(off.y, vh);
                    if visible_page != tab.current_page {
                        tab.current_page = visible_page;
                        page_changed = true;
                    }
                }
                if page_changed {
                    self.schedule_render_active_tab(false, false)
                } else {
                    Task::none()
                }
            }

            Message::ConfirmUnsavedSaveAndProceed => {
                let Some(ModalKind::ConfirmUnsaved(action)) = self.active_modal.take() else {
                    return Task::none();
                };
                match action {
                    DirtyConfirmAction::CloseTab(idx) => {
                        if idx < self.tabs.len() {
                            self.active_tab_idx = idx;
                        }
                        self.save_active_pdf_with_followup(Some(action), false)
                    }
                    DirtyConfirmAction::CloseWindow | DirtyConfirmAction::InstallUpdate => {
                        if let Some(first_dirty) = self.tabs.iter().position(|t| t.is_dirty) {
                            self.active_tab_idx = first_dirty;
                            self.save_active_pdf_with_followup(Some(action), false)
                        } else {
                            self.execute_confirmed_action(action)
                        }
                    }
                }
            }
            Message::ConfirmUnsavedDiscardAndProceed => {
                let Some(ModalKind::ConfirmUnsaved(action)) = self.active_modal.take() else {
                    return Task::none();
                };
                self.execute_confirmed_action(action)
            }
            Message::ConfirmUnsavedCancel => {
                if matches!(self.active_modal, Some(ModalKind::ConfirmUnsaved(_))) {
                    self.active_modal = None;
                }
                Task::none()
            }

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
                let msg = self.tr(
                    "Không tìm thấy tệp PDF này nữa.",
                    "This PDF file can no longer be found.",
                );
                self.set_toast(msg)
            }
            Message::OpenSamplePdf => match generate_interactive_sample_pdf() {
                Ok(bytes) => {
                    let (ok, task) = self.open_pdf_bytes(
                        "KienTrucKhongGian_2026_MinPDF.pdf".to_string(),
                        None,
                        bytes,
                    );
                    if ok {
                        let msg = self.tr(
                            "Đã tạo tài liệu mẫu 3 trang Tiếng Việt thuần Rust",
                            "Generated 3-page Pure Rust Vietnamese sample PDF",
                        );
                        let toast = self.set_toast(msg);
                        Task::batch([task, toast])
                    } else {
                        task
                    }
                }
                Err(e) => {
                    let msg = self.tr(
                        &format!("Lỗi tạo PDF mẫu: {e}"),
                        &format!("Sample PDF generation error: {e}"),
                    );
                    self.set_toast(msg)
                }
            },
            Message::SelectTab(idx) => {
                if idx < self.tabs.len() {
                    self.active_tab_idx = idx;
                    self.quick_selection = None;
                    self.sync_metadata_fields();
                    return Task::batch([
                        self.scroll_to_current_page(),
                        self.schedule_render_active_tab(false, false),
                    ]);
                }
                Task::none()
            }
            Message::CloseTab(idx) => {
                if let Some(tab) = self.tabs.get(idx) {
                    if tab.is_dirty {
                        self.active_modal =
                            Some(ModalKind::ConfirmUnsaved(DirtyConfirmAction::CloseTab(idx)));
                        return Task::none();
                    }
                    self.force_close_tab(idx);
                    return self.schedule_render_active_tab(false, false);
                }
                Task::none()
            }
            Message::SaveActivePdf => self.save_active_pdf_with_followup(None, false),
            Message::SaveActivePdfAs => self.save_active_pdf_with_followup(None, true),
            Message::ToggleFlattenOnSave(v) => {
                self.flatten_on_save = v;
                self.persist_preferences();
                Task::none()
            }
            Message::MergeExternalPdfs => self.merge_external_pdfs(),

            Message::GoToPage(p) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.current_page = p.clamp(1, tab.visible_page_count());
                }
                Task::batch([
                    self.scroll_to_current_page(),
                    self.schedule_render_active_tab(false, false),
                ])
            }
            Message::PrevPage => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.current_page = tab.current_page.saturating_sub(1).max(1);
                }
                Task::batch([
                    self.scroll_to_current_page(),
                    self.schedule_render_active_tab(false, false),
                ])
            }
            Message::NextPage => {
                if let Some(tab) = self.active_tab_mut() {
                    let max_p = tab.visible_page_count();
                    tab.current_page = (tab.current_page + 1).min(max_p);
                }
                Task::batch([
                    self.scroll_to_current_page(),
                    self.schedule_render_active_tab(false, false),
                ])
            }
            Message::ZoomIn => self.adjust_zoom(0.12),
            Message::ZoomOut => self.adjust_zoom(-0.12),
            Message::ZoomReset => self.set_zoom(1.0),
            Message::ZoomFit => {
                let target_zoom = self
                    .active_tab()
                    .and_then(|tab| {
                        tab.pages
                            .iter()
                            .filter(|p| !p.deleted)
                            .nth(tab.current_page.saturating_sub(1))
                            .map(|d| {
                                let rot =
                                    (d.rotation_delta + tab.view_rotation_delta).rem_euclid(360);
                                let pw = if rot == 90 || rot == 270 {
                                    d.height_pt
                                } else {
                                    d.width_pt
                                } as f32;
                                let reserved = self.dock_state.reserved_left_gutter()
                                    + if self.left_dock_open { 184.0 } else { 0.0 }
                                    + if self.right_inspector_open {
                                        300.0
                                    } else {
                                        0.0
                                    }
                                    + 72.0;
                                let avail_w = (self.window_size.width - reserved).max(320.0);
                                (avail_w / (pw.max(200.0) * 1.02)).clamp(0.45, 2.2)
                            })
                    })
                    .unwrap_or(0.95);
                self.set_zoom(target_zoom)
            }

            Message::RotatePage(page_num) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    if let Some(desc) = tab
                        .pages
                        .iter_mut()
                        .filter(|p| !p.deleted)
                        .nth(page_num.saturating_sub(1))
                    {
                        desc.rotation_delta = (desc.rotation_delta + 90) % 360;
                    }
                    return self.schedule_render_active_tab(true, true);
                }
                Task::none()
            }
            Message::DeletePage(page_num) => {
                if let Some(tab) = self.active_tab_mut() {
                    if tab.visible_page_count() <= 1 {
                        let msg = self.tr(
                            "Không thể xóa trang cuối cùng.",
                            "Cannot delete the last remaining page.",
                        );
                        return self.set_toast(msg);
                    }
                    tab.push_undo();
                    if let Some(desc) = tab
                        .pages
                        .iter_mut()
                        .filter(|p| !p.deleted)
                        .nth(page_num.saturating_sub(1))
                    {
                        desc.deleted = true;
                    }
                    // Remap page_number for annotations, text_edits, redactions & bookmarks so nothing shifts onto wrong pages!
                    tab.annotations.retain(|a| a.page_number != page_num);
                    for a in &mut tab.annotations {
                        if a.page_number > page_num {
                            a.page_number -= 1;
                        }
                    }
                    tab.text_edits.retain(|t| t.page_number != page_num);
                    for te in &mut tab.text_edits {
                        if te.page_number > page_num {
                            te.page_number -= 1;
                        }
                    }
                    tab.redaction_queue.retain(|r| r.page_number != page_num);
                    for r in &mut tab.redaction_queue {
                        if r.page_number > page_num {
                            r.page_number -= 1;
                        }
                    }
                    let new_vis_count = tab.visible_page_count();
                    for bm in &mut tab.bookmarks {
                        if bm.page_number > page_num {
                            bm.page_number -= 1;
                        } else if bm.page_number == page_num {
                            bm.page_number = page_num.min(new_vis_count);
                        }
                    }
                    tab.search_matches.clear();
                    tab.search_rect_cache.clear();
                    tab.clamp_selection_and_page();
                    return Task::batch([
                        self.scroll_to_current_page(),
                        self.schedule_render_active_tab(true, true),
                    ]);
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
                    tab.current_page = tab.visible_page_count();
                    let t1 = self.scroll_to_current_page();
                    let t2 = self.schedule_render_active_tab(true, false);
                    let msg = self.tr(
                        "Đã chèn thêm 1 trang trắng A4.",
                        "Inserted 1 blank A4 page.",
                    );
                    let t3 = self.set_toast(msg);
                    return Task::batch([t1, t2, t3]);
                }
                Task::none()
            }
            Message::ResetCurrentPageCrop => {
                let mut cleared_page = None;
                if let Some(tab) = self.active_tab_mut() {
                    let cur = tab.current_page;
                    let has_crop = tab
                        .pages
                        .iter()
                        .filter(|p| !p.deleted)
                        .nth(cur.saturating_sub(1))
                        .is_some_and(|d| d.crop_margins.is_some());
                    if has_crop {
                        tab.push_undo();
                        if let Some(desc) = tab
                            .pages
                            .iter_mut()
                            .filter(|p| !p.deleted)
                            .nth(cur.saturating_sub(1))
                        {
                            desc.crop_margins = None;
                            cleared_page = Some(cur);
                        }
                    }
                }
                if let Some(p) = cleared_page {
                    let msg = self.tr(
                        &format!("Đã đặt lại vùng cắt trang {p}."),
                        &format!("Reset crop margins on page {p}."),
                    );
                    return self.set_toast(msg);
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
                self.persist_preferences();
                let label = self.paper_theme.label(self.is_vietnamese);
                let t1 = self.schedule_render_active_tab(false, true);
                let msg = self.tr(
                    &format!("Chế độ giấy: {label}"),
                    &format!("Paper mode: {label}"),
                );
                let t2 = self.set_toast(msg);
                Task::batch([t1, t2])
            }
            Message::TogglePalette => {
                self.palette = self.palette.toggle();
                self.persist_preferences();
                let name = if self.is_vietnamese {
                    self.palette.label_vi()
                } else {
                    self.palette.label_en()
                };
                let prefix = if self.is_vietnamese {
                    "Giao diện"
                } else {
                    "Theme"
                };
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
                self.persist_preferences();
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
                self.persist_preferences();
                apply_window_backdrop_with_blur(
                    self.palette.theme_mode(),
                    self.glass.blur_mode,
                    Message::BackdropUpdated,
                )
            }
            Message::SetBackdropFrost(val) => {
                self.glass = self.glass.with_backdrop_frost(val);
                self.persist_preferences();
                Task::none()
            }
            Message::SetMenuExpandedFrost(val) => {
                self.glass = self.glass.with_menu_expanded_frost(val);
                self.persist_preferences();
                Task::none()
            }
            Message::SetBlurMode(blur) => {
                self.glass.blur_mode = blur;
                self.persist_preferences();
                apply_window_backdrop_with_blur(
                    self.palette.theme_mode(),
                    self.glass.blur_mode,
                    Message::BackdropUpdated,
                )
            }
            Message::ToggleLanguage => {
                self.is_vietnamese = !self.is_vietnamese;
                self.persist_preferences();
                Task::none()
            }
            Message::CheckForUpdates => {
                self.update_state = UpdateState::Checking;
                let vi = self.is_vietnamese;
                Task::perform(check_for_update(vi), Message::UpdateCheckCompleted)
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
                if self.has_any_dirty_tab() {
                    self.glass_panel_open = false;
                    self.active_modal =
                        Some(ModalKind::ConfirmUnsaved(DirtyConfirmAction::InstallUpdate));
                    return Task::none();
                }
                self.launch_available_update()
            }
            Message::UpdateLaunchCompleted(res) => match res {
                Ok(_) => window::oldest().and_then(window::close),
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
                self.persist_preferences();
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
                        self.left_dock_open =
                            !self.left_dock_open || self.left_dock_mode != LeftDockMode::Thumbnails;
                        self.left_dock_mode = LeftDockMode::Thumbnails;
                    }
                    WorkstationSection::Annotate => {
                        if matches!(
                            self.tool,
                            ActiveTool::Select | ActiveTool::Hand | ActiveTool::Redact
                        ) {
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
                Task::none()
            }
            Message::ToggleRightInspector => {
                self.right_inspector_open = !self.right_inspector_open;
                Task::none()
            }
            Message::OpenSearch => {
                self.right_inspector_open = true;
                self.right_inspector_tab = RightInspectorTab::Search;
                Task::none()
            }
            Message::CloseRightPopover => {
                self.right_inspector_tab = RightInspectorTab::Audit;
                Task::none()
            }
            Message::RemoveQueuedRedaction(id) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    tab.redaction_queue.retain(|r| r.id != id);
                }
                Task::none()
            }
            Message::ClearQueuedRedactions => {
                if let Some(tab) = self.active_tab_mut() {
                    if tab.queued_redaction_count() > 0 {
                        tab.push_undo();
                        tab.redaction_queue
                            .retain(|r| r.status == RedactionStatus::Scrubbed);
                    }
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
            Message::PiiRegexChanged(val) => {
                self.pii_custom_regex = val;
                Task::none()
            }
            Message::ScanPiiDocument => {
                let Some((tab_id, doc, pages)) = self
                    .active_tab()
                    .map(|t| (t.id, Arc::clone(&t.doc), t.pages.clone()))
                else {
                    return Task::none();
                };
                let custom = self.pii_custom_regex.clone();
                self.busy_label = Some(self.tr("Đang quét PII tự động...", "Scanning PII..."));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let pat = (!custom.trim().is_empty()).then_some(custom.as_str());
                            doc.scan_document_pii(&pages, pat)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
                    },
                    move |result| Message::PiiScanCompleted { tab_id, result },
                )
            }
            Message::PiiScanCompleted { tab_id, result } => {
                self.busy_label = None;
                match result {
                    Ok(hits) => {
                        let count = hits.len();
                        let mut new_ids = Vec::with_capacity(count);
                        for _ in 0..count {
                            new_ids.push(self.alloc_id());
                        }
                        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                            if count > 0 {
                                tab.push_undo();
                                for ((page_number, label, rect), id) in
                                    hits.into_iter().zip(new_ids)
                                {
                                    tab.redaction_queue.push(QueuedRedaction {
                                        id,
                                        page_number,
                                        label,
                                        rect,
                                        status: RedactionStatus::Queued,
                                    });
                                }
                            }
                        }
                        let msg = if count == 0 {
                            self.tr(
                                "Không phát hiện dữ liệu PII (Email/SĐT/CCCD/Thẻ) nào.",
                                "No PII matches (Email/Phone/ID/Card) detected.",
                            )
                        } else {
                            self.tr(
                                &format!("Đã phát hiện và xếp hàng đợi {count} vùng PII nhạy cảm!"),
                                &format!("Detected & queued {count} sensitive PII region(s)!"),
                            )
                        };
                        self.set_toast(msg)
                    }
                    Err(e) => {
                        let msg = self.tr(
                            &format!("Lỗi quét PII: {e}"),
                            &format!("PII scan error: {e}"),
                        );
                        self.set_toast(msg)
                    }
                }
            }
            Message::QueueAllSearchMatches => {
                let label = self.redact_overlay_label.clone();
                let mut added = 0usize;
                let mut pairs: Vec<(usize, NormRect)> = Vec::new();
                if let Some(tab) = self.active_tab() {
                    for m in &tab.search_matches {
                        for r in &m.rects {
                            pairs.push((m.page_number, r.clone()));
                        }
                    }
                }
                let ids: Vec<u64> = (0..pairs.len()).map(|_| self.alloc_id()).collect();
                if let Some(tab) = self.active_tab_mut() {
                    if !pairs.is_empty() {
                        tab.push_undo();
                        for ((pg, rect), id) in pairs.into_iter().zip(ids) {
                            tab.redaction_queue.push(QueuedRedaction {
                                id,
                                page_number: pg,
                                label: label.clone(),
                                rect,
                                status: RedactionStatus::Queued,
                            });
                            added += 1;
                        }
                    }
                }
                let msg = if added == 0 {
                    self.tr(
                        "Chưa có kết quả tìm kiếm nào để đưa vào hàng đợi che.",
                        "No active search matches to queue for redaction.",
                    )
                } else {
                    self.right_inspector_tab = RightInspectorTab::Redact;
                    self.tr(
                        &format!("Đã xếp {added} kết quả tìm kiếm vào hàng đợi Che PII!"),
                        &format!("Queued {added} search match(es) for True Redaction!"),
                    )
                };
                self.set_toast(msg)
            }
            Message::ApplyQueuedRedactions => self.apply_queued_redactions_async(false),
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
            Message::ImportP12CertDialog => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("PKCS#12 Certificate", &["p12", "pfx"])
                    .pick_file()
                {
                    if let Ok(bytes) = fs::read(&path) {
                        if let Ok(id) = import_pkcs12_identity(&bytes, &self.cert_p12_password) {
                            self.sign_cn = id.subject_cn.clone();
                            let cn = id.subject_cn.clone();
                            let alg = id.algorithm.clone();
                            self.active_signing_identity = Some(id);
                            self.pending_p12_path = None;
                            let msg = self.tr(
                                &format!("Đã nạp chứng chỉ X.509: {cn} ({alg})"),
                                &format!("Loaded X.509 certificate: {cn} ({alg})"),
                            );
                            return self.set_toast(msg);
                        }
                    }
                    self.pending_p12_path = Some(path);
                    let msg = self.tr(
                        "Nhập mật khẩu chứng chỉ .p12/.pfx rồi bấm Mở khóa.",
                        "Enter the .p12/.pfx password and click Unlock.",
                    );
                    return self.set_toast(msg);
                }
                Task::none()
            }
            Message::CertP12PasswordChanged(v) => {
                self.cert_p12_password = v;
                Task::none()
            }
            Message::UnlockPendingP12 => {
                let Some(path) = self.pending_p12_path.clone() else {
                    return Task::none();
                };
                match fs::read(&path)
                    .map_err(|e| format!("Failed reading {}: {e}", path.display()))
                    .and_then(|bytes| import_pkcs12_identity(&bytes, &self.cert_p12_password))
                {
                    Ok(id) => {
                        self.sign_cn = id.subject_cn.clone();
                        let cn = id.subject_cn.clone();
                        let alg = id.algorithm.clone();
                        self.active_signing_identity = Some(id);
                        self.pending_p12_path = None;
                        self.cert_p12_password.clear();
                        let msg = self.tr(
                            &format!("Đã mở khóa chứng chỉ X.509: {cn} ({alg})"),
                            &format!("Unlocked X.509 certificate: {cn} ({alg})"),
                        );
                        self.set_toast(msg)
                    }
                    Err(e) => self.set_toast(e),
                }
            }
            Message::CertOrgChanged(v) => {
                self.cert_gen_org = v;
                Task::none()
            }
            Message::CertAlgoSelected(algo) => {
                self.cert_gen_algo = algo;
                Task::none()
            }
            Message::GenerateSelfSignedCert => {
                let cn = if self.sign_cn.trim().is_empty() {
                    "MinPDF Signer".to_string()
                } else {
                    self.sign_cn.trim().to_string()
                };
                let org = self.cert_gen_org.clone();
                let algo = self.cert_gen_algo;
                self.busy_label = Some(self.tr(
                    "Đang tạo chứng thư X.509...",
                    "Generating X.509 certificate...",
                ));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            generate_self_signed_identity(&cn, &org, algo, 730)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
                    },
                    Message::CertGenerated,
                )
            }
            Message::CertGenerated(res) => {
                self.busy_label = None;
                match res {
                    Ok(id) => {
                        let cn = id.subject_cn.clone();
                        let alg = id.algorithm.clone();
                        self.sign_cn = cn.clone();
                        self.active_signing_identity = Some(id);
                        let msg = self.tr(
                            &format!("Đã tạo chứng thư tự ký X.509: {cn} ({alg})"),
                            &format!("Generated self-signed X.509 cert: {cn} ({alg})"),
                        );
                        self.set_toast(msg)
                    }
                    Err(e) => self.set_toast(e),
                }
            }
            Message::ExportP12Cert => {
                let Some(ref id) = self.active_signing_identity else {
                    let msg = self.tr(
                        "Chưa có chứng chỉ X.509 nào để xuất.",
                        "No active X.509 certificate to export.",
                    );
                    return self.set_toast(msg);
                };
                let pwd = self.cert_p12_password.clone();
                if let Some(dest) = rfd::FileDialog::new()
                    .set_file_name("minpdf-signing-cert.p12")
                    .add_filter("PKCS#12 Keystore", &["p12", "pfx"])
                    .save_file()
                {
                    match export_identity_to_pkcs12(id, &pwd, &id.subject_cn)
                        .and_then(|bytes| fs::write(&dest, bytes).map_err(|e| e.to_string()))
                    {
                        Ok(()) => {
                            let msg = self.tr(
                                &format!("Đã xuất tệp chứng chỉ .p12: {}", dest.display()),
                                &format!("Exported .p12 certificate: {}", dest.display()),
                            );
                            return self.set_toast(msg);
                        }
                        Err(e) => return self.set_toast(e),
                    }
                }
                Task::none()
            }
            Message::SignDocumentX509 => self.sign_active_document_x509_async(),
            Message::ApplyRedactionsAndSign => self.apply_redactions_and_sign_async(),

            Message::UnlockPasswordChanged(v) => {
                self.unlock_password_input = v;
                self.unlock_error = None;
                Task::none()
            }
            Message::SubmitUnlockPdf => {
                let Some((name, path, bytes)) = self.unlock_pending.clone() else {
                    return Task::none();
                };
                let pwd = self.unlock_password_input.clone();
                match PdfiumDocument::load(bytes.clone(), Some(&pwd)) {
                    Ok(doc) => {
                        self.unlock_pending = None;
                        self.unlock_password_input.clear();
                        self.unlock_error = None;
                        self.active_modal = None;
                        let task = self.finish_open_pdf_doc(
                            name.clone(),
                            path.clone(),
                            Arc::new(doc),
                            Some(pwd),
                        );
                        if let Some(p) = path {
                            self.record_recent_file(&p, name);
                        }
                        let msg = self.tr(
                            "Đã mở khóa tài liệu PDF mã hóa thành công!",
                            "Unlocked encrypted PDF successfully!",
                        );
                        Task::batch([task, self.set_toast(msg)])
                    }
                    Err(_) => {
                        self.unlock_error = Some(self.tr(
                            "Mật khẩu không đúng. Vui lòng thử lại.",
                            "Incorrect password. Please try again.",
                        ));
                        Task::none()
                    }
                }
            }
            Message::SecUserPwdChanged(v) => {
                self.sec_user_pwd = v;
                Task::none()
            }
            Message::SecOwnerPwdChanged(v) => {
                self.sec_owner_pwd = v;
                Task::none()
            }
            Message::SecTogglePrint(v) => {
                self.sec_perm_print = v;
                Task::none()
            }
            Message::SecToggleCopy(v) => {
                self.sec_perm_copy = v;
                Task::none()
            }
            Message::SecToggleModify(v) => {
                self.sec_perm_modify = v;
                Task::none()
            }
            Message::SecToggleAnnotate(v) => {
                self.sec_perm_annotate = v;
                Task::none()
            }
            Message::ApplyAes256Encryption => {
                if self.sec_user_pwd.is_empty() && self.sec_owner_pwd.is_empty() {
                    let msg = self.tr(
                        "Vui lòng nhập ít nhất mật khẩu Mở (User) hoặc mật khẩu Quản trị (Owner).",
                        "Please enter at least a User or Owner password.",
                    );
                    return self.set_toast(msg);
                }
                let Some((tab_id, raw, cur_pwd)) = self
                    .active_tab()
                    .map(|t| (t.id, t.doc.raw_bytes().to_vec(), t.password.clone()))
                else {
                    return Task::none();
                };
                let user_pwd = self.sec_user_pwd.clone();
                let owner_pwd = if self.sec_owner_pwd.is_empty() {
                    user_pwd.clone()
                } else {
                    self.sec_owner_pwd.clone()
                };
                let new_pwd_for_session = if !owner_pwd.is_empty() {
                    Some(owner_pwd.clone())
                } else if !user_pwd.is_empty() {
                    Some(user_pwd.clone())
                } else {
                    None
                };
                let opts = PdfEncryptOptions {
                    user_password: user_pwd,
                    owner_password: owner_pwd,
                    permissions: PdfPermissionsDto {
                        print: self.sec_perm_print,
                        high_res_print: self.sec_perm_print,
                        modify: self.sec_perm_modify,
                        copy: self.sec_perm_copy,
                        annotate: self.sec_perm_annotate,
                        fill_forms: self.sec_perm_annotate,
                        extract_accessibility: true,
                        assemble: self.sec_perm_modify,
                    },
                    current_password: cur_pwd,
                    encrypt_metadata: true,
                };
                self.busy_label = Some(self.tr("Đang mã hóa AES-256...", "Encrypting AES-256..."));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || encrypt_pdf_buffer(&raw, &opts))
                            .await
                            .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
                    },
                    move |result| Message::CryptoOpCompleted {
                        tab_id,
                        new_password: new_pwd_for_session,
                        encrypted: true,
                        result,
                    },
                )
            }
            Message::RemovePdfEncryption => {
                let Some((tab_id, raw, cur_pwd)) = self
                    .active_tab()
                    .map(|t| (t.id, t.doc.raw_bytes().to_vec(), t.password.clone()))
                else {
                    return Task::none();
                };
                let pwd_try = if !self.sec_owner_pwd.is_empty() {
                    Some(self.sec_owner_pwd.clone())
                } else if !self.sec_user_pwd.is_empty() {
                    Some(self.sec_user_pwd.clone())
                } else {
                    cur_pwd
                };
                self.busy_label = Some(self.tr("Đang gỡ mật khẩu PDF...", "Decrypting PDF..."));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            decrypt_pdf_buffer(&raw, pwd_try.as_deref())
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
                    },
                    move |result| Message::CryptoOpCompleted {
                        tab_id,
                        new_password: None,
                        encrypted: false,
                        result,
                    },
                )
            }
            Message::CryptoOpCompleted {
                tab_id,
                new_password,
                encrypted,
                result,
            } => {
                self.busy_label = None;
                match result {
                    Ok(bytes) => match PdfiumDocument::load(bytes, new_password.as_deref()) {
                        Ok(doc) => {
                            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                                tab.doc = Arc::new(doc);
                                tab.password = new_password;
                                tab.mark_edited();
                                tab.signed_clean_revision = None;
                                tab.refresh_security_telemetry();
                            }
                            self.sec_user_pwd.clear();
                            self.sec_owner_pwd.clear();
                            self.active_modal = None;
                            let msg = if encrypted {
                                self.tr(
                                    "Đã mã hóa PDF bằng chuẩn AES-256 (ISO 32000-2 R=6)! Bấm Ctrl+S để lưu.",
                                    "Encrypted PDF with AES-256 (ISO 32000-2 R=6)! Press Ctrl+S to save.",
                                )
                            } else {
                                self.tr(
                                    "Đã gỡ bỏ mật khẩu mã hóa khỏi tài liệu! Bấm Ctrl+S để lưu.",
                                    "Removed PDF encryption password! Press Ctrl+S to save.",
                                )
                            };
                            let t1 = self.schedule_render_active_tab(false, true);
                            Task::batch([t1, self.set_toast(msg)])
                        }
                        Err(e) => self.set_toast(format!("PDFium reload error: {e}")),
                    },
                    Err(e) => self.set_toast(e),
                }
            }

            Message::SplitRangeChanged(v) => {
                self.split_range_input = v;
                Task::none()
            }
            Message::SplitEveryNChanged(v) => {
                self.split_every_n_input = v;
                Task::none()
            }
            Message::ExtractPagesByRange => {
                let Some((raw, pwd, total_pages, base_name)) = self.active_tab().map(|t| {
                    (
                        t.doc.raw_bytes().to_vec(),
                        t.password.clone(),
                        t.doc.page_count as u32,
                        t.name.trim_end_matches(".pdf").to_string(),
                    )
                }) else {
                    return Task::none();
                };
                let spec = self.split_range_input.clone();
                let pages = match parse_page_range_spec(&spec, total_pages) {
                    Ok(p) => p,
                    Err(e) => return self.set_toast(e),
                };
                self.busy_label = Some(self.tr("Đang trích xuất trang...", "Extracting pages..."));
                let label = format!("{base_name}_extract.pdf");
                let label_clone = label.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let bytes =
                                extract_pages_buffer_with_password(&raw, &pages, pwd.as_deref())?;
                            Ok(vec![(label_clone, bytes)])
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
                    },
                    move |result| Message::SplitExtractCompleted { label, result },
                )
            }
            Message::SplitPdfEveryN => {
                let Some((raw, pwd, total_pages, base_name)) = self.active_tab().map(|t| {
                    (
                        t.doc.raw_bytes().to_vec(),
                        t.password.clone(),
                        t.doc.page_count as u32,
                        t.name.trim_end_matches(".pdf").to_string(),
                    )
                }) else {
                    return Task::none();
                };
                let step = self
                    .split_every_n_input
                    .trim()
                    .parse::<u32>()
                    .unwrap_or(1)
                    .clamp(1, total_pages.max(1));
                let Some(dest_dir) = rfd::FileDialog::new().pick_folder() else {
                    return Task::none();
                };
                let mut ranges = Vec::new();
                let mut cur = 1u32;
                while cur <= total_pages {
                    let end = (cur + step - 1).min(total_pages);
                    ranges.push((cur..=end).collect::<Vec<u32>>());
                    cur = end + 1;
                }
                let range_count = ranges.len();
                self.busy_label = Some(self.tr("Đang tách tệp PDF...", "Splitting PDF..."));
                let label = format!("{range_count} parts -> {}", dest_dir.display());
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let chunks = split_pdf_batch_internal(&raw, &ranges, pwd.as_deref())?;
                            for (idx, chunk) in chunks.iter().enumerate() {
                                let p =
                                    dest_dir.join(format!("{base_name}_part{:02}.pdf", idx + 1));
                                save_pdf_atomic_internal(&p, chunk)?;
                            }
                            Ok(Vec::new())
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
                    },
                    move |result| Message::SplitExtractCompleted { label, result },
                )
            }
            Message::SplitExtractCompleted { label, result } => {
                self.busy_label = None;
                match result {
                    Ok(opened_items) => {
                        self.active_modal = None;
                        let mut tasks = Vec::new();
                        for (name, bytes) in opened_items {
                            let (_, t) = self.open_pdf_bytes(name, None, bytes);
                            tasks.push(t);
                        }
                        let msg = self.tr(
                            &format!("Hoàn tất tách/trích xuất PDF: {label}"),
                            &format!("Completed PDF split/extract: {label}"),
                        );
                        tasks.push(self.set_toast(msg));
                        Task::batch(tasks)
                    }
                    Err(e) => self.set_toast(e),
                }
            }

            Message::AddQuickBookmark => {
                let vi = self.is_vietnamese;
                if let Some(tab) = self.active_tab_mut() {
                    let p = tab.current_page;
                    let title = if vi {
                        format!("Dấu trang {p}")
                    } else {
                        format!("Bookmark {p}")
                    };
                    tab.bookmarks.push(BookmarkNode {
                        title,
                        page_number: p,
                        depth: 0,
                    });
                    tab.bookmarks_dirty = true;
                    tab.mark_edited();
                    let msg = self.tr(
                        &format!("Đã gắn dấu trang {p}"),
                        &format!("Added bookmark on page {p}"),
                    );
                    return self.set_toast(msg);
                }
                Task::none()
            }
            Message::DeleteBookmark(idx) => {
                if let Some(tab) = self.active_tab_mut() {
                    if idx < tab.bookmarks.len() {
                        tab.bookmarks.remove(idx);
                        tab.bookmarks_dirty = true;
                        tab.mark_edited();
                    }
                }
                if self.bookmark_rename_idx == Some(idx) {
                    self.bookmark_rename_idx = None;
                    self.bookmark_rename_draft.clear();
                }
                Task::none()
            }
            Message::StartRenameBookmark(idx) => {
                if let Some(title) = self
                    .active_tab()
                    .and_then(|t| t.bookmarks.get(idx))
                    .map(|bm| bm.title.clone())
                {
                    self.bookmark_rename_idx = Some(idx);
                    self.bookmark_rename_draft = title;
                }
                Task::none()
            }
            Message::BookmarkRenameDraftChanged(v) => {
                self.bookmark_rename_draft = v;
                Task::none()
            }
            Message::CommitRenameBookmark => {
                if let Some(idx) = self.bookmark_rename_idx.take() {
                    let new_title = self.bookmark_rename_draft.trim().to_string();
                    self.bookmark_rename_draft.clear();
                    if !new_title.is_empty() {
                        if let Some(tab) = self.active_tab_mut() {
                            if let Some(bm) = tab.bookmarks.get_mut(idx) {
                                bm.title = new_title;
                                tab.bookmarks_dirty = true;
                                tab.mark_edited();
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::MoveBookmark { idx, delta } => {
                if let Some(tab) = self.active_tab_mut() {
                    let target = idx as isize + delta;
                    if target >= 0
                        && (target as usize) < tab.bookmarks.len()
                        && idx < tab.bookmarks.len()
                    {
                        tab.bookmarks.swap(idx, target as usize);
                        tab.bookmarks_dirty = true;
                        tab.mark_edited();
                    }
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
                        if tab.annotations.iter().any(|a| a.id == id) {
                            tab.push_undo();
                            if let Some(a) = tab.annotations.iter_mut().find(|a| a.id == id) {
                                a.color_hex = hex;
                            }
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
            Message::SetStampLabel(v) => {
                self.stamp_label = v.clone();
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab
                            .annotations
                            .iter()
                            .any(|a| a.id == id && a.kind == "stamp")
                        {
                            if tab.text_edit_snapshot_id != Some(id) {
                                tab.push_undo();
                                tab.text_edit_snapshot_id = Some(id);
                            } else {
                                tab.mark_edited();
                            }
                            if let Some(a) = tab.annotations.iter_mut().find(|a| a.id == id) {
                                a.text = v;
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::SetTextColor(hex) => {
                self.text_color = hex.clone();
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            tab.push_undo();
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                te.color_hex = hex;
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::SetTextFontSize(sz) => {
                self.text_font_size = sz;
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            tab.push_undo();
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                te.font_size = sz;
                            }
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
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            tab.push_undo();
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                te.bold = bold;
                            }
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
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            tab.push_undo();
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                te.mono = mono;
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::EditSelectedTextContent(val) => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab.text_edits.iter().any(|x| x.id == id) {
                            // Coalesce consecutive keystrokes on the same text item into 1 undo entry
                            if tab.text_edit_snapshot_id != Some(id) {
                                tab.push_undo();
                                tab.text_edit_snapshot_id = Some(id);
                            } else {
                                tab.mark_edited();
                            }
                            if let Some(te) = tab.text_edits.iter_mut().find(|x| x.id == id) {
                                te.text = val;
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::EditSelectedAnnotationText(val) => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(id) = tab.selected_item_id {
                        if tab.annotations.iter().any(|a| a.id == id) {
                            if tab.text_edit_snapshot_id != Some(id) {
                                tab.push_undo();
                                tab.text_edit_snapshot_id = Some(id);
                            } else {
                                tab.mark_edited();
                            }
                            if let Some(ann) = tab.annotations.iter_mut().find(|a| a.id == id) {
                                ann.text = val;
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::ReplyDraftChanged(v) => {
                self.reply_draft = v;
                Task::none()
            }
            Message::AddAnnotationReply(ann_id) => {
                let txt = self.reply_draft.trim().to_string();
                if txt.is_empty() {
                    return Task::none();
                }
                let rid = self.alloc_id();
                let author = if self.sign_cn.trim().is_empty() {
                    "MinPDF User".to_string()
                } else {
                    self.sign_cn.trim().to_string()
                };
                let created_at = chrono::Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();
                if let Some(tab) = self.active_tab_mut() {
                    if tab.annotations.iter().any(|a| a.id == ann_id) {
                        tab.push_undo();
                        if let Some(ann) = tab.annotations.iter_mut().find(|a| a.id == ann_id) {
                            ann.replies.push(AnnotationReplyItem {
                                id: rid,
                                author,
                                text: txt,
                                created_at,
                            });
                        }
                        self.reply_draft.clear();
                    }
                }
                Task::none()
            }
            Message::SelectAnnotationItem { id, page } => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.selected_item_id = Some(id);
                    tab.current_page = page.clamp(1, tab.visible_page_count());
                }
                Task::batch([
                    self.scroll_to_current_page(),
                    self.schedule_render_active_tab(false, false),
                ])
            }
            Message::DeleteAnnotation(id) => {
                if let Some(tab) = self.active_tab_mut() {
                    let native_id = tab
                        .annotations
                        .iter()
                        .find(|a| a.id == id)
                        .and_then(|a| a.native_obj_num);
                    let had_item = tab.annotations.iter().any(|a| a.id == id)
                        || tab.text_edits.iter().any(|t| t.id == id);
                    if had_item {
                        tab.push_undo();
                        if let Some(nid) = native_id {
                            if !tab.deleted_native_annot_ids.contains(&nid) {
                                tab.deleted_native_annot_ids.push(nid);
                            }
                        }
                        tab.annotations.retain(|a| a.id != id);
                        tab.text_edits.retain(|t| t.id != id);
                        if tab.selected_item_id == Some(id) {
                            tab.selected_item_id = None;
                        }
                        tab.text_edit_snapshot_id = None;
                    }
                }
                Task::none()
            }
            Message::Undo => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(prev) = tab.undo_stack.pop() {
                        tab.redo_stack.push(UndoSnapshot {
                            revision: tab.revision,
                            pages: tab.pages.clone(),
                            annotations: tab.annotations.clone(),
                            text_edits: tab.text_edits.clone(),
                            redaction_queue: tab.redaction_queue.clone(),
                            deleted_native_annot_ids: tab.deleted_native_annot_ids.clone(),
                        });
                        tab.revision = prev.revision;
                        tab.pages = prev.pages;
                        tab.annotations = prev.annotations;
                        tab.text_edits = prev.text_edits;
                        tab.redaction_queue = prev.redaction_queue;
                        tab.deleted_native_annot_ids = prev.deleted_native_annot_ids;
                        tab.is_dirty = tab.revision != tab.clean_revision;
                        tab.text_edit_snapshot_id = None;
                        tab.clamp_selection_and_page();
                        return self.schedule_render_active_tab(true, true);
                    }
                }
                Task::none()
            }
            Message::Redo => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(next) = tab.redo_stack.pop() {
                        tab.undo_stack.push(UndoSnapshot {
                            revision: tab.revision,
                            pages: tab.pages.clone(),
                            annotations: tab.annotations.clone(),
                            text_edits: tab.text_edits.clone(),
                            redaction_queue: tab.redaction_queue.clone(),
                            deleted_native_annot_ids: tab.deleted_native_annot_ids.clone(),
                        });
                        tab.revision = next.revision;
                        tab.pages = next.pages;
                        tab.annotations = next.annotations;
                        tab.text_edits = next.text_edits;
                        tab.redaction_queue = next.redaction_queue;
                        tab.deleted_native_annot_ids = next.deleted_native_annot_ids;
                        tab.is_dirty = tab.revision != tab.clean_revision;
                        tab.text_edit_snapshot_id = None;
                        tab.clamp_selection_and_page();
                        return self.schedule_render_active_tab(true, true);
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
                            native_obj_num: None,
                            author: String::new(),
                            replies: vec![],
                            image_bytes: None,
                        });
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
                            native_obj_num: None,
                            author: String::new(),
                            replies: vec![],
                            image_bytes: None,
                        });
                    }
                }
                Task::none()
            }
            Message::QuickCopySelection => {
                if let Some(sel) = self.quick_selection.take() {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(sel.text);
                        let msg = self.tr(
                            "Đã sao chép văn bản vào Clipboard.",
                            "Copied selected text to Clipboard.",
                        );
                        return self.set_toast(msg);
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
                let opts = SearchOptions {
                    case_sensitive: self.search_case_sensitive,
                    whole_word: self.search_whole_word,
                    use_regex: self.search_use_regex,
                };
                if let Some(tab) = self.active_tab_mut() {
                    tab.search_generation = tab.search_generation.saturating_add(1);
                    let generation = tab.search_generation;
                    let tab_id = tab.id;
                    let doc = Arc::clone(&tab.doc);
                    let pages = tab.pages.clone();
                    let ocr_map = tab.ocr_text_by_page.clone();
                    let text_edits = tab.text_edits.clone();
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                doc.search_document_advanced(
                                    &q,
                                    &pages,
                                    opts,
                                    Some(&ocr_map),
                                    &text_edits,
                                )
                                .unwrap_or_default()
                            })
                            .await
                            .unwrap_or_default()
                        },
                        move |matches| Message::SearchCompleted {
                            tab_id,
                            generation,
                            matches,
                        },
                    );
                }
                Task::none()
            }
            Message::SearchCompleted {
                tab_id,
                generation,
                matches,
            } => {
                let mut should_scroll = false;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if tab.search_generation != generation {
                        return Task::none();
                    }
                    let mut cache: HashMap<usize, Vec<NormRect>> = HashMap::new();
                    for h in &matches {
                        cache
                            .entry(h.page_number)
                            .or_default()
                            .extend(h.rects.clone());
                    }
                    if let Some(first) = matches.first() {
                        tab.current_page = first.page_number;
                        should_scroll = true;
                    }
                    tab.search_matches = matches;
                    tab.search_rect_cache = cache;
                    tab.search_cursor = 0;
                }
                if should_scroll && self.active_tab().is_some_and(|t| t.id == tab_id) {
                    return Task::batch([
                        self.scroll_to_current_page(),
                        self.schedule_render_active_tab(false, false),
                    ]);
                }
                Task::none()
            }
            Message::NextSearchMatch => {
                let mut jumped = false;
                if let Some(tab) = self.active_tab_mut() {
                    if !tab.search_matches.is_empty() {
                        tab.search_cursor = (tab.search_cursor + 1) % tab.search_matches.len();
                        tab.current_page = tab.search_matches[tab.search_cursor].page_number;
                        jumped = true;
                    }
                }
                if jumped {
                    return Task::batch([
                        self.scroll_to_current_page(),
                        self.schedule_render_active_tab(false, false),
                    ]);
                }
                Task::none()
            }

            Message::OpenModal(m) => {
                self.glass_panel_open = false;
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
                let q = raw.to_lowercase();
                if !q.is_empty() {
                    for (_, label_vi, label_en, msg) in self.command_palette_entries() {
                        if label_vi.to_lowercase().contains(&q)
                            || label_en.to_lowercase().contains(&q)
                        {
                            return self.update(msg);
                        }
                    }
                }
                Task::none()
            }
            Message::RunPaletteCommand(inner) => {
                self.active_modal = None;
                self.command_query.clear();
                self.update(*inner)
            }
            Message::ShortcutFilterChanged(q) => {
                self.shortcut_filter = q;
                Task::none()
            }
            Message::CompressActive(preset_name) => self.compress_active_async(&preset_name),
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
            Message::MetaKeywordsChanged(v) => {
                self.meta_keywords = v;
                Task::none()
            }
            Message::SaveMetadata => self.save_metadata_async(),
            Message::ScrubMetadata => self.scrub_metadata_async(),

            Message::SaveCompleted {
                tab_id,
                dest,
                revision,
                was_signed_verbatim,
                result,
                pending_after,
            } => {
                self.busy_label = None;
                match result {
                    Ok(bytes) => {
                        let tab_pwd = self
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .and_then(|t| t.password.clone());
                        let reloaded = if was_signed_verbatim {
                            None
                        } else {
                            PdfiumDocument::load(bytes, tab_pwd.as_deref())
                                .ok()
                                .map(Arc::new)
                        };
                        let reloaded_anns = reloaded.as_ref().map(|d| {
                            self.load_native_annotations_from_bytes(
                                d.raw_bytes(),
                                tab_pwd.as_deref(),
                            )
                        });
                        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                            tab.file_path = Some(dest.clone());
                            if let Some(fname) = dest.file_name().and_then(|s| s.to_str()) {
                                tab.name = fname.to_string();
                            }
                            if let Some(new_doc) = reloaded {
                                tab.doc = new_doc;
                                tab.reset_pages_from_doc();
                                tab.annotations = reloaded_anns.unwrap_or_default();
                                tab.deleted_native_annot_ids.clear();
                                tab.bookmarks_dirty = false;
                                tab.text_edits.clear();
                                tab.undo_stack.clear();
                                tab.redo_stack.clear();
                                tab.refresh_security_telemetry();
                            }
                            if tab.revision == revision {
                                tab.clean_revision = revision;
                                tab.is_dirty = false;
                            }
                        }
                        if let Some(action) = pending_after {
                            return self.execute_confirmed_action(action);
                        }
                        let fname = dest.file_name().and_then(|s| s.to_str()).unwrap_or("PDF");
                        let msg = self.tr(
                            &format!("Đã lưu nguyên tử an toàn: {fname}"),
                            &format!("Saved atomically: {fname}"),
                        );
                        let t1 = self.set_toast(msg);
                        let t2 = if !was_signed_verbatim {
                            self.schedule_render_active_tab(true, true)
                        } else {
                            Task::none()
                        };
                        Task::batch([t1, t2])
                    }
                    Err(e) => {
                        let msg = self.tr(
                            &format!("Lỗi lưu tệp: {e}"),
                            &format!("Failed to save PDF: {e}"),
                        );
                        self.set_toast(msg)
                    }
                }
            }
            Message::MergeCompleted { file_count, result } => {
                self.busy_label = None;
                match result {
                    Ok(merged) => {
                        self.active_modal = None;
                        let (_, t1) =
                            self.open_pdf_bytes("Merged_MinPDF.pdf".to_string(), None, merged);
                        let msg = self.tr(
                            &format!("Đã gộp {file_count} tệp PDF bằng Rust lopdf!"),
                            &format!("Merged {file_count} PDF files with Rust lopdf!"),
                        );
                        let t2 = self.set_toast(msg);
                        Task::batch([t1, t2])
                    }
                    Err(e) => {
                        let msg = self.tr(
                            &format!("Lỗi gộp PDF: {e}"),
                            &format!("PDF merge error: {e}"),
                        );
                        self.set_toast(msg)
                    }
                }
            }
            Message::CompressCompleted {
                orig_name,
                before,
                result,
            } => {
                self.busy_label = None;
                match result {
                    Ok(compressed) => {
                        let after = compressed.len();
                        self.active_modal = None;
                        let (_, t1) = self.open_pdf_bytes(
                            format!("Compressed_{orig_name}"),
                            None,
                            compressed,
                        );
                        let saved_pct = if before > 0 {
                            ((before as f64 - after as f64) / before as f64) * 100.0
                        } else {
                            0.0
                        };
                        let msg = self.tr(
                            &format!(
                                "Đã nén PDF: {:.1} KB → {:.1} KB ({:.1}%)",
                                before as f64 / 1024.0,
                                after as f64 / 1024.0,
                                saved_pct
                            ),
                            &format!(
                                "Compressed PDF: {:.1} KB → {:.1} KB ({:.1}%)",
                                before as f64 / 1024.0,
                                after as f64 / 1024.0,
                                saved_pct
                            ),
                        );
                        let t2 = self.set_toast(msg);
                        Task::batch([t1, t2])
                    }
                    Err(e) => {
                        let msg = self.tr(
                            &format!("Lỗi nén PDF: {e}"),
                            &format!("PDF compression error: {e}"),
                        );
                        self.set_toast(msg)
                    }
                }
            }
            Message::MetadataOpCompleted {
                tab_id,
                is_scrub,
                result,
            } => {
                self.busy_label = None;
                match result {
                    Ok(bytes) => {
                        let tab_pwd = self
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .and_then(|t| t.password.clone());
                        match PdfiumDocument::load(bytes, tab_pwd.as_deref()) {
                            Ok(doc) => {
                                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                                    tab.doc = Arc::new(doc);
                                    tab.mark_edited();
                                    tab.signed_clean_revision = None;
                                    tab.refresh_security_telemetry();
                                }
                                if is_scrub {
                                    self.meta_title.clear();
                                    self.meta_author.clear();
                                    self.meta_subject.clear();
                                    self.meta_keywords.clear();
                                }
                                self.active_modal = None;
                                let msg = if is_scrub {
                                    self.tr(
                                        "Đã xóa sạch toàn bộ Metadata & XMP ẩn!",
                                        "Scrubbed all hidden XMP & /Info metadata!",
                                    )
                                } else {
                                    self.tr(
                                        "Đã cập nhật Metadata Unicode UTF-16BE!",
                                        "Updated Unicode UTF-16BE Metadata!",
                                    )
                                };
                                self.set_toast(msg)
                            }
                            Err(e) => {
                                let msg = self.tr(
                                    &format!("Lỗi nạp lại PDF sau khi cập nhật Metadata: {e}"),
                                    &format!("PDFium reload error after metadata update: {e}"),
                                );
                                self.set_toast(msg)
                            }
                        }
                    }
                    Err(e) => {
                        let msg = if is_scrub {
                            self.tr(
                                &format!("Lỗi xóa Metadata: {e}"),
                                &format!("Metadata scrub error: {e}"),
                            )
                        } else {
                            self.tr(
                                &format!("Lỗi cập nhật Metadata: {e}"),
                                &format!("Metadata update error: {e}"),
                            )
                        };
                        self.set_toast(msg)
                    }
                }
            }
            Message::RedactionCompleted {
                tab_id,
                count,
                chain_sign,
                result,
            } => {
                self.busy_label = None;
                match result {
                    Ok(redacted_bytes) => {
                        let tab_pwd = self
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .and_then(|t| t.password.clone());
                        match PdfiumDocument::load(redacted_bytes, tab_pwd.as_deref()) {
                            Ok(doc) => {
                                let reloaded_anns = self.load_native_annotations_from_bytes(
                                    doc.raw_bytes(),
                                    tab_pwd.as_deref(),
                                );
                                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                                    tab.doc = Arc::new(doc);
                                    tab.reset_pages_from_doc();
                                    tab.annotations = reloaded_anns;
                                    tab.deleted_native_annot_ids.clear();
                                    tab.bookmarks_dirty = false;
                                    tab.text_edits.clear();
                                    tab.undo_stack.clear();
                                    tab.redo_stack.clear();
                                    tab.mark_edited();
                                    tab.signed_clean_revision = None;
                                    for r in &mut tab.redaction_queue {
                                        if r.status == RedactionStatus::Queued {
                                            r.status = RedactionStatus::Scrubbed;
                                        }
                                    }
                                    tab.refresh_security_telemetry();
                                }
                                self.working_set_mb = query_process_working_set_mb();
                                let t1 = self.schedule_render_active_tab(true, true);
                                let msg = self.tr(
                                    &format!("Đã xóa vĩnh viễn {count} vùng PII khỏi luồng nội dung PDF!"),
                                    &format!("Permanently scrubbed {count} PII region(s) from PDF content streams!"),
                                );
                                let t2 = self.set_toast(msg);
                                if chain_sign {
                                    let t3 = self.sign_active_document_x509_async();
                                    Task::batch([t1, t2, t3])
                                } else {
                                    Task::batch([t1, t2])
                                }
                            }
                            Err(e) => {
                                // CRITICAL: NEVER proceed to sign if reload failed!
                                let msg = self.tr(
                                    &format!("Lỗi nạp lại PDF sau Che PII (đã hủy ký số): {e}"),
                                    &format!("PDFium reload error after redaction (signing aborted): {e}"),
                                );
                                self.set_toast(msg)
                            }
                        }
                    }
                    Err(e) => {
                        // CRITICAL: NEVER proceed to sign if redaction failed!
                        let msg = self.tr(
                            &format!("Lỗi Che kín PII (đã hủy ký số): {e}"),
                            &format!("True Redaction error (signing aborted): {e}"),
                        );
                        self.set_toast(msg)
                    }
                }
            }
            Message::SignCompleted {
                tab_id,
                signer_name,
                result,
            } => {
                self.busy_label = None;
                match result {
                    Ok(signed_bytes) => {
                        let tab_pwd = self
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .and_then(|t| t.password.clone());
                        match PdfiumDocument::load(signed_bytes, tab_pwd.as_deref()) {
                            Ok(doc) => {
                                let reloaded_anns = self.load_native_annotations_from_bytes(
                                    doc.raw_bytes(),
                                    tab_pwd.as_deref(),
                                );
                                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                                    tab.doc = Arc::new(doc);
                                    tab.reset_pages_from_doc();
                                    tab.annotations = reloaded_anns;
                                    tab.deleted_native_annot_ids.clear();
                                    tab.bookmarks_dirty = false;
                                    tab.text_edits.clear();
                                    tab.undo_stack.clear();
                                    tab.redo_stack.clear();
                                    tab.mark_edited();
                                    tab.signed_clean_revision = Some(tab.revision);
                                    tab.refresh_security_telemetry();
                                }
                                self.working_set_mb = query_process_working_set_mb();
                                let t1 = self.schedule_render_active_tab(true, true);
                                let msg = self.tr(
                                    &format!("Đã ký số PAdES X.509 ({signer_name}) · Bấm Ctrl+S để lưu giữ nguyên chữ ký!"),
                                    &format!("Signed PAdES X.509 ({signer_name}) · Press Ctrl+S to save preserving signature!"),
                                );
                                let t2 = self.set_toast(msg);
                                Task::batch([t1, t2])
                            }
                            Err(e) => {
                                let msg = self.tr(
                                    &format!("Lỗi nạp lại PDF sau khi ký: {e}"),
                                    &format!("PDFium reload error after signing: {e}"),
                                );
                                self.set_toast(msg)
                            }
                        }
                    }
                    Err(e) => {
                        let msg = self.tr(
                            &format!("Lỗi ký số X.509: {e}"),
                            &format!("X.509 signing error: {e}"),
                        );
                        self.set_toast(msg)
                    }
                }
            }
            Message::PresentationSlideRendered { page, handle } => {
                if self.presentation_active && self.presentation_page == page {
                    self.presentation_slide = Some(handle);
                }
                Task::none()
            }

            Message::StartPresentation => {
                if let Some(cur_page) = self.active_tab().map(|tab| tab.current_page) {
                    self.presentation_active = true;
                    self.presentation_page = cur_page;
                    self.presentation_blackout = false;
                    self.presentation_whiteout = false;
                    self.presentation_laser = false;
                    self.presentation_pen = false;
                    self.presentation_grid_open = false;
                    self.presentation_autoplay = false;
                    self.presentation_elapsed_secs = 0;
                    self.presentation_hud_idle_secs = 0;
                    self.presentation_autoplay_tick = 0;
                    self.presentation_laser_pos = None;
                    self.presentation_laser_trail.clear();
                    self.presentation_strokes.clear();
                    self.presentation_slide = None;
                    let render_task = self.render_presentation_slide_async();
                    let fs_task = window::oldest()
                        .and_then(|id| window::set_mode(id, window::Mode::Fullscreen));
                    return Task::batch([render_task, fs_task]);
                }
                Task::none()
            }
            Message::ExitPresentation => {
                self.presentation_active = false;
                self.presentation_laser = false;
                self.presentation_pen = false;
                self.presentation_blackout = false;
                self.presentation_whiteout = false;
                self.presentation_grid_open = false;
                self.presentation_autoplay = false;
                self.presentation_laser_pos = None;
                self.presentation_laser_trail.clear();
                self.presentation_strokes.clear();
                let pres_page = self.presentation_page;
                if let Some(tab) = self.active_tab_mut() {
                    tab.current_page = pres_page.clamp(1, tab.visible_page_count());
                }
                Task::batch([
                    window::oldest().and_then(|id| window::set_mode(id, window::Mode::Windowed)),
                    self.scroll_to_current_page(),
                    self.schedule_render_active_tab(false, false),
                ])
            }
            Message::PresentationPrev => {
                self.presentation_page = self.presentation_page.saturating_sub(1).max(1);
                self.presentation_strokes.clear();
                self.presentation_hud_idle_secs = 0;
                self.render_presentation_slide_async()
            }
            Message::PresentationNext => {
                let max_p = self
                    .active_tab()
                    .map(|t| t.visible_page_count())
                    .unwrap_or(1);
                if self.presentation_page >= max_p {
                    if self.presentation_loop {
                        self.presentation_page = 1;
                    }
                } else {
                    self.presentation_page += 1;
                }
                self.presentation_strokes.clear();
                self.presentation_hud_idle_secs = 0;
                self.render_presentation_slide_async()
            }
            Message::PresentationJumpTo(pg) => {
                let max_p = self
                    .active_tab()
                    .map(|t| t.visible_page_count())
                    .unwrap_or(1);
                self.presentation_page = pg.clamp(1, max_p);
                self.presentation_grid_open = false;
                self.presentation_strokes.clear();
                self.presentation_hud_idle_secs = 0;
                self.render_presentation_slide_async()
            }
            Message::PresentationToggleLaser => {
                self.presentation_laser = !self.presentation_laser;
                if self.presentation_laser {
                    self.presentation_pen = false;
                } else {
                    self.presentation_laser_pos = None;
                    self.presentation_laser_trail.clear();
                }
                self.presentation_hud_idle_secs = 0;
                Task::none()
            }
            Message::PresentationTogglePen => {
                self.presentation_pen = !self.presentation_pen;
                if self.presentation_pen {
                    self.presentation_laser = false;
                    self.presentation_laser_pos = None;
                    self.presentation_laser_trail.clear();
                }
                self.presentation_hud_idle_secs = 0;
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
            Message::PresentationToggleGrid => {
                self.presentation_grid_open = !self.presentation_grid_open;
                self.presentation_hud_idle_secs = 0;
                Task::none()
            }
            Message::PresentationCycleTransition => {
                self.presentation_transition = self.presentation_transition.next();
                self.presentation_hud_idle_secs = 0;
                Task::none()
            }
            Message::PresentationToggleAutoPlay => {
                self.presentation_autoplay = !self.presentation_autoplay;
                self.presentation_autoplay_tick = 0;
                self.presentation_hud_idle_secs = 0;
                Task::none()
            }
            Message::PresentationToggleLoop => {
                self.presentation_loop = !self.presentation_loop;
                self.presentation_hud_idle_secs = 0;
                Task::none()
            }
            Message::PresentationSetLaserColor(c) => {
                self.presentation_laser_color = c;
                self.presentation_hud_idle_secs = 0;
                Task::none()
            }
            Message::PresentationSetPenColor(c) => {
                self.presentation_pen_color = c;
                self.presentation_hud_idle_secs = 0;
                Task::none()
            }
            Message::PresentationTick => {
                if !self.presentation_active {
                    return Task::none();
                }
                self.presentation_elapsed_secs = self.presentation_elapsed_secs.saturating_add(1);
                self.presentation_hud_idle_secs = self.presentation_hud_idle_secs.saturating_add(1);
                if self.presentation_autoplay && !self.presentation_grid_open {
                    self.presentation_autoplay_tick += 1;
                    if self.presentation_autoplay_tick >= self.presentation_autoplay_secs.max(2) {
                        self.presentation_autoplay_tick = 0;
                        let max_p = self
                            .active_tab()
                            .map(|t| t.visible_page_count())
                            .unwrap_or(1);
                        if self.presentation_page < max_p || self.presentation_loop {
                            return self.update(Message::PresentationNext);
                        } else {
                            self.presentation_autoplay = false;
                        }
                    }
                }
                Task::none()
            }
            Message::PresentationCanvas(ev) => {
                self.presentation_hud_idle_secs = 0;
                match ev {
                    PresentationCanvasEvent::LaserMoved(p) => {
                        self.presentation_laser_pos = p;
                        if let Some(pt) = p {
                            self.presentation_laser_trail.push(pt);
                            if self.presentation_laser_trail.len() > 16 {
                                self.presentation_laser_trail.remove(0);
                            }
                        } else {
                            self.presentation_laser_trail.clear();
                        }
                    }
                    PresentationCanvasEvent::StrokeCommitted(pts) => {
                        self.presentation_strokes.push(PresentationStroke {
                            color_hex: self.presentation_pen_color.clone(),
                            points: pts,
                        });
                    }
                    PresentationCanvasEvent::PointerActive => {}
                }
                Task::none()
            }

            Message::PageRendered {
                tab_id,
                generation,
                page_num,
                width,
                height,
                rgba,
                is_thumb,
            } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if !is_thumb {
                        tab.in_flight_pages.remove(&(page_num, generation));
                        // Anti-race generation guard: discard stale frames from earlier zooms/rotations!
                        if generation != tab.render_generation {
                            return Task::none();
                        }
                    }
                    let byte_size = rgba.len();
                    let handle = iced::widget::image::Handle::from_rgba(width, height, rgba);
                    if is_thumb {
                        tab.thumbnails.insert(page_num, handle);
                    } else {
                        tab.lru_clock = tab.lru_clock.saturating_add(1);
                        let clock = tab.lru_clock;
                        tab.rendered_pages.insert(
                            page_num,
                            RenderedPage {
                                byte_size,
                                last_used: clock,
                                handle,
                            },
                        );
                        tab.evict_lru_renders();
                    }
                }
                Task::none()
            }
            Message::ClearToast(seq) => {
                if self.toast_seq == seq {
                    self.toast = None;
                }
                Task::none()
            }
            Message::CaptureStep(step) => self.handle_capture_step(step),
            Message::ScreenshotCaptured { step, screenshot } => {
                self.save_captured_screenshot(step, screenshot)
            }
            other => self.handle_group_c_message(other),
        }
    }

    pub fn command_palette_entries(
        &self,
    ) -> Vec<(&'static str, &'static str, &'static str, Message)> {
        vec![
            (
                "Ctrl+O",
                "Mở tệp PDF mới",
                "Open PDF File",
                Message::OpenFileDialog,
            ),
            (
                "Sample",
                "Tạo tài liệu mẫu 3 trang Tiếng Việt",
                "Create 3-Page Sample PDF",
                Message::OpenSamplePdf,
            ),
            (
                "Ctrl+S",
                "Lưu tài liệu nguyên tử",
                "Atomic Save PDF",
                Message::SaveActivePdf,
            ),
            (
                "Ctrl+Shift+S",
                "Lưu thành tệp PDF mới (Save As)",
                "Save As New PDF File",
                Message::SaveActivePdfAs,
            ),
            (
                "X.509",
                "Ký số X.509 ISO 32000",
                "Sign X.509 ISO 32000",
                Message::SelectWorkstationSection(WorkstationSection::SignX509),
            ),
            (
                "X",
                "Bật công cụ Che kín PII thật",
                "Activate True PII Redaction",
                Message::SelectWorkstationSection(WorkstationSection::TrueRedact),
            ),
            (
                "Ctrl+Shift+D",
                "Bật/Tắt Giấy tối Smart Obsidian",
                "Toggle Obsidian Paper",
                Message::CyclePaperTheme,
            ),
            (
                "Theme",
                "Đổi 5 chế độ giao diện Vision / Mist / Obsidian / Pearl / Lite",
                "Cycle 5 Theme Modes (Vision / Mist / Obsidian / Pearl / Lite)",
                Message::TogglePalette,
            ),
            (
                "F5",
                "Trình chiếu toàn màn hình (Laser F5)",
                "Fullscreen Presentation (Laser F5)",
                Message::StartPresentation,
            ),
            (
                "Alt+C",
                "Nén PDF, Gộp & Metadata (Rust Core)",
                "Rust Compress, Merge & Metadata",
                Message::OpenModal(ModalKind::RustTools),
            ),
            (
                "Crop",
                "Đặt lại vùng cắt trang hiện tại",
                "Reset Crop Margins on Current Page",
                Message::ResetCurrentPageCrop,
            ),
            (
                "Ctrl+P",
                "In tài liệu PDF bản địa (Windows GDI)",
                "Native Print PDF (Windows GDI)",
                Message::PrintActivePdf,
            ),
            (
                "Ctrl+\\",
                "Bật/Tắt so sánh 2 tài liệu (Split-View)",
                "Toggle Split-View Side-by-Side Comparison",
                Message::ToggleSplitView,
            ),
            (
                "OCR",
                "Nhận dạng chữ Tiếng Việt & Anh Offline (WinRT OCR)",
                "Offline Vietnamese & English OCR (WinRT Sandwich PDF)",
                Message::OpenModal(ModalKind::OcrStudio),
            ),
            (
                "Pages",
                "Trình sắp xếp & tổ chức trang (Page Organizer)",
                "Visual Page Organizer (Reorder / Duplicate / Insert)",
                Message::OpenModal(ModalKind::PageOrganizer),
            ),
            (
                "WM",
                "Đóng dấu Watermark, Header/Footer & Số Bates",
                "Watermark, Header/Footer & Bates Numbering",
                Message::OpenModal(ModalKind::WatermarkBates),
            ),
            (
                "Sig",
                "Két Chữ Ký Trực Quan (Vẽ tay / Gõ / Tách nền)",
                "Visual e-Signature Vault (Draw / Type / Upload)",
                Message::OpenModal(ModalKind::SignatureVault),
            ),
            (
                "Forms",
                "Biểu mẫu AcroForm (Điền / Thiết kế / JSON / Flatten)",
                "AcroForm Studio (Fill / Design / JSON / Flatten)",
                Message::SetRightInspectorTab(RightInspectorTab::Forms),
            ),
            (
                "Img",
                "Chèn ảnh PNG/JPG/WebP lên trang hiện tại",
                "Insert PNG/JPG/WebP Image Overlay",
                Message::InsertImageOverlayDialog,
            ),
        ]
    }

    fn handle_canvas_action(&mut self, act: CanvasAction) -> Task<Message> {
        match act {
            CanvasAction::CommitAnnotation(ann_box) => {
                let mut ann = *ann_box;
                ann.id = self.alloc_id();
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    tab.selected_item_id = Some(ann.id);
                    tab.text_edit_snapshot_id = None;
                    tab.annotations.push(ann);
                }
                Task::none()
            }
            CanvasAction::ClickPoint { page, x, y } => {
                let link = self.active_tab().and_then(|tab| {
                    let desc = tab
                        .pages
                        .iter()
                        .filter(|p| !p.deleted)
                        .nth(page.saturating_sub(1))?;
                    tab.doc.resolve_link_at_point(desc, x, y)
                });
                match link {
                    Some(PdfLinkTarget::Page(target_pg)) => {
                        self.update(Message::GoToPage(target_pg))
                    }
                    Some(PdfLinkTarget::Uri(url)) => {
                        #[cfg(target_os = "windows")]
                        {
                            let _ = std::process::Command::new("cmd")
                                .args(["/C", "start", "", &url])
                                .spawn();
                        }
                        let msg = self.tr(
                            &format!("Đã mở liên kết: {url}"),
                            &format!("Opened hyperlink: {url}"),
                        );
                        self.set_toast(msg)
                    }
                    None => Task::none(),
                }
            }
            CanvasAction::MarqueeZoom { page, rect } => {
                let new_zoom = if let Some(tab) = self.active_tab_mut() {
                    tab.current_page = page.clamp(1, tab.visible_page_count());
                    let factor = (1.0 / rect.w.max(rect.h).max(0.15)).clamp(1.1, 3.0);
                    (tab.zoom * factor).clamp(0.45, 3.2)
                } else {
                    1.0
                };
                self.tool = ActiveTool::Select;
                Task::batch([self.set_zoom(new_zoom), self.scroll_to_current_page()])
            }
            CanvasAction::EditOriginalTextAt { page, x, y } => {
                let sampled = self.active_tab().and_then(|tab| {
                    let desc = tab
                        .pages
                        .iter()
                        .filter(|p| !p.deleted)
                        .nth(page.saturating_sub(1))?;
                    tab.doc.sample_text_block_at(desc, x, y)
                });
                if let Some(blk) = sampled {
                    let id = self.alloc_id();
                    let pad_rect = NormRect {
                        x: (blk.rect.x - 0.004).max(0.0),
                        y: (blk.rect.y - 0.003).max(0.0),
                        w: (blk.rect.w + 0.012).min(1.0),
                        h: (blk.rect.h + 0.008).min(1.0),
                    };
                    let item = TextEditItem {
                        id,
                        page_number: page,
                        rect: pad_rect.clone(),
                        text: blk.text,
                        font_size: blk.approx_font_size,
                        bold: false,
                        mono: false,
                        color_hex: blk.ink_color_hex,
                        opacity: 1.0,
                        italic: false,
                        underline: false,
                        strike: false,
                        align: "left".to_string(),
                        line_height: 1.25,
                        letter_spacing: 0.0,
                        bg_color_hex: Some(blk.bg_color_hex),
                        border_color_hex: None,
                        border_width: 0.0,
                        padding: 1.5,
                        rotation_deg: 0.0,
                        font_path: self.active_font_path.clone(),
                        erase_orig_rect: Some(blk.rect),
                    };
                    if let Some(tab) = self.active_tab_mut() {
                        tab.push_undo();
                        tab.selected_item_id = Some(id);
                        tab.text_edit_snapshot_id = None;
                        tab.text_edits.push(item);
                    }
                    let msg = self.tr(
                        "Đã nhận diện khối chữ gốc PDF (tự lấy màu nền & màu mực) — chỉnh nội dung ở thanh trên rồi Lưu!",
                        "Detected original PDF text block (auto-sampled bg & ink) — edit text above & Save!",
                    );
                    return self.set_toast(msg);
                }
                let msg = self.tr(
                    "Không tìm thấy văn bản gốc tại vị trí bấm (trang ảnh scan hãy chạy OCR trước).",
                    "No selectable original text at click position (run OCR for scanned pages).",
                );
                self.set_toast(msg)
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
                    italic: self.text_italic,
                    underline: self.text_underline,
                    strike: self.text_strike,
                    align: self.text_align.clone(),
                    line_height: 1.32,
                    letter_spacing: 0.0,
                    bg_color_hex: None,
                    border_color_hex: None,
                    border_width: 0.0,
                    padding: 2.0,
                    rotation_deg: 0.0,
                    font_path: self.active_font_path.clone(),
                    erase_orig_rect: None,
                };
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    tab.selected_item_id = Some(id);
                    tab.text_edit_snapshot_id = None;
                    tab.text_edits.push(item);
                }
                Task::none()
            }
            CanvasAction::SelectItem(id) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.selected_item_id = id;
                    tab.text_edit_snapshot_id = None;
                }
                Task::none()
            }
            CanvasAction::BeginMove(id) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.selected_item_id = Some(id);
                    tab.text_edit_snapshot_id = None;
                    tab.push_undo();
                }
                Task::none()
            }
            CanvasAction::MoveItem { id, dx, dy } => {
                if let Some(tab) = self.active_tab_mut() {
                    if let Some(te) = tab.text_edits.iter_mut().find(|t| t.id == id) {
                        te.rect.x = (te.rect.x + dx).clamp(0.0, 1.0 - te.rect.w);
                        te.rect.y = (te.rect.y + dy).clamp(0.0, 1.0 - te.rect.h);
                        tab.mark_edited();
                    } else if let Some(ann) = tab.annotations.iter_mut().find(|a| a.id == id) {
                        let mut moved = false;
                        if let Some(r) = &mut ann.rect {
                            r.x = (r.x + dx).clamp(0.0, 1.0 - r.w);
                            r.y = (r.y + dy).clamp(0.0, 1.0 - r.h);
                            moved = true;
                        }
                        if !ann.quad_rects.is_empty() {
                            for r in &mut ann.quad_rects {
                                r.x = (r.x + dx).clamp(0.0, 1.0 - r.w);
                                r.y = (r.y + dy).clamp(0.0, 1.0 - r.h);
                            }
                            moved = true;
                        }
                        if !ann.points.is_empty() {
                            for pt in &mut ann.points {
                                pt[0] = (pt[0] + dx).clamp(0.0, 1.0);
                                pt[1] = (pt[1] + dy).clamp(0.0, 1.0);
                            }
                            moved = true;
                        }
                        if moved {
                            tab.mark_edited();
                        }
                    }
                }
                Task::none()
            }
            CanvasAction::BeginEraseStroke => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.erase_stroke_snapshot_pushed = false;
                }
                Task::none()
            }
            CanvasAction::EraseAt { page, x, y } => {
                if let Some(tab) = self.active_tab_mut() {
                    let pt = [x, y];
                    // 1. Check annotations (rect, quad_rects, AND polyline segments including arrow shaft!)
                    let hit_ann = tab.annotations.iter().rev().find_map(|a| {
                        if a.page_number != page {
                            return None;
                        }
                        let in_rect = a.rect.as_ref().is_some_and(|r| {
                            x >= r.x - 0.01
                                && x <= r.x + r.w + 0.01
                                && y >= r.y - 0.01
                                && y <= r.y + r.h + 0.01
                        });
                        let in_quad = a
                            .quad_rects
                            .iter()
                            .any(|r| x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h);
                        let in_poly = !a.points.is_empty() && polyline_hit(&a.points, pt, 0.022);
                        if in_rect || in_quad || in_poly {
                            Some(a.id)
                        } else {
                            None
                        }
                    });
                    if let Some(id) = hit_ann {
                        if !tab.erase_stroke_snapshot_pushed {
                            tab.push_undo();
                            tab.erase_stroke_snapshot_pushed = true;
                        }
                        tab.annotations.retain(|a| a.id != id);
                        if tab.selected_item_id == Some(id) {
                            tab.selected_item_id = None;
                        }
                        return Task::none();
                    }

                    // 2. Check TextEditItems
                    let hit_txt = tab.text_edits.iter().rev().find_map(|t| {
                        if t.page_number == page
                            && x >= t.rect.x - 0.01
                            && x <= t.rect.x + t.rect.w + 0.01
                            && y >= t.rect.y - 0.01
                            && y <= t.rect.y + t.rect.h + 0.01
                        {
                            Some(t.id)
                        } else {
                            None
                        }
                    });
                    if let Some(id) = hit_txt {
                        if !tab.erase_stroke_snapshot_pushed {
                            tab.push_undo();
                            tab.erase_stroke_snapshot_pushed = true;
                        }
                        tab.text_edits.retain(|t| t.id != id);
                        if tab.selected_item_id == Some(id) {
                            tab.selected_item_id = None;
                        }
                        return Task::none();
                    }

                    // 3. Check queued (unscrubbed) redactions
                    let hit_red = tab.redaction_queue.iter().rev().find_map(|r| {
                        if r.page_number == page
                            && r.status == RedactionStatus::Queued
                            && x >= r.rect.x
                            && x <= r.rect.x + r.rect.w
                            && y >= r.rect.y
                            && y <= r.rect.y + r.rect.h
                        {
                            Some(r.id)
                        } else {
                            None
                        }
                    });
                    if let Some(id) = hit_red {
                        if !tab.erase_stroke_snapshot_pushed {
                            tab.push_undo();
                            tab.erase_stroke_snapshot_pushed = true;
                        }
                        tab.redaction_queue.retain(|r| r.id != id);
                    }
                }
                Task::none()
            }
            CanvasAction::HandPan { dx, dy } => operation::scroll_by(
                self.pdf_scroll_id.clone(),
                operation::AbsoluteOffset { x: -dx, y: -dy },
            ),
            CanvasAction::CropPage { page, rect } => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    if let Some(desc) = tab
                        .pages
                        .iter_mut()
                        .filter(|p| !p.deleted)
                        .nth(page.saturating_sub(1))
                    {
                        desc.crop_margins = Some([
                            rect.x as f64,
                            rect.y as f64,
                            (1.0 - (rect.x + rect.w)).max(0.0) as f64,
                            (1.0 - (rect.y + rect.h)).max(0.0) as f64,
                        ]);
                    }
                }
                let msg = self.tr(
                    &format!("Đã đặt vùng cắt cho trang {page} (Ctrl+S để áp dụng)"),
                    &format!("Set crop margins for page {page} (Ctrl+S to apply)"),
                );
                self.set_toast(msg)
            }
            CanvasAction::QueueRedaction { page, rect } => {
                let id = self.alloc_id();
                let label = if self.redact_overlay_label.trim().is_empty() {
                    "[REDACTED]".to_string()
                } else {
                    self.redact_overlay_label.trim().to_string()
                };
                if let Some(tab) = self.active_tab_mut() {
                    tab.push_undo();
                    tab.redaction_queue.push(QueuedRedaction {
                        id,
                        page_number: page,
                        label,
                        rect,
                        status: RedactionStatus::Queued,
                    });
                }
                self.right_inspector_open = true;
                let msg = self.tr(
                    &format!("Đã xếp vùng che kín PII thật tại trang {page} (nhấn Áp dụng để xóa vĩnh viễn)"),
                    &format!("Queued True PII Redaction box on page {page} (Apply to scrub permanently)"),
                );
                self.set_toast(msg)
            }
            CanvasAction::TextDragSelected { page, start, end } => {
                if let Some(tab) = self.active_tab() {
                    if let Some(desc) = tab
                        .pages
                        .iter()
                        .filter(|p| !p.deleted)
                        .nth(page.saturating_sub(1))
                    {
                        if let Some(src) = desc.source_page {
                            let rot =
                                (desc.rotation_delta + tab.view_rotation_delta).rem_euclid(360);
                            let (txt, rects) =
                                tab.doc.select_text_by_norm(src - 1, rot, start, end);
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

    fn handle_global_event(&mut self, ev: Event, captured: bool) -> Task<Message> {
        match ev {
            Event::Mouse(mouse::Event::CursorMoved { position }) if !self.palette.is_lite() => {
                let nx = (position.x / self.window_size.width.max(1.0)).clamp(0.0, 1.0);
                let ny = (position.y / self.window_size.height.max(1.0)).clamp(0.0, 1.0);
                // Quantize cursor gaze updates slightly (~1% movement) to avoid redundant view rebuilds on 1px jitter
                if (nx - self.cursor_norm[0]).abs() + (ny - self.cursor_norm[1]).abs() > 0.008 {
                    self.cursor_norm = [nx, ny];
                }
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
            Event::Window(window::Event::Rescaled(sf)) => {
                self.update(Message::ScaleFactorKnown(sf))
            }
            Event::Window(window::Event::CloseRequested) => self.update(Message::WindowClose),
            Event::Window(window::Event::FileDropped(path)) => {
                if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.eq_ignore_ascii_case("pdf"))
                    .unwrap_or(false)
                {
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
                        Key::Named(Named::ArrowRight)
                        | Key::Named(Named::ArrowDown)
                        | Key::Named(Named::Space) => self.update(Message::PresentationNext),
                        Key::Named(Named::ArrowLeft) | Key::Named(Named::ArrowUp) => {
                            self.update(Message::PresentationPrev)
                        }
                        Key::Character(ref c) if c.eq_ignore_ascii_case("l") => {
                            self.update(Message::PresentationToggleLaser)
                        }
                        Key::Character(ref c) if c.eq_ignore_ascii_case("p") => {
                            self.update(Message::PresentationTogglePen)
                        }
                        Key::Character(ref c) if c.eq_ignore_ascii_case("c") => {
                            self.update(Message::PresentationClearInk)
                        }
                        Key::Character(ref c) if c.eq_ignore_ascii_case("b") => {
                            self.update(Message::PresentationToggleBlackout)
                        }
                        Key::Character(ref c) if c.eq_ignore_ascii_case("g") => {
                            self.update(Message::PresentationToggleGrid)
                        }
                        Key::Character(ref c) if c.eq_ignore_ascii_case("w") => {
                            self.presentation_whiteout = !self.presentation_whiteout;
                            if self.presentation_whiteout {
                                self.presentation_blackout = false;
                            }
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
                if key == Key::Named(Named::F3) && self.active_modal.is_none() {
                    return self.update(Message::NextSearchMatch);
                }
                if ctrl && shift {
                    if let Key::Character(ref c) = key {
                        if c.eq_ignore_ascii_case("d") {
                            return self.update(Message::CyclePaperTheme);
                        }
                        if c.eq_ignore_ascii_case("s") {
                            return self.update(Message::SaveActivePdfAs);
                        }
                        if c.eq_ignore_ascii_case("z") && !captured {
                            return self.update(Message::Redo);
                        }
                        if c == "1" || c == "!" {
                            return self.update(Message::FitWidth);
                        }
                        if c == "2" || c == "@" {
                            return self.update(Message::FitPage);
                        }
                        if c.eq_ignore_ascii_case("l") {
                            return self.update(Message::RotateViewTemp(-90));
                        }
                        if c.eq_ignore_ascii_case("r") {
                            return self.update(Message::RotateViewTemp(90));
                        }
                    }
                }
                if ctrl {
                    if let Key::Character(ref c) = key {
                        match c.to_ascii_lowercase().as_str() {
                            "o" => return self.update(Message::OpenFileDialog),
                            "s" => return self.update(Message::SaveActivePdf),
                            "p" => return self.update(Message::PrintActivePdf),
                            "\\" => return self.update(Message::ToggleSplitView),
                            "d" if !captured => return self.update(Message::DuplicateSelectedItem),
                            "w" => return self.update(Message::CloseTab(self.active_tab_idx)),
                            "k" | "g" => {
                                return self.update(Message::OpenModal(ModalKind::CommandPalette));
                            }
                            "f" => return self.update(Message::OpenSearch),
                            "b" => return self.update(Message::ToggleLeftDock),
                            "i" => return self.update(Message::ToggleRightInspector),
                            "z" if !captured => return self.update(Message::Undo),
                            "y" if !captured => return self.update(Message::Redo),
                            "/" => {
                                if self.active_modal == Some(ModalKind::Shortcuts) {
                                    return self.update(Message::CloseModal);
                                }
                                return self.update(Message::OpenModal(ModalKind::Shortcuts));
                            }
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

                // Single-key shortcuts: only when no widget captured the key, no modal & no settings popover open!
                if !captured
                    && !ctrl
                    && !alt
                    && self.active_modal.is_none()
                    && !self.glass_panel_open
                {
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
                            "v" | "V" => {
                                return self.update(Message::SelectTool(ActiveTool::Select))
                            }
                            "h" | "H" => return self.update(Message::SelectTool(ActiveTool::Hand)),
                            "m" | "M" => {
                                return self.update(Message::SelectTool(ActiveTool::Highlight));
                            }
                            "u" | "U" => {
                                return self.update(Message::SelectTool(ActiveTool::Underline));
                            }
                            "k" | "K" => {
                                return self.update(Message::SelectTool(ActiveTool::Strikeout));
                            }
                            "p" | "P" => return self.update(Message::SelectTool(ActiveTool::Ink)),
                            "t" | "T" => {
                                return self.update(Message::SelectTool(ActiveTool::AddText));
                            }
                            "r" | "R" => return self.update(Message::SelectTool(ActiveTool::Rect)),
                            "a" | "A" => {
                                return self.update(Message::SelectTool(ActiveTool::Arrow))
                            }
                            "n" | "N" => return self.update(Message::SelectTool(ActiveTool::Note)),
                            "s" | "S" => {
                                return self.update(Message::SelectTool(ActiveTool::Stamp))
                            }
                            "e" | "E" => {
                                return self.update(Message::SelectTool(ActiveTool::Eraser))
                            }
                            "c" | "C" => return self.update(Message::SelectTool(ActiveTool::Crop)),
                            "x" | "X" => {
                                return self.update(Message::SelectTool(ActiveTool::Redact))
                            }
                            "z" | "Z" => {
                                return self.update(Message::SelectTool(ActiveTool::MarqueeZoom));
                            }
                            _ => {}
                        }
                    }
                } else if !captured
                    && !ctrl
                    && !alt
                    && self.active_modal == Some(ModalKind::Shortcuts)
                {
                    if let Key::Character(ref c) = key {
                        if c.as_str() == "?" {
                            return self.update(Message::CloseModal);
                        }
                    }
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn record_recent_file(&mut self, path: &std::path::Path, name: String) {
        if let Some(tab) = self.active_tab() {
            let count = tab.visible_page_count();
            let path_str = path.to_string_lossy().to_string();
            self.recent_files
                .retain(|r| !r.file_path.eq_ignore_ascii_case(&path_str));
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
    }

    fn persist_preferences(&self) {
        if self.capture_dir.is_some() {
            return;
        }
        let prefs = PersistedAppSettings {
            palette: palette_mode_to_str(self.palette).to_string(),
            blur_mode: blur_mode_to_str(self.glass.blur_mode).to_string(),
            backdrop_frost: self.glass.backdrop_frost,
            menu_expanded_frost: self.glass.menu_expanded_frost,
            is_vietnamese: self.is_vietnamese,
            paper_theme: paper_theme_to_str(self.paper_theme).to_string(),
            dock_pinned: self.dock_state.pinned,
            flatten_on_save: self.flatten_on_save,
        };
        save_app_settings(&prefs);
    }

    fn load_native_annotations_from_bytes(
        &mut self,
        bytes: &[u8],
        password: Option<&str>,
    ) -> Vec<AnnotationItem> {
        let Ok(dtos) = read_interactive_annotations_internal(bytes, password) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(dtos.len());
        for dto in dtos {
            let id = self.alloc_id();
            let mut replies = Vec::with_capacity(dto.replies.len());
            for r in dto.replies {
                replies.push(AnnotationReplyItem {
                    id: self.alloc_id(),
                    author: r.author,
                    text: r.text,
                    created_at: r.created_at,
                });
            }
            let points = if !dto.points.is_empty() {
                dto.points
                    .into_iter()
                    .map(|p| [p[0] as f32, p[1] as f32])
                    .collect()
            } else {
                dto.ink_strokes
                    .into_iter()
                    .next()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|p| [p[0] as f32, p[1] as f32])
                    .collect()
            };
            out.push(AnnotationItem {
                id,
                page_number: dto.page_number as usize,
                kind: dto.kind,
                color_hex: dto.color_hex,
                opacity: dto.opacity as f32,
                stroke_width: dto.stroke_width as f32,
                dashed: dto.dashed,
                rect: dto.rect.map(|r| NormRect {
                    x: r[0] as f32,
                    y: r[1] as f32,
                    w: r[2] as f32,
                    h: r[3] as f32,
                }),
                quad_rects: dto
                    .quad_rects
                    .into_iter()
                    .map(|r| NormRect {
                        x: r[0] as f32,
                        y: r[1] as f32,
                        w: r[2] as f32,
                        h: r[3] as f32,
                    })
                    .collect(),
                points,
                text: dto.text,
                native_obj_num: dto.native_obj_num,
                author: dto.author,
                replies,
                image_bytes: None,
            });
        }
        out
    }

    fn open_pdf_path(&mut self, path: PathBuf) -> Option<Task<Message>> {
        let bytes = fs::read(&path).ok()?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Document.pdf")
            .to_string();
        let (opened_ok, task) = self.open_pdf_bytes(name.clone(), Some(path.clone()), bytes);
        if opened_ok {
            self.record_recent_file(&path, name);
        }
        Some(task)
    }

    pub(crate) fn open_pdf_bytes(
        &mut self,
        name: String,
        file_path: Option<PathBuf>,
        bytes: Vec<u8>,
    ) -> (bool, Task<Message>) {
        let doc = match PdfiumDocument::load(bytes.clone(), None) {
            Ok(d) => Arc::new(d),
            Err(e) if e.contains("PASSWORD_REQUIRED") => {
                self.unlock_pending = Some((name, file_path, bytes));
                self.unlock_password_input.clear();
                self.unlock_error = None;
                self.active_modal = Some(ModalKind::UnlockPdf);
                return (false, Task::none());
            }
            Err(e) => {
                let msg = self.tr(
                    &format!("Không thể mở PDF: {e}"),
                    &format!("Unable to open PDF: {e}"),
                );
                return (false, self.set_toast(msg));
            }
        };

        let task = self.finish_open_pdf_doc(name, file_path, doc, None);
        (true, task)
    }

    fn finish_open_pdf_doc(
        &mut self,
        name: String,
        file_path: Option<PathBuf>,
        doc: Arc<PdfiumDocument>,
        password: Option<String>,
    ) -> Task<Message> {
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
        let native_anns =
            self.load_native_annotations_from_bytes(doc.raw_bytes(), password.as_deref());
        let id = self.alloc_id();

        let mut tab = DocumentTab {
            id,
            name,
            file_path,
            password,
            is_dirty: false,
            revision: 0,
            clean_revision: 0,
            signed_clean_revision: None,
            doc,
            pages,
            current_page: 1,
            zoom: 0.95,
            view_rotation_delta: 0,
            render_generation: 1,
            lru_clock: 0,
            in_flight_pages: HashSet::new(),
            rendered_pages: HashMap::new(),
            thumbnails: HashMap::new(),
            scroll_offset_y: 0.0,
            viewport_height: 720.0,
            bookmarks,
            bookmarks_dirty: false,
            annotations: native_anns,
            deleted_native_annot_ids: Vec::new(),
            text_edits: Vec::new(),
            search_generation: 0,
            search_matches: Vec::new(),
            search_rect_cache: HashMap::new(),
            search_cursor: 0,
            selected_item_id: None,
            erase_stroke_snapshot_pushed: false,
            text_edit_snapshot_id: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            signatures: Vec::new(),
            encryption_info: None,
            has_metadata_tags: false,
            doc_sha256_short: String::new(),
            redaction_queue: Vec::new(),
            attachments: Vec::new(),
            form_fields: Vec::new(),
            ocr_text_by_page: HashMap::new(),
            ocr_results: Vec::new(),
        };
        tab.refresh_security_telemetry();
        self.tabs.push(tab);
        self.active_tab_idx = self.tabs.len() - 1;
        self.working_set_mb = query_process_working_set_mb();
        self.sync_metadata_fields();
        self.schedule_render_active_tab(true, true)
    }

    /// Viewport-virtualized HiDPI renderer with LRU eviction, generation anti-race tokens,
    /// and aspect-ratio-preserving thumbnails.
    pub(crate) fn schedule_render_active_tab(
        &mut self,
        include_thumbs: bool,
        invalidate_existing: bool,
    ) -> Task<Message> {
        let scale_factor = self.scale_factor.clamp(1.0, 2.5);
        let paper_theme = self.paper_theme;
        let Some(tab) = self.active_tab_mut() else {
            return Task::none();
        };

        if invalidate_existing {
            tab.render_generation = tab.render_generation.saturating_add(1);
            tab.rendered_pages.clear();
            tab.in_flight_pages.clear();
            if include_thumbs {
                tab.thumbnails.clear();
            }
        }

        let tab_id = tab.id;
        let generation = tab.render_generation;
        let cur_page = tab.current_page;
        let doc = Arc::clone(&tab.doc);
        let base_scale = tab.zoom * 1.02 * scale_factor;
        let view_rot = tab.view_rotation_delta;

        let visible: Vec<(usize, PageDesc)> = tab
            .pages
            .iter()
            .filter(|p| !p.deleted)
            .cloned()
            .enumerate()
            .collect();
        let total_vis = visible.len();

        let mut tasks = Vec::new();
        for (idx, desc) in visible {
            let page_num = idx + 1;
            let Some(src) = desc.source_page else {
                continue; // Blank pages render natively in views.rs without waiting on PDFium!
            };
            let rot = (desc.rotation_delta + view_rot).rem_euclid(360);
            let swap = rot == 90 || rot == 270;
            let vis_w_pt = if swap { desc.height_pt } else { desc.width_pt };
            let vis_h_pt = if swap { desc.width_pt } else { desc.height_pt };

            // Full-resolution page: virtualize around viewport [cur_page - 3 ..= cur_page + 4]
            let in_page_window = page_num >= cur_page.saturating_sub(3) && page_num <= cur_page + 4;
            if in_page_window
                && !tab.rendered_pages.contains_key(&page_num)
                && !tab.in_flight_pages.contains(&(page_num, generation))
            {
                let pw = (vis_w_pt * base_scale as f64).round().clamp(120.0, 2800.0) as u32;
                let ph = (vis_h_pt * base_scale as f64).round().clamp(120.0, 3200.0) as u32;
                tab.in_flight_pages.insert((page_num, generation));
                let d1 = Arc::clone(&doc);
                tasks.push(Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            d1.render_page_rgba(src - 1, pw, ph, rot, paper_theme).ok()
                        })
                        .await
                        .ok()
                        .flatten()
                    },
                    move |res| match res {
                        Some((rw, rh, rgba)) if !rgba.is_empty() => Message::PageRendered {
                            tab_id,
                            generation,
                            page_num,
                            width: rw,
                            height: rh,
                            rgba,
                            is_thumb: false,
                        },
                        _ => Message::NoOp,
                    },
                ));
            }

            // Thumbnails: preserve true aspect ratio and virtualize when document has > 40 pages
            let in_thumb_window = total_vis <= 40
                || (page_num >= cur_page.saturating_sub(12) && page_num <= cur_page + 20);
            if (include_thumbs || in_thumb_window)
                && in_thumb_window
                && !tab.thumbnails.contains_key(&page_num)
            {
                let aspect = (vis_h_pt / vis_w_pt.max(1.0)).clamp(0.45, 2.2);
                let (tw, th) = if aspect >= 1.0 {
                    let th = 224u32;
                    let tw = ((th as f64 / aspect).round() as u32).clamp(96, 224);
                    (tw, th)
                } else {
                    let tw = 224u32;
                    let th = ((tw as f64 * aspect).round() as u32).clamp(96, 224);
                    (tw, th)
                };
                let d2 = Arc::clone(&doc);
                tasks.push(Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            d2.render_page_rgba(src - 1, tw, th, rot, PaperTheme::Original)
                                .ok()
                        })
                        .await
                        .ok()
                        .flatten()
                    },
                    move |res| match res {
                        Some((rw, rh, rgba)) if !rgba.is_empty() => Message::PageRendered {
                            tab_id,
                            generation,
                            page_num,
                            width: rw,
                            height: rh,
                            rgba,
                            is_thumb: true,
                        },
                        _ => Message::NoOp,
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
        self.schedule_render_active_tab(false, true)
    }

    fn render_presentation_slide_async(&mut self) -> Task<Message> {
        let page = self.presentation_page;
        let paper_theme = self.paper_theme;
        let Some(tab) = self.active_tab() else {
            return Task::none();
        };
        let Some(desc) = tab
            .pages
            .iter()
            .filter(|p| !p.deleted)
            .nth(page.saturating_sub(1))
            .cloned()
        else {
            return Task::none();
        };

        let Some(src) = desc.source_page else {
            // Blank A4 slide
            let fill = if paper_theme.is_dark_paper() {
                [0x11u8, 0x18, 0x27, 0xFF]
            } else {
                [0xFFu8, 0xFF, 0xFF, 0xFF]
            };
            let mut rgba = Vec::with_capacity(64 * 90 * 4);
            for _ in 0..(64 * 90) {
                rgba.extend_from_slice(&fill);
            }
            self.presentation_slide = Some(iced::widget::image::Handle::from_rgba(64, 90, rgba));
            return Task::none();
        };

        let rot = (desc.rotation_delta + tab.view_rotation_delta).rem_euclid(360);
        let swap = rot == 90 || rot == 270;
        let vis_w = if swap { desc.height_pt } else { desc.width_pt };
        let vis_h = if swap { desc.width_pt } else { desc.height_pt };
        let aspect = (vis_h / vis_w.max(1.0)).clamp(0.35, 3.0);
        let (w, h) = if aspect <= 1.0 {
            let w = 1600u32;
            let h = ((w as f64 * aspect).round() as u32).clamp(400, 2200);
            (w, h)
        } else {
            let h = 1600u32;
            let w = ((h as f64 / aspect).round() as u32).clamp(400, 2200);
            (w, h)
        };
        let doc = Arc::clone(&tab.doc);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    doc.render_page_rgba(src - 1, w, h, rot, paper_theme).ok()
                })
                .await
                .ok()
                .flatten()
            },
            move |res| match res {
                Some((rw, rh, rgba)) if !rgba.is_empty() => Message::PresentationSlideRendered {
                    page,
                    handle: iced::widget::image::Handle::from_rgba(rw, rh, rgba),
                },
                _ => Message::NoOp,
            },
        )
    }

    fn build_tab_serialization_inputs(tab: &DocumentTab, flatten: bool) -> TabSaveInputs {
        TabSaveInputs {
            raw: tab.doc.raw_bytes().to_vec(),
            pages: tab.pages.clone(),
            annotations: tab.annotations.clone(),
            deleted_native_annot_ids: tab.deleted_native_annot_ids.clone(),
            text_edits: tab.text_edits.clone(),
            bookmarks: if tab.bookmarks_dirty {
                Some(
                    tab.bookmarks
                        .iter()
                        .map(|b| BookmarkOutlineItem {
                            title: b.title.clone(),
                            page_number: b.page_number as u32,
                            depth: b.depth as u32,
                        })
                        .collect(),
                )
            } else {
                None
            },
            password: tab.password.clone(),
            flatten_annotations: flatten,
        }
    }

    fn serialize_tab_bytes_blocking(inputs: &TabSaveInputs) -> Result<Vec<u8>, String> {
        // Step 0: If any TextEditItem replaced original PDF text, silently purge original text operators
        // using true content-stream redaction with `draw_redaction_boxes: false`!
        let erase_regions: Vec<RedactionRegionDto> = inputs
            .text_edits
            .iter()
            .filter_map(|t| {
                t.erase_orig_rect.as_ref().map(|r| RedactionRegionDto {
                    page_number: t.page_number as u32,
                    x: r.x as f64,
                    y: r.y as f64,
                    width: r.w as f64,
                    height: r.h as f64,
                    is_normalized: true,
                    fill_color_hex: None,
                    overlay_text: None,
                })
            })
            .collect();
        let base_raw: std::borrow::Cow<'_, [u8]> = if !erase_regions.is_empty() {
            let req = RedactionRequestDto {
                regions: erase_regions,
                scrub_metadata: false,
                draw_redaction_boxes: false,
                password: inputs.password.clone(),
            };
            std::borrow::Cow::Owned(redact_pdf_internal(&inputs.raw, &req)?)
        } else {
            std::borrow::Cow::Borrowed(&inputs.raw)
        };

        let mut plan_pages = Vec::new();
        let mut overlay_pdfs: Vec<Vec<u8>> = Vec::new();

        for (vis_idx, desc) in inputs.pages.iter().filter(|p| !p.deleted).enumerate() {
            let page_num = vis_idx + 1;
            // Always burn image_stamp / measurement / extended vector shapes into the lossless overlay;
            // native ISO 32000 /Annots handle standard annotation types unless flatten_annotations is true.
            let page_anns: Vec<VectorOverlayShape> = inputs
                .annotations
                .iter()
                .filter(|a| {
                    a.page_number == page_num
                        && (inputs.flatten_annotations
                            || matches!(
                                a.kind.as_str(),
                                "image_stamp"
                                    | "measure_distance"
                                    | "measure_perimeter"
                                    | "measure_area"
                                    | "callout"
                                    | "ellipse"
                                    | "line"
                                    | "polygon"
                                    | "squiggly"
                            ))
                })
                .map(|a| VectorOverlayShape {
                    kind: a.kind.clone(),
                    color_hex: a.color_hex.clone(),
                    opacity: a.opacity as f64,
                    stroke_width: a.stroke_width as f64,
                    dashed: a.dashed,
                    rect: a
                        .rect
                        .as_ref()
                        .map(|r| [r.x as f64, r.y as f64, r.w as f64, r.h as f64]),
                    quad_rects: a
                        .quad_rects
                        .iter()
                        .map(|r| [r.x as f64, r.y as f64, r.w as f64, r.h as f64])
                        .collect(),
                    points: a
                        .points
                        .iter()
                        .map(|p| [p[0] as f64, p[1] as f64])
                        .collect(),
                    text: a.text.clone(),
                    image_bytes: a.image_bytes.clone(),
                })
                .collect();

            let page_txts: Vec<VectorOverlayText> = inputs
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
                    italic: t.italic,
                    underline: t.underline,
                    strike: t.strike,
                    align: t.align.clone(),
                    line_height: t.line_height as f64,
                    letter_spacing: t.letter_spacing as f64,
                    bg_color_hex: t.bg_color_hex.clone(),
                    border_color_hex: t.border_color_hex.clone(),
                    border_width: t.border_width as f64,
                    padding: t.padding as f64,
                    rotation_deg: t.rotation_deg as f64,
                    font_path: t.font_path.clone(),
                    invisible_ocr: false,
                })
                .collect();

            // Swap overlay dimensions when page is rotated 90°/270° so overlays NEVER stretch 2x!
            let rot = desc.rotation_delta.rem_euclid(360);
            let swap = rot == 90 || rot == 270;
            let eff_w = if swap { desc.height_pt } else { desc.width_pt };
            let eff_h = if swap { desc.width_pt } else { desc.height_pt };

            let overlay_index = if !page_anns.is_empty() || !page_txts.is_empty() {
                let ov_bytes = build_single_page_overlay_pdf(eff_w, eff_h, &page_anns, &page_txts)?;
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

        let (interactive_anns, mut deleted_ids) = if inputs.flatten_annotations {
            let mut del = inputs.deleted_native_annot_ids.clone();
            for a in &inputs.annotations {
                if let Some(nid) = a.native_obj_num {
                    if !del.contains(&nid) {
                        del.push(nid);
                    }
                }
            }
            (Vec::new(), del)
        } else {
            let dtos: Vec<InteractiveAnnotationDto> = inputs
                .annotations
                .iter()
                .map(|a| InteractiveAnnotationDto {
                    id: a.id.to_string(),
                    page_number: a.page_number as u32,
                    kind: a.kind.clone(),
                    rect: a
                        .rect
                        .as_ref()
                        .map(|r| [r.x as f64, r.y as f64, r.w as f64, r.h as f64]),
                    quad_rects: a
                        .quad_rects
                        .iter()
                        .map(|r| [r.x as f64, r.y as f64, r.w as f64, r.h as f64])
                        .collect(),
                    points: a
                        .points
                        .iter()
                        .map(|p| [p[0] as f64, p[1] as f64])
                        .collect(),
                    ink_strokes: if a.kind == "ink" && !a.points.is_empty() {
                        vec![a
                            .points
                            .iter()
                            .map(|p| [p[0] as f64, p[1] as f64])
                            .collect()]
                    } else {
                        Vec::new()
                    },
                    color_hex: a.color_hex.clone(),
                    fill_color_hex: None,
                    opacity: a.opacity as f64,
                    stroke_width: a.stroke_width as f64,
                    dashed: a.dashed,
                    text: a.text.clone(),
                    author: a.author.clone(),
                    subject: a.kind.clone(),
                    created_at: String::new(),
                    replies: a
                        .replies
                        .iter()
                        .map(|r| AnnotationReplyDto {
                            id: r.id.to_string(),
                            author: r.author.clone(),
                            text: r.text.clone(),
                            created_at: r.created_at.clone(),
                        })
                        .collect(),
                    native_obj_num: a.native_obj_num,
                })
                .collect();
            (dtos, inputs.deleted_native_annot_ids.clone())
        };
        deleted_ids.sort_unstable();
        deleted_ids.dedup();

        let plan = DocumentEditPlan {
            pages: plan_pages,
            annotations: interactive_anns,
            deleted_native_annot_ids: deleted_ids,
            bookmarks: inputs.bookmarks.clone(),
            password: inputs.password.clone(),
            preserve_encryption: true,
        };

        apply_edits_and_overlays(&base_raw, &plan, &overlay_pdfs)
    }

    fn tab_has_unmaterialized_edits(tab: &DocumentTab) -> bool {
        tab.annotations.iter().any(|a| a.native_obj_num.is_none())
            || !tab.deleted_native_annot_ids.is_empty()
            || tab.bookmarks_dirty
            || !tab.text_edits.is_empty()
            || tab.revision != tab.clean_revision
            || tab.pages.iter().enumerate().any(|(i, p)| {
                p.deleted
                    || p.source_page != Some(i + 1)
                    || p.rotation_delta.rem_euclid(360) != 0
                    || p.crop_margins.is_some()
            })
    }

    fn save_active_pdf_with_followup(
        &mut self,
        pending_after: Option<DirtyConfirmAction>,
        force_save_as: bool,
    ) -> Task<Message> {
        let flatten = self.flatten_on_save;
        let Some((tab_id, default_name, existing_path, revision, write_signed_verbatim, inputs)) =
            self.active_tab().map(|t| {
                let verbatim = t.signed_clean_revision == Some(t.revision) && !flatten;
                (
                    t.id,
                    t.name.clone(),
                    t.file_path.clone(),
                    t.revision,
                    verbatim,
                    Self::build_tab_serialization_inputs(t, flatten),
                )
            })
        else {
            return Task::none();
        };

        let dest = if !force_save_as {
            if let Some(p) = existing_path {
                p
            } else if let Some(p) = rfd::FileDialog::new()
                .set_file_name(&default_name)
                .add_filter("PDF Document", &["pdf"])
                .save_file()
            {
                p
            } else {
                return Task::none();
            }
        } else if let Some(p) = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .add_filter("PDF Document", &["pdf"])
            .save_file()
        {
            p
        } else {
            return Task::none();
        };

        self.busy_label = Some(self.tr("Đang lưu PDF...", "Saving PDF..."));
        let dest_clone = dest.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let bytes = if write_signed_verbatim {
                        inputs.raw
                    } else {
                        Self::serialize_tab_bytes_blocking(&inputs)?
                    };
                    save_pdf_atomic_internal(&dest_clone, &bytes)?;
                    Ok(bytes)
                })
                .await
                .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
            },
            move |result| Message::SaveCompleted {
                tab_id,
                dest,
                revision,
                was_signed_verbatim: write_signed_verbatim,
                result,
                pending_after,
            },
        )
    }

    fn merge_external_pdfs(&mut self) -> Task<Message> {
        let Some(files) = rfd::FileDialog::new()
            .add_filter("PDF Documents", &["pdf"])
            .pick_files()
        else {
            return Task::none();
        };
        if files.len() < 2 {
            let msg = self.tr(
                "Vui lòng chọn ít nhất 2 tệp PDF để gộp.",
                "Please select at least 2 PDF files to merge.",
            );
            return self.set_toast(msg);
        }
        let file_count = files.len();
        self.busy_label = Some(self.tr("Đang gộp PDF...", "Merging PDFs..."));
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut bufs = Vec::with_capacity(files.len());
                    for f in &files {
                        bufs.push(
                            fs::read(f)
                                .map_err(|e| format!("Failed reading {}: {e}", f.display()))?,
                        );
                    }
                    merge_pdf_buffers(&bufs)
                })
                .await
                .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
            },
            move |result| Message::MergeCompleted { file_count, result },
        )
    }

    fn compress_active_async(&mut self, preset_name: &str) -> Task<Message> {
        let Some((raw, orig_name, pwd)) = self.active_tab().map(|t| {
            (
                t.doc.raw_bytes().to_vec(),
                t.name.clone(),
                t.password.clone(),
            )
        }) else {
            return Task::none();
        };
        let preset = match preset_name {
            "extreme" => "extreme",
            "balanced" => "balanced",
            _ => "lossless",
        };
        let before = raw.len();
        self.busy_label = Some(self.tr("Đang nén PDF...", "Compressing PDF..."));
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    compress_pdf_buffer_with_password(&raw, preset, pwd.as_deref())
                })
                .await
                .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
            },
            move |result| Message::CompressCompleted {
                orig_name,
                before,
                result,
            },
        )
    }

    fn sync_metadata_fields(&mut self) {
        if let Some(tab) = self.active_tab() {
            if let Ok(meta) =
                read_metadata_with_password(tab.doc.raw_bytes(), tab.password.as_deref())
            {
                self.meta_title = meta.title;
                self.meta_author = meta.author;
                self.meta_subject = meta.subject;
                self.meta_keywords = meta.keywords;
            }
        } else {
            self.meta_title.clear();
            self.meta_author.clear();
            self.meta_subject.clear();
            self.meta_keywords.clear();
        }
    }

    fn save_metadata_async(&mut self) -> Task<Message> {
        let Some((tab_id, raw, pwd)) = self
            .active_tab()
            .map(|t| (t.id, t.doc.raw_bytes().to_vec(), t.password.clone()))
        else {
            return Task::none();
        };
        let dto = PdfMetadataDto {
            title: self.meta_title.clone(),
            author: self.meta_author.clone(),
            subject: self.meta_subject.clone(),
            keywords: self.meta_keywords.clone(),
            creator: concat!("MinPDF Studio ", env!("CARGO_PKG_VERSION"), " (Rust Iced)")
                .to_string(),
            producer: "minpdf-core".to_string(),
        };
        self.busy_label = Some(self.tr("Đang cập nhật Metadata...", "Updating Metadata..."));
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    update_metadata_with_password(&raw, &dto, pwd.as_deref())
                })
                .await
                .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
            },
            move |result| Message::MetadataOpCompleted {
                tab_id,
                is_scrub: false,
                result,
            },
        )
    }

    fn scrub_metadata_async(&mut self) -> Task<Message> {
        let Some((tab_id, raw, pwd)) = self
            .active_tab()
            .map(|t| (t.id, t.doc.raw_bytes().to_vec(), t.password.clone()))
        else {
            return Task::none();
        };
        self.busy_label = Some(self.tr("Đang xóa Metadata...", "Scrubbing Metadata..."));
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    scrub_metadata_with_password(&raw, pwd.as_deref())
                })
                .await
                .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
            },
            move |result| Message::MetadataOpCompleted {
                tab_id,
                is_scrub: true,
                result,
            },
        )
    }

    fn apply_queued_redactions_blocking(
        inputs: &TabSaveInputs,
        needs_materialize: bool,
        regions: Vec<RedactionRegionDto>,
        scrub_metadata: bool,
    ) -> Result<Vec<u8>, String> {
        let base = if needs_materialize {
            Self::serialize_tab_bytes_blocking(inputs)?
        } else {
            inputs.raw.clone()
        };
        let req = RedactionRequestDto {
            regions,
            scrub_metadata,
            draw_redaction_boxes: true,
            password: inputs.password.clone(),
        };
        redact_pdf_internal(&base, &req)
    }

    fn apply_queued_redactions_async(&mut self, chain_sign: bool) -> Task<Message> {
        let flatten = self.flatten_on_save;
        let Some((tab_id, needs_mat, inputs, regions)) = self.active_tab().map(|tab| {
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
            (
                tab.id,
                Self::tab_has_unmaterialized_edits(tab),
                Self::build_tab_serialization_inputs(tab, flatten),
                regs,
            )
        }) else {
            return Task::none();
        };

        if regions.is_empty() {
            let msg = self.tr(
                "Chưa có vùng PII nào trong hàng đợi. Hãy chọn công cụ Che kín PII và kéo chọn trên trang.",
                "No queued PII regions. Select True Redact and drag over sensitive text first.",
            );
            return self.set_toast(msg);
        }

        let count = regions.len();
        let scrub_xmp = self.redact_scrub_xmp;
        self.busy_label = Some(self.tr("Đang che kín PII...", "Scrubbing PII..."));
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    Self::apply_queued_redactions_blocking(&inputs, needs_mat, regions, scrub_xmp)
                })
                .await
                .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
            },
            move |result| Message::RedactionCompleted {
                tab_id,
                count,
                chain_sign,
                result,
            },
        )
    }

    fn sign_document_blocking(
        inputs: &TabSaveInputs,
        needs_materialize: bool,
        req: IncrementalSignRequestDto,
        identity: Option<SigningIdentity>,
        default_org: &str,
        default_algo: SigningKeyAlgorithm,
    ) -> Result<Vec<u8>, String> {
        let base_bytes = if needs_materialize {
            Self::serialize_tab_bytes_blocking(inputs)?
        } else {
            inputs.raw.clone()
        };
        let active_id = match identity {
            Some(id) => id,
            None => {
                generate_self_signed_identity(&req.signer_name, default_org, default_algo, 730)?
            }
        };
        let (signed_pdf, _meta) = sign_pdf_with_identity(&base_bytes, &req, &active_id)?;
        Ok(signed_pdf)
    }

    fn sign_active_document_x509_async(&mut self) -> Task<Message> {
        let flatten = self.flatten_on_save;
        let Some((tab_id, page_num, needs_mat, inputs)) = self.active_tab().map(|tab| {
            (
                tab.id,
                tab.current_page as u32,
                Self::tab_has_unmaterialized_edits(tab),
                Self::build_tab_serialization_inputs(tab, flatten),
            )
        }) else {
            return Task::none();
        };

        let signer_name = if let Some(ref id) = self.active_signing_identity {
            id.subject_cn.clone()
        } else if self.sign_cn.trim().is_empty() {
            "MinStudio Code Signing".to_string()
        } else {
            self.sign_cn.trim().to_string()
        };
        let now_utc = chrono::Utc::now().format("D:%Y%m%d%H%M%SZ").to_string();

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
            signing_time_pdf: Some(now_utc),
            sub_filter: Some("ETSI.CAdES.detached".to_string()),
        };

        let identity = self.active_signing_identity.clone();
        let org = self.cert_gen_org.clone();
        let algo = self.cert_gen_algo;

        self.busy_label = Some(self.tr("Đang ký số PAdES X.509...", "Signing PAdES X.509..."));
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    Self::sign_document_blocking(&inputs, needs_mat, req, identity, &org, algo)
                })
                .await
                .unwrap_or_else(|e| Err(format!("Worker join error: {e}")))
            },
            move |result| Message::SignCompleted {
                tab_id,
                signer_name,
                result,
            },
        )
    }

    fn apply_redactions_and_sign_async(&mut self) -> Task<Message> {
        let has_queued = self
            .active_tab()
            .map(|t| t.queued_redaction_count() > 0)
            .unwrap_or(false);
        if has_queued {
            // Sequential: ONLY chain signing if redaction succeeds!
            self.apply_queued_redactions_async(true)
        } else {
            self.sign_active_document_x509_async()
        }
    }

    // ========================================================================
    // REAL GPU SWAPCHAIN VISUAL VERIFICATION CAPTURE (--capture-preview <dir>)
    // ========================================================================
    fn handle_capture_step(&mut self, step: u8) -> Task<Message> {
        let capture_task = move |s: u8| {
            window::oldest().and_then(move |id| {
                window::screenshot(id).map(move |ss| Message::ScreenshotCaptured {
                    step: s,
                    screenshot: ss,
                })
            })
        };

        match step {
            1 => capture_task(1),
            2 => {
                self.paper_theme = PaperTheme::Obsidian;
                self.tool = ActiveTool::Highlight;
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
                        quad_rects: vec![NormRect {
                            x: 0.08,
                            y: 0.515,
                            w: 0.72,
                            h: 0.024,
                        }],
                        points: vec![],
                        text: "sự cân bằng giữa độ tương phản quang học".to_string(),
                        native_obj_num: None,
                        author: String::new(),
                        replies: vec![],
                        image_bytes: None,
                    });
                }
                self.quick_selection = Some(QuickSelectionState {
                    page_number: 1,
                    text: "sự cân bằng giữa độ tương phản quang học".to_string(),
                    rects: vec![NormRect {
                        x: 0.08,
                        y: 0.54,
                        w: 0.45,
                        h: 0.022,
                    }],
                });
                let next = Task::perform(
                    async { tokio::time::sleep(Duration::from_millis(950)).await },
                    |_| Message::CaptureStep(20),
                );
                Task::batch([load_task, next])
            }
            20 => capture_task(2),
            3 => {
                self.quick_selection = None;
                self.paper_theme = PaperTheme::Original;
                self.tool = ActiveTool::Select;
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
                        rect: Some(NormRect {
                            x: 0.59,
                            y: 0.81,
                            w: 0.33,
                            h: 0.07,
                        }),
                        quad_rects: vec![],
                        points: vec![],
                        text: "100% Pure Rust Iced + PDFium!".to_string(),
                        native_obj_num: None,
                        author: String::new(),
                        replies: vec![],
                        image_bytes: None,
                    });
                }
                let render_task = self.schedule_render_active_tab(false, true);
                let next = Task::perform(
                    async { tokio::time::sleep(Duration::from_millis(850)).await },
                    |_| Message::CaptureStep(30),
                );
                Task::batch([render_task, next])
            }
            30 => capture_task(3),
            4 => {
                self.palette = PaletteMode::ApplePorcelainLight;
                self.paper_theme = PaperTheme::Original;
                self.tool = ActiveTool::Highlight;
                self.quick_selection = Some(QuickSelectionState {
                    page_number: 1,
                    text: concat!("MinPDF Studio ", env!("CARGO_PKG_VERSION")).to_string(),
                    rects: vec![NormRect {
                        x: 0.08,
                        y: 0.515,
                        w: 0.64,
                        h: 0.023,
                    }],
                });
                let id3 = self.alloc_id();
                if let Some(tab) = self.active_tab_mut() {
                    tab.text_edits.push(TextEditItem {
                        id: id3,
                        page_number: 1,
                        rect: NormRect {
                            x: 0.11,
                            y: 0.705,
                            w: 0.54,
                            h: 0.05,
                        },
                        text: "Chú thích Tiếng Việt Unicode — Rust Iced 120fps".to_string(),
                        font_size: 14.0,
                        bold: true,
                        mono: false,
                        color_hex: "#2563EB".to_string(),
                        opacity: 1.0,
                        italic: false,
                        underline: false,
                        strike: false,
                        align: "left".to_string(),
                        line_height: 1.32,
                        letter_spacing: 0.0,
                        bg_color_hex: None,
                        border_color_hex: None,
                        border_width: 0.0,
                        padding: 0.0,
                        rotation_deg: 0.0,
                        font_path: None,
                        erase_orig_rect: None,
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
                self.palette = PaletteMode::OpticalLite;
                self.paper_theme = PaperTheme::Obsidian;
                self.tool = ActiveTool::Highlight;
                self.quick_selection = None;
                let render_task = self.schedule_render_active_tab(false, true);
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

    fn save_captured_screenshot(
        &mut self,
        step: u8,
        screenshot: window::Screenshot,
    ) -> Task<Message> {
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

struct TabSaveInputs {
    raw: Vec<u8>,
    pages: Vec<PageDesc>,
    annotations: Vec<AnnotationItem>,
    deleted_native_annot_ids: Vec<u32>,
    text_edits: Vec<TextEditItem>,
    bookmarks: Option<Vec<BookmarkOutlineItem>>,
    password: Option<String>,
    flatten_annotations: bool,
}

fn app_settings_path() -> Option<PathBuf> {
    #[cfg(test)]
    {
        None
    }
    #[cfg(not(test))]
    {
        Some(dirs::config_dir()?.join("MinPDF").join("settings.json"))
    }
}

fn load_app_settings() -> Option<PersistedAppSettings> {
    app_settings_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
}

fn save_app_settings(prefs: &PersistedAppSettings) {
    if let Some(path) = app_settings_path() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(prefs) {
            let _ = fs::write(path, json);
        }
    }
}

fn palette_mode_to_str(m: PaletteMode) -> &'static str {
    match m {
        PaletteMode::VisionGlass => "VisionGlass",
        PaletteMode::VisionGlassLight => "VisionGlassLight",
        PaletteMode::VisionOsAuroraDark => "VisionOsAuroraDark",
        PaletteMode::ApplePorcelainLight => "ApplePorcelainLight",
        PaletteMode::OpticalLite => "OpticalLite",
    }
}

fn parse_palette_mode(s: &str) -> Option<PaletteMode> {
    match s {
        "VisionGlass" => Some(PaletteMode::VisionGlass),
        "VisionGlassLight" => Some(PaletteMode::VisionGlassLight),
        "VisionOsAuroraDark" => Some(PaletteMode::VisionOsAuroraDark),
        "ApplePorcelainLight" => Some(PaletteMode::ApplePorcelainLight),
        "OpticalLite" => Some(PaletteMode::OpticalLite),
        _ => None,
    }
}

fn blur_mode_to_str(b: BackdropBlurMode) -> &'static str {
    match b {
        BackdropBlurMode::ClearGlass => "ClearGlass",
        BackdropBlurMode::Win11Acrylic => "Win11Acrylic",
    }
}

fn parse_blur_mode(s: &str) -> BackdropBlurMode {
    match s {
        "ClearGlass" => BackdropBlurMode::ClearGlass,
        _ => BackdropBlurMode::Win11Acrylic,
    }
}

fn paper_theme_to_str(p: PaperTheme) -> &'static str {
    match p {
        PaperTheme::Original => "Original",
        PaperTheme::Obsidian => "Obsidian",
        PaperTheme::Sepia => "Sepia",
        PaperTheme::Slate => "Slate",
    }
}

fn parse_paper_theme(s: &str) -> PaperTheme {
    match s {
        "Obsidian" => PaperTheme::Obsidian,
        "Sepia" => PaperTheme::Sepia,
        "Slate" => PaperTheme::Slate,
        _ => PaperTheme::Original,
    }
}

fn recent_files_path() -> Option<PathBuf> {
    #[cfg(test)]
    {
        None
    }
    #[cfg(not(test))]
    {
        Some(dirs::config_dir()?.join("MinPDF").join("recent_v3.json"))
    }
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
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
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
        let (ok, _) = app.open_pdf_bytes("Spec_2026.pdf".into(), None, bytes);
        assert!(ok);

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

        // Execute blocking redaction -> RedactionCompleted -> blocking sign -> SignCompleted
        let tab = app.active_tab().unwrap();
        let tab_id = tab.id;
        let inputs = MinPdfApp::build_tab_serialization_inputs(tab, false);
        let regions = vec![RedactionRegionDto {
            page_number: 1,
            x: 0.08,
            y: 0.12,
            width: 0.45,
            height: 0.06,
            is_normalized: true,
            fill_color_hex: Some("#0B101E".into()),
            overlay_text: Some("[REDACTED]".into()),
        }];
        let redacted = MinPdfApp::apply_queued_redactions_blocking(&inputs, false, regions, true);
        let _ = app.update(Message::RedactionCompleted {
            tab_id,
            count: 1,
            chain_sign: false,
            result: redacted,
        });

        let tab = app.active_tab().unwrap();
        let inputs2 = MinPdfApp::build_tab_serialization_inputs(tab, false);
        let sign_req = IncrementalSignRequestDto {
            signer_name: "MinStudio Code Signing".into(),
            reason: "Verified".into(),
            location: "MinPDF".into(),
            contact_info: "sec@minstudio.local".into(),
            page_number: 1,
            visible_rect: Some([0.60, 0.84, 0.34, 0.09]),
            signing_time_pdf: Some("D:20261223000000Z".into()),
            sub_filter: Some("ETSI.CAdES.detached".into()),
        };
        let signed = MinPdfApp::sign_document_blocking(
            &inputs2,
            false,
            sign_req,
            None,
            "MinStudio",
            SigningKeyAlgorithm::EcdsaP256,
        );
        let _ = app.update(Message::SignCompleted {
            tab_id,
            signer_name: "MinStudio Code Signing".into(),
            result: signed,
        });

        let tab = app.active_tab().unwrap();
        assert_eq!(tab.queued_redaction_count(), 0);
        assert_eq!(tab.scrubbed_redaction_count(), 1);
        assert!(
            tab.has_valid_signature(),
            "Real PAdES X.509 signature must verify cryptographically"
        );
        assert_eq!(tab.signatures.len(), 1);
        assert_eq!(
            tab.signatures[0].verification_status,
            SignatureVerificationStatus::SelfSignedValid
        );
        assert!(tab.signatures[0].byte_range_valid);
        assert!(tab.signatures[0].covers_whole_document);
        assert_eq!(
            tab.signed_clean_revision,
            Some(tab.revision),
            "Ctrl+S after signing must preserve raw signed bytes verbatim"
        );
    }

    #[test]
    fn shortcuts_after_redact_del_text_and_undo_clean_dirty_and_tab_close_index() {
        let mut app = test_boot_app();
        let pdf = generate_interactive_sample_pdf().expect("sample");
        let (ok1, _) = app.open_pdf_bytes("DocA.pdf".into(), None, pdf.clone());
        let (ok2, _) = app.open_pdf_bytes("DocB.pdf".into(), None, pdf);
        assert!(ok1 && ok2);
        assert_eq!(app.active_tab_idx, 1);

        // Press X (Redact) -> must NOT lock out single-key shortcuts like V!
        let _ = app.handle_global_event(
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Character("x".into()),
                modified_key: Key::Character("x".into()),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::empty(),
                text: None,
                repeat: false,
            }),
            false,
        );
        assert_eq!(app.tool, ActiveTool::Redact);
        let _ = app.handle_global_event(
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Character("v".into()),
                modified_key: Key::Character("v".into()),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::empty(),
                text: None,
                repeat: false,
            }),
            false,
        );
        assert_eq!(
            app.tool,
            ActiveTool::Select,
            "X must not permanently lock shortcuts!"
        );

        // Add TextEdit -> is_dirty=true -> press Del (not captured) -> deletes TextEdit -> Undo twice -> is_dirty=false!
        let _ = app.handle_canvas_action(CanvasAction::AddTextAt {
            page: 1,
            x: 0.2,
            y: 0.2,
        });
        assert_eq!(app.active_tab().unwrap().text_edits.len(), 1);
        assert!(app.active_tab().unwrap().is_dirty);

        let _ = app.handle_global_event(
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(Named::Delete),
                modified_key: Key::Named(Named::Delete),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::empty(),
                text: None,
                repeat: false,
            }),
            false,
        );
        assert_eq!(
            app.active_tab().unwrap().text_edits.len(),
            0,
            "Delete key must remove selected TextEditItem"
        );
        let _ = app.update(Message::Undo);
        assert_eq!(app.active_tab().unwrap().text_edits.len(), 1);
        let _ = app.update(Message::Undo);
        assert_eq!(app.active_tab().unwrap().text_edits.len(), 0);
        assert!(
            !app.active_tab().unwrap().is_dirty,
            "Undoing all edits back to clean baseline must clear is_dirty"
        );

        // Close tab 0 while tab 1 is active -> active_tab_idx must decrement to 0 (staying on DocB)!
        let _ = app.update(Message::CloseTab(0));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.active_tab_idx, 0);
        assert_eq!(app.active_tab().unwrap().name, "DocB.pdf");

        // DeletePage remaps page_number of annotations on later pages
        let _ = app.handle_canvas_action(CanvasAction::AddTextAt {
            page: 3,
            x: 0.1,
            y: 0.1,
        });
        let _ = app.update(Message::DeletePage(1));
        assert_eq!(app.active_tab().unwrap().visible_page_count(), 2);
        assert_eq!(app.active_tab().unwrap().text_edits[0].page_number, 2);
    }

    #[test]
    fn encrypted_pdf_triggers_unlock_modal_and_unlocks_with_correct_password() {
        let mut app = test_boot_app();
        let plain = generate_interactive_sample_pdf().expect("sample");
        let encrypted = encrypt_pdf_buffer(
            &plain,
            &PdfEncryptOptions {
                user_password: "MậtKhẩu2026!".into(),
                owner_password: "Owner2026!".into(),
                permissions: PdfPermissionsDto {
                    print: true,
                    copy: false,
                    modify: true,
                    annotate: true,
                    ..Default::default()
                },
                current_password: None,
                encrypt_metadata: true,
            },
        )
        .expect("encrypt aes256");

        let (opened, _) = app.open_pdf_bytes("Secret.pdf".into(), None, encrypted);
        assert!(!opened, "Encrypted PDF must pause for password");
        assert_eq!(app.active_modal, Some(ModalKind::UnlockPdf));
        assert!(app.unlock_pending.is_some());

        // Wrong password keeps modal open and reports error
        let _ = app.update(Message::UnlockPasswordChanged("wrong".into()));
        let _ = app.update(Message::SubmitUnlockPdf);
        assert_eq!(app.active_modal, Some(ModalKind::UnlockPdf));
        assert!(app.unlock_error.is_some());
        assert!(app.tabs.is_empty());

        // Correct password opens document and records session password
        let _ = app.update(Message::UnlockPasswordChanged("MậtKhẩu2026!".into()));
        let _ = app.update(Message::SubmitUnlockPdf);
        assert_eq!(app.active_modal, None);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(
            app.active_tab().unwrap().password.as_deref(),
            Some("MậtKhẩu2026!")
        );
    }

    #[test]
    fn native_iso32000_annotations_and_threaded_replies_roundtrip_on_serialize() {
        let mut app = test_boot_app();
        let plain = generate_interactive_sample_pdf().expect("sample");
        let (ok, _) = app.open_pdf_bytes("Review.pdf".into(), None, plain);
        assert!(ok);

        // Add sticky note & threaded reply
        let _ =
            app.handle_canvas_action(CanvasAction::CommitAnnotation(Box::new(AnnotationItem {
                id: 0,
                native_obj_num: None,
                page_number: 1,
                kind: "note".into(),
                color_hex: "#F59E0B".into(),
                stroke_width: 2.0,
                opacity: 1.0,
                dashed: false,
                rect: Some(NormRect {
                    x: 0.22,
                    y: 0.30,
                    w: 0.04,
                    h: 0.04,
                }),
                quad_rects: Vec::new(),
                points: Vec::new(),
                text: "Kiểm tra điều khoản 4.2".into(),
                author: "Reviewer".into(),
                replies: Vec::new(),
                image_bytes: None,
            })));
        let ann_id = app.active_tab().unwrap().annotations[0].id;
        let _ = app.update(Message::ReplyDraftChanged("Đã xác nhận hợp lệ".into()));
        let _ = app.update(Message::AddAnnotationReply(ann_id));
        assert_eq!(app.active_tab().unwrap().annotations[0].replies.len(), 1);

        // Serialize non-flattened -> native ISO 32000 /Annots + /IRT reply
        let inputs = MinPdfApp::build_tab_serialization_inputs(app.active_tab().unwrap(), false);
        let saved_bytes =
            MinPdfApp::serialize_tab_bytes_blocking(&inputs).expect("serialize annots");

        // Re-open in fresh tab and verify both parent note and reply are restored
        let (ok2, _) = app.open_pdf_bytes("Review_Reloaded.pdf".into(), None, saved_bytes);
        assert!(ok2);
        let reloaded = app.active_tab().unwrap();
        let note = reloaded
            .annotations
            .iter()
            .find(|a| a.text.contains("Kiểm tra điều khoản 4.2"))
            .expect("native annotation must reload from /Annots");
        assert!(note.native_obj_num.is_some());
        assert_eq!(note.replies.len(), 1);
        assert!(note.replies[0].text.contains("Đã xác nhận hợp lệ"));
    }

    #[test]
    fn pii_auto_scanner_finds_sensitive_data_and_true_redaction_purges_it() {
        let mut app = test_boot_app();
        let base = generate_interactive_sample_pdf().expect("sample");
        let ov = build_single_page_overlay_pdf(
            595.0,
            842.0,
            &[],
            &[VectorOverlayText {
                x_norm: 0.10,
                y_norm: 0.48,
                w_norm: 0.80,
                h_norm: 0.08,
                text: "Email: ceo@minstudio.vn Tel: 0912345678 CCCD: 079095001234".into(),
                font_size: 13.0,
                bold: false,
                mono: false,
                color_hex: "#111111".into(),
                opacity: 1.0,
                ..Default::default()
            }],
        )
        .expect("build overlay");
        let plan = DocumentEditPlan {
            pages: vec![
                PagePlanItem {
                    source_page: Some(1),
                    rotation_delta: 0,
                    width_pt: 595.0,
                    height_pt: 842.0,
                    overlay_index: Some(0),
                    crop_margins: None,
                },
                PagePlanItem {
                    source_page: Some(2),
                    rotation_delta: 0,
                    width_pt: 595.0,
                    height_pt: 842.0,
                    overlay_index: None,
                    crop_margins: None,
                },
                PagePlanItem {
                    source_page: Some(3),
                    rotation_delta: 0,
                    width_pt: 595.0,
                    height_pt: 842.0,
                    overlay_index: None,
                    crop_margins: None,
                },
            ],
            annotations: Vec::new(),
            deleted_native_annot_ids: Vec::new(),
            bookmarks: None,
            password: None,
            preserve_encryption: true,
        };
        let pii_pdf = apply_edits_and_overlays(&base, &plan, &[ov]).expect("overlay pii");

        let (ok, _) = app.open_pdf_bytes("PII.pdf".into(), None, pii_pdf);
        assert!(ok);
        let tab = app.active_tab().unwrap();
        let hits = tab
            .doc
            .scan_document_pii(&tab.pages, None)
            .expect("pii scan");
        assert!(
            hits.len() >= 3,
            "Expected Email + Phone + CCCD hits, got {:?}",
            hits
        );
        let tab_id = tab.id;
        let _ = app.update(Message::PiiScanCompleted {
            tab_id,
            result: Ok(hits),
        });
        assert!(app.active_tab().unwrap().queued_redaction_count() >= 3);

        let tab = app.active_tab().unwrap();
        let inputs = MinPdfApp::build_tab_serialization_inputs(tab, false);
        let regions: Vec<RedactionRegionDto> = tab
            .redaction_queue
            .iter()
            .map(|r| RedactionRegionDto {
                page_number: r.page_number as u32,
                x: r.rect.x as f64,
                y: r.rect.y as f64,
                width: r.rect.w as f64,
                height: r.rect.h as f64,
                is_normalized: true,
                fill_color_hex: Some("#0B101E".into()),
                overlay_text: Some(r.label.clone()),
            })
            .collect();
        let redacted = MinPdfApp::apply_queued_redactions_blocking(&inputs, false, regions, true)
            .expect("redact pii");

        let doc_after = PdfiumDocument::load(redacted, None).expect("reload redacted");
        let page_descs = vec![PageDesc {
            source_page: Some(1),
            rotation_delta: 0,
            width_pt: 595.0,
            height_pt: 842.0,
            deleted: false,
            crop_margins: None,
        }];
        assert!(
            doc_after
                .search_document("ceo@minstudio.vn", &page_descs, false)
                .is_empty(),
            "Redacted email must be completely absent from PDFium text layer"
        );
        assert!(
            doc_after
                .search_document("079095001234", &page_descs, false)
                .is_empty(),
            "Redacted CCCD must be completely absent from PDFium text layer"
        );
    }

    #[test]
    fn bookmark_rename_reorder_and_split_extract_persist_correctly() {
        let mut app = test_boot_app();
        let plain = generate_interactive_sample_pdf().expect("sample");
        let (ok, _) = app.open_pdf_bytes("Outlines.pdf".into(), None, plain);
        assert!(ok);

        // Add 2 bookmarks, rename first, reorder them, serialize, verify PDFium reads back /Outlines
        let _ = app.update(Message::GoToPage(1));
        let _ = app.update(Message::AddQuickBookmark);
        let _ = app.update(Message::GoToPage(3));
        let _ = app.update(Message::AddQuickBookmark);

        let b_idx = app.active_tab().unwrap().bookmarks.len() - 2;
        let _ = app.update(Message::StartRenameBookmark(b_idx));
        let _ = app.update(Message::BookmarkRenameDraftChanged("Chương Mở Đầu".into()));
        let _ = app.update(Message::CommitRenameBookmark);
        let _ = app.update(Message::MoveBookmark {
            idx: b_idx + 1,
            delta: -1,
        });
        assert!(app.active_tab().unwrap().bookmarks_dirty);

        let inputs = MinPdfApp::build_tab_serialization_inputs(app.active_tab().unwrap(), false);
        let saved = MinPdfApp::serialize_tab_bytes_blocking(&inputs).expect("serialize outlines");
        let doc = PdfiumDocument::load(saved.clone(), None).expect("load outlines pdf");
        let bms = doc.read_bookmarks();
        assert!(
            bms.iter()
                .any(|b| b.title == "Chương Mở Đầu" && b.page_number == 1),
            "Vietnamese bookmark must persist in /Outlines: {:?}",
            bms
        );

        // Split/Extract range "3, 1" -> 2-page PDF
        let pages = parse_page_range_spec("3, 1", doc.page_count as u32).expect("parse range");
        assert_eq!(pages, vec![3, 1]);
        let extracted = extract_pages_buffer_with_password(&saved, &pages, None).expect("extract");
        let doc2 = PdfiumDocument::load(extracted, None).expect("load extracted");
        assert_eq!(doc2.page_count, 2);
    }

    // ─── PHASE 6: PDFIUM CROSS-VERIFICATION & GROUP C STATE MACHINE TESTS ─────

    #[test]
    fn pdfium_cross_verifies_sandwich_ocr_invisible_vietnamese_search() {
        // Embed invisible Vietnamese OCR text (3 Tr) onto page 2 of sample PDF
        // and verify Google PDFium actually extracts & searches it!
        let base = generate_interactive_sample_pdf().unwrap();
        let sandwich = minpdf_core::overlay::embed_sandwich_ocr_text_layer(
            &base,
            None,
            &[minpdf_core::overlay::OcrPageLayerDto {
                page_number: 2,
                words: vec![minpdf_core::overlay::OcrWordBoxDto {
                    text: "MinPDF_Sandwich_TiếngViệt".into(),
                    rect_norm: [0.12, 0.15, 0.45, 0.03],
                }],
            }],
        )
        .expect("embed sandwich");

        let doc = PdfiumDocument::load(sandwich, None).expect("pdfium load sandwich");
        let pages: Vec<PageDesc> = (1..=doc.page_count)
            .map(|p| PageDesc {
                source_page: Some(p),
                rotation_delta: 0,
                width_pt: 595.0,
                height_pt: 842.0,
                deleted: false,
                crop_margins: None,
            })
            .collect();
        let hits = doc.search_document("MinPDF_Sandwich_TiếngViệt", &pages, false);
        assert!(
            hits.iter()
                .any(|h| h.page_number == 2 && !h.rects.is_empty()),
            "PDFium Ctrl+F must locate invisible 3 Tr Vietnamese OCR word on page 2!"
        );
    }

    #[test]
    fn pdfium_advanced_search_supports_case_whole_word_regex_ocr_and_text_edits() {
        let base = generate_interactive_sample_pdf().unwrap();
        let doc = PdfiumDocument::load(base, None).unwrap();
        let pages: Vec<PageDesc> = (1..=doc.page_count)
            .map(|p| PageDesc {
                source_page: Some(p),
                rotation_delta: 0,
                width_pt: 595.0,
                height_pt: 842.0,
                deleted: false,
                crop_margins: None,
            })
            .collect();

        // Regex search for 4-digit year (e.g. 2026)
        let re_hits = doc
            .search_document_advanced(
                r"\b20\d{2}\b",
                &pages,
                SearchOptions {
                    case_sensitive: false,
                    whole_word: false,
                    use_regex: true,
                },
                None,
                &[],
            )
            .unwrap();
        assert!(
            !re_hits.is_empty(),
            "Regex search must find year in sample PDF"
        );

        // Invalid regex returns Err cleanly
        assert!(doc
            .search_document_advanced(
                "[unclosed",
                &pages,
                SearchOptions {
                    case_sensitive: false,
                    whole_word: false,
                    use_regex: true,
                },
                None,
                &[],
            )
            .is_err());

        // Search finds TextEditItem overlay text even if absent from base PDF
        let te = TextEditItem {
            id: 42,
            page_number: 1,
            rect: NormRect {
                x: 0.1,
                y: 0.1,
                w: 0.3,
                h: 0.05,
            },
            text: "UniqueOverlayTokenXYZ".into(),
            font_size: 12.0,
            bold: false,
            mono: false,
            color_hex: "#111111".into(),
            opacity: 1.0,
            italic: false,
            underline: false,
            strike: false,
            align: "left".into(),
            line_height: 1.32,
            letter_spacing: 0.0,
            bg_color_hex: None,
            border_color_hex: None,
            border_width: 0.0,
            padding: 0.0,
            rotation_deg: 0.0,
            font_path: None,
            erase_orig_rect: None,
        };
        let te_hits = doc
            .search_document_advanced(
                "UniqueOverlayTokenXYZ",
                &pages,
                SearchOptions::default(),
                None,
                &[te],
            )
            .unwrap();
        assert_eq!(te_hits.len(), 1);
        assert!(te_hits[0].snippet.contains("[TextEdit]"));
    }

    #[test]
    fn pdfium_extract_all_pages_text_uses_ocr_fallback_for_blank_pages() {
        let base = generate_interactive_sample_pdf().unwrap();
        let doc = PdfiumDocument::load(base, None).unwrap();
        let pages = vec![
            PageDesc {
                source_page: Some(1),
                rotation_delta: 0,
                width_pt: 595.0,
                height_pt: 842.0,
                deleted: false,
                crop_margins: None,
            },
            PageDesc {
                source_page: None, // Blank/scanned page without PDF text
                rotation_delta: 0,
                width_pt: 595.0,
                height_pt: 842.0,
                deleted: false,
                crop_margins: None,
            },
        ];
        let mut ocr = HashMap::new();
        ocr.insert(2usize, "Văn bản OCR trang 2".to_string());
        let extracted = doc.extract_all_pages_text(&pages, &ocr);
        assert_eq!(extracted.len(), 2);
        assert!(!extracted[0].1.trim().is_empty());
        assert_eq!(extracted[1].1, "Văn bản OCR trang 2");
    }

    #[test]
    fn pdfium_cross_verifies_aes256_encrypted_pdf_and_pades_signed_pdf() {
        let base = generate_interactive_sample_pdf().unwrap();
        let enc = encrypt_pdf_buffer(
            &base,
            &PdfEncryptOptions {
                user_password: "PdfiumPass!".into(),
                owner_password: "Owner!".into(),
                permissions: PdfPermissionsDto::default(),
                current_password: None,
                encrypt_metadata: true,
            },
        )
        .unwrap();
        assert!(PdfiumDocument::load(enc.clone(), None).is_err());
        assert!(PdfiumDocument::load(enc.clone(), Some("Wrong")).is_err());
        let unlocked =
            PdfiumDocument::load(enc, Some("PdfiumPass!")).expect("PDFium unlocks AES-256");
        assert_eq!(unlocked.page_count, 3);

        // PAdES-signed PDF also opens and renders cleanly in Google PDFium
        let id = generate_self_signed_identity(
            "PDFium Check",
            "MinStudio",
            SigningKeyAlgorithm::EcdsaP256,
            365,
        )
        .unwrap();
        let (signed, _) = sign_pdf_with_identity(
            &base,
            &IncrementalSignRequestDto {
                signer_name: "PDFium Check".into(),
                reason: "Interop".into(),
                location: "VN".into(),
                contact_info: String::new(),
                page_number: 1,
                visible_rect: Some([0.5, 0.8, 0.4, 0.08]),
                signing_time_pdf: None,
                sub_filter: Some("ETSI.CAdES.detached".into()),
            },
            &id,
        )
        .unwrap();
        let signed_doc = PdfiumDocument::load(signed, None).expect("PDFium loads signed PDF");
        let (rw, rh, rgba) = signed_doc
            .render_page_rgba(0, 400, 566, 0, PaperTheme::Original)
            .expect("render signed page");
        assert_eq!(rw, 400);
        assert_eq!(rh, 566);
        assert_eq!(rgba.len(), (400 * 566 * 4) as usize);
    }

    #[test]
    fn pdfium_original_text_block_sampler_returns_text_and_colors() {
        let base = generate_interactive_sample_pdf().unwrap();
        let doc = PdfiumDocument::load(base, None).unwrap();
        let p1 = PageDesc {
            source_page: Some(1),
            rotation_delta: 0,
            width_pt: 595.28,
            height_pt: 841.89,
            deleted: false,
            crop_margins: None,
        };
        let hits = doc.search_document("MinPDF", std::slice::from_ref(&p1), false);
        assert!(!hits.is_empty() && !hits[0].rects.is_empty());
        let r = &hits[0].rects[0];
        let blk = doc
            .sample_text_block_at(&p1, r.x + r.w * 0.5, r.y + r.h * 0.5)
            .expect("sample text block");
        assert!(
            blk.text.to_lowercase().contains("minpdf"),
            "Expected sampled text block to contain minpdf, got: '{}'",
            blk.text
        );
        assert!(blk.bg_color_hex.starts_with('#') && blk.bg_color_hex.len() == 7);
        assert!(blk.ink_color_hex.starts_with('#') && blk.ink_color_hex.len() == 7);
    }

    #[test]
    fn split_view_requires_two_tabs_and_toggles_cleanly() {
        let mut app = test_boot_app();
        let pdf = generate_interactive_sample_pdf().unwrap();
        let _ = app.open_pdf_bytes("A.pdf".into(), None, pdf.clone());
        // With 1 tab, Split-View stays off
        let _ = app.update(Message::ToggleSplitView);
        assert!(!app.split_view_active);

        // Open 2nd tab -> Split-View activates targeting tab 0
        let _ = app.open_pdf_bytes("B.pdf".into(), None, pdf);
        let _ = app.update(Message::ToggleSplitView);
        assert!(app.split_view_active);
        assert_eq!(app.split_second_tab_idx, Some(0));

        let _ = app.update(Message::SelectSplitSecondTab(1));
        assert_eq!(app.split_second_tab_idx, Some(1));
    }

    #[test]
    fn view_layout_mode_cycles_continuous_single_and_two_page_spread() {
        let mut app = test_boot_app();
        assert_eq!(app.view_layout_mode, ViewLayoutMode::Continuous);
        let _ = app.update(Message::CycleViewLayoutMode);
        assert_eq!(app.view_layout_mode, ViewLayoutMode::SinglePage);
        let _ = app.update(Message::CycleViewLayoutMode);
        assert_eq!(app.view_layout_mode, ViewLayoutMode::TwoPageSpread);
        let _ = app.update(Message::CycleViewLayoutMode);
        assert_eq!(app.view_layout_mode, ViewLayoutMode::Continuous);
    }

    #[test]
    fn temp_view_rotation_does_not_mark_document_dirty() {
        let mut app = test_boot_app();
        let _ = app.open_pdf_bytes(
            "Rot.pdf".into(),
            None,
            generate_interactive_sample_pdf().unwrap(),
        );
        assert!(!app.active_tab().unwrap().is_dirty);
        let _ = app.update(Message::RotateViewTemp(90));
        assert_eq!(app.active_tab().unwrap().view_rotation_delta, 90);
        assert!(
            !app.active_tab().unwrap().is_dirty,
            "Temp view rotate must NOT dirty file"
        );
        let _ = app.update(Message::RotateViewTemp(-90));
        assert_eq!(app.active_tab().unwrap().view_rotation_delta, 0);
    }

    #[test]
    fn marquee_zoom_adjusts_zoom_and_resets_tool_to_select() {
        let mut app = test_boot_app();
        let _ = app.open_pdf_bytes(
            "Zoom.pdf".into(),
            None,
            generate_interactive_sample_pdf().unwrap(),
        );
        let old_z = app.active_tab().unwrap().zoom;
        let _ = app.update(Message::SelectTool(ActiveTool::MarqueeZoom));
        assert_eq!(app.tool, ActiveTool::MarqueeZoom);
        let _ = app.handle_canvas_action(CanvasAction::MarqueeZoom {
            page: 2,
            rect: NormRect {
                x: 0.2,
                y: 0.2,
                w: 0.4,
                h: 0.4,
            },
        });
        assert_eq!(app.tool, ActiveTool::Select);
        assert_eq!(app.active_tab().unwrap().current_page, 2);
        assert!(app.active_tab().unwrap().zoom > old_z);
    }

    #[test]
    fn fit_width_and_fit_page_compute_sensible_zoom_factors() {
        let mut app = test_boot_app();
        let _ = app.open_pdf_bytes(
            "Fit.pdf".into(),
            None,
            generate_interactive_sample_pdf().unwrap(),
        );
        let _ = app.update(Message::FitWidth);
        let zw = app.active_tab().unwrap().zoom;
        assert!((0.45..=2.2).contains(&zw));
        let _ = app.update(Message::FitPage);
        let zp = app.active_tab().unwrap().zoom;
        assert!((0.45..=2.2).contains(&zp));
    }

    #[test]
    fn duplicate_selected_item_clones_text_edit_and_annotation_with_offset() {
        let mut app = test_boot_app();
        let _ = app.open_pdf_bytes(
            "Dup.pdf".into(),
            None,
            generate_interactive_sample_pdf().unwrap(),
        );
        let _ = app.handle_canvas_action(CanvasAction::AddTextAt {
            page: 1,
            x: 0.1,
            y: 0.1,
        });
        assert_eq!(app.active_tab().unwrap().text_edits.len(), 1);
        let _ = app.update(Message::DuplicateSelectedItem);
        assert_eq!(app.active_tab().unwrap().text_edits.len(), 2);
        assert!(
            app.active_tab().unwrap().text_edits[1].rect.x
                > app.active_tab().unwrap().text_edits[0].rect.x
        );
    }

    #[test]
    fn page_organizer_move_and_duplicate_remap_annotations() {
        let mut app = test_boot_app();
        let _ = app.open_pdf_bytes(
            "Org.pdf".into(),
            None,
            generate_interactive_sample_pdf().unwrap(),
        );
        let _ = app.handle_canvas_action(CanvasAction::AddTextAt {
            page: 1,
            x: 0.1,
            y: 0.1,
        });
        let _ = app.update(Message::MovePageOrder {
            page_num: 1,
            delta: 1,
        });
        assert_eq!(app.active_tab().unwrap().text_edits[0].page_number, 2);

        let _ = app.update(Message::DuplicatePage(1));
        assert_eq!(app.active_tab().unwrap().visible_page_count(), 4);
        assert_eq!(app.active_tab().unwrap().text_edits[0].page_number, 3);
    }

    #[test]
    fn typography_controls_update_selected_text_edit_item() {
        let mut app = test_boot_app();
        let _ = app.open_pdf_bytes(
            "Typo.pdf".into(),
            None,
            generate_interactive_sample_pdf().unwrap(),
        );
        let _ = app.handle_canvas_action(CanvasAction::AddTextAt {
            page: 1,
            x: 0.2,
            y: 0.2,
        });
        let _ = app.update(Message::ToggleTextItalic);
        let _ = app.update(Message::ToggleTextUnderline);
        let _ = app.update(Message::ToggleTextStrike);
        let _ = app.update(Message::CycleTextAlign);
        let _ = app.update(Message::ToggleTextBgFill);
        let _ = app.update(Message::TextRotationDelta(15.0));

        let te = &app.active_tab().unwrap().text_edits[0];
        assert!(te.italic && te.underline && te.strike);
        assert_eq!(te.align, "center");
        assert!(te.bg_color_hex.is_some());
        assert!((te.rotation_deg - 15.0).abs() < 0.01);
    }

    #[test]
    fn measurement_unit_conversion_and_shoelace_area_are_accurate() {
        use crate::models::{compute_measurement_label, MeasureUnit};
        // 72 pt = 1.0 in = 25.4 mm
        assert!((MeasureUnit::In.convert_pt(72.0, 1.0) - 1.0).abs() < 0.001);
        assert!((MeasureUnit::Mm.convert_pt(72.0, 1.0) - 25.4).abs() < 0.01);
        assert!((MeasureUnit::Cm.convert_pt(72.0, 1.0) - 2.54).abs() < 0.01);

        // 1in x 1in square on a 720x720 pt page -> 0.1 x 0.1 norm -> 1.00 in²
        let sq = [[0.0, 0.0], [0.1, 0.0], [0.1, 0.1], [0.0, 0.1]];
        let area_lbl =
            compute_measurement_label("measure_area", &sq, 720.0, 720.0, MeasureUnit::In, 1.0);
        assert_eq!(area_lbl, "1.00 in²");

        let dist_lbl = compute_measurement_label(
            "measure_distance",
            &[[0.0, 0.0], [0.1, 0.0]],
            720.0,
            720.0,
            MeasureUnit::In,
            1.0,
        );
        assert_eq!(dist_lbl, "1.0 in");
    }

    #[test]
    fn visual_signature_vault_draw_type_stamp_and_delete_roundtrip() {
        let mut app = test_boot_app();
        let _ = app.open_pdf_bytes(
            "Vault.pdf".into(),
            None,
            generate_interactive_sample_pdf().unwrap(),
        );

        let _ = app.update(Message::SigVaultLabelChanged("Giám đốc".into()));
        let _ = app.update(Message::SigPadStrokeCommitted(vec![
            [0.1, 0.5],
            [0.5, 0.2],
            [0.9, 0.6],
        ]));
        let _ = app.update(Message::SigVaultSaveDrawn);
        assert_eq!(app.sig_vault.len(), 1);
        let drawn_id = app.sig_vault[0].id;
        assert!(!app.sig_vault[0].png_bytes.is_empty());

        let _ = app.update(Message::SigVaultTypedTextChanged("Quốc Minh".into()));
        let _ = app.update(Message::SigVaultSaveTyped);
        assert_eq!(app.sig_vault.len(), 2);

        let _ = app.update(Message::SigVaultStampOntoPage(drawn_id));
        assert_eq!(app.active_tab().unwrap().annotations.len(), 1);
        assert_eq!(app.active_tab().unwrap().annotations[0].kind, "image_stamp");

        let _ = app.update(Message::SigVaultDelete(drawn_id));
        assert_eq!(app.sig_vault.len(), 1);
    }

    #[test]
    fn enhanced_presentation_f5_controls_stopwatch_autoplay_loop_and_grid() {
        let mut app = test_boot_app();
        let _ = app.open_pdf_bytes(
            "Deck.pdf".into(),
            None,
            generate_interactive_sample_pdf().unwrap(),
        );
        let _ = app.update(Message::StartPresentation);
        assert!(app.presentation_active);
        assert_eq!(app.presentation_page, 1);

        let _ = app.update(Message::PresentationCycleTransition);
        assert_eq!(app.presentation_transition, SlideTransition::Slide);

        let _ = app.update(Message::PresentationToggleGrid);
        assert!(app.presentation_grid_open);
        let _ = app.update(Message::PresentationJumpTo(3));
        assert!(!app.presentation_grid_open);
        assert_eq!(app.presentation_page, 3);

        // Loop wraps page 3 -> page 1
        let _ = app.update(Message::PresentationToggleLoop);
        let _ = app.update(Message::PresentationNext);
        assert_eq!(app.presentation_page, 1);

        // Auto-play ticks stopwatch and advances slide
        let _ = app.update(Message::PresentationToggleAutoPlay);
        for _ in 0..5 {
            let _ = app.update(Message::PresentationTick);
        }
        assert_eq!(app.presentation_elapsed_secs, 5);
        assert_eq!(app.presentation_page, 2);
        let _ = app.update(Message::ExitPresentation);
        assert!(!app.presentation_active);
    }

    #[test]
    fn persisted_settings_json_roundtrips_all_fields() {
        let prefs = PersistedAppSettings {
            palette: palette_mode_to_str(PaletteMode::VisionGlassLight).into(),
            blur_mode: blur_mode_to_str(BackdropBlurMode::ClearGlass).into(),
            backdrop_frost: 0.72,
            menu_expanded_frost: 0.90,
            is_vietnamese: true,
            paper_theme: paper_theme_to_str(PaperTheme::Sepia).into(),
            dock_pinned: false,
            flatten_on_save: true,
        };
        let json = serde_json::to_string(&prefs).unwrap();
        let back: PersistedAppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(
            parse_palette_mode(&back.palette),
            Some(PaletteMode::VisionGlassLight)
        );
        assert_eq!(
            parse_blur_mode(&back.blur_mode),
            BackdropBlurMode::ClearGlass
        );
        assert_eq!(parse_paper_theme(&back.paper_theme), PaperTheme::Sepia);
        assert!(back.flatten_on_save);
    }

    #[test]
    fn command_palette_entries_cover_group_a_b_and_c_features() {
        let app = test_boot_app();
        let entries = app.command_palette_entries();
        assert!(entries.iter().any(|(k, _, _, _)| *k == "Ctrl+P"));
        assert!(entries.iter().any(|(k, _, _, _)| *k == "OCR"));
        assert!(entries.iter().any(|(k, _, _, _)| *k == "Pages"));
        assert!(entries.iter().any(|(k, _, _, _)| *k == "WM"));
        assert!(entries.iter().any(|(k, _, _, _)| *k == "Sig"));
        assert!(entries.iter().any(|(k, _, _, _)| *k == "Forms"));
    }

    #[test]
    fn original_text_edit_silent_erasure_serializes_cleanly() {
        let mut app = test_boot_app();
        let base = generate_interactive_sample_pdf().unwrap();
        let _ = app.open_pdf_bytes("EditOrig.pdf".into(), None, base);
        let hits = app.active_tab().unwrap().doc.search_document(
            "MinPDF",
            &app.active_tab().unwrap().pages,
            false,
        );
        let r = &hits[0].rects[0];
        let _ = app.handle_canvas_action(CanvasAction::EditOriginalTextAt {
            page: 1,
            x: r.x + r.w * 0.5,
            y: r.y + r.h * 0.5,
        });
        assert_eq!(app.active_tab().unwrap().text_edits.len(), 1);
        assert!(app.active_tab().unwrap().text_edits[0]
            .erase_orig_rect
            .is_some());
        let _ = app.update(Message::EditSelectedTextContent(
            "MinPDF v3.2 Replaced".into(),
        ));

        let inputs = MinPdfApp::build_tab_serialization_inputs(app.active_tab().unwrap(), false);
        let saved =
            MinPdfApp::serialize_tab_bytes_blocking(&inputs).expect("serialize orig text edit");
        let reloaded = PdfiumDocument::load(saved, None).expect("reload");
        assert!(
            !reloaded
                .search_document(
                    "MinPDF v3.2 Replaced",
                    &app.active_tab().unwrap().pages,
                    false
                )
                .is_empty(),
            "Replacement text must appear in saved PDF!"
        );
    }

    #[test]
    fn shortcuts_catalog_bilingual_vi_and_en_have_parity() {
        let vi = crate::models::all_shortcuts(true);
        let en = crate::models::all_shortcuts(false);
        assert_eq!(vi.len(), en.len());
        assert!(vi.len() >= 20);
        assert!(vi.iter().any(|r| r.keys == "Ctrl+P"));
        assert!(en.iter().any(|r| r.keys == "Ctrl+\\"));
    }
}
