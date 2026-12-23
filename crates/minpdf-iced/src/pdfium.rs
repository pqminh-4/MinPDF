use crate::models::{BookmarkNode, NormRect, PageDesc, PaperTheme, SearchMatch, TextEditItem};
use libloading::Library;
use regex::RegexBuilder;
use std::collections::HashMap;
use std::ffi::{c_char, c_double, c_int, c_ulong, c_void, CString};
use std::path::PathBuf;
use std::ptr;
use std::sync::{Mutex, OnceLock};

const FPDF_BITMAP_BGRA: c_int = 4;
const FPDF_ANNOT: c_int = 0x01;
const FPDF_LCD_TEXT: c_int = 0x02;
const PDFACTION_GOTO: c_ulong = 1;
const PDFACTION_URI: c_ulong = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfLinkTarget {
    Uri(String),
    Page(usize),
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
}

#[derive(Debug, Clone)]
pub struct SampledTextBlock {
    pub text: String,
    pub rect: NormRect,
    pub bg_color_hex: String,
    pub ink_color_hex: String,
    pub approx_font_size: f32,
}

#[allow(non_snake_case)]
struct PdfiumApi {
    _lib: Library,
    FPDF_InitLibrary: unsafe extern "C" fn(),
    FPDF_LoadMemDocument: unsafe extern "C" fn(*const c_void, c_int, *const c_char) -> *mut c_void,
    FPDF_GetLastError: unsafe extern "C" fn() -> c_ulong,
    FPDF_CloseDocument: unsafe extern "C" fn(*mut c_void),
    FPDF_GetPageCount: unsafe extern "C" fn(*mut c_void) -> c_int,
    FPDF_GetPageSizeByIndex:
        unsafe extern "C" fn(*mut c_void, c_int, *mut c_double, *mut c_double) -> c_int,
    FPDF_LoadPage: unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void,
    FPDF_ClosePage: unsafe extern "C" fn(*mut c_void),
    FPDFBitmap_CreateEx:
        unsafe extern "C" fn(c_int, c_int, c_int, *mut c_void, c_int) -> *mut c_void,
    FPDFBitmap_FillRect: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int, c_ulong),
    FPDF_RenderPageBitmap:
        unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int, c_int, c_int, c_int, c_int),
    FPDFBitmap_Destroy: unsafe extern "C" fn(*mut c_void),
    FPDFText_LoadPage: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    FPDFText_ClosePage: unsafe extern "C" fn(*mut c_void),
    FPDFText_CountChars: unsafe extern "C" fn(*mut c_void) -> c_int,
    FPDFText_GetText: unsafe extern "C" fn(*mut c_void, c_int, c_int, *mut u16) -> c_int,
    FPDFText_CountRects: unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int,
    FPDFText_GetRect: unsafe extern "C" fn(
        *mut c_void,
        c_int,
        *mut c_double,
        *mut c_double,
        *mut c_double,
        *mut c_double,
    ) -> c_int,
    FPDFText_GetCharIndexAtPos:
        unsafe extern "C" fn(*mut c_void, c_double, c_double, c_double, c_double) -> c_int,
    FPDF_DeviceToPage: unsafe extern "C" fn(
        *mut c_void,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        *mut c_double,
        *mut c_double,
    ),
    FPDF_PageToDevice: unsafe extern "C" fn(
        *mut c_void,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        c_double,
        c_double,
        *mut c_int,
        *mut c_int,
    ),
    FPDFBookmark_GetFirstChild: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void,
    FPDFBookmark_GetNextSibling: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void,
    FPDFBookmark_GetTitle: unsafe extern "C" fn(*mut c_void, *mut c_void, c_ulong) -> c_ulong,
    FPDFBookmark_GetDest: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void,
    FPDFBookmark_GetAction: Option<unsafe extern "C" fn(*mut c_void) -> *mut c_void>,
    FPDFAction_GetDest: Option<unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void>,
    FPDFDest_GetDestPageIndex: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
    FPDFLink_GetLinkAtPoint:
        Option<unsafe extern "C" fn(*mut c_void, c_double, c_double) -> *mut c_void>,
    FPDFLink_GetDest: Option<unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void>,
    FPDFLink_GetAction: Option<unsafe extern "C" fn(*mut c_void) -> *mut c_void>,
    FPDFAction_GetType: Option<unsafe extern "C" fn(*mut c_void) -> c_ulong>,
    FPDFAction_GetURIPath:
        Option<unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, c_ulong) -> c_ulong>,
}

// PDFium calls are serialized behind GLOBAL_LOCK
unsafe impl Send for PdfiumApi {}
unsafe impl Sync for PdfiumApi {}

static GLOBAL_API: OnceLock<Result<Mutex<PdfiumApi>, String>> = OnceLock::new();

