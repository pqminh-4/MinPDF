use crate::crypto::{load_pdf_decrypted, reencrypt_if_needed};
use crate::overlay::{
    embed_image_xobject_in_doc, EmbeddedUnicodeFont, FONT_SANS_BOLD, FONT_SANS_REGULAR,
};
use crate::pdf_utils::{
    finite_clamp, parse_hex_rgb, protect_metadata_streams_from_compression,
    resolve_page_box_and_rot,
};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt::Write as FmtWrite;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkRequest {
    pub text: String,
    #[serde(default)]
    pub image_bytes: Option<Vec<u8>>,
    #[serde(default = "default_wm_size")]
    pub font_size: f64,
    #[serde(default = "default_wm_color")]
    pub color_hex: String,
    #[serde(default = "default_wm_opacity")]
    pub opacity: f64,
    #[serde(default = "default_wm_angle")]
    pub angle_deg: f64,
    #[serde(default)]
    pub tile_grid: bool,
    #[serde(default = "default_true")]
    pub over_content: bool,
    /// Empty means apply to all pages; otherwise 1-based page numbers.
    #[serde(default)]
    pub page_numbers: Vec<u32>,
    #[serde(default)]
    pub password: Option<String>,
}

fn default_wm_size() -> f64 {
    44.0
}
fn default_wm_color() -> String {
    "#38BDF8".to_string()
}
fn default_wm_opacity() -> f64 {
    0.22
}
fn default_wm_angle() -> f64 {
    -35.0
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeaderFooterBatesRequest {
    #[serde(default)]
    pub top_left: String,
    #[serde(default)]
    pub top_center: String,
    #[serde(default)]
    pub top_right: String,
    #[serde(default)]
    pub bottom_left: String,
    #[serde(default)]
    pub bottom_center: String,
    #[serde(default)]
    pub bottom_right: String,
    #[serde(default = "default_hf_size")]
    pub font_size: f64,
    #[serde(default = "default_hf_color")]
    pub color_hex: String,
    #[serde(default = "default_hf_margin")]
    pub margin_pt: f64,
    #[serde(default = "default_bates_prefix")]
    pub bates_prefix: String,
    #[serde(default = "default_bates_start")]
    pub bates_start: u64,
    #[serde(default = "default_bates_digits")]
    pub bates_digits: usize,
    #[serde(default)]
    pub page_numbers: Vec<u32>,
    #[serde(default)]
    pub password: Option<String>,
}

fn default_hf_size() -> f64 {
    9.5
}
fn default_hf_color() -> String {
    "#475569".to_string()
}
fn default_hf_margin() -> f64 {
    26.0
}
fn default_bates_prefix() -> String {
    "DOC-".to_string()
}
fn default_bates_start() -> u64 {
    1
}
fn default_bates_digits() -> usize {
    6
}

#[allow(clippy::too_many_arguments)]
fn attach_overlay_stream_to_page(
    doc: &mut Document,
    page_id: ObjectId,
    ops: Vec<u8>,
    gs_name: &str,
    gs_id: ObjectId,
    font_entry: Option<(&str, ObjectId)>,
    img_entry: Option<(&str, ObjectId)>,
    over_content: bool,
) -> Result<(), String> {
    let stream_id = doc.add_object(Stream::new(Dictionary::new(), ops));
    let q_open_id = doc.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));
    let q_close_id = doc.add_object(Stream::new(Dictionary::new(), b"\nQ\n".to_vec()));

    let mut res_dict = doc
        .get_object(page_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|p| p.get(b"Resources").ok())
        .and_then(|r| match r {
            Object::Reference(id) => doc.get_object(*id).ok(),
            other => Some(other),
        })
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default();

    let mut ext_gs = res_dict
        .get(b"ExtGState")
        .ok()
        .and_then(|o| match o {
            Object::Reference(id) => doc.get_object(*id).ok(),
            other => Some(other),
        })
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    ext_gs.set(gs_name.as_bytes(), Object::Reference(gs_id));
    res_dict.set("ExtGState", Object::Dictionary(ext_gs));

    if let Some((fname, fid)) = font_entry {
        let mut fonts = res_dict
            .get(b"Font")
            .ok()
            .and_then(|o| match o {
                Object::Reference(id) => doc.get_object(*id).ok(),
                other => Some(other),
            })
            .and_then(|o| o.as_dict().ok())
            .cloned()
            .unwrap_or_default();
        fonts.set(fname.as_bytes(), Object::Reference(fid));
        res_dict.set("Font", Object::Dictionary(fonts));
    }

    if let Some((iname, iid)) = img_entry {
        let mut xobjs = res_dict
            .get(b"XObject")
            .ok()
            .and_then(|o| match o {
                Object::Reference(id) => doc.get_object(*id).ok(),
                other => Some(other),
            })
            .and_then(|o| o.as_dict().ok())
            .cloned()
            .unwrap_or_default();
        xobjs.set(iname.as_bytes(), Object::Reference(iid));
        res_dict.set("XObject", Object::Dictionary(xobjs));
    }

    let existing_contents = doc
        .get_object(page_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|d| d.get(b"Contents").ok().cloned());

    let mut existing_refs: Vec<Object> = Vec::new();
    match existing_contents {
        Some(Object::Reference(cid)) => {
            if let Ok(Object::Array(arr)) = doc.get_object(cid) {
                existing_refs.extend(arr.clone());
            } else {
                existing_refs.push(Object::Reference(cid));
            }
        }
        Some(Object::Array(arr)) => existing_refs.extend(arr),
        _ => {}
    }

    let mut new_contents = Vec::new();
    if over_content {
        new_contents.push(Object::Reference(q_open_id));
        new_contents.extend(existing_refs);
        new_contents.push(Object::Reference(q_close_id));
        new_contents.push(Object::Reference(stream_id));
    } else {
        new_contents.push(Object::Reference(stream_id));
        new_contents.push(Object::Reference(q_open_id));
        new_contents.extend(existing_refs);
        new_contents.push(Object::Reference(q_close_id));
    }

    if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(page_id) {
        pdict.set("Resources", Object::Dictionary(res_dict));
        pdict.set("Contents", Object::Array(new_contents));
    }
    Ok(())
}

