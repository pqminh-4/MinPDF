use crate::pdf::{extract_header_params, extract_raw_body};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::ipc::{Request, Response};
use tempfile::NamedTempFile;

pub const OPEN_FILES_EVENT: &str = "minpdf://open-files";

#[derive(Default)]
pub struct PendingOpenFiles {
    files: Mutex<Vec<String>>,
    frontend_ready: AtomicBool,
}

impl PendingOpenFiles {
    pub fn is_frontend_ready(&self) -> bool {
        self.frontend_ready.load(Ordering::SeqCst)
    }

    pub fn push_if_not_ready(&self, paths: &[String]) {
        if self.is_frontend_ready() || paths.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.files.lock() {
            for p in paths {
                if !guard.iter().any(|existing| paths_equal(existing, p)) {
                    guard.push(p.clone());
                }
            }
        }
    }

    pub fn mark_ready_and_drain(&self) -> Vec<String> {
        self.frontend_ready.store(true, Ordering::SeqCst);
        match self.files.lock() {
            Ok(mut guard) => std::mem::take(&mut *guard),
            Err(_) => Vec::new(),
        }
    }
}

fn paths_equal(a: &str, b: &str) -> bool {
    #[cfg(windows)]
    {
        a.eq_ignore_ascii_case(b)
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

fn canonical_key(path: &str) -> String {
    #[cfg(windows)]
    {
        path.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        path.to_string()
    }
}

pub fn normalize_pdf_arg(arg: &str, cwd: Option<&str>) -> Option<String> {
    let trimmed = arg.trim().trim_matches('"');
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }

    let raw_path = PathBuf::from(trimmed);
    let candidate = if raw_path.is_absolute() {
        raw_path
    } else if let Some(dir) = cwd.filter(|d| !d.trim().is_empty()) {
        PathBuf::from(dir).join(raw_path)
    } else {
        raw_path
    };

    let is_pdf = candidate
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("pdf"))
        .unwrap_or(false);

    if !is_pdf || !candidate.is_file() {
        return None;
    }

    let resolved = candidate.canonicalize().unwrap_or(candidate);
    Some(
        resolved
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string(),
    )
}

/// Extracts existing `.pdf` paths from process arguments (skipping argv[0] executable path),
/// resolving relative paths against `cwd` and deduplicating.
pub fn extract_pdf_paths_from_args<I, S>(args: I, cwd: Option<&str>) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for arg in args.into_iter().skip(1) {
        if let Some(clean) = normalize_pdf_arg(arg.as_ref(), cwd) {
            if seen.insert(canonical_key(&clean)) {
                out.push(clean);
            }
        }
    }
    out
}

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
            // Fallback for Windows locked handles or cross-volume renames
            fs::write(path, bytes).map_err(|write_err| {
                format!("Atomic replace failed ({persist_err}); direct write failed ({write_err})")
            })?;
            Ok(bytes.len() as u64)
        }
    }
}

fn validate_readable_pdf_path(path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    let is_pdf = p
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("pdf"))
        .unwrap_or(false);
    if !is_pdf {
        return Err(format!("Refusing to read non-PDF file path: '{path}'"));
    }
    Ok(p)
}

#[derive(Deserialize)]
struct SavePathParams {
    path: String,
}

#[tauri::command]
pub fn read_pdf_bytes(path: String) -> Result<Response, String> {
    let validated = validate_readable_pdf_path(&path)?;
    let bytes = fs::read(&validated)
        .map_err(|e| format!("Failed to read PDF at '{}': {e}", validated.display()))?;
    Ok(Response::new(bytes))
}

#[tauri::command]
pub fn save_pdf_atomic(request: Request<'_>) -> Result<u64, String> {
    let params: SavePathParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?;
    save_pdf_atomic_internal(Path::new(&params.path), bytes)
}

#[tauri::command]
pub fn get_cli_startup_files(pending: tauri::State<'_, PendingOpenFiles>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut files = Vec::new();

    for path in extract_pdf_paths_from_args(std::env::args(), None) {
        if seen.insert(canonical_key(&path)) {
            files.push(path);
        }
    }

    for path in pending.mark_ready_and_drain() {
        if seen.insert(canonical_key(&path)) {
            files.push(path);
        }
    }

    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_atomic_save_creates_and_replaces_file() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let target = dir.path().join("contract.pdf");
        let v1 = b"%PDF-1.7\n%v1\n";
        let v2 = b"%PDF-1.7\n%v2-updated\n";

        let n1 = save_pdf_atomic_internal(&target, v1).expect("save v1");
        assert_eq!(n1, v1.len() as u64);
        assert_eq!(fs::read(&target).unwrap(), v1);

        let n2 = save_pdf_atomic_internal(&target, v2).expect("save v2");
        assert_eq!(n2, v2.len() as u64);
        assert_eq!(fs::read(&target).unwrap(), v2);
    }

    #[test]
    fn test_validate_rejects_non_pdf() {
        assert!(validate_readable_pdf_path("C:\\Windows\\win.ini").is_err());
        assert!(validate_readable_pdf_path("C:\\docs\\report.PDF").is_ok());
    }

    #[test]
    fn test_extract_pdf_paths_from_args_resolves_relative_and_dedups() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let pdf_a = dir.path().join("first.pdf");
        let pdf_b = dir.path().join("Second.PDF");
        let txt_c = dir.path().join("ignore.txt");
        fs::write(&pdf_a, b"%PDF-1.7").unwrap();
        fs::write(&pdf_b, b"%PDF-1.7").unwrap();
        fs::write(&txt_c, b"not a pdf").unwrap();

        let args = vec![
            "minpdf.exe".to_string(),
            format!("\"{}\"", pdf_a.display()),
            "Second.PDF".to_string(),
            "--some-flag".to_string(),
            "ignore.txt".to_string(),
            "first.pdf".to_string(), // duplicate of pdf_a via relative cwd
            "missing.pdf".to_string(),
        ];

        let extracted = extract_pdf_paths_from_args(&args, dir.path().to_str());
        assert_eq!(extracted.len(), 2);
        assert!(extracted[0].to_ascii_lowercase().ends_with("first.pdf"));
        assert!(extracted[1].to_ascii_lowercase().ends_with("second.pdf"));
    }

    #[test]
    fn test_pending_open_files_queues_until_ready() {
        let pending = PendingOpenFiles::default();
        assert!(!pending.is_frontend_ready());

        pending.push_if_not_ready(&["C:\\a.pdf".to_string(), "C:\\b.pdf".to_string()]);
        pending.push_if_not_ready(&["C:\\a.pdf".to_string()]);

        let drained = pending.mark_ready_and_drain();
        assert!(pending.is_frontend_ready());
        assert_eq!(drained.len(), 2);

        // Once frontend is ready, live events handle delivery directly
        pending.push_if_not_ready(&["C:\\c.pdf".to_string()]);
        assert!(pending.mark_ready_and_drain().is_empty());
    }
}
