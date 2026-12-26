#![allow(clippy::not_unsafe_ptr_arg_deref)]

use crate::annotations::read_interactive_annotations_internal;
use crate::crypto::{
    decrypt_pdf_buffer, encrypt_pdf_buffer, inspect_encryption_info, PdfEncryptOptions,
};
use crate::io::save_pdf_atomic_internal;
use crate::optimize::compress_pdf_buffer_with_password;
use crate::redaction::{
    redact_pdf_internal, remove_text_in_rect_internal, RedactionRegionDto, RedactionRequestDto,
};
use crate::security::{
    read_metadata_with_password, scrub_metadata_with_password, update_metadata_with_password,
    PdfMetadataDto,
};
use crate::sign::{
    finalize_incremental_signature, inspect_pdf_signatures_internal, prepare_incremental_signature,
    IncrementalSignRequestDto,
};
use crate::structure::{
    apply_edits_and_overlays, extract_pages_buffer_with_password, merge_pdf_buffers,
    split_pdf_batch_internal, DocumentEditPlan,
};
use crate::{pack_binary_buffers, unpack_binary_buffers};
use std::mem::ManuallyDrop;
use std::panic::{catch_unwind, AssertUnwindSafe};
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
    fn into_raw_parts_safe(mut data: Vec<u8>) -> (*mut u8, usize, usize) {
        if data.is_empty() {
            return (std::ptr::null_mut(), 0, 0);
        }
        data.shrink_to_fit();
        let mut md = ManuallyDrop::new(data);
        let len = md.len();
        let cap = md.capacity();
        let ptr = md.as_mut_ptr();
        (ptr, len, cap)
    }

    fn ok(data: Vec<u8>) -> Self {
        let (ptr, len, cap) = Self::into_raw_parts_safe(data);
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
        let mut s = msg.into();
        if s.is_empty() {
            s.push_str("Unknown minpdf-core error");
        }
        let (err_ptr, err_len, err_cap) = Self::into_raw_parts_safe(s.into_bytes());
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

/// Strictly validates FFI slices: rejects `(null, len > 0)` and `len > isize::MAX` to avoid UB & silent truncation!
unsafe fn slice_from_raw<'a>(ptr: *const u8, len: usize) -> Result<&'a [u8], String> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        return Err(format!(
            "FFI error: null pointer passed with non-zero length ({len})"
        ));
    }
    if len > isize::MAX as usize {
        return Err(format!("FFI error: buffer length ({len}) exceeds isize::MAX"));
    }
    Ok(slice::from_raw_parts(ptr, len))
}

unsafe fn optional_utf8<'a>(ptr: *const u8, len: usize) -> Result<Option<&'a str>, String> {
    let bytes = slice_from_raw(ptr, len)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let s = std::str::from_utf8(bytes).map_err(|e| format!("Invalid UTF-8 string: {e}"))?;
    Ok(Some(s))
}

fn guard_ffi<F>(f: F) -> FfiBuffer
where
    F: FnOnce() -> Result<Vec<u8>, String>,
{
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(data)) => FfiBuffer::ok(data),
        Ok(Err(err)) => FfiBuffer::err(err),
        Err(panic_payload) => {
            let msg = if let Some(s) = panic_payload.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "Unexpected internal panic in minpdf-core".to_string()
            };
            FfiBuffer::err(format!("INTERNAL_PANIC: {msg}"))
        }
    }
}

#[no_mangle]
pub extern "C" fn minpdf_free_buffer(buf: FfiBuffer) {
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        if !buf.ptr.is_null() && buf.cap > 0 && buf.len <= buf.cap {
            let _ = Vec::from_raw_parts(buf.ptr, buf.len, buf.cap);
        }
        if !buf.err_ptr.is_null() && buf.err_cap > 0 && buf.err_len <= buf.err_cap {
            let _ = Vec::from_raw_parts(buf.err_ptr, buf.err_len, buf.err_cap);
        }
    }));
}

#[no_mangle]
pub extern "C" fn minpdf_core_version() -> FfiBuffer {
    guard_ffi(|| Ok(env!("CARGO_PKG_VERSION").as_bytes().to_vec()))
}

#[no_mangle]
pub extern "C" fn minpdf_merge_pdfs(packed_ptr: *const u8, packed_len: usize) -> FfiBuffer {
    guard_ffi(|| {
        let raw = unsafe { slice_from_raw(packed_ptr, packed_len)? };
        let bufs = unpack_binary_buffers(raw)?;
        merge_pdf_buffers(&bufs)
    })
}

