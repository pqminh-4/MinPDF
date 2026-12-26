use crate::pdf::{extract_header_params, extract_raw_body};
use minpdf_core::annotations::{read_interactive_annotations_internal, InteractiveAnnotationDto};
use minpdf_core::crypto::{
    decrypt_pdf_buffer, encrypt_pdf_buffer, inspect_encryption_info, PdfEncryptOptions,
    PdfEncryptionInfo,
};
use minpdf_core::security::{
    read_metadata_with_password as core_read_metadata_with_password,
    scrub_metadata_with_password as core_scrub_metadata_with_password,
    update_metadata_with_password as core_update_metadata_with_password,
    PdfMetadataDto as CorePdfMetadataDto,
};
use minpdf_core::sign::{
    finalize_incremental_signature, inspect_pdf_signatures_internal, prepare_incremental_signature,
    IncrementalSignRequestDto, InspectedPdfSignatureDto, PreparedIncrementalSigMeta,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Request, Response};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PdfMetadataDto {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub keywords: String,
    pub creator: String,
    pub producer: String,
}

impl From<CorePdfMetadataDto> for PdfMetadataDto {
    fn from(m: CorePdfMetadataDto) -> Self {
        Self {
            title: m.title,
            author: m.author,
            subject: m.subject,
            keywords: m.keywords,
            creator: m.creator,
            producer: m.producer,
        }
    }
}

impl From<&PdfMetadataDto> for CorePdfMetadataDto {
    fn from(m: &PdfMetadataDto) -> Self {
        Self {
            title: m.title.clone(),
            author: m.author.clone(),
            subject: m.subject.clone(),
            keywords: m.keywords.clone(),
            creator: m.creator.clone(),
            producer: if m.producer.is_empty() {
                "MinPDF Editorial Studio".to_string()
            } else {
                m.producer.clone()
            },
        }
    }
}

pub fn read_metadata_internal(bytes: &[u8]) -> Result<PdfMetadataDto, String> {
    read_metadata_with_password(bytes, None)
}

pub fn read_metadata_with_password(
    bytes: &[u8],
    password: Option<&str>,
) -> Result<PdfMetadataDto, String> {
    core_read_metadata_with_password(bytes, password).map(Into::into)
}

pub fn update_metadata_internal(bytes: &[u8], meta: &PdfMetadataDto) -> Result<Vec<u8>, String> {
    update_metadata_with_password(bytes, meta, None)
}

pub fn update_metadata_with_password(
    bytes: &[u8],
    meta: &PdfMetadataDto,
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    let core_meta: CorePdfMetadataDto = meta.into();
    core_update_metadata_with_password(bytes, &core_meta, password)
}

pub fn scrub_metadata_internal(bytes: &[u8]) -> Result<Vec<u8>, String> {
    scrub_metadata_with_password(bytes, None)
}

pub fn scrub_metadata_with_password(
    bytes: &[u8],
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    core_scrub_metadata_with_password(bytes, password)
}

#[derive(Deserialize)]
struct UpdateMetaParams {
    meta: PdfMetadataDto,
    #[serde(default)]
    password: Option<String>,
}

#[derive(Default, Deserialize)]
struct PasswordParams {
    #[serde(default)]
    password: Option<String>,
}

