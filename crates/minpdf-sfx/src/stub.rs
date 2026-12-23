#![cfg_attr(windows, windows_subsystem = "windows")]

use minpdf_sfx::format::{read_footer, verify_and_extract};
use std::env;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum size of `%TEMP%\MinPDF-Setup.log` before rotation (256 KiB).
const MAX_LOG_BYTES: u64 = 256 * 1024;

/// Strips internal SFX flags from user arguments and appends stub-owned flags LAST
/// so user-supplied arguments cannot spoof `--payload-dir`, `--source-exe`, or `--payload-sha256`.
fn build_setup_args(
    user_args: &[OsString],
    temp_root: &Path,
    self_exe: &Path,
    short_hex: &str,
) -> Vec<OsString> {
    let mut out = Vec::with_capacity(user_args.len() + 6);
    let mut i = 0usize;
    while i < user_args.len() {
        let low = user_args[i].to_string_lossy().to_ascii_lowercase();
        if matches!(
            low.as_str(),
            "--payload-dir" | "--source-exe" | "--payload-sha256"
        ) {
            // Skip both the spoofed flag and its value argument.
            i += 2;
            continue;
        }
        if low.starts_with("--payload-dir=")
            || low.starts_with("--source-exe=")
            || low.starts_with("--payload-sha256=")
        {
            i += 1;
            continue;
        }
        out.push(user_args[i].clone());
        i += 1;
    }
    // Append stub-authoritative internal flags LAST so they always win.
    out.push(OsString::from("--payload-dir"));
    out.push(temp_root.as_os_str().to_os_string());
    out.push(OsString::from("--source-exe"));
    out.push(self_exe.as_os_str().to_os_string());
    out.push(OsString::from("--payload-sha256"));
    out.push(OsString::from(short_hex));
    out
}

/// Exit code returned by `MinPDF.Setup.exe` if it handed off to an elevated UAC child asynchronously
/// without waiting, signaling the stub NOT to delete the temp payload dir prematurely.
const EXIT_ELEVATION_HANDOFF: i32 = 99;

fn main() {
    let user_args: Vec<OsString> = env::args_os().skip(1).collect();
    let is_silent = user_args.iter().any(|a| {
        let s = a.to_string_lossy();
        s.eq_ignore_ascii_case("--silent")
            || s.eq_ignore_ascii_case("/s")
            || s.eq_ignore_ascii_case("/silent")
            || s.eq_ignore_ascii_case("-s")
    });

    match run(&user_args) {
        Ok(code) => std::process::exit(code),
        Err(msg) => {
            log_error(&msg);
            if !is_silent {
                show_error_dialog("MinPDF Studio Setup", &msg);
            }
            std::process::exit(1);
        }
    }
}

/// Creates a fresh, non-predictable, exclusively-owned temp directory per run
/// to defeat pre-planted directory junctions, DLL hijacking, and double-click races.
fn create_exclusive_temp_dir(short_hash: &str) -> Result<PathBuf, String> {
    let base_temp = env::temp_dir();
    let pid = std::process::id();
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
        ^ ((pid as u64) << 32);

    for _ in 0..32 {
        // Simple SplitMix64 step for unique per-run nonce
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;

        let candidate = base_temp.join(format!("MinPDF-Setup-{short_hash}-{pid}-{z:08x}"));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "Unable to create temporary installer directory ({}): {e}",
                    candidate.display()
                ));
            }
        }
    }

    Err("Failed to allocate unique temporary extraction folder after 32 attempts".to_string())
}

