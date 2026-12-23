use crate::annotations::{normalize_box, visual_rect_to_pdf_rect};
use crate::crypto::{load_pdf_decrypted, reencrypt_if_needed};
use crate::overlay::{EmbeddedUnicodeFont, FONT_SANS_REGULAR};
use crate::pdf_utils::{
    deref, obj_f64, protect_metadata_streams_from_compression, resolve_page_box_and_rot,
};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as FmtWrite;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AcroFieldKind {
    Text,
    Checkbox,
    Radio,
    Choice,
    Signature,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcroFormFieldDto {
    pub obj_num: u32,
    pub name: String,
    pub kind: AcroFieldKind,
    pub page_number: u32,
    /// Visual normalized rect [x, y, w, h] in 0..1 (top-left origin)
    pub rect_norm: [f64; 4],
    pub value: String,
    pub checked: bool,
    pub options: Vec<String>,
    pub read_only: bool,
    pub required: bool,
    pub multiline: bool,
    /// On-state appearance name for checkbox/radio (usually "Yes")
    pub on_state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcroFormFillValue {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub checked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAcroFormFieldDto {
    pub name: String,
    pub kind: AcroFieldKind,
    pub page_number: u32,
    pub rect_norm: [f64; 4],
    #[serde(default)]
    pub default_value: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub multiline: bool,
}

fn decode_pdf_text(obj: &Object) -> String {
    match obj {
        Object::String(bytes, _) => {
            if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
                let u16s: Vec<u16> = bytes[2..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_be_bytes(*c))
                    .collect();
                String::from_utf16_lossy(&u16s)
            } else {
                String::from_utf8_lossy(bytes).to_string()
            }
        }
        Object::Name(bytes) => String::from_utf8_lossy(bytes).to_string(),
        _ => String::new(),
    }
}

fn encode_utf16be_pdf_string(s: &str) -> Object {
    let mut out = Vec::with_capacity(2 + s.len() * 2);
    out.push(0xFE);
    out.push(0xFF);
    for u in s.encode_utf16() {
        out.extend_from_slice(&u.to_be_bytes());
    }
    Object::String(out, StringFormat::Hexadecimal)
}

fn pdf_rect_to_visual_norm(doc: &Document, page_id: ObjectId, r: [f64; 4]) -> [f64; 4] {
    let ([bx0, by0, bx1, by1], rot) = resolve_page_box_and_rot(doc, page_id);
    let bw = (bx1 - bx0).max(1.0);
    let bh = (by1 - by0).max(1.0);
    let [rx0, ry0, rx1, ry1] = normalize_box(r);
    let nx0 = ((rx0 - bx0) / bw).clamp(0.0, 1.0);
    let ny0 = ((ry0 - by0) / bh).clamp(0.0, 1.0);
    let nx1 = ((rx1 - bx0) / bw).clamp(0.0, 1.0);
    let ny1 = ((ry1 - by0) / bh).clamp(0.0, 1.0);

    let (vx0, vy0, vx1, vy1) = match rot {
        90 => (1.0 - ny1, nx0, 1.0 - ny0, nx1),
        180 => (1.0 - nx1, ny0, 1.0 - nx0, ny1),
        270 => (ny0, 1.0 - nx1, ny1, 1.0 - nx0),
        _ => (nx0, 1.0 - ny1, nx1, 1.0 - ny0),
    };
    [
        vx0.clamp(0.0, 1.0),
        vy0.clamp(0.0, 1.0),
        (vx1 - vx0).abs().clamp(0.005, 1.0),
        (vy1 - vy0).abs().clamp(0.005, 1.0),
    ]
}

fn build_widget_to_page_map(doc: &Document) -> HashMap<ObjectId, (u32, ObjectId)> {
    let mut map = HashMap::new();
    for (page_num, page_id) in doc.get_pages() {
        let Some(annots) = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Annots").ok())
            .and_then(|o| deref(doc, o))
            .and_then(|o| o.as_array().ok())
        else {
            continue;
        };
        for item in annots {
            if let Ok(aid) = item.as_reference() {
                map.insert(aid, (page_num, page_id));
            }
        }
    }
    map
}

fn detect_on_state(doc: &Document, dict: &Dictionary) -> String {
    if let Some(n_dict) = dict
        .get(b"AP")
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_dict().ok())
        .and_then(|ap| ap.get(b"N").ok())
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_dict().ok())
    {
        for (k, _) in n_dict.iter() {
            if k != b"Off" {
                return String::from_utf8_lossy(k).to_string();
            }
        }
    }
    "Yes".to_string()
}

