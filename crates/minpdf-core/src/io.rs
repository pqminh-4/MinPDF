use std::fs;
use std::io::Write;
use std::path::Path;
use std::thread;
use std::time::Duration;
use tempfile::NamedTempFile;

/// Atomically writes `bytes` to `path` via temp file + `sync_all` + retryable atomic rename.
/// Never falls back to non-atomic `fs::write` which could truncate & corrupt an existing PDF.
pub fn save_pdf_atomic_internal(path: &Path, bytes: &[u8]) -> Result<u64, String> {
    if bytes.is_empty() {
        return Err("Refusing to write empty buffer to disk".to_string());
    }
    let path_str = path.to_string_lossy();
    if path_str.trim().is_empty() || path_str.contains('\0') {
        return Err("Invalid output file path".to_string());
    }
    if path.exists() && path.is_dir() {
        return Err(format!(
            "Target path '{}' is a directory, not a file",
            path.display()
        ));
    }

    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        Some(_) => Path::new("."),
        None => {
            return Err(format!(
                "Invalid output file path (missing parent): '{}'",
                path.display()
            ));
        }
    };

    if !parent.exists() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create parent directory: {e}"))?;
    }

    let mut temp = NamedTempFile::new_in(parent)
        .map_err(|e| format!("Failed to create atomic temp file: {e}"))?;
    temp.write_all(bytes)
        .map_err(|e| format!("Failed to write bytes to temp file: {e}"))?;
    temp.as_file()
        .sync_all()
        .map_err(|e| format!("Failed to fsync temp file: {e}"))?;

    // Retry atomic persist to survive transient Windows Defender / Explorer / indexer locks
    let mut current_temp = temp;
    let delays_ms = [20u64, 50, 100, 200, 400];
    let mut last_err = String::new();
    for attempt in 0..=delays_ms.len() {
        match current_temp.persist(path) {
            Ok(_) => return Ok(bytes.len() as u64),
            Err(pe) => {
                last_err = pe.error.to_string();
                current_temp = pe.file;
                if attempt < delays_ms.len() {
                    thread::sleep(Duration::from_millis(delays_ms[attempt]));
                }
            }
        }
    }

    Err(format!(
        "Atomic replace failed after retries (existing file preserved intact): {last_err}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_atomic_save_rejects_empty_and_dir_and_overwrites_safely() {
        let dir = tempfile::tempdir().unwrap();
        assert!(save_pdf_atomic_internal(dir.path(), b"%PDF-1.7").is_err());

        let file_path = dir.path().join("hợp đồng.pdf");
        assert!(save_pdf_atomic_internal(&file_path, b"").is_err());

        let n1 = save_pdf_atomic_internal(&file_path, b"%PDF-1.7 first").unwrap();
        assert_eq!(n1, 14);
        assert_eq!(fs::read(&file_path).unwrap(), b"%PDF-1.7 first");

        let n2 = save_pdf_atomic_internal(&file_path, b"%PDF-1.7 second version").unwrap();
        assert_eq!(n2, 23);
        assert_eq!(fs::read(&file_path).unwrap(), b"%PDF-1.7 second version");
    }
}