#[no_mangle]
pub extern "C" fn minpdf_extract_pages(
    pdf_ptr: *const u8,
    pdf_len: usize,
    pages_json_ptr: *const u8,
    pages_json_len: usize,
) -> FfiBuffer {
    minpdf_extract_pages_ex(
        pdf_ptr,
        pdf_len,
        pages_json_ptr,
        pages_json_len,
        std::ptr::null(),
        0,
    )
}

#[no_mangle]
pub extern "C" fn minpdf_extract_pages_ex(
    pdf_ptr: *const u8,
    pdf_len: usize,
    pages_json_ptr: *const u8,
    pages_json_len: usize,
    pwd_ptr: *const u8,
    pwd_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let pages_json = unsafe { slice_from_raw(pages_json_ptr, pages_json_len)? };
        let pwd = unsafe { optional_utf8(pwd_ptr, pwd_len)? };
        let pages: Vec<u32> =
            serde_json::from_slice(pages_json).map_err(|e| format!("Invalid pages JSON: {e}"))?;
        extract_pages_buffer_with_password(pdf, &pages, pwd)
    })
}

#[no_mangle]
pub extern "C" fn minpdf_split_pdf_batch(
    pdf_ptr: *const u8,
    pdf_len: usize,
    ranges_json_ptr: *const u8,
    ranges_json_len: usize,
    pwd_ptr: *const u8,
    pwd_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let ranges_json = unsafe { slice_from_raw(ranges_json_ptr, ranges_json_len)? };
        let pwd = unsafe { optional_utf8(pwd_ptr, pwd_len)? };
        let ranges: Vec<Vec<u32>> = serde_json::from_slice(ranges_json)
            .map_err(|e| format!("Invalid split ranges JSON: {e}"))?;
        let parts = split_pdf_batch_internal(pdf, &ranges, pwd)?;
        Ok(pack_binary_buffers(&parts))
    })
}

#[no_mangle]
pub extern "C" fn minpdf_compress_pdf(
    pdf_ptr: *const u8,
    pdf_len: usize,
    preset_ptr: *const u8,
    preset_len: usize,
) -> FfiBuffer {
    minpdf_compress_pdf_ex(pdf_ptr, pdf_len, preset_ptr, preset_len, std::ptr::null(), 0)
}

#[no_mangle]
pub extern "C" fn minpdf_compress_pdf_ex(
    pdf_ptr: *const u8,
    pdf_len: usize,
    preset_ptr: *const u8,
    preset_len: usize,
    pwd_ptr: *const u8,
    pwd_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let preset_bytes = unsafe { slice_from_raw(preset_ptr, preset_len)? };
        let preset = std::str::from_utf8(preset_bytes)
            .map_err(|e| format!("Invalid UTF-8 preset: {e}"))?;
        let pwd = unsafe { optional_utf8(pwd_ptr, pwd_len)? };
        compress_pdf_buffer_with_password(pdf, preset, pwd)
    })
}

#[no_mangle]
pub extern "C" fn minpdf_read_metadata(pdf_ptr: *const u8, pdf_len: usize) -> FfiBuffer {
    minpdf_read_metadata_ex(pdf_ptr, pdf_len, std::ptr::null(), 0)
}

#[no_mangle]
pub extern "C" fn minpdf_read_metadata_ex(
    pdf_ptr: *const u8,
    pdf_len: usize,
    pwd_ptr: *const u8,
    pwd_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let pwd = unsafe { optional_utf8(pwd_ptr, pwd_len)? };
        let meta = read_metadata_with_password(pdf, pwd)?;
        serde_json::to_vec(&meta).map_err(|e| format!("Serialize error: {e}"))
    })
}

#[no_mangle]
pub extern "C" fn minpdf_update_metadata(
    pdf_ptr: *const u8,
    pdf_len: usize,
    meta_json_ptr: *const u8,
    meta_json_len: usize,
) -> FfiBuffer {
    minpdf_update_metadata_ex(
        pdf_ptr,
        pdf_len,
        meta_json_ptr,
        meta_json_len,
        std::ptr::null(),
        0,
    )
}