#[allow(clippy::too_many_arguments)]
fn collect_acroform_fields_rec(
    doc: &Document,
    field_id: ObjectId,
    parent_name: &str,
    inherited_ft: Option<&[u8]>,
    inherited_ff: i64,
    inherited_v: Option<&Object>,
    widget_pages: &HashMap<ObjectId, (u32, ObjectId)>,
    visited: &mut HashSet<ObjectId>,
    out: &mut Vec<AcroFormFieldDto>,
) {
    if !visited.insert(field_id) {
        return;
    }
    let Ok(Object::Dictionary(dict)) = doc.get_object(field_id) else {
        return;
    };

    let local_t = dict.get(b"T").ok().map(decode_pdf_text).unwrap_or_default();
    let full_name = if parent_name.is_empty() {
        local_t
    } else if local_t.is_empty() {
        parent_name.to_string()
    } else {
        format!("{parent_name}.{local_t}")
    };

    let ft = dict
        .get(b"FT")
        .ok()
        .and_then(|o| o.as_name().ok())
        .or(inherited_ft);
    let ff = dict
        .get(b"Ff")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(inherited_ff);
    let v_obj = dict.get(b"V").ok().or(inherited_v);

    if let Ok(Object::Array(kids)) = dict.get(b"Kids") {
        let mut recursed = false;
        for kid in kids {
            if let Ok(kid_id) = kid.as_reference() {
                recursed = true;
                collect_acroform_fields_rec(
                    doc,
                    kid_id,
                    &full_name,
                    ft,
                    ff,
                    v_obj,
                    widget_pages,
                    visited,
                    out,
                );
            }
        }
        if recursed && !dict.has(b"Rect") {
            return;
        }
    }

    let Some(ft_bytes) = ft else {
        return;
    };
    let kind = match ft_bytes {
        b"Tx" => AcroFieldKind::Text,
        b"Btn" => {
            if (ff & (1 << 15)) != 0 {
                AcroFieldKind::Radio
            } else {
                AcroFieldKind::Checkbox
            }
        }
        b"Ch" => AcroFieldKind::Choice,
        b"Sig" => AcroFieldKind::Signature,
        _ => return,
    };

    let (page_number, page_id) = widget_pages
        .get(&field_id)
        .copied()
        .or_else(|| {
            dict.get(b"P")
                .ok()
                .and_then(|o| o.as_reference().ok())
                .and_then(|pid| doc.get_pages().into_iter().find(|(_, id)| *id == pid))
        })
        .unwrap_or_else(|| doc.get_pages().into_iter().next().unwrap_or((1, (0, 0))));

    let rect_norm = dict
        .get(b"Rect")
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_array().ok())
        .filter(|a| a.len() >= 4)
        .map(|a| {
            let r = [
                obj_f64(&a[0]).unwrap_or(0.0),
                obj_f64(&a[1]).unwrap_or(0.0),
                obj_f64(&a[2]).unwrap_or(100.0),
                obj_f64(&a[3]).unwrap_or(20.0),
            ];
            if page_id.0 != 0 {
                pdf_rect_to_visual_norm(doc, page_id, r)
            } else {
                [0.1, 0.1, 0.25, 0.04]
            }
        })
        .unwrap_or([0.1, 0.1, 0.25, 0.04]);

    let on_state = detect_on_state(doc, dict);
    let value = v_obj.map(decode_pdf_text).unwrap_or_default();
    let as_state = dict
        .get(b"AS")
        .ok()
        .map(decode_pdf_text)
        .unwrap_or_default();
    let checked = matches!(kind, AcroFieldKind::Checkbox | AcroFieldKind::Radio)
        && ((!as_state.is_empty() && as_state != "Off") || (!value.is_empty() && value != "Off"));

    let mut options = Vec::new();
    if let Ok(Object::Array(opts)) = dict.get(b"Opt") {
        for opt in opts {
            match opt {
                Object::Array(pair) if !pair.is_empty() => {
                    let s = decode_pdf_text(pair.last().unwrap_or(&pair[0]));
                    if !s.is_empty() {
                        options.push(s);
                    }
                }
                other => {
                    let s = decode_pdf_text(other);
                    if !s.is_empty() {
                        options.push(s);
                    }
                }
            }
        }
    }

    out.push(AcroFormFieldDto {
        obj_num: field_id.0,
        name: if full_name.is_empty() {
            format!("Field_{}", field_id.0)
        } else {
            full_name
        },
        kind,
        page_number,
        rect_norm,
        value,
        checked,
        options,
        read_only: (ff & 1) != 0,
        required: (ff & 2) != 0,
        multiline: (ff & (1 << 12)) != 0,
        on_state,
    });
}

