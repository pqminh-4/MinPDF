use crate::pdf::{extract_header_params, extract_raw_body};
use serde::Deserialize;
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;
use tauri::ipc::{Request, Response};
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

pub const OPEN_FILES_EVENT: &str = "minpdf://open-files";

const ALLOWED_EXPORT_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "zip", "md", "html", "txt", "json", "p12", "pfx",
];
const MAX_PERSISTED_RECENT_PATHS: usize = 60;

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

/// Rust-side path authorization registry (`P0-02`):
/// Only paths explicitly produced by trusted native entrypoints (CLI args, Single-Instance,
/// native Drag-Drop, or Rust-managed OS file dialogs, plus Rust-persisted recent PDF history)
/// may be read or written via IPC commands.
#[derive(Default)]
pub struct AuthorizedPaths {
    inner: Mutex<AuthorizedPathsInner>,
}

#[derive(Default)]
struct AuthorizedPathsInner {
    keys: HashSet<String>,
    recent_pdfs: VecDeque<String>,
    store_file: Option<PathBuf>,
}

impl AuthorizedPaths {
    pub fn init_persistence(&self, store_file: PathBuf) {
        let loaded: Vec<String> = fs::read_to_string(&store_file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if let Ok(mut guard) = self.inner.lock() {
            guard.store_file = Some(store_file);
            for path in loaded {
                if has_extension(&path, &["pdf"]) && !is_forbidden_system_path(Path::new(&path)) {
                    let key = canonical_key(&path);
                    if guard.keys.insert(key) {
                        guard.recent_pdfs.push_back(path);
                    }
                }
            }
            while guard.recent_pdfs.len() > MAX_PERSISTED_RECENT_PATHS {
                guard.recent_pdfs.pop_front();
            }
        }
    }

    pub fn authorize(&self, path: &str) {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return;
        }
        let key = canonical_key(trimmed);
        let mut persist_snapshot: Option<(PathBuf, Vec<String>)> = None;

        if let Ok(mut guard) = self.inner.lock() {
            guard.keys.insert(key);
            if has_extension(trimmed, &["pdf"]) && !is_forbidden_system_path(Path::new(trimmed)) {
                guard
                    .recent_pdfs
                    .retain(|existing| !paths_equal(existing, trimmed));
                guard.recent_pdfs.push_back(trimmed.to_string());
                while guard.recent_pdfs.len() > MAX_PERSISTED_RECENT_PATHS {
                    guard.recent_pdfs.pop_front();
                }
                if let Some(ref sf) = guard.store_file {
                    persist_snapshot = Some((sf.clone(), guard.recent_pdfs.iter().cloned().collect()));
                }
            }
        }

        if let Some((sf, list)) = persist_snapshot {
            if let Some(parent) = sf.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(json) = serde_json::to_string_pretty(&list) {
                let _ = fs::write(&sf, json);
            }
        }
    }

    pub fn authorize_many(&self, paths: &[String]) {
        for p in paths {
            self.authorize(p);
        }
    }

    pub fn is_authorized(&self, path: &str) -> bool {
        let key = canonical_key(path);
        self.inner
            .lock()
            .map(|guard| guard.keys.contains(&key))
            .unwrap_or(false)
    }
}

fn paths_equal(a: &str, b: &str) -> bool {
    canonical_key(a) == canonical_key(b)
}

/// Normalizes a path into a canonical comparison key (case-insensitive on Windows,
/// normalizes slashes, preserves UNC `\\server\share` without corrupting it).
pub fn canonical_key(path: &str) -> String {
    let raw = path.trim();
    let norm = if let Some(unc_rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc_rest}")
    } else if let Some(ext_rest) = raw.strip_prefix(r"\\?\") {
        ext_rest.to_string()
    } else {
        raw.to_string()
    };
    #[cfg(windows)]
    {
        norm.replace('/', "\\").to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        norm
    }
}

/// Formats a Windows path safely for display/IPC without breaking UNC (`\\?\UNC\...` -> `\\...`)
/// and without stripping `\\?\` from extended-length paths (>= 240 chars) (`P1-10`).
pub fn normalize_windows_display_path(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    if let Some(unc_rest) = s.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc_rest}");
    }
    if let Some(ext_rest) = s.strip_prefix(r"\\?\") {
        if ext_rest.len() < 240 {
            return ext_rest.to_string();
        }
    }
    s
}

