use crate::pdf::{extract_header_params, extract_raw_body, pack_binary_buffers, unpack_binary_buffers};
use minpdf_core::redaction::{remove_text_in_rect_internal, RedactionRegionDto};
use serde::Deserialize;
use tauri::ipc::{Request, Response};

pub fn merge_pdf_buffers(buffers: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    minpdf_core::structure::merge_pdf_buffers(buffers)
}

pub fn merge_pdf_buffers_with_passwords(
    buffers: &[Vec<u8>],
    passwords: &[Option<String>],
) -> Result<Vec<u8>, String> {
    minpdf_core::structure::merge_pdf_buffers_with_passwords(buffers, passwords)
}

pub fn extract_pages_buffer(bytes: &[u8], keep_pages_1based: &[u32]) -> Result<Vec<u8>, String> {
    minpdf_core::structure::extract_pages_buffer(bytes, keep_pages_1based)
}

pub fn extract_pages_buffer_with_password(
    bytes: &[u8],
    keep_pages_1based: &[u32],
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    minpdf_core::structure::extract_pages_buffer_with_password(bytes, keep_pages_1based, password)
}

pub fn remove_text_operators_in_rect_internal(
    bytes: &[u8],
    page_number: u32,
    rect: [f64; 4], // [x0, y0, x1, y1] in raw PDF user-space points (bottom-left origin)
) -> Result<Vec<u8>, String> {
    remove_text_operators_in_rect_with_password(bytes, page_number, rect, None)
}

pub fn remove_text_operators_in_rect_with_password(
    bytes: &[u8],
    page_number: u32,
    rect: [f64; 4],
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    let min_x = rect[0].min(rect[2]);
    let min_y = rect[1].min(rect[3]);
    let region = RedactionRegionDto {
        page_number,
        x: min_x,
        y: min_y,
        width: (rect[2] - rect[0]).abs(),
        height: (rect[3] - rect[1]).abs(),
        is_normalized: false,
        fill_color_hex: None,
        overlay_text: None,
    };
    remove_text_in_rect_internal(bytes, &region, password)
}

#[derive(Default, Deserialize)]
struct MergeParams {
    #[serde(default)]
    passwords: Vec<Option<String>>,
}

#[derive(Deserialize)]
struct SplitParams {
    ranges: Vec<Vec<u32>>,
    #[serde(default)]
    password: Option<String>,
}

#[derive(Deserialize)]
struct RemoveTextParams {
    page_number: u32,
    rect: [f64; 4],
    #[serde(default)]
    password: Option<String>,
}

#[tauri::command]
pub async fn merge_pdfs_native(request: Request<'_>) -> Result<Response, String> {
    let params: MergeParams = extract_header_params(&request).unwrap_or_default();
    let raw = extract_raw_body(&request)?.to_vec();
    let merged = tauri::async_runtime::spawn_blocking(move || {
        let files = unpack_binary_buffers(&raw)?;
        merge_pdf_buffers_with_passwords(&files, &params.passwords)
    })
    .await
    .map_err(|e| format!("merge_pdfs_native task failed: {e}"))??;
    Ok(Response::new(merged))
}

#[tauri::command]
pub async fn split_pdf_native(request: Request<'_>) -> Result<Response, String> {
    let params: SplitParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?.to_vec();
    let packed = tauri::async_runtime::spawn_blocking(move || {
        let outputs = minpdf_core::structure::split_pdf_batch_internal(
            &bytes,
            &params.ranges,
            params.password.as_deref(),
        )?;
        pack_binary_buffers(&outputs)
    })
    .await
    .map_err(|e| format!("split_pdf_native task failed: {e}"))??;
    Ok(Response::new(packed))
}

