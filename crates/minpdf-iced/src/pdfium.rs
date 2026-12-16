use crate::models::{BookmarkNode, NormRect, PageDesc, PaperTheme, SearchMatch};
use libloading::Library;
use std::ffi::{c_char, c_double, c_int, c_ulong, c_void, CString};
use std::path::PathBuf;
use std::ptr;
use std::sync::{Mutex, OnceLock};

const FPDF_BITMAP_BGRA: c_int = 4;
const FPDF_ANNOT: c_int = 0x01;
const FPDF_LCD_TEXT: c_int = 0x02;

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
    FPDFDest_GetDestPageIndex: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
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
                            FPDF_InitLibrary: *lib.get(b"FPDF_InitLibrary\0").map_err(|e| e.to_string())?,
                            FPDF_LoadMemDocument: *lib.get(b"FPDF_LoadMemDocument\0").map_err(|e| e.to_string())?,
                            FPDF_GetLastError: *lib.get(b"FPDF_GetLastError\0").map_err(|e| e.to_string())?,
                            FPDF_CloseDocument: *lib.get(b"FPDF_CloseDocument\0").map_err(|e| e.to_string())?,
                            FPDF_GetPageCount: *lib.get(b"FPDF_GetPageCount\0").map_err(|e| e.to_string())?,
                            FPDF_GetPageSizeByIndex: *lib.get(b"FPDF_GetPageSizeByIndex\0").map_err(|e| e.to_string())?,
                            FPDF_LoadPage: *lib.get(b"FPDF_LoadPage\0").map_err(|e| e.to_string())?,
                            FPDF_ClosePage: *lib.get(b"FPDF_ClosePage\0").map_err(|e| e.to_string())?,
                            FPDFBitmap_CreateEx: *lib.get(b"FPDFBitmap_CreateEx\0").map_err(|e| e.to_string())?,
                            FPDFBitmap_FillRect: *lib.get(b"FPDFBitmap_FillRect\0").map_err(|e| e.to_string())?,
                            FPDF_RenderPageBitmap: *lib.get(b"FPDF_RenderPageBitmap\0").map_err(|e| e.to_string())?,
                            FPDFBitmap_Destroy: *lib.get(b"FPDFBitmap_Destroy\0").map_err(|e| e.to_string())?,
                            FPDFText_LoadPage: *lib.get(b"FPDFText_LoadPage\0").map_err(|e| e.to_string())?,
                            FPDFText_ClosePage: *lib.get(b"FPDFText_ClosePage\0").map_err(|e| e.to_string())?,
                            FPDFText_CountChars: *lib.get(b"FPDFText_CountChars\0").map_err(|e| e.to_string())?,
                            FPDFText_GetText: *lib.get(b"FPDFText_GetText\0").map_err(|e| e.to_string())?,
                            FPDFText_CountRects: *lib.get(b"FPDFText_CountRects\0").map_err(|e| e.to_string())?,
                            FPDFText_GetRect: *lib.get(b"FPDFText_GetRect\0").map_err(|e| e.to_string())?,
                            FPDFText_GetCharIndexAtPos: *lib.get(b"FPDFText_GetCharIndexAtPos\0").map_err(|e| e.to_string())?,
                            FPDF_DeviceToPage: *lib.get(b"FPDF_DeviceToPage\0").map_err(|e| e.to_string())?,
                            FPDF_PageToDevice: *lib.get(b"FPDF_PageToDevice\0").map_err(|e| e.to_string())?,
                            FPDFBookmark_GetFirstChild: *lib.get(b"FPDFBookmark_GetFirstChild\0").map_err(|e| e.to_string())?,
                            FPDFBookmark_GetNextSibling: *lib.get(b"FPDFBookmark_GetNextSibling\0").map_err(|e| e.to_string())?,
                            FPDFBookmark_GetTitle: *lib.get(b"FPDFBookmark_GetTitle\0").map_err(|e| e.to_string())?,
                            FPDFBookmark_GetDest: *lib.get(b"FPDFBookmark_GetDest\0").map_err(|e| e.to_string())?,
                            FPDFDest_GetDestPageIndex: *lib.get(b"FPDFDest_GetDestPageIndex\0").map_err(|e| e.to_string())?,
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
        let lock = api()?;
        let g = lock.lock().map_err(|_| "PDFium mutex poisoned".to_string())?;

        let boxed = bytes.into_boxed_slice();
        let pwd_c = password.and_then(|p| CString::new(p).ok());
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
        let ok = unsafe { (g.FPDF_GetPageSizeByIndex)(self.doc, zero_idx as c_int, &mut w, &mut h) };
        if ok != 0 {
            (w.max(20.0), h.max(20.0))
        } else {
            (595.28, 841.89)
        }
    }

    /// Renders a PDF page directly into RGBA8888 bytes ready for `iced::widget::image::Handle::from_rgba`,
    /// applying optional hue-preserving Smart Dark Paper transform (Obsidian / Sepia / Slate).
    pub fn render_page_rgba(
        &self,
        zero_idx: usize,
        width: u32,
        height: u32,
        rotation_delta_deg: i32,
        paper_theme: PaperTheme,
    ) -> Result<Vec<u8>, String> {
        let w = width.clamp(16, 3600) as c_int;
        let h = height.clamp(16, 3600) as c_int;
        let rot = (((rotation_delta_deg % 360) + 360) % 360) / 90;
        let mut buf = vec![255u8; (w as usize) * (h as usize) * 4];

        {
            let lock = api()?;
            let g = lock.lock().map_err(|_| "PDFium mutex poisoned".to_string())?;
            let page = unsafe { (g.FPDF_LoadPage)(self.doc, zero_idx as c_int) };
            if page.is_null() {
                return Err(format!("Failed to load page {}", zero_idx + 1));
            }
            let bmp = unsafe {
                (g.FPDFBitmap_CreateEx)(w, h, FPDF_BITMAP_BGRA, buf.as_mut_ptr() as *mut c_void, w * 4)
            };
            if !bmp.is_null() {
                unsafe {
                    (g.FPDFBitmap_FillRect)(bmp, 0, 0, w, h, 0xFFFF_FFFF);
                    (g.FPDF_RenderPageBitmap)(bmp, page, 0, 0, w, h, rot, FPDF_ANNOT | FPDF_LCD_TEXT);
                    (g.FPDFBitmap_Destroy)(bmp);
                }
            }
            unsafe { (g.FPDF_ClosePage)(page) };
        }

        // Convert BGRA -> RGBA and apply hue-preserving Smart Dark Paper matrix in ONE cache-friendly pass!
        bgra_to_rgba_with_paper_theme(&mut buf, paper_theme);
        Ok(buf)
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
                let written = unsafe { (g.FPDFText_GetText)(text_page, 0, count, utf16.as_mut_ptr()) };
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
        let rot = (((rotation_delta_deg % 360) + 360) % 360) / 90;
        let (mut px1, mut py1, mut px2, mut py2) = (0.0, 0.0, 0.0, 0.0);
        unsafe {
            (g.FPDF_DeviceToPage)(
                page, 0, 0, DEV, DEV, rot,
                (start[0].clamp(0.0, 1.0) * DEV as f32) as c_int,
                (start[1].clamp(0.0, 1.0) * DEV as f32) as c_int,
                &mut px1, &mut py1,
            );
            (g.FPDF_DeviceToPage)(
                page, 0, 0, DEV, DEV, rot,
                (end[0].clamp(0.0, 1.0) * DEV as f32) as c_int,
                (end[1].clamp(0.0, 1.0) * DEV as f32) as c_int,
                &mut px2, &mut py2,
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
                text = String::from_utf16_lossy(&utf16[..(written as usize - 1)]).trim().to_string();
            }
            let r_count = unsafe { (g.FPDFText_CountRects)(text_page, lo, len) };
            for r in 0..r_count {
                let (mut l, mut t, mut right, mut b) = (0.0, 0.0, 0.0, 0.0);
                if unsafe { (g.FPDFText_GetRect)(text_page, r, &mut l, &mut t, &mut right, &mut b) } != 0 {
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

    pub fn search_document(
        &self,
        query: &str,
        pages: &[PageDesc],
        case_sensitive: bool,
    ) -> Vec<SearchMatch> {
        let q = query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let q_cmp = if case_sensitive {
            q.to_string()
        } else {
            q.to_lowercase()
        };

        let mut matches = Vec::new();
        let Ok(lock) = api() else {
            return matches;
        };
        let Ok(g) = lock.lock() else {
            return matches;
        };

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
                    let written = unsafe { (g.FPDFText_GetText)(text_page, 0, count, utf16.as_mut_ptr()) };
                    if written > 1 {
                        let page_text = String::from_utf16_lossy(&utf16[..(written as usize - 1)]);
                        let hay = if case_sensitive {
                            page_text.clone()
                        } else {
                            page_text.to_lowercase()
                        };
                        let rot = (((desc.rotation_delta % 360) + 360) % 360) / 90;
                        let mut search_from = 0usize;
                        while let Some(rel_pos) = hay[search_from..].find(&q_cmp) {
                            let byte_pos = search_from + rel_pos;
                            let char_start = hay[..byte_pos].chars().count() as c_int;
                            let char_len = q_cmp.chars().count() as c_int;
                            let r_count = unsafe { (g.FPDFText_CountRects)(text_page, char_start, char_len) };
                            let mut rects = Vec::new();
                            for r in 0..r_count {
                                let (mut l, mut t, mut right, mut b) = (0.0, 0.0, 0.0, 0.0);
                                if unsafe { (g.FPDFText_GetRect)(text_page, r, &mut l, &mut t, &mut right, &mut b) } != 0 {
                                    if let Some(nr) = page_rect_to_norm(&g, page, rot, l, t, right, b) {
                                        rects.push(nr);
                                    }
                                }
                            }
                            let snippet = make_snippet(&page_text, byte_pos, q_cmp.len());
                            matches.push(SearchMatch {
                                page_number: vis_idx + 1,
                                snippet,
                                rects,
                            });
                            search_from = byte_pos + q_cmp.len().max(1);
                            if matches.len() >= 150 {
                                break;
                            }
                        }
                    }
                }
                unsafe { (g.FPDFText_ClosePage)(text_page) };
            }
            unsafe { (g.FPDF_ClosePage)(page) };
            if matches.len() >= 150 {
                break;
            }
        }
        matches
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
    while !cur.is_null() {
        let needed = unsafe { (g.FPDFBookmark_GetTitle)(cur, ptr::null_mut(), 0) } as usize;
        let mut title = String::new();
        if needed >= 2 {
            let mut raw = vec![0u8; needed];
            unsafe { (g.FPDFBookmark_GetTitle)(cur, raw.as_mut_ptr() as *mut c_void, needed as c_ulong) };
            let u16s: Vec<u16> = raw
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            title = String::from_utf16_lossy(&u16s).trim_end_matches('\0').trim().to_string();
        }
        let mut page_number = 1usize;
        let dest = unsafe { (g.FPDFBookmark_GetDest)(doc, cur) };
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

fn make_snippet(text: &str, byte_pos: usize, match_len: usize) -> String {
    let start_char = text[..byte_pos].chars().count().saturating_sub(24);
    let total_chars = text.chars().count();
    let end_char = (text[..byte_pos].chars().count() + match_len + 36).min(total_chars);
    let s: String = text.chars().skip(start_char).take(end_char - start_char).collect();
    s.replace(['\r', '\n'], " ").trim().to_string()
}

/// Converts PDFium's BGRA8888 output to RGBA8888 while optionally applying a perceptually
/// calibrated 180° hue-preserving luminance inversion for Smart Dark Paper (Demo 1 Obsidian!).
pub fn bgra_to_rgba_with_paper_theme(buf: &mut [u8], theme: PaperTheme) {
    match theme {
        PaperTheme::Original => {
            for px in buf.chunks_exact_mut(4) {
                px.swap(0, 2);
            }
        }
        PaperTheme::Sepia => {
            for px in buf.chunks_exact_mut(4) {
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
            for px in buf.chunks_exact_mut(4) {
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
        assert!(text.contains("MINPDF-2026-VN-0891"), "extracted page 1 text: {text}");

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

        let rgba = doc
            .render_page_rgba(0, 300, 424, 0, PaperTheme::Obsidian)
            .expect("render obsidian page");
        assert_eq!(rgba.len(), 300 * 424 * 4);
    }
}
