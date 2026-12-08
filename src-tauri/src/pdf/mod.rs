pub mod font_commands;
pub mod io_commands;
pub mod optimize_commands;
pub mod redaction_commands;
pub mod security_commands;
pub mod structure_commands;

use serde::de::DeserializeOwned;
use tauri::ipc::{InvokeBody, Request};

/// Minimal dependency-free standard Base64 decoder used for UTF-8 JSON IPC headers.
pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;

    for byte in input.bytes() {
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return Err(format!("Invalid base64 character: {byte}")),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

/// Extracts raw binary body bytes sent directly via Tauri v2 raw IPC (no JSON array overhead).
pub fn extract_raw_body<'a>(request: &'a Request<'_>) -> Result<&'a [u8], String> {
    match request.body() {
        InvokeBody::Raw(bytes) => Ok(bytes.as_slice()),
        InvokeBody::Json(_) => Err("Expected raw binary IPC body (Uint8Array / ArrayBuffer)".to_string()),
    }
}

/// Parses Base64-encoded UTF-8 JSON metadata from the `x-minpdf-params` request header.
pub fn extract_header_params<T: DeserializeOwned>(request: &Request<'_>) -> Result<T, String> {
    let header_val = request
        .headers()
        .get("x-minpdf-params")
        .ok_or_else(|| "Missing x-minpdf-params IPC header".to_string())?
        .to_str()
        .map_err(|e| format!("Invalid x-minpdf-params header: {e}"))?;
    let json_bytes = decode_base64(header_val)?;
    serde_json::from_slice(&json_bytes)
        .map_err(|e| format!("Failed to deserialize x-minpdf-params JSON: {e}"))
}

/// Unpacks `[u32 count][u32 len_0][bytes_0]...` little-endian binary bundle into buffers.
pub fn unpack_binary_buffers(raw: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    if raw.len() < 4 {
        return Err("Binary bundle too short".to_string());
    }
    let count = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
    let mut offset = 4usize;
    let mut buffers = Vec::with_capacity(count);
    for _ in 0..count {
        if offset + 4 > raw.len() {
            return Err("Truncated binary bundle length header".to_string());
        }
        let len = u32::from_le_bytes([
            raw[offset],
            raw[offset + 1],
            raw[offset + 2],
            raw[offset + 3],
        ]) as usize;
        offset += 4;
        if offset + len > raw.len() {
            return Err("Truncated binary bundle payload".to_string());
        }
        buffers.push(raw[offset..offset + len].to_vec());
        offset += len;
    }
    Ok(buffers)
}

/// Packs multiple binary buffers into `[u32 count][u32 len_0][bytes_0]...` little-endian format.
pub fn pack_binary_buffers(buffers: &[Vec<u8>]) -> Vec<u8> {
    let total_size: usize = 4 + buffers.iter().map(|b| 4 + b.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total_size);
    out.extend_from_slice(&(buffers.len() as u32).to_le_bytes());
    for buf in buffers {
        out.extend_from_slice(&(buf.len() as u32).to_le_bytes());
        out.extend_from_slice(buf);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_base64_and_binary_pack_roundtrip() {
        let decoded = decode_base64("SGVsbG8gTWluUERGIQ==").expect("decode base64");
        assert_eq!(String::from_utf8(decoded).unwrap(), "Hello MinPDF!");

        let items = vec![b"%PDF-A".to_vec(), b"%PDF-BBBB".to_vec()];
        let packed = pack_binary_buffers(&items);
        let unpacked = unpack_binary_buffers(&packed).expect("unpack");
        assert_eq!(unpacked, items);
    }
}