#[tauri::command]
pub async fn remove_text_operators_in_rect(request: Request<'_>) -> Result<Response, String> {
    let params: RemoveTextParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?.to_vec();
    let updated = tauri::async_runtime::spawn_blocking(move || {
        remove_text_operators_in_rect_with_password(
            &bytes,
            params.page_number,
            params.rect,
            params.password.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("remove_text_operators_in_rect task failed: {e}"))??;
    Ok(Response::new(updated))
}

#[cfg(test)]
pub(crate) fn build_test_pdf(page_texts: &[&str]) -> Vec<u8> {
    use lopdf::content::{Content, Operation};
    use lopdf::{Dictionary, Document, Object, Stream};

    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type1".to_vec())),
        ("BaseFont", Object::Name(b"Helvetica".to_vec())),
    ]));
    let resources_id = doc.add_object(Dictionary::from_iter(vec![(
        "Font",
        Object::Dictionary(Dictionary::from_iter(vec![("F1", Object::Reference(font_id))])),
    )]));

    let mut kids = Vec::new();
    for text in page_texts {
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Integer(14)]),
                Operation::new("Td", vec![Object::Integer(72), Object::Integer(720)]),
                Operation::new("Tj", vec![Object::string_literal(*text)]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(Dictionary::new(), content.encode().unwrap()));
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()]),
            ),
            ("Contents", Object::Reference(content_id)),
            ("Resources", Object::Reference(resources_id)),
        ]));
        kids.push(Object::Reference(page_id));
    }

    doc.objects.insert(
        pages_id,
        Object::Dictionary(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(kids)),
            ("Count", Object::Integer(page_texts.len() as i64)),
        ])),
    );

    let catalog_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", catalog_id);

    let mut buf = Vec::new();
    doc.save_to(&mut buf).unwrap();
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Document, Object};
    use minpdf_core::crypto::{
        decrypt_pdf_buffer, encrypt_pdf_buffer, PdfEncryptOptions, PdfPermissionsDto,
    };

    #[test]
    fn test_merge_and_split_pdfs_preserves_order_and_outlines() {
        let pdf_a = build_test_pdf(&["Page A1", "Page A2"]);
        let pdf_b = build_test_pdf(&["Page B1"]);
        let merged = merge_pdf_buffers(&[pdf_a, pdf_b]).expect("merge should succeed");
        let loaded = Document::load_mem(&merged).expect("merged should parse");
        assert_eq!(loaded.get_pages().len(), 3);

        let catalog_id = loaded.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let catalog = loaded.get_object(catalog_id).unwrap().as_dict().unwrap();
        assert!(catalog.has(b"Outlines"), "Merged PDF catalog should contain Outlines");

        let split = extract_pages_buffer(&merged, &[1, 3]).expect("split should succeed");
        let split_doc = Document::load_mem(&split).expect("split should parse");
        assert_eq!(split_doc.get_pages().len(), 2);
    }

    #[test]
    fn test_remove_text_operators_via_minpdf_core() {
        let pdf = build_test_pdf(&["SecretCode-9988"]);
        let updated = remove_text_operators_in_rect_internal(&pdf, 1, [60.0, 710.0, 260.0, 740.0])
            .expect("text removal should succeed");
        let raw = String::from_utf8_lossy(&updated);
        assert!(
            !raw.contains("SecretCode-9988"),
            "Sensitive string should be purged via minpdf-core"
        );
        let reloaded = Document::load_mem(&updated).expect("reloaded PDF valid");
        assert_eq!(reloaded.get_pages().len(), 1);
        let _ = Object::Null;
    }

    #[test]
    fn test_split_and_remove_text_with_password() {
        let pdf = build_test_pdf(&["EncryptedPage1", "EncryptedPage2"]);
        let encrypted = encrypt_pdf_buffer(
            &pdf,
            &PdfEncryptOptions {
                user_password: "open".to_string(),
                owner_password: "owner".to_string(),
                permissions: PdfPermissionsDto::default(),
                current_password: None,
            },
        )
        .expect("encrypt");

        let extracted = extract_pages_buffer_with_password(&encrypted, &[2], Some("open"))
            .expect("extract page with password");
        let decrypted_extract = decrypt_pdf_buffer(&extracted, Some("open")).expect("decrypt");
        assert_eq!(Document::load_mem(&decrypted_extract).unwrap().get_pages().len(), 1);

        let cleaned = remove_text_operators_in_rect_with_password(
            &encrypted,
            1,
            [60.0, 710.0, 260.0, 740.0],
            Some("open"),
        )
        .expect("remove text with password");
        let decrypted_cleaned = decrypt_pdf_buffer(&cleaned, Some("open")).expect("decrypt");
        assert!(!String::from_utf8_lossy(&decrypted_cleaned).contains("EncryptedPage1"));
    }
}