#[no_mangle]
pub extern "C" fn minpdf_update_metadata_ex(
    pdf_ptr: *const u8,
    pdf_len: usize,
    meta_json_ptr: *const u8,
    meta_json_len: usize,
    pwd_ptr: *const u8,
    pwd_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let meta_json = unsafe { slice_from_raw(meta_json_ptr, meta_json_len)? };
        let pwd = unsafe { optional_utf8(pwd_ptr, pwd_len)? };
        let meta: PdfMetadataDto = serde_json::from_slice(meta_json)
            .map_err(|e| format!("Invalid metadata JSON: {e}"))?;
        update_metadata_with_password(pdf, &meta, pwd)
    })
}

#[no_mangle]
pub extern "C" fn minpdf_scrub_metadata(pdf_ptr: *const u8, pdf_len: usize) -> FfiBuffer {
    minpdf_scrub_metadata_ex(pdf_ptr, pdf_len, std::ptr::null(), 0)
}

#[no_mangle]
pub extern "C" fn minpdf_scrub_metadata_ex(
    pdf_ptr: *const u8,
    pdf_len: usize,
    pwd_ptr: *const u8,
    pwd_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let pwd = unsafe { optional_utf8(pwd_ptr, pwd_len)? };
        scrub_metadata_with_password(pdf, pwd)
    })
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
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let plan_json = unsafe { slice_from_raw(plan_json_ptr, plan_json_len)? };
        let overlays_raw = unsafe { slice_from_raw(overlays_packed_ptr, overlays_packed_len)? };

        let plan: DocumentEditPlan = serde_json::from_slice(plan_json)
            .map_err(|e| format!("Invalid edit plan JSON: {e}"))?;
        let overlays = if overlays_raw.is_empty() {
            Vec::new()
        } else {
            unpack_binary_buffers(overlays_raw)?
        };
        apply_edits_and_overlays(pdf, &plan, &overlays)
    })
}

#[no_mangle]
pub extern "C" fn minpdf_read_annotations(
    pdf_ptr: *const u8,
    pdf_len: usize,
    pwd_ptr: *const u8,
    pwd_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let pwd = unsafe { optional_utf8(pwd_ptr, pwd_len)? };
        let annots = read_interactive_annotations_internal(pdf, pwd)?;
        serde_json::to_vec(&annots).map_err(|e| format!("Serialize annotations error: {e}"))
    })
}

#[no_mangle]
pub extern "C" fn minpdf_redact_pdf(
    pdf_ptr: *const u8,
    pdf_len: usize,
    req_json_ptr: *const u8,
    req_json_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let req_json = unsafe { slice_from_raw(req_json_ptr, req_json_len)? };
        let req: RedactionRequestDto = serde_json::from_slice(req_json)
            .map_err(|e| format!("Invalid redaction request JSON: {e}"))?;
        redact_pdf_internal(pdf, &req)
    })
}

#[no_mangle]
pub extern "C" fn minpdf_remove_text_in_rect(
    pdf_ptr: *const u8,
    pdf_len: usize,
    region_json_ptr: *const u8,
    region_json_len: usize,
    pwd_ptr: *const u8,
    pwd_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let region_json = unsafe { slice_from_raw(region_json_ptr, region_json_len)? };
        let pwd = unsafe { optional_utf8(pwd_ptr, pwd_len)? };
        let region: RedactionRegionDto = serde_json::from_slice(region_json)
            .map_err(|e| format!("Invalid text-removal region JSON: {e}"))?;
        remove_text_in_rect_internal(pdf, &region, pwd)
    })
}

#[no_mangle]
pub extern "C" fn minpdf_inspect_encryption(pdf_ptr: *const u8, pdf_len: usize) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let info = inspect_encryption_info(pdf)?;
        serde_json::to_vec(&info).map_err(|e| format!("Serialize encryption info error: {e}"))
    })
}

#[no_mangle]
pub extern "C" fn minpdf_encrypt_pdf(
    pdf_ptr: *const u8,
    pdf_len: usize,
    opts_json_ptr: *const u8,
    opts_json_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let opts_json = unsafe { slice_from_raw(opts_json_ptr, opts_json_len)? };
        let opts: PdfEncryptOptions = serde_json::from_slice(opts_json)
            .map_err(|e| format!("Invalid encrypt options JSON: {e}"))?;
        encrypt_pdf_buffer(pdf, &opts)
    })
}