/// Ensures Windows extended-length prefix is applied when accessing paths >= 240 chars (`P1-10`).
pub fn to_windows_fs_path(path: &str) -> PathBuf {
    #[cfg(windows)]
    {
        let trimmed = path.trim();
        if trimmed.len() >= 240 && !trimmed.starts_with(r"\\?\") {
            let win_slashes = trimmed.replace('/', "\\");
            if let Some(unc_rest) = win_slashes.strip_prefix(r"\\") {
                return PathBuf::from(format!(r"\\?\UNC\{unc_rest}"));
            }
            if win_slashes.len() >= 3 && win_slashes.as_bytes()[1] == b':' {
                return PathBuf::from(format!(r"\\?\{win_slashes}"));
            }
        }
        PathBuf::from(trimmed)
    }
    #[cfg(not(windows))]
    {
        PathBuf::from(path.trim())
    }
}

fn has_extension(path: &str, allowed: &[&str]) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| allowed.iter().any(|a| ext.eq_ignore_ascii_case(a)))
        .unwrap_or(false)
}

pub fn is_forbidden_system_path(path: &Path) -> bool {
    let key = canonical_key(&path.to_string_lossy());
    #[cfg(windows)]
    {
        let forbidden_prefixes = [
            r"c:\windows\",
            r"c:\program files\",
            r"c:\program files (x86)\",
            r"c:\programdata\microsoft\windows\start menu\programs\startup\",
        ];
        if forbidden_prefixes.iter().any(|p| key.starts_with(p)) {
            return true;
        }
        if key.contains(r"\start menu\programs\startup\") {
            return true;
        }
        if let Ok(sys_root) = std::env::var("SystemRoot") {
            let sys_key = format!("{}\\", canonical_key(&sys_root).trim_end_matches('\\'));
            if key.starts_with(&sys_key) {
                return true;
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        let forbidden = ["/etc/", "/bin/", "/sbin/", "/usr/bin/", "/usr/sbin/", "/boot/"];
        forbidden.iter().any(|p| key.starts_with(p))
    }
}

pub fn validate_pdf_magic(bytes: &[u8]) -> Result<(), String> {
    let probe = &bytes[..bytes.len().min(1024)];
    if !probe.windows(5).any(|w| w == b"%PDF-") {
        return Err("Refusing to write non-PDF binary payload via save_pdf_atomic".to_string());
    }
    Ok(())
}

pub fn normalize_pdf_arg(arg: &str, cwd: Option<&str>) -> Option<String> {
    let trimmed = arg.trim().trim_matches('"');
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }

    let raw_path = to_windows_fs_path(trimmed);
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
    Some(normalize_windows_display_path(&resolved))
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
    minpdf_core::io::save_pdf_atomic_internal(path, bytes)
}

fn validate_readable_pdf_path(path: &str) -> Result<PathBuf, String> {
    if !has_extension(path, &["pdf"]) {
        return Err(format!("Refusing to read non-PDF file path: '{path}'"));
    }
    let fs_path = to_windows_fs_path(path);
    if is_forbidden_system_path(&fs_path) {
        return Err(format!(
            "Refusing to read PDF inside protected system directory: '{path}'"
        ));
    }
    Ok(fs_path)
}

fn validate_writable_pdf_path(path: &str) -> Result<PathBuf, String> {
    if !has_extension(path, &["pdf"]) {
        return Err(format!("Refusing to write non-PDF file path: '{path}'"));
    }
    let fs_path = to_windows_fs_path(path);
    if is_forbidden_system_path(&fs_path) {
        return Err(format!(
            "Refusing to write PDF inside protected system directory: '{path}'"
        ));
    }
    Ok(fs_path)
}

fn validate_export_path(path: &str) -> Result<PathBuf, String> {
    if !has_extension(path, ALLOWED_EXPORT_EXTENSIONS) {
        return Err(format!(
            "Refusing to export file with disallowed extension: '{path}'"
        ));
    }
    let fs_path = to_windows_fs_path(path);
    if is_forbidden_system_path(&fs_path) {
        return Err(format!(
            "Refusing to export file inside protected system directory: '{path}'"
        ));
    }
    Ok(fs_path)
}

#[derive(Deserialize)]
struct SavePathParams {
    path: String,
}

#[tauri::command]
pub async fn pick_open_pdf_paths(
    app: AppHandle,
    auth: tauri::State<'_, AuthorizedPaths>,
    multiple: bool,
) -> Result<Vec<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let dialog = app
            .dialog()
            .file()
            .add_filter("PDF Document", &["pdf"]);
        if multiple {
            dialog.blocking_pick_files().unwrap_or_default()
        } else {
            dialog.blocking_pick_file().into_iter().collect()
        }
    })
    .await
    .map_err(|e| format!("Open PDF dialog task failed: {e}"))?;

    let mut out = Vec::new();
    for fp in picked {
        if let Ok(path_buf) = fp.into_path() {
            let display = normalize_windows_display_path(&path_buf);
            if has_extension(&display, &["pdf"]) {
                auth.authorize(&display);
                out.push(display);
            }
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn pick_save_pdf_path(
    app: AppHandle,
    auth: tauri::State<'_, AuthorizedPaths>,
    default_name: String,
) -> Result<Option<String>, String> {
    let safe_name = if default_name.to_ascii_lowercase().ends_with(".pdf") {
        default_name
    } else {
        format!("{default_name}.pdf")
    };
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_file_name(&safe_name)
            .add_filter("PDF Document", &["pdf"])
            .blocking_save_file()
    })
    .await
    .map_err(|e| format!("Save PDF dialog task failed: {e}"))?;

    if let Some(fp) = picked {
        if let Ok(mut path_buf) = fp.into_path() {
            if !has_extension(&path_buf.to_string_lossy(), &["pdf"]) {
                path_buf.set_extension("pdf");
            }
            let display = normalize_windows_display_path(&path_buf);
            if is_forbidden_system_path(&path_buf) {
                return Err("Không thể lưu tệp vào thư mục hệ thống Windows.".to_string());
            }
            auth.authorize(&display);
            return Ok(Some(display));
        }
    }
    Ok(None)
}

