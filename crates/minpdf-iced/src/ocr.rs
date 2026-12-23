//! Offline Vietnamese + English OCR Engine powered by native Windows WinRT `Windows.Media.Ocr`
//! (0 MB extra binary overhead!), producing exact per-word bounding boxes for Sandwich PDF (`3 Tr`)
//! embedding + Markdown/Text export, with cooperative cancellation and a SHA-256-verified
//! fallback OCR pack manager in `%LOCALAPPDATA%\MinPDF\ocr\`.

use minpdf_core::overlay::{OcrPageLayerDto, OcrWordBoxDto};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone)]
pub struct OcrPageResult {
    pub page_number: u32,
    pub full_text: String,
    pub words: Vec<OcrWordBoxDto>,
    pub engine_name: String,
}

impl OcrPageResult {
    pub fn to_sandwich_layer(&self) -> OcrPageLayerDto {
        OcrPageLayerDto {
            page_number: self.page_number,
            words: self.words.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct OcrEnvironmentInfo {
    pub winrt_languages: Vec<String>,
    pub has_vietnamese: bool,
    pub has_english: bool,
    pub fallback_pack_dir: PathBuf,
    pub fallback_packs_present: Vec<String>,
}

/// Returns `%LOCALAPPDATA%\MinPDF\ocr\` (or platform local data dir) where optional fallback OCR packs live.
pub fn fallback_ocr_pack_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("MinPDF")
        .join("ocr")
}

/// Lists locally cached fallback OCR data files (`*.traineddata`) in `%LOCALAPPDATA%\MinPDF\ocr\`.
pub fn list_fallback_ocr_packs(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                if name.ends_with(".traineddata") || name.ends_with(".onnx") {
                    out.push(name.to_string());
                }
            }
        }
    }
    out.sort();
    out
}

/// Verifies a downloaded fallback OCR pack's SHA-256 digest before atomically installing it into `dest_dir`.
pub fn verify_and_install_fallback_pack(
    dest_dir: &Path,
    file_name: &str,
    bytes: &[u8],
    expected_sha256_hex: &str,
) -> Result<PathBuf, String> {
    if file_name.is_empty()
        || file_name.contains('/')
        || file_name.contains('\\')
        || file_name.contains("..")
    {
        return Err("Invalid OCR pack filename".into());
    }
    if bytes.is_empty() {
        return Err("Downloaded OCR pack is empty".into());
    }
    let expected = expected_sha256_hex.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid expected SHA-256 digest".into());
    }
    let actual = hex::encode(Sha256::digest(bytes));
    if actual != expected {
        return Err(format!(
            "OCR pack SHA-256 mismatch (expected {expected}, got {actual})"
        ));
    }
    fs::create_dir_all(dest_dir).map_err(|e| format!("Failed creating OCR pack dir: {e}"))?;
    let target = dest_dir.join(file_name);
    let tmp = dest_dir.join(format!("{file_name}.tmp"));
    fs::write(&tmp, bytes).map_err(|e| format!("Failed writing temp OCR pack: {e}"))?;
    fs::rename(&tmp, &target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed committing OCR pack: {e}")
    })?;
    Ok(target)
}

/// Queries installed Windows WinRT OCR recognizer language tags (e.g. `["en-US", "vi"]`).
#[cfg(target_os = "windows")]
pub fn list_winrt_ocr_languages() -> Vec<String> {
    use windows::Media::Ocr::OcrEngine;
    let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let count = langs.Size().unwrap_or(0);
    for i in 0..count {
        if let Ok(lang) = langs.GetAt(i) {
            if let Ok(tag) = lang.LanguageTag() {
                out.push(tag.to_string());
            }
        }
    }
    out
}

#[cfg(not(target_os = "windows"))]
pub fn list_winrt_ocr_languages() -> Vec<String> {
    Vec::new()
}

pub fn inspect_ocr_environment() -> OcrEnvironmentInfo {
    let winrt_languages = list_winrt_ocr_languages();
    let has_vietnamese = winrt_languages
        .iter()
        .any(|t| t.eq_ignore_ascii_case("vi") || t.to_ascii_lowercase().starts_with("vi-"));
    let has_english = winrt_languages
        .iter()
        .any(|t| t.eq_ignore_ascii_case("en") || t.to_ascii_lowercase().starts_with("en-"));
    let fallback_pack_dir = fallback_ocr_pack_dir();
    let fallback_packs_present = list_fallback_ocr_packs(&fallback_pack_dir);
    OcrEnvironmentInfo {
        winrt_languages,
        has_vietnamese,
        has_english,
        fallback_pack_dir,
        fallback_packs_present,
    }
}

