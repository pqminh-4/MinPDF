use ring::signature::{UnparsedPublicKey, ED25519};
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
/// Hard upper bound for downloaded installer executable (150 MiB) to prevent memory/disk exhaustion.
pub const MAX_INSTALLER_DOWNLOAD_BYTES: u64 = 150 * 1024 * 1024;

/// Embedded Ed25519 public key (32 bytes, 64 hex chars) used to verify `latest.json` `ed25519Sig`.
/// CI builds can override at compile time via `MINPDF_UPDATE_PUBLIC_KEY` env var.
pub const EMBEDDED_UPDATE_PUBLIC_KEY_HEX: &str = match option_env!("MINPDF_UPDATE_PUBLIC_KEY") {
    Some(v) => v,
    None => "3b6a27bcceb6a42d62a3a8d02a6f0d73653215771de243a63ac048a18b59da29",
};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateManifest {
    #[serde(default)]
    pub schema_version: Option<u32>,
    pub version: String,
    pub release_url: String,
    pub notes_vi: String,
    pub notes_en: String,
    pub installer_url: String,
    pub sha256: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub ed25519_sig: Option<String>,
}

impl UpdateManifest {
    pub fn has_ed25519_signature(&self) -> bool {
        self.ed25519_sig
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    }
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
    const PREFIX: &str = "https://github.com/pqminh-4/MinPDF/releases/download/";
    let trimmed = url.trim();
    let Some(rest) = trimmed.strip_prefix(PREFIX) else {
        return false;
    };
    if rest.is_empty() || !rest.to_ascii_lowercase().ends_with(".exe") {
        return false;
    }
    if rest.contains("..")
        || rest.contains("//")
        || rest.contains('\\')
        || rest.contains('?')
        || rest.contains('#')
        || rest.contains('%')
        || rest.chars().any(|c| c.is_whitespace() || (c as u32) < 0x20)
    {
        return false;
    }
    true
}

/// Canonical payload signed by `minpdf_sfx_pack --sign-manifest` and verified by the OTA updater.
pub fn canonical_manifest_payload(m: &UpdateManifest) -> String {
    format!(
        "minpdf-update-v2\nversion={}\ninstallerUrl={}\nsha256={}\nsizeBytes={}\nreleaseUrl={}\n",
        m.version.trim(),
        m.installer_url.trim(),
        m.sha256.trim().to_ascii_lowercase(),
        m.size_bytes,
        m.release_url.trim()
    )
}

pub fn verify_manifest_ed25519_with_key(
    m: &UpdateManifest,
    pubkey_bytes: &[u8; 32],
    vi: bool,
) -> Result<(), String> {
    let sig_hex = m
        .ed25519_sig
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            if vi {
                "Manifest v2 thiếu chữ ký bảo mật Ed25519.".to_string()
            } else {
                "Manifest v2 is missing the required Ed25519 signature.".to_string()
            }
        })?;

    let sig_bytes = hex::decode(sig_hex).map_err(|_| {
        if vi {
            "Chữ ký Ed25519 trong latest.json không đúng định dạng hex.".to_string()
        } else {
            "Ed25519 signature in latest.json is not valid hex.".to_string()
        }
    })?;
    if sig_bytes.len() != 64 {
        return Err(if vi {
            "Độ dài chữ ký Ed25519 không hợp lệ (cần 64 byte).".to_string()
        } else {
            "Invalid Ed25519 signature length (expected 64 bytes).".to_string()
        });
    }

    let payload = canonical_manifest_payload(m);
    let key = UnparsedPublicKey::new(&ED25519, pubkey_bytes);
    key.verify(payload.as_bytes(), &sig_bytes).map_err(|_| {
        if vi {
            "Cảnh báo bảo mật: Chữ ký Ed25519 của latest.json không hợp lệ!".to_string()
        } else {
            "Security alert: Ed25519 signature verification failed for latest.json!".to_string()
        }
    })
}

