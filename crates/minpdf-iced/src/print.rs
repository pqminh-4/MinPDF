//! Native Windows GDI Printing Engine (`Ctrl+P`) using Win32 `PrintDlgW` + `StretchDIBits`.
//! Renders PDF pages through Google PDFium at up to 300 DPI, honoring page ranges,
//! auto-orientation (landscape vs portrait), and fit-to-printable-area scaling.

use crate::models::{PageDesc, PaperTheme};
use crate::pdfium::PdfiumDocument;

#[derive(Debug, Clone)]
pub struct PrintJobOptions {
    pub doc_title: String,
    pub page_numbers_1based: Vec<usize>,
    pub fit_to_page: bool,
    pub auto_rotate: bool,
    pub target_dpi: u32,
}

/// Computes destination rectangle `(dst_x, dst_y, dst_w, dst_h)` in printer device pixels
/// preserving exact aspect ratio while fitting within `(paper_w, paper_h)`.
pub fn compute_fit_rect(
    src_w: u32,
    src_h: u32,
    paper_w: i32,
    paper_h: i32,
    fit_to_page: bool,
) -> (i32, i32, i32, i32) {
    let pw = paper_w.max(1) as f64;
    let ph = paper_h.max(1) as f64;
    let sw = src_w.max(1) as f64;
    let sh = src_h.max(1) as f64;

    if !fit_to_page {
        let dw = sw.min(pw);
        let dh = sh.min(ph);
        let dx = ((pw - dw) * 0.5).max(0.0);
        let dy = ((ph - dh) * 0.5).max(0.0);
        return (
            dx.round() as i32,
            dy.round() as i32,
            dw.round() as i32,
            dh.round() as i32,
        );
    }

    let scale = (pw / sw).min(ph / sh);
    let dw = (sw * scale).round().max(1.0);
    let dh = (sh * scale).round().max(1.0);
    let dx = ((pw - dw) * 0.5).max(0.0).round();
    let dy = ((ph - dh) * 0.5).max(0.0).round();
    (dx as i32, dy as i32, dw as i32, dh as i32)
}

