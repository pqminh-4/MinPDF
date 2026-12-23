use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::HashSet;

/// Safely clamps a floating-point value, substituting `fallback` when `val` is `NaN` or infinite
/// so invalid tokens never leak into PDF content streams.
pub fn finite_clamp(val: f64, min: f64, max: f64, fallback: f64) -> f64 {
    if val.is_finite() {
        val.clamp(min, max)
    } else {
        fallback.clamp(min, max)
    }
}

/// Panic-free hex color parser accepting `#RGB`, `#RRGGBB`, or `#RRGGBBAA` (standard CSS order).
/// Safely rejects non-ASCII/UTF-8 strings without ever byte-slicing across char boundaries.
pub fn parse_hex_rgb(hex: &str, default: [f64; 3]) -> [f64; 3] {
    let clean = hex.trim().trim_start_matches('#');
    if !clean.is_ascii() {
        return default;
    }
    match clean.len() {
        3 => {
            let r = u8::from_str_radix(&clean[0..1], 16).ok().map(|v| v * 17);
            let g = u8::from_str_radix(&clean[1..2], 16).ok().map(|v| v * 17);
            let b = u8::from_str_radix(&clean[2..3], 16).ok().map(|v| v * 17);
            if let (Some(r), Some(g), Some(b)) = (r, g, b) {
                return [r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0];
            }
        }
        6 | 8 => {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&clean[0..2], 16),
                u8::from_str_radix(&clean[2..4], 16),
                u8::from_str_radix(&clean[4..6], 16),
            ) {
                return [r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0];
            }
        }
        _ => {}
    }
    default
}

/// Escapes an ASCII string for PDF literal `(...)` syntax, replacing non-ASCII/control chars safely.
pub fn escape_pdf_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let c = if ch.is_ascii() && !ch.is_control() {
            ch
        } else {
            '?'
        };
        match c {
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\\' => out.push_str("\\\\"),
            _ => out.push(c),
        }
    }
    out
}

/// Dereferences an indirect PDF object reference if needed (1 hop, guarding against cycles).
pub fn deref<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Object> {
    let mut cur = obj;
    for _ in 0..8 {
        match cur {
            Object::Reference(id) => cur = doc.get_object(*id).ok()?,
            other => return Some(other),
        }
    }
    None
}