fn api() -> Result<&'static Mutex<PdfiumApi>, String> {
    GLOBAL_API
        .get_or_init(|| unsafe {
            let candidates = find_pdfium_candidates();
            let mut last_err = String::from("pdfium.dll not found");
            for path in candidates {
                if !path.is_file() {
                    continue;
                }
                match Library::new(&path) {
                    Ok(lib) => {
                        let api = PdfiumApi {
                            FPDF_InitLibrary: *lib
                                .get(b"FPDF_InitLibrary\0")
                                .map_err(|e| e.to_string())?,
                            FPDF_LoadMemDocument: *lib
                                .get(b"FPDF_LoadMemDocument\0")
                                .map_err(|e| e.to_string())?,
                            FPDF_GetLastError: *lib
                                .get(b"FPDF_GetLastError\0")
                                .map_err(|e| e.to_string())?,
                            FPDF_CloseDocument: *lib
                                .get(b"FPDF_CloseDocument\0")
                                .map_err(|e| e.to_string())?,
                            FPDF_GetPageCount: *lib
                                .get(b"FPDF_GetPageCount\0")
                                .map_err(|e| e.to_string())?,
                            FPDF_GetPageSizeByIndex: *lib
                                .get(b"FPDF_GetPageSizeByIndex\0")
                                .map_err(|e| e.to_string())?,
                            FPDF_LoadPage: *lib
                                .get(b"FPDF_LoadPage\0")
                                .map_err(|e| e.to_string())?,
                            FPDF_ClosePage: *lib
                                .get(b"FPDF_ClosePage\0")
                                .map_err(|e| e.to_string())?,
                            FPDFBitmap_CreateEx: *lib
                                .get(b"FPDFBitmap_CreateEx\0")
                                .map_err(|e| e.to_string())?,
                            FPDFBitmap_FillRect: *lib
                                .get(b"FPDFBitmap_FillRect\0")
                                .map_err(|e| e.to_string())?,
                            FPDF_RenderPageBitmap: *lib
                                .get(b"FPDF_RenderPageBitmap\0")
                                .map_err(|e| e.to_string())?,
                            FPDFBitmap_Destroy: *lib
                                .get(b"FPDFBitmap_Destroy\0")
                                .map_err(|e| e.to_string())?,
                            FPDFText_LoadPage: *lib
                                .get(b"FPDFText_LoadPage\0")
                                .map_err(|e| e.to_string())?,
                            FPDFText_ClosePage: *lib
                                .get(b"FPDFText_ClosePage\0")
                                .map_err(|e| e.to_string())?,
                            FPDFText_CountChars: *lib
                                .get(b"FPDFText_CountChars\0")
                                .map_err(|e| e.to_string())?,
                            FPDFText_GetText: *lib
                                .get(b"FPDFText_GetText\0")
                                .map_err(|e| e.to_string())?,
                            FPDFText_CountRects: *lib
                                .get(b"FPDFText_CountRects\0")
                                .map_err(|e| e.to_string())?,
                            FPDFText_GetRect: *lib
                                .get(b"FPDFText_GetRect\0")
                                .map_err(|e| e.to_string())?,
                            FPDFText_GetCharIndexAtPos: *lib
                                .get(b"FPDFText_GetCharIndexAtPos\0")
                                .map_err(|e| e.to_string())?,
                            FPDF_DeviceToPage: *lib
                                .get(b"FPDF_DeviceToPage\0")
                                .map_err(|e| e.to_string())?,
                            FPDF_PageToDevice: *lib
                                .get(b"FPDF_PageToDevice\0")
                                .map_err(|e| e.to_string())?,
                            FPDFBookmark_GetFirstChild: *lib
                                .get(b"FPDFBookmark_GetFirstChild\0")
                                .map_err(|e| e.to_string())?,
                            FPDFBookmark_GetNextSibling: *lib
                                .get(b"FPDFBookmark_GetNextSibling\0")
                                .map_err(|e| e.to_string())?,
                            FPDFBookmark_GetTitle: *lib
                                .get(b"FPDFBookmark_GetTitle\0")
                                .map_err(|e| e.to_string())?,
                            FPDFBookmark_GetDest: *lib
                                .get(b"FPDFBookmark_GetDest\0")
                                .map_err(|e| e.to_string())?,
                            FPDFBookmark_GetAction: lib
                                .get(b"FPDFBookmark_GetAction\0")
                                .ok()
                                .map(|s| *s),
                            FPDFAction_GetDest: lib.get(b"FPDFAction_GetDest\0").ok().map(|s| *s),
                            FPDFDest_GetDestPageIndex: *lib
                                .get(b"FPDFDest_GetDestPageIndex\0")
                                .map_err(|e| e.to_string())?,
                            FPDFLink_GetLinkAtPoint: lib
                                .get(b"FPDFLink_GetLinkAtPoint\0")
                                .ok()
                                .map(|s| *s),
                            FPDFLink_GetDest: lib.get(b"FPDFLink_GetDest\0").ok().map(|s| *s),
                            FPDFLink_GetAction: lib.get(b"FPDFLink_GetAction\0").ok().map(|s| *s),
                            FPDFAction_GetType: lib.get(b"FPDFAction_GetType\0").ok().map(|s| *s),
                            FPDFAction_GetURIPath: lib
                                .get(b"FPDFAction_GetURIPath\0")
                                .ok()
                                .map(|s| *s),
                            _lib: lib,
                        };
                        (api.FPDF_InitLibrary)();
                        return Ok(Mutex::new(api));
                    }
                    Err(e) => last_err = format!("Failed loading {}: {e}", path.display()),
                }
            }
            Err(last_err)
        })
        .as_ref()
        .map_err(|e| e.clone())
}

fn find_pdfium_candidates() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            list.push(dir.join("pdfium.dll"));
            if let Some(up1) = dir.parent() {
                list.push(up1.join("pdfium.dll"));
            }
        }
    }
    list.push(PathBuf::from("pdfium.dll"));
    list.push(PathBuf::from("crates/vendor/win-x64/pdfium.dll"));
    list.push(PathBuf::from("../vendor/win-x64/pdfium.dll"));
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        let m = PathBuf::from(manifest);
        list.push(m.join("../vendor/win-x64/pdfium.dll"));
    }
    list
}

/// Safe RAII handle over an open Google PDFium document in memory.
pub struct PdfiumDocument {
    // Kept pinned on the heap so PDFium's pointer remains valid for the lifetime of `_doc`.
    _raw_bytes: Box<[u8]>,
    doc: *mut c_void,
    pub page_count: usize,
}

unsafe impl Send for PdfiumDocument {}
unsafe impl Sync for PdfiumDocument {}

impl Drop for PdfiumDocument {
    fn drop(&mut self) {
        if !self.doc.is_null() {
            if let Ok(lock) = api() {
                if let Ok(g) = lock.lock() {
                    unsafe { (g.FPDF_CloseDocument)(self.doc) };
                }
            }
            self.doc = ptr::null_mut();
        }
    }
}

impl PdfiumDocument {
    pub fn raw_bytes(&self) -> &[u8] {
        &self._raw_bytes
    }

    pub fn load(bytes: Vec<u8>, password: Option<&str>) -> Result<Self, String> {
        if bytes.len() > c_int::MAX as usize {
            return Err("PDF file exceeds 2 GiB PDFium in-memory buffer limit".to_string());
        }
        let pwd_c = match password {
            Some(p) => Some(
                CString::new(p)
                    .map_err(|_| "Password cannot contain embedded NUL bytes".to_string())?,
            ),
            None => None,
        };
        let lock = api()?;
        let g = lock
            .lock()
            .map_err(|_| "PDFium mutex poisoned".to_string())?;

        let boxed = bytes.into_boxed_slice();
        let pwd_ptr = pwd_c.as_ref().map(|c| c.as_ptr()).unwrap_or(ptr::null());

        let doc = unsafe {
            (g.FPDF_LoadMemDocument)(
                boxed.as_ptr() as *const c_void,
                boxed.len() as c_int,
                pwd_ptr,
            )
        };
        if doc.is_null() {
            let err = unsafe { (g.FPDF_GetLastError)() };
            if err == 4 {
                return Err("PASSWORD_REQUIRED".to_string());
            }
            return Err(format!("PDFium error code {err}"));
        }

        let count = unsafe { (g.FPDF_GetPageCount)(doc) }.max(0) as usize;
        Ok(Self {
            _raw_bytes: boxed,
            doc,
            page_count: count,
        })
    }