/// Reads all interactive AcroForm fields from `/Catalog /AcroForm /Fields`.
pub fn read_acroform_fields(
    pdf_bytes: &[u8],
    password: Option<&str>,
) -> Result<Vec<AcroFormFieldDto>, String> {
    let (doc, _) = load_pdf_decrypted(pdf_bytes, password)?;
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(|_| "Missing PDF Catalog".to_string())?;
    let Some(acro_dict) = doc
        .get_object(catalog_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|o| deref(&doc, o))
        .and_then(|o| o.as_dict().ok())
    else {
        return Ok(Vec::new());
    };
    let Some(fields) = acro_dict
        .get(b"Fields")
        .ok()
        .and_then(|o| deref(&doc, o))
        .and_then(|o| o.as_array().ok())
    else {
        return Ok(Vec::new());
    };

    let widget_pages = build_widget_to_page_map(&doc);
    let mut out = Vec::new();
    let mut visited = HashSet::new();
    for f in fields {
        if let Ok(fid) = f.as_reference() {
            collect_acroform_fields_rec(
                &doc,
                fid,
                "",
                None,
                0,
                None,
                &widget_pages,
                &mut visited,
                &mut out,
            );
        }
    }
    Ok(out)
}

fn build_field_appearance_stream(
    doc: &mut Document,
    font: &mut EmbeddedUnicodeFont,
    font_id: ObjectId,
    kind: &AcroFieldKind,
    rect_pdf: [f64; 4],
    value: &str,
    checked: bool,
) -> ObjectId {
    let [x0, y0, x1, y1] = normalize_box(rect_pdf);
    let w = (x1 - x0).max(8.0);
    let h = (y1 - y0).max(8.0);

    let mut ops = String::new();
    let _ = writeln!(
        ops,
        "q 0.98 0.99 1.0 rg 0.55 0.62 0.72 RG 0.8 w 0.4 0.4 {:.2} {:.2} re B",
        (w - 0.8).max(1.0),
        (h - 0.8).max(1.0)
    );
    match kind {
        AcroFieldKind::Checkbox | AcroFieldKind::Radio => {
            if checked {
                let _ = writeln!(
                    ops,
                    "0.05 0.42 0.78 RG 1.8 w 1 J 1 j {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l S",
                    w * 0.20,
                    h * 0.50,
                    w * 0.42,
                    h * 0.24,
                    w * 0.82,
                    h * 0.76
                );
            }
        }
        AcroFieldKind::Text | AcroFieldKind::Choice | AcroFieldKind::Signature => {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                let fs = (h * 0.58).clamp(8.5, 13.5);
                let (hex, _) = font.encode_hex_and_measure(trimmed, fs);
                let ty = ((h - fs) * 0.5 + fs * 0.14).max(2.0);
                let _ = writeln!(
                    ops,
                    "BT /MinFormF {fs:.2} Tf 0.08 0.11 0.18 rg 4.0 {ty:.2} Td {hex} Tj ET"
                );
            }
        }
    }
    ops.push_str("Q\n");

    let mut fonts = Dictionary::new();
    fonts.set("MinFormF", Object::Reference(font_id));
    let mut res = Dictionary::new();
    res.set("Font", Object::Dictionary(fonts));

    let mut ap_dict = Dictionary::new();
    ap_dict.set("Type", Object::Name(b"XObject".to_vec()));
    ap_dict.set("Subtype", Object::Name(b"Form".to_vec()));
    ap_dict.set(
        "BBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(w as f32),
            Object::Real(h as f32),
        ]),
    );
    ap_dict.set("Resources", Object::Dictionary(res));
    doc.add_object(Stream::new(ap_dict, ops.into_bytes()))
}

