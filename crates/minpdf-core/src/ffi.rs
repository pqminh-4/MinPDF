use crate::io::save_pdf_atomic_internal;
use crate::optimize::compress_pdf_buffer;
use crate::security::{
    read_metadata_internal, scrub_metadata_internal, update_metadata_internal, PdfMetadataDto,
};
use crate::structure::{
    apply_edits_and_overlays, extract_pages_buffer, merge_pdf_buffers, DocumentEditPlan,
};
use crate::unpack_binary_buffers;
use std::path::Path;
use std::slice;

/// C-ABI result buffer returned by every `minpdf_*` FFI entry point.
/// Caller MUST release memory by calling `minpdf_free_buffer(buf)`.
#[repr(C)]
pub struct FfiBuffer {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
    pub err_ptr: *mut u8,
    pub err_len: usize,
    pub err_cap: usize,
}

impl FfiBuffer {
    fn ok(mut data: Vec<u8>) -> Self {
        let ptr = data.as_mut_ptr();
        let len = data.len();
        let cap = data.capacity();
        std::mem::forget(data);
        Self {
            ptr,
            len,
            cap,
            err_ptr: std::ptr::null_mut(),
            err_len: 0,
            err_cap: 0,
        }
    }

    fn err(msg: impl Into<String>) -> Self {
        let mut bytes = msg.into().into_bytes();
        let err_ptr = bytes.as_mut_ptr();
        let err_len = bytes.len();
        let err_cap = bytes.capacity();
        std::mem::forget(bytes);
        Self {
            ptr: std::ptr::null_mut(),
            len: 0,
            cap: 0,
            err_ptr,
            err_len,
            err_cap,
        }
    }
}

unsafe fn slice_from_raw<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[no_mangle]
pub extern "C" fn minpdf_free_buffer(buf: FfiBuffer) {
    unsafe {
        if !buf.ptr.is_null() && buf.cap > 0 {
            let _ = Vec::from_raw_parts(buf.ptr, buf.len, buf.cap);
        }
        if !buf.err_ptr.is_null() && buf.err_cap > 0 {
            let _ = Vec::from_raw_parts(buf.err_ptr, buf.err_len, buf.err_cap);
        }
    }
}

#[no_mangle]
pub extern "C" fn minpdf_core_version() -> FfiBuffer {
    FfiBuffer::ok(env!("CARGO_PKG_VERSION").as_bytes().to_vec())
}

#[no_mangle]
pub extern "C" fn minpdf_merge_pdfs(packed_ptr: *const u8, packed_len: usize) -> FfiBuffer {
    let raw = unsafe { slice_from_raw(packed_ptr, packed_len) };
    match unpack_binary_buffers(raw).and_then(|bufs| merge_pdf_buffers(&bufs)) {
        Ok(out) => FfiBuffer::ok(out),
        Err(e) => FfiBuffer::err(e),
    }
}

#[no_mangle]
pub extern "C" fn minpdf_extract_pages(
    pdf_ptr: *const u8,
    pdf_len: usize,
    pages_json_ptr: *const u8,
    pages_json_len: usize,
) -> FfiBuffer {
    let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len) };
    let pages_json = unsafe { slice_from_raw(pages_json_ptr, pages_json_len) };
    let parsed: Result<Vec<u32>, String> =
        serde_json::from_slice(pages_json).map_err(|e| format!("Invalid pages JSON: {e}"));
    match parsed.and_then(|pages| extract_pages_buffer(pdf, &pages)) {
        Ok(out) => FfiBuffer::ok(out),
        Err(e) => FfiBuffer::err(e),
    }
}

#[no_mangle]
pub extern "C" fn minpdf_compress_pdf(
    pdf_ptr: *const u8,
    pdf_len: usize,
    preset_ptr: *const u8,
    preset_len: usize,
) -> FfiBuffer {
    let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len) };
    let preset_bytes = unsafe { slice_from_raw(preset_ptr, preset_len) };
    let preset = std::str::from_utf8(preset_bytes).unwrap_or("balanced");
    match compress_pdf_buffer(pdf, preset) {
        Ok(out) => FfiBuffer::ok(out),
        Err(e) => FfiBuffer::err(e),
    }
}