    pub fn page_size_pt(&self, zero_idx: usize) -> (f64, f64) {
        let Ok(lock) = api() else {
            return (595.28, 841.89);
        };
        let Ok(g) = lock.lock() else {
            return (595.28, 841.89);
        };
        let mut w: c_double = 595.28;
        let mut h: c_double = 841.89;
        let ok =
            unsafe { (g.FPDF_GetPageSizeByIndex)(self.doc, zero_idx as c_int, &mut w, &mut h) };
        if ok != 0 {
            (w.max(20.0), h.max(20.0))
        } else {
            (595.28, 841.89)
        }
    }

    /// Renders a PDF page directly into RGBA8888 bytes ready for `iced::widget::image::Handle::from_rgba`,
    /// returning the actual clamped `(width, height, rgba)` dimensions so callers never hit stride mismatches.
    pub fn render_page_rgba(
        &self,
        zero_idx: usize,
        width: u32,
        height: u32,
        rotation_delta_deg: i32,
        paper_theme: PaperTheme,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let w = width.clamp(16, 3600) as c_int;
        let h = height.clamp(16, 3600) as c_int;
        let rot = rotation_delta_deg.rem_euclid(360) / 90;
        let mut buf = vec![255u8; (w as usize) * (h as usize) * 4];

        {
            let lock = api()?;
            let g = lock
                .lock()
                .map_err(|_| "PDFium mutex poisoned".to_string())?;
            let page = unsafe { (g.FPDF_LoadPage)(self.doc, zero_idx as c_int) };
            if page.is_null() {
                return Err(format!("Failed to load page {}", zero_idx + 1));
            }
            let bmp = unsafe {
                (g.FPDFBitmap_CreateEx)(
                    w,
                    h,
                    FPDF_BITMAP_BGRA,
                    buf.as_mut_ptr() as *mut c_void,
                    w * 4,
                )
            };
            if bmp.is_null() {
                unsafe { (g.FPDF_ClosePage)(page) };
                return Err(format!(
                    "PDFium failed to allocate {}x{} bitmap for page {}",
                    w,
                    h,
                    zero_idx + 1
                ));
            }
            unsafe {
                (g.FPDFBitmap_FillRect)(bmp, 0, 0, w, h, 0xFFFF_FFFF);
                (g.FPDF_RenderPageBitmap)(bmp, page, 0, 0, w, h, rot, FPDF_ANNOT | FPDF_LCD_TEXT);
                (g.FPDFBitmap_Destroy)(bmp);
                (g.FPDF_ClosePage)(page);
            }
        }

        // Convert BGRA -> RGBA and apply hue-preserving Smart Dark Paper matrix in ONE cache-friendly pass!
        bgra_to_rgba_with_paper_theme(&mut buf, paper_theme);
        Ok((w as u32, h as u32, buf))
    }

    #[allow(dead_code)]
    pub fn extract_page_text(&self, zero_idx: usize) -> String {
        let Ok(lock) = api() else {
            return String::new();
        };
        let Ok(g) = lock.lock() else {
            return String::new();
        };
        let page = unsafe { (g.FPDF_LoadPage)(self.doc, zero_idx as c_int) };
        if page.is_null() {
            return String::new();
        }
        let text_page = unsafe { (g.FPDFText_LoadPage)(page) };
        let mut out = String::new();
        if !text_page.is_null() {
            let count = unsafe { (g.FPDFText_CountChars)(text_page) };
            if count > 0 {
                let mut utf16 = vec![0u16; (count as usize) + 1];
                let written =
                    unsafe { (g.FPDFText_GetText)(text_page, 0, count, utf16.as_mut_ptr()) };
                if written > 1 {
                    out = String::from_utf16_lossy(&utf16[..(written as usize - 1)]);
                }
            }
            unsafe { (g.FPDFText_ClosePage)(text_page) };
        }
        unsafe { (g.FPDF_ClosePage)(page) };
        out
    }

    pub fn select_text_by_norm(
        &self,
        zero_idx: usize,
        rotation_delta_deg: i32,
        start: [f32; 2],
        end: [f32; 2],
    ) -> (String, Vec<NormRect>) {
        let Ok(lock) = api() else {
            return (String::new(), Vec::new());
        };
        let Ok(g) = lock.lock() else {
            return (String::new(), Vec::new());
        };
        let page = unsafe { (g.FPDF_LoadPage)(self.doc, zero_idx as c_int) };
        if page.is_null() {
            return (String::new(), Vec::new());
        }
        let text_page = unsafe { (g.FPDFText_LoadPage)(page) };
        if text_page.is_null() {
            unsafe { (g.FPDF_ClosePage)(page) };
            return (String::new(), Vec::new());
        }

        const DEV: c_int = 1000;
        let rot = rotation_delta_deg.rem_euclid(360) / 90;
        let (mut px1, mut py1, mut px2, mut py2) = (0.0, 0.0, 0.0, 0.0);
        unsafe {
            (g.FPDF_DeviceToPage)(
                page,
                0,
                0,
                DEV,
                DEV,
                rot,
                (start[0].clamp(0.0, 1.0) * DEV as f32) as c_int,
                (start[1].clamp(0.0, 1.0) * DEV as f32) as c_int,
                &mut px1,
                &mut py1,
            );
            (g.FPDF_DeviceToPage)(
                page,
                0,
                0,
                DEV,
                DEV,
                rot,
                (end[0].clamp(0.0, 1.0) * DEV as f32) as c_int,
                (end[1].clamp(0.0, 1.0) * DEV as f32) as c_int,
                &mut px2,
                &mut py2,
            );
        }

        let i1 = unsafe { (g.FPDFText_GetCharIndexAtPos)(text_page, px1, py1, 18.0, 18.0) };
        let i2 = unsafe { (g.FPDFText_GetCharIndexAtPos)(text_page, px2, py2, 18.0, 18.0) };

        let mut text = String::new();
        let mut rects = Vec::new();
        if i1 >= 0 && i2 >= 0 {
            let lo = i1.min(i2);
            let hi = i1.max(i2);
            let len = hi - lo + 1;
            let mut utf16 = vec![0u16; (len as usize) + 1];
            let written = unsafe { (g.FPDFText_GetText)(text_page, lo, len, utf16.as_mut_ptr()) };
            if written > 1 {
                text = String::from_utf16_lossy(&utf16[..(written as usize - 1)])
                    .trim()
                    .to_string();
            }
            let r_count = unsafe { (g.FPDFText_CountRects)(text_page, lo, len) };
            for r in 0..r_count {
                let (mut l, mut t, mut right, mut b) = (0.0, 0.0, 0.0, 0.0);
                if unsafe { (g.FPDFText_GetRect)(text_page, r, &mut l, &mut t, &mut right, &mut b) }
                    != 0
                {
                    if let Some(nr) = page_rect_to_norm(&g, page, rot, l, t, right, b) {
                        rects.push(nr);
                    }
                }
            }
        }

        unsafe {
            (g.FPDFText_ClosePage)(text_page);
            (g.FPDF_ClosePage)(page);
        }
        (text, rects)
    }

