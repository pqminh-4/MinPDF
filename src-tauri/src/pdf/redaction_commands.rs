use crate::pdf::{extract_header_params, extract_raw_body};
use minpdf_core::redaction::{
    redact_pdf_internal, RedactionRegionDto as CoreRedactionRegionDto, RedactionRequestDto,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Request, Response};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedactionRegionDto {
    pub page_number: u32,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

pub fn sanitize_redacted_pdf_internal(
    bytes: &[u8],
    regions: &[RedactionRegionDto],
) -> Result<Vec<u8>, String> {
    sanitize_redacted_pdf_with_password(bytes, regions, None)
}

pub fn sanitize_redacted_pdf_with_password(
    bytes: &[u8],
    regions: &[RedactionRegionDto],
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    let core_regions: Vec<CoreRedactionRegionDto> = regions
        .iter()
        .map(|r| CoreRedactionRegionDto {
            page_number: r.page_number,
            x: r.x0.min(r.x1),
            y: r.y0.min(r.y1),
            width: (r.x1 - r.x0).abs(),
            height: (r.y1 - r.y0).abs(),
            is_normalized: false,
            fill_color_hex: None,
            overlay_text: None,
        })
        .collect();

    redact_pdf_internal(
        bytes,
        &RedactionRequestDto {
            regions: core_regions,
            scrub_metadata: true,
            draw_redaction_boxes: false,
            password: password.map(|s| s.to_string()),
        },
    )
}

#[derive(Deserialize)]
struct SanitizeParams {
    regions: Vec<RedactionRegionDto>,
    #[serde(default)]
    password: Option<String>,
}

#[tauri::command]
pub async fn sanitize_redacted_pdf_native(request: Request<'_>) -> Result<Response, String> {
    let params: SanitizeParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?.to_vec();
    let out = tauri::async_runtime::spawn_blocking(move || {
        sanitize_redacted_pdf_with_password(&bytes, &params.regions, params.password.as_deref())
    })
    .await
    .map_err(|e| format!("sanitize_redacted_pdf_native task failed: {e}"))??;
    Ok(Response::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::structure_commands::build_test_pdf;
    use lopdf::{Dictionary, Document, Object};
    use minpdf_core::crypto::{
        decrypt_pdf_buffer, encrypt_pdf_buffer, PdfEncryptOptions, PdfPermissionsDto,
    };

    #[test]
    fn test_true_redaction_purges_sensitive_text_and_keeps_unrelated_annots() {
        let pdf = build_test_pdf(&["CCCD: 079200123456"]);
        let mut doc = Document::load_mem(&pdf).unwrap();
        let page_id = *doc.get_pages().get(&1).unwrap();
        let hit_annot = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Annot".to_vec())),
            ("Subtype", Object::Name(b"Link".to_vec())),
            ("Rect", Object::Array(vec![70.into(), 712.into(), 220.into(), 732.into()])),
        ]));
        let safe_annot = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Annot".to_vec())),
            ("Subtype", Object::Name(b"Link".to_vec())),
            ("Rect", Object::Array(vec![50.into(), 40.into(), 180.into(), 60.into()])),
        ]));
        if let Ok(Object::Dictionary(ref mut pd)) = doc.get_object_mut(page_id) {
            pd.set(
                "Annots",
                Object::Array(vec![Object::Reference(hit_annot), Object::Reference(safe_annot)]),
            );
        }
        let mut with_annots = Vec::new();
        doc.save_to(&mut with_annots).unwrap();

        let out = sanitize_redacted_pdf_internal(
            &with_annots,
            &[RedactionRegionDto {
                page_number: 1,
                x0: 65.0,
                y0: 710.0,
                x1: 300.0,
                y1: 735.0,
            }],
        )
        .expect("redaction sanitization succeeds");

        let raw = String::from_utf8_lossy(&out);
        assert!(
            !raw.contains("079200123456"),
            "Sensitive string must be irreversibly purged from PDF stream"
        );

        let reloaded = Document::load_mem(&out).unwrap();
        let p1 = *reloaded.get_pages().get(&1).unwrap();
        let p1_dict = reloaded.get_object(p1).unwrap().as_dict().unwrap();
        let annots = p1_dict.get(b"Annots").unwrap().as_array().unwrap();
        assert_eq!(annots.len(), 1, "Only intersecting annotation should be removed");
    }

    #[test]
    fn test_true_redaction_with_password() {
        let pdf = build_test_pdf(&["SecretToken-778899"]);
        let encrypted = encrypt_pdf_buffer(
            &pdf,
            &PdfEncryptOptions {
                user_password: "pass".to_string(),
                owner_password: "owner".to_string(),
                permissions: PdfPermissionsDto::default(),
                current_password: None,
            },
        )
        .expect("encrypt");

        let redacted = sanitize_redacted_pdf_with_password(
            &encrypted,
            &[RedactionRegionDto {
                page_number: 1,
                x0: 65.0,
                y0: 710.0,
                x1: 300.0,
                y1: 735.0,
            }],
            Some("pass"),
        )
        .expect("redact encrypted PDF");

        let decrypted = decrypt_pdf_buffer(&redacted, Some("pass")).expect("decrypt");
        assert!(!String::from_utf8_lossy(&decrypted).contains("SecretToken-778899"));
    }
}
