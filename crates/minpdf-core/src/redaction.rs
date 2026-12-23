use crate::annotations::{normalize_box, visual_rect_to_pdf_rect};
use crate::crypto::{load_pdf_decrypted, reencrypt_if_needed};
use crate::overlay::{EmbeddedUnicodeFont, FONT_SANS_BOLD};
use crate::pdf_utils::{
    deref, obj_f64, parse_hex_rgb as safe_parse_hex_rgb, protect_metadata_streams_from_compression,
    resolve_page_box_and_rot,
};
use crate::security::scrub_metadata_in_doc;
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactionRegionDto {
    /// 1-based page number
    pub page_number: u32,
    /// Normalized visual rect [x, y, width, height] in 0..1 (top-left origin),
    /// OR raw PDF rect [x, y, width, height] when `is_normalized == false`.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default = "default_true")]
    pub is_normalized: bool,
    #[serde(default)]
    pub fill_color_hex: Option<String>,
    #[serde(default)]
    pub overlay_text: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactionRequestDto {
    pub regions: Vec<RedactionRegionDto>,
    #[serde(default = "default_true")]
    pub scrub_metadata: bool,
    #[serde(default = "default_true")]
    pub draw_redaction_boxes: bool,
    #[serde(default)]
    pub password: Option<String>,
}

type RedactStreamOutput = (Vec<u8>, bool, Vec<(Vec<u8>, ObjectId)>);

#[derive(Clone, Copy)]
struct Matrix {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Matrix {
    const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    fn multiply(self, m: Self) -> Self {
        Self {
            a: m.a * self.a + m.b * self.c,
            b: m.a * self.b + m.b * self.d,
            c: m.c * self.a + m.d * self.c,
            d: m.c * self.b + m.d * self.d,
            e: m.e * self.a + m.f * self.c + self.e,
            f: m.e * self.b + m.f * self.d + self.f,
        }
    }

    fn transform_point(self, x: f64, y: f64) -> (f64, f64) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }
}

#[derive(Clone)]
struct FontMetrics {
    is_two_byte: bool,
    default_width: f64, // in 1/1000 em
    widths: HashMap<u16, f64>,
    width_ranges: Vec<(u16, u16, f64)>,
}

impl Default for FontMetrics {
    fn default() -> Self {
        Self {
            is_two_byte: false,
            default_width: 550.0,
            widths: HashMap::new(),
            width_ranges: Vec::new(),
        }
    }
}

impl FontMetrics {
    fn glyph_width_thousandths(&self, code: u16) -> f64 {
        if let Some(&w) = self.widths.get(&code) {
            return w;
        }
        for &(start, end, w) in &self.width_ranges {
            if code >= start && code <= end {
                return w;
            }
        }
        self.default_width
    }
}

#[derive(Clone)]
struct GraphicsState {
    ctm: Matrix,
    font_name: Vec<u8>,
    font_size: f64,
    leading: f64,
    horiz_scale: f64,
    char_space: f64,
    word_space: f64,
    text_rise: f64,
}

impl Default for GraphicsState {
    fn default() -> Self {
        Self {
            ctm: Matrix::IDENTITY,
            font_name: Vec::new(),
            font_size: 12.0,
            leading: 0.0,
            horiz_scale: 1.0,
            char_space: 0.0,
            word_space: 0.0,
            text_rise: 0.0,
        }
    }
}

fn parse_font_metrics(
    doc: &Document,
    resources: Option<&Dictionary>,
) -> HashMap<Vec<u8>, FontMetrics> {
    let mut map = HashMap::new();
    let Some(res) = resources else {
        return map;
    };
    let Some(font_dict) = res
        .get(b"Font")
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_dict().ok())
    else {
        return map;
    };

    for (name, val) in font_dict.iter() {
        let Some(fdict) = deref(doc, val).and_then(|o| o.as_dict().ok()) else {
            continue;
        };
        let subtype = fdict
            .get(b"Subtype")
            .ok()
            .and_then(|o| o.as_name_str().ok())
            .unwrap_or("");
        let mut metrics = FontMetrics::default();

        if subtype == "Type0" {
            metrics.is_two_byte = true;
            metrics.default_width = 1000.0;
            if let Some(desc_arr) = fdict
                .get(b"DescendantFonts")
                .ok()
                .and_then(|o| deref(doc, o))
                .and_then(|o| o.as_array().ok())
            {
                if let Some(cid_dict) = desc_arr
                    .first()
                    .and_then(|o| deref(doc, o))
                    .and_then(|o| o.as_dict().ok())
                {
                    if let Some(dw) = cid_dict.get(b"DW").ok().and_then(obj_f64) {
                        metrics.default_width = dw;
                    }
                    if let Some(w_arr) = cid_dict
                        .get(b"W")
                        .ok()
                        .and_then(|o| deref(doc, o))
                        .and_then(|o| o.as_array().ok())
                    {
                        let mut i = 0;
                        while i + 1 < w_arr.len() {
                            let start_cid = w_arr[i].as_i64().unwrap_or(0).clamp(0, 65535) as u16;
                            match deref(doc, &w_arr[i + 1]) {
                                Some(Object::Array(widths)) => {
                                    for (off, wv) in widths.iter().enumerate() {
                                        if let Some(w) = obj_f64(wv) {
                                            metrics
                                                .widths
                                                .insert(start_cid.saturating_add(off as u16), w);
                                        }
                                    }
                                    i += 2;
                                }
                                Some(other) => {
                                    if i + 2 < w_arr.len() {
                                        let end_cid = other
                                            .as_i64()
                                            .unwrap_or(start_cid as i64)
                                            .clamp(0, 65535)
                                            as u16;
                                        if let Some(w) = obj_f64(&w_arr[i + 2]) {
                                            metrics.width_ranges.push((
                                                start_cid.min(end_cid),
                                                start_cid.max(end_cid),
                                                w,
                                            ));
                                        }
                                        i += 3;
                                    } else {
                                        break;
                                    }
                                }
                                None => break,
                            }
                        }
                    }
                }
            }
        } else {
            let first_char = fdict
                .get(b"FirstChar")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0)
                .clamp(0, 65535) as u16;
            if let Some(fd) = fdict
                .get(b"FontDescriptor")
                .ok()
                .and_then(|o| deref(doc, o))
                .and_then(|o| o.as_dict().ok())
            {
                if let Some(mw) = fd.get(b"MissingWidth").ok().and_then(obj_f64) {
                    if mw > 0.0 {
                        metrics.default_width = mw;
                    }
                }
            }
            if let Some(w_arr) = fdict
                .get(b"Widths")
                .ok()
                .and_then(|o| deref(doc, o))
                .and_then(|o| o.as_array().ok())
            {
                for (off, wv) in w_arr.iter().enumerate() {
                    if let Some(w) = obj_f64(wv) {
                        metrics
                            .widths
                            .insert(first_char.saturating_add(off as u16), w);
                    }
                }
            }
        }
        map.insert(name.clone(), metrics);
    }

    map
}

fn rects_intersect(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

fn rect_contains(outer: [f64; 4], inner: [f64; 4]) -> bool {
    outer[0] <= inner[0] && outer[1] <= inner[1] && outer[2] >= inner[2] && outer[3] >= inner[3]
}

fn point_in_rect(x: f64, y: f64, r: [f64; 4]) -> bool {
    x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3]
}

fn unit_square_bbox(ctm: Matrix) -> [f64; 4] {
    let pts = [
        ctm.transform_point(0.0, 0.0),
        ctm.transform_point(1.0, 0.0),
        ctm.transform_point(0.0, 1.0),
        ctm.transform_point(1.0, 1.0),
    ];
    let min_x = pts.iter().map(|p| p.0).fold(f64::MAX, f64::min);
    let min_y = pts.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let max_x = pts.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    let max_y = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    [min_x, min_y, max_x, max_y]
}

fn expand_bbox(cur: &mut Option<[f64; 4]>, x: f64, y: f64) {
    match cur {
        Some(b) => {
            b[0] = b[0].min(x);
            b[1] = b[1].min(y);
            b[2] = b[2].max(x);
            b[3] = b[3].max(y);
        }
        None => *cur = Some([x, y, x, y]),
    }
}