    #[cfg(test)]
    pub fn search_document(
        &self,
        query: &str,
        pages: &[PageDesc],
        case_sensitive: bool,
    ) -> Vec<SearchMatch> {
        self.search_document_advanced(
            query,
            pages,
            SearchOptions {
                case_sensitive,
                whole_word: false,
                use_regex: false,
            },
            None,
            &[],
        )
        .unwrap_or_default()
    }

    /// Full-featured document search supporting Case-Sensitive, Whole-Word, and Regex queries
    /// across native PDF text, cached WinRT OCR text, and user `TextEditItem` overlays (up to 2,000 hits).
    pub fn search_document_advanced(
        &self,
        query: &str,
        pages: &[PageDesc],
        opts: SearchOptions,
        ocr_pages: Option<&HashMap<usize, String>>,
        text_edits: &[TextEditItem],
    ) -> Result<Vec<SearchMatch>, String> {
        const MAX_MATCHES: usize = 2000;
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }

        let compiled_re = if opts.use_regex || opts.whole_word {
            let pat = if opts.use_regex {
                q.to_string()
            } else {
                format!(r"\b{}\b", regex::escape(q))
            };
            Some(
                RegexBuilder::new(&pat)
                    .case_insensitive(!opts.case_sensitive)
                    .build()
                    .map_err(|e| format!("Invalid regex pattern: {e}"))?,
            )
        } else {
            None
        };

        let q_cmp = if opts.case_sensitive {
            q.to_string()
        } else {
            q.to_lowercase()
        };

        let mut matches = Vec::new();
        let lock = api()?;
        let g = lock
            .lock()
            .map_err(|_| "PDFium mutex poisoned".to_string())?;

