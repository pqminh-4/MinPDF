use crate::crypto::load_pdf_decrypted;
use crate::security::{decode_pdf_string_bytes, encode_pdf_unicode};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationReplyDto {
    pub id: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InteractiveAnnotationDto {
    pub id: String,
    /// 1-based visual page number in the document
    pub page_number: u32,
    /// highlight | underline | strikeout | squiggly | ink | rect | ellipse | line | arrow | note | stamp | freetext | measure_distance | measure_perimeter | measure_area
    pub kind: String,
    /// Visual normalized bounding rect [x, y, width, height] in 0..1 (top-left origin)
    #[serde(default)]
    pub rect: Option<[f64; 4]>,
    /// Optional multi-line normalized rects for text markup
    #[serde(default)]
    pub quad_rects: Vec<[f64; 4]>,
    /// Optional normalized polyline / ink points [[x, y], ...]
    #[serde(default)]
    pub points: Vec<[f64; 2]>,
    #[serde(default = "default_color")]
    pub color_hex: String,
    #[serde(default)]
    pub fill_color_hex: Option<String>,
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    #[serde(default = "default_stroke")]
    pub stroke_width: f64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub replies: Vec<AnnotationReplyDto>,
    /// Existing PDF object number if imported from native PDF `/Annots` (for update/delete)
    #[serde(default)]
    pub native_obj_num: Option<u32>,
}

fn default_color() -> String {
    "#FACC15".to_string()
}
fn default_opacity() -> f64 {
    0.85
}
fn default_stroke() -> f64 {
    2.2
}

pub fn normalize_box(b: [f64; 4]) -> [f64; 4] {
    [b[0].min(b[2]), b[1].min(b[3]), b[0].max(b[2]), b[1].max(b[3])]
}

pub fn visual_to_pdf_point(vx: f64, vy: f64, page_box: [f64; 4], rot: i64) -> (f64, f64) {
    let [x0, y0, x1, y1] = normalize_box(page_box);
    let pw = (x1 - x0).max(1.0);
    let ph = (y1 - y0).max(1.0);
    match rot.rem_euclid(360) {
        90 => (x0 + vy * pw, y0 + vx * ph),
        180 => (x0 + (1.0 - vx) * pw, y0 + vy * ph),
        270 => (x0 + (1.0 - vy) * pw, y0 + (1.0 - vx) * ph),
        _ => (x0 + vx * pw, y0 + (1.0 - vy) * ph),
    }
}

pub fn pdf_to_visual_point(px: f64, py: f64, page_box: [f64; 4], rot: i64) -> (f64, f64) {
    let [x0, y0, x1, y1] = normalize_box(page_box);
    let pw = (x1 - x0).max(1.0);
    let ph = (y1 - y0).max(1.0);
    let (vx, vy) = match rot.rem_euclid(360) {
        90 => ((py - y0) / ph, (px - x0) / pw),
        180 => (1.0 - (px - x0) / pw, (py - y0) / ph),
        270 => (1.0 - (py - y0) / ph, 1.0 - (px - x0) / pw),
        _ => ((px - x0) / pw, 1.0 - (py - y0) / ph),
    };
    (vx.clamp(0.0, 1.0), vy.clamp(0.0, 1.0))
}

pub fn visual_rect_to_pdf_rect(r: [f64; 4], page_box: [f64; 4], rot: i64) -> [f64; 4] {
    let (ax, ay) = visual_to_pdf_point(r[0], r[1], page_box, rot);
    let (bx, by) = visual_to_pdf_point(r[0] + r[2], r[1] + r[3], page_box, rot);
    [ax.min(bx), ay.min(by), ax.max(bx), ay.max(by)]
}

pub fn pdf_rect_to_visual_rect(pr: [f64; 4], page_box: [f64; 4], rot: i64) -> [f64; 4] {
    let [px0, py0, px1, py1] = normalize_box(pr);
    let (vx0, vy0) = pdf_to_visual_point(px0, py0, page_box, rot);
    let (vx1, vy1) = pdf_to_visual_point(px1, py1, page_box, rot);
    let left = vx0.min(vx1);
    let top = vy0.min(vy1);
    let right = vx0.max(vx1);
    let bottom = vy0.max(vy1);
    [left, top, (right - left).max(0.004), (bottom - top).max(0.004)]
}

fn parse_hex_rgb(hex: &str) -> [f64; 3] {
    let clean = hex.trim().trim_start_matches('#');
    let rgb = if clean.len() == 8 {
        &clean[2..8]
    } else if clean.len() >= 6 {
        &clean[0..6]
    } else {
        "FACC15"
    };
    let r = u8::from_str_radix(&rgb[0..2], 16).unwrap_or(250) as f64 / 255.0;
    let g = u8::from_str_radix(&rgb[2..4], 16).unwrap_or(204) as f64 / 255.0;
    let b = u8::from_str_radix(&rgb[4..6], 16).unwrap_or(21) as f64 / 255.0;
    [r, g, b]
}

fn rgb_to_hex(rgb: [f64; 3]) -> String {
    let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn obj_f64(o: &Object) -> Option<f64> {
    match o {
        Object::Real(v) => Some(*v as f64),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

fn resolve_page_box_and_rot(doc: &Document, page_id: ObjectId) -> ([f64; 4], i64) {
    let mut page_box: Option<[f64; 4]> = None;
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
        if page_box.is_none() {
            page_box = read_box_from_dict(doc, d, b"CropBox");
        }
        if media_box.is_none() {
            media_box = read_box_from_dict(doc, d, b"MediaBox");
        }
        if rot.is_none() {
            rot = d.get(b"Rotate").ok().and_then(|o| match o {
                Object::Reference(rid) => doc.get_object(*rid).ok().and_then(|x| x.as_i64().ok()),
                other => other.as_i64().ok(),
            });
        }
        cur = d.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }

    (
        normalize_box(page_box.or(media_box).unwrap_or([0.0, 0.0, 595.28, 841.89])),
        rot.unwrap_or(0).rem_euclid(360),
    )
}

fn read_box_from_dict(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<[f64; 4]> {
    let obj = dict.get(key).ok()?;
    let arr = match obj {
        Object::Array(a) => a,
        Object::Reference(id) => doc.get_object(*id).ok()?.as_array().ok()?,
        _ => return None,
    };
    if arr.len() < 4 {
        return None;
    }
    Some([
        obj_f64(&arr[0])?,
        obj_f64(&arr[1])?,
        obj_f64(&arr[2])?,
        obj_f64(&arr[3])?,
    ])
}

fn build_appearance_stream(
    doc: &mut Document,
    bbox: [f64; 4],
    ops: String,
    opacity: f64,
    multiply_blend: bool,
) -> ObjectId {
    let mut gs = Dictionary::new();
    gs.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs.set("ca", Object::Real(opacity.clamp(0.05, 1.0) as f32));
    gs.set("CA", Object::Real(opacity.clamp(0.05, 1.0) as f32));
    if multiply_blend {
        gs.set("BM", Object::Name(b"Multiply".to_vec()));
    }
    let gs_id = doc.add_object(Object::Dictionary(gs));

    let mut ext_gs = Dictionary::new();
    ext_gs.set("GS0", Object::Reference(gs_id));

    let mut font_dict = Dictionary::new();
    let mut helv = Dictionary::new();
    helv.set("Type", Object::Name(b"Font".to_vec()));
    helv.set("Subtype", Object::Name(b"Type1".to_vec()));
    helv.set("BaseFont", Object::Name(b"Helvetica-Bold".to_vec()));
    let helv_id = doc.add_object(Object::Dictionary(helv));
    font_dict.set("F1", Object::Reference(helv_id));

    let mut resources = Dictionary::new();
    resources.set("ExtGState", Object::Dictionary(ext_gs));
    resources.set("Font", Object::Dictionary(font_dict));

    let mut ap_dict = Dictionary::new();
    ap_dict.set("Type", Object::Name(b"XObject".to_vec()));
    ap_dict.set("Subtype", Object::Name(b"Form".to_vec()));
    ap_dict.set("FormType", Object::Integer(1));
    ap_dict.set(
        "BBox",
        Object::Array(vec![
            Object::Real(bbox[0] as f32),
            Object::Real(bbox[1] as f32),
            Object::Real(bbox[2] as f32),
            Object::Real(bbox[3] as f32),
        ]),
    );
    ap_dict.set("Resources", Object::Dictionary(resources));

    let stream_bytes = format!("q /GS0 gs {ops} Q\n").into_bytes();
    doc.add_object(Object::Stream(Stream::new(ap_dict, stream_bytes)))
}

fn escape_pdf_ascii(s: &str) -> String {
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

/// Applies interactive ISO 32000-1 `/Annots` additions, updates, replies (`/IRT`), and deletions
/// onto `doc` in-place (preserving editability in MinPDF and standard PDF viewers like Adobe Acrobat).
pub fn apply_interactive_annotations_to_doc(
    doc: &mut Document,
    page_ids_in_order: &[ObjectId],
    annotations: &[InteractiveAnnotationDto],
    deleted_native_annot_ids: &[u32],
) -> Result<(), String> {
    // 1. Delete requested existing native annotations (and any annotations being replaced/updated)
    let mut remove_ids: HashSet<u32> = deleted_native_annot_ids.iter().copied().collect();
    for ann in annotations {
        if let Some(oid) = ann.native_obj_num {
            remove_ids.insert(oid);
        }
    }

    if !remove_ids.is_empty() {
        // Also find child /Popup and /IRT reply annotations referencing any removed parent
        let mut extra_remove: HashSet<u32> = HashSet::new();
        for (&(obj_num, _), obj) in &doc.objects {
            if let Ok(d) = obj.as_dict() {
                for key in [b"Parent".as_slice(), b"IRT".as_slice()] {
                    if let Ok(Object::Reference((parent_num, _))) = d.get(key) {
                        if remove_ids.contains(parent_num) {
                            extra_remove.insert(obj_num);
                        }
                    }
                }
            }
        }
        remove_ids.extend(extra_remove);

        for &page_id in page_ids_in_order {
            let annots_refs_opt = doc
                .get_object(page_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get(b"Annots").ok().cloned());
            let Some(annots_obj) = annots_refs_opt else {
                continue;
            };
            let arr = match annots_obj {
                Object::Array(a) => a,
                Object::Reference(aid) => doc
                    .get_object(aid)
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .cloned()
                    .unwrap_or_default(),
                _ => continue,
            };
            let kept: Vec<Object> = arr
                .into_iter()
                .filter(|item| match item {
                    Object::Reference((num, _)) => !remove_ids.contains(num),
                    _ => true,
                })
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

    if annotations.is_empty() {
        return Ok(());
    }

    // 2. Append interactive ISO 32000-1 `/Annots` per page
    for ann in annotations {
        if ann.page_number == 0 || (ann.page_number as usize) > page_ids_in_order.len() {
            continue;
        }
        let page_id = page_ids_in_order[(ann.page_number - 1) as usize];
        let (page_box, page_rot) = resolve_page_box_and_rot(doc, page_id);
        let rgb = parse_hex_rgb(&ann.color_hex);
        let fill_rgb = ann.fill_color_hex.as_deref().map(parse_hex_rgb);
        let sw = ann.stroke_width.clamp(0.5, 24.0);
        let opacity = ann.opacity.clamp(0.05, 1.0);

        let mut created_ids: Vec<ObjectId> = Vec::new();
        let mut d = Dictionary::new();
        d.set("Type", Object::Name(b"Annot".to_vec()));
        d.set("P", Object::Reference(page_id));
        d.set("F", Object::Integer(4)); // Print flag
        d.set(
            "NM",
            Object::String(format!("minpdf-{}", ann.id).into_bytes(), StringFormat::Literal),
        );
        d.set(
            "C",
            Object::Array(vec![
                Object::Real(rgb[0] as f32),
                Object::Real(rgb[1] as f32),
                Object::Real(rgb[2] as f32),
            ]),
        );
        d.set("CA", Object::Real(opacity as f32));
        if !ann.author.is_empty() {
            d.set("T", encode_pdf_unicode(&ann.author));
        }
        if !ann.text.is_empty() {
            d.set("Contents", encode_pdf_unicode(&ann.text));
        }
        if !ann.created_at.is_empty() {
            d.set("M", encode_pdf_unicode(&ann.created_at));
        }

        let kind = ann.kind.to_ascii_lowercase();
        let mut ap_ops = String::new();
        let mut ap_multiply = false;
        let rect_pdf: [f64; 4];

        match kind.as_str() {
            "highlight" | "underline" | "strikeout" | "squiggly" => {
                let subtype: &[u8] = match kind.as_str() {
                    "underline" => b"Underline",
                    "strikeout" => b"StrikeOut",
                    "squiggly" => b"Squiggly",
                    _ => b"Highlight",
                };
                d.set("Subtype", Object::Name(subtype.to_vec()));
                d.set("Subj", encode_pdf_unicode(&ann.kind));

                let rects_src: Vec<[f64; 4]> = if !ann.quad_rects.is_empty() {
                    ann.quad_rects.clone()
                } else if let Some(r) = ann.rect {
                    vec![r]
                } else {
                    continue;
                };

                let mut quad_points = Vec::with_capacity(rects_src.len() * 8);
                let mut min_x = f64::MAX;
                let mut min_y = f64::MAX;
                let mut max_x = f64::MIN;
                let mut max_y = f64::MIN;

                for vr in &rects_src {
                    let (tlx, tly) = visual_to_pdf_point(vr[0], vr[1], page_box, page_rot);
                    let (trx, try_) = visual_to_pdf_point(vr[0] + vr[2], vr[1], page_box, page_rot);
                    let (blx, bly) = visual_to_pdf_point(vr[0], vr[1] + vr[3], page_box, page_rot);
                    let (brx, bry) =
                        visual_to_pdf_point(vr[0] + vr[2], vr[1] + vr[3], page_box, page_rot);
                    // PDF QuadPoints order: x1,y1(TL), x2,y2(TR), x3,y3(BL), x4,y4(BR)
                    for (qx, qy) in [(tlx, tly), (trx, try_), (blx, bly), (brx, bry)] {
                        quad_points.push(Object::Real(qx as f32));
                        quad_points.push(Object::Real(qy as f32));
                        min_x = min_x.min(qx);
                        min_y = min_y.min(qy);
                        max_x = max_x.max(qx);
                        max_y = max_y.max(qy);
                    }

                    match kind.as_str() {
                        "highlight" => {
                            ap_multiply = true;
                            ap_ops.push_str(&format!(
                                "{:.4} {:.4} {:.4} rg {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l {:.2} {:.2} l f\n",
                                rgb[0], rgb[1], rgb[2], tlx, tly, trx, try_, brx, bry, blx, bly
                            ));
                        }
                        "underline" => {
                            ap_ops.push_str(&format!(
                                "{:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l S\n",
                                rgb[0], rgb[1], rgb[2], sw.max(1.2), blx, bly, brx, bry
                            ));
                        }
                        "strikeout" => {
                            let ml_x = (tlx + blx) * 0.5;
                            let ml_y = (tly + bly) * 0.5;
                            let mr_x = (trx + brx) * 0.5;
                            let mr_y = (try_ + bry) * 0.5;
                            ap_ops.push_str(&format!(
                                "{:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l S\n",
                                rgb[0], rgb[1], rgb[2], sw.max(1.2), ml_x, ml_y, mr_x, mr_y
                            ));
                        }
                        "squiggly" => {
                            // Draw sawtooth wave along bottom edge
                            let segs = 12usize;
                            let dx = (brx - blx) / segs as f64;
                            let dy = (bry - bly) / segs as f64;
                            let nx = (tlx - blx) * 0.14;
                            let ny = (tly - bly) * 0.14;
                            ap_ops.push_str(&format!(
                                "{:.4} {:.4} {:.4} RG 1.1 w {:.2} {:.2} m ",
                                rgb[0], rgb[1], rgb[2], blx, bly
                            ));
                            for i in 1..=segs {
                                let bx = blx + dx * i as f64;
                                let by = bly + dy * i as f64;
                                let amp = if i % 2 == 1 { 1.0 } else { 0.0 };
                                ap_ops.push_str(&format!(
                                    "{:.2} {:.2} l ",
                                    bx + nx * amp,
                                    by + ny * amp
                                ));
                            }
                            ap_ops.push_str("S\n");
                        }
                        _ => {}
                    }
                }

                rect_pdf = [min_x - 2.0, min_y - 2.0, max_x + 2.0, max_y + 2.0];
                d.set("QuadPoints", Object::Array(quad_points));
            }
            "ink" => {
                if ann.points.len() < 2 {
                    continue;
                }
                d.set("Subtype", Object::Name(b"Ink".to_vec()));
                d.set("Subj", encode_pdf_unicode("Ink"));
                let mut stroke_arr = Vec::with_capacity(ann.points.len() * 2);
                let mut min_x = f64::MAX;
                let mut min_y = f64::MAX;
                let mut max_x = f64::MIN;
                let mut max_y = f64::MIN;
                ap_ops.push_str(&format!(
                    "{:.4} {:.4} {:.4} RG {:.2} w 1 J 1 j ",
                    rgb[0], rgb[1], rgb[2], sw
                ));
                for (idx, pt) in ann.points.iter().enumerate() {
                    let (px, py) = visual_to_pdf_point(pt[0], pt[1], page_box, page_rot);
                    stroke_arr.push(Object::Real(px as f32));
                    stroke_arr.push(Object::Real(py as f32));
                    min_x = min_x.min(px);
                    min_y = min_y.min(py);
                    max_x = max_x.max(px);
                    max_y = max_y.max(py);
                    if idx == 0 {
                        ap_ops.push_str(&format!("{px:.2} {py:.2} m "));
                    } else {
                        ap_ops.push_str(&format!("{px:.2} {py:.2} l "));
                    }
                }
                ap_ops.push_str("S\n");
                let pad = sw + 2.0;
                rect_pdf = [min_x - pad, min_y - pad, max_x + pad, max_y + pad];
                d.set("InkList", Object::Array(vec![Object::Array(stroke_arr)]));
                let mut bs = Dictionary::new();
                bs.set("W", Object::Real(sw as f32));
                bs.set("S", Object::Name(b"S".to_vec()));
                d.set("BS", Object::Dictionary(bs));
            }
            "rect" | "ellipse" => {
                let Some(vr) = ann.rect else { continue };
                let is_circle = kind == "ellipse";
                d.set(
                    "Subtype",
                    Object::Name(if is_circle { b"Circle".to_vec() } else { b"Square".to_vec() }),
                );
                d.set("Subj", encode_pdf_unicode(if is_circle { "Ellipse" } else { "Rectangle" }));
                let pr = visual_rect_to_pdf_rect(vr, page_box, page_rot);
                let pad = sw + 1.0;
                rect_pdf = [pr[0] - pad, pr[1] - pad, pr[2] + pad, pr[3] + pad];
                let mut bs = Dictionary::new();
                bs.set("W", Object::Real(sw as f32));
                bs.set("S", Object::Name(b"S".to_vec()));
                d.set("BS", Object::Dictionary(bs));
                if let Some(frgb) = fill_rgb {
                    d.set(
                        "IC",
                        Object::Array(vec![
                            Object::Real(frgb[0] as f32),
                            Object::Real(frgb[1] as f32),
                            Object::Real(frgb[2] as f32),
                        ]),
                    );
                }

                let (rx, ry, rw, rh) = (pr[0], pr[1], pr[2] - pr[0], pr[3] - pr[1]);
                if is_circle {
                    // Cubic Bezier ellipse approximation (k = 0.5522847498)
                    let cx = rx + rw * 0.5;
                    let cy = ry + rh * 0.5;
                    let a = rw * 0.5;
                    let b = rh * 0.5;
                    let k = 0.55228475;
                    let ox = a * k;
                    let oy = b * k;
                    let fill_cmd = if let Some(frgb) = fill_rgb {
                        format!("{:.4} {:.4} {:.4} rg ", frgb[0], frgb[1], frgb[2])
                    } else {
                        String::new()
                    };
                    let paint_op = if fill_rgb.is_some() { "B" } else { "S" };
                    ap_ops.push_str(&format!(
                        "{fill_cmd}{:.4} {:.4} {:.4} RG {:.2} w \
                        {:.2} {:.2} m \
                        {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c \
                        {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c \
                        {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c \
                        {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {paint_op}\n",
                        rgb[0], rgb[1], rgb[2], sw,
                        cx + a, cy,
                        cx + a, cy + oy, cx + ox, cy + b, cx, cy + b,
                        cx - ox, cy + b, cx - a, cy + oy, cx - a, cy,
                        cx - a, cy - oy, cx - ox, cy - b, cx, cy - b,
                        cx + ox, cy - b, cx + a, cy - oy, cx + a, cy
                    ));
                } else {
                    let fill_cmd = if let Some(frgb) = fill_rgb {
                        format!("{:.4} {:.4} {:.4} rg ", frgb[0], frgb[1], frgb[2])
                    } else {
                        String::new()
                    };
                    let paint_op = if fill_rgb.is_some() { "B" } else { "S" };
                    ap_ops.push_str(&format!(
                        "{fill_cmd}{:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} {:.2} {:.2} re {paint_op}\n",
                        rgb[0], rgb[1], rgb[2], sw, rx, ry, rw, rh
                    ));
                }
            }
            "line" | "arrow" => {
                if ann.points.len() < 2 {
                    continue;
                }
                let is_arrow = kind == "arrow";
                let (x1, y1) = visual_to_pdf_point(ann.points[0][0], ann.points[0][1], page_box, page_rot);
                let last = ann.points[ann.points.len() - 1];
                let (x2, y2) = visual_to_pdf_point(last[0], last[1], page_box, page_rot);
                d.set("Subtype", Object::Name(b"Line".to_vec()));
                d.set("Subj", encode_pdf_unicode(if is_arrow { "Arrow" } else { "Line" }));
                d.set(
                    "L",
                    Object::Array(vec![
                        Object::Real(x1 as f32),
                        Object::Real(y1 as f32),
                        Object::Real(x2 as f32),
                        Object::Real(y2 as f32),
                    ]),
                );
                if is_arrow {
                    d.set(
                        "LE",
                        Object::Array(vec![
                            Object::Name(b"None".to_vec()),
                            Object::Name(b"OpenArrow".to_vec()),
                        ]),
                    );
                }
                let mut bs = Dictionary::new();
                bs.set("W", Object::Real(sw as f32));
                bs.set("S", Object::Name(b"S".to_vec()));
                d.set("BS", Object::Dictionary(bs));

                let head_len = (sw * 4.5).max(10.0);
                let pad = head_len + sw + 2.0;
                rect_pdf = [
                    x1.min(x2) - pad,
                    y1.min(y2) - pad,
                    x1.max(x2) + pad,
                    y1.max(y2) + pad,
                ];
                ap_ops.push_str(&format!(
                    "{:.4} {:.4} {:.4} RG {:.2} w 1 J {:.2} {:.2} m {:.2} {:.2} l S\n",
                    rgb[0], rgb[1], rgb[2], sw, x1, y1, x2, y2
                ));
                if is_arrow {
                    let angle = (y2 - y1).atan2(x2 - x1);
                    let a1 = angle + std::f64::consts::PI * 0.82;
                    let a2 = angle - std::f64::consts::PI * 0.82;
                    ap_ops.push_str(&format!(
                        "{:.4} {:.4} {:.4} RG {:.2} w 1 J {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l S\n",
                        rgb[0],
                        rgb[1],
                        rgb[2],
                        sw,
                        x2 + head_len * a1.cos(),
                        y2 + head_len * a1.sin(),
                        x2,
                        y2,
                        x2 + head_len * a2.cos(),
                        y2 + head_len * a2.sin()
                    ));
                }
            }
            "measure_distance" | "measure_perimeter" | "measure_area" => {
                if ann.points.len() < 2 {
                    continue;
                }
                let is_area = kind == "measure_area";
                d.set(
                    "Subtype",
                    Object::Name(if is_area { b"Polygon".to_vec() } else { b"PolyLine".to_vec() }),
                );
                d.set("Subj", encode_pdf_unicode(&ann.kind));
                let mut verts = Vec::with_capacity(ann.points.len() * 2);
                let mut min_x = f64::MAX;
                let mut min_y = f64::MAX;
                let mut max_x = f64::MIN;
                let mut max_y = f64::MIN;

                let mut pts_pdf = Vec::with_capacity(ann.points.len());
                for pt in &ann.points {
                    let (px, py) = visual_to_pdf_point(pt[0], pt[1], page_box, page_rot);
                    verts.push(Object::Real(px as f32));
                    verts.push(Object::Real(py as f32));
                    pts_pdf.push((px, py));
                    min_x = min_x.min(px);
                    min_y = min_y.min(py);
                    max_x = max_x.max(px);
                    max_y = max_y.max(py);
                }
                d.set("Vertices", Object::Array(verts));
                let mut bs = Dictionary::new();
                bs.set("W", Object::Real(sw as f32));
                bs.set("S", Object::Name(b"S".to_vec()));
                d.set("BS", Object::Dictionary(bs));
                rect_pdf = [min_x - 16.0, min_y - 16.0, max_x + 120.0, max_y + 24.0];

                ap_ops.push_str(&format!(
                    "{:.4} {:.4} {:.4} RG {:.2} w ",
                    rgb[0], rgb[1], rgb[2], sw
                ));
                for (i, &(px, py)) in pts_pdf.iter().enumerate() {
                    if i == 0 {
                        ap_ops.push_str(&format!("{px:.2} {py:.2} m "));
                    } else {
                        ap_ops.push_str(&format!("{px:.2} {py:.2} l "));
                    }
                }
                if is_area {
                    ap_ops.push_str("h S\n");
                } else {
                    ap_ops.push_str("S\n");
                }
                if !ann.text.is_empty() {
                    let (lx, ly) = pts_pdf[pts_pdf.len() / 2];
                    let safe = escape_pdf_ascii(&ann.text);
                    ap_ops.push_str(&format!(
                        "BT /F1 9 Tf {:.4} {:.4} {:.4} rg {:.2} {:.2} Td ({safe}) Tj ET\n",
                        rgb[0], rgb[1], rgb[2], lx + 4.0, ly + 6.0
                    ));
                }
            }
            "note" => {
                let Some(vr) = ann.rect else { continue };
                d.set("Subtype", Object::Name(b"Text".to_vec()));
                d.set("Name", Object::Name(b"Comment".to_vec()));
                d.set("Subj", encode_pdf_unicode("Sticky Note"));
                d.set("Open", Object::Boolean(false));
                let (cx, cy) = visual_to_pdf_point(vr[0], vr[1], page_box, page_rot);
                rect_pdf = [cx, cy - 22.0, cx + 22.0, cy];
                ap_ops.push_str(&format!(
                    "{:.4} {:.4} {:.4} rg 0.15 0.15 0.15 RG 1.0 w {:.2} {:.2} 20 20 re B \
                    {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} m {:.2} {:.2} l S\n",
                    rgb[0], rgb[1], rgb[2],
                    cx + 1.0, cy - 21.0,
                    cx + 5.0, cy - 8.0, cx + 17.0, cy - 8.0,
                    cx + 5.0, cy - 13.0, cx + 14.0, cy - 13.0
                ));
            }
            "stamp" => {
                let Some(vr) = ann.rect else { continue };
                d.set("Subtype", Object::Name(b"Stamp".to_vec()));
                d.set("Name", Object::Name(b"Draft".to_vec()));
                d.set("Subj", encode_pdf_unicode("Stamp"));
                rect_pdf = visual_rect_to_pdf_rect(vr, page_box, page_rot);
                let (rx, ry, rw, rh) = (
                    rect_pdf[0],
                    rect_pdf[1],
                    (rect_pdf[2] - rect_pdf[0]).max(48.0),
                    (rect_pdf[3] - rect_pdf[1]).max(22.0),
                );
                let label = escape_pdf_ascii(if ann.text.is_empty() { "APPROVED" } else { &ann.text });
                let fs = (rh * 0.42).clamp(9.0, 22.0);
                ap_ops.push_str(&format!(
                    "{:.4} {:.4} {:.4} RG 2.2 w {:.2} {:.2} {:.2} {:.2} re S \
                    BT /F1 {:.1} Tf {:.4} {:.4} {:.4} rg {:.2} {:.2} Td ({label}) Tj ET\n",
                    rgb[0], rgb[1], rgb[2], rx + 2.0, ry + 2.0, rw - 4.0, rh - 4.0,
                    fs, rgb[0], rgb[1], rgb[2], rx + 8.0, ry + (rh - fs) * 0.5 + 2.0
                ));
            }
            "freetext" => {
                let Some(vr) = ann.rect else { continue };
                d.set("Subtype", Object::Name(b"FreeText".to_vec()));
                d.set("Subj", encode_pdf_unicode("FreeText"));
                d.set(
                    "DA",
                    Object::String(
                        format!("/F1 12 Tf {:.3} {:.3} {:.3} rg", rgb[0], rgb[1], rgb[2]).into_bytes(),
                        StringFormat::Literal,
                    ),
                );
                rect_pdf = visual_rect_to_pdf_rect(vr, page_box, page_rot);
                let safe = escape_pdf_ascii(&ann.text);
                ap_ops.push_str(&format!(
                    "BT /F1 12 Tf {:.4} {:.4} {:.4} rg {:.2} {:.2} Td ({safe}) Tj ET\n",
                    rgb[0], rgb[1], rgb[2], rect_pdf[0] + 3.0, rect_pdf[3] - 14.0
                ));
            }
            _ => continue,
        }

        d.set(
            "Rect",
            Object::Array(vec![
                Object::Real(rect_pdf[0] as f32),
                Object::Real(rect_pdf[1] as f32),
                Object::Real(rect_pdf[2] as f32),
                Object::Real(rect_pdf[3] as f32),
            ]),
        );

        let ap_stream_id = build_appearance_stream(doc, rect_pdf, ap_ops, opacity, ap_multiply);
        let mut ap_dict = Dictionary::new();
        ap_dict.set("N", Object::Reference(ap_stream_id));
        d.set("AP", Object::Dictionary(ap_dict));

        let annot_id = doc.add_object(Object::Dictionary(d));
        created_ids.push(annot_id);

        // Attach ISO 32000-1 /IRT (In Reply To) child Text annotations for Sticky Note replies!
        if !ann.replies.is_empty() {
            for reply in &ann.replies {
                let mut rd = Dictionary::new();
                rd.set("Type", Object::Name(b"Annot".to_vec()));
                rd.set("Subtype", Object::Name(b"Text".to_vec()));
                rd.set("P", Object::Reference(page_id));
                rd.set("IRT", Object::Reference(annot_id));
                rd.set("RT", Object::Name(b"R".to_vec()));
                rd.set(
                    "NM",
                    Object::String(
                        format!("minpdf-reply-{}", reply.id).into_bytes(),
                        StringFormat::Literal,
                    ),
                );
                rd.set(
                    "Rect",
                    Object::Array(vec![
                        Object::Real(rect_pdf[0] as f32),
                        Object::Real(rect_pdf[1] as f32),
                        Object::Real(rect_pdf[2] as f32),
                        Object::Real(rect_pdf[3] as f32),
                    ]),
                );
                rd.set("Contents", encode_pdf_unicode(&reply.text));
                if !reply.author.is_empty() {
                    rd.set("T", encode_pdf_unicode(&reply.author));
                }
                if !reply.created_at.is_empty() {
                    rd.set("M", encode_pdf_unicode(&reply.created_at));
                }
                let rid = doc.add_object(Object::Dictionary(rd));
                created_ids.push(rid);
            }
        }

        // Append newly created annotation references to the page's `/Annots` array
        let existing_annots = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|pd| pd.get(b"Annots").ok().cloned());
        let mut annots_arr = match existing_annots {
            Some(Object::Array(a)) => a,
            Some(Object::Reference(aid)) => doc
                .get_object(aid)
                .ok()
                .and_then(|o| o.as_array().ok())
                .cloned()
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        for cid in created_ids {
            annots_arr.push(Object::Reference(cid));
        }
        if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(page_id) {
            pdict.set("Annots", Object::Array(annots_arr));
        }
    }

    Ok(())
}

/// Reads all interactive PDF `/Annots` (including `/IRT` Sticky Note replies) from a PDF document
/// into normalized visual coordinates so MinPDF Native 2.0 can edit/move/delete/reply to them!
pub fn read_interactive_annotations_internal(
    bytes: &[u8],
    password: Option<&str>,
) -> Result<Vec<InteractiveAnnotationDto>, String> {
    let (doc, _) = load_pdf_decrypted(bytes, password)?;
    let pages = doc.get_pages();
    let mut results: Vec<InteractiveAnnotationDto> = Vec::new();

    for (&page_num, &page_id) in &pages {
        let (page_box, page_rot) = resolve_page_box_and_rot(&doc, page_id);
        let Some(pdict) = doc.get_object(page_id).ok().and_then(|o| o.as_dict().ok()) else {
            continue;
        };
        let Ok(annots_obj) = pdict.get(b"Annots") else {
            continue;
        };
        let annots_arr = match annots_obj {
            Object::Array(a) => a,
            Object::Reference(aid) => match doc.get_object(*aid).ok().and_then(|o| o.as_array().ok())
            {
                Some(a) => a,
                None => continue,
            },
            _ => continue,
        };

        // First collect parent annotations and reply (`/IRT`) annotations separately
        let mut obj_to_index: HashMap<u32, usize> = HashMap::new();
        let mut pending_replies: Vec<(u32, AnnotationReplyDto)> = Vec::new();

        for item in annots_arr {
            let (obj_num_opt, dict) = match item {
                Object::Reference(oid) => match doc.get_object(*oid).ok().and_then(|o| o.as_dict().ok()) {
                    Some(d) => (Some(oid.0), d),
                    None => continue,
                },
                Object::Dictionary(d) => (None, d),
                _ => continue,
            };

            let subtype = dict
                .get(b"Subtype")
                .ok()
                .and_then(|o| o.as_name_str().ok())
                .unwrap_or("");
            if matches!(subtype, "Link" | "Widget" | "Popup" | "TrapNet" | "PrinterMark" | "") {
                continue;
            }

            let text = dict
                .get(b"Contents")
                .ok()
                .and_then(|o| match o {
                    Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                    Object::Reference(rid) => doc.get_object(*rid).ok().and_then(|x| match x {
                        Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                        _ => None,
                    }),
                    _ => None,
                })
                .unwrap_or_default();

            let author = dict
                .get(b"T")
                .ok()
                .and_then(|o| match o {
                    Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                    _ => None,
                })
                .unwrap_or_default();

            let created_at = dict
                .get(b"M")
                .ok()
                .and_then(|o| match o {
                    Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                    _ => None,
                })
                .unwrap_or_default();

            let nm = dict
                .get(b"NM")
                .ok()
                .and_then(|o| match o {
                    Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                    _ => None,
                })
                .unwrap_or_default();

            // Check if this is an `/IRT` reply annotation
            if let Ok(Object::Reference((parent_num, _))) = dict.get(b"IRT") {
                pending_replies.push((
                    *parent_num,
                    AnnotationReplyDto {
                        id: if nm.starts_with("minpdf-reply-") {
                            nm.trim_start_matches("minpdf-reply-").to_string()
                        } else {
                            format!("r-{}", obj_num_opt.unwrap_or(0))
                        },
                        author,
                        text,
                        created_at,
                    },
                ));
                continue;
            }

            let subject = dict
                .get(b"Subj")
                .ok()
                .and_then(|o| match o {
                    Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                    _ => None,
                })
                .unwrap_or_default();

            let color_hex = dict
                .get(b"C")
                .ok()
                .and_then(|o| o.as_array().ok())
                .and_then(|arr| {
                    if arr.len() >= 3 {
                        Some(rgb_to_hex([
                            obj_f64(&arr[0])?,
                            obj_f64(&arr[1])?,
                            obj_f64(&arr[2])?,
                        ]))
                    } else if arr.len() == 1 {
                        let g = obj_f64(&arr[0])?;
                        Some(rgb_to_hex([g, g, g]))
                    } else {
                        None
                    }
                })
                .unwrap_or_else(default_color);

            let fill_color_hex = dict
                .get(b"IC")
                .ok()
                .and_then(|o| o.as_array().ok())
                .and_then(|arr| {
                    if arr.len() >= 3 {
                        Some(rgb_to_hex([
                            obj_f64(&arr[0])?,
                            obj_f64(&arr[1])?,
                            obj_f64(&arr[2])?,
                        ]))
                    } else {
                        None
                    }
                });

            let opacity = dict
                .get(b"CA")
                .ok()
                .and_then(obj_f64)
                .unwrap_or(0.85)
                .clamp(0.05, 1.0);

            let stroke_width = dict
                .get(b"BS")
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|bs| bs.get(b"W").ok())
                .and_then(obj_f64)
                .unwrap_or(2.2);

            let rect_visual = read_box_from_dict(&doc, dict, b"Rect")
                .map(|pr| pdf_rect_to_visual_rect(pr, page_box, page_rot));

            let mut quad_rects: Vec<[f64; 4]> = Vec::new();
            let mut points: Vec<[f64; 2]> = Vec::new();

            let kind = match subtype {
                "Highlight" | "Underline" | "StrikeOut" | "Squiggly" => {
                    if let Ok(Object::Array(qarr)) = dict.get(b"QuadPoints") {
                        for chunk in qarr.as_chunks::<8>().0 {
                            let xs: Vec<f64> = [0, 2, 4, 6]
                                .iter()
                                .filter_map(|&i| obj_f64(&chunk[i]))
                                .collect();
                            let ys: Vec<f64> = [1, 3, 5, 7]
                                .iter()
                                .filter_map(|&i| obj_f64(&chunk[i]))
                                .collect();
                            if xs.len() == 4 && ys.len() == 4 {
                                let pr = [
                                    xs.iter().copied().fold(f64::MAX, f64::min),
                                    ys.iter().copied().fold(f64::MAX, f64::min),
                                    xs.iter().copied().fold(f64::MIN, f64::max),
                                    ys.iter().copied().fold(f64::MIN, f64::max),
                                ];
                                quad_rects.push(pdf_rect_to_visual_rect(pr, page_box, page_rot));
                            }
                        }
                    }
                    subtype.to_ascii_lowercase()
                }
                "Ink" => {
                    if let Ok(Object::Array(ink_list)) = dict.get(b"InkList") {
                        if let Some(Object::Array(first_stroke)) = ink_list.first() {
                            for pair in first_stroke.as_chunks::<2>().0 {
                                if let (Some(px), Some(py)) = (obj_f64(&pair[0]), obj_f64(&pair[1])) {
                                    let (vx, vy) = pdf_to_visual_point(px, py, page_box, page_rot);
                                    points.push([vx, vy]);
                                }
                            }
                        }
                    }
                    "ink".to_string()
                }
                "Square" => "rect".to_string(),
                "Circle" => "ellipse".to_string(),
                "Line" => {
                    if let Ok(Object::Array(larr)) = dict.get(b"L") {
                        if larr.len() >= 4 {
                            if let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
                                obj_f64(&larr[0]),
                                obj_f64(&larr[1]),
                                obj_f64(&larr[2]),
                                obj_f64(&larr[3]),
                            ) {
                                let p1 = pdf_to_visual_point(x1, y1, page_box, page_rot);
                                let p2 = pdf_to_visual_point(x2, y2, page_box, page_rot);
                                points.push([p1.0, p1.1]);
                                points.push([p2.0, p2.1]);
                            }
                        }
                    }
                    let has_arrow = dict
                        .get(b"LE")
                        .ok()
                        .and_then(|o| o.as_array().ok())
                        .map(|arr| {
                            arr.iter().any(|x| {
                                x.as_name_str()
                                    .map(|s| s.contains("Arrow"))
                                    .unwrap_or(false)
                            })
                        })
                        .unwrap_or(false);
                    if has_arrow {
                        "arrow".to_string()
                    } else {
                        "line".to_string()
                    }
                }
                "PolyLine" | "Polygon" => {
                    if let Ok(Object::Array(varr)) = dict.get(b"Vertices") {
                        for pair in varr.as_chunks::<2>().0 {
                            if let (Some(px), Some(py)) = (obj_f64(&pair[0]), obj_f64(&pair[1])) {
                                let (vx, vy) = pdf_to_visual_point(px, py, page_box, page_rot);
                                points.push([vx, vy]);
                            }
                        }
                    }
                    if subject.starts_with("measure_") {
                        subject.clone()
                    } else if subtype == "Polygon" {
                        "measure_area".to_string()
                    } else {
                        "measure_perimeter".to_string()
                    }
                }
                "Text" => "note".to_string(),
                "Stamp" => "stamp".to_string(),
                "FreeText" => "freetext".to_string(),
                _ => continue,
            };

            let id = if nm.starts_with("minpdf-") {
                nm.trim_start_matches("minpdf-").to_string()
            } else {
                format!("native-{page_num}-{}", obj_num_opt.unwrap_or(results.len() as u32))
            };

            let idx = results.len();
            if let Some(onum) = obj_num_opt {
                obj_to_index.insert(onum, idx);
            }
            results.push(InteractiveAnnotationDto {
                id,
                page_number: page_num,
                kind,
                rect: rect_visual,
                quad_rects,
                points,
                color_hex,
                fill_color_hex,
                opacity,
                stroke_width,
                text,
                author,
                subject,
                created_at,
                replies: Vec::new(),
                native_obj_num: obj_num_opt,
            });
        }

        for (parent_num, reply) in pending_replies {
            if let Some(&idx) = obj_to_index.get(&parent_num) {
                results[idx].replies.push(reply);
            }
        }
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::build_test_pdf;

    #[test]
    fn test_interactive_annots_roundtrip_with_replies_and_deletion() {
        let base = build_test_pdf(&["Interactive Annotation Test Page"]);
        let mut doc = Document::load_mem(&base).unwrap();
        let page_ids: Vec<ObjectId> = doc.get_pages().values().copied().collect();

        let annots = vec![
            InteractiveAnnotationDto {
                id: "hl-1".into(),
                page_number: 1,
                kind: "highlight".into(),
                rect: Some([0.1, 0.1, 0.4, 0.05]),
                quad_rects: vec![[0.1, 0.1, 0.4, 0.05]],
                points: vec![],
                color_hex: "#FACC15".into(),
                fill_color_hex: None,
                opacity: 0.4,
                stroke_width: 2.0,
                text: "Điều khoản quan trọng".into(),
                author: "Nguyễn Minh".into(),
                subject: "Highlight".into(),
                created_at: "2026-12-14".into(),
                replies: vec![],
                native_obj_num: None,
            },
            InteractiveAnnotationDto {
                id: "note-1".into(),
                page_number: 1,
                kind: "note".into(),
                rect: Some([0.5, 0.3, 0.04, 0.04]),
                quad_rects: vec![],
                points: vec![],
                color_hex: "#22D3EE".into(),
                fill_color_hex: None,
                opacity: 1.0,
                stroke_width: 2.0,
                text: "Cần rà soát lại phụ lục".into(),
                author: "MinPDF".into(),
                subject: "Sticky Note".into(),
                created_at: "2026-12-14".into(),
                replies: vec![AnnotationReplyDto {
                    id: "rep-1".into(),
                    author: "Reviewer".into(),
                    text: "Đã xác nhận đạt chuẩn".into(),
                    created_at: "2026-12-14".into(),
                }],
                native_obj_num: None,
            },
        ];

        apply_interactive_annotations_to_doc(&mut doc, &page_ids, &annots, &[]).unwrap();
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();

        let read_back = read_interactive_annotations_internal(&out, None).unwrap();
        assert_eq!(read_back.len(), 2);
        assert_eq!(read_back[0].kind, "highlight");
        assert_eq!(read_back[0].text, "Điều khoản quan trọng");
        assert_eq!(read_back[1].kind, "note");
        assert_eq!(read_back[1].replies.len(), 1);
        assert_eq!(read_back[1].replies[0].text, "Đã xác nhận đạt chuẩn");

        // Now delete the note via native_obj_num and verify both note + reply are gone
        let note_oid = read_back[1].native_obj_num.unwrap();
        let mut doc2 = Document::load_mem(&out).unwrap();
        let p2: Vec<ObjectId> = doc2.get_pages().values().copied().collect();
        apply_interactive_annotations_to_doc(&mut doc2, &p2, &[], &[note_oid]).unwrap();
        let mut out2 = Vec::new();
        doc2.save_to(&mut out2).unwrap();
        let read_back2 = read_interactive_annotations_internal(&out2, None).unwrap();
        assert_eq!(read_back2.len(), 1);
        assert_eq!(read_back2[0].kind, "highlight");
    }
}
