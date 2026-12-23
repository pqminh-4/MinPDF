use crate::crypto::load_pdf_decrypted;
use crate::overlay::{EmbeddedUnicodeFont, FONT_SANS_BOLD};
use crate::pdf_utils::{
    deref, finite_clamp, normalize_box as util_normalize_box, obj_f64,
    parse_hex_rgb as safe_parse_hex_rgb, read_box_from_dict, resolve_page_box_and_rot,
};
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
    /// Optional normalized polyline / primary ink stroke points [[x, y], ...]
    #[serde(default)]
    pub points: Vec<[f64; 2]>,
    /// Optional multi-stroke ink paths (preserves all strokes of ISO 32000 `/InkList`)
    #[serde(default)]
    pub ink_strokes: Vec<Vec<[f64; 2]>>,
    #[serde(default = "default_color")]
    pub color_hex: String,
    #[serde(default)]
    pub fill_color_hex: Option<String>,
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    #[serde(default = "default_stroke")]
    pub stroke_width: f64,
    #[serde(default)]
    pub dashed: bool,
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
    util_normalize_box(b)
}

pub fn visual_to_pdf_point(vx: f64, vy: f64, page_box: [f64; 4], rot: i64) -> (f64, f64) {
    let [x0, y0, x1, y1] = normalize_box(page_box);
    let pw = (x1 - x0).max(1.0);
    let ph = (y1 - y0).max(1.0);
    let vx = finite_clamp(vx, 0.0, 1.0, 0.0);
    let vy = finite_clamp(vy, 0.0, 1.0, 0.0);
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
    [
        left,
        top,
        (right - left).max(0.004),
        (bottom - top).max(0.004),
    ]
}

fn parse_hex_rgb(hex: &str) -> [f64; 3] {
    safe_parse_hex_rgb(hex, [250.0 / 255.0, 204.0 / 255.0, 21.0 / 255.0])
}