        for (vis_idx, desc) in pages.iter().filter(|p| !p.deleted).enumerate() {
            let page_num = vis_idx + 1;
            let mut page_had_pdf_text = false;
            if let Some(src_page) = desc.source_page {
                let page = unsafe { (g.FPDF_LoadPage)(self.doc, (src_page - 1) as c_int) };
                if !page.is_null() {
                    let text_page = unsafe { (g.FPDFText_LoadPage)(page) };
                    if !text_page.is_null() {
                        let count = unsafe { (g.FPDFText_CountChars)(text_page) };
                        if count > 0 {
                            let mut utf16 = vec![0u16; (count as usize) + 1];
                            let written = unsafe {
                                (g.FPDFText_GetText)(text_page, 0, count, utf16.as_mut_ptr())
                            };
                            if written > 1 {
                                page_had_pdf_text = true;
                                let raw_u16 = &utf16[..(written as usize - 1)];
                                let page_text = String::from_utf16_lossy(raw_u16);
                                let use_case = opts.case_sensitive || compiled_re.is_some();
                                let (hay, char_map) = build_folded_index(&page_text, use_case);
                                let orig_chars: Vec<char> = page_text.chars().collect();
                                let rot = desc.rotation_delta.rem_euclid(360) / 90;

                                let spans: Vec<(usize, usize)> = if let Some(ref re) = compiled_re {
                                    re.find_iter(&hay)
                                        .take(MAX_MATCHES.saturating_sub(matches.len()))
                                        .map(|m| (m.start(), m.end()))
                                        .collect()
                                } else {
                                    let mut v = Vec::new();
                                    let mut search_from = 0usize;
                                    while search_from < hay.len()
                                        && matches.len() + v.len() < MAX_MATCHES
                                    {
                                        let Some(rel_pos) = hay[search_from..].find(&q_cmp) else {
                                            break;
                                        };
                                        let byte_pos = search_from + rel_pos;
                                        let byte_end = byte_pos + q_cmp.len();
                                        v.push((byte_pos, byte_end));
                                        search_from = byte_end.max(byte_pos + 1);
                                    }
                                    v
                                };

                                for (byte_pos, byte_end) in spans {
                                    if byte_end <= byte_pos {
                                        continue;
                                    }
                                    let (orig_start, orig_end, u16_start, u16_len) =
                                        map_folded_span(&char_map, byte_pos, byte_end);
                                    let r_count = unsafe {
                                        (g.FPDFText_CountRects)(
                                            text_page,
                                            u16_start as c_int,
                                            u16_len as c_int,
                                        )
                                    };
                                    let mut rects = Vec::new();
                                    for r in 0..r_count {
                                        let (mut l, mut t, mut right, mut b) = (0.0, 0.0, 0.0, 0.0);
                                        if unsafe {
                                            (g.FPDFText_GetRect)(
                                                text_page, r, &mut l, &mut t, &mut right, &mut b,
                                            )
                                        } != 0
                                        {
                                            if let Some(nr) =
                                                page_rect_to_norm(&g, page, rot, l, t, right, b)
                                            {
                                                rects.push(nr);
                                            }
                                        }
                                    }
                                    let snippet =
                                        make_snippet_chars(&orig_chars, orig_start, orig_end);
                                    matches.push(SearchMatch {
                                        page_number: page_num,
                                        snippet,
                                        rects,
                                    });
                                    if matches.len() >= MAX_MATCHES {
                                        break;
                                    }
                                }
                            }
                        }
                        unsafe { (g.FPDFText_ClosePage)(text_page) };
                    }
                    unsafe { (g.FPDF_ClosePage)(page) };
                }
            }

            // Also search cached WinRT OCR text on pages without native text (or scanned pages)
            if matches.len() < MAX_MATCHES && !page_had_pdf_text {
                if let Some(ocr_txt) = ocr_pages.and_then(|m| m.get(&page_num)) {
                    let hay = if opts.case_sensitive || compiled_re.is_some() {
                        ocr_txt.clone()
                    } else {
                        ocr_txt.to_lowercase()
                    };
                    let found = if let Some(ref re) = compiled_re {
                        re.find(&hay).map(|m| m.as_str().to_string())
                    } else {
                        hay.find(&q_cmp).map(|_| q.to_string())
                    };
                    if let Some(hit) = found {
                        matches.push(SearchMatch {
                            page_number: page_num,
                            snippet: format!("[OCR] {hit}"),
                            rects: Vec::new(),
                        });
                    }
                }
            }

            // Also search user-added TextEditItem overlays on this page!
            for te in text_edits.iter().filter(|t| t.page_number == page_num) {
                if matches.len() >= MAX_MATCHES {
                    break;
                }
                let matched = if let Some(ref re) = compiled_re {
                    re.is_match(&te.text)
                } else if opts.case_sensitive {
                    te.text.contains(&q_cmp)
                } else {
                    te.text.to_lowercase().contains(&q_cmp)
                };
                if matched {
                    matches.push(SearchMatch {
                        page_number: page_num,
                        snippet: format!("[TextEdit] {}", te.text.trim()),
                        rects: vec![te.rect.clone()],
                    });
                }
            }

            if matches.len() >= MAX_MATCHES {
                break;
            }
        }
        Ok(matches)
    }

    /// Resolves a clickable PDF hyperlink or internal GoTo destination at normalized visual `(norm_x, norm_y)`.
    pub fn resolve_link_at_point(
        &self,
        desc: &PageDesc,
        norm_x: f32,
        norm_y: f32,
    ) -> Option<PdfLinkTarget> {
        let src_page = desc.source_page?;
        let lock = api().ok()?;
        let g = lock.lock().ok()?;
        let get_link = g.FPDFLink_GetLinkAtPoint?;
        let page = unsafe { (g.FPDF_LoadPage)(self.doc, (src_page - 1) as c_int) };
        if page.is_null() {
            return None;
        }
        let rot = desc.rotation_delta.rem_euclid(360) / 90;
        const DEV: c_int = 1000;
        let (mut px, mut py) = (0.0, 0.0);
        unsafe {
            (g.FPDF_DeviceToPage)(
                page,
                0,
                0,
                DEV,
                DEV,
                rot,
                (norm_x.clamp(0.0, 1.0) * DEV as f32) as c_int,
                (norm_y.clamp(0.0, 1.0) * DEV as f32) as c_int,
                &mut px,
                &mut py,
            );
        }

        let mut target = None;
        let link = unsafe { get_link(page, px, py) };
        if !link.is_null() {
            // 1. Direct Dest (internal page jump)
            if let Some(get_dest) = g.FPDFLink_GetDest {
                let dest = unsafe { get_dest(self.doc, link) };
                if !dest.is_null() {
                    let idx = unsafe { (g.FPDFDest_GetDestPageIndex)(self.doc, dest) };
                    if idx >= 0 {
                        target = Some(PdfLinkTarget::Page((idx as usize) + 1));
                    }
                }
            }
            // 2. Action (URI or GoTo)
            if target.is_none() {
                if let Some(get_action) = g.FPDFLink_GetAction {
                    let action = unsafe { get_action(link) };
                    if !action.is_null() {
                        let atype = g
                            .FPDFAction_GetType
                            .map(|f| unsafe { f(action) })
                            .unwrap_or(0);
                        if atype == PDFACTION_URI {
                            if let Some(get_uri) = g.FPDFAction_GetURIPath {
                                let len = unsafe { get_uri(self.doc, action, ptr::null_mut(), 0) }
                                    as usize;
                                if len > 1 && len <= 4096 {
                                    let mut buf = vec![0u8; len];
                                    unsafe {
                                        get_uri(
                                            self.doc,
                                            action,
                                            buf.as_mut_ptr() as *mut c_void,
                                            len as c_ulong,
                                        );
                                    }
                                    let uri = String::from_utf8_lossy(&buf)
                                        .trim_end_matches('\0')
                                        .trim()
                                        .to_string();
                                    if uri.starts_with("https://")
                                        || uri.starts_with("http://")
                                        || uri.starts_with("mailto:")
                                    {
                                        target = Some(PdfLinkTarget::Uri(uri));
                                    }
                                }
                            }
                        } else if atype == PDFACTION_GOTO {
                            if let Some(action_dest) = g.FPDFAction_GetDest {
                                let dest = unsafe { action_dest(self.doc, action) };
                                if !dest.is_null() {
                                    let idx =
                                        unsafe { (g.FPDFDest_GetDestPageIndex)(self.doc, dest) };
                                    if idx >= 0 {
                                        target = Some(PdfLinkTarget::Page((idx as usize) + 1));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        unsafe { (g.FPDF_ClosePage)(page) };
        target
    }

    /// Extracts plain text for all visible pages (falling back to cached WinRT OCR text on scanned pages).
    pub fn extract_all_pages_text(
        &self,
        pages: &[PageDesc],
        ocr_cache: &HashMap<usize, String>,
    ) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        let Ok(lock) = api() else {
            return out;
        };
        let Ok(g) = lock.lock() else {
            return out;
        };
        for (vis_idx, desc) in pages.iter().filter(|p| !p.deleted).enumerate() {
            let page_num = vis_idx + 1;
            let mut txt = String::new();
            if let Some(src_page) = desc.source_page {
                let page = unsafe { (g.FPDF_LoadPage)(self.doc, (src_page - 1) as c_int) };
                if !page.is_null() {
                    let tp = unsafe { (g.FPDFText_LoadPage)(page) };
                    if !tp.is_null() {
                        let count = unsafe { (g.FPDFText_CountChars)(tp) };
                        if count > 0 {
                            let mut utf16 = vec![0u16; (count as usize) + 1];
                            let written =
                                unsafe { (g.FPDFText_GetText)(tp, 0, count, utf16.as_mut_ptr()) };
                            if written > 1 {
                                txt = String::from_utf16_lossy(&utf16[..(written as usize - 1)]);
                            }
                        }
                        unsafe { (g.FPDFText_ClosePage)(tp) };
                    }
                    unsafe { (g.FPDF_ClosePage)(page) };
                }
            }
            if txt.trim().is_empty() {
                if let Some(ocr) = ocr_cache.get(&page_num) {
                    txt = ocr.clone();
                }
            }
            out.push((page_num, txt));
        }
        out
    }

    /// Detects the original PDF text line under `(norm_x, norm_y)` and samples its exact
    /// paper background color + ink color from the PDFium bitmap for seamless True Original Text Editing!
    pub fn sample_text_block_at(
        &self,
        desc: &PageDesc,
        norm_x: f32,
        norm_y: f32,
    ) -> Option<SampledTextBlock> {
        let src_page = desc.source_page?;
        let (text, rect) = {
            let lock = api().ok()?;
            let g = lock.lock().ok()?;
            let page = unsafe { (g.FPDF_LoadPage)(self.doc, (src_page - 1) as c_int) };
            if page.is_null() {
                return None;
            }
            let tp = unsafe { (g.FPDFText_LoadPage)(page) };
            if tp.is_null() {
                unsafe { (g.FPDF_ClosePage)(page) };
                return None;
            }
            let rot = desc.rotation_delta.rem_euclid(360) / 90;
            const DEV: c_int = 1000;
            let (mut px, mut py) = (0.0, 0.0);
            unsafe {
                (g.FPDF_DeviceToPage)(
                    page,
                    0,
                    0,
                    DEV,
                    DEV,
                    rot,
                    (norm_x.clamp(0.0, 1.0) * DEV as f32) as c_int,
                    (norm_y.clamp(0.0, 1.0) * DEV as f32) as c_int,
                    &mut px,
                    &mut py,
                );
            }
            let hit_idx = unsafe { (g.FPDFText_GetCharIndexAtPos)(tp, px, py, 14.0, 14.0) };
            let total = unsafe { (g.FPDFText_CountChars)(tp) };
            let mut result = None;
            if hit_idx >= 0 && total > 0 {
                let mut utf16 = vec![0u16; (total as usize) + 1];
                let written = unsafe { (g.FPDFText_GetText)(tp, 0, total, utf16.as_mut_ptr()) };
                if written > 1 {
                    let units = &utf16[..(written as usize - 1)];
                    let hi = (hit_idx as usize).min(units.len().saturating_sub(1));
                    // Expand to full line bounded by \r / \n
                    let mut start = hi;
                    while start > 0
                        && units[start - 1] != b'\n' as u16
                        && units[start - 1] != b'\r' as u16
                    {
                        start -= 1;
                    }
                    let mut end = hi + 1;
                    while end < units.len()
                        && units[end] != b'\n' as u16
                        && units[end] != b'\r' as u16
                    {
                        end += 1;
                    }
                    let line_txt = String::from_utf16_lossy(&units[start..end])
                        .trim()
                        .to_string();
                    if !line_txt.is_empty() {
                        let rc = unsafe {
                            (g.FPDFText_CountRects)(tp, start as c_int, (end - start) as c_int)
                        };
                        let mut union: Option<NormRect> = None;
                        for r in 0..rc {
                            let (mut l, mut t, mut right, mut b) = (0.0, 0.0, 0.0, 0.0);
                            if unsafe {
                                (g.FPDFText_GetRect)(tp, r, &mut l, &mut t, &mut right, &mut b)
                            } != 0
                            {
                                if let Some(nr) = page_rect_to_norm(&g, page, rot, l, t, right, b) {
                                    union = Some(match union {
                                        None => nr,
                                        Some(u) => {
                                            let nx0 = u.x.min(nr.x);
                                            let ny0 = u.y.min(nr.y);
                                            let nx1 = (u.x + u.w).max(nr.x + nr.w);
                                            let ny1 = (u.y + u.h).max(nr.y + nr.h);
                                            NormRect {
                                                x: nx0,
                                                y: ny0,
                                                w: nx1 - nx0,
                                                h: ny1 - ny0,
                                            }
                                        }
                                    });
                                }
                            }
                        }
                        if let Some(u) = union {
                            result = Some((line_txt, u));
                        }
                    }
                }
            }
            unsafe {
                (g.FPDFText_ClosePage)(tp);
                (g.FPDF_ClosePage)(page);
            }
            result?
        };

        // Sample background & ink color from a lightweight rendered bitmap of this page
        let rot = desc.rotation_delta.rem_euclid(360);
        let (bg_hex, ink_hex) = if let Ok((w, h, rgba)) =
            self.render_page_rgba(src_page - 1, 600, 848, rot, PaperTheme::Original)
        {
            sample_bg_and_ink_colors(&rgba, w, h, &rect)
        } else {
            ("#FFFFFF".to_string(), "#111827".to_string())
        };

        let approx_font_size = ((rect.h as f64) * desc.height_pt * 0.84).clamp(8.5, 42.0) as f32;
        Some(SampledTextBlock {
            text,
            rect,
            bg_color_hex: bg_hex,
            ink_color_hex: ink_hex,
            approx_font_size,
        })
    }

    /// Scans every visible PDF page for sensitive PII (Email, Vietnamese phone, 12-digit CCCD,
    /// Luhn-verified credit cards, and optional custom regex) returning `(page_num, label, NormRect)`.
    pub fn scan_document_pii(
        &self,
        pages: &[PageDesc],
        custom_regex: Option<&str>,
    ) -> Result<Vec<(usize, String, NormRect)>, String> {
        let mut results = Vec::new();
        let lock = api()?;
        let g = lock
            .lock()
            .map_err(|_| "PDFium mutex poisoned".to_string())?;

        for (vis_idx, desc) in pages.iter().filter(|p| !p.deleted).enumerate() {
            let Some(src_page) = desc.source_page else {
                continue;
            };
            let page = unsafe { (g.FPDF_LoadPage)(self.doc, (src_page - 1) as c_int) };
            if page.is_null() {
                continue;
            }
            let text_page = unsafe { (g.FPDFText_LoadPage)(page) };
            if !text_page.is_null() {
                let count = unsafe { (g.FPDFText_CountChars)(text_page) };
                if count > 0 {
                    let mut utf16 = vec![0u16; (count as usize) + 1];
                    let written =
                        unsafe { (g.FPDFText_GetText)(text_page, 0, count, utf16.as_mut_ptr()) };
                    if written > 1 {
                        let units = &utf16[..(written as usize - 1)];
                        let page_text = String::from_utf16_lossy(units);
                        let (exact_str, byte_to_utf16) = build_folded_index(&page_text, true);
                        let pii_hits =
                            minpdf_core::redaction::scan_text_for_pii(&exact_str, custom_regex)?;
                        let rot = desc.rotation_delta.rem_euclid(360) / 90;
                        if !byte_to_utf16.is_empty() {
                            for hit in pii_hits {
                                let (_c_start, _c_end, utf16_start, utf16_len) =
                                    map_folded_span(&byte_to_utf16, hit.byte_start, hit.byte_end);
                                let r_count = unsafe {
                                    (g.FPDFText_CountRects)(
                                        text_page,
                                        utf16_start as c_int,
                                        utf16_len as c_int,
                                    )
                                };
                                for r in 0..r_count {
                                    let (mut l, mut t, mut right, mut b) = (0.0, 0.0, 0.0, 0.0);
                                    if unsafe {
                                        (g.FPDFText_GetRect)(
                                            text_page, r, &mut l, &mut t, &mut right, &mut b,
                                        )
                                    } != 0
                                    {
                                        if let Some(nr) =
                                            page_rect_to_norm(&g, page, rot, l, t, right, b)
                                        {
                                            let label = format!("[{}]", hit.category);
                                            results.push((vis_idx + 1, label, nr));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                unsafe { (g.FPDFText_ClosePage)(text_page) };
            }
            unsafe { (g.FPDF_ClosePage)(page) };
        }
        Ok(results)
    }

    pub fn read_bookmarks(&self) -> Vec<BookmarkNode> {
        let mut out = Vec::new();
        let Ok(lock) = api() else {
            return out;
        };
        let Ok(g) = lock.lock() else {
            return out;
        };
        traverse_bookmarks(&g, self.doc, ptr::null_mut(), 0, &mut out);
        out
    }
}

fn traverse_bookmarks(
    g: &PdfiumApi,
    doc: *mut c_void,
    parent: *mut c_void,
    depth: usize,
    acc: &mut Vec<BookmarkNode>,
) {
    if depth > 6 || acc.len() >= 250 {
        return;
    }
    let mut cur = unsafe { (g.FPDFBookmark_GetFirstChild)(doc, parent) };
    while !cur.is_null() && acc.len() < 250 {
        let needed = unsafe { (g.FPDFBookmark_GetTitle)(cur, ptr::null_mut(), 0) } as usize;
        let mut title = String::new();
        if needed >= 2 {
            let mut raw = vec![0u8; needed];
            unsafe {
                (g.FPDFBookmark_GetTitle)(cur, raw.as_mut_ptr() as *mut c_void, needed as c_ulong)
            };
            let u16s: Vec<u16> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            title = String::from_utf16_lossy(&u16s)
                .trim_end_matches('\0')
                .trim()
                .to_string();
        }
        let mut page_number = 1usize;
        let mut dest = unsafe { (g.FPDFBookmark_GetDest)(doc, cur) };
        if dest.is_null() {
            if let (Some(get_action), Some(action_get_dest)) =
                (g.FPDFBookmark_GetAction, g.FPDFAction_GetDest)
            {
                let action = unsafe { get_action(cur) };
                if !action.is_null() {
                    dest = unsafe { action_get_dest(doc, action) };
                }
            }
        }
        if !dest.is_null() {
            let idx = unsafe { (g.FPDFDest_GetDestPageIndex)(doc, dest) };
            if idx >= 0 {
                page_number = (idx as usize) + 1;
            }
        }
        if !title.is_empty() {
            acc.push(BookmarkNode {
                title,
                page_number,
                depth,
            });
        }
        traverse_bookmarks(g, doc, cur, depth + 1, acc);
        cur = unsafe { (g.FPDFBookmark_GetNextSibling)(doc, cur) };
    }
}

fn page_rect_to_norm(
    g: &PdfiumApi,
    page: *mut c_void,
    rot: c_int,
    l: f64,
    t: f64,
    r: f64,
    b: f64,
) -> Option<NormRect> {
    const DEV: c_int = 1000;
    let (mut dx1, mut dy1, mut dx2, mut dy2) = (0, 0, 0, 0);
    unsafe {
        (g.FPDF_PageToDevice)(page, 0, 0, DEV, DEV, rot, l, t, &mut dx1, &mut dy1);
        (g.FPDF_PageToDevice)(page, 0, 0, DEV, DEV, rot, r, b, &mut dx2, &mut dy2);
    }
    let x1 = (dx1.min(dx2) as f32 / DEV as f32).clamp(0.0, 1.0);
    let y1 = (dy1.min(dy2) as f32 / DEV as f32).clamp(0.0, 1.0);
    let x2 = (dx1.max(dx2) as f32 / DEV as f32).clamp(0.0, 1.0);
    let y2 = (dy1.max(dy2) as f32 / DEV as f32).clamp(0.0, 1.0);
    if x2 - x1 > 0.002 && y2 - y1 > 0.002 {
        Some(NormRect {
            x: x1,
            y: y1,
            w: x2 - x1,
            h: y2 - y1,
        })
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy)]
struct FoldedCharEntry {
    folded_byte_start: usize,
    orig_char_idx: usize,
    u16_start: usize,
    u16_len: usize,
}

fn build_folded_index(text: &str, case_sensitive: bool) -> (String, Vec<FoldedCharEntry>) {
    let mut folded = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.chars().count());
    let mut u16_pos = 0usize;
    for (orig_char_idx, ch) in text.chars().enumerate() {
        let folded_byte_start = folded.len();
        let u16_len = ch.len_utf16();
        if case_sensitive {
            folded.push(ch);
        } else {
            for lc in ch.to_lowercase() {
                folded.push(lc);
            }
        }
        map.push(FoldedCharEntry {
            folded_byte_start,
            orig_char_idx,
            u16_start: u16_pos,
            u16_len,
        });
        u16_pos += u16_len;
    }
    (folded, map)
}

fn map_folded_span(
    map: &[FoldedCharEntry],
    byte_start: usize,
    byte_end: usize,
) -> (usize, usize, usize, usize) {
    if map.is_empty() {
        return (0, 0, 0, 1);
    }
    let start_idx = match map.binary_search_by_key(&byte_start, |e| e.folded_byte_start) {
        Ok(i) => i,
        Err(i) => i.saturating_sub(1),
    };
    let end_idx = match map.binary_search_by_key(&byte_end, |e| e.folded_byte_start) {
        Ok(i) => i.max(start_idx + 1).min(map.len()),
        Err(i) => i.max(start_idx + 1).min(map.len()),
    };
    let first = map[start_idx];
    let last = map[end_idx - 1];
    let u16_start = first.u16_start;
    let u16_end = last.u16_start + last.u16_len;
    (
        first.orig_char_idx,
        last.orig_char_idx + 1,
        u16_start,
        u16_end.saturating_sub(u16_start).max(1),
    )
}

fn sample_bg_and_ink_colors(rgba: &[u8], w: u32, h: u32, rect: &NormRect) -> (String, String) {
    let x0 = ((rect.x * w as f32).floor().max(0.0) as u32).min(w.saturating_sub(1));
    let y0 = ((rect.y * h as f32).floor().max(0.0) as u32).min(h.saturating_sub(1));
    let x1 = (((rect.x + rect.w) * w as f32).ceil().max(1.0) as u32).min(w.saturating_sub(1));
    let y1 = (((rect.y + rect.h) * h as f32).ceil().max(1.0) as u32).min(h.saturating_sub(1));

    let pixel_at = |x: u32, y: u32| -> [u8; 3] {
        let idx = ((y * w + x) as usize) * 4;
        if idx + 2 < rgba.len() {
            [rgba[idx], rgba[idx + 1], rgba[idx + 2]]
        } else {
            [255, 255, 255]
        }
    };

    // Background from the 4 corners just outside/on border of the text rect
    let corners = [
        pixel_at(x0.saturating_sub(2), y0.saturating_sub(2)),
        pixel_at((x1 + 2).min(w - 1), y0.saturating_sub(2)),
        pixel_at(x0.saturating_sub(2), (y1 + 2).min(h - 1)),
        pixel_at((x1 + 2).min(w - 1), (y1 + 2).min(h - 1)),
    ];
    let bg_r = (corners.iter().map(|c| c[0] as u32).sum::<u32>() / 4) as u8;
    let bg_g = (corners.iter().map(|c| c[1] as u32).sum::<u32>() / 4) as u8;
    let bg_b = (corners.iter().map(|c| c[2] as u32).sum::<u32>() / 4) as u8;

    // Ink = pixel inside rect with maximum Euclidean color distance from background
    let mut best_dist: i32 = -1;
    let mut ink = [17u8, 24, 39];
    let step_x = ((x1.saturating_sub(x0)) / 32).max(1);
    let step_y = ((y1.saturating_sub(y0)) / 12).max(1);
    let mut py = y0;
    while py <= y1 {
        let mut px = x0;
        while px <= x1 {
            let c = pixel_at(px, py);
            let dr = c[0] as i32 - bg_r as i32;
            let dg = c[1] as i32 - bg_g as i32;
            let db = c[2] as i32 - bg_b as i32;
            let d = dr * dr + dg * dg + db * db;
            if d > best_dist {
                best_dist = d;
                ink = c;
            }
            px += step_x;
        }
        py += step_y;
    }

    (
        format!("#{bg_r:02X}{bg_g:02X}{bg_b:02X}"),
        format!("#{:02X}{:02X}{:02X}", ink[0], ink[1], ink[2]),
    )
}

fn make_snippet_chars(orig_chars: &[char], match_start: usize, match_end: usize) -> String {
    let start_char = match_start.saturating_sub(24);
    let end_char = (match_end + 36).min(orig_chars.len());
    let s: String = orig_chars[start_char..end_char].iter().collect();
    s.replace(['\r', '\n'], " ").trim().to_string()
}

/// Converts PDFium's BGRA8888 output to RGBA8888 while optionally applying a perceptually
/// calibrated 180° hue-preserving luminance inversion for Smart Dark Paper (Demo 1 Obsidian!).
pub fn bgra_to_rgba_with_paper_theme(buf: &mut [u8], theme: PaperTheme) {
    match theme {
        PaperTheme::Original => {
            for px in buf.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        PaperTheme::Sepia => {
            for px in buf.as_chunks_mut::<4>().0 {
                let (b, g, r) = (px[0] as f32, px[1] as f32, px[2] as f32);
                px[0] = (0.96 * r + 0.02 * g).clamp(0.0, 255.0) as u8;
                px[1] = (0.01 * r + 0.93 * g).clamp(0.0, 255.0) as u8;
                px[2] = (0.85 * b).clamp(0.0, 255.0) as u8;
            }
        }
        PaperTheme::Obsidian | PaperTheme::Slate => {
            // Exact hue-preserving luminance inversion mapped to VisionOS Obsidian #0F1626..#E8EFFC
            let (scale, off_r, off_g, off_b) = if matches!(theme, PaperTheme::Obsidian) {
                (0.84_f32, 0.059_f32, 0.086_f32, 0.149_f32) // #0F1626
            } else {
                (0.78_f32, 0.095_f32, 0.130_f32, 0.192_f32) // #182131
            };
            let br = off_r + scale;
            let bg = off_g + scale;
            let bb = off_b + scale;
            for px in buf.as_chunks_mut::<4>().0 {
                let b = px[0] as f32 / 255.0;
                let g = px[1] as f32 / 255.0;
                let r = px[2] as f32 / 255.0;
                let nr = br - scale * (-0.574 * r + 1.430 * g + 0.144 * b);
                let ng = bg - scale * (0.426 * r + 0.430 * g + 0.144 * b);
                let nb = bb - scale * (0.426 * r + 1.430 * g - 0.856 * b);
                px[0] = (nr.clamp(0.0, 1.0) * 255.0) as u8;
                px[1] = (ng.clamp(0.0, 1.0) * 255.0) as u8;
                px[2] = (nb.clamp(0.0, 1.0) * 255.0) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use minpdf_core::sample_pdf::generate_interactive_sample_pdf;

    #[test]
    fn pdfium_loads_pure_rust_vietnamese_sample_and_searches() {
        let bytes = generate_interactive_sample_pdf().expect("sample pdf");
        let doc = PdfiumDocument::load(bytes, None).expect("pdfium load sample");
        assert_eq!(doc.page_count, 3);

        let text = doc.extract_page_text(0);
        assert!(
            text.contains("MINPDF-2026-VN-0891"),
            "extracted page 1 text: {text}"
        );

        let pages: Vec<PageDesc> = (1..=doc.page_count)
            .map(|i| PageDesc {
                source_page: Some(i),
                rotation_delta: 0,
                width_pt: 595.28,
                height_pt: 841.89,
                deleted: false,
                crop_margins: None,
            })
            .collect();
        let hits = doc.search_document("MINPDF-2026-VN-0891", &pages, false);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_number, 1);
        assert!(!hits[0].rects.is_empty());

        let (rw, rh, rgba) = doc
            .render_page_rgba(0, 300, 424, 0, PaperTheme::Obsidian)
            .expect("render obsidian page");
        assert_eq!((rw, rh), (300, 424));
        assert_eq!(rgba.len(), 300 * 424 * 4);
    }

    #[test]
    fn folded_search_index_handles_unicode_case_expansion_and_surrogates_without_panic() {
        // Turkish capital I with dot (\u{0130}) expands from 2 UTF-8 bytes to 3 bytes on to_lowercase(),
        // and emoji (\u{1F680}) occupies 2 UTF-16 code units in PDFium.
        let sample = "A\u{0130}B \u{1F680} Tiếng Việt MINPDF";
        let (hay, map) = build_folded_index(sample, false);
        let q = "minpdf";
        let byte_pos = hay.find(q).expect("match found");
        let (c0, c1, u16_start, u16_len) = map_folded_span(&map, byte_pos, byte_pos + q.len());
        let chars: Vec<char> = sample.chars().collect();
        let matched: String = chars[c0..c1].iter().collect();
        assert_eq!(matched, "MINPDF");
        // Verify u16_start accounts for surrogate pair (+2 for rocket emoji)
        let prefix_u16: usize = chars[..c0].iter().map(|c| c.len_utf16()).sum();
        assert_eq!(u16_start, prefix_u16);
        assert_eq!(u16_len, 6);
        let snip = make_snippet_chars(&chars, c0, c1);
        assert!(snip.contains("MINPDF"));
    }

    #[test]
    fn load_rejects_nul_byte_in_password() {
        let bytes = generate_interactive_sample_pdf().expect("sample pdf");
        let err = PdfiumDocument::load(bytes, Some("bad\0pwd"))
            .err()
            .expect("must reject NUL in password");
        assert!(err.contains("NUL"));
    }
}
