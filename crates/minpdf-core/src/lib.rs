pub mod annotations;
pub mod crypto;
pub mod io;
pub mod optimize;
pub mod redaction;
pub mod security;
pub mod sign;
pub mod structure;

/// Unpacks `[u32 count][u32 len_0][bytes_0]...` little-endian binary bundle into buffers.
/// Defends against OOM allocation DoS, integer overflows, and trailing garbage bytes.
pub fn unpack_binary_buffers(raw: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    if raw.len() < 4 {
        return Err("Binary bundle too short".to_string());
    }
    let count = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
    let max_possible = raw.len().saturating_sub(4) / 4;
    if count > max_possible {
        return Err(format!(
            "Malformed binary bundle: declared {count} entries exceed buffer capacity"
        ));
    }

    let mut offset = 4usize;
    let mut buffers = Vec::with_capacity(count);
    for _ in 0..count {
        let len_end = offset
            .checked_add(4)
            .ok_or_else(|| "Binary bundle offset overflow".to_string())?;
        if len_end > raw.len() {
            return Err("Truncated binary bundle length header".to_string());
        }
        let len = u32::from_le_bytes([
            raw[offset],
            raw[offset + 1],
            raw[offset + 2],
            raw[offset + 3],
        ]) as usize;
        offset = len_end;
        let data_end = offset
            .checked_add(len)
            .ok_or_else(|| "Binary bundle payload length overflow".to_string())?;
        if data_end > raw.len() {
            return Err("Truncated binary bundle payload".to_string());
        }
        buffers.push(raw[offset..data_end].to_vec());
        offset = data_end;
    }
    if offset != raw.len() {
        return Err(format!(
            "Binary bundle contains {} trailing unconsumed bytes",
            raw.len() - offset
        ));
    }
    Ok(buffers)
}

/// Packs multiple binary buffers into `[u32 count][u32 len_0][bytes_0]...` little-endian format (`P3-03`: fallible without panic).
pub fn pack_binary_buffers(buffers: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    let count_u32 = u32::try_from(buffers.len())
        .map_err(|_| "Binary bundle entry count exceeds u32::MAX".to_string())?;
    let mut total_size: usize = 4;
    for b in buffers {
        let _ = u32::try_from(b.len())
            .map_err(|_| "Binary bundle item length exceeds u32::MAX".to_string())?;
        total_size = total_size
            .checked_add(4)
            .and_then(|n| n.checked_add(b.len()))
            .ok_or_else(|| "Packed binary bundle size overflow".to_string())?;
    }
    let mut out = Vec::with_capacity(total_size);
    out.extend_from_slice(&count_u32.to_le_bytes());
    for buf in buffers {
        out.extend_from_slice(&(buf.len() as u32).to_le_bytes());
        out.extend_from_slice(buf);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unpack_rejects_oom_dos_and_trailing_bytes() {
        // 0xFFFFFFFF count in 4 bytes must fail cleanly without OOM
        assert!(unpack_binary_buffers(&[0xFF, 0xFF, 0xFF, 0xFF]).is_err());
        assert!(unpack_binary_buffers(&[1, 0, 0]).is_err());

        let packed = pack_binary_buffers(&[b"hello".to_vec(), b"world".to_vec()]).unwrap();
        let unpacked = unpack_binary_buffers(&packed).unwrap();
        assert_eq!(unpacked, vec![b"hello".to_vec(), b"world".to_vec()]);

        let mut with_trailing = packed.clone();
        with_trailing.push(0xAA);
        assert!(unpack_binary_buffers(&with_trailing).is_err());
    }
}