#[cfg(target_os = "windows")]
pub fn print_pdf_with_native_dialog(
    doc: &PdfiumDocument,
    pages: &[PageDesc],
    opts: &PrintJobOptions,
) -> Result<usize, String> {
    use std::ffi::c_void;
    use std::ptr;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        DeleteDC, GetDeviceCaps, SetStretchBltMode, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, DIB_RGB_COLORS, HALFTONE, HORZRES, LOGPIXELSX, SRCCOPY, VERTRES,
    };
    use windows::Win32::Storage::Xps::{EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
    use windows::Win32::UI::Controls::Dialogs::{
        PrintDlgW, PD_ALLPAGES, PD_NOSELECTION, PD_RETURNDC, PD_USEDEVMODECOPIESANDCOLLATE,
        PRINTDLGW,
    };

    let visible_pages: Vec<&PageDesc> = pages.iter().filter(|p| !p.deleted).collect();
    if visible_pages.is_empty() {
        return Err("Document has no printable pages".into());
    }
    let total_vis = visible_pages.len() as u16;

    let mut pd: PRINTDLGW = unsafe { std::mem::zeroed() };
    pd.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
    pd.Flags = PD_RETURNDC | PD_USEDEVMODECOPIESANDCOLLATE | PD_NOSELECTION | PD_ALLPAGES;
    pd.nFromPage = 1;
    pd.nToPage = total_vis;
    pd.nMinPage = 1;
    pd.nMaxPage = total_vis;
    pd.nCopies = 1;

    let ok = unsafe { PrintDlgW(&mut pd) };
    if !ok.as_bool() {
        return Ok(0); // User cancelled dialog cleanly
    }
    let hdc = pd.hDC;
    if hdc.is_invalid() {
        return Err("Windows Print dialog did not return a valid printer DC".into());
    }

    struct DcGuard(windows::Win32::Graphics::Gdi::HDC);
    impl Drop for DcGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
    let _guard = DcGuard(hdc);

    // Determine target page list: honor explicit PrintJobOptions range or PrintDlgW range
    let page_list: Vec<usize> = if !opts.page_numbers_1based.is_empty() {
        opts.page_numbers_1based
            .iter()
            .copied()
            .filter(|&p| p >= 1 && p <= visible_pages.len())
            .collect()
    } else {
        let start = (pd.nFromPage.max(1) as usize).min(visible_pages.len());
        let end = (pd.nToPage.max(pd.nFromPage) as usize).min(visible_pages.len());
        (start..=end).collect()
    };
    if page_list.is_empty() {
        return Err("No valid pages selected for printing".into());
    }

    let paper_w = unsafe { GetDeviceCaps(Some(hdc), HORZRES) }.max(1);
    let paper_h = unsafe { GetDeviceCaps(Some(hdc), VERTRES) }.max(1);
    let printer_dpi = unsafe { GetDeviceCaps(Some(hdc), LOGPIXELSX) }.clamp(96, 600) as u32;
    let render_dpi = opts.target_dpi.clamp(120, 300).min(printer_dpi);

    let title_w: Vec<u16> = opts
        .doc_title
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let doc_info = DOCINFOW {
        cbSize: std::mem::size_of::<DOCINFOW>() as i32,
        lpszDocName: PCWSTR(title_w.as_ptr()),
        lpszOutput: PCWSTR(ptr::null()),
        lpszDatatype: PCWSTR(ptr::null()),
        fwType: 0,
    };

    if unsafe { StartDocW(hdc, &doc_info) } <= 0 {
        return Err("Failed to start Windows print spooler job (StartDocW)".into());
    }

    let mut printed_count = 0usize;
    unsafe {
        SetStretchBltMode(hdc, HALFTONE);
    }

    for page_num in page_list {
        let Some(desc) = visible_pages.get(page_num - 1) else {
            continue;
        };
        if unsafe { StartPage(hdc) } <= 0 {
            unsafe {
                EndDoc(hdc);
            }
            return Err(format!("Printer rejected StartPage on page {page_num}"));
        }

        let mut rot = desc.rotation_delta.rem_euclid(360);
        let page_landscape = if rot == 90 || rot == 270 {
            desc.height_pt > desc.width_pt
        } else {
            desc.width_pt > desc.height_pt
        };
        let paper_landscape = paper_w > paper_h;
        if opts.auto_rotate && page_landscape != paper_landscape {
            rot = (rot + 90) % 360;
        }

        let (eff_w_pt, eff_h_pt) = if rot == 90 || rot == 270 {
            (desc.height_pt, desc.width_pt)
        } else {
            (desc.width_pt, desc.height_pt)
        };
        let px_w = ((eff_w_pt / 72.0) * render_dpi as f64)
            .round()
            .clamp(320.0, 4200.0) as u32;
        let px_h = ((eff_h_pt / 72.0) * render_dpi as f64)
            .round()
            .clamp(320.0, 4200.0) as u32;

        let (rw, rh, mut bgra) = if let Some(src_page) = desc.source_page {
            let (w, h, mut rgba) =
                doc.render_page_rgba(src_page - 1, px_w, px_h, rot, PaperTheme::Original)?;
            // Convert RGBA -> BGRA for Windows GDI BI_RGB top-down DIB
            for px in rgba.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            (w, h, rgba)
        } else {
            (px_w, px_h, vec![255u8; (px_w * px_h * 4) as usize])
        };

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: rw as i32,
                biHeight: -(rh as i32), // Top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: bgra.len() as u32,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: Default::default(),
        };

        let (dx, dy, dw, dh) = compute_fit_rect(rw, rh, paper_w, paper_h, opts.fit_to_page);
        let res = unsafe {
            StretchDIBits(
                hdc,
                dx,
                dy,
                dw,
                dh,
                0,
                0,
                rw as i32,
                rh as i32,
                Some(bgra.as_mut_ptr() as *const c_void),
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        };
        unsafe {
            EndPage(hdc);
        }
        if res <= 0 {
            unsafe {
                EndDoc(hdc);
            }
            return Err(format!("GDI StretchDIBits failed on page {page_num}"));
        }
        printed_count += 1;
    }

    unsafe {
        EndDoc(hdc);
    }
    Ok(printed_count)
}

#[cfg(not(target_os = "windows"))]
pub fn print_pdf_with_native_dialog(
    _doc: &PdfiumDocument,
    _pages: &[PageDesc],
    _opts: &PrintJobOptions,
) -> Result<usize, String> {
    Err("Native GDI printing is available on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_fit_rect_preserves_aspect_ratio_and_centers_on_paper() {
        // A4 portrait rendered onto wider paper
        let (dx, dy, dw, dh) = compute_fit_rect(1000, 1414, 2400, 2000, true);
        assert_eq!(dh, 2000);
        assert!((dw - 1414).abs() <= 2);
        assert!(dx > 0);
        assert_eq!(dy, 0);
    }
}