/// Permanently scrubs intersecting pixels inside a PDF `/Subtype /Image` XObject into a brand-new
/// cloned XObject (so shared images used elsewhere on the page or in other pages are untouched!).
/// Returns `Ok(Some(new_img_id))` if pixels were redacted, or `Ok(None)` if the image could not
/// be decoded cleanly and the caller should drop the `Do` operator (fail-closed!).
fn redact_image_xobject_pixels(
    doc: &mut Document,
    xid: ObjectId,
    ctm: Matrix,
    targets: &[[f64; 4]],
) -> Result<Option<ObjectId>, String> {
    let (width, height, bpc, channels, raw_pixels, orig_dict) = {
        let st = doc
            .get_object(xid)
            .and_then(|o| o.as_stream())
            .map_err(|e| format!("Image XObject lookup failed: {e}"))?;
        let w = st
            .dict
            .get(b"Width")
            .ok()
            .and_then(|o| deref(doc, o))
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(0) as usize;
        let h = st
            .dict
            .get(b"Height")
            .ok()
            .and_then(|o| deref(doc, o))
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(0) as usize;
        if w == 0 || h == 0 || w > 16_384 || h > 16_384 {
            return Ok(None);
        }
        let bpc = st
            .dict
            .get(b"BitsPerComponent")
            .ok()
            .and_then(|o| deref(doc, o))
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(8) as usize;
        let filter_name = st
            .dict
            .get(b"Filter")
            .ok()
            .and_then(|o| deref(doc, o))
            .and_then(|o| match o {
                Object::Name(n) => Some(String::from_utf8_lossy(n).to_string()),
                Object::Array(a) => a
                    .first()
                    .and_then(|x| x.as_name_str().ok())
                    .map(|s| s.to_string()),
                _ => None,
            })
            .unwrap_or_default();

        if filter_name == "DCTDecode" {
            // Decode JPEG bytes to RGB8 using `image` crate
            let Ok(dyn_img) =
                image::load_from_memory_with_format(&st.content, image::ImageFormat::Jpeg)
            else {
                return Ok(None);
            };
            let rgb = dyn_img.to_rgb8();
            let (rw, rh) = rgb.dimensions();
            (
                rw as usize,
                rh as usize,
                8usize,
                3usize,
                rgb.into_raw(),
                st.dict.clone(),
            )
        } else if (filter_name.is_empty() || filter_name == "FlateDecode") && bpc == 8 {
            let cs_name = st
                .dict
                .get(b"ColorSpace")
                .ok()
                .and_then(|o| deref(doc, o))
                .and_then(|o| o.as_name_str().ok())
                .unwrap_or("DeviceRGB");
            let ch = match cs_name {
                "DeviceGray" => 1usize,
                "DeviceRGB" => 3usize,
                "DeviceCMYK" => 4usize,
                _ => return Ok(None),
            };
            let has_predictor = st
                .dict
                .get(b"DecodeParms")
                .ok()
                .and_then(|o| deref(doc, o))
                .and_then(|o| o.as_dict().ok())
                .and_then(|dp| dp.get(b"Predictor").ok())
                .and_then(|o| o.as_i64().ok())
                .is_some_and(|p| p > 1);
            if has_predictor {
                return Ok(None);
            }
            let decoded = if filter_name == "FlateDecode" {
                let mut dec = ZlibDecoder::new(st.content.as_slice());
                let mut buf = Vec::new();
                if dec.read_to_end(&mut buf).is_err() {
                    return Ok(None);
                }
                buf
            } else {
                st.content.clone()
            };
            if decoded.len() < w.saturating_mul(h).saturating_mul(ch) {
                return Ok(None);
            }
            (w, h, bpc, ch, decoded, st.dict.clone())
        } else {
            return Ok(None);
        }
    };

    let _ = bpc;
    let mut pixels = raw_pixels;
    let mut scrubbed_any = false;
    let wf = width as f64;
    let hf = height as f64;

    for py in 0..height {
        let v = 1.0 - ((py as f64 + 0.5) / hf);
        for px in 0..width {
            let u = (px as f64 + 0.5) / wf;
            let (page_x, page_y) = ctm.transform_point(u, v);
            if targets.iter().any(|&t| point_in_rect(page_x, page_y, t)) {
                let idx = (py * width + px) * channels;
                if idx + channels <= pixels.len() {
                    scrubbed_any = true;
                    match channels {
                        1 => pixels[idx] = 0,
                        3 => {
                            pixels[idx] = 0;
                            pixels[idx + 1] = 0;
                            pixels[idx + 2] = 0;
                        }
                        4 => {
                            pixels[idx] = 0;
                            pixels[idx + 1] = 0;
                            pixels[idx + 2] = 0;
                            pixels[idx + 3] = 255; // K=100% black in DeviceCMYK
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    if !scrubbed_any {
        return Ok(None);
    }

    // Re-encode scrubbed pixels losslessly with FlateDecode so ZERO original DCT/pixel residue remains!
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&pixels)
        .map_err(|e| format!("Failed compressing redacted image pixels: {e}"))?;
    let compressed = enc
        .finish()
        .map_err(|e| format!("Failed finalizing redacted image stream: {e}"))?;

    let mut new_dict = orig_dict;
    new_dict.set("Type", Object::Name(b"XObject".to_vec()));
    new_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    new_dict.set("Width", Object::Integer(width as i64));
    new_dict.set("Height", Object::Integer(height as i64));
    new_dict.set("BitsPerComponent", Object::Integer(8));
    new_dict.set(
        "ColorSpace",
        Object::Name(match channels {
            1 => b"DeviceGray".to_vec(),
            4 => b"DeviceCMYK".to_vec(),
            _ => b"DeviceRGB".to_vec(),
        }),
    );
    new_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    new_dict.remove(b"DecodeParms");
    new_dict.remove(b"Length");

    let new_id = doc.add_object(Object::Stream(Stream::new(new_dict, compressed)));
    Ok(Some(new_id))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PiiMatch {
    pub category: String,
    pub matched_text: String,
    pub byte_start: usize,
    pub byte_end: usize,
}

fn luhn_valid(digits: &str) -> bool {
    let nums: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(13..=19).contains(&nums.len()) {
        return false;
    }
    let mut sum = 0u32;
    let mut double = false;
    for &d in nums.iter().rev() {
        let mut v = d;
        if double {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        sum += v;
        double = !double;
    }
    sum.is_multiple_of(10)
}

/// Scans text for sensitive PII patterns: Email, Vietnamese Phone (`+84`/`0[35789]`),
/// 12-digit Vietnamese CCCD, Luhn-verified Credit Card numbers, and an optional custom regex.
pub fn scan_text_for_pii(text: &str, custom_regex: Option<&str>) -> Result<Vec<PiiMatch>, String> {
    static EMAIL_RE: OnceLock<Regex> = OnceLock::new();
    static PHONE_VN_RE: OnceLock<Regex> = OnceLock::new();
    static CCCD_RE: OnceLock<Regex> = OnceLock::new();
    static CARD_RE: OnceLock<Regex> = OnceLock::new();

    let email_re = EMAIL_RE.get_or_init(|| {
        Regex::new(r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b").unwrap()
    });
    let phone_re = PHONE_VN_RE
        .get_or_init(|| Regex::new(r"(?:\+84|0)(?:3|5|7|8|9)(?:[\s.\-]?\d){8}\b").unwrap());
    let cccd_re = CCCD_RE.get_or_init(|| Regex::new(r"\b0\d{11}\b").unwrap());
    let card_re = CARD_RE.get_or_init(|| Regex::new(r"\b(?:\d[\s\-]?){13,19}\b").unwrap());

    let mut matches = Vec::new();
    let mut seen: HashSet<(usize, usize)> = HashSet::new();

    for m in email_re.find_iter(text) {
        if seen.insert((m.start(), m.end())) {
            matches.push(PiiMatch {
                category: "Email".to_string(),
                matched_text: m.as_str().to_string(),
                byte_start: m.start(),
                byte_end: m.end(),
            });
        }
    }
    for m in card_re.find_iter(text) {
        let s = m.as_str().trim();
        if luhn_valid(s) && seen.insert((m.start(), m.end())) {
            matches.push(PiiMatch {
                category: "CreditCard".to_string(),
                matched_text: s.to_string(),
                byte_start: m.start(),
                byte_end: m.end(),
            });
        }
    }
    for m in cccd_re.find_iter(text) {
        if seen.insert((m.start(), m.end())) {
            matches.push(PiiMatch {
                category: "CCCD".to_string(),
                matched_text: m.as_str().to_string(),
                byte_start: m.start(),
                byte_end: m.end(),
            });
        }
    }
    for m in phone_re.find_iter(text) {
        if seen.insert((m.start(), m.end())) {
            matches.push(PiiMatch {
                category: "PhoneVN".to_string(),
                matched_text: m.as_str().to_string(),
                byte_start: m.start(),
                byte_end: m.end(),
            });
        }
    }

    if let Some(pat) = custom_regex.map(str::trim).filter(|s| !s.is_empty()) {
        let re = Regex::new(pat).map_err(|e| format!("Invalid custom regex '{pat}': {e}"))?;
        for m in re.find_iter(text) {
            if !m.is_empty() && seen.insert((m.start(), m.end())) {
                matches.push(PiiMatch {
                    category: "Custom".to_string(),
                    matched_text: m.as_str().to_string(),
                    byte_start: m.start(),
                    byte_end: m.end(),
                });
            }
        }
    }

    matches.sort_by_key(|m| m.byte_start);
    Ok(matches)
}

fn glyph_bbox_in_page_space(
    x_text: f64,
    signed_adv: f64,
    gs: &GraphicsState,
    tm: Matrix,
) -> [f64; 4] {
    let trm = gs.ctm.multiply(tm);
    let fs = if gs.font_size.abs() < 0.001 {
        if gs.font_size < 0.0 {
            -0.001
        } else {
            0.001
        }
    } else {
        gs.font_size
    };
    let y_a = gs.text_rise - fs * 0.25;
    let y_b = gs.text_rise + fs * 0.95;
    let y_bot = y_a.min(y_b);
    let y_top = y_a.max(y_b);

    let x_end = if signed_adv.abs() < 0.01 {
        x_text + 0.01
    } else {
        x_text + signed_adv
    };
    let x_min = x_text.min(x_end);
    let x_max = x_text.max(x_end);

    let pts = [
        trm.transform_point(x_min, y_bot),
        trm.transform_point(x_max, y_bot),
        trm.transform_point(x_min, y_top),
        trm.transform_point(x_max, y_top),
    ];
    let min_x = pts.iter().map(|p| p.0).fold(f64::MAX, f64::min);
    let min_y = pts.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let max_x = pts.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    let max_y = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    [min_x, min_y, max_x, max_y]
}

/// Processes a PDF string operand glyph-by-glyph using real font `/Widths`/`/W` metrics,
/// replacing any glyph intersecting `targets` with a TJ numeric displacement so surviving
/// adjacent text on the same line stays perfectly aligned AND zero secret bytes remain!
fn filter_text_bytes_to_tj_array(
    bytes: &[u8],
    fmt: StringFormat,
    gs: &GraphicsState,
    tm: &mut Matrix,
    metrics: &FontMetrics,
    targets: &[[f64; 4]],
) -> (Vec<Object>, bool) {
    let mut tj_items: Vec<Object> = Vec::new();
    let mut cur_run: Vec<u8> = Vec::new();
    let mut removed_any = false;
    let mut skip_displacement_thousandths = 0.0f64;
    let mut x_cursor = 0.0f64;

    let step = if metrics.is_two_byte && bytes.len() >= 2 && bytes.len().is_multiple_of(2) {
        2usize
    } else {
        1usize
    };

    let fs_eff = if gs.font_size.abs() < 1e-6 {
        1.0
    } else {
        gs.font_size
    };
    let hs_eff = if gs.horiz_scale.abs() < 1e-6 {
        1.0
    } else {
        gs.horiz_scale
    };

    let mut i = 0;
    while i < bytes.len() {
        let end = (i + step).min(bytes.len());
        let chunk = &bytes[i..end];
        let code = if chunk.len() == 2 {
            u16::from_be_bytes([chunk[0], chunk[1]])
        } else {
            chunk[0] as u16
        };

        let w_thousandths = metrics.glyph_width_thousandths(code);
        let word_sp = if step == 1 && chunk[0] == b' ' {
            gs.word_space
        } else {
            0.0
        };
        let adv = ((w_thousandths / 1000.0) * fs_eff + gs.char_space + word_sp) * gs.horiz_scale;
        let bbox = glyph_bbox_in_page_space(x_cursor, adv, gs, *tm);

        let hit = targets.iter().any(|&t| rects_intersect(bbox, t));
        if hit {
            removed_any = true;
            if !cur_run.is_empty() {
                tj_items.push(Object::String(std::mem::take(&mut cur_run), fmt));
            }
            let tj_delta = -(adv / (fs_eff * hs_eff)) * 1000.0;
            skip_displacement_thousandths += tj_delta;
        } else {
            if skip_displacement_thousandths.abs() > 0.01 {
                tj_items.push(Object::Real(skip_displacement_thousandths as f32));
                skip_displacement_thousandths = 0.0;
            }
            cur_run.extend_from_slice(chunk);
        }

        x_cursor += adv;
        i = end;
    }

    if !cur_run.is_empty() {
        tj_items.push(Object::String(cur_run, fmt));
    }
    if skip_displacement_thousandths.abs() > 0.01 {
        tj_items.push(Object::Real(skip_displacement_thousandths as f32));
    }

    *tm = tm.multiply(Matrix {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: x_cursor,
        f: 0.0,
    });

    (tj_items, removed_any)
}

/// Safely reads all page content streams separated by whitespace (preventing `ET`+`BT` token fusion).
fn get_page_content_safe(doc: &Document, page_id: ObjectId) -> Result<Vec<u8>, String> {
    let pdict = doc
        .get_object(page_id)
        .and_then(|o| o.as_dict())
        .map_err(|e| format!("Page dict error: {e}"))?;
    let Ok(contents) = pdict.get(b"Contents") else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    let mut append_stream = |sid: ObjectId| -> Result<(), String> {
        if let Ok(Object::Stream(st)) = doc.get_object(sid) {
            let decoded = st
                .decompressed_content()
                .unwrap_or_else(|_| st.content.clone());
            if !out.is_empty() {
                out.push(b'\n');
            }
            out.extend_from_slice(&decoded);
        }
        Ok(())
    };

    match contents {
        Object::Reference(id) => match doc.get_object(*id) {
            Ok(Object::Stream(_)) => append_stream(*id)?,
            Ok(Object::Array(arr)) => {
                for item in arr {
                    if let Ok(sid) = item.as_reference() {
                        append_stream(sid)?;
                    }
                }
            }
            _ => {}
        },
        Object::Array(arr) => {
            for item in arr {
                if let Ok(sid) = item.as_reference() {
                    append_stream(sid)?;
                }
            }
        }
        _ => {}
    }

    Ok(out)
}

fn resolve_page_resources(doc: &Document, page_id: ObjectId) -> Option<Dictionary> {
    let mut cur = Some(page_id);
    let mut visited = HashSet::new();
    while let Some(id) = cur {
        if !visited.insert(id) {
            break;
        }
        let Ok(d) = doc.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        if let Ok(res_obj) = d.get(b"Resources") {
            if let Some(res_dict) = deref(doc, res_obj).and_then(|o| o.as_dict().ok()) {
                return Some(res_dict.clone());
            }
        }
        cur = d.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    None
}

fn redact_content_stream_recursive(
    doc: &mut Document,
    content_bytes: &[u8],
    resources: Option<&Dictionary>,
    targets: &[[f64; 4]],
    initial_ctm: Matrix,
    depth: usize,
    clone_counter: &mut usize,
) -> Result<RedactStreamOutput, String> {
    if depth > 16 {
        return Err(
            "REDACTION_DEPTH_EXCEEDED: Form XObject nesting exceeds safe limit (16); refusing partial redaction"
                .to_string(),
        );
    }
    if content_bytes.is_empty() {
        return Ok((Vec::new(), false, Vec::new()));
    }

    let decoded = Content::decode(content_bytes)
        .map_err(|e| format!("Failed to decode content stream: {e}"))?;
    let fonts = parse_font_metrics(doc, resources);
    let default_metrics = FontMetrics::default();

    let mut gs = GraphicsState {
        ctm: initial_ctm,
        ..Default::default()
    };
    let mut stack: Vec<GraphicsState> = Vec::new();
    let mut tm = Matrix::IDENTITY;
    let mut tlm = Matrix::IDENTITY;
    let mut new_ops: Vec<Operation> = Vec::with_capacity(decoded.operations.len());
    let mut modified = false;
    let mut cloned_xobjects: Vec<(Vec<u8>, ObjectId)> = Vec::new();
    let mut pending_path_ops: Vec<Operation> = Vec::new();
    let mut pending_path_bbox: Option<[f64; 4]> = None;
    let mut pending_path_clip: Option<Operation> = None;

    let flush_pending_path = |new_ops: &mut Vec<Operation>,
                              pending_ops: &mut Vec<Operation>,
                              pending_bbox: &mut Option<[f64; 4]>,
                              pending_clip: &mut Option<Operation>| {
        if !pending_ops.is_empty() {
            new_ops.append(pending_ops);
        }
        if let Some(clip_op) = pending_clip.take() {
            new_ops.push(clip_op);
        }
        *pending_bbox = None;
    };

    for mut op in decoded.operations {
        match op.operator.as_str() {
            "m" | "l" => {
                if op.operands.len() >= 2 {
                    if let (Some(x), Some(y)) = (obj_f64(&op.operands[0]), obj_f64(&op.operands[1]))
                    {
                        let (px, py) = gs.ctm.transform_point(x, y);
                        expand_bbox(&mut pending_path_bbox, px, py);
                    }
                }
                pending_path_ops.push(op);
                continue;
            }
            "c" => {
                if op.operands.len() >= 6 {
                    for pair in [(0, 1), (2, 3), (4, 5)] {
                        if let (Some(x), Some(y)) =
                            (obj_f64(&op.operands[pair.0]), obj_f64(&op.operands[pair.1]))
                        {
                            let (px, py) = gs.ctm.transform_point(x, y);
                            expand_bbox(&mut pending_path_bbox, px, py);
                        }
                    }
                }
                pending_path_ops.push(op);
                continue;
            }
            "v" | "y" => {
                if op.operands.len() >= 4 {
                    for pair in [(0, 1), (2, 3)] {
                        if let (Some(x), Some(y)) =
                            (obj_f64(&op.operands[pair.0]), obj_f64(&op.operands[pair.1]))
                        {
                            let (px, py) = gs.ctm.transform_point(x, y);
                            expand_bbox(&mut pending_path_bbox, px, py);
                        }
                    }
                }
                pending_path_ops.push(op);
                continue;
            }
            "re" => {
                if op.operands.len() >= 4 {
                    if let (Some(x), Some(y), Some(w), Some(h)) = (
                        obj_f64(&op.operands[0]),
                        obj_f64(&op.operands[1]),
                        obj_f64(&op.operands[2]),
                        obj_f64(&op.operands[3]),
                    ) {
                        for (cx, cy) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
                            let (px, py) = gs.ctm.transform_point(cx, cy);
                            expand_bbox(&mut pending_path_bbox, px, py);
                        }
                    }
                }
                pending_path_ops.push(op);
                continue;
            }
            "h" => {
                pending_path_ops.push(op);
                continue;
            }
            "W" | "W*" => {
                pending_path_clip = Some(op);
                continue;
            }
            "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                let hits_target = pending_path_bbox
                    .is_some_and(|pb| targets.iter().any(|&t| rects_intersect(pb, t)));
                if hits_target {
                    modified = true;
                    if let Some(clip_op) = pending_path_clip.take() {
                        // Preserve clipping path without painting the vector shape!
                        new_ops.append(&mut pending_path_ops);
                        new_ops.push(clip_op);
                        new_ops.push(Operation::new("n", vec![]));
                    } else {
                        pending_path_ops.clear();
                        new_ops.push(Operation::new("n", vec![]));
                    }
                    pending_path_bbox = None;
                } else {
                    flush_pending_path(
                        &mut new_ops,
                        &mut pending_path_ops,
                        &mut pending_path_bbox,
                        &mut pending_path_clip,
                    );
                    new_ops.push(op);
                }
                continue;
            }
            "n" => {
                flush_pending_path(
                    &mut new_ops,
                    &mut pending_path_ops,
                    &mut pending_path_bbox,
                    &mut pending_path_clip,
                );
                new_ops.push(op);
                continue;
            }
            _ => {
                flush_pending_path(
                    &mut new_ops,
                    &mut pending_path_ops,
                    &mut pending_path_bbox,
                    &mut pending_path_clip,
                );
            }
        }

        match op.operator.as_str() {
            "q" => {
                stack.push(gs.clone());
                new_ops.push(op);
            }
            "Q" => {
                if let Some(prev) = stack.pop() {
                    gs = prev;
                }
                new_ops.push(op);
            }
            "cm" => {
                if op.operands.len() >= 6 {
                    if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                        obj_f64(&op.operands[0]),
                        obj_f64(&op.operands[1]),
                        obj_f64(&op.operands[2]),
                        obj_f64(&op.operands[3]),
                        obj_f64(&op.operands[4]),
                        obj_f64(&op.operands[5]),
                    ) {
                        gs.ctm = gs.ctm.multiply(Matrix { a, b, c, d, e, f });
                    }
                }
                new_ops.push(op);
            }
            "BT" => {
                tm = Matrix::IDENTITY;
                tlm = Matrix::IDENTITY;
                new_ops.push(op);
            }
            "ET" => {
                new_ops.push(op);
            }
            "Tf" => {
                if op.operands.len() >= 2 {
                    if let Ok(name) = op.operands[0].as_name() {
                        gs.font_name = name.to_vec();
                    }
                    if let Some(sz) = obj_f64(&op.operands[1]) {
                        gs.font_size = sz;
                    }
                }
                new_ops.push(op);
            }
            "TL" => {
                if let Some(l) = op.operands.first().and_then(obj_f64) {
                    gs.leading = l;
                }
                new_ops.push(op);
            }
            "Tz" => {
                if let Some(z) = op.operands.first().and_then(obj_f64) {
                    gs.horiz_scale = z / 100.0;
                }
                new_ops.push(op);
            }
            "Tc" => {
                if let Some(c) = op.operands.first().and_then(obj_f64) {
                    gs.char_space = c;
                }
                new_ops.push(op);
            }
            "Tw" => {
                if let Some(w) = op.operands.first().and_then(obj_f64) {
                    gs.word_space = w;
                }
                new_ops.push(op);
            }
            "Ts" => {
                if let Some(r) = op.operands.first().and_then(obj_f64) {
                    gs.text_rise = r;
                }
                new_ops.push(op);
            }
            "Tm" => {
                if op.operands.len() >= 6 {
                    if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                        obj_f64(&op.operands[0]),
                        obj_f64(&op.operands[1]),
                        obj_f64(&op.operands[2]),
                        obj_f64(&op.operands[3]),
                        obj_f64(&op.operands[4]),
                        obj_f64(&op.operands[5]),
                    ) {
                        tm = Matrix { a, b, c, d, e, f };
                        tlm = tm;
                    }
                }
                new_ops.push(op);
            }
            "Td" | "TD" => {
                if op.operands.len() >= 2 {
                    if let (Some(tx), Some(ty)) =
                        (obj_f64(&op.operands[0]), obj_f64(&op.operands[1]))
                    {
                        if op.operator == "TD" {
                            gs.leading = -ty;
                        }
                        tlm = tlm.multiply(Matrix {
                            a: 1.0,
                            b: 0.0,
                            c: 0.0,
                            d: 1.0,
                            e: tx,
                            f: ty,
                        });
                        tm = tlm;
                    }
                }
                new_ops.push(op);
            }
            "T*" => {
                tlm = tlm.multiply(Matrix {
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: 1.0,
                    e: 0.0,
                    f: -gs.leading,
                });
                tm = tlm;
                new_ops.push(op);
            }
            "Tj" | "'" | "\"" => {
                let str_idx = if op.operator == "\"" { 2 } else { 0 };
                if op.operator == "\"" && op.operands.len() >= 3 {
                    if let Some(aw) = obj_f64(&op.operands[0]) {
                        gs.word_space = aw;
                    }
                    if let Some(ac) = obj_f64(&op.operands[1]) {
                        gs.char_space = ac;
                    }
                }
                if op.operator == "'" || op.operator == "\"" {
                    tlm = tlm.multiply(Matrix {
                        a: 1.0,
                        b: 0.0,
                        c: 0.0,
                        d: 1.0,
                        e: 0.0,
                        f: -gs.leading,
                    });
                    tm = tlm;
                }

                if let Some(Object::String(bytes, fmt)) = op.operands.get(str_idx) {
                    let metrics = fonts.get(&gs.font_name).unwrap_or(&default_metrics);
                    let (tj_items, removed) =
                        filter_text_bytes_to_tj_array(bytes, *fmt, &gs, &mut tm, metrics, targets);
                    if removed {
                        modified = true;
                        if op.operator == "\"" {
                            new_ops.push(Operation::new("Tw", vec![op.operands[0].clone()]));
                            new_ops.push(Operation::new("Tc", vec![op.operands[1].clone()]));
                            new_ops.push(Operation::new("T*", vec![]));
                        } else if op.operator == "'" {
                            new_ops.push(Operation::new("T*", vec![]));
                        }
                        if !tj_items.is_empty() {
                            new_ops.push(Operation::new("TJ", vec![Object::Array(tj_items)]));
                        }
                    } else {
                        new_ops.push(op);
                    }
                } else {
                    new_ops.push(op);
                }
            }
            "TJ" => {
                if let Some(Object::Array(items)) = op.operands.first() {
                    let metrics = fonts.get(&gs.font_name).unwrap_or(&default_metrics);
                    let mut out_items = Vec::with_capacity(items.len());
                    let mut op_modified = false;
                    let fs_eff = if gs.font_size.abs() < 1e-6 {
                        1.0
                    } else {
                        gs.font_size
                    };
                    for item in items {
                        match item {
                            Object::String(bytes, fmt) => {
                                let (sub, rem) = filter_text_bytes_to_tj_array(
                                    bytes, *fmt, &gs, &mut tm, metrics, targets,
                                );
                                if rem {
                                    op_modified = true;
                                }
                                out_items.extend(sub);
                            }
                            other => {
                                if let Some(adj) = obj_f64(other) {
                                    let shift = -(adj / 1000.0) * fs_eff * gs.horiz_scale;
                                    tm = tm.multiply(Matrix {
                                        a: 1.0,
                                        b: 0.0,
                                        c: 0.0,
                                        d: 1.0,
                                        e: shift,
                                        f: 0.0,
                                    });
                                }
                                out_items.push(other.clone());
                            }
                        }
                    }
                    if op_modified {
                        modified = true;
                        if !out_items.is_empty() {
                            new_ops.push(Operation::new("TJ", vec![Object::Array(out_items)]));
                        }
                    } else {
                        new_ops.push(op);
                    }
                } else {
                    new_ops.push(op);
                }
            }
            "Do" => {
                // Recurse into Form XObjects with UNIQUE cloned resource names so multi-invocation
                // Form XObjects never overwrite each other's redactions or corrupt unredacted calls!
                if let Some(Ok(xname)) = op.operands.first().map(|o| o.as_name()) {
                    let xname_owned = xname.to_vec();
                    let xobj_ref_opt = resources
                        .and_then(|r| r.get(b"XObject").ok())
                        .and_then(|o| deref(doc, o))
                        .and_then(|o| o.as_dict().ok())
                        .and_then(|xd| xd.get(&xname_owned).ok())
                        .and_then(|o| o.as_reference().ok());

                    if let Some(xid) = xobj_ref_opt {
                        let subtype_str = doc
                            .get_object(xid)
                            .ok()
                            .and_then(|o| o.as_stream().ok())
                            .and_then(|st| {
                                st.dict
                                    .get(b"Subtype")
                                    .ok()
                                    .and_then(|v| v.as_name_str().ok())
                                    .map(|s| s.to_string())
                            });

                        if subtype_str.as_deref() == Some("Image") {
                            let img_bbox = unit_square_bbox(gs.ctm);
                            if targets.iter().any(|&t| rects_intersect(img_bbox, t)) {
                                modified = true;
                                let fully_covered =
                                    targets.iter().any(|&t| rect_contains(t, img_bbox));
                                if fully_covered {
                                    // 100% covered -> drop the Do operator completely!
                                    continue;
                                }
                                if let Some(new_img_id) =
                                    redact_image_xobject_pixels(doc, xid, gs.ctm, targets)?
                                {
                                    let unique_name =
                                        format!("MinRedImg{}", *clone_counter).into_bytes();
                                    *clone_counter += 1;
                                    op.operands[0] = Object::Name(unique_name.clone());
                                    cloned_xobjects.push((unique_name, new_img_id));
                                } else {
                                    // Fail-closed: if image uses an undecodable codec, drop it rather than leak!
                                    continue;
                                }
                            }
                        } else if subtype_str.as_deref() == Some("Form") {
                            let (raw, mut form_dict, form_res, form_mat) = {
                                let st = doc
                                    .get_object(xid)
                                    .and_then(|o| o.as_stream())
                                    .map_err(|e| format!("Form XObject lookup failed: {e}"))?;
                                let raw = if st.dict.has(b"Filter") {
                                    st.decompressed_content().map_err(|e| {
                                        format!(
                                            "Failed to decompress Form XObject {:?} during redaction: {e}",
                                            xid
                                        )
                                    })?
                                } else {
                                    st.content.clone()
                                };
                                let form_res = st
                                    .dict
                                    .get(b"Resources")
                                    .ok()
                                    .and_then(|r| deref(doc, r))
                                    .and_then(|r| r.as_dict().ok())
                                    .cloned();
                                let form_mat = st
                                    .dict
                                    .get(b"Matrix")
                                    .ok()
                                    .and_then(|m| deref(doc, m))
                                    .and_then(|m| m.as_array().ok())
                                    .and_then(|a| {
                                        if a.len() >= 6 {
                                            Some(Matrix {
                                                a: obj_f64(&a[0])?,
                                                b: obj_f64(&a[1])?,
                                                c: obj_f64(&a[2])?,
                                                d: obj_f64(&a[3])?,
                                                e: obj_f64(&a[4])?,
                                                f: obj_f64(&a[5])?,
                                            })
                                        } else {
                                            None
                                        }
                                    })
                                    .unwrap_or(Matrix::IDENTITY);
                                (raw, st.dict.clone(), form_res, form_mat)
                            };

                            let combined_ctm = gs.ctm.multiply(form_mat);
                            let (new_raw, form_mod, nested_clones) =
                                redact_content_stream_recursive(
                                    doc,
                                    &raw,
                                    form_res.as_ref().or(resources),
                                    targets,
                                    combined_ctm,
                                    depth + 1,
                                    clone_counter,
                                )?;
                            if form_mod {
                                modified = true;
                                form_dict.remove(b"Filter");
                                form_dict.remove(b"DecodeParms");
                                if !nested_clones.is_empty() {
                                    let mut res_d = form_res.unwrap_or_default();
                                    let mut xdict = res_d
                                        .get(b"XObject")
                                        .ok()
                                        .and_then(|o| deref(doc, o))
                                        .and_then(|o| o.as_dict().ok())
                                        .cloned()
                                        .unwrap_or_default();
                                    for (cn, cid) in nested_clones {
                                        xdict.set(cn, Object::Reference(cid));
                                    }
                                    res_d.set("XObject", Object::Dictionary(xdict));
                                    form_dict.set("Resources", Object::Dictionary(res_d));
                                }
                                let new_form_id =
                                    doc.add_object(Object::Stream(Stream::new(form_dict, new_raw)));
                                let unique_name =
                                    format!("MinRedFm{}", *clone_counter).into_bytes();
                                *clone_counter += 1;
                                op.operands[0] = Object::Name(unique_name.clone());
                                cloned_xobjects.push((unique_name, new_form_id));
                            }
                        }
                    }
                }
                new_ops.push(op);
            }
            "BI" | "ID" | "EI" => {
                // Inline image intersects target -> fail-closed removal
                let img_bbox = unit_square_bbox(gs.ctm);
                if targets.iter().any(|&t| rects_intersect(img_bbox, t)) {
                    modified = true;
                } else {
                    new_ops.push(op);
                }
            }
            _ => new_ops.push(op),
        }
    }
    flush_pending_path(
        &mut new_ops,
        &mut pending_path_ops,
        &mut pending_path_bbox,
        &mut pending_path_clip,
    );

    if !modified {
        return Ok((content_bytes.to_vec(), false, Vec::new()));
    }

    let encoded = Content {
        operations: new_ops,
    }
    .encode()
    .map_err(|e| format!("Failed to encode redacted content stream: {e}"))?;

    Ok((encoded, true, cloned_xobjects))
}

fn parse_hex_rgb(hex: &str) -> [f64; 3] {
    safe_parse_hex_rgb(hex, [0.0, 0.0, 0.0])
}

/// Counts net unmatched `q` graphics-state saves so we can safely restore to root CTM before drawing boxes.
fn count_unclosed_q_depth(content_bytes: &[u8]) -> usize {
    let Ok(decoded) = Content::decode(content_bytes) else {
        return 0;
    };
    let mut depth = 0usize;
    for op in decoded.operations {
        match op.operator.as_str() {
            "q" => depth += 1,
            "Q" => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    depth
}

/// Recursively purges redacted Widget IDs from hierarchical `/AcroForm /Fields` -> `/Kids` trees,
/// removing parent fields whose children were all redacted (preventing `/V` leaks).
fn purge_widgets_from_field_array(
    doc: &mut Document,
    arr: Vec<Object>,
    removed_widgets: &HashSet<ObjectId>,
    depth: usize,
) -> Vec<Object> {
    if depth > 16 {
        return arr;
    }
    let mut kept = Vec::with_capacity(arr.len());
    for item in arr {
        match item {
            Object::Reference(fid) => {
                if removed_widgets.contains(&fid) {
                    continue;
                }
                let kids_opt = doc
                    .get_object(fid)
                    .ok()
                    .and_then(|o| o.as_dict().ok())
                    .and_then(|d| d.get(b"Kids").ok())
                    .and_then(|k| deref(doc, k))
                    .and_then(|k| k.as_array().ok())
                    .cloned();
                if let Some(kids) = kids_opt {
                    let orig_len = kids.len();
                    let new_kids =
                        purge_widgets_from_field_array(doc, kids, removed_widgets, depth + 1);
                    if new_kids.is_empty() && orig_len > 0 {
                        // All widget kids of this parent field were redacted -> drop parent (and its /V)!
                        continue;
                    }
                    if new_kids.len() != orig_len {
                        if let Ok(Object::Dictionary(ref mut fdict)) = doc.get_object_mut(fid) {
                            fdict.set("Kids", Object::Array(new_kids));
                        }
                    }
                }
                kept.push(Object::Reference(fid));
            }
            other => kept.push(other),
        }
    }
    kept
}

/// Removes text operators in a single target rect (used for Edit Original Text replacement).
pub fn remove_text_in_rect_internal(
    pdf_bytes: &[u8],
    region: &RedactionRegionDto,
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    redact_pdf_internal(
        pdf_bytes,
        &RedactionRequestDto {
            regions: vec![region.clone()],
            scrub_metadata: false,
            draw_redaction_boxes: false,
            password: password.map(|s| s.to_string()),
        },
    )
}

/// Hardened single-pass True PDF Redaction:
/// 1. Decrypts encrypted PDFs cleanly before redaction (and re-encrypts at the end preserving Owner/User).
/// 2. Purges intersecting text glyphs from page content streams AND nested/reused Form XObjects
///    using unique clone names & real font `/Widths`/`/W` metrics (fail-closed on unreadable Form XObjects).
/// 3. Removes intersecting `/Annots` (both indirect & inline), linked `/Popup`s, transitive `/IRT` replies,
///    AND recursively strips redacted fields & `/V`/`/XFA` from hierarchical `/AcroForm /Fields`.
/// 4. Wraps original stream in balanced `q ... Q` and draws solid redaction boxes + Vietnamese Unicode labels.
/// 5. Optionally scrubs metadata, `/StructTreeRoot`, `/Outlines`, `/Names`, `/OCProperties` & prunes orphans.
pub fn redact_pdf_internal(pdf_bytes: &[u8], req: &RedactionRequestDto) -> Result<Vec<u8>, String> {
    if req.regions.is_empty() {
        return Ok(pdf_bytes.to_vec());
    }

    let (mut doc, enc_ctx) = load_pdf_decrypted(pdf_bytes, req.password.as_deref())?;
    let pages = doc.get_pages();

    let mut by_page: HashMap<u32, Vec<&RedactionRegionDto>> = HashMap::new();
    for r in &req.regions {
        by_page.entry(r.page_number).or_default().push(r);
    }

    let mut removed_widget_ids: HashSet<ObjectId> = HashSet::new();
    let mut clone_counter: usize = 0;

    for (page_num, page_regions) in by_page {
        let Some(&page_id) = pages.get(&page_num) else {
            continue;
        };

        let (page_box, page_rot) = resolve_page_box_and_rot(&doc, page_id);

        let pdf_targets: Vec<[f64; 4]> = page_regions
            .iter()
            .map(|r| {
                if r.is_normalized {
                    visual_rect_to_pdf_rect([r.x, r.y, r.width, r.height], page_box, page_rot)
                } else {
                    normalize_box([r.x, r.y, r.x + r.width, r.y + r.height])
                }
            })
            .collect();

        // 1. Purge text operators in page content + nested Form XObjects
        let content_bytes = get_page_content_safe(&doc, page_id)?;
        let res_opt = resolve_page_resources(&doc, page_id);
        let (mut new_content, content_modified, cloned_xobjs) = redact_content_stream_recursive(
            &mut doc,
            &content_bytes,
            res_opt.as_ref(),
            &pdf_targets,
            Matrix::IDENTITY,
            0,
            &mut clone_counter,
        )?;

        // 2. Wrap original content in balanced q ... Q and append opaque redaction boxes + Vietnamese Unicode labels
        let mut drew_boxes = false;
        let mut label_font = EmbeddedUnicodeFont::new(FONT_SANS_BOLD, "MinPDFRed-Bold");
        let mut label_font_used = false;
        if req.draw_redaction_boxes {
            let unclosed_q = count_unclosed_q_depth(&new_content);
            let mut wrapped = Vec::with_capacity(new_content.len() + 256);
            wrapped.extend_from_slice(b"q\n");
            wrapped.extend_from_slice(&new_content);
            wrapped.push(b'\n');
            for _ in 0..=unclosed_q {
                wrapped.extend_from_slice(b"Q\n");
            }

            let mut box_ops = String::from("q\n");
            for (idx, pr) in pdf_targets.iter().enumerate() {
                let reg = page_regions[idx];
                let rgb = parse_hex_rgb(reg.fill_color_hex.as_deref().unwrap_or("#000000"));
                let (rx, ry, rw, rh) = (
                    pr[0],
                    pr[1],
                    (pr[2] - pr[0]).max(1.0),
                    (pr[3] - pr[1]).max(1.0),
                );
                box_ops.push_str(&format!(
                    "{:.4} {:.4} {:.4} rg {:.2} {:.2} {:.2} {:.2} re f\n",
                    rgb[0], rgb[1], rgb[2], rx, ry, rw, rh
                ));
                if let Some(ref label) = reg.overlay_text {
                    let trimmed = label.trim();
                    if !trimmed.is_empty() {
                        let fs = (rh * 0.52).clamp(7.0, 14.0);
                        let (hex, _) = label_font.encode_hex_and_measure(trimmed, fs);
                        label_font_used = true;
                        box_ops.push_str(&format!(
                            "BT /MinRedFont {fs:.1} Tf 1 1 1 rg {:.2} {:.2} Td {hex} Tj ET\n",
                            rx + 3.0,
                            ry + (rh - fs) * 0.5 + 1.0
                        ));
                    }
                }
            }
            box_ops.push_str("Q\n");
            wrapped.extend_from_slice(box_ops.as_bytes());
            new_content = wrapped;
            drew_boxes = true;
        }

        if content_modified || drew_boxes {
            let new_stream_id =
                doc.add_object(Object::Stream(Stream::new(Dictionary::new(), new_content)));
            let mut updated_res = res_opt.unwrap_or_default();
            if !cloned_xobjs.is_empty() {
                let mut xdict = updated_res
                    .get(b"XObject")
                    .ok()
                    .and_then(|o| deref(&doc, o))
                    .and_then(|o| o.as_dict().ok())
                    .cloned()
                    .unwrap_or_default();
                for (xn, xid) in cloned_xobjs {
                    xdict.set(xn, Object::Reference(xid));
                }
                updated_res.set("XObject", Object::Dictionary(xdict));
            }
            if label_font_used {
                let mut fdict = updated_res
                    .get(b"Font")
                    .ok()
                    .and_then(|o| deref(&doc, o))
                    .and_then(|o| o.as_dict().ok())
                    .cloned()
                    .unwrap_or_default();
                let unicode_font_id = label_font.write_to_doc(&mut doc);
                fdict.set("MinRedFont", Object::Reference(unicode_font_id));
                updated_res.set("Font", Object::Dictionary(fdict));
            }
            if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(page_id) {
                pdict.set("Contents", Object::Reference(new_stream_id));
                pdict.set("Resources", Object::Dictionary(updated_res));
            }
        }

        // 3. Remove intersecting annotations (indirect AND inline), linked /Popups & transitive /IRT replies
        let annots_opt = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Annots").ok().cloned());
        if let Some(aobj) = annots_opt {
            let arr = match aobj {
                Object::Array(a) => a,
                Object::Reference(aid) => doc
                    .get_object(aid)
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .cloned()
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            let mut hit_annot_ids: HashSet<ObjectId> = HashSet::new();
            let mut drop_inline_indices: HashSet<usize> = HashSet::new();

            let rect_hits = |doc: &Document, adict: &Dictionary| -> bool {
                adict
                    .get(b"Rect")
                    .ok()
                    .and_then(|o| deref(doc, o))
                    .and_then(|o| o.as_array().ok())
                    .and_then(|ra| {
                        if ra.len() >= 4 {
                            Some(normalize_box([
                                obj_f64(&ra[0])?,
                                obj_f64(&ra[1])?,
                                obj_f64(&ra[2])?,
                                obj_f64(&ra[3])?,
                            ]))
                        } else {
                            None
                        }
                    })
                    .is_some_and(|ar| pdf_targets.iter().any(|&t| rects_intersect(ar, t)))
            };

            for (idx, item) in arr.iter().enumerate() {
                match item {
                    Object::Reference(aid) => {
                        if let Ok(adict) = doc.get_object(*aid).and_then(|o| o.as_dict()) {
                            if rect_hits(&doc, adict) {
                                hit_annot_ids.insert(*aid);
                                if let Ok(Object::Reference(pid)) = adict.get(b"Popup") {
                                    hit_annot_ids.insert(*pid);
                                }
                                if adict
                                    .get(b"Subtype")
                                    .ok()
                                    .and_then(|o| o.as_name_str().ok())
                                    == Some("Widget")
                                {
                                    removed_widget_ids.insert(*aid);
                                }
                            }
                        }
                    }
                    Object::Dictionary(adict) if rect_hits(&doc, adict) => {
                        drop_inline_indices.insert(idx);
                    }
                    _ => {}
                }
            }

            // Transitively find all /IRT replies and /Popup annotations referencing hit_annot_ids!
            if !hit_annot_ids.is_empty() {
                loop {
                    let mut extra: HashSet<ObjectId> = HashSet::new();
                    for item in &arr {
                        if let Object::Reference(aid) = item {
                            if hit_annot_ids.contains(aid) {
                                continue;
                            }
                            if let Ok(adict) = doc.get_object(*aid).and_then(|o| o.as_dict()) {
                                for key in [b"IRT".as_slice(), b"Parent".as_slice()] {
                                    if let Ok(Object::Reference(pid)) = adict.get(key) {
                                        if hit_annot_ids.contains(pid) {
                                            extra.insert(*aid);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if extra.is_empty() {
                        break;
                    }
                    hit_annot_ids.extend(extra);
                }
            }

            if !hit_annot_ids.is_empty() || !drop_inline_indices.is_empty() {
                let kept: Vec<Object> = arr
                    .into_iter()
                    .enumerate()
                    .filter(|(idx, item)| {
                        if drop_inline_indices.contains(idx) {
                            return false;
                        }
                        match item {
                            Object::Reference(aid) => !hit_annot_ids.contains(aid),
                            _ => true,
                        }
                    })
                    .map(|(_, item)| item)
                    .collect();
                if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(page_id) {
                    if kept.is_empty() {
                        pdict.remove(b"Annots");
                    } else {
                        pdict.set("Annots", Object::Array(kept));
                    }
                }
            }
        }
    }

    // 4. Recursively purge redacted Widget fields (including /Kids trees, indirect /Fields, and /XFA)
    if !removed_widget_ids.is_empty() {
        if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
            let acro_ref = doc
                .get_object(root_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|c| c.get(b"AcroForm").ok().cloned());
            match acro_ref {
                Some(Object::Reference(af_id)) => {
                    let fields_opt = doc
                        .get_object(af_id)
                        .ok()
                        .and_then(|o| o.as_dict().ok())
                        .and_then(|d| d.get(b"Fields").ok())
                        .and_then(|f| deref(&doc, f))
                        .and_then(|f| f.as_array().ok())
                        .cloned();
                    if let Some(fields) = fields_opt {
                        let new_fields = purge_widgets_from_field_array(
                            &mut doc,
                            fields,
                            &removed_widget_ids,
                            0,
                        );
                        if let Ok(Object::Dictionary(ref mut af_dict)) = doc.get_object_mut(af_id) {
                            af_dict.set("Fields", Object::Array(new_fields));
                            af_dict.remove(b"XFA");
                        }
                    }
                }
                Some(Object::Dictionary(mut af_dict)) => {
                    let fields_opt = af_dict
                        .get(b"Fields")
                        .ok()
                        .and_then(|f| deref(&doc, f))
                        .and_then(|f| f.as_array().ok())
                        .cloned();
                    if let Some(fields) = fields_opt {
                        let new_fields = purge_widgets_from_field_array(
                            &mut doc,
                            fields,
                            &removed_widget_ids,
                            0,
                        );
                        af_dict.set("Fields", Object::Array(new_fields));
                        af_dict.remove(b"XFA");
                    }
                    if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(root_id) {
                        cat.set("AcroForm", Object::Dictionary(af_dict));
                    }
                }
                _ => {}
            }
        }
    }

    if req.scrub_metadata {
        // Deep redaction scrub: also strip Tagged PDF /StructTreeRoot, /Outlines, /Names, /OCProperties
        if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
            if let Ok(Object::Dictionary(ref mut catalog)) = doc.get_object_mut(root_id) {
                catalog.remove(b"StructTreeRoot");
                catalog.remove(b"Outlines");
                catalog.remove(b"Names");
                catalog.remove(b"OCProperties");
            }
        }
        scrub_metadata_in_doc(&mut doc);
    } else {
        doc.prune_objects();
    }

    protect_metadata_streams_from_compression(&mut doc);
    doc.compress();
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to serialize redacted PDF: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{encrypt_pdf_buffer, PdfEncryptOptions, PdfPermissionsDto};
    use crate::structure::build_test_pdf;

    #[test]
    fn test_true_redaction_purges_secret_on_encrypted_pdf_and_keeps_unicode_label() {
        let plain = build_test_pdf(&["SECRET_CCCD_012345678901"]);
        let encrypted = encrypt_pdf_buffer(
            &plain,
            &PdfEncryptOptions {
                user_password: "pass".into(),
                owner_password: "owner-secret".into(),
                permissions: PdfPermissionsDto::default(),
                current_password: None,
                encrypt_metadata: true,
            },
        )
        .unwrap();

        let redacted = redact_pdf_internal(
            &encrypted,
            &RedactionRequestDto {
                regions: vec![RedactionRegionDto {
                    page_number: 1,
                    x: 0.05,
                    y: 0.10,
                    width: 0.60,
                    height: 0.08,
                    is_normalized: true,
                    fill_color_hex: Some("#000000".into()),
                    overlay_text: Some("ĐÃ CHE KÍN".into()),
                }],
                scrub_metadata: true,
                draw_redaction_boxes: true,
                password: Some("pass".into()),
            },
        )
        .unwrap();

        // Must STILL be encrypted AND preserve separate owner password!
        assert!(Document::load_mem(&redacted).unwrap().is_encrypted());
        assert!(load_pdf_decrypted(&redacted, Some("owner-secret")).is_ok());

        let (doc, _) = load_pdf_decrypted(&redacted, Some("pass")).unwrap();
        let p1 = *doc.get_pages().get(&1).unwrap();
        let stream_text =
            String::from_utf8_lossy(&get_page_content_safe(&doc, p1).unwrap()).to_string();
        assert!(
            !stream_text.contains("SECRET_CCCD"),
            "Secret text must be purged! Got: {stream_text}"
        );
        assert!(
            stream_text.contains("/MinRedFont"),
            "Unicode redaction label must be rendered via /MinRedFont! Got: {stream_text}"
        );
    }

    #[test]
    fn test_redaction_handles_non_ascii_hex_and_reused_form_xobject() {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type1".to_vec())),
            ("BaseFont", Object::Name(b"Helvetica".to_vec())),
        ]));
        let form_res = Dictionary::from_iter(vec![(
            "Font",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "F1",
                Object::Reference(font_id),
            )])),
        )]);
        let mut form_dict = Dictionary::new();
        form_dict.set("Type", Object::Name(b"XObject".to_vec()));
        form_dict.set("Subtype", Object::Name(b"Form".to_vec()));
        form_dict.set(
            "BBox",
            Object::Array(vec![0.into(), 0.into(), 300.into(), 40.into()]),
        );
        form_dict.set("Resources", Object::Dictionary(form_res));
        let form_id = doc.add_object(Object::Stream(Stream::new(
            form_dict,
            b"BT /F1 14 Tf 10 10 Td (SECRET_TOKEN) Tj ET".to_vec(),
        )));

        // Draw the SAME Form XObject twice at y=700 (top) and y=100 (bottom)!
        let content = b"q 1 0 0 1 50 700 cm /Fm1 Do Q\nq 1 0 0 1 50 100 cm /Fm1 Do Q\n";
        let stream_id = doc.add_object(Object::Stream(Stream::new(
            Dictionary::new(),
            content.to_vec(),
        )));
        let page_res = Dictionary::from_iter(vec![(
            "XObject",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "Fm1",
                Object::Reference(form_id),
            )])),
        )]);
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()]),
            ),
            ("Resources", Object::Dictionary(page_res)),
            ("Contents", Object::Reference(stream_id)),
        ]));
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Count", Object::Integer(1)),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ])),
        );
        let cat_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(cat_id));
        let mut pdf = Vec::new();
        doc.save_to(&mut pdf).unwrap();

        // Redact ONLY the top invocation (y=700 -> visual y ≈ 0.14), leaving bottom invocation intact!
        let out = redact_pdf_internal(
            &pdf,
            &RedactionRequestDto {
                regions: vec![RedactionRegionDto {
                    page_number: 1,
                    x: 0.05,
                    y: 0.10,
                    width: 0.60,
                    height: 0.10,
                    is_normalized: true,
                    fill_color_hex: Some("#đỏ-123".into()),
                    overlay_text: None,
                }],
                scrub_metadata: false,
                draw_redaction_boxes: true,
                password: None,
            },
        )
        .unwrap();

        let out_doc = Document::load_mem(&out).unwrap();
        let p1 = *out_doc.get_pages().get(&1).unwrap();
        let s = String::from_utf8_lossy(&get_page_content_safe(&out_doc, p1).unwrap()).to_string();
        assert!(
            s.contains("/MinRedFm0 Do") && s.contains("/Fm1 Do"),
            "Top invocation must use cloned /MinRedFm0 while bottom stays /Fm1! Got: {s}"
        );
    }

    #[test]
    fn test_image_pixel_redaction_and_vector_path_scrubbing() {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();

        // Build a 10x10 pure white RGB Image XObject (10*10*3 = 300 bytes of 0xFF)
        let mut img_dict = Dictionary::new();
        img_dict.set("Type", Object::Name(b"XObject".to_vec()));
        img_dict.set("Subtype", Object::Name(b"Image".to_vec()));
        img_dict.set("Width", Object::Integer(10));
        img_dict.set("Height", Object::Integer(10));
        img_dict.set("BitsPerComponent", Object::Integer(8));
        img_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
        let img_id = doc.add_object(Object::Stream(Stream::new(img_dict, vec![0xFFu8; 300])));

        // Draw image at [50..250, 500..700] AND a secret red vector rectangle at [300..400, 600..650]
        // PLUS a second shared invocation of /Im1 at [50..250, 100..300] (must stay untouched!)
        let content = b"q 200 0 0 200 50 500 cm /Im1 Do Q\n\
                        q 200 0 0 200 50 100 cm /Im1 Do Q\n\
                        q 1 0 0 rg 300 600 100 50 re f Q\n";
        let stream_id = doc.add_object(Object::Stream(Stream::new(
            Dictionary::new(),
            content.to_vec(),
        )));
        let page_res = Dictionary::from_iter(vec![(
            "XObject",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "Im1",
                Object::Reference(img_id),
            )])),
        )]);
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()]),
            ),
            ("Resources", Object::Dictionary(page_res)),
            ("Contents", Object::Reference(stream_id)),
        ]));
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Count", Object::Integer(1)),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ])),
        );
        let cat_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(cat_id));
        let mut pdf = Vec::new();
        doc.save_to(&mut pdf).unwrap();

        // Redact right half of top image [150..260, 500..700] AND the vector rect [295..405, 595..655]
        let out = redact_pdf_internal(
            &pdf,
            &RedactionRequestDto {
                regions: vec![
                    RedactionRegionDto {
                        page_number: 1,
                        x: 150.0,
                        y: 500.0,
                        width: 110.0,
                        height: 200.0,
                        is_normalized: false,
                        fill_color_hex: None,
                        overlay_text: None,
                    },
                    RedactionRegionDto {
                        page_number: 1,
                        x: 295.0,
                        y: 595.0,
                        width: 110.0,
                        height: 60.0,
                        is_normalized: false,
                        fill_color_hex: None,
                        overlay_text: None,
                    },
                ],
                scrub_metadata: false,
                draw_redaction_boxes: false,
                password: None,
            },
        )
        .unwrap();

        let out_doc = Document::load_mem(&out).unwrap();
        let p1 = *out_doc.get_pages().get(&1).unwrap();
        let stream_str =
            String::from_utf8_lossy(&get_page_content_safe(&out_doc, p1).unwrap()).to_string();
        assert!(
            stream_str.contains("/MinRedImg0 Do") && stream_str.contains("/Im1 Do"),
            "Top image must use scrubbed clone /MinRedImg0 while bottom invocation keeps /Im1! Got: {stream_str}"
        );
        assert!(
            !stream_str.contains("300 600 100 50 re"),
            "Intersecting vector path MUST be scrubbed! Got: {stream_str}"
        );

        // Verify cloned image pixels: left column (px=0) stays 0xFF white, right column (px=9) is 0x00 black!
        let xobjs = out_doc
            .get_object(p1)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Resources")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"XObject")
            .unwrap()
            .as_dict()
            .unwrap();
        let clone_id = xobjs.get(b"MinRedImg0").unwrap().as_reference().unwrap();
        let clone_stream = out_doc.get_object(clone_id).unwrap().as_stream().unwrap();
        let mut dec = ZlibDecoder::new(clone_stream.content.as_slice());
        let mut clone_pixels = Vec::new();
        dec.read_to_end(&mut clone_pixels).unwrap();
        assert_eq!(clone_pixels.len(), 300);
        // Row 0, px 0 -> white (unredacted left half)
        assert_eq!(&clone_pixels[0..3], &[0xFF, 0xFF, 0xFF]);
        // Row 0, px 9 -> black (permanently scrubbed right half)
        assert_eq!(&clone_pixels[27..30], &[0x00, 0x00, 0x00]);
    }

    #[test]
    fn test_pii_regex_scanner_detects_email_phone_cccd_and_luhn_card() {
        let sample = "Liên hệ: minh.nguyen@minpdf.vn | SĐT: 0912 345 678 hoặc +84987654321 \
                      | CCCD: 079095001234 | Thẻ hợp lệ: 4532-0151-1283-0366 \
                      | Số không hợp lệ: 4532-0151-1283-0367 | Mã HĐ: HD-2026-99";
        let found = scan_text_for_pii(sample, Some(r"HD-\d{4}-\d{2}")).unwrap();
        let cats: Vec<(&str, &str)> = found
            .iter()
            .map(|m| (m.category.as_str(), m.matched_text.as_str()))
            .collect();
        assert!(cats.contains(&("Email", "minh.nguyen@minpdf.vn")));
        assert!(cats.contains(&("PhoneVN", "0912 345 678")));
        assert!(cats.contains(&("PhoneVN", "+84987654321")));
        assert!(cats.contains(&("CCCD", "079095001234")));
        assert!(cats.contains(&("CreditCard", "4532-0151-1283-0366")));
        assert!(
            !cats.iter().any(|(_, t)| *t == "4532-0151-1283-0367"),
            "Luhn-invalid card number must NOT trigger false positive"
        );
        assert!(cats.contains(&("Custom", "HD-2026-99")));
    }
}