#[tauri::command]
pub async fn pick_save_export_path(
    app: AppHandle,
    auth: tauri::State<'_, AuthorizedPaths>,
    default_name: String,
    extension: String,
) -> Result<Option<String>, String> {
    let clean_ext = extension.trim().trim_start_matches('.').to_ascii_lowercase();
    if !ALLOWED_EXPORT_EXTENSIONS.contains(&clean_ext.as_str()) {
        return Err(format!("Định dạng xuất '.{clean_ext}' không được phép."));
    }
    let ext_for_dialog = clean_ext.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_file_name(&default_name)
            .add_filter(ext_for_dialog.to_ascii_uppercase(), &[ext_for_dialog.as_str()])
            .blocking_save_file()
    })
    .await
    .map_err(|e| format!("Save export dialog task failed: {e}"))?;

    if let Some(fp) = picked {
        if let Ok(mut path_buf) = fp.into_path() {
            if !has_extension(&path_buf.to_string_lossy(), ALLOWED_EXPORT_EXTENSIONS) {
                path_buf.set_extension(&clean_ext);
            }
            let display = normalize_windows_display_path(&path_buf);
            if is_forbidden_system_path(&path_buf) {
                return Err("Không thể lưu tệp vào thư mục hệ thống Windows.".to_string());
            }
            auth.authorize(&display);
            return Ok(Some(display));
        }
    }
    Ok(None)
}

#[tauri::command]
pub async fn pick_user_font_paths(
    app: AppHandle,
    auth: tauri::State<'_, AuthorizedPaths>,
) -> Result<Vec<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("TrueType / OpenType Fonts", &["ttf", "otf"])
            .blocking_pick_files()
            .unwrap_or_default()
    })
    .await
    .map_err(|e| format!("Font picker dialog task failed: {e}"))?;

    let mut out = Vec::new();
    for fp in picked {
        if let Ok(path_buf) = fp.into_path() {
            let display = normalize_windows_display_path(&path_buf);
            if has_extension(&display, &["ttf", "otf"]) {
                auth.authorize(&display);
                out.push(display);
            }
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn read_pdf_bytes(
    path: String,
    auth: tauri::State<'_, AuthorizedPaths>,
) -> Result<Response, String> {
    if !auth.is_authorized(&path) {
        return Err(format!(
            "Truy cập bị từ chối: tệp '{}' chưa được cấp quyền mở qua hộp thoại, kéo-thả hoặc dòng lệnh.",
            path
        ));
    }
    let validated = validate_readable_pdf_path(&path)?;
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        fs::read(&validated)
            .map_err(|e| format!("Failed to read PDF at '{}': {e}", validated.display()))
    })
    .await
    .map_err(|e| format!("read_pdf_bytes task failed: {e}"))??;
    Ok(Response::new(bytes))
}

#[tauri::command]
pub async fn stat_file_mtime(
    path: String,
    auth: tauri::State<'_, AuthorizedPaths>,
) -> Result<Option<u64>, String> {
    if !auth.is_authorized(&path) {
        return Ok(None);
    }
    let fs_path = to_windows_fs_path(&path);
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(meta) = fs::metadata(&fs_path) else {
            return Ok(None);
        };
        let Ok(modified) = meta.modified() else {
            return Ok(None);
        };
        let ms = modified
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .ok();
        Ok(ms)
    })
    .await
    .map_err(|e| format!("stat_file_mtime task failed: {e}"))?
}