#[derive(Deserialize)]
struct FinalizeSigParams {
    contents_hex_offset: usize,
    contents_hex_len: usize,
    cms_der_hex: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedSigPayload {
    pub meta: PreparedIncrementalSigMeta,
    pub pdf_base64: String,
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    let clean: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    if !clean.len().is_multiple_of(2) {
        return Err("Invalid hex length".to_string());
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for i in (0..clean.len()).step_by(2) {
        let byte = u8::from_str_radix(&clean[i..i + 2], 16)
            .map_err(|e| format!("Invalid hex byte: {e}"))?;
        out.push(byte);
    }
    Ok(out)
}

#[tauri::command]
pub fn read_pdf_metadata_native(request: Request<'_>) -> Result<PdfMetadataDto, String> {
    let params: PasswordParams = extract_header_params(&request).unwrap_or_default();
    let bytes = extract_raw_body(&request)?;
    read_metadata_with_password(bytes, params.password.as_deref())
}

#[tauri::command]
pub fn update_pdf_metadata_native(request: Request<'_>) -> Result<Response, String> {
    let params: UpdateMetaParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?;
    let out = update_metadata_with_password(bytes, &params.meta, params.password.as_deref())?;
    Ok(Response::new(out))
}

#[tauri::command]
pub fn scrub_pdf_metadata_native(request: Request<'_>) -> Result<Response, String> {
    let params: PasswordParams = extract_header_params(&request).unwrap_or_default();
    let bytes = extract_raw_body(&request)?;
    let out = scrub_metadata_with_password(bytes, params.password.as_deref())?;
    Ok(Response::new(out))
}

#[tauri::command]
pub fn encrypt_pdf_native(request: Request<'_>) -> Result<Response, String> {
    let opts: PdfEncryptOptions = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?;
    let out = encrypt_pdf_buffer(bytes, &opts)?;
    Ok(Response::new(out))
}

#[tauri::command]
pub fn decrypt_pdf_native(request: Request<'_>) -> Result<Response, String> {
    let params: PasswordParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?;
    let out = decrypt_pdf_buffer(bytes, params.password.as_deref())?;
    Ok(Response::new(out))
}

#[tauri::command]
pub fn inspect_encryption_native(request: Request<'_>) -> Result<PdfEncryptionInfo, String> {
    let bytes = extract_raw_body(&request)?;
    inspect_encryption_info(bytes)
}

#[tauri::command]
pub fn read_annotations_native(
    request: Request<'_>,
) -> Result<Vec<InteractiveAnnotationDto>, String> {
    let params: PasswordParams = extract_header_params(&request).unwrap_or_default();
    let bytes = extract_raw_body(&request)?;
    read_interactive_annotations_internal(bytes, params.password.as_deref())
}

#[tauri::command]
pub fn prepare_signature_native(request: Request<'_>) -> Result<PreparedSigPayload, String> {
    let req: IncrementalSignRequestDto = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?;
    let (prepared, meta) = prepare_incremental_signature(bytes, &req)?;
    Ok(PreparedSigPayload {
        meta,
        pdf_base64: encode_base64(&prepared),
    })
}

#[tauri::command]
pub fn finalize_signature_native(request: Request<'_>) -> Result<Response, String> {
    let params: FinalizeSigParams = extract_header_params(&request)?;
    let prepared_bytes = extract_raw_body(&request)?;
    let cms_der = decode_hex(&params.cms_der_hex)?;
    let signed = finalize_incremental_signature(
        prepared_bytes,
        params.contents_hex_offset,
        params.contents_hex_len,
        &cms_der,
    )?;
    Ok(Response::new(signed))
}

#[tauri::command]
pub fn inspect_signatures_native(
    request: Request<'_>,
) -> Result<Vec<InspectedPdfSignatureDto>, String> {
    let bytes = extract_raw_body(&request)?;
    inspect_pdf_signatures_internal(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::structure_commands::build_test_pdf;
    use minpdf_core::crypto::PdfPermissionsDto;

    #[test]
    fn test_metadata_roundtrip_unicode_and_scrub() {
        let pdf = build_test_pdf(&["Metadata test"]);
        let meta = PdfMetadataDto {
            title: "Hợp đồng Thiết kế MinPDF".to_string(),
            author: "Nguyễn Văn An".to_string(),
            subject: "Kiểm thử Unicode".to_string(),
            keywords: "pdf, editorial, ochre".to_string(),
            creator: "MinPDF".to_string(),
            producer: "MinPDF Rust Core".to_string(),
        };

        let updated = update_metadata_internal(&pdf, &meta).expect("update metadata");
        let loaded = read_metadata_internal(&updated).expect("read metadata");
        assert_eq!(loaded, meta);

        let scrubbed = scrub_metadata_internal(&updated).expect("scrub metadata");
        let after_scrub = read_metadata_internal(&scrubbed).expect("read after scrub");
        assert_eq!(after_scrub, PdfMetadataDto::default());
    }

    #[test]
    fn test_aes256_encrypt_decrypt_and_password_metadata_roundtrip() {
        let pdf = build_test_pdf(&["Confidential Contract"]);
        let encrypted = encrypt_pdf_buffer(
            &pdf,
            &PdfEncryptOptions {
                user_password: "user123".to_string(),
                owner_password: "owner456".to_string(),
                permissions: PdfPermissionsDto::default(),
                current_password: None,
            },
        )
        .expect("AES-256 encrypt succeeds");

        let info = inspect_encryption_info(&encrypted).expect("inspect encryption");
        assert!(info.is_encrypted);

        let meta = PdfMetadataDto {
            title: "Tài liệu mật".to_string(),
            author: "MinPDF".to_string(),
            subject: "AES-256".to_string(),
            keywords: "secure".to_string(),
            creator: "MinPDF".to_string(),
            producer: "MinPDF Editorial Studio".to_string(),
        };
        let updated = update_metadata_with_password(&encrypted, &meta, Some("user123"))
            .expect("update metadata with password");
        let read_back =
            read_metadata_with_password(&updated, Some("user123")).expect("read with password");
        assert_eq!(read_back, meta);

        let scrubbed =
            scrub_metadata_with_password(&updated, Some("user123")).expect("scrub with password");
        let after_scrub =
            read_metadata_with_password(&scrubbed, Some("user123")).expect("read scrubbed");
        assert_eq!(after_scrub, PdfMetadataDto::default());

        let decrypted =
            decrypt_pdf_buffer(&encrypted, Some("user123")).expect("AES-256 decrypt succeeds");
        let info_after = inspect_encryption_info(&decrypted).expect("inspect after decrypt");
        assert!(!info_after.is_encrypted);
    }
}