/// Extracts a finite `f64` from a PDF `Real` or `Integer` object.
pub fn obj_f64(o: &Object) -> Option<f64> {
    match o {
        Object::Real(v) if v.is_finite() => Some(*v as f64),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

pub fn normalize_box(b: [f64; 4]) -> [f64; 4] {
    [
        b[0].min(b[2]),
        b[1].min(b[3]),
        b[0].max(b[2]),
        b[1].max(b[3]),
    ]
}

/// Intersects two normalized PDF boxes per ISO 32000-1 §14.11.2.1 (`CropBox ∩ MediaBox`).
pub fn intersect_boxes(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let a = normalize_box(a);
    let b = normalize_box(b);
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = a[2].min(b[2]);
    let y1 = a[3].min(b[3]);
    if x1 > x0 + 0.5 && y1 > y0 + 0.5 {
        Some([x0, y0, x1, y1])
    } else {
        None
    }
}

pub fn read_box_from_dict(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<[f64; 4]> {
    let obj = dict.get(key).ok()?;
    let arr = deref(doc, obj)?.as_array().ok()?;
    if arr.len() < 4 {
        return None;
    }
    Some(normalize_box([
        obj_f64(deref(doc, &arr[0])?)?,
        obj_f64(deref(doc, &arr[1])?)?,
        obj_f64(deref(doc, &arr[2])?)?,
        obj_f64(deref(doc, &arr[3])?)?,
    ]))
}

/// Resolves effective page visible box (`CropBox ∩ MediaBox`) and inherited `/Rotate`
/// respecting explicit `/Rotate 0` overrides and indirect `/Rotate` references.
pub fn resolve_page_box_and_rot(doc: &Document, page_id: ObjectId) -> ([f64; 4], i64) {
    let mut crop_box: Option<[f64; 4]> = None;
    let mut media_box: Option<[f64; 4]> = None;
    let mut rot: Option<i64> = None;

    let mut cur = Some(page_id);
    let mut visited = HashSet::new();
    while let Some(id) = cur {
        if !visited.insert(id) {
            break;
        }
        let Ok(d) = doc.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        if crop_box.is_none() {
            crop_box = read_box_from_dict(doc, d, b"CropBox");
        }
        if media_box.is_none() {
            media_box = read_box_from_dict(doc, d, b"MediaBox");
        }
        if rot.is_none() {
            rot = d
                .get(b"Rotate")
                .ok()
                .and_then(|o| deref(doc, o))
                .and_then(|o| o.as_i64().ok());
        }
        cur = d.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }

    let effective_box = match (crop_box, media_box) {
        (Some(cb), Some(mb)) => intersect_boxes(cb, mb).unwrap_or(mb),
        (Some(cb), None) => cb,
        (None, Some(mb)) => mb,
        (None, None) => [0.0, 0.0, 595.28, 841.89],
    };

    (
        normalize_box(effective_box),
        rot.unwrap_or(0).rem_euclid(360),
    )
}

/// Marks `/Type /Metadata` XMP streams as non-compressible so `doc.compress()` preserves PDF/A compliance.
pub fn protect_metadata_streams_from_compression(doc: &mut Document) {
    for obj in doc.objects.values_mut() {
        if let Object::Stream(stream) = obj {
            let is_metadata = stream
                .dict
                .get(b"Type")
                .ok()
                .and_then(|v| v.as_name_str().ok())
                == Some("Metadata");
            if is_metadata {
                stream.allows_compression = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_rgb_never_panics_on_multibyte_utf8() {
        let def = [0.1, 0.2, 0.3];
        assert_eq!(parse_hex_rgb("Việt", def), def);
        assert_eq!(parse_hex_rgb("#đỏ-123", def), def);
        assert_eq!(parse_hex_rgb("#đỏ-1234", def), def);
        assert_eq!(parse_hex_rgb("#FF0080", def), [1.0, 0.0, 128.0 / 255.0]);
        assert_eq!(parse_hex_rgb("#FF0080CC", def), [1.0, 0.0, 128.0 / 255.0]);
        assert_eq!(parse_hex_rgb("#F08", def), [1.0, 0.0, 136.0 / 255.0]);
    }

    #[test]
    fn finite_clamp_rejects_nan_and_infinity() {
        assert_eq!(finite_clamp(f64::NAN, 0.0, 1.0, 0.5), 0.5);
        assert_eq!(finite_clamp(f64::INFINITY, 0.0, 1.0, 0.5), 0.5);
        assert_eq!(finite_clamp(f64::NEG_INFINITY, 0.0, 1.0, 0.5), 0.5);
        assert_eq!(finite_clamp(2.5, 0.0, 1.0, 0.5), 1.0);
    }

    #[test]
    fn resolve_page_box_respects_explicit_rotate_zero_and_intersects_cropbox() {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            ("Rotate", Object::Integer(0)),
            (
                "CropBox",
                Object::Array(vec![(-50).into(), (-50).into(), 400.into(), 900.into()]),
            ),
        ]));
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Rotate", Object::Integer(90)),
                (
                    "MediaBox",
                    Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()]),
                ),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
                ("Count", Object::Integer(1)),
            ])),
        );

        let (bbox, rot) = resolve_page_box_and_rot(&doc, page_id);
        assert_eq!(
            rot, 0,
            "Explicit /Rotate 0 on Page must override parent /Rotate 90"
        );
        assert_eq!(bbox, [0.0, 0.0, 400.0, 842.0]);
    }
}