/// Runs native offline Windows WinRT OCR (`Windows.Media.Ocr`) on an RGBA8888 rendered page bitmap.
/// `preferred_lang`: `"auto"` (prefers `vi` -> `en-US` -> user profile), `"vi"`, or `"en-US"`.
#[cfg(target_os = "windows")]
pub fn recognize_rgba_page_winrt(
    page_number: u32,
    rgba: &[u8],
    width: u32,
    height: u32,
    preferred_lang: &str,
    cancel: &AtomicBool,
) -> Result<OcrPageResult, String> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    if cancel.load(Ordering::Relaxed) {
        return Err("OCR cancelled by user".into());
    }
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(4))
        .ok_or_else(|| "Invalid OCR bitmap dimensions".to_string())?;
    if rgba.len() < expected_len || width == 0 || height == 0 {
        return Err("Invalid RGBA buffer for WinRT OCR".into());
    }

    // Select WinRT OcrEngine matching requested language (or best available Vietnamese / English / User profile)
    let available = list_winrt_ocr_languages();
    let try_lang_engine = |tag: &str| -> Option<(OcrEngine, String)> {
        let lang = Language::CreateLanguage(&HSTRING::from(tag)).ok()?;
        if OcrEngine::IsLanguageSupported(&lang).ok()? {
            let eng = OcrEngine::TryCreateFromLanguage(&lang).ok()?;
            Some((eng, tag.to_string()))
        } else {
            None
        }
    };

    let (engine, chosen_lang) = if preferred_lang.eq_ignore_ascii_case("vi") {
        let vi_tag = available
            .iter()
            .find(|t| t.eq_ignore_ascii_case("vi") || t.to_ascii_lowercase().starts_with("vi-"))
            .cloned()
            .unwrap_or_else(|| "vi".to_string());
        try_lang_engine(&vi_tag)
            .or_else(|| {
                OcrEngine::TryCreateFromUserProfileLanguages()
                    .ok()
                    .map(|e| (e, "UserProfile".to_string()))
            })
            .ok_or_else(|| {
                "Windows OCR chưa cài gói ngôn ngữ Tiếng Việt (vi-VN). Mở Settings -> Time & language -> Language -> Add Vietnamese (hoặc tải Fallback Pack).".to_string()
            })?
    } else if preferred_lang.eq_ignore_ascii_case("en")
        || preferred_lang.eq_ignore_ascii_case("en-US")
    {
        let en_tag = available
            .iter()
            .find(|t| t.eq_ignore_ascii_case("en") || t.to_ascii_lowercase().starts_with("en-"))
            .cloned()
            .unwrap_or_else(|| "en-US".to_string());
        try_lang_engine(&en_tag)
            .or_else(|| {
                OcrEngine::TryCreateFromUserProfileLanguages()
                    .ok()
                    .map(|e| (e, "UserProfile".to_string()))
            })
            .ok_or_else(|| "No Windows WinRT OCR language pack available".to_string())?
    } else {
        // Auto: try Vietnamese first if installed, else English, else UserProfile
        let vi_opt = available
            .iter()
            .find(|t| t.eq_ignore_ascii_case("vi") || t.to_ascii_lowercase().starts_with("vi-"))
            .and_then(|t| try_lang_engine(t));
        let en_opt = available
            .iter()
            .find(|t| t.eq_ignore_ascii_case("en") || t.to_ascii_lowercase().starts_with("en-"))
            .and_then(|t| try_lang_engine(t));
        vi_opt
            .or(en_opt)
            .or_else(|| {
                OcrEngine::TryCreateFromUserProfileLanguages()
                    .ok()
                    .map(|e| (e, "UserProfile".to_string()))
            })
            .ok_or_else(|| "No Windows WinRT OCR engine available on this system".to_string())?
    };

    if cancel.load(Ordering::Relaxed) {
        return Err("OCR cancelled by user".into());
    }

    // Write RGBA bytes into WinRT IBuffer and create SoftwareBitmap (Rgba8)
    let writer = DataWriter::new().map_err(|e| format!("WinRT DataWriter init failed: {e}"))?;
    writer
        .WriteBytes(&rgba[..expected_len])
        .map_err(|e| format!("WinRT WriteBytes failed: {e}"))?;
    let buffer = writer
        .DetachBuffer()
        .map_err(|e| format!("WinRT DetachBuffer failed: {e}"))?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Rgba8,
        width as i32,
        height as i32,
    )
    .map_err(|e| format!("WinRT SoftwareBitmap creation failed: {e}"))?;

    let ocr_res = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("WinRT RecognizeAsync launch failed: {e}"))?
        .join()
        .map_err(|e| format!("WinRT RecognizeAsync failed: {e}"))?;

    if cancel.load(Ordering::Relaxed) {
        return Err("OCR cancelled by user".into());
    }

    let full_text = ocr_res.Text().map(|s| s.to_string()).unwrap_or_default();

    let mut words = Vec::new();
    let fw = (width as f64).max(1.0);
    let fh = (height as f64).max(1.0);

    if let Ok(lines) = ocr_res.Lines() {
        let line_count = lines.Size().unwrap_or(0);
        for li in 0..line_count {
            if let Ok(line) = lines.GetAt(li) {
                if let Ok(wlist) = line.Words() {
                    let wc = wlist.Size().unwrap_or(0);
                    for wi in 0..wc {
                        if let Ok(word) = wlist.GetAt(wi) {
                            let txt = word.Text().map(|s| s.to_string()).unwrap_or_default();
                            if txt.trim().is_empty() {
                                continue;
                            }
                            if let Ok(rect) = word.BoundingRect() {
                                let nx = (rect.X as f64 / fw).clamp(0.0, 1.0);
                                let ny = (rect.Y as f64 / fh).clamp(0.0, 1.0);
                                let nw = (rect.Width as f64 / fw).clamp(0.002, 1.0);
                                let nh = (rect.Height as f64 / fh).clamp(0.004, 1.0);
                                words.push(OcrWordBoxDto {
                                    text: txt,
                                    rect_norm: [nx, ny, nw, nh],
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(OcrPageResult {
        page_number,
        full_text,
        words,
        engine_name: format!("Windows.Media.Ocr ({chosen_lang})"),
    })
}

#[cfg(not(target_os = "windows"))]
pub fn recognize_rgba_page_winrt(
    _page_number: u32,
    _rgba: &[u8],
    _width: u32,
    _height: u32,
    _preferred_lang: &str,
    _cancel: &AtomicBool,
) -> Result<OcrPageResult, String> {
    Err("Windows WinRT OCR is available on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_pack_sha256_verification_accepts_valid_and_rejects_tampered() {
        let dir = std::env::temp_dir().join(format!("minpdf_ocr_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let payload = b"mock-traineddata-vietnamese-v1";
        let good_hash = hex::encode(Sha256::digest(payload));

        // Reject traversal filename
        assert!(
            verify_and_install_fallback_pack(&dir, "../evil.traineddata", payload, &good_hash)
                .is_err()
        );
        // Reject bad hash
        assert!(verify_and_install_fallback_pack(
            &dir,
            "vie.traineddata",
            payload,
            &"0".repeat(64)
        )
        .is_err());
        // Accept valid pack
        let installed =
            verify_and_install_fallback_pack(&dir, "vie.traineddata", payload, &good_hash)
                .expect("valid pack install");
        assert!(installed.is_file());
        assert_eq!(
            list_fallback_ocr_packs(&dir),
            vec!["vie.traineddata".to_string()]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn winrt_ocr_runs_cleanly_on_rendered_sample_pdf_when_language_installed() {
        let env = inspect_ocr_environment();
        if env.winrt_languages.is_empty() {
            return; // Headless server without Windows OCR language packs installed
        }
        let sample = minpdf_core::sample_pdf::generate_interactive_sample_pdf().unwrap();
        let doc = crate::pdfium::PdfiumDocument::load(sample, None).unwrap();
        let (w, h, rgba) = doc
            .render_page_rgba(0, 1200, 1697, 0, crate::models::PaperTheme::Original)
            .unwrap();
        let cancel = AtomicBool::new(false);
        let res = recognize_rgba_page_winrt(1, &rgba, w, h, "auto", &cancel)
            .expect("WinRT OCR must succeed on sample page");
        assert!(
            !res.words.is_empty(),
            "WinRT OCR must detect word bounding boxes on rendered sample PDF"
        );
        assert!(res.engine_name.starts_with("Windows.Media.Ocr"));
    }
}
