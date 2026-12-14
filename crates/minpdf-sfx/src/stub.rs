#![cfg_attr(windows, windows_subsystem = "windows")]

use minpdf_sfx::format::{read_footer, verify_and_extract};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(msg) => {
            show_error_dialog("MinPDF Studio Setup", &msg);
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<u8, String> {
    let self_exe = env::current_exe().map_err(|e| format!("Không thể xác định đường dẫn bộ cài: {e}"))?;
    let footer = read_footer(&self_exe)
        .map_err(|e| format!("Tệp cài đặt bị hỏng hoặc chưa hoàn tất tải xuống.\n\nChi tiết: {e}"))?;

    let temp_root = env::temp_dir().join(format!("MinPDF-Setup-{}", footer.short_hex()));
    let ready_marker = temp_root.join(".ready");
    let setup_exe = temp_root.join("MinPDF.Setup.exe");

    // Reuse cached extraction instantly (~10ms) if same SHA-256 payload is already unpacked and intact
    let already_ready = ready_marker.is_file()
        && setup_exe.is_file()
        && fs::read_to_string(&ready_marker)
            .map(|s| s.trim() == footer.full_hex())
            .unwrap_or(false);

    if !already_ready {
        let _ = fs::remove_dir_all(&temp_root);
        verify_and_extract(&self_exe, &footer, &temp_root).map_err(|e| {
            format!(
                "Không thể giải nén gói cài đặt MinPDF Studio (kiểm tra SHA-256 thất bại).\nVui lòng tải lại tệp cài đặt.\n\nChi tiết: {e}"
            )
        })?;
        fs::write(&ready_marker, footer.full_hex())
            .map_err(|e| format!("Không thể ghi tệp tạm thời: {e}"))?;
    }

    if !setup_exe.is_file() {
        return Err(format!(
            "Thiếu tệp khởi chạy giao diện cài đặt ({}).",
            setup_exe.display()
        ));
    }

    let user_args: Vec<String> = env::args().skip(1).collect();
    let mut cmd = Command::new(&setup_exe);
    cmd.arg("--payload-dir")
        .arg(&temp_root)
        .arg("--source-exe")
        .arg(&self_exe)
        .args(&user_args);

    let status = cmd
        .status()
        .map_err(|e| format!("Không thể khởi chạy giao diện cài đặt MinPDF: {e}"))?;

    // Best-effort cleanup of temp folder after Setup closes (if an elevated child still holds it,
    // remove_dir_all quietly yields and the elevated child cleans up upon exit).
    let keep_temp = user_args.iter().any(|a| a.eq_ignore_ascii_case("--keep-temp"));
    if !keep_temp {
        cleanup_temp_best_effort(&temp_root);
    }

    Ok(status.code().unwrap_or(0).clamp(0, 255) as u8)
}

fn cleanup_temp_best_effort(dir: &PathBuf) {
    let _ = fs::remove_dir_all(dir);
}

#[cfg(windows)]
fn show_error_dialog(title: &str, message: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    let wide_title: Vec<u16> = OsStr::new(title).encode_wide().chain(Some(0)).collect();
    let wide_msg: Vec<u16> = OsStr::new(message).encode_wide().chain(Some(0)).collect();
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