/// Applies a text or image/logo watermark across selected (or all) PDF pages,
/// supporting rotation, opacity, tile grid, Vietnamese Unicode, and over/under layer ordering.
pub fn apply_watermark_to_pdf(pdf_bytes: &[u8], req: &WatermarkRequest) -> Result<Vec<u8>, String> {
    if req.text.trim().is_empty() && req.image_bytes.is_none() {
        return Err("Watermark requires either text or image bytes".into());
    }

    let (mut doc, enc_ctx) = load_pdf_decrypted(pdf_bytes, req.password.as_deref())?;
    let pages = doc.get_pages();
    let filter: HashSet<u32> = req.page_numbers.iter().copied().collect();

    let opacity = finite_clamp(req.opacity, 0.03, 1.0, 0.22);
    let mut gs = Dictionary::new();
    gs.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs.set("ca", Object::Real(opacity as f32));
    gs.set("CA", Object::Real(opacity as f32));
    let gs_id = doc.add_object(Object::Dictionary(gs));

    let img_info = if let Some(ref img_bytes) = req.image_bytes {
        Some(embed_image_xobject_in_doc(&mut doc, img_bytes)?)
    } else {
        None
    };

    let mut font = EmbeddedUnicodeFont::new(FONT_SANS_BOLD, "MinPDFWatermarkBold");
    let [r, g, b] = parse_hex_rgb(&req.color_hex, [0.22, 0.74, 0.97]);
    let font_size = finite_clamp(req.font_size, 10.0, 140.0, 44.0);
    let rad = finite_clamp(req.angle_deg, -180.0, 180.0, -35.0).to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();

    // First pass: generate page ops so all glyphs are registered in `font`
    let mut per_page_ops: Vec<(ObjectId, Vec<u8>)> = Vec::new();
    for (&page_num, &page_id) in &pages {
        if !filter.is_empty() && !filter.contains(&page_num) {
            continue;
        }
        let ([x0, y0, x1, y1], _rot) = resolve_page_box_and_rot(&doc, page_id);
        let pw = (x1 - x0).max(72.0);
        let ph = (y1 - y0).max(72.0);

        let anchors: Vec<(f64, f64)> = if req.tile_grid {
            let mut pts = Vec::new();
            for row in 0..3 {
                for col in 0..3 {
                    let ax = x0 + pw * (0.18 + col as f64 * 0.32);
                    let ay = y0 + ph * (0.18 + row as f64 * 0.32);
                    pts.push((ax, ay));
                }
            }
            pts
        } else {
            vec![(x0 + pw * 0.5, y0 + ph * 0.5)]
        };

        let mut ops = String::from("q /MinWmGS gs\n");
        if let Some((_, iw, ih)) = img_info {
            let target_w = if req.tile_grid { pw * 0.22 } else { pw * 0.42 };
            let aspect = (ih as f64).max(1.0) / (iw as f64).max(1.0);
            let target_h = (target_w * aspect).min(ph * 0.42);
            for (cx, cy) in anchors {
                let _ = writeln!(
                    ops,
                    "q {cos_a:.5} {sin_a:.5} {:.5} {cos_a:.5} {cx:.2} {cy:.2} cm {target_w:.2} 0 0 {target_h:.2} {:.2} {:.2} cm /MinWmImg Do Q",
                    -sin_a,
                    -target_w * 0.5,
                    -target_h * 0.5
                );
            }
        } else {
            let fs = if req.tile_grid {
                (font_size * 0.58).clamp(10.0, 48.0)
            } else {
                font_size
            };
            let (hex, tw) = font.encode_hex_and_measure(req.text.trim(), fs);
            for (cx, cy) in anchors {
                let _ = writeln!(
                    ops,
                    "q {cos_a:.5} {sin_a:.5} {:.5} {cos_a:.5} {cx:.2} {cy:.2} cm BT /MinWmF {fs:.2} Tf {r:.4} {g:.4} {b:.4} rg {:.2} {:.2} Td {hex} Tj ET Q",
                    -sin_a,
                    -tw * 0.5,
                    -fs * 0.35
                );
            }
        }
        ops.push_str("Q\n");
        per_page_ops.push((page_id, ops.into_bytes()));
    }

    let font_entry = if img_info.is_none() && !font.used_glyphs.is_empty() {
        let fid = font.write_to_doc(&mut doc);
        Some(("MinWmF", fid))
    } else {
        None
    };
    let img_entry = img_info.map(|(iid, _, _)| ("MinWmImg", iid));

    for (page_id, ops) in per_page_ops {
        attach_overlay_stream_to_page(
            &mut doc,
            page_id,
            ops,
            "MinWmGS",
            gs_id,
            font_entry,
            img_entry,
            req.over_content,
        )?;
    }

    protect_metadata_streams_from_compression(&mut doc);
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed saving watermarked PDF: {e}"))?;
    Ok(out)
}