pub fn verify_manifest_ed25519_if_required(m: &UpdateManifest, vi: bool) -> Result<(), String> {
    let requires_sig = m.schema_version.unwrap_or(1) >= 2 || m.has_ed25519_signature();
    if !requires_sig {
        return Ok(());
    }
    let pub_vec = hex::decode(EMBEDDED_UPDATE_PUBLIC_KEY_HEX.trim()).map_err(|_| {
        if vi {
            "Khóa công khai Ed25519 nội bộ không hợp lệ.".to_string()
        } else {
            "Invalid embedded Ed25519 public key configuration.".to_string()
        }
    })?;
    let pub_arr: [u8; 32] = pub_vec.try_into().map_err(|_| {
        if vi {
            "Độ dài khóa công khai Ed25519 không hợp lệ.".to_string()
        } else {
            "Invalid embedded Ed25519 public key length.".to_string()
        }
    })?;
    verify_manifest_ed25519_with_key(m, &pub_arr, vi)
}

pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex_str = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex_str, "{b:02x}");
    }
    hex_str
}

pub fn verify_sha256_hex(bytes: &[u8], expected_hex: &str) -> bool {
    let expected = expected_hex.trim().to_ascii_lowercase();
    expected.len() == 64
        && expected.bytes().all(|b| b.is_ascii_hexdigit())
        && compute_sha256_hex(bytes) == expected
}

fn validate_manifest(manifest: &UpdateManifest, vi: bool) -> Result<(), String> {
    if !is_trusted_download_url(&manifest.installer_url) {
        return Err(if vi {
            "URL tải bộ cài đặt không thuộc kho chính thức pqminh-4/MinPDF.".to_string()
        } else {
            "Installer download URL is not from the official pqminh-4/MinPDF repository."
                .to_string()
        });
    }
    let sha = manifest.sha256.trim();
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(if vi {
            "Mã kiểm chứng SHA-256 trong latest.json không hợp lệ.".to_string()
        } else {
            "Invalid SHA-256 checksum format in latest.json.".to_string()
        });
    }
    if manifest.size_bytes == 0 || manifest.size_bytes > MAX_INSTALLER_DOWNLOAD_BYTES {
        return Err(if vi {
            "Kích thước bộ cài trong latest.json vượt giới hạn an toàn (150 MB).".to_string()
        } else {
            "Installer size in latest.json is out of safe bounds (max 150 MB).".to_string()
        });
    }
    verify_manifest_ed25519_if_required(manifest, vi)?;
    Ok(())
}

pub async fn check_for_update(vi: bool) -> Result<Option<UpdateManifest>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(format!("MinPDF/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| {
            if vi {
                format!("Lỗi khởi tạo HTTP client: {e}")
            } else {
                format!("HTTP client error: {e}")
            }
        })?;

    let resp = client.get(LATEST_MANIFEST_URL).send().await.map_err(|e| {
        if vi {
            format!("Không thể kết nối GitHub Releases: {e}")
        } else {
            format!("Unable to connect to GitHub Releases: {e}")
        }
    })?;

    if !resp.status().is_success() {
        return Err(format!("GitHub Releases HTTP {}", resp.status()));
    }

    let manifest: UpdateManifest = resp.json().await.map_err(|e| {
        if vi {
            format!("Tệp latest.json không hợp lệ: {e}")
        } else {
            format!("Invalid latest.json manifest: {e}")
        }
    })?;

    validate_manifest(&manifest, vi)?;

    if is_newer_version(CURRENT_VERSION, &manifest.version)? {
        Ok(Some(manifest))
    } else {
        Ok(None)
    }
}