#[no_mangle]
pub extern "C" fn minpdf_decrypt_pdf(
    pdf_ptr: *const u8,
    pdf_len: usize,
    pwd_ptr: *const u8,
    pwd_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let pwd = unsafe { optional_utf8(pwd_ptr, pwd_len)? };
        decrypt_pdf_buffer(pdf, pwd)
    })
}

#[no_mangle]
pub extern "C" fn minpdf_prepare_incremental_sig(
    pdf_ptr: *const u8,
    pdf_len: usize,
    req_json_ptr: *const u8,
    req_json_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let req_json = unsafe { slice_from_raw(req_json_ptr, req_json_len)? };
        let req: IncrementalSignRequestDto = serde_json::from_slice(req_json)
            .map_err(|e| format!("Invalid signature request JSON: {e}"))?;
        let (prepared_pdf, meta) = prepare_incremental_signature(pdf, &req)?;
        let meta_json =
            serde_json::to_vec(&meta).map_err(|e| format!("Serialize sig meta error: {e}"))?;
        Ok(pack_binary_buffers(&[prepared_pdf, meta_json]))
    })
}

#[no_mangle]
pub extern "C" fn minpdf_finalize_incremental_sig(
    prepared_ptr: *const u8,
    prepared_len: usize,
    contents_hex_offset: usize,
    contents_hex_len: usize,
    cms_der_ptr: *const u8,
    cms_der_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let prepared = unsafe { slice_from_raw(prepared_ptr, prepared_len)? };
        let cms_der = unsafe { slice_from_raw(cms_der_ptr, cms_der_len)? };
        finalize_incremental_signature(prepared, contents_hex_offset, contents_hex_len, cms_der)
    })
}

#[no_mangle]
pub extern "C" fn minpdf_inspect_signatures(pdf_ptr: *const u8, pdf_len: usize) -> FfiBuffer {
    guard_ffi(|| {
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let sigs = inspect_pdf_signatures_internal(pdf)?;
        serde_json::to_vec(&sigs).map_err(|e| format!("Serialize signatures error: {e}"))
    })
}

#[no_mangle]
pub extern "C" fn minpdf_save_atomic(
    path_ptr: *const u8,
    path_len: usize,
    pdf_ptr: *const u8,
    pdf_len: usize,
) -> FfiBuffer {
    guard_ffi(|| {
        let path_bytes = unsafe { slice_from_raw(path_ptr, path_len)? };
        let pdf = unsafe { slice_from_raw(pdf_ptr, pdf_len)? };
        let path_str =
            std::str::from_utf8(path_bytes).map_err(|e| format!("Invalid UTF-8 path: {e}"))?;
        let n = save_pdf_atomic_internal(Path::new(path_str), pdf)?;
        Ok(n.to_string().into_bytes())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::{build_test_pdf, PagePlanItem};
    use lopdf::Document;

    #[test]
    fn test_ffi_null_pointer_guards_and_full_pipeline() {
        // Null pointer with non-zero length must return clean error (never UB or truncate!)
        let bad = minpdf_save_atomic(b"x.pdf".as_ptr(), 5, std::ptr::null(), 1024);
        assert!(!bad.err_ptr.is_null() && bad.err_len > 0);
        minpdf_free_buffer(bad);

        let pdf_a = build_test_pdf(&["Page One Original"]);
        let pdf_b = build_test_pdf(&["Page Two Original"]);

        // 1. Merge via FFI
        let packed = pack_binary_buffers(&[pdf_a, pdf_b]);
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

        // 3. Reorder + insert blank + rotate + stamp Form XObject overlay + interactive /Annots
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
            annotations: vec![],
            deleted_native_annot_ids: vec![],
            password: None,
            preserve_encryption: true,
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
        assert!(edited_buf.err_ptr.is_null());
        let edited = unsafe { slice::from_raw_parts(edited_buf.ptr, edited_buf.len).to_vec() };
        minpdf_free_buffer(edited_buf);

        let final_doc = Document::load_mem(&edited).unwrap();
        assert_eq!(final_doc.get_pages().len(), 3);
        let p1_id = *final_doc.get_pages().get(&1).unwrap();
        let p1_dict = final_doc.get_object(p1_id).unwrap().as_dict().unwrap();
        assert_eq!(p1_dict.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
        let res = p1_dict.get(b"Resources").unwrap().as_dict().unwrap();
        let xobj = res.get(b"XObject").unwrap().as_dict().unwrap();
        assert!(xobj.has(b"MinOv0"));
    }
}
