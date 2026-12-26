use crate::pdf::{extract_header_params, extract_raw_body};
use serde::Deserialize;
use tauri::ipc::{Request, Response};

pub fn compress_pdf_buffer(bytes: &[u8], preset: &str) -> Result<Vec<u8>, String> {
    minpdf_core::optimize::compress_pdf_buffer(bytes, preset)
}

#[derive(Deserialize)]
struct CompressParams {
    preset: String,
}

#[tauri::command]
pub fn compress_pdf_native(request: Request<'_>) -> Result<Response, String> {
    let params: CompressParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?;
    let out = compress_pdf_buffer(bytes, &params.preset)?;
    Ok(Response::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::structure_commands::build_test_pdf;
    use lopdf::Document;

    #[test]
    fn test_compress_reduces_repetitive_stream_and_stays_valid() {
        let repeated = "MinPDF Editorial Craft Compression Test Content ".repeat(200);
        let pdf = build_test_pdf(&[&repeated]);
        let compressed = compress_pdf_buffer(&pdf, "lossless").expect("compression succeeded");
        assert!(compressed.len() < pdf.len());
        let parsed = Document::load_mem(&compressed).expect("compressed PDF must remain valid");
        assert_eq!(parsed.get_pages().len(), 1);
    }
}
