use crate::models::{ExistingInstall, InstallOptions, InstallScope};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

pub const PRODUCT_NAME: &str = "MinPDF Studio";
pub const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ESTIMATED_SIZE_MB: u64 = 28;
const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MinPDFNative";
const PROG_ID: &str = "MinPDF.Document";
const CTX_MENU_SUBKEY: &str = r"Software\Classes\SystemFileAssociations\.pdf\shell\OpenWithMinPDF";
const CAPABILITIES_SUBKEY: &str = r"Software\MinPDF\Capabilities";

pub fn default_install_dir(scope: InstallScope) -> PathBuf {
    match scope {
        InstallScope::AllUsers => {
            let pf = env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
            PathBuf::from(pf).join("MinPDF")
        }
        InstallScope::CurrentUser => {
            let local = env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .or_else(|_| dirs::data_local_dir().ok_or(()))
                .unwrap_or_else(|_| PathBuf::from(r"C:\Users\Public"));
            local.join("Programs").join("MinPDF")
        }
    }
}

pub fn infer_scope_from_path(path: &Path) -> InstallScope {
    let s = path.to_string_lossy().to_ascii_lowercase();
    let pf = env::var("ProgramFiles")
        .unwrap_or_else(|_| r"C:\Program Files".to_string())
        .to_ascii_lowercase();
    let pf86 = env::var("ProgramFiles(x86)")
        .unwrap_or_else(|_| r"C:\Program Files (x86)".to_string())
        .to_ascii_lowercase();
    if s.starts_with(&pf) || s.starts_with(&pf86) || s.starts_with(r"c:\program files") {
        InstallScope::AllUsers
    } else {
        InstallScope::CurrentUser
    }
}

/// Escapes a single argument according to Microsoft `CommandLineToArgvW` rules
/// so spaces, embedded quotes, and trailing backslashes (`C:\Dir\`) cannot corrupt arguments.
pub fn quote_windows_arg(arg: &str) -> String {
    let needs_quotes = arg.is_empty()
        || arg
            .chars()
            .any(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '"'));
    if !needs_quotes {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            _ => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    // Trailing backslashes immediately before the closing quote must be doubled.
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

/// Validates that `path` is a safe destination directory (not empty, not relative, not a drive root or OS dir).
pub fn validate_install_dir(path: &Path) -> Result<(), String> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(
            "Thư mục cài đặt không được để trống / Install directory cannot be empty.".into(),
        );
    }
    if !path.is_absolute() {
        return Err(format!(
            "Đường dẫn cài đặt phải là đường dẫn tuyệt đối / Install path must be absolute: {}",
            path.display()
        ));
    }
    if path.parent().is_none() {
        return Err(format!(
            "Không thể cài đặt trực tiếp vào ổ đĩa gốc / Cannot install directly into drive root: {}",
            path.display()
        ));
    }
    let norm = trimmed.trim_end_matches(['\\', '/']).to_ascii_lowercase();
    let forbidden = [
        r"c:\windows",
        r"c:\windows\system32",
        r"c:\windows\syswow64",
        r"c:\program files",
        r"c:\program files (x86)",
        r"c:\programdata",
        r"c:\users",
    ];
    if forbidden.contains(&norm.as_str()) {
        return Err(format!(
            "Từ chối thư mục hệ thống không an toàn / Refusing unsafe system directory: {}",
            path.display()
        ));
    }
    Ok(())
}

/// Validates that `path` is safe to delete during uninstall: must pass `validate_install_dir`
/// AND either not exist, be empty, or contain a known MinPDF binary marker.
pub fn validate_uninstall_dir(path: &Path) -> Result<(), String> {
    validate_install_dir(path)?;
    if !path.exists() {
        return Ok(());
    }
    let has_marker = path.join("MinPDF.exe").is_file()
        || path.join("MinPDF-Uninstall.exe").is_file()
        || path.join("MinPDF.Setup.exe").is_file()
        || path.join("pdfium.dll").is_file();
    if has_marker {
        return Ok(());
    }
    let is_empty = fs::read_dir(path)
        .map(|mut it| it.next().is_none())
        .unwrap_or(false);
    if is_empty {
        return Ok(());
    }
    Err(format!(
        "Từ chối xóa thư mục không chứa MinPDF Studio / Refusing to delete directory without MinPDF binaries: {}",
        path.display()
    ))
}

