use minpdf_sfx::format::{pack_sfx, read_footer, verify_and_extract};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn canonical_manifest_payload(v: &serde_json::Value) -> Result<String, String> {
    let version = v
        .get("version")
        .and_then(|x| x.as_str())
        .ok_or("Missing 'version' in latest.json")?;
    let installer_url = v
        .get("installerUrl")
        .and_then(|x| x.as_str())
        .ok_or("Missing 'installerUrl' in latest.json")?;
    let sha256 = v
        .get("sha256")
        .and_then(|x| x.as_str())
        .ok_or("Missing 'sha256' in latest.json")?;
    let size_bytes = v
        .get("sizeBytes")
        .and_then(|x| x.as_u64())
        .ok_or("Missing 'sizeBytes' in latest.json")?;
    let release_url = v
        .get("releaseUrl")
        .and_then(|x| x.as_str())
        .ok_or("Missing 'releaseUrl' in latest.json")?;

    Ok(format!(
        "minpdf-update-v2\nversion={}\ninstallerUrl={}\nsha256={}\nsizeBytes={}\nreleaseUrl={}\n",
        version.trim(),
        installer_url.trim(),
        sha256.trim().to_ascii_lowercase(),
        size_bytes,
        release_url.trim()
    ))
}

fn handle_generate_ed25519_key() -> ExitCode {
    let rng = SystemRandom::new();
    let pkcs8 = match Ed25519KeyPair::generate_pkcs8(&rng) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("ERROR generating Ed25519 key: {e:?}");
            return ExitCode::from(1);
        }
    };
    let pair = match Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("ERROR parsing generated Ed25519 key: {e:?}");
            return ExitCode::from(1);
        }
    };
    println!("MINPDF_UPDATE_SIGNING_KEY={}", hex::encode(pkcs8.as_ref()));
    println!(
        "MINPDF_UPDATE_PUBLIC_KEY={}",
        hex::encode(pair.public_key().as_ref())
    );
    ExitCode::SUCCESS
}

fn handle_sign_manifest(manifest_path: &Path, key_spec: &str) -> ExitCode {
    let raw_key_hex = if let Some(var_name) = key_spec.strip_prefix("env:") {
        match env::var(var_name) {
            Ok(v) if !v.trim().is_empty() => v.trim().to_string(),
            _ => {
                eprintln!("ERROR: environment variable '{var_name}' is not set or empty");
                return ExitCode::from(2);
            }
        }
    } else {
        key_spec.trim().to_string()
    };

    let pkcs8_bytes = match hex::decode(&raw_key_hex) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("ERROR: invalid hex PKCS#8 Ed25519 key: {e}");
            return ExitCode::from(2);
        }
    };
    let key_pair = match Ed25519KeyPair::from_pkcs8(&pkcs8_bytes) {
        Ok(kp) => kp,
        Err(e) => {
            eprintln!("ERROR: invalid PKCS#8 Ed25519 key: {e:?}");
            return ExitCode::from(2);
        }
    };

    let raw_json = match fs::read_to_string(manifest_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ERROR reading {}: {e}", manifest_path.display());
            return ExitCode::from(1);
        }
    };
    let mut doc: serde_json::Value = match serde_json::from_str(&raw_json) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("ERROR parsing JSON {}: {e}", manifest_path.display());
            return ExitCode::from(1);
        }
    };

    let canonical = match canonical_manifest_payload(&doc) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return ExitCode::from(1);
        }
    };
    let sig = key_pair.sign(canonical.as_bytes());
    let sig_hex = hex::encode(sig.as_ref());

    if let Some(obj) = doc.as_object_mut() {
        obj.insert("schemaVersion".to_string(), serde_json::json!(2));
        obj.insert("ed25519Sig".to_string(), serde_json::json!(sig_hex));
    }

    let formatted = match serde_json::to_string_pretty(&doc) {
        Ok(s) => format!("{s}\n"),
        Err(e) => {
            eprintln!("ERROR serializing manifest: {e}");
            return ExitCode::from(1);
        }
    };
    if let Err(e) = fs::write(manifest_path, formatted) {
        eprintln!("ERROR writing {}: {e}", manifest_path.display());
        return ExitCode::from(1);
    }

    println!(
        "Signed {} with Ed25519 (pubkey={})",
        manifest_path.display(),
        hex::encode(key_pair.public_key().as_ref())
    );
    ExitCode::SUCCESS
}