fn rgb_to_hex(rgb: [f64; 3]) -> String {
    let r = (finite_clamp(rgb[0], 0.0, 1.0, 0.0) * 255.0).round() as u8;
    let g = (finite_clamp(rgb[1], 0.0, 1.0, 0.0) * 255.0).round() as u8;
    let b = (finite_clamp(rgb[2], 0.0, 1.0, 0.0) * 255.0).round() as u8;
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Builds a rotation transform placing upright local box `(0..vw, 0..vh)` inside `rect_pdf`
/// so text & icons render upright on 0°/90°/180°/270° rotated pages.
fn upright_rect_ctm(rect_pdf: [f64; 4], page_rot: i64) -> (String, f64, f64) {
    let [x0, y0, x1, y1] = normalize_box(rect_pdf);
    let pw = (x1 - x0).max(1.0);
    let ph = (y1 - y0).max(1.0);
    match page_rot.rem_euclid(360) {
        90 => (format!("0 1 -1 0 {x1:.2} {y0:.2} cm"), ph, pw),
        180 => (format!("-1 0 0 -1 {x1:.2} {y1:.2} cm"), pw, ph),
        270 => (format!("0 -1 1 0 {x0:.2} {y1:.2} cm"), ph, pw),
        _ => (format!("1 0 0 1 {x0:.2} {y0:.2} cm"), pw, ph),
    }
}

fn build_appearance_stream(
    doc: &mut Document,
    bbox: [f64; 4],
    ops: String,
    opacity: f64,
    multiply_blend: bool,
    shared_font_id: Option<ObjectId>,
) -> ObjectId {
    let opacity = finite_clamp(opacity, 0.05, 1.0, 0.85);
    let mut gs = Dictionary::new();
    gs.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs.set("ca", Object::Real(opacity as f32));
    gs.set("CA", Object::Real(opacity as f32));
    if multiply_blend {
        gs.set("BM", Object::Name(b"Multiply".to_vec()));
    }
    let gs_id = doc.add_object(Object::Dictionary(gs));

    let mut ext_gs = Dictionary::new();
    ext_gs.set("GS0", Object::Reference(gs_id));

    let mut resources = Dictionary::new();
    resources.set("ExtGState", Object::Dictionary(ext_gs));
    if let Some(fid) = shared_font_id {
        let mut font_dict = Dictionary::new();
        font_dict.set("F1", Object::Reference(fid));
        resources.set("Font", Object::Dictionary(font_dict));
    }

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

struct PendingAnnot {
    page_id: ObjectId,
    dict: Dictionary,
    rect_pdf: [f64; 4],
    ap_ops: String,
    opacity: f64,
    ap_multiply: bool,
    uses_font: bool,
    is_freetext: bool,
    replies: Vec<AnnotationReplyDto>,
}

/// Applies interactive ISO 32000-1 `/Annots` additions, updates, replies (`/IRT`), and deletions
/// onto `doc` in-place with full Vietnamese Unicode appearance streams and shared Font resources.
pub fn apply_interactive_annotations_to_doc(
    doc: &mut Document,
    page_ids_in_order: &[ObjectId],
    annotations: &[InteractiveAnnotationDto],
    deleted_native_annot_ids: &[u32],
) -> Result<(), String> {
    // 1. Delete requested existing native annotations & transitively delete child /Popup and /IRT reply chains
    let mut remove_ids: HashSet<u32> = deleted_native_annot_ids.iter().copied().collect();
    for ann in annotations {
        if let Some(oid) = ann.native_obj_num {
            remove_ids.insert(oid);
        }
    }

    if !remove_ids.is_empty() {
        loop {
            let mut extra_remove: HashSet<u32> = HashSet::new();
            for (&(obj_num, _), obj) in &doc.objects {
                if remove_ids.contains(&obj_num) {
                    continue;
                }
                if let Ok(d) = obj.as_dict() {
                    let is_annot_like = d.get(b"Type").ok().and_then(|o| o.as_name_str().ok())
                        == Some("Annot")
                        || d.has(b"Subtype");
                    if !is_annot_like {
                        continue;
                    }
                    for key in [b"Parent".as_slice(), b"IRT".as_slice()] {
                        if let Ok(Object::Reference((parent_num, _))) = d.get(key) {
                            if remove_ids.contains(parent_num) {
                                extra_remove.insert(obj_num);
                            }
                        }
                    }
                }
            }
            if extra_remove.is_empty() {
                break;
            }
            remove_ids.extend(extra_remove);
        }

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

    // 2. Pass 1: prepare dictionaries & encode all Vietnamese Unicode text into a single shared font!
    let mut shared_unicode_font = EmbeddedUnicodeFont::new(FONT_SANS_BOLD, "MinPDFAnnot-Bold");
    let mut pending: Vec<PendingAnnot> = Vec::with_capacity(annotations.len());

    for ann in annotations {
        if ann.page_number == 0 || (ann.page_number as usize) > page_ids_in_order.len() {
            continue;
        }
        let page_id = page_ids_in_order[(ann.page_number - 1) as usize];
        let (page_box, page_rot) = resolve_page_box_and_rot(doc, page_id);
        let rgb = parse_hex_rgb(&ann.color_hex);
        let fill_rgb = ann.fill_color_hex.as_deref().map(parse_hex_rgb);
        let sw = finite_clamp(ann.stroke_width, 0.5, 24.0, 2.2);
        let opacity = finite_clamp(ann.opacity, 0.05, 1.0, 0.85);

        let mut d = Dictionary::new();
        d.set("Type", Object::Name(b"Annot".to_vec()));
        d.set("P", Object::Reference(page_id));
        d.set("F", Object::Integer(4)); // Print flag
        d.set("NM", encode_pdf_unicode(&format!("minpdf-{}", ann.id)));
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

        let make_bs = |width: f64, dashed: bool| -> Dictionary {
            let mut bs = Dictionary::new();
            bs.set("W", Object::Real(width as f32));
            if dashed {
                bs.set("S", Object::Name(b"D".to_vec()));
                bs.set(
                    "D",
                    Object::Array(vec![Object::Integer(6), Object::Integer(4)]),
                );
            } else {
                bs.set("S", Object::Name(b"S".to_vec()));
            }
            bs
        };

        let kind = ann.kind.to_ascii_lowercase();
        let mut ap_ops = String::new();
        let mut ap_multiply = false;
        let mut uses_font = false;
        let mut is_freetext = false;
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
                                rgb[0],
                                rgb[1],
                                rgb[2],
                                sw.max(1.2),
                                blx,
                                bly,
                                brx,
                                bry
                            ));
                        }
                        "strikeout" => {
                            let ml_x = (tlx + blx) * 0.5;
                            let ml_y = (tly + bly) * 0.5;
                            let mr_x = (trx + brx) * 0.5;
                            let mr_y = (try_ + bry) * 0.5;
                            ap_ops.push_str(&format!(
                                "{:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l S\n",
                                rgb[0],
                                rgb[1],
                                rgb[2],
                                sw.max(1.2),
                                ml_x,
                                ml_y,
                                mr_x,
                                mr_y
                            ));
                        }
                        "squiggly" => {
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
                let strokes_src: Vec<&[[f64; 2]]> = if !ann.ink_strokes.is_empty() {
                    ann.ink_strokes
                        .iter()
                        .filter(|s| s.len() >= 2)
                        .map(|s| s.as_slice())
                        .collect()
                } else if ann.points.len() >= 2 {
                    vec![ann.points.as_slice()]
                } else {
                    continue;
                };
                if strokes_src.is_empty() {
                    continue;
                }
                d.set("Subtype", Object::Name(b"Ink".to_vec()));
                d.set("Subj", encode_pdf_unicode("Ink"));
                let mut ink_list_objs = Vec::with_capacity(strokes_src.len());
                let mut min_x = f64::MAX;
                let mut min_y = f64::MAX;
                let mut max_x = f64::MIN;
                let mut max_y = f64::MIN;
                ap_ops.push_str(&format!(
                    "{:.4} {:.4} {:.4} RG {:.2} w 1 J 1 j ",
                    rgb[0], rgb[1], rgb[2], sw
                ));
                if ann.dashed {
                    ap_ops.push_str("[6 4] 0 d ");
                }
                for stroke in strokes_src {
                    let mut stroke_arr = Vec::with_capacity(stroke.len() * 2);
                    for (idx, pt) in stroke.iter().enumerate() {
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
                    ink_list_objs.push(Object::Array(stroke_arr));
                }
                let pad = sw + 2.0;
                rect_pdf = [min_x - pad, min_y - pad, max_x + pad, max_y + pad];
                d.set("InkList", Object::Array(ink_list_objs));
                d.set("BS", Object::Dictionary(make_bs(sw, ann.dashed)));
            }
            "rect" | "ellipse" => {
                let Some(vr) = ann.rect else { continue };
                let is_circle = kind == "ellipse";
                d.set(
                    "Subtype",
                    Object::Name(if is_circle {
                        b"Circle".to_vec()
                    } else {
                        b"Square".to_vec()
                    }),
                );
                d.set(
                    "Subj",
                    encode_pdf_unicode(if is_circle { "Ellipse" } else { "Rectangle" }),
                );
                let pr = visual_rect_to_pdf_rect(vr, page_box, page_rot);
                let pad = sw + 1.0;
                rect_pdf = [pr[0] - pad, pr[1] - pad, pr[2] + pad, pr[3] + pad];
                d.set("BS", Object::Dictionary(make_bs(sw, ann.dashed)));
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
                let dash_cmd = if ann.dashed { "[6 4] 0 d " } else { "" };
                let fill_cmd = if let Some(frgb) = fill_rgb {
                    format!("{:.4} {:.4} {:.4} rg ", frgb[0], frgb[1], frgb[2])
                } else {
                    String::new()
                };
                let paint_op = if fill_rgb.is_some() { "B" } else { "S" };
                if is_circle {
                    let cx = rx + rw * 0.5;
                    let cy = ry + rh * 0.5;
                    let a = rw * 0.5;
                    let b = rh * 0.5;
                    let k = 0.55228475;
                    let ox = a * k;
                    let oy = b * k;
                    ap_ops.push_str(&format!(
                        "{fill_cmd}{dash_cmd}{:.4} {:.4} {:.4} RG {:.2} w \
                        {:.2} {:.2} m \
                        {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c \
                        {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c \
                        {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c \
                        {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {paint_op}\n",
                        rgb[0],
                        rgb[1],
                        rgb[2],
                        sw,
                        cx + a,
                        cy,
                        cx + a,
                        cy + oy,
                        cx + ox,
                        cy + b,
                        cx,
                        cy + b,
                        cx - ox,
                        cy + b,
                        cx - a,
                        cy + oy,
                        cx - a,
                        cy,
                        cx - a,
                        cy - oy,
                        cx - ox,
                        cy - b,
                        cx,
                        cy - b,
                        cx + ox,
                        cy - b,
                        cx + a,
                        cy - oy,
                        cx + a,
                        cy
                    ));
                } else {
                    ap_ops.push_str(&format!(
                        "{fill_cmd}{dash_cmd}{:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} {:.2} {:.2} re {paint_op}\n",
                        rgb[0], rgb[1], rgb[2], sw, rx, ry, rw, rh
                    ));
                }
            }
            "line" | "arrow" => {
                if ann.points.len() < 2 {
                    continue;
                }
                let is_arrow = kind == "arrow";
                let (x1, y1) =
                    visual_to_pdf_point(ann.points[0][0], ann.points[0][1], page_box, page_rot);
                let last = ann.points[ann.points.len() - 1];
                let (x2, y2) = visual_to_pdf_point(last[0], last[1], page_box, page_rot);
                d.set("Subtype", Object::Name(b"Line".to_vec()));
                d.set(
                    "Subj",
                    encode_pdf_unicode(if is_arrow { "Arrow" } else { "Line" }),
                );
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
                d.set("BS", Object::Dictionary(make_bs(sw, ann.dashed)));

                let head_len = (sw * 4.5).max(10.0);
                let pad = head_len + sw + 2.0;
                rect_pdf = [
                    x1.min(x2) - pad,
                    y1.min(y2) - pad,
                    x1.max(x2) + pad,
                    y1.max(y2) + pad,
                ];
                let dash_cmd = if ann.dashed { "[6 4] 0 d " } else { "" };
                ap_ops.push_str(&format!(
                    "{dash_cmd}{:.4} {:.4} {:.4} RG {:.2} w 1 J {:.2} {:.2} m {:.2} {:.2} l S\n",
                    rgb[0], rgb[1], rgb[2], sw, x1, y1, x2, y2
                ));
                if is_arrow {
                    let angle = (y2 - y1).atan2(x2 - x1);
                    let a1 = angle + std::f64::consts::PI * 0.82;
                    let a2 = angle - std::f64::consts::PI * 0.82;
                    ap_ops.push_str(&format!(
                        "[] 0 d {:.4} {:.4} {:.4} RG {:.2} w 1 J {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l S\n",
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
                    Object::Name(if is_area {
                        b"Polygon".to_vec()
                    } else {
                        b"PolyLine".to_vec()
                    }),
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
                d.set("BS", Object::Dictionary(make_bs(sw, ann.dashed)));

                let label_w = if !ann.text.is_empty() {
                    let (_, w) = shared_unicode_font.encode_hex_and_measure(&ann.text, 9.5);
                    w + 14.0
                } else {
                    0.0
                };
                rect_pdf = [
                    min_x - 12.0,
                    min_y - 12.0,
                    max_x + label_w.max(12.0),
                    max_y + 20.0,
                ];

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
                    uses_font = true;
                    let (lx, ly) = pts_pdf[pts_pdf.len() / 2];
                    let (hex, _) = shared_unicode_font.encode_hex_and_measure(&ann.text, 9.5);
                    ap_ops.push_str(&format!(
                        "BT /F1 9.5 Tf {:.4} {:.4} {:.4} rg {:.2} {:.2} Td {hex} Tj ET\n",
                        rgb[0],
                        rgb[1],
                        rgb[2],
                        lx + 4.0,
                        ly + 6.0
                    ));
                }
            }
            "note" => {
                let Some(vr) = ann.rect else { continue };
                d.set("Subtype", Object::Name(b"Text".to_vec()));
                d.set("Name", Object::Name(b"Comment".to_vec()));
                d.set("Subj", encode_pdf_unicode("Sticky Note"));
                d.set("Open", Object::Boolean(false));
                let raw_pr = visual_rect_to_pdf_rect(vr, page_box, page_rot);
                let rw = (raw_pr[2] - raw_pr[0]).max(22.0);
                let rh = (raw_pr[3] - raw_pr[1]).max(22.0);
                rect_pdf = [raw_pr[0], raw_pr[3] - rh, raw_pr[0] + rw, raw_pr[3]];
                let (ctm, vw, vh) = upright_rect_ctm(rect_pdf, page_rot);
                let icon_w = vw.min(22.0);
                let icon_h = vh.min(22.0);
                ap_ops.push_str(&format!(
                    "q {ctm} {:.4} {:.4} {:.4} rg 0.15 0.15 0.15 RG 1.0 w 1.0 {:.2} {:.2} {:.2} re B \
                    5.0 {:.2} m {:.2} {:.2} l 5.0 {:.2} m {:.2} {:.2} l S Q\n",
                    rgb[0],
                    rgb[1],
                    rgb[2],
                    vh - icon_h + 1.0,
                    icon_w - 2.0,
                    icon_h - 2.0,
                    vh - 8.0,
                    icon_w - 5.0,
                    vh - 8.0,
                    vh - 13.0,
                    (icon_w - 8.0).max(8.0),
                    vh - 13.0
                ));
            }
            "stamp" => {
                let Some(vr) = ann.rect else { continue };
                d.set("Subtype", Object::Name(b"Stamp".to_vec()));
                d.set("Name", Object::Name(b"Draft".to_vec()));
                d.set("Subj", encode_pdf_unicode("Stamp"));
                let raw_pr = visual_rect_to_pdf_rect(vr, page_box, page_rot);
                let rw = (raw_pr[2] - raw_pr[0]).max(48.0);
                let rh = (raw_pr[3] - raw_pr[1]).max(22.0);
                rect_pdf = [raw_pr[0], raw_pr[1], raw_pr[0] + rw, raw_pr[1] + rh];
                let (ctm, vw, vh) = upright_rect_ctm(rect_pdf, page_rot);
                let label_text = if ann.text.trim().is_empty() {
                    "APPROVED"
                } else {
                    ann.text.trim()
                };
                let fs = (vh * 0.42).clamp(8.5, 20.0);
                let (hex, _) = shared_unicode_font.encode_hex_and_measure(label_text, fs);
                uses_font = true;
                ap_ops.push_str(&format!(
                    "q {ctm} {:.4} {:.4} {:.4} RG 2.2 w 2.0 2.0 {:.2} {:.2} re S \
                    BT /F1 {fs:.1} Tf {:.4} {:.4} {:.4} rg 8.0 {:.2} Td {hex} Tj ET Q\n",
                    rgb[0],
                    rgb[1],
                    rgb[2],
                    (vw - 4.0).max(8.0),
                    (vh - 4.0).max(8.0),
                    rgb[0],
                    rgb[1],
                    rgb[2],
                    (vh - fs) * 0.5 + 2.0
                ));
            }
            "freetext" => {
                let Some(vr) = ann.rect else { continue };
                d.set("Subtype", Object::Name(b"FreeText".to_vec()));
                d.set("Subj", encode_pdf_unicode("FreeText"));
                d.set(
                    "DA",
                    Object::String(
                        format!("/F1 12 Tf {:.3} {:.3} {:.3} rg", rgb[0], rgb[1], rgb[2])
                            .into_bytes(),
                        StringFormat::Literal,
                    ),
                );
                rect_pdf = visual_rect_to_pdf_rect(vr, page_box, page_rot);
                let (ctm, _vw, vh) = upright_rect_ctm(rect_pdf, page_rot);
                let (hex, _) = shared_unicode_font.encode_hex_and_measure(&ann.text, 12.0);
                uses_font = true;
                is_freetext = true;
                ap_ops.push_str(&format!(
                    "q {ctm} BT /F1 12 Tf {:.4} {:.4} {:.4} rg 3.0 {:.2} Td {hex} Tj ET Q\n",
                    rgb[0],
                    rgb[1],
                    rgb[2],
                    (vh - 14.0).max(2.0)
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

        pending.push(PendingAnnot {
            page_id,
            dict: d,
            rect_pdf,
            ap_ops,
            opacity,
            ap_multiply,
            uses_font,
            is_freetext,
            replies: ann.replies.clone(),
        });
    }

    // 3. Pass 2: embed the shared Unicode font ONCE (only if any annotation actually drew text!)
    let shared_font_id = if pending.iter().any(|p| p.uses_font) {
        Some(shared_unicode_font.write_to_doc(doc))
    } else {
        None
    };

    // Register /F1 in /Catalog -> /AcroForm -> /DR -> /Font if any FreeText annotation was added
    if let Some(fid) = shared_font_id {
        if pending.iter().any(|p| p.is_freetext) {
            ensure_acroform_default_font(doc, fid);
        }
    }

    for mut item in pending {
        let ap_stream_id = build_appearance_stream(
            doc,
            item.rect_pdf,
            item.ap_ops,
            item.opacity,
            item.ap_multiply,
            if item.uses_font { shared_font_id } else { None },
        );
        let mut ap_dict = Dictionary::new();
        ap_dict.set("N", Object::Reference(ap_stream_id));
        item.dict.set("AP", Object::Dictionary(ap_dict));

        let annot_id = doc.add_object(Object::Dictionary(item.dict));
        let mut created_ids = vec![annot_id];

        for reply in &item.replies {
            let mut rd = Dictionary::new();
            rd.set("Type", Object::Name(b"Annot".to_vec()));
            rd.set("Subtype", Object::Name(b"Text".to_vec()));
            rd.set("P", Object::Reference(item.page_id));
            rd.set("IRT", Object::Reference(annot_id));
            rd.set("RT", Object::Name(b"R".to_vec()));
            rd.set(
                "NM",
                encode_pdf_unicode(&format!("minpdf-reply-{}", reply.id)),
            );
            rd.set(
                "Rect",
                Object::Array(vec![
                    Object::Real(item.rect_pdf[0] as f32),
                    Object::Real(item.rect_pdf[1] as f32),
                    Object::Real(item.rect_pdf[2] as f32),
                    Object::Real(item.rect_pdf[3] as f32),
                ]),
            );
            rd.set("Contents", encode_pdf_unicode(&reply.text));
            if !reply.author.is_empty() {
                rd.set("T", encode_pdf_unicode(&reply.author));
            }
            if !reply.created_at.is_empty() {
                rd.set("M", encode_pdf_unicode(&reply.created_at));
            }
            created_ids.push(doc.add_object(Object::Dictionary(rd)));
        }

        let existing_annots = doc
            .get_object(item.page_id)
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
        if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(item.page_id) {
            pdict.set("Annots", Object::Array(annots_arr));
        }
    }

    Ok(())
}

fn ensure_acroform_default_font(doc: &mut Document, font_id: ObjectId) {
    let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) else {
        return;
    };
    let af_obj = doc
        .get_object(root_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|c| c.get(b"AcroForm").ok().cloned());

    let mut af_dict = match af_obj {
        Some(Object::Dictionary(d)) => d,
        Some(Object::Reference(id)) => doc
            .get_object(id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .cloned()
            .unwrap_or_default(),
        _ => {
            let mut d = Dictionary::new();
            d.set("Fields", Object::Array(vec![]));
            d
        }
    };

    let mut dr = af_dict
        .get(b"DR")
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    let mut fonts = dr
        .get(b"Font")
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    fonts.set("F1", Object::Reference(font_id));
    dr.set("Font", Object::Dictionary(fonts));
    af_dict.set("DR", Object::Dictionary(dr));

    if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(root_id) {
        cat.set("AcroForm", Object::Dictionary(af_dict));
    }
}

fn read_dict_string(doc: &Document, dict: &Dictionary, key: &[u8]) -> String {
    dict.get(key)
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| match o {
            Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
            _ => None,
        })
        .unwrap_or_default()
}

/// Reads all interactive PDF `/Annots` (including multi-stroke `/InkList`, arrow direction `/LE`,
/// indirect entries, and nested `/IRT` Sticky Note replies) into normalized visual coordinates.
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
        let Some(annots_arr) = deref(&doc, annots_obj).and_then(|o| o.as_array().ok()) else {
            continue;
        };

        let mut obj_to_index: HashMap<u32, usize> = HashMap::new();
        let mut reply_parent_map: HashMap<u32, u32> = HashMap::new();
        let mut pending_replies: Vec<(u32, AnnotationReplyDto)> = Vec::new();

        for item in annots_arr {
            let (obj_num_opt, dict) = match item {
                Object::Reference(oid) => {
                    match doc.get_object(*oid).ok().and_then(|o| o.as_dict().ok()) {
                        Some(d) => (Some(oid.0), d),
                        None => continue,
                    }
                }
                Object::Dictionary(d) => (None, d),
                _ => continue,
            };

            let subtype = dict
                .get(b"Subtype")
                .ok()
                .and_then(|o| deref(&doc, o))
                .and_then(|o| o.as_name_str().ok())
                .unwrap_or("");
            if matches!(
                subtype,
                "Link" | "Widget" | "Popup" | "TrapNet" | "PrinterMark" | ""
            ) {
                continue;
            }

            let text = read_dict_string(&doc, dict, b"Contents");
            let author = read_dict_string(&doc, dict, b"T");
            let created_at = read_dict_string(&doc, dict, b"M");
            let nm = read_dict_string(&doc, dict, b"NM");

            // Check if this is an `/IRT` reply annotation (ONLY when /RT is omitted or /R — NOT /Group!)
            let rt_name = dict
                .get(b"RT")
                .ok()
                .and_then(|o| deref(&doc, o))
                .and_then(|o| o.as_name_str().ok())
                .unwrap_or("R");
            if rt_name == "R" {
                if let Ok(Object::Reference((parent_num, _))) = dict.get(b"IRT") {
                    if let Some(self_num) = obj_num_opt {
                        reply_parent_map.insert(self_num, *parent_num);
                    }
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
            }

            let subject = read_dict_string(&doc, dict, b"Subj");

            let color_hex = dict
                .get(b"C")
                .ok()
                .and_then(|o| deref(&doc, o))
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
                .and_then(|o| deref(&doc, o))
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
                .and_then(|o| deref(&doc, o))
                .and_then(obj_f64)
                .map(|v| finite_clamp(v, 0.05, 1.0, 0.85))
                .unwrap_or(0.85);

            let bs_dict = dict
                .get(b"BS")
                .ok()
                .and_then(|o| deref(&doc, o))
                .and_then(|o| o.as_dict().ok());
            let stroke_width = bs_dict
                .and_then(|bs| bs.get(b"W").ok())
                .and_then(|o| deref(&doc, o))
                .and_then(obj_f64)
                .unwrap_or(2.2);
            let dashed = bs_dict
                .and_then(|bs| bs.get(b"S").ok())
                .and_then(|o| deref(&doc, o))
                .and_then(|o| o.as_name_str().ok())
                == Some("D");

            let rect_visual = read_box_from_dict(&doc, dict, b"Rect")
                .map(|pr| pdf_rect_to_visual_rect(pr, page_box, page_rot));

            let mut quad_rects: Vec<[f64; 4]> = Vec::new();
            let mut points: Vec<[f64; 2]> = Vec::new();
            let mut ink_strokes: Vec<Vec<[f64; 2]>> = Vec::new();

            let kind = match subtype {
                "Highlight" | "Underline" | "StrikeOut" | "Squiggly" => {
                    if let Some(Object::Array(qarr)) =
                        dict.get(b"QuadPoints").ok().and_then(|o| deref(&doc, o))
                    {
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
                    if let Some(Object::Array(ink_list)) =
                        dict.get(b"InkList").ok().and_then(|o| deref(&doc, o))
                    {
                        for stroke_obj in ink_list {
                            if let Some(Object::Array(stroke_arr)) = deref(&doc, stroke_obj) {
                                let mut stroke_pts = Vec::with_capacity(stroke_arr.len() / 2);
                                for pair in stroke_arr.as_chunks::<2>().0 {
                                    if let (Some(px), Some(py)) =
                                        (obj_f64(&pair[0]), obj_f64(&pair[1]))
                                    {
                                        let (vx, vy) =
                                            pdf_to_visual_point(px, py, page_box, page_rot);
                                        stroke_pts.push([vx, vy]);
                                    }
                                }
                                if !stroke_pts.is_empty() {
                                    if points.is_empty() {
                                        points = stroke_pts.clone();
                                    }
                                    ink_strokes.push(stroke_pts);
                                }
                            }
                        }
                    }
                    "ink".to_string()
                }
                "Square" => "rect".to_string(),
                "Circle" => "ellipse".to_string(),
                "Line" => {
                    if let Some(Object::Array(larr)) =
                        dict.get(b"L").ok().and_then(|o| deref(&doc, o))
                    {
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
                    let le_arr = dict
                        .get(b"LE")
                        .ok()
                        .and_then(|o| deref(&doc, o))
                        .and_then(|o| o.as_array().ok());
                    let start_arrow = le_arr
                        .and_then(|a| a.first())
                        .and_then(|x| x.as_name_str().ok())
                        .is_some_and(|s| s.contains("Arrow"));
                    let end_arrow = le_arr
                        .and_then(|a| a.get(1))
                        .and_then(|x| x.as_name_str().ok())
                        .is_some_and(|s| s.contains("Arrow"));
                    if start_arrow && !end_arrow && points.len() == 2 {
                        points.reverse();
                    }
                    if start_arrow || end_arrow {
                        "arrow".to_string()
                    } else {
                        "line".to_string()
                    }
                }
                "PolyLine" | "Polygon" => {
                    if let Some(Object::Array(varr)) =
                        dict.get(b"Vertices").ok().and_then(|o| deref(&doc, o))
                    {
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
                format!(
                    "native-{page_num}-{}",
                    obj_num_opt.unwrap_or(results.len() as u32)
                )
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
                ink_strokes,
                color_hex,
                fill_color_hex,
                opacity,
                stroke_width,
                dashed,
                text,
                author,
                subject,
                created_at,
                replies: Vec::new(),
                native_obj_num: obj_num_opt,
            });
        }

        // Resolve nested reply-to-reply chains up to their root parent annotation
        for (parent_num, reply) in pending_replies {
            let mut root = parent_num;
            let mut hops = 0;
            while !obj_to_index.contains_key(&root) && hops < 16 {
                if let Some(&up) = reply_parent_map.get(&root) {
                    root = up;
                    hops += 1;
                } else {
                    break;
                }
            }
            if let Some(&idx) = obj_to_index.get(&root) {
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
    fn test_interactive_annots_roundtrip_with_replies_multistroke_ink_and_deletion() {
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
                ink_strokes: vec![],
                color_hex: "#FACC15".into(),
                fill_color_hex: None,
                opacity: 0.4,
                stroke_width: 2.0,
                dashed: false,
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
                ink_strokes: vec![],
                color_hex: "#22D3EE".into(),
                fill_color_hex: None,
                opacity: 1.0,
                stroke_width: 2.0,
                dashed: false,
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
            InteractiveAnnotationDto {
                id: "ink-multi".into(),
                page_number: 1,
                kind: "ink".into(),
                rect: None,
                quad_rects: vec![],
                points: vec![],
                ink_strokes: vec![vec![[0.1, 0.5], [0.2, 0.55]], vec![[0.3, 0.5], [0.4, 0.6]]],
                color_hex: "#EF4444".into(),
                fill_color_hex: None,
                opacity: 0.9,
                stroke_width: 3.0,
                dashed: true,
                text: String::new(),
                author: String::new(),
                subject: String::new(),
                created_at: String::new(),
                replies: vec![],
                native_obj_num: None,
            },
            InteractiveAnnotationDto {
                id: "stamp-vn".into(),
                page_number: 1,
                kind: "stamp".into(),
                rect: Some([0.6, 0.7, 0.25, 0.06]),
                quad_rects: vec![],
                points: vec![],
                ink_strokes: vec![],
                color_hex: "#10B981".into(),
                fill_color_hex: None,
                opacity: 0.95,
                stroke_width: 2.0,
                dashed: false,
                text: "ĐÃ PHÊ DUYỆT".into(),
                author: String::new(),
                subject: String::new(),
                created_at: String::new(),
                replies: vec![],
                native_obj_num: None,
            },
        ];

        apply_interactive_annotations_to_doc(&mut doc, &page_ids, &annots, &[]).unwrap();
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();

        let read_back = read_interactive_annotations_internal(&out, None).unwrap();
        assert_eq!(read_back.len(), 4);
        assert_eq!(read_back[0].kind, "highlight");
        assert_eq!(read_back[0].text, "Điều khoản quan trọng");
        assert_eq!(read_back[1].kind, "note");
        assert_eq!(read_back[1].replies.len(), 1);
        assert_eq!(read_back[1].replies[0].text, "Đã xác nhận đạt chuẩn");
        assert_eq!(read_back[2].kind, "ink");
        assert_eq!(
            read_back[2].ink_strokes.len(),
            2,
            "Both strokes of InkList must roundtrip!"
        );
        assert!(read_back[2].dashed);
        assert_eq!(read_back[3].kind, "stamp");
        assert_eq!(read_back[3].text, "ĐÃ PHÊ DUYỆT");

        // Delete the note via native_obj_num and verify both note + reply are gone
        let note_oid = read_back[1].native_obj_num.unwrap();
        let mut doc2 = Document::load_mem(&out).unwrap();
        let p2: Vec<ObjectId> = doc2.get_pages().values().copied().collect();
        apply_interactive_annotations_to_doc(&mut doc2, &p2, &[], &[note_oid]).unwrap();
        let mut out2 = Vec::new();
        doc2.save_to(&mut out2).unwrap();
        let read_back2 = read_interactive_annotations_internal(&out2, None).unwrap();
        assert_eq!(read_back2.len(), 3);
    }
}