pub fn resolve_self_dir() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(windows)]
pub fn detect_existing_install() -> Option<ExistingInstall> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    for (root, scope) in [
        (HKEY_CURRENT_USER, InstallScope::CurrentUser),
        (HKEY_LOCAL_MACHINE, InstallScope::AllUsers),
    ] {
        let hk = RegKey::predef(root);
        if let Ok(sub) = hk.open_subkey(UNINSTALL_SUBKEY) {
            let loc: String = sub.get_value("InstallLocation").unwrap_or_default();
            let ver: String = sub
                .get_value("DisplayVersion")
                .unwrap_or_else(|_| "2.0.0".into());
            let p = PathBuf::from(&loc);
            if !loc.is_empty() && p.join("MinPDF.exe").is_file() {
                return Some(ExistingInstall {
                    version: ver,
                    location: p,
                    scope,
                });
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub fn detect_existing_install() -> Option<ExistingInstall> {
    None
}

#[cfg(windows)]
pub fn is_running_as_admin() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elev as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elev.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
pub fn is_running_as_admin() -> bool {
    false
}

pub fn requires_elevation(scope: InstallScope, target: &Path) -> bool {
    if is_running_as_admin() {
        return false;
    }
    if scope == InstallScope::AllUsers || infer_scope_from_path(target) == InstallScope::AllUsers {
        return true;
    }
    // Check writability of nearest existing parent
    let mut cur = target;
    while !cur.exists() {
        if let Some(p) = cur.parent() {
            cur = p;
        } else {
            break;
        }
    }
    if cur.exists() {
        let probe = cur.join(".minpdf_write_probe");
        if fs::write(&probe, b"ok").is_ok() {
            let _ = fs::remove_file(&probe);
            return false;
        }
        return true;
    }
    false
}

#[cfg(windows)]
pub fn query_drive_free_text(target: &Path, vi: bool) -> String {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let root = target
        .ancestors()
        .last()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| r"C:\".to_string());
    let wide: Vec<u16> = OsStr::new(&root).encode_wide().chain(Some(0)).collect();
    let mut free_avail: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_avail,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    let free_str = if ok != 0 {
        if free_avail >= 1024 * 1024 * 1024 {
            format!("{:.1} GB", free_avail as f64 / (1024.0 * 1024.0 * 1024.0))
        } else {
            format!("{} MB", free_avail / (1024 * 1024))
        }
    } else {
        "—".to_string()
    };

    if vi {
        format!("Cần ~{ESTIMATED_SIZE_MB} MB  •  Còn trống {free_str}")
    } else {
        format!("Requires ~{ESTIMATED_SIZE_MB} MB  •  {free_str} free")
    }
}

#[cfg(not(windows))]
pub fn query_drive_free_text(_target: &Path, _vi: bool) -> String {
    format!("~{ESTIMATED_SIZE_MB} MB")
}

pub fn build_elevated_install_args(opts: &InstallOptions, silent: bool, relaunch: bool) -> String {
    let mut parts = vec![
        "--elevated".to_string(),
        "--payload-dir".to_string(),
        quote_windows_arg(&opts.payload_dir.to_string_lossy()),
        "--install-dir".to_string(),
        quote_windows_arg(&opts.install_dir.to_string_lossy()),
        "--scope".to_string(),
        if opts.scope == InstallScope::AllUsers {
            "machine".to_string()
        } else {
            "user".to_string()
        },
        "--desktop".to_string(),
        opts.create_desktop_shortcut.to_string(),
        "--assoc".to_string(),
        opts.register_pdf_association.to_string(),
        "--context-menu".to_string(),
        opts.register_context_menu.to_string(),
        "--lang".to_string(),
        if opts.vi { "vi" } else { "en" }.to_string(),
    ];
    if silent {
        parts.push("--silent".to_string());
    }
    if relaunch {
        parts.push("--relaunch".to_string());
    }
    parts.join(" ")
}

pub fn build_elevated_uninstall_args(
    target_dir: &Path,
    scope: InstallScope,
    remove_data: bool,
    silent: bool,
    vi: bool,
) -> String {
    let mut parts = vec![
        "--elevated".to_string(),
        "--uninstall".to_string(),
        "--install-dir".to_string(),
        quote_windows_arg(&target_dir.to_string_lossy()),
        "--scope".to_string(),
        if scope == InstallScope::AllUsers {
            "machine".to_string()
        } else {
            "user".to_string()
        },
        "--lang".to_string(),
        if vi { "vi" } else { "en" }.to_string(),
    ];
    if remove_data {
        parts.push("--remove-data".to_string());
    }
    if silent {
        parts.push("--silent".to_string());
    }
    parts.join(" ")
}

#[cfg(windows)]
fn shell_execute_runas(exe: &Path, args: &str) -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = OsStr::new("runas").encode_wide().chain(Some(0)).collect();
    let file: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    let params: Vec<u16> = OsStr::new(args).encode_wide().chain(Some(0)).collect();

    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    (res as isize) > 32
}

#[cfg(windows)]
pub fn relaunch_elevated(opts: &InstallOptions, silent: bool, relaunch: bool) -> bool {
    let Ok(self_exe) = env::current_exe() else {
        return false;
    };
    let args = build_elevated_install_args(opts, silent, relaunch);
    shell_execute_runas(&self_exe, &args)
}

#[cfg(not(windows))]
pub fn relaunch_elevated(_opts: &InstallOptions, _silent: bool, _relaunch: bool) -> bool {
    false
}

#[cfg(windows)]
pub fn relaunch_uninstall_elevated(
    target_dir: &Path,
    scope: InstallScope,
    remove_data: bool,
    silent: bool,
    vi: bool,
) -> bool {
    let Ok(self_exe) = env::current_exe() else {
        return false;
    };
    let args = build_elevated_uninstall_args(target_dir, scope, remove_data, silent, vi);
    shell_execute_runas(&self_exe, &args)
}

#[cfg(not(windows))]
pub fn relaunch_uninstall_elevated(
    _target_dir: &Path,
    _scope: InstallScope,
    _remove_data: bool,
    _silent: bool,
    _vi: bool,
) -> bool {
    false
}

/// Hands off uninstall execution to a temporary copy so the installed directory has ZERO locked files.
/// Returns `Ok(None)` if not running inside `target_dir`, or `Ok(Some(exit_code))` when handed off
/// (for `silent == true`, waits for completion and returns the real exit code).
pub fn try_spawn_temp_uninstaller(
    target_dir: &Path,
    scope: InstallScope,
    remove_data: bool,
    silent: bool,
    vi: bool,
) -> Result<Option<i32>, String> {
    let self_dir = resolve_self_dir();
    let same = fs::canonicalize(&self_dir)
        .ok()
        .zip(fs::canonicalize(target_dir).ok())
        .map(|(a, b)| a == b)
        .unwrap_or_else(|| {
            self_dir
                .to_string_lossy()
                .eq_ignore_ascii_case(&target_dir.to_string_lossy())
        });
    if !same {
        return Ok(None);
    }

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(1);
    let temp_dir = env::temp_dir().join(format!("MinPDF-Uninstall-{stamp}"));
    fs::create_dir_all(&temp_dir).map_err(|e| format!("Failed creating temp dir: {e}"))?;

    let self_exe = env::current_exe().map_err(|e| e.to_string())?;
    let temp_exe = temp_dir.join("MinPDF-Uninstall.exe");
    fs::copy(&self_exe, &temp_exe)
        .map_err(|e| format!("Failed copying uninstaller to temp: {e}"))?;

    let mut args = vec![
        "--uninstall-from-temp".to_string(),
        "--install-dir".to_string(),
        target_dir.to_string_lossy().to_string(),
        "--scope".to_string(),
        if scope == InstallScope::AllUsers {
            "machine".to_string()
        } else {
            "user".to_string()
        },
        "--lang".to_string(),
        if vi { "vi" } else { "en" }.to_string(),
    ];
    if remove_data {
        args.push("--remove-data".to_string());
    }
    if silent {
        args.push("--silent".to_string());
    }

    let mut child = Command::new(&temp_exe)
        .args(&args)
        .spawn()
        .map_err(|e| format!("Failed spawning temp uninstaller: {e}"))?;
    if silent {
        let status = child
            .wait()
            .map_err(|e| format!("Failed waiting for temp uninstaller: {e}"))?;
        Ok(Some(status.code().unwrap_or(1)))
    } else {
        Ok(Some(0))
    }
}

/// Builds a `cmd.exe /c` raw command string that safely deletes a temporary MinPDF directory
/// even when the user profile path contains spaces.
pub fn build_cmd_rmdir_raw_arg(dir: &Path) -> Option<String> {
    let raw = dir.to_string_lossy();
    if raw.is_empty() || raw.contains('"') || raw.contains('\r') || raw.contains('\n') {
        return None;
    }
    Some(format!(
        "/c \"ping 127.0.0.1 -n 3 > nul & rmdir /s /q \"{raw}\" > nul 2>&1\""
    ))
}

/// Schedules deferred cleanup of a temporary `MinPDF-Setup-*` or `MinPDF-Uninstall-*` directory
/// located inside the OS temp folder (e.g., after an elevated UAC child finishes).
pub fn schedule_dir_cleanup(dir: &Path) {
    let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if !name.starts_with("MinPDF-Uninstall-") && !name.starts_with("MinPDF-Setup-") {
        return;
    }
    let temp_root = env::temp_dir();
    let in_temp = dir.parent().is_some_and(|p| {
        p == temp_root
            || fs::canonicalize(p)
                .ok()
                .zip(fs::canonicalize(&temp_root).ok())
                .is_some_and(|(a, b)| a == b)
    });
    if !in_temp {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Some(raw_cmd) = build_cmd_rmdir_raw_arg(dir) {
            let _ = Command::new("cmd.exe")
                .raw_arg(raw_cmd)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }
    }
}

pub fn schedule_temp_self_cleanup() {
    let self_dir = resolve_self_dir();
    schedule_dir_cleanup(&self_dir);
}

#[allow(dead_code)]
pub fn run_install_blocking(opts: &InstallOptions) -> Result<u64, String> {
    run_install_blocking_with_progress(opts, |_| {})
}

pub fn run_install_blocking_with_progress<F>(
    opts: &InstallOptions,
    mut on_progress: F,
) -> Result<u64, String>
where
    F: FnMut(f32),
{
    validate_install_dir(&opts.install_dir)?;
    on_progress(8.0);

    // 1. Gracefully close running MinPDF.exe instances before overwriting
    close_running_minpdf();
    on_progress(18.0);

    // 2. Prepare destination folder
    fs::create_dir_all(&opts.install_dir)
        .map_err(|e| format!("Không thể tạo thư mục cài đặt: {e}"))?;

    // 3. Collect payload files cleanly (renaming MinPDF.Setup.exe -> MinPDF-Uninstall.exe!)
    let entries = fs::read_dir(&opts.payload_dir).map_err(|e| {
        format!(
            "Không thể đọc gói cài đặt ({}): {e}",
            opts.payload_dir.display()
        )
    })?;

    let mut copy_plan: Vec<(PathBuf, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let src = entry.path();
        if !src.is_file() {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().to_string();
        if fname.eq_ignore_ascii_case(".ready") || fname.to_ascii_lowercase().ends_with(".pdb") {
            continue;
        }
        let dst_name = if fname.eq_ignore_ascii_case("MinPDF.Setup.exe") {
            "MinPDF-Uninstall.exe".to_string()
        } else {
            fname
        };
        copy_plan.push((src, opts.install_dir.join(&dst_name)));
    }

    if copy_plan.is_empty() {
        return Err(
            "Gói cài đặt không chứa tệp hợp lệ / Payload directory contains no files.".into(),
        );
    }

    // 4. Backup any existing files to `.minpdf_bak` and copy with automatic rollback on failure
    let mut backups: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut created_new: Vec<PathBuf> = Vec::new();
    let mut total_bytes: u64 = 0;

    let rollback = |backups: &[(PathBuf, PathBuf)], created_new: &[PathBuf]| {
        for p in created_new {
            let _ = fs::remove_file(p);
        }
        for (orig, bak) in backups {
            let _ = fs::remove_file(orig);
            let _ = fs::rename(bak, orig);
        }
    };

    let plan_len = copy_plan.len().max(1) as f32;
    let mut copied_main_exe = false;
    for (idx, (src, dst)) in copy_plan.iter().enumerate() {
        if dst
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("MinPDF.exe"))
        {
            copied_main_exe = true;
        }
        if dst.is_file() {
            let mut bak_os = dst.as_os_str().to_os_string();
            bak_os.push(".minpdf_bak");
            let bak = PathBuf::from(bak_os);
            let _ = fs::remove_file(&bak);
            if let Err(e) = fs::rename(dst, &bak) {
                rollback(&backups, &created_new);
                return Err(format!(
                    "Không thể sao lưu tệp cũ {} trước khi ghi đè: {e}",
                    dst.display()
                ));
            }
            backups.push((dst.clone(), bak));
        } else {
            created_new.push(dst.clone());
        }

        if let Err(e) = copy_with_retry(src, dst) {
            rollback(&backups, &created_new);
            return Err(e);
        }
        if let Ok(meta) = fs::metadata(dst) {
            total_bytes += meta.len();
        }
        let pct = 20.0 + ((idx + 1) as f32 / plan_len) * 62.0;
        on_progress(pct);
    }

    let main_exe = opts.install_dir.join("MinPDF.exe");
    if !copied_main_exe || !main_exe.is_file() {
        rollback(&backups, &created_new);
        return Err(format!("Xác thực thất bại: thiếu {}", main_exe.display()));
    }

    // 5. Register Windows integrations
    on_progress(88.0);
    #[cfg(windows)]
    if let Err(e) = register_windows_integrations(opts, total_bytes) {
        rollback(&backups, &created_new);
        return Err(e);
    }

    // 6. Clean up temporary backups now that install succeeded
    for (_, bak) in &backups {
        let _ = fs::remove_file(bak);
    }
    on_progress(100.0);

    Ok(total_bytes)
}

#[allow(dead_code)]
pub fn run_uninstall_blocking(
    install_dir: &Path,
    scope: InstallScope,
    remove_user_data: bool,
) -> Result<(), String> {
    run_uninstall_blocking_with_progress(install_dir, scope, remove_user_data, |_| {})
}

pub fn run_uninstall_blocking_with_progress<F>(
    install_dir: &Path,
    scope: InstallScope,
    remove_user_data: bool,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(f32),
{
    validate_uninstall_dir(install_dir)?;
    on_progress(12.0);
    close_running_minpdf();
    on_progress(28.0);

    #[cfg(windows)]
    unregister_windows_integrations(scope);
    on_progress(52.0);

    if install_dir.exists() {
        let mut last_err = None;
        for _ in 0..6 {
            match fs::remove_dir_all(install_dir) {
                Ok(()) => {
                    last_err = None;
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                    thread::sleep(Duration::from_millis(250));
                }
            }
        }
        if let Some(e) = last_err {
            return Err(format!(
                "Không thể xóa hoàn toàn thư mục cài đặt {}: {e}",
                install_dir.display()
            ));
        }
    }
    on_progress(80.0);

    // Clean OTA update download cache
    let _ = fs::remove_dir_all(env::temp_dir().join("MinPDF-Update"));

    if remove_user_data {
        if let Some(cfg) = dirs::config_dir() {
            let _ = fs::remove_dir_all(cfg.join("MinPDF"));
        }
        if let Some(local) = dirs::data_local_dir() {
            let _ = fs::remove_dir_all(local.join("MinPDF"));
        }
    }
    on_progress(100.0);

    Ok(())
}

fn close_running_minpdf() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        // 1. Polite close (sends WM_CLOSE without /F so MinPDF can flush/exit cleanly)
        let polite = Command::new("taskkill")
            .args(["/IM", "MinPDF.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        // Exit code 0 means a running instance was found & signaled; wait up to 2.4s before escalating to /F.
        if polite.is_ok_and(|o| o.status.success()) {
            for _ in 0..8 {
                thread::sleep(Duration::from_millis(300));
                let check = Command::new("tasklist")
                    .args(["/FI", "IMAGENAME eq MinPDF.exe", "/NH"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output();
                if let Ok(out) = check {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    if !stdout.to_ascii_lowercase().contains("minpdf.exe") {
                        return;
                    }
                }
            }
            // Still alive after graceful timeout -> force terminate so file copy won't fail.
            let _ = Command::new("taskkill")
                .args(["/IM", "MinPDF.exe", "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            thread::sleep(Duration::from_millis(250));
        }
    }
}

fn copy_with_retry(src: &Path, dst: &Path) -> Result<(), String> {
    let mut last = String::new();
    for attempt in 0..5 {
        match fs::copy(src, dst) {
            Ok(_) => return Ok(()),
            Err(e) => {
                last = format!("Copy {} -> {} failed: {e}", src.display(), dst.display());
                thread::sleep(Duration::from_millis(160 * (attempt + 1)));
            }
        }
    }
    Err(last)
}

#[cfg(windows)]
fn create_lnk(
    shortcut_path: &Path,
    target_exe: &Path,
    work_dir: &Path,
    vi: bool,
) -> Result<(), String> {
    if let Some(parent) = shortcut_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut sl =
        mslnk::ShellLink::new(target_exe).map_err(|e| format!("Failed creating ShellLink: {e}"))?;
    sl.set_working_dir(Some(work_dir.to_string_lossy().to_string()));
    sl.set_icon_location(Some(target_exe.to_string_lossy().to_string()));
    sl.set_name(Some(if vi {
        "MinPDF Studio — Trình đọc & chỉnh sửa PDF Native".to_string()
    } else {
        "MinPDF Studio — Pure Rust Native PDF Reader & Editor".to_string()
    }));
    sl.create_lnk(shortcut_path)
        .map_err(|e| format!("Failed saving shortcut {}: {e}", shortcut_path.display()))
}

#[cfg(windows)]
fn register_windows_integrations(opts: &InstallOptions, total_bytes: u64) -> Result<(), String> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    let exe = opts.install_dir.join("MinPDF.exe");
    let uninst = opts.install_dir.join("MinPDF-Uninstall.exe");
    let exe_str = exe.to_string_lossy().to_string();
    let uninst_str = uninst.to_string_lossy().to_string();
    let root = RegKey::predef(if opts.scope == InstallScope::AllUsers {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    });

    let scope_arg = if opts.scope == InstallScope::AllUsers {
        "machine"
    } else {
        "user"
    };
    let dir_arg = quote_windows_arg(&opts.install_dir.to_string_lossy());
    let uninst_quoted = quote_windows_arg(&uninst_str);

    // 1. Start Menu shortcut
    if opts.create_start_menu_shortcut {
        let start_root = if opts.scope == InstallScope::AllUsers {
            PathBuf::from(env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into()))
                .join(r"Microsoft\Windows\Start Menu\Programs")
        } else {
            PathBuf::from(env::var("APPDATA").unwrap_or_default())
                .join(r"Microsoft\Windows\Start Menu\Programs")
        };
        let lnk = start_root.join(PRODUCT_NAME).join("MinPDF.lnk");
        let _ = create_lnk(&lnk, &exe, &opts.install_dir, opts.vi);
    }

    // 2. Desktop shortcut
    if opts.create_desktop_shortcut {
        let desktop = if opts.scope == InstallScope::AllUsers {
            PathBuf::from(env::var("PUBLIC").unwrap_or_else(|_| r"C:\Users\Public".into()))
                .join("Desktop")
        } else {
            dirs::desktop_dir().unwrap_or_else(|| PathBuf::from(r"C:\Users\Public\Desktop"))
        };
        let _ = create_lnk(
            &desktop.join("MinPDF.lnk"),
            &exe,
            &opts.install_dir,
            opts.vi,
        );
    }

    // 3. Apps & Features Uninstall entry (explicit --scope & --install-dir for reliable UAC/uninstall)
    if opts.register_apps_and_features {
        if let Ok((key, _)) = root.create_subkey(UNINSTALL_SUBKEY) {
            let _ = key.set_value("DisplayName", &format!("{PRODUCT_NAME} {PRODUCT_VERSION}"));
            let _ = key.set_value("DisplayVersion", &PRODUCT_VERSION);
            let _ = key.set_value("Publisher", &"MinStudio · Quốc Minh");
            let _ = key.set_value("DisplayIcon", &format!("\"{exe_str}\",0"));
            let _ = key.set_value(
                "InstallLocation",
                &opts.install_dir.to_string_lossy().to_string(),
            );
            let _ = key.set_value("EstimatedSize", &((total_bytes / 1024).max(1024) as u32));
            let _ = key.set_value("NoModify", &1u32);
            let _ = key.set_value("NoRepair", &1u32);
            let _ = key.set_value(
                "UninstallString",
                &format!("{uninst_quoted} --uninstall --scope {scope_arg} --install-dir {dir_arg}"),
            );
            let _ = key.set_value(
                "QuietUninstallString",
                &format!(
                    "{uninst_quoted} --uninstall --silent --scope {scope_arg} --install-dir {dir_arg}"
                ),
            );
        }
    }

    // 4. .pdf File Association
    if opts.register_pdf_association {
        if let Ok((prog, _)) = root.create_subkey(format!(r"Software\Classes\{PROG_ID}")) {
            let prog_desc = if opts.vi {
                "Tài liệu PDF (MinPDF Studio)"
            } else {
                "PDF Document (MinPDF Studio)"
            };
            let _ = prog.set_value("", &prog_desc);
            if let Ok((ic, _)) = prog.create_subkey("DefaultIcon") {
                let _ = ic.set_value("", &format!("\"{exe_str}\",0"));
            }
            if let Ok((cmd, _)) = prog.create_subkey(r"shell\open\command") {
                let _ = cmd.set_value("", &format!("\"{exe_str}\" \"%1\""));
            }
        }
        if let Ok((ow, _)) = root.create_subkey(r"Software\Classes\.pdf\OpenWithProgids") {
            let _ = ow.set_value(PROG_ID, &"");
        }
        if let Ok((cap, _)) = root.create_subkey(CAPABILITIES_SUBKEY) {
            let _ = cap.set_value("ApplicationName", &PRODUCT_NAME);
            let _ = cap.set_value(
                "ApplicationDescription",
                &"MinPDF Studio — Pure Rust Native PDF Studio",
            );
            if let Ok((fa, _)) = cap.create_subkey("FileAssociations") {
                let _ = fa.set_value(".pdf", &PROG_ID);
            }
        }
        if let Ok((ra, _)) = root.create_subkey(r"Software\RegisteredApplications") {
            let _ = ra.set_value(PRODUCT_NAME, &CAPABILITIES_SUBKEY);
        }
    }

    // 5. Explorer right-click context menu
    if opts.register_context_menu {
        if let Ok((ctx, _)) = root.create_subkey(CTX_MENU_SUBKEY) {
            let ctx_label = if opts.vi {
                "Mở bằng MinPDF"
            } else {
                "Open with MinPDF"
            };
            let _ = ctx.set_value("", &ctx_label);
            let _ = ctx.set_value("Icon", &format!("\"{exe_str}\",0"));
            if let Ok((cmd, _)) = ctx.create_subkey("command") {
                let _ = cmd.set_value("", &format!("\"{exe_str}\" \"%1\""));
            }
        }
    }

    notify_shell_assoc_changed();
    Ok(())
}

#[cfg(windows)]
fn unregister_windows_integrations(scope: InstallScope) {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    let desktop = if scope == InstallScope::AllUsers {
        PathBuf::from(env::var("PUBLIC").unwrap_or_else(|_| r"C:\Users\Public".into()))
            .join("Desktop")
    } else {
        dirs::desktop_dir().unwrap_or_else(|| PathBuf::from(r"C:\Users\Public\Desktop"))
    };
    let _ = fs::remove_file(desktop.join("MinPDF.lnk"));

    let start_root = if scope == InstallScope::AllUsers {
        PathBuf::from(env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into()))
            .join(r"Microsoft\Windows\Start Menu\Programs")
    } else {
        PathBuf::from(env::var("APPDATA").unwrap_or_default())
            .join(r"Microsoft\Windows\Start Menu\Programs")
    };
    let _ = fs::remove_dir_all(start_root.join(PRODUCT_NAME));

    let root = RegKey::predef(if scope == InstallScope::AllUsers {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    });
    let _ = root.delete_subkey_all(UNINSTALL_SUBKEY);
    let _ = root.delete_subkey_all(format!(r"Software\Classes\{PROG_ID}"));
    let _ = root.delete_subkey_all(CTX_MENU_SUBKEY);
    let _ = root.delete_subkey_all(r"Software\MinPDF");
    if let Ok(ow) = root.open_subkey_with_flags(
        r"Software\Classes\.pdf\OpenWithProgids",
        winreg::enums::KEY_WRITE,
    ) {
        let _ = ow.delete_value(PROG_ID);
    }
    if let Ok(ra) =
        root.open_subkey_with_flags(r"Software\RegisteredApplications", winreg::enums::KEY_WRITE)
    {
        let _ = ra.delete_value(PRODUCT_NAME);
    }

    notify_shell_assoc_changed();
}

#[cfg(windows)]
fn notify_shell_assoc_changed() {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{tr, SetupCliArgs};

    #[test]
    fn cli_parser_and_i18n_have_zero_webview2_strings() {
        let args: Vec<String> = [
            "/silent",
            "--relaunch",
            "--lang",
            "en",
            "--install-dir",
            r"D:\Apps\MinPDF",
            "--scope",
            "machine",
            "--desktop",
            "false",
            "--payload-sha256",
            "a1b2c3d4e5f6",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let parsed = SetupCliArgs::parse(&args);
        assert!(parsed.silent);
        assert!(parsed.relaunch);
        assert_eq!(parsed.lang_vi, Some(false));
        assert_eq!(parsed.scope, Some(InstallScope::AllUsers));
        assert_eq!(parsed.create_desktop, Some(false));
        assert_eq!(parsed.payload_sha256.as_deref(), Some("a1b2c3d4e5f6"));

        for key in [
            "VersionBadge",
            "HeroTagline",
            "InstallHeading",
            "SubtitleExpress",
            "InstallNow",
            "ScopeUser",
            "ScopeMachine",
            "DoneTitle",
            "UninstallTitle",
        ] {
            let vi = tr(key, true);
            let en = tr(key, false);
            assert!(!vi.is_empty());
            assert!(!en.is_empty());
            assert!(!vi.to_ascii_lowercase().contains("webview2"));
            assert!(!en.to_ascii_lowercase().contains("webview2"));
        }
    }

    #[test]
    fn quote_windows_arg_escapes_spaces_quotes_and_trailing_backslashes() {
        assert_eq!(quote_windows_arg(r"D:\Apps\MinPDF"), r"D:\Apps\MinPDF");
        assert_eq!(
            quote_windows_arg(r"C:\Program Files\MinPDF"),
            r#""C:\Program Files\MinPDF""#
        );
        assert_eq!(
            quote_windows_arg(r"C:\Program Files\MinPDF\"),
            r#""C:\Program Files\MinPDF\\""#
        );
        assert_eq!(quote_windows_arg(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quote_windows_arg(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(quote_windows_arg(""), r#""""#);
    }

    #[test]
    fn validate_dirs_reject_unsafe_paths_and_non_minpdf_uninstall_targets() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(validate_install_dir(Path::new("")).is_err());
        assert!(validate_install_dir(Path::new("relative/dir")).is_err());
        assert!(validate_install_dir(Path::new(r"C:\")).is_err());
        assert!(validate_install_dir(Path::new(r"C:\Windows")).is_err());
        assert!(validate_install_dir(Path::new(r"C:\Program Files")).is_err());
        assert!(validate_install_dir(&tmp.path().join("MinPDF")).is_ok());

        // Non-empty directory without MinPDF binaries must be rejected for uninstall
        let foreign = tmp.path().join("ForeignApp");
        fs::create_dir_all(&foreign).unwrap();
        fs::write(foreign.join("important.docx"), b"user doc").unwrap();
        assert!(validate_uninstall_dir(&foreign).is_err());

        // Directory with MinPDF.exe marker is accepted
        fs::write(foreign.join("MinPDF.exe"), b"binary").unwrap();
        assert!(validate_uninstall_dir(&foreign).is_ok());
    }

    #[test]
    fn install_rolls_back_existing_files_if_minpdf_exe_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let payload = tmp.path().join("payload");
        let target = tmp.path().join("target");
        fs::create_dir_all(&payload).unwrap();
        fs::create_dir_all(&target).unwrap();

        // Pre-existing valid installation
        fs::write(target.join("pdfium.dll"), b"OLD-PDFIUM").unwrap();
        fs::write(target.join("MinPDF.exe"), b"OLD-APP").unwrap();

        // Broken payload (has pdfium.dll, missing MinPDF.exe!)
        fs::write(payload.join("pdfium.dll"), b"NEW-PDFIUM").unwrap();

        let opts = InstallOptions {
            payload_dir: payload,
            install_dir: target.clone(),
            scope: InstallScope::CurrentUser,
            create_desktop_shortcut: false,
            create_start_menu_shortcut: false,
            register_pdf_association: false,
            register_context_menu: false,
            register_apps_and_features: false,
            vi: true,
        };
        let mut progress_seen = Vec::new();
        let res = run_install_blocking_with_progress(&opts, |p| progress_seen.push(p));
        assert!(res.is_err(), "Missing MinPDF.exe must fail validation");
        assert!(progress_seen.len() >= 2);
        // Existing files must be restored verbatim by rollback!
        assert_eq!(fs::read(target.join("pdfium.dll")).unwrap(), b"OLD-PDFIUM");
        assert_eq!(fs::read(target.join("MinPDF.exe")).unwrap(), b"OLD-APP");
    }

    #[test]
    fn build_cmd_rmdir_raw_arg_handles_spaces_in_username() {
        let p = Path::new(r"C:\Users\Quoc Minh\AppData\Local\Temp\MinPDF-Uninstall-123");
        let raw = build_cmd_rmdir_raw_arg(p).unwrap();
        assert!(raw.contains(r#""C:\Users\Quoc Minh\AppData\Local\Temp\MinPDF-Uninstall-123""#));
        assert!(build_cmd_rmdir_raw_arg(Path::new("bad\"quote")).is_none());
    }

    #[test]
    fn cli_parser_supports_slash_silent_uninstall_dir_and_lang_vi() {
        let args: Vec<String> = [
            "MinPDF.Setup.exe",
            "/silent",
            "--uninstall",
            "--lang",
            "vi",
            "--scope",
            "user",
            "--dir",
            r"D:\Custom\MinPDF",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let parsed = SetupCliArgs::parse(&args);
        assert!(parsed.silent);
        assert!(parsed.uninstall);
        assert_eq!(parsed.lang_vi, Some(true));
        assert_eq!(parsed.scope, Some(InstallScope::CurrentUser));
        assert_eq!(parsed.install_dir, Some(PathBuf::from(r"D:\Custom\MinPDF")));
    }

    #[test]
    fn quote_windows_arg_handles_tabs_and_multiple_backslashes() {
        assert_eq!(quote_windows_arg("a\tb"), "\"a\tb\"");
        assert_eq!(quote_windows_arg(r#"foo\\"#), r#"foo\\"#);
        assert_eq!(quote_windows_arg(r#"foo bar\\"#), r#""foo bar\\\\""#);
    }

    #[test]
    fn validate_install_dir_rejects_system_roots_and_accepts_subfolders() {
        assert!(validate_install_dir(Path::new(r"C:\ProgramData")).is_err());
        assert!(validate_install_dir(Path::new(r"C:\Users")).is_err());
        assert!(validate_install_dir(Path::new(r"D:\Tools\MinPDF Studio")).is_ok());
    }

    #[test]
    fn validate_uninstall_dir_accepts_setup_exe_marker_and_rejects_drive_root() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(validate_uninstall_dir(Path::new(r"C:\")).is_err());
        let dir = tmp.path().join("MinPDFMarker");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("MinPDF.Setup.exe"), b"setup").unwrap();
        assert!(validate_uninstall_dir(&dir).is_ok());
    }

    #[test]
    fn install_succeeds_cleanly_when_payload_has_minpdf_exe_and_pdfium() {
        let tmp = tempfile::tempdir().unwrap();
        let payload = tmp.path().join("payload");
        let target = tmp.path().join("install_ok");
        fs::create_dir_all(&payload).unwrap();
        fs::write(payload.join("MinPDF.exe"), b"MINPDF-BIN").unwrap();
        fs::write(payload.join("pdfium.dll"), b"PDFIUM-DLL").unwrap();

        let opts = InstallOptions {
            payload_dir: payload,
            install_dir: target.clone(),
            scope: InstallScope::CurrentUser,
            create_desktop_shortcut: false,
            create_start_menu_shortcut: false,
            register_pdf_association: false,
            register_context_menu: false,
            register_apps_and_features: false,
            vi: false,
        };
        let mut last_pct = 0.0_f32;
        run_install_blocking_with_progress(&opts, |p| last_pct = p).expect("clean install");
        assert!(last_pct >= 0.99);
        assert_eq!(fs::read(target.join("MinPDF.exe")).unwrap(), b"MINPDF-BIN");
        assert_eq!(fs::read(target.join("pdfium.dll")).unwrap(), b"PDFIUM-DLL");
    }

    #[test]
    fn build_cmd_rmdir_raw_arg_rejects_control_chars_and_handles_parens() {
        assert!(build_cmd_rmdir_raw_arg(Path::new("C:\\bad\nnewline")).is_none());
        let p = Path::new(r"C:\Program Files (x86)\MinPDF");
        let arg = build_cmd_rmdir_raw_arg(p).unwrap();
        assert!(arg.contains(r#""C:\Program Files (x86)\MinPDF""#));
    }
}