#[tauri::command]
pub async fn save_pdf_atomic(
    request: Request<'_>,
    auth: tauri::State<'_, AuthorizedPaths>,
) -> Result<u64, String> {
    let params: SavePathParams = extract_header_params(&request)?;
    if !auth.is_authorized(&params.path) {
        return Err(format!(
            "Ghi tệp bị từ chối: đường dẫn '{}' chưa được cấp quyền bởi hộp thoại hệ thống.",
            params.path
        ));
    }
    let target = validate_writable_pdf_path(&params.path)?;
    let bytes = extract_raw_body(&request)?.to_vec();
    validate_pdf_magic(&bytes)?;

    tauri::async_runtime::spawn_blocking(move || save_pdf_atomic_internal(&target, &bytes))
        .await
        .map_err(|e| format!("save_pdf_atomic task failed: {e}"))?
}

#[tauri::command]
pub async fn save_exported_file(
    request: Request<'_>,
    auth: tauri::State<'_, AuthorizedPaths>,
) -> Result<u64, String> {
    let params: SavePathParams = extract_header_params(&request)?;
    if !auth.is_authorized(&params.path) {
        return Err(format!(
            "Xuất tệp bị từ chối: đường dẫn '{}' chưa được cấp quyền bởi hộp thoại hệ thống.",
            params.path
        ));
    }
    let target = validate_export_path(&params.path)?;
    let bytes = extract_raw_body(&request)?.to_vec();

    tauri::async_runtime::spawn_blocking(move || save_pdf_atomic_internal(&target, &bytes))
        .await
        .map_err(|e| format!("save_exported_file task failed: {e}"))?
}

#[tauri::command]
pub async fn get_cli_startup_files(
    pending: tauri::State<'_, PendingOpenFiles>,
    auth: tauri::State<'_, AuthorizedPaths>,
) -> Result<Vec<String>, String> {
    let mut seen = HashSet::new();
    let mut files = Vec::new();

    for path in extract_pdf_paths_from_args(std::env::args(), None) {
        if seen.insert(canonical_key(&path)) {
            auth.authorize(&path);
            files.push(path);
        }
    }

    for path in pending.mark_ready_and_drain() {
        if seen.insert(canonical_key(&path)) {
            auth.authorize(&path);
            files.push(path);
        }
    }

    Ok(files)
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
    fn test_validate_rejects_non_pdf_and_executables_and_system_dirs() {
        assert!(validate_readable_pdf_path("C:\\Windows\\win.ini").is_err());
        assert!(validate_writable_pdf_path("C:\\Users\\test\\payload.exe").is_err());
        assert!(validate_writable_pdf_path("C:\\Windows\\System32\\evil.pdf").is_err());
        assert!(validate_writable_pdf_path("C:\\docs\\report.PDF").is_ok());

        assert!(validate_export_path("C:\\Users\\test\\evil.bat").is_err());
        assert!(validate_export_path("C:\\Users\\test\\evil.ps1").is_err());
        assert!(validate_export_path("C:\\Users\\test\\out.zip").is_ok());
        assert!(validate_export_path("C:\\Users\\test\\cert.p12").is_ok());

        assert!(validate_pdf_magic(b"MZ\x90\x00not a pdf").is_err());
        assert!(validate_pdf_magic(b"%PDF-1.7\n").is_ok());
    }

    #[test]
    fn test_windows_unc_and_long_path_normalization() {
        let unc = Path::new(r"\\?\UNC\fileserver\shared\Hợp đồng.pdf");
        assert_eq!(
            normalize_windows_display_path(unc),
            r"\\fileserver\shared\Hợp đồng.pdf"
        );

        let short = Path::new(r"\\?\D:\Docs\test.pdf");
        assert_eq!(normalize_windows_display_path(short), r"D:\Docs\test.pdf");

        let long_tail = "a".repeat(250);
        let long_ext = format!(r"\\?\D:\{long_tail}\file.pdf");
        assert_eq!(
            normalize_windows_display_path(Path::new(&long_ext)),
            long_ext,
            "Extended-length prefix must be preserved for paths >= 240 chars"
        );
    }

    #[test]
    fn test_authorized_paths_blocks_unauthorized_and_persists_recent_pdfs() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("auth.json");
        let auth = AuthorizedPaths::default();
        auth.init_persistence(store.clone());

        assert!(!auth.is_authorized(r"D:\Secrets\tax.pdf"));
        auth.authorize(r"D:\Docs\Contract.pdf");
        assert!(auth.is_authorized(r"d:/docs/contract.pdf"));

        // Reload in a fresh registry simulating app restart
        let auth2 = AuthorizedPaths::default();
        auth2.init_persistence(store);
        assert!(auth2.is_authorized(r"D:\Docs\Contract.pdf"));
        assert!(!auth2.is_authorized(r"D:\Secrets\tax.pdf"));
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
            "first.pdf".to_string(),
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

        pending.push_if_not_ready(&["C:\\c.pdf".to_string()]);
        assert!(pending.mark_ready_and_drain().is_empty());
    }
}
