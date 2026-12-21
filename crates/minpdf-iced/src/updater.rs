use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const LATEST_MANIFEST_URL: &str =
    "https://github.com/pqminh-4/MinPDF/releases/latest/download/latest.json";

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateManifest {
    pub version: String,
    pub release_url: String,
    pub notes_vi: String,
    pub notes_en: String,
    pub installer_url: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateManifest),
    Downloading(String),
    Error(String),
}

pub fn is_newer_version(current: &str, candidate: &str) -> Result<bool, String> {
    let cur = Version::parse(current.trim().trim_start_matches('v'))
        .map_err(|e| format!("Invalid current semver '{current}': {e}"))?;
    let next = Version::parse(candidate.trim().trim_start_matches('v'))
        .map_err(|e| format!("Invalid release semver '{candidate}': {e}"))?;
    Ok(next > cur)
}

pub fn is_trusted_download_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("https://github.com/pqminh-4/MinPDF/releases/download/")
        && trimmed.to_ascii_lowercase().ends_with(".exe")
}

pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

pub fn verify_sha256_hex(bytes: &[u8], expected_hex: &str) -> bool {
    let expected = expected_hex.trim().to_ascii_lowercase();
    expected.len() == 64
        && expected.bytes().all(|b| b.is_ascii_hexdigit())
        && compute_sha256_hex(bytes) == expected
}

pub async fn check_for_update() -> Result<Option<UpdateManifest>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(format!("MinPDF/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(LATEST_MANIFEST_URL)
        .send()
        .await
        .map_err(|e| format!("Không thể kết nối GitHub Releases: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub Releases HTTP {}", resp.status()));
    }

    let manifest: UpdateManifest = resp
        .json()
        .await
        .map_err(|e| format!("Tệp latest.json không hợp lệ: {e}"))?;

    if !is_trusted_download_url(&manifest.installer_url) {
        return Err("URL tải bộ cài đặt không thuộc kho chính thức pqminh-4/MinPDF.".to_string());
    }
    let sha = manifest.sha256.trim();
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Mã kiểm chứng SHA-256 trong latest.json không hợp lệ.".to_string());
    }

    if is_newer_version(CURRENT_VERSION, &manifest.version)? {
        Ok(Some(manifest))
    } else {
        Ok(None)
    }
}

pub async fn download_and_launch_installer(manifest: UpdateManifest) -> Result<PathBuf, String> {
    if !is_trusted_download_url(&manifest.installer_url) {
        return Err("Từ chối URL cập nhật không tin cậy.".to_string());
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .user_agent(format!("MinPDF/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(&manifest.installer_url)
        .send()
        .await
        .map_err(|e| format!("Lỗi tải bộ cài cập nhật: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Tải thất bại: HTTP {}", resp.status()));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Lỗi đọc dữ liệu tải xuống: {e}"))?;

    if !verify_sha256_hex(&bytes, &manifest.sha256) {
        return Err("Cảnh báo bảo mật: SHA-256 bộ cài không khớp, đã hủy cập nhật.".to_string());
    }

    let update_dir = std::env::temp_dir().join("MinPDF-Update");
    fs::create_dir_all(&update_dir)
        .map_err(|e| format!("Không thể tạo thư mục tạm cập nhật: {e}"))?;

    let clean_ver = manifest.version.trim().trim_start_matches('v');
    let setup_path = update_dir.join(format!("MinPDF-{clean_ver}-Setup.exe"));
    fs::write(&setup_path, &bytes).map_err(|e| format!("Không thể lưu bộ cài đặt: {e}"))?;

    Command::new(&setup_path)
        .arg("--silent")
        .spawn()
        .map_err(|e| format!("Không thể khởi chạy trình cập nhật: {e}"))?;

    Ok(setup_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_enforces_strict_upgrade_only() {
        assert!(is_newer_version("3.0.0", "3.1.0").unwrap());
        assert!(is_newer_version("3.1.0", "v3.1.1").unwrap());
        assert!(!is_newer_version("3.1.0", "3.1.0").unwrap());
        assert!(!is_newer_version("3.1.0", "3.0.9").unwrap());
    }

    #[test]
    fn download_url_restricts_to_official_github_repo() {
        assert!(is_trusted_download_url(
            "https://github.com/pqminh-4/MinPDF/releases/download/v3.1.0/MinPDF-3.1.0-Setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "http://github.com/pqminh-4/MinPDF/releases/download/v3.1.0/MinPDF-3.1.0-Setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://evil.example.com/MinPDF-3.1.0-Setup.exe"
        ));
    }

    #[test]
    fn sha256_verification_accepts_exact_match_and_rejects_tampering() {
        let payload = b"minpdf-release-payload";
        let hash = compute_sha256_hex(payload);
        assert!(verify_sha256_hex(payload, &hash));
        assert!(!verify_sha256_hex(b"tampered", &hash));
        assert!(!verify_sha256_hex(payload, "not-a-valid-hash"));
    }
}