/// Fills AcroForm fields by name, regenerates Vietnamese-capable `/AP /N` appearance streams,
/// and optionally flattens the form permanently onto the PDF pages.
pub fn fill_acroform_fields(
    pdf_bytes: &[u8],
    password: Option<&str>,
    updates: &[AcroFormFillValue],
    flatten: bool,
) -> Result<Vec<u8>, String> {
    let existing = read_acroform_fields(pdf_bytes, password)?;
    let (mut doc, enc_ctx) = load_pdf_decrypted(pdf_bytes, password)?;
    let update_map: HashMap<&str, &AcroFormFillValue> =
        updates.iter().map(|u| (u.name.as_str(), u)).collect();

    let mut font = EmbeddedUnicodeFont::new(FONT_SANS_REGULAR, "MinPDFFormSans");
    let placeholder_font_id = doc.new_object_id();

    let mut flatten_ops_by_page: HashMap<u32, Vec<(ObjectId, [f64; 4])>> = HashMap::new();
    let mut flattened_widget_ids: HashSet<ObjectId> = HashSet::new();

    for field in &existing {
        let fid = (field.obj_num, 0);
        let (new_val, new_checked) = if let Some(u) = update_map.get(field.name.as_str()) {
            (u.value.clone(), u.checked)
        } else {
            (field.value.clone(), field.checked)
        };

        let rect_pdf = doc
            .get_object(fid)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Rect").ok())
            .and_then(|o| deref(&doc, o))
            .and_then(|o| o.as_array().ok())
            .filter(|a| a.len() >= 4)
            .map(|a| {
                [
                    obj_f64(&a[0]).unwrap_or(0.0),
                    obj_f64(&a[1]).unwrap_or(0.0),
                    obj_f64(&a[2]).unwrap_or(100.0),
                    obj_f64(&a[3]).unwrap_or(20.0),
                ]
            })
            .unwrap_or([36.0, 36.0, 180.0, 58.0]);

        let ap_stream_id = build_field_appearance_stream(
            &mut doc,
            &mut font,
            placeholder_font_id,
            &field.kind,
            rect_pdf,
            &new_val,
            new_checked,
        );

        if flatten {
            flatten_ops_by_page
                .entry(field.page_number)
                .or_default()
                .push((ap_stream_id, normalize_box(rect_pdf)));
            flattened_widget_ids.insert(fid);
        } else if let Ok(Object::Dictionary(ref mut d)) = doc.get_object_mut(fid) {
            match field.kind {
                AcroFieldKind::Checkbox | AcroFieldKind::Radio => {
                    let state = if new_checked {
                        field.on_state.as_bytes().to_vec()
                    } else {
                        b"Off".to_vec()
                    };
                    d.set("V", Object::Name(state.clone()));
                    d.set("AS", Object::Name(state.clone()));
                    let mut n_dict = Dictionary::new();
                    n_dict.set(state, Object::Reference(ap_stream_id));
                    let mut ap = Dictionary::new();
                    ap.set("N", Object::Dictionary(n_dict));
                    d.set("AP", Object::Dictionary(ap));
                }
                _ => {
                    d.set("V", encode_utf16be_pdf_string(&new_val));
                    let mut ap = Dictionary::new();
                    ap.set("N", Object::Reference(ap_stream_id));
                    d.set("AP", Object::Dictionary(ap));
                }
            }
        }
    }

    // Write the real font object and overwrite placeholder_font_id with it so all AP streams resolve!
    if !font.used_glyphs.is_empty() {
        let real_font_id = font.write_to_doc(&mut doc);
        if let Some(real_font_obj) = doc.objects.remove(&real_font_id) {
            doc.objects.insert(placeholder_font_id, real_font_obj);
        }
    } else {
        let mut fallback = Dictionary::new();
        fallback.set("Type", Object::Name(b"Font".to_vec()));
        fallback.set("Subtype", Object::Name(b"Type1".to_vec()));
        fallback.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
        doc.objects
            .insert(placeholder_font_id, Object::Dictionary(fallback));
    }

    if flatten {
        let pages = doc.get_pages();
        for (page_num, forms) in flatten_ops_by_page {
            let Some(&page_id) = pages.get(&page_num) else {
                continue;
            };
            let mut ops = String::from("\nq\n");
            let mut res_dict = doc
                .get_object(page_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|p| p.get(b"Resources").ok())
                .and_then(|r| deref(&doc, r))
                .and_then(|o| o.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            let mut xobjs = res_dict
                .get(b"XObject")
                .ok()
                .and_then(|o| deref(&doc, o))
                .and_then(|o| o.as_dict().ok())
                .cloned()
                .unwrap_or_default();

            for (i, (ap_id, [x0, y0, _, _])) in forms.into_iter().enumerate() {
                let xname = format!("MinFlatF{i}");
                xobjs.set(xname.as_bytes(), Object::Reference(ap_id));
                let _ = writeln!(ops, "q 1 0 0 1 {x0:.2} {y0:.2} cm /{xname} Do Q");
            }
            ops.push_str("Q\n");
            res_dict.set("XObject", Object::Dictionary(xobjs));
            let flat_stream_id = doc.add_object(Stream::new(Dictionary::new(), ops.into_bytes()));

            let existing_contents = doc
                .get_object(page_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get(b"Contents").ok().cloned());
            let mut new_contents = Vec::new();
            match existing_contents {
                Some(Object::Reference(cid)) => {
                    if let Ok(Object::Array(arr)) = doc.get_object(cid) {
                        new_contents.extend(arr.clone());
                    } else {
                        new_contents.push(Object::Reference(cid));
                    }
                }
                Some(Object::Array(arr)) => new_contents.extend(arr),
                _ => {}
            }
            new_contents.push(Object::Reference(flat_stream_id));

            if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(page_id) {
                pdict.set("Resources", Object::Dictionary(res_dict));
                pdict.set("Contents", Object::Array(new_contents));
                if let Ok(Object::Array(annots)) = pdict.get_mut(b"Annots") {
                    annots.retain(|a| {
                        a.as_reference()
                            .map(|id| !flattened_widget_ids.contains(&id))
                            .unwrap_or(true)
                    });
                }
            }
        }
        // Remove AcroForm from catalog since all widgets are flattened
        if let Ok(cat_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
            if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(cat_id) {
                cat.remove(b"AcroForm");
            }
        }
    } else if let Ok(cat_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
        let acro_ref = doc
            .get_object(cat_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|c| c.get(b"AcroForm").ok())
            .and_then(|o| o.as_reference().ok());
        if let Some(aid) = acro_ref {
            if let Ok(Object::Dictionary(ref mut acro)) = doc.get_object_mut(aid) {
                acro.set("NeedAppearances", Object::Boolean(false));
            }
        }
    }

    protect_metadata_streams_from_compression(&mut doc);
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed saving AcroForm PDF: {e}"))?;
    Ok(out)
}

/// Form Field Designer: adds a real interactive ISO 32000 `/Widget` field onto `new_field.page_number`.
pub fn add_acroform_field(
    pdf_bytes: &[u8],
    password: Option<&str>,
    new_field: &NewAcroFormFieldDto,
) -> Result<Vec<u8>, String> {
    let clean_name = new_field.name.trim();
    if clean_name.is_empty() {
        return Err("Form field name cannot be empty".into());
    }
    let (mut doc, enc_ctx) = load_pdf_decrypted(pdf_bytes, password)?;
    let pages = doc.get_pages();
    let &page_id = pages
        .get(&new_field.page_number)
        .ok_or_else(|| format!("Page {} out of range", new_field.page_number))?;

    let (page_box, rot) = resolve_page_box_and_rot(&doc, page_id);
    let pdf_rect = visual_rect_to_pdf_rect(new_field.rect_norm, page_box, rot);

    let mut font = EmbeddedUnicodeFont::new(FONT_SANS_REGULAR, "MinPDFFormSans");
    let placeholder_font_id = doc.new_object_id();
    let ap_stream_id = build_field_appearance_stream(
        &mut doc,
        &mut font,
        placeholder_font_id,
        &new_field.kind,
        pdf_rect,
        &new_field.default_value,
        false,
    );
    if !font.used_glyphs.is_empty() {
        let real_id = font.write_to_doc(&mut doc);
        if let Some(obj) = doc.objects.remove(&real_id) {
            doc.objects.insert(placeholder_font_id, obj);
        }
    } else {
        let mut fallback = Dictionary::new();
        fallback.set("Type", Object::Name(b"Font".to_vec()));
        fallback.set("Subtype", Object::Name(b"Type1".to_vec()));
        fallback.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
        doc.objects
            .insert(placeholder_font_id, Object::Dictionary(fallback));
    }

    let mut widget = Dictionary::new();
    widget.set("Type", Object::Name(b"Annot".to_vec()));
    widget.set("Subtype", Object::Name(b"Widget".to_vec()));
    widget.set("T", encode_utf16be_pdf_string(clean_name));
    widget.set("P", Object::Reference(page_id));
    widget.set("F", Object::Integer(4)); // Print flag
    widget.set(
        "Rect",
        Object::Array(vec![
            Object::Real(pdf_rect[0] as f32),
            Object::Real(pdf_rect[1] as f32),
            Object::Real(pdf_rect[2] as f32),
            Object::Real(pdf_rect[3] as f32),
        ]),
    );

    match new_field.kind {
        AcroFieldKind::Text => {
            widget.set("FT", Object::Name(b"Tx".to_vec()));
            if new_field.multiline {
                widget.set("Ff", Object::Integer(1 << 12));
            }
            widget.set("V", encode_utf16be_pdf_string(&new_field.default_value));
            widget.set(
                "DA",
                Object::String(b"/Helv 11 Tf 0 g".to_vec(), StringFormat::Literal),
            );
            let mut ap = Dictionary::new();
            ap.set("N", Object::Reference(ap_stream_id));
            widget.set("AP", Object::Dictionary(ap));
        }
        AcroFieldKind::Checkbox | AcroFieldKind::Radio => {
            widget.set("FT", Object::Name(b"Btn".to_vec()));
            if new_field.kind == AcroFieldKind::Radio {
                widget.set("Ff", Object::Integer(1 << 15));
            }
            widget.set("V", Object::Name(b"Off".to_vec()));
            widget.set("AS", Object::Name(b"Off".to_vec()));
            let mut n_dict = Dictionary::new();
            n_dict.set("Yes", Object::Reference(ap_stream_id));
            n_dict.set("Off", Object::Reference(ap_stream_id));
            let mut ap = Dictionary::new();
            ap.set("N", Object::Dictionary(n_dict));
            widget.set("AP", Object::Dictionary(ap));
        }
        AcroFieldKind::Choice => {
            widget.set("FT", Object::Name(b"Ch".to_vec()));
            widget.set("Ff", Object::Integer(1 << 17)); // Combo box
            let opts: Vec<Object> = new_field
                .options
                .iter()
                .map(|o| encode_utf16be_pdf_string(o))
                .collect();
            widget.set("Opt", Object::Array(opts));
            widget.set("V", encode_utf16be_pdf_string(&new_field.default_value));
            widget.set(
                "DA",
                Object::String(b"/Helv 11 Tf 0 g".to_vec(), StringFormat::Literal),
            );
            let mut ap = Dictionary::new();
            ap.set("N", Object::Reference(ap_stream_id));
            widget.set("AP", Object::Dictionary(ap));
        }
        AcroFieldKind::Signature => {
            widget.set("FT", Object::Name(b"Sig".to_vec()));
            let mut ap = Dictionary::new();
            ap.set("N", Object::Reference(ap_stream_id));
            widget.set("AP", Object::Dictionary(ap));
        }
    }

    let widget_id = doc.add_object(Object::Dictionary(widget));

    // Attach to Page /Annots
    let mut annots = doc
        .get_object(page_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|d| d.get(b"Annots").ok())
        .and_then(|o| deref(&doc, o))
        .and_then(|o| o.as_array().ok())
        .cloned()
        .unwrap_or_default();
    annots.push(Object::Reference(widget_id));
    if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(page_id) {
        pdict.set("Annots", Object::Array(annots));
    }

    // Attach to Catalog /AcroForm /Fields
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(|_| "Missing PDF Catalog".to_string())?;
    let mut acro = doc
        .get_object(catalog_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|o| deref(&doc, o))
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    let mut fields = acro
        .get(b"Fields")
        .ok()
        .and_then(|o| deref(&doc, o))
        .and_then(|o| o.as_array().ok())
        .cloned()
        .unwrap_or_default();
    fields.push(Object::Reference(widget_id));
    acro.set("Fields", Object::Array(fields));
    acro.set("NeedAppearances", Object::Boolean(false));
    let acro_id = doc.add_object(Object::Dictionary(acro));
    if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(catalog_id) {
        cat.set("AcroForm", Object::Reference(acro_id));
    }

    protect_metadata_streams_from_compression(&mut doc);
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed saving designed AcroForm PDF: {e}"))?;
    Ok(out)
}

/// Serializes form fields to clean key-value JSON for external import/export.
pub fn export_acroform_json(fields: &[AcroFormFieldDto]) -> Result<String, String> {
    let payload: Vec<AcroFormFillValue> = fields
        .iter()
        .map(|f| AcroFormFillValue {
            name: f.name.clone(),
            value: f.value.clone(),
            checked: f.checked,
        })
        .collect();
    serde_json::to_string_pretty(&payload).map_err(|e| format!("JSON serialize error: {e}"))
}

/// Parses imported JSON form data back into `AcroFormFillValue` entries.
pub fn parse_acroform_json(json: &str) -> Result<Vec<AcroFormFillValue>, String> {
    serde_json::from_str(json).map_err(|e| format!("Invalid AcroForm JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample_pdf::generate_interactive_sample_pdf;

    #[test]
    fn acroform_design_read_fill_json_and_flatten_roundtrip() {
        let sample = generate_interactive_sample_pdf().unwrap();

        // 1. Design a Text field + Checkbox + Dropdown
        let pdf1 = add_acroform_field(
            &sample,
            None,
            &NewAcroFormFieldDto {
                name: "HoTen".into(),
                kind: AcroFieldKind::Text,
                page_number: 1,
                rect_norm: [0.12, 0.25, 0.40, 0.05],
                default_value: String::new(),
                options: vec![],
                multiline: false,
            },
        )
        .expect("add text field");

        let pdf2 = add_acroform_field(
            &pdf1,
            None,
            &NewAcroFormFieldDto {
                name: "DongYDieuKhoan".into(),
                kind: AcroFieldKind::Checkbox,
                page_number: 1,
                rect_norm: [0.12, 0.34, 0.04, 0.04],
                default_value: String::new(),
                options: vec![],
                multiline: false,
            },
        )
        .expect("add checkbox");

        let pdf3 = add_acroform_field(
            &pdf2,
            None,
            &NewAcroFormFieldDto {
                name: "ThanhPho".into(),
                kind: AcroFieldKind::Choice,
                page_number: 1,
                rect_norm: [0.12, 0.42, 0.30, 0.05],
                default_value: "Hà Nội".into(),
                options: vec!["Hà Nội".into(), "TP.HCM".into(), "Đà Nẵng".into()],
                multiline: false,
            },
        )
        .expect("add dropdown");

        let fields = read_acroform_fields(&pdf3, None).expect("read fields");
        assert_eq!(fields.len(), 3);
        assert_eq!(fields[0].name, "HoTen");
        assert_eq!(fields[1].kind, AcroFieldKind::Checkbox);
        assert_eq!(fields[2].options.len(), 3);

        // 2. Fill fields (with Vietnamese text) + JSON roundtrip
        let filled = fill_acroform_fields(
            &pdf3,
            None,
            &[
                AcroFormFillValue {
                    name: "HoTen".into(),
                    value: "Nguyễn Minh Quân".into(),
                    checked: false,
                },
                AcroFormFillValue {
                    name: "DongYDieuKhoan".into(),
                    value: "Yes".into(),
                    checked: true,
                },
                AcroFormFillValue {
                    name: "ThanhPho".into(),
                    value: "TP.HCM".into(),
                    checked: false,
                },
            ],
            false,
        )
        .expect("fill");

        let after_fill = read_acroform_fields(&filled, None).expect("read after fill");
        assert_eq!(after_fill[0].value, "Nguyễn Minh Quân");
        assert!(after_fill[1].checked);
        assert_eq!(after_fill[2].value, "TP.HCM");

        let json = export_acroform_json(&after_fill).expect("export json");
        let parsed = parse_acroform_json(&json).expect("parse json");
        assert_eq!(parsed.len(), 3);

        // 3. Flatten form -> 0 remaining interactive fields, appearance stamped on page
        let flattened = fill_acroform_fields(&filled, None, &parsed, true).expect("flatten");
        assert!(read_acroform_fields(&flattened, None).unwrap().is_empty());
        let doc = Document::load_mem(&flattened).unwrap();
        let p1 = *doc.get_pages().get(&1).unwrap();
        let content = String::from_utf8_lossy(&doc.get_page_content(p1).unwrap()).to_string();
        assert!(content.contains("/MinFlatF0 Do"));
    }
}