fn handle_verify_sfx(sfx_path: &Path) -> ExitCode {
    let footer = match read_footer(sfx_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("ERROR reading SFX footer from {}: {e}", sfx_path.display());
            return ExitCode::from(1);
        }
    };
    let tmp_dir = env::temp_dir().join(format!("minpdf-sfx-verify-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    let res = verify_and_extract(sfx_path, &footer, &tmp_dir);
    let has_app = tmp_dir.join("MinPDF.exe").is_file();
    let has_setup = tmp_dir.join("MinPDF.Setup.exe").is_file();
    let has_pdfium = tmp_dir.join("pdfium.dll").is_file();
    let _ = fs::remove_dir_all(&tmp_dir);

    match res {
        Ok(()) if has_app && has_setup && has_pdfium => {
            println!(
                "Verified SFX {} OK! payload={} bytes, sha256={}",
                sfx_path.display(),
                footer.payload_len,
                footer.full_hex()
            );
            ExitCode::SUCCESS
        }
        Ok(()) => {
            eprintln!(
                "ERROR: SFX extracted cleanly but missing expected payload files (MinPDF.exe={has_app}, MinPDF.Setup.exe={has_setup}, pdfium.dll={has_pdfium})"
            );
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("ERROR verifying SFX {}: {e}", sfx_path.display());
            ExitCode::from(1)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().collect();
    if let Some(first) = args.get(1).and_then(|a| a.to_str()) {
        match first {
            "--generate-ed25519-key" => return handle_generate_ed25519_key(),
            "--sign-manifest" if args.len() >= 4 => {
                let path = PathBuf::from(&args[2]);
                let key = args[3].to_string_lossy();
                return handle_sign_manifest(&path, &key);
            }
            "--verify-sfx" if args.len() >= 3 => {
                let path = PathBuf::from(&args[2]);
                return handle_verify_sfx(&path);
            }
            _ => {}
        }
    }

    if args.len() < 4 {
        eprintln!(
            "Usage:\n  minpdf_sfx_pack <stub.exe> <stage_dir> <output_setup.exe> [zstd_level=19]\n  minpdf_sfx_pack --verify-sfx <setup.exe>\n  minpdf_sfx_pack --generate-ed25519-key\n  minpdf_sfx_pack --sign-manifest <latest.json> <pkcs8_hex|env:VAR>"
        );
        return ExitCode::from(2);
    }

    let stub_path = PathBuf::from(&args[1]);
    let stage_dir = PathBuf::from(&args[2]);
    let output_path = PathBuf::from(&args[3]);
    let level: i32 = match args.get(4) {
        None => 19,
        Some(raw) => match raw.to_string_lossy().parse::<i32>() {
            Ok(v) if (1..=22).contains(&v) => v,
            _ => {
                eprintln!(
                    "ERROR: invalid zstd_level '{}' (expected integer 1..=22)",
                    raw.to_string_lossy()
                );
                return ExitCode::from(2);
            }
        },
    };

    match pack_sfx(&stub_path, &stage_dir, &output_path, level) {
        Ok((footer, raw_bytes, total_bytes)) => {
            let ratio = if raw_bytes > 0 {
                (footer.payload_len as f64 / raw_bytes as f64) * 100.0
            } else {
                100.0
            };
            println!(
                "Packed {} successfully!\n  Raw payload : {:.2} MB\n  Zstd-{level:<2}     : {:.2} MB ({:.1}%)\n  Final EXE   : {:.2} MB\n  SHA-256     : {}",
                output_path.display(),
                raw_bytes as f64 / (1024.0 * 1024.0),
                footer.payload_len as f64 / (1024.0 * 1024.0),
                ratio,
                total_bytes as f64 / (1024.0 * 1024.0),
                footer.full_hex()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("ERROR packing SFX: {e}");
            ExitCode::from(1)
        }
    }
}
