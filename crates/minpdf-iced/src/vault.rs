//! Visual e-Signature Vault (`%APPDATA%\MinPDF\signatures.json`)
//! Supports hand-drawn ink signatures (rasterized to crisp transparent PNG),
//! stylized typed signatures, and uploaded signature images with automatic white-background removal.

use image::{ImageFormat, Rgba, RgbaImage};
use minpdf_core::overlay::strip_white_background_to_png;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedVisualSignature {
    pub id: u64,
    pub label: String,
    /// `"drawn"` | `"typed"` | `"image"`
    pub kind: String,
    /// Raw transparent PNG bytes (base64-free compact Vec<u8> serialized as hex or bytes)
    pub png_bytes: Vec<u8>,
    pub typed_text: String,
    pub ink_color_hex: String,
}

fn vault_path() -> Option<PathBuf> {
    #[cfg(test)]
    {
        None
    }
    #[cfg(not(test))]
    {
        Some(dirs::config_dir()?.join("MinPDF").join("signatures.json"))
    }
}

pub fn load_signature_vault() -> Vec<SavedVisualSignature> {
    vault_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_signature_vault(list: &[SavedVisualSignature]) {
    if let Some(path) = vault_path() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(list) {
            let _ = fs::write(path, json);
        }
    }
}

/// Imports an uploaded PNG/JPG/WebP signature image and automatically removes its white paper background.
pub fn import_signature_image_auto_transparent(raw_bytes: &[u8]) -> Result<Vec<u8>, String> {
    strip_white_background_to_png(raw_bytes, 232)
}

/// Rasterizes hand-drawn normalized strokes (`0..1` inside signature pad) into a crisp anti-aliased transparent PNG.
pub fn rasterize_drawn_signature_png(
    strokes: &[Vec<[f32; 2]>],
    ink_rgb: [u8; 3],
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    if strokes.iter().all(|s| s.len() < 2) {
        return Err("Draw at least one stroke in the signature pad first".into());
    }
    let w = width.clamp(120, 1200);
    let h = height.clamp(60, 500);
    let mut img = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0]));
    let radius = (w as f32 / 140.0).clamp(1.6, 3.6);

    for stroke in strokes {
        for pair in stroke.windows(2) {
            let x0 = pair[0][0].clamp(0.0, 1.0) * (w - 1) as f32;
            let y0 = pair[0][1].clamp(0.0, 1.0) * (h - 1) as f32;
            let x1 = pair[1][0].clamp(0.0, 1.0) * (w - 1) as f32;
            let y1 = pair[1][1].clamp(0.0, 1.0) * (h - 1) as f32;
            let dist = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
            let steps = (dist * 2.0).ceil().max(1.0) as i32;
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let cx = x0 + (x1 - x0) * t;
                let cy = y0 + (y1 - y0) * t;
                let min_x = (cx - radius - 1.0).floor().max(0.0) as u32;
                let max_x = (cx + radius + 1.0).ceil().min((w - 1) as f32) as u32;
                let min_y = (cy - radius - 1.0).floor().max(0.0) as u32;
                let max_y = (cy + radius + 1.0).ceil().min((h - 1) as f32) as u32;
                for py in min_y..=max_y {
                    for px in min_x..=max_x {
                        let d = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                        if d <= radius + 0.8 {
                            let cov = ((radius + 0.8 - d) / 1.1).clamp(0.0, 1.0);
                            let alpha = (cov * 255.0).round() as u8;
                            let cur = img.get_pixel_mut(px, py);
                            if alpha > cur[3] {
                                *cur = Rgba([ink_rgb[0], ink_rgb[1], ink_rgb[2], alpha]);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| format!("Failed encoding drawn signature PNG: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawn_signature_rasterizes_to_transparent_png_with_ink_pixels() {
        let strokes = vec![vec![[0.1, 0.6], [0.4, 0.3], [0.85, 0.55]]];
        let png =
            rasterize_drawn_signature_png(&strokes, [15, 23, 66], 320, 120).expect("rasterize");
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(0, 0)[3], 0, "Corner must remain transparent");
        let opaque_pixels = img.pixels().filter(|p| p[3] > 180).count();
        assert!(
            opaque_pixels > 100,
            "Signature ink strokes must be rendered"
        );
    }
}