pub async fn download_and_launch_installer(
    manifest: UpdateManifest,
    vi: bool,
) -> Result<PathBuf, String> {
    validate_manifest(&manifest, vi)?;

    // Revalidate strict SemVer before constructing temp filename (blocks path traversal).
    let parsed_ver =
        Version::parse(manifest.version.trim().trim_start_matches('v')).map_err(|e| {
            if vi {
                format!("Phiên bản phát hành không hợp lệ: {e}")
            } else {
                format!("Invalid release version string: {e}")
            }
        })?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .user_agent(format!("MinPDF/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| {
            if vi {
                format!("Lỗi khởi tạo HTTP client: {e}")
            } else {
                format!("HTTP client error: {e}")
            }
        })?;

    let mut resp = client
        .get(&manifest.installer_url)
        .send()
        .await
        .map_err(|e| {
            if vi {
                format!("Lỗi tải bộ cài cập nhật: {e}")
            } else {
                format!("Failed to download update installer: {e}")
            }
        })?;

    if !resp.status().is_success() {
        return Err(if vi {
            format!("Tải thất bại: HTTP {}", resp.status())
        } else {
            format!("Download failed: HTTP {}", resp.status())
        });
    }

    if let Some(cl) = resp.content_length() {
        if cl > MAX_INSTALLER_DOWNLOAD_BYTES {
            return Err(if vi {
                "Tệp cập nhật vượt quá giới hạn kích thước an toàn (150 MB).".to_string()
            } else {
                "Update binary exceeds maximum safe download size (150 MB).".to_string()
            });
        }
    }

    let mut bytes = Vec::with_capacity((manifest.size_bytes as usize).min(32 * 1024 * 1024));
    while let Some(chunk) = resp.chunk().await.map_err(|e| {
        if vi {
            format!("Lỗi đọc dữ liệu tải xuống: {e}")
        } else {
            format!("Failed reading download stream: {e}")
        }
    })? {
        if (bytes.len() as u64).saturating_add(chunk.len() as u64) > MAX_INSTALLER_DOWNLOAD_BYTES {
            return Err(if vi {
                "Dữ liệu tải xuống vượt quá giới hạn an toàn (150 MB).".to_string()
            } else {
                "Downloaded payload exceeded maximum safe size (150 MB).".to_string()
            });
        }
        bytes.extend_from_slice(&chunk);
    }

    if bytes.len() as u64 != manifest.size_bytes {
        return Err(if vi {
            format!(
                "Cảnh báo bảo mật: kích thước tệp tải về ({}) không khớp manifest ({}).",
                bytes.len(),
                manifest.size_bytes
            )
        } else {
            format!(
                "Security alert: downloaded size ({}) does not match manifest ({}).",
                bytes.len(),
                manifest.size_bytes
            )
        });
    }

    if !verify_sha256_hex(&bytes, &manifest.sha256) {
        return Err(if vi {
            "Cảnh báo bảo mật: SHA-256 bộ cài không khớp, đã hủy cập nhật.".to_string()
        } else {
            "Security alert: Installer SHA-256 mismatch, update aborted.".to_string()
        });
    }

    let update_dir = std::env::temp_dir().join("MinPDF-Update");
    fs::create_dir_all(&update_dir).map_err(|e| {
        if vi {
            format!("Không thể tạo thư mục tạm cập nhật: {e}")
        } else {
            format!("Failed to create temporary update directory: {e}")
        }
    })?;

    let setup_path = update_dir.join(format!("MinPDF-{parsed_ver}-Setup.exe"));
    fs::write(&setup_path, &bytes).map_err(|e| {
        if vi {
            format!("Không thể lưu bộ cài đặt: {e}")
        } else {
            format!("Failed to save update installer: {e}")
        }
    })?;

    let mut cmd = Command::new(&setup_path);
    cmd.arg("--silent")
        .arg("--relaunch")
        .arg("--lang")
        .arg(if vi { "vi" } else { "en" });

    // Preserve the exact active installation directory if running from an installed copy.
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(cur_dir) = cur_exe.parent() {
            if cur_dir.join("MinPDF-Uninstall.exe").is_file() {
                cmd.arg("--install-dir").arg(cur_dir);
            }
        }
    }

    cmd.spawn().map_err(|e| {
        if vi {
            format!("Không thể khởi chạy trình cập nhật: {e}")
        } else {
            format!("Failed to launch update installer: {e}")
        }
    })?;

    Ok(setup_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn sample_manifest() -> UpdateManifest {
        UpdateManifest {
            schema_version: Some(2),
            version: "3.3.0".to_string(),
            release_url: "https://github.com/pqminh-4/MinPDF/releases/tag/v3.3.0".to_string(),
            notes_vi: "Cải tiến bảo mật và hiệu năng.".to_string(),
            notes_en: "Security and performance improvements.".to_string(),
            installer_url:
                "https://github.com/pqminh-4/MinPDF/releases/download/v3.3.0/MinPDF-3.3.0-Setup.exe"
                    .to_string(),
            sha256: "a".repeat(64),
            size_bytes: 18_500_000,
            ed25519_sig: None,
        }
    }

    #[test]
    fn semver_enforces_strict_upgrade_only() {
        assert!(is_newer_version("3.0.0", "3.1.0").unwrap());
        assert!(is_newer_version("3.1.0", "v3.1.1").unwrap());
        assert!(!is_newer_version("3.1.0", "3.1.0").unwrap());
        assert!(!is_newer_version("3.1.0", "3.0.9").unwrap());
    }

    #[test]
    fn download_url_restricts_to_official_github_repo_and_blocks_traversal() {
        assert!(is_trusted_download_url(
            "https://github.com/pqminh-4/MinPDF/releases/download/v3.1.0/MinPDF-3.1.0-Setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "http://github.com/pqminh-4/MinPDF/releases/download/v3.1.0/MinPDF-3.1.0-Setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://evil.example.com/MinPDF-3.1.0-Setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com/pqminh-4/MinPDF/releases/download/../../../evil/foo.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com/pqminh-4/MinPDF/releases/download/v3.1.0/MinPDF.exe?redirect=evil"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com/pqminh-4/MinPDF/releases/download/v3.1.0/MinPDF%2e%2e.exe"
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

    #[test]
    fn ed25519_manifest_signature_verifies_valid_and_rejects_any_tampering() {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pub_bytes: [u8; 32] = pair.public_key().as_ref().try_into().unwrap();

        let mut manifest = sample_manifest();
        // Missing signature on schemaVersion 2 MUST fail
        assert!(verify_manifest_ed25519_with_key(&manifest, &pub_bytes, false).is_err());

        // Sign canonical payload
        let sig = pair.sign(canonical_manifest_payload(&manifest).as_bytes());
        manifest.ed25519_sig = Some(hex::encode(sig.as_ref()));
        assert!(verify_manifest_ed25519_with_key(&manifest, &pub_bytes, true).is_ok());

        // Tampering ANY security-critical field must invalidate the Ed25519 signature
        let mut tampered_sha = manifest.clone();
        tampered_sha.sha256 = "b".repeat(64);
        assert!(verify_manifest_ed25519_with_key(&tampered_sha, &pub_bytes, false).is_err());

        let mut tampered_size = manifest.clone();
        tampered_size.size_bytes += 1;
        assert!(verify_manifest_ed25519_with_key(&tampered_size, &pub_bytes, false).is_err());

        let mut tampered_url = manifest.clone();
        tampered_url.installer_url =
            "https://github.com/pqminh-4/MinPDF/releases/download/v3.3.0/Other.exe".to_string();
        assert!(verify_manifest_ed25519_with_key(&tampered_url, &pub_bytes, false).is_err());

        let mut tampered_ver = manifest.clone();
        tampered_ver.version = "9.9.9".to_string();
        assert!(verify_manifest_ed25519_with_key(&tampered_ver, &pub_bytes, false).is_err());
    }
}