#[no_mangle]
pub extern "C" fn minpdf_read_metadata(pdf_ptr: *const u8, pdf_len: usize) -> FfiBuffer {
    let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len) };
    match read_metadata_internal(pdf)
        .and_then(|meta| serde_json::to_vec(&meta).map_err(|e| format!("Serialize error: {e}")))
    {
        Ok(json) => FfiBuffer::ok(json),
        Err(e) => FfiBuffer::err(e),
    }
}

#[no_mangle]
pub extern "C" fn minpdf_update_metadata(
    pdf_ptr: *const u8,
    pdf_len: usize,
    meta_json_ptr: *const u8,
    meta_json_len: usize,
) -> FfiBuffer {
    let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len) };
    let meta_json = unsafe { slice_from_raw(meta_json_ptr, meta_json_len) };
    let parsed: Result<PdfMetadataDto, String> =
        serde_json::from_slice(meta_json).map_err(|e| format!("Invalid metadata JSON: {e}"));
    match parsed.and_then(|meta| update_metadata_internal(pdf, &meta)) {
        Ok(out) => FfiBuffer::ok(out),
        Err(e) => FfiBuffer::err(e),
    }
}

#[no_mangle]
pub extern "C" fn minpdf_scrub_metadata(pdf_ptr: *const u8, pdf_len: usize) -> FfiBuffer {
    let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len) };
    match scrub_metadata_internal(pdf) {
        Ok(out) => FfiBuffer::ok(out),
        Err(e) => FfiBuffer::err(e),
    }
}

#[no_mangle]
pub extern "C" fn minpdf_apply_edits_and_overlays(
    pdf_ptr: *const u8,
    pdf_len: usize,
    plan_json_ptr: *const u8,
    plan_json_len: usize,
    overlays_packed_ptr: *const u8,
    overlays_packed_len: usize,
) -> FfiBuffer {
    let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len) };
    let plan_json = unsafe { slice_from_raw(plan_json_ptr, plan_json_len) };
    let overlays_raw = unsafe { slice_from_raw(overlays_packed_ptr, overlays_packed_len) };

    let plan: Result<DocumentEditPlan, String> =
        serde_json::from_slice(plan_json).map_err(|e| format!("Invalid edit plan JSON: {e}"));
    let overlays = if overlays_raw.is_empty() {
        Ok(Vec::new())
    } else {
        unpack_binary_buffers(overlays_raw)
    };

    match plan.and_then(|p| overlays.and_then(|ov| apply_edits_and_overlays(pdf, &p, &ov))) {
        Ok(out) => FfiBuffer::ok(out),
        Err(e) => FfiBuffer::err(e),
    }
}