fn run(user_args: &[OsString]) -> Result<i32, String> {
    let self_exe = env::current_exe()
        .map_err(|e| format!("Unable to locate installer executable path: {e}"))?;
    let footer = read_footer(&self_exe).map_err(|e| {
        format!(
            "Installer package is corrupted or incomplete download.\nTệp cài đặt bị hỏng hoặc chưa hoàn tất tải xuống.\n\nDetail: {e}"
        )
    })?;

    let temp_root = create_exclusive_temp_dir(&footer.short_hex())?;
    let setup_exe = temp_root.join("MinPDF.Setup.exe");

    if let Err(e) = verify_and_extract(&self_exe, &footer, &temp_root) {
        let _ = fs::remove_dir_all(&temp_root);
        return Err(format!(
            "Installer SHA-256 verification or extraction failed. Please download again.\nKhông thể giải nén gói cài đặt MinPDF Studio (xác thực SHA-256 thất bại).\n\nDetail: {e}"
        ));
    }

    if !setup_exe.is_file() {
        let _ = fs::remove_dir_all(&temp_root);
        return Err(format!(
            "Missing installer entry binary ({}).",
            setup_exe.display()
        ));
    }

    let mut cmd = Command::new(&setup_exe);
    cmd.args(build_setup_args(
        user_args,
        &temp_root,
        &self_exe,
        &footer.short_hex(),
    ));

    let status = match cmd.status() {
        Ok(s) => s,
        Err(e) => {
            let _ = fs::remove_dir_all(&temp_root);
            return Err(format!("Failed to launch MinPDF Setup UI: {e}"));
        }
    };

    let exit_code = status.code().unwrap_or(1);
    let keep_temp = user_args
        .iter()
        .any(|a| a.to_string_lossy().eq_ignore_ascii_case("--keep-temp"));

    // Preserve temp payload if user passed --keep-temp OR setup signaled async UAC handoff (code 99)
    if !keep_temp && exit_code != EXIT_ELEVATION_HANDOFF {
        cleanup_temp_best_effort(&temp_root);
    }

    Ok(if exit_code == EXIT_ELEVATION_HANDOFF {
        0
    } else {
        exit_code
    })
}

fn cleanup_temp_best_effort(dir: &Path) {
    for _ in 0..5 {
        if fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
    // Fallback for AV-locked files: schedule removal on next reboot (files first, dirs deepest-first).
    #[cfg(windows)]
    schedule_delete_on_reboot_recursive(dir);
}

#[cfg(windows)]
fn schedule_delete_on_reboot_recursive(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};

    fn schedule_one(path: &Path) {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            MoveFileExW(wide.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
        }
    }

    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                schedule_delete_on_reboot_recursive(&p);
            } else {
                schedule_one(&p);
            }
        }
    }
    schedule_one(dir);
}

fn log_error(message: &str) {
    let log_path = env::temp_dir().join("MinPDF-Setup.log");
    if let Ok(meta) = fs::metadata(&log_path) {
        if meta.len() >= MAX_LOG_BYTES {
            let old_path = env::temp_dir().join("MinPDF-Setup.log.old");
            let _ = fs::remove_file(&old_path);
            let _ = fs::rename(&log_path, &old_path);
        }
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path) {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{ts}] ERROR: {message}");
    }
}

#[cfg(windows)]
fn show_error_dialog(title: &str, message: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    let clean_title = title.replace('\0', " ");
    let clean_msg = message.replace('\0', " ");
    let wide_title: Vec<u16> = OsStr::new(&clean_title)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let wide_msg: Vec<u16> = OsStr::new(&clean_msg)
        .encode_wide()
        .chain(Some(0))
        .collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide_msg.as_ptr(),
            wide_title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_error_dialog(title: &str, message: &str) {
    eprintln!("[{title}] {message}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_spoofed_internal_flags_and_appends_stub_flags_last() {
        let user: Vec<OsString> = [
            "--silent",
            "--payload-dir",
            r"C:\Evil",
            r"--source-exe=C:\Fake.exe",
            "--payload-sha256",
            "deadbeef",
            "--install-dir",
            r"D:\MinPDF",
        ]
        .iter()
        .map(OsString::from)
        .collect();

        let built = build_setup_args(
            &user,
            Path::new(r"C:\Temp\RealPayload"),
            Path::new(r"C:\Downloads\Setup.exe"),
            "0123456789ab",
        );
        let strs: Vec<String> = built
            .iter()
            .map(|s| s.to_string_lossy().to_string())
            .collect();
        assert_eq!(
            strs,
            vec![
                "--silent",
                "--install-dir",
                r"D:\MinPDF",
                "--payload-dir",
                r"C:\Temp\RealPayload",
                "--source-exe",
                r"C:\Downloads\Setup.exe",
                "--payload-sha256",
                "0123456789ab",
            ]
        );
    }
}
