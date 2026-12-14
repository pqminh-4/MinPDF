use std::fs;
use std::io::Write;
use std::path::Path;
use tempfile::NamedTempFile;

pub fn save_pdf_atomic_internal(path: &Path, bytes: &[u8]) -> Result<u64, String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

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

    match temp.persist(path) {
        Ok(_) => Ok(bytes.len() as u64),
        Err(persist_err) => {
            fs::write(path, bytes).map_err(|write_err| {
                format!("Atomic replace failed ({persist_err}); direct write failed ({write_err})")
            })?;
            Ok(bytes.len() as u64)
        }
    }
}