#[no_mangle]
pub extern "C" fn minpdf_save_atomic(
    path_ptr: *const u8,
    path_len: usize,
    pdf_ptr: *const u8,
    pdf_len: usize,
) -> FfiBuffer {
    let path_bytes = unsafe { slice_from_raw(path_ptr, path_len) };
    let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len) };
    let path_str = match std::str::from_utf8(path_bytes) {
        Ok(s) => s,
        Err(e) => return FfiBuffer::err(format!("Invalid UTF-8 path: {e}")),
    };
    match save_pdf_atomic_internal(Path::new(path_str), pdf) {
        Ok(n) => FfiBuffer::ok(n.to_string().into_bytes()),
        Err(e) => FfiBuffer::err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_binary_buffers;
    use crate::structure::{build_test_pdf, PagePlanItem};
    use lopdf::Document;

    #[test]
    fn test_ffi_merge_compress_metadata_and_overlays() {
        let pdf_a = build_test_pdf(&["Page One Original"]);
        let pdf_b = build_test_pdf(&["Page Two Original"]);

        // 1. Merge via FFI
        let packed = pack_binary_buffers(&[pdf_a.clone(), pdf_b.clone()]);
        let merged_buf = minpdf_merge_pdfs(packed.as_ptr(), packed.len());
        assert!(merged_buf.err_ptr.is_null(), "merge should succeed");
        let merged = unsafe { slice::from_raw_parts(merged_buf.ptr, merged_buf.len).to_vec() };
        minpdf_free_buffer(merged_buf);

        let merged_doc = Document::load_mem(&merged).unwrap();
        assert_eq!(merged_doc.get_pages().len(), 2);

        // 2. Metadata Unicode roundtrip via FFI
        let meta_json = serde_json::to_vec(&PdfMetadataDto {
            title: "Hợp đồng MinPDF Native".into(),
            author: "MinPDF Studio".into(),
            subject: "Avalonia Skia GPU".into(),
            keywords: "pdf, native".into(),
            creator: "MinPDF".into(),
            producer: "minpdf-core".into(),
        })
        .unwrap();
        let upd_buf = minpdf_update_metadata(
            merged.as_ptr(),
            merged.len(),
            meta_json.as_ptr(),
            meta_json.len(),
        );
        assert!(upd_buf.err_ptr.is_null());
        let with_meta = unsafe { slice::from_raw_parts(upd_buf.ptr, upd_buf.len).to_vec() };
        minpdf_free_buffer(upd_buf);

        let read_buf = minpdf_read_metadata(with_meta.as_ptr(), with_meta.len());
        assert!(read_buf.err_ptr.is_null());
        let read_json = unsafe { slice::from_raw_parts(read_buf.ptr, read_buf.len).to_vec() };
        minpdf_free_buffer(read_buf);
        let parsed_meta: PdfMetadataDto = serde_json::from_slice(&read_json).unwrap();
        assert_eq!(parsed_meta.title, "Hợp đồng MinPDF Native");

        // 3. Reorder + insert blank + rotate + stamp Form XObject overlay
        let overlay_pdf = build_test_pdf(&["Vector Overlay Text"]);
        let packed_ov = pack_binary_buffers(&[overlay_pdf]);
        let plan = DocumentEditPlan {
            pages: vec![
                PagePlanItem {
                    source_page: Some(2),
                    rotation_delta: 90,
                    width_pt: 595.28,
                    height_pt: 841.89,
                    crop_margins: None,
                    overlay_index: Some(0),
                },
                PagePlanItem {
                    source_page: None,
                    rotation_delta: 0,
                    width_pt: 595.28,
                    height_pt: 841.89,
                    crop_margins: None,
                    overlay_index: None,
                },
                PagePlanItem {
                    source_page: Some(1),
                    rotation_delta: 0,
                    width_pt: 595.28,
                    height_pt: 841.89,
                    crop_margins: Some([0.05, 0.05, 0.05, 0.05]),
                    overlay_index: None,
                },
            ],
        };
        let plan_json = serde_json::to_vec(&plan).unwrap();
        let edited_buf = minpdf_apply_edits_and_overlays(
            with_meta.as_ptr(),
            with_meta.len(),
            plan_json.as_ptr(),
            plan_json.len(),
            packed_ov.as_ptr(),
            packed_ov.len(),
        );
        assert!(edited_buf.err_ptr.is_null(), "apply edits + overlay should succeed");
        let edited = unsafe { slice::from_raw_parts(edited_buf.ptr, edited_buf.len).to_vec() };
        minpdf_free_buffer(edited_buf);

        let final_doc = Document::load_mem(&edited).unwrap();
        assert_eq!(final_doc.get_pages().len(), 3);
        let p1_id = *final_doc.get_pages().get(&1).unwrap();
        let p1_dict = final_doc.get_object(p1_id).unwrap().as_dict().unwrap();
        assert_eq!(p1_dict.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
        let res = p1_dict.get(b"Resources").unwrap().as_dict().unwrap();
        let xobj = res.get(b"XObject").unwrap().as_dict().unwrap();
        assert!(xobj.has(b"MinOv0"), "Overlay Form XObject must be registered on page 1");
    }
}
