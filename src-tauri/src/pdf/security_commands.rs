use crate::pdf::{extract_header_params, extract_raw_body, unpack_binary_buffers};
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
    export_identity_to_pkcs12, finalize_incremental_signature, generate_self_signed_identity,
    import_pkcs12_identity, inspect_pdf_signatures_with_password, prepare_incremental_signature,
    sign_pdf_with_identity, IncrementalSignRequestDto, InspectedPdfSignatureDto,
    PreparedIncrementalSigMeta, SigningIdentity, SigningKeyAlgorithm,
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

/// Safe public X.509 certificate metadata returned to the WebView (private key stays inside Rust!).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCertInfoDto {
    pub subject_name: String,
    pub issuer_name: String,
    pub serial_number: String,
    pub valid_from: String,
    pub valid_to: String,
    pub algorithm: String,
    pub is_self_signed: bool,
    pub sha256_fingerprint: String,
    pub chain_length: usize,
}

impl From<&SigningIdentity> for NativeCertInfoDto {
    fn from(id: &SigningIdentity) -> Self {
        Self {
            subject_name: id.subject_cn.clone(),
            issuer_name: id.issuer_cn.clone(),
            serial_number: id.serial_hex.clone(),
            valid_from: id.not_before.clone(),
            valid_to: id.not_after.clone(),
            algorithm: id.algorithm.clone(),
            is_self_signed: id.is_self_signed,
            sha256_fingerprint: id.fingerprint_sha256.clone(),
            chain_length: 1 + id.chain_der.len(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratePkcs12Params {
    pub common_name: String,
    #[serde(default)]
    pub organization: String,
    #[serde(default)]
    pub algorithm: Option<SigningKeyAlgorithm>,
    #[serde(default = "default_validity_days")]
    pub validity_days: u32,
    pub password: String,
}

fn default_validity_days() -> u32 {
    730
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedPkcs12Payload {
    pub p12_base64: String,
    pub info: NativeCertInfoDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SignPdfPkcs12Params {
    p12_password: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    location: String,
    #[serde(default)]
    contact_info: String,
    #[serde(default = "default_page_one")]
    page_number: u32,
    #[serde(default)]
    visible_rect: Option<[f64; 4]>,
    #[serde(default)]
    signing_time_pdf: Option<String>,
    #[serde(default)]
    sub_filter: Option<String>,
}

fn default_page_one() -> u32 {
    1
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
pub fn parse_pkcs12_native(request: Request<'_>) -> Result<NativeCertInfoDto, String> {
    let params: PasswordParams = extract_header_params(&request).unwrap_or_default();
    let p12_bytes = extract_raw_body(&request)?;
    let id = import_pkcs12_identity(p12_bytes, params.password.as_deref().unwrap_or(""))?;
    Ok((&id).into())
}

#[tauri::command]
pub fn generate_pkcs12_native(
    params: GeneratePkcs12Params,
) -> Result<GeneratedPkcs12Payload, String> {
    let algo = params.algorithm.unwrap_or(SigningKeyAlgorithm::EcdsaP256);
    let id = generate_self_signed_identity(
        &params.common_name,
        &params.organization,
        algo,
        params.validity_days,
    )?;
    let p12_bytes = export_identity_to_pkcs12(&id, &params.password, &params.common_name)?;
    Ok(GeneratedPkcs12Payload {
        p12_base64: encode_base64(&p12_bytes),
        info: (&id).into(),
    })
}

#[tauri::command]
pub fn sign_pdf_pkcs12_native(request: Request<'_>) -> Result<Response, String> {
    let params: SignPdfPkcs12Params = extract_header_params(&request)?;
    let raw_bundle = extract_raw_body(&request)?;
    let parts = unpack_binary_buffers(raw_bundle)?;
    if parts.len() != 2 {
        return Err("Expected binary bundle with 2 entries: [pdfBytes, p12Bytes]".to_string());
    }
    let pdf_bytes = &parts[0];
    let p12_bytes = &parts[1];
    let identity = import_pkcs12_identity(p12_bytes, &params.p12_password)?;
    let req = IncrementalSignRequestDto {
        signer_name: identity.subject_cn.clone(),
        reason: params.reason,
        location: params.location,
        contact_info: params.contact_info,
        page_number: params.page_number,
        visible_rect: params.visible_rect,
        signing_time_pdf: params.signing_time_pdf,
        sub_filter: params.sub_filter,
    };
    let (signed_pdf, _meta) = sign_pdf_with_identity(pdf_bytes, &req, &identity)?;
    Ok(Response::new(signed_pdf))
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
    let params: PasswordParams = extract_header_params(&request).unwrap_or_default();
    let bytes = extract_raw_body(&request)?;
    inspect_pdf_signatures_with_password(bytes, params.password.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::structure_commands::build_test_pdf;
    use minpdf_core::crypto::PdfPermissionsDto;
    use minpdf_core::sign::SignatureVerificationStatus;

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

    #[test]
    fn test_pure_rust_pkcs12_sign_and_inspect_roundtrip() {
        let pdf = build_test_pdf(&["Pure Rust PAdES Contract"]);
        let id = generate_self_signed_identity(
            "MinPDF Tester",
            "Editorial QA",
            SigningKeyAlgorithm::EcdsaP256,
            365,
        )
        .expect("generate identity");
        let p12 = export_identity_to_pkcs12(&id, "pass1234", "tester").expect("export p12");
        let reimported = import_pkcs12_identity(&p12, "pass1234").expect("import p12");
        let dto: NativeCertInfoDto = (&reimported).into();
        assert_eq!(dto.algorithm, "ECDSA-P256");

        let (signed, _) = sign_pdf_with_identity(
            &pdf,
            &IncrementalSignRequestDto {
                signer_name: dto.subject_name,
                reason: "Approval".into(),
                location: "Hanoi".into(),
                contact_info: String::new(),
                page_number: 1,
                visible_rect: Some([0.6, 0.8, 0.32, 0.1]),
                signing_time_pdf: Some("D:20261227120000Z".into()),
                sub_filter: Some("ETSI.CAdES.detached".into()),
            },
            &reimported,
        )
        .expect("sign pdf");

        let sigs = inspect_pdf_signatures_with_password(&signed, None).expect("inspect");
        assert_eq!(sigs.len(), 1);
        assert_eq!(
            sigs[0].verification_status,
            SignatureVerificationStatus::SelfSignedValid
        );
        assert!(sigs[0].cert_chain_verified);
    }
}