/// Renders template tokens `{page}`, `{total}`, `{date}`, `{bates}` into actual stamp strings.
pub fn expand_header_footer_template(
    template: &str,
    page_num: u32,
    total_pages: usize,
    date_str: &str,
    bates_code: &str,
) -> String {
    template
        .replace("{page}", &page_num.to_string())
        .replace("{total}", &total_pages.to_string())
        .replace("{date}", date_str)
        .replace("{bates}", bates_code)
}

/// Applies Headers, Footers, and/or sequential Bates Numbering onto PDF pages.
pub fn apply_header_footer_bates(
    pdf_bytes: &[u8],
    req: &HeaderFooterBatesRequest,
) -> Result<Vec<u8>, String> {
    let any_slot = [
        &req.top_left,
        &req.top_center,
        &req.top_right,
        &req.bottom_left,
        &req.bottom_center,
        &req.bottom_right,
    ]
    .iter()
    .any(|s| !s.trim().is_empty());
    if !any_slot {
        return Err("At least one header/footer/Bates slot must be non-empty".into());
    }

    let (mut doc, enc_ctx) = load_pdf_decrypted(pdf_bytes, req.password.as_deref())?;
    let pages = doc.get_pages();
    let total_pages = pages.len();
    let filter: HashSet<u32> = req.page_numbers.iter().copied().collect();

    let mut gs = Dictionary::new();
    gs.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs.set("ca", Object::Real(1.0));
    gs.set("CA", Object::Real(1.0));
    let gs_id = doc.add_object(Object::Dictionary(gs));

    let mut font = EmbeddedUnicodeFont::new(FONT_SANS_REGULAR, "MinPDFHeaderFooter");
    let [r, g, b] = parse_hex_rgb(&req.color_hex, [0.22, 0.74, 0.97]);
    let fs = finite_clamp(req.font_size, 6.0, 28.0, 9.5);
    let margin = finite_clamp(req.margin_pt, 10.0, 120.0, 26.0);
    let date_str = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let bates_digits = req.bates_digits.clamp(1, 12);

    let mut bates_seq = req.bates_start;
    let mut per_page_ops = Vec::new();

    for (&page_num, &page_id) in &pages {
        if !filter.is_empty() && !filter.contains(&page_num) {
            continue;
        }
        let bates_code = format!(
            "{}{:0width$}",
            req.bates_prefix,
            bates_seq,
            width = bates_digits
        );
        bates_seq = bates_seq.saturating_add(1);

        let ([x0, y0, x1, y1], _rot) = resolve_page_box_and_rot(&doc, page_id);
        let pw = (x1 - x0).max(72.0);
        let top_y = (y1 - margin - fs * 0.5).max(y0 + 12.0);
        let bot_y = (y0 + margin * 0.65).min(y1 - 12.0);

        let mut ops = String::from("q /MinHFGS gs\n");
        let slots = [
            (&req.top_left, 0u8, top_y),
            (&req.top_center, 1u8, top_y),
            (&req.top_right, 2u8, top_y),
            (&req.bottom_left, 0u8, bot_y),
            (&req.bottom_center, 1u8, bot_y),
            (&req.bottom_right, 2u8, bot_y),
        ];

        for (tpl, align, y_pos) in slots {
            if tpl.trim().is_empty() {
                continue;
            }
            let rendered = expand_header_footer_template(
                tpl.trim(),
                page_num,
                total_pages,
                &date_str,
                &bates_code,
            );
            let (hex, tw) = font.encode_hex_and_measure(&rendered, fs);
            let x_pos = match align {
                0 => x0 + margin,
                1 => x0 + (pw - tw) * 0.5,
                _ => (x1 - margin - tw).max(x0 + margin),
            };
            let _ = writeln!(
                ops,
                "BT /MinHFF {fs:.2} Tf {r:.4} {g:.4} {b:.4} rg {x_pos:.2} {y_pos:.2} Td {hex} Tj ET"
            );
        }
        ops.push_str("Q\n");
        per_page_ops.push((page_id, ops.into_bytes()));
    }

    let font_entry = if !font.used_glyphs.is_empty() {
        let fid = font.write_to_doc(&mut doc);
        Some(("MinHFF", fid))
    } else {
        None
    };

    for (page_id, ops) in per_page_ops {
        attach_overlay_stream_to_page(
            &mut doc, page_id, ops, "MinHFGS", gs_id, font_entry, None, true,
        )?;
    }

    protect_metadata_streams_from_compression(&mut doc);
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed saving header/footer/Bates PDF: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample_pdf::generate_interactive_sample_pdf;

    #[test]
    fn watermark_and_bates_numbering_apply_cleanly_on_all_pages() {
        let sample = generate_interactive_sample_pdf().unwrap();
        let wm_pdf = apply_watermark_to_pdf(
            &sample,
            &WatermarkRequest {
                text: "BẢO MẬT NỘI BỘ".into(),
                image_bytes: None,
                font_size: 40.0,
                color_hex: "#EF4444".into(),
                opacity: 0.25,
                angle_deg: -40.0,
                tile_grid: true,
                over_content: false,
                page_numbers: vec![],
                password: None,
            },
        )
        .expect("watermark");

        let bates_pdf = apply_header_footer_bates(
            &wm_pdf,
            &HeaderFooterBatesRequest {
                top_left: "MinPDF Studio".into(),
                top_center: String::new(),
                top_right: "{date}".into(),
                bottom_left: "{bates}".into(),
                bottom_center: "Trang {page} / {total}".into(),
                bottom_right: String::new(),
                font_size: 9.5,
                color_hex: "#334155".into(),
                margin_pt: 24.0,
                bates_prefix: "MIN-".into(),
                bates_start: 100,
                bates_digits: 6,
                page_numbers: vec![],
                password: None,
            },
        )
        .expect("bates");

        let doc = Document::load_mem(&bates_pdf).unwrap();
        assert_eq!(doc.get_pages().len(), 3);
        let p2 = *doc.get_pages().get(&2).unwrap();
        let content = String::from_utf8_lossy(&doc.get_page_content(p2).unwrap()).to_string();
        assert!(content.contains("/MinWmGS gs"));
        assert!(content.contains("/MinHFGS gs"));
        assert_eq!(
            expand_header_footer_template(
                "{bates} ({page}/{total})",
                2,
                3,
                "2026-12-23",
                "MIN-000101"
            ),
            "MIN-000101 (2/3)"
        );
    }
}
