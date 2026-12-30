use crate::pdf::{extract_header_params, extract_raw_body};
use serde::{Deserialize, Serialize};
use tauri::ipc::Request;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WinRtOcrEnvDto {
    pub available: bool,
    pub languages: Vec<String>,
    pub has_vietnamese: bool,
    pub has_english: bool,
    pub max_image_dimension: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WinRtOcrRectDto {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WinRtOcrWordDto {
    pub text: String,
    pub rect: WinRtOcrRectDto,
    pub confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WinRtOcrPageResultDto {
    pub page_number: u32,
    pub text: String,
    pub words: Vec<WinRtOcrWordDto>,
    pub engine_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WinRtRecognizeParams {
    page_number: u32,
    width: u32,
    height: u32,
    #[serde(default)]
    language: String,
}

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

#[cfg(target_os = "windows")]
pub fn winrt_ocr_max_dimension() -> u32 {
    use windows::Media::Ocr::OcrEngine;
    OcrEngine::MaxImageDimension().unwrap_or(2600).clamp(512, 4096)
}

#[cfg(not(target_os = "windows"))]
pub fn winrt_ocr_max_dimension() -> u32 {
    2500
}

pub fn inspect_winrt_ocr_env_internal() -> WinRtOcrEnvDto {
    let languages = list_winrt_ocr_languages();
    let has_vietnamese = languages
        .iter()
        .any(|t| t.eq_ignore_ascii_case("vi") || t.to_ascii_lowercase().starts_with("vi-"));
    let has_english = languages
        .iter()
        .any(|t| t.eq_ignore_ascii_case("en") || t.to_ascii_lowercase().starts_with("en-"));
    WinRtOcrEnvDto {
        available: !languages.is_empty(),
        languages,
        has_vietnamese,
        has_english,
        max_image_dimension: winrt_ocr_max_dimension(),
    }
}

#[cfg(target_os = "windows")]
pub fn recognize_rgba_page_winrt_internal(
    page_number: u32,
    rgba: &[u8],
    width: u32,
    height: u32,
    preferred_lang: &str,
) -> Result<WinRtOcrPageResultDto, String> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    if width == 0 || height == 0 {
        return Err("Invalid OCR bitmap dimensions".to_string());
    }
    let max_dim = winrt_ocr_max_dimension();
    if width > max_dim || height > max_dim {
        return Err(format!(
            "OCR bitmap ({width}x{height}) exceeds Windows WinRT OcrEngine::MaxImageDimension ({max_dim}px)"
        ));
    }
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(4))
        .ok_or_else(|| "OCR bitmap dimensions overflow".to_string())?;
    if rgba.len() < expected_len {
        return Err(format!(
            "Invalid RGBA buffer length: got {}, expected at least {expected_len}",
            rgba.len()
        ));
    }

    let available = list_winrt_ocr_languages();
    if available.is_empty() {
        return Err("WINRT_UNAVAILABLE: No Windows WinRT OCR language pack installed".to_string());
    }

    let try_lang_engine = |tag: &str| -> Option<(OcrEngine, String)> {
        let lang = Language::CreateLanguage(&HSTRING::from(tag)).ok()?;
        if OcrEngine::IsLanguageSupported(&lang).ok()? {
            let eng = OcrEngine::TryCreateFromLanguage(&lang).ok()?;
            Some((eng, tag.to_string()))
        } else {
            None
        }
    };

    let find_vi = || {
        available
            .iter()
            .find(|t| t.eq_ignore_ascii_case("vi") || t.to_ascii_lowercase().starts_with("vi-"))
            .and_then(|t| try_lang_engine(t))
    };
    let find_en = || {
        available
            .iter()
            .find(|t| t.eq_ignore_ascii_case("en") || t.to_ascii_lowercase().starts_with("en-"))
            .and_then(|t| try_lang_engine(t))
    };

    let req_lower = preferred_lang.trim().to_ascii_lowercase();
    let (engine, chosen_lang) = match req_lower.as_str() {
        "vie" | "vi" | "vi-vn" | "vie+eng" => {
            // Require genuine Vietnamese WinRT pack when Vietnamese is requested so diacritics are never lost;
            // callers in Auto mode cleanly fall back to bundled offline Tesseract (`vie+eng`).
            find_vi().ok_or_else(|| {
                "WINRT_LANG_UNAVAILABLE:vi — Windows OCR chưa cài gói Tiếng Việt (vi-VN).".to_string()
            })?
        }
        "eng" | "en" | "en-us" => find_en()
            .or_else(|| {
                OcrEngine::TryCreateFromUserProfileLanguages()
                    .ok()
                    .map(|e| (e, "UserProfile".to_string()))
            })
            .ok_or_else(|| {
                "WINRT_LANG_UNAVAILABLE:en — No English WinRT OCR pack available.".to_string()
            })?,
        _ => find_vi()
            .or_else(find_en)
            .or_else(|| {
                OcrEngine::TryCreateFromUserProfileLanguages()
                    .ok()
                    .map(|e| (e, "UserProfile".to_string()))
            })
            .ok_or_else(|| "WINRT_UNAVAILABLE: No Windows WinRT OCR engine available".to_string())?,
    };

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
                                words.push(WinRtOcrWordDto {
                                    text: txt,
                                    rect: WinRtOcrRectDto {
                                        x: nx,
                                        y: ny,
                                        width: nw,
                                        height: nh,
                                    },
                                    confidence: 95.0,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(WinRtOcrPageResultDto {
        page_number,
        text: full_text,
        words,
        engine_name: format!("Windows.Media.Ocr ({chosen_lang})"),
    })
}

#[cfg(not(target_os = "windows"))]
pub fn recognize_rgba_page_winrt_internal(
    _page_number: u32,
    _rgba: &[u8],
    _width: u32,
    _height: u32,
    _preferred_lang: &str,
) -> Result<WinRtOcrPageResultDto, String> {
    Err("WINRT_UNAVAILABLE: Windows WinRT OCR is only available on Windows".to_string())
}

#[tauri::command]
pub async fn inspect_winrt_ocr_env() -> Result<WinRtOcrEnvDto, String> {
    tauri::async_runtime::spawn_blocking(inspect_winrt_ocr_env_internal)
        .await
        .map_err(|e| format!("inspect_winrt_ocr_env task failed: {e}"))
}

#[tauri::command]
pub async fn recognize_page_winrt_ocr(request: Request<'_>) -> Result<WinRtOcrPageResultDto, String> {
    let params: WinRtRecognizeParams = extract_header_params(&request)?;
    let rgba = extract_raw_body(&request)?.to_vec();
    tauri::async_runtime::spawn_blocking(move || {
        recognize_rgba_page_winrt_internal(
            params.page_number,
            &rgba,
            params.width,
            params.height,
            &params.language,
        )
    })
    .await
    .map_err(|e| format!("recognize_page_winrt_ocr task failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_winrt_ocr_rejects_empty_and_undersized_buffers() {
        assert!(recognize_rgba_page_winrt_internal(1, &[], 0, 0, "auto").is_err());
        assert!(recognize_rgba_page_winrt_internal(1, &[255; 10], 16, 16, "auto").is_err());
    }

    #[test]
    fn test_winrt_ocr_env_and_blank_rgba_invocation() {
        let env = inspect_winrt_ocr_env_internal();
        if !env.available {
            return;
        }
        let white_rgba = vec![255u8; 64 * 64 * 4];
        let res = recognize_rgba_page_winrt_internal(1, &white_rgba, 64, 64, "auto")
            .expect("WinRT OCR must run cleanly on valid RGBA buffer");
        assert_eq!(res.page_number, 1);
        assert!(res.engine_name.starts_with("Windows.Media.Ocr"));
    }
}
