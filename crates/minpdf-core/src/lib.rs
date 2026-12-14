pub mod ffi;
pub mod io;
pub mod optimize;
pub mod security;
pub mod structure;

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
