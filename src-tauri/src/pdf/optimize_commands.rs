use crate::pdf::{extract_header_params, extract_raw_body};
use serde::Deserialize;
use tauri::ipc::{Request, Response};

pub fn compress_pdf_buffer(bytes: &[u8], preset: &str) -> Result<Vec<u8>, String> {
    minpdf_core::optimize::compress_pdf_buffer(bytes, preset)
}

pub fn compress_pdf_buffer_with_password(
    bytes: &[u8],
    preset: &str,
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    minpdf_core::optimize::compress_pdf_buffer_with_password(bytes, preset, password)
}

#[derive(Deserialize)]
struct CompressParams {
    preset: String,
    #[serde(default)]
    password: Option<String>,
}

#[tauri::command]
pub async fn compress_pdf_native(request: Request<'_>) -> Result<Response, String> {
    let params: CompressParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?.to_vec();
    let out = tauri::async_runtime::spawn_blocking(move || {
        compress_pdf_buffer_with_password(&bytes, &params.preset, params.password.as_deref())
    })
    .await
    .map_err(|e| format!("compress_pdf_native task failed: {e}"))??;
    Ok(Response::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::structure_commands::build_test_pdf;
    use lopdf::Document;
    use minpdf_core::crypto::{encrypt_pdf_buffer, PdfEncryptOptions, PdfPermissionsDto};

    #[test]
    fn test_compress_reduces_repetitive_stream_and_stays_valid() {
        let repeated = "MinPDF Editorial Craft Compression Test Content ".repeat(200);
        let pdf = build_test_pdf(&[&repeated]);
        let compressed = compress_pdf_buffer(&pdf, "lossless").expect("compression succeeded");
        assert!(compressed.len() < pdf.len());
        let parsed = Document::load_mem(&compressed).expect("compressed PDF must remain valid");
        assert_eq!(parsed.get_pages().len(), 1);
    }

    #[test]
    fn test_compress_encrypted_pdf_with_password() {
        let repeated = "Encrypted Editorial PDF Stream ".repeat(120);
        let pdf = build_test_pdf(&[&repeated]);
        let encrypted = encrypt_pdf_buffer(
            &pdf,
            &PdfEncryptOptions {
                user_password: "secret".to_string(),
                owner_password: "owner".to_string(),
                permissions: PdfPermissionsDto::default(),
                current_password: None,
            },
        )
        .expect("encrypt succeeds");
        let compressed = compress_pdf_buffer_with_password(&encrypted, "lossless", Some("secret"))
            .expect("compress with password succeeds");
        assert!(!compressed.is_empty());
    }
}
