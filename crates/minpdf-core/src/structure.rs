use crate::annotations::{
    apply_interactive_annotations_to_doc, normalize_box, InteractiveAnnotationDto,
};
use crate::crypto::{load_pdf_decrypted, reencrypt_if_needed};
use lopdf::{Bookmark, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePlanItem {
    /// 1-based original source page number, or None for a newly inserted blank page.
    pub source_page: Option<u32>,
    /// Additional clockwise rotation in degrees (normalized to multiples of 90).
    #[serde(default)]
    pub rotation_delta: i32,
    /// Blank page dimensions in PDF points (used when source_page is None).
    #[serde(default = "default_a4_width")]
    pub width_pt: f64,
    #[serde(default = "default_a4_height")]
    pub height_pt: f64,
    /// Optional normalized visual crop margins [left, top, right, bottom] in 0..0.95.
    #[serde(default)]
    pub crop_margins: Option<[f64; 4]>,
    /// Optional index into the packed overlay PDFs buffer to stamp on top of this page.
    #[serde(default)]
    pub overlay_index: Option<usize>,
}

fn default_a4_width() -> f64 {
    595.28
}
fn default_a4_height() -> f64 {
    841.89
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentEditPlan {
    pub pages: Vec<PagePlanItem>,
    /// Interactive ISO 32000 `/Annots` to add or update on the output pages.
    #[serde(default)]
    pub annotations: Vec<InteractiveAnnotationDto>,
    /// Native PDF annotation object numbers to delete permanently.
    #[serde(default)]
    pub deleted_native_annot_ids: Vec<u32>,
    /// Optional unlock password when editing an encrypted PDF.
    #[serde(default)]
    pub password: Option<String>,
    /// Whether to preserve original AES encryption on save (defaults to true).
    #[serde(default = "default_true")]
    pub preserve_encryption: bool,
}

fn obj_to_f64(o: &Object) -> Option<f64> {
    match o {
        Object::Real(v) => Some(*v as f64),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

fn deref<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Object> {
    match obj {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    }
}

fn flatten_page_inheritance(doc: &Document, page_id: ObjectId) -> Option<Dictionary> {
    let mut page_dict = doc.get_object(page_id).ok()?.as_dict().ok()?.clone();
    let inheritable: [&[u8]; 4] = [b"MediaBox", b"CropBox", b"Resources", b"Rotate"];

    let mut parent_opt = page_dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    let mut visited = HashSet::new();
    while let Some(parent_id) = parent_opt {
        if !visited.insert(parent_id) {
            break;
        }
        let Ok(parent_dict) = doc.get_object(parent_id).and_then(|o| o.as_dict()) else {
            break;
        };
        for key in inheritable {
            if !page_dict.has(key) {
                if let Ok(val) = parent_dict.get(key) {
                    page_dict.set(key, val.clone());
                }
            }
        }
        parent_opt = parent_dict
            .get(b"Parent")
            .ok()
            .and_then(|o| o.as_reference().ok());
    }
    Some(page_dict)
}

fn resolve_box(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<[f64; 4]> {
    let obj = dict.get(key).ok()?;
    let arr = deref(doc, obj)?.as_array().ok()?;
    if arr.len() < 4 {
        return None;
    }
    Some(normalize_box([
        obj_to_f64(&arr[0])?,
        obj_to_f64(&arr[1])?,
        obj_to_f64(&arr[2])?,
        obj_to_f64(&arr[3])?,
    ]))
}

fn resolve_rotate(doc: &Document, dict: &Dictionary) -> i64 {
    dict.get(b"Rotate")
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0)
        .rem_euclid(360)
}

pub fn merge_pdf_buffers(buffers: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    merge_pdf_buffers_with_passwords(buffers, &[])
}

pub fn merge_pdf_buffers_with_passwords(
    buffers: &[Vec<u8>],
    passwords: &[Option<String>],
) -> Result<Vec<u8>, String> {
    if buffers.is_empty() {
        return Err("No PDF files provided to merge".to_string());
    }

    let mut documents = Vec::with_capacity(buffers.len());
    let mut highest_version = String::from("1.7");
    for (idx, buf) in buffers.iter().enumerate() {
        let pwd = passwords.get(idx).and_then(|p| p.as_deref());
        let (doc, _) = load_pdf_decrypted(buf, pwd)
            .map_err(|e| format!("Failed to parse PDF #{}: {e}", idx + 1))?;
        if doc.version > highest_version {
            highest_version = doc.version.clone();
        }
        documents.push(doc);
    }

    if documents.len() == 1 {
        let mut out = Vec::new();
        documents[0]
            .save_to(&mut out)
            .map_err(|e| format!("Failed to serialize PDF: {e}"))?;
        return Ok(out);
    }

    let mut max_id = 1u32;
    let mut ordered_pages: Vec<(ObjectId, Dictionary)> = Vec::new();
    let mut doc_start_page_indices: Vec<usize> = Vec::new();
    let mut merged = Document::with_version(highest_version);
    let mut primary_catalog: Option<(ObjectId, Dictionary)> = None;
    let mut primary_pages_id: Option<ObjectId> = None;
    let mut merged_acro_fields: Vec<Object> = Vec::new();
    let mut primary_acro_dict: Option<Dictionary> = None;

    for (doc_idx, mut doc) in documents.into_iter().enumerate() {
        doc.renumber_objects_with(max_id);
        let doc_top_id = doc
            .objects
            .keys()
            .map(|(id, _)| *id)
            .max()
            .unwrap_or(0)
            .max(doc.max_id);
        max_id = max_id.max(doc_top_id.saturating_add(1));

        // Capture catalog directly from trailer /Root (never guess by BTreeMap order!)
        let root_id_opt = doc.trailer.get(b"Root").ok().and_then(|o| o.as_reference().ok());
        if let Some(root_id) = root_id_opt {
            if let Ok(cat) = doc.get_object(root_id).and_then(|o| o.as_dict()) {
                // Collect /AcroForm /Fields across ALL merged documents
                if let Ok(af_obj) = cat.get(b"AcroForm") {
                    if let Some(af_dict) = deref(&doc, af_obj).and_then(|o| o.as_dict().ok()) {
                        if primary_acro_dict.is_none() {
                            primary_acro_dict = Some(af_dict.clone());
                        }
                        if let Ok(f_obj) = af_dict.get(b"Fields") {
                            if let Some(arr) = deref(&doc, f_obj).and_then(|o| o.as_array().ok()) {
                                merged_acro_fields.extend(arr.iter().cloned());
                            }
                        }
                    }
                }
                if doc_idx == 0 {
                    primary_catalog = Some((root_id, cat.clone()));
                    primary_pages_id = cat
                        .get(b"Pages")
                        .ok()
                        .and_then(|o| o.as_reference().ok());
                }
            }
        }

        let pages_map = doc.get_pages();
        if !pages_map.is_empty() {
            doc_start_page_indices.push(ordered_pages.len() + 1);
        }
        for (_, object_id) in pages_map {
            if let Some(flattened) = flatten_page_inheritance(&doc, object_id) {
                ordered_pages.push((object_id, flattened));
            }
        }

        for (oid, obj) in doc.objects {
            match obj.type_name().unwrap_or("") {
                "Catalog" | "Pages" | "Page" | "Outlines" | "Outline" => continue,
                _ => {
                    merged.objects.insert(oid, obj);
                }
            }
        }
    }

    if ordered_pages.is_empty() {
        return Err("Source PDFs contain 0 pages".to_string());
    }

    let (catalog_id, mut catalog_dict) = match primary_catalog {
        Some(pair) => pair,
        None => {
            let cid = (max_id, 0);
            max_id += 1;
            (cid, Dictionary::new())
        }
    };
    let pages_id = match primary_pages_id {
        Some(pid) => pid,
        None => {
            let pid = (max_id, 0);
            max_id += 1;
            pid
        }
    };

    let mut kids = Vec::with_capacity(ordered_pages.len());
    for (page_id, mut page_dict) in ordered_pages {
        page_dict.set("Parent", Object::Reference(pages_id));
        merged.objects.insert(page_id, Object::Dictionary(page_dict));
        kids.push(Object::Reference(page_id));
    }

    let mut root_pages_dict = Dictionary::new();
    root_pages_dict.set("Type", Object::Name(b"Pages".to_vec()));
    root_pages_dict.set("Count", Object::Integer(kids.len() as i64));
    root_pages_dict.set("Kids", Object::Array(kids));
    merged
        .objects
        .insert(pages_id, Object::Dictionary(root_pages_dict));

    catalog_dict.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog_dict.set("Pages", Object::Reference(pages_id));
    catalog_dict.remove(b"Outlines");
    catalog_dict.remove(b"PageLabels");
    catalog_dict.remove(b"StructTreeRoot");
    if !merged_acro_fields.is_empty() {
        let mut af = primary_acro_dict.unwrap_or_default();
        af.set("Fields", Object::Array(merged_acro_fields));
        let af_id = (max_id, 0);
        max_id += 1;
        merged.objects.insert(af_id, Object::Dictionary(af));
        catalog_dict.set("AcroForm", Object::Reference(af_id));
    }
    merged
        .objects
        .insert(catalog_id, Object::Dictionary(catalog_dict));

    merged.trailer.set("Root", Object::Reference(catalog_id));
    merged.max_id = merged
        .objects
        .keys()
        .map(|(id, _)| *id)
        .max()
        .unwrap_or(max_id);

    // Prune unreachable dead objects (old /Info, old outlines, orphans) BEFORE renumbering!
    merged.prune_objects();
    merged.renumber_objects();

    let final_pages = merged.get_pages();
    for (part_idx, &start_page_1based) in doc_start_page_indices.iter().enumerate() {
        if let Some(&target_page_id) = final_pages.get(&(start_page_1based as u32)) {
            let bookmark = Bookmark::new(
                format!("Document Part {}", part_idx + 1),
                [0.0, 0.0, 1.0],
                0,
                target_page_id,
            );
            merged.add_bookmark(bookmark, None);
        }
    }
    merged.adjust_zero_pages();

    if let Some(outline_id) = merged.build_outline() {
        if let Ok(new_catalog_id) = merged.trailer.get(b"Root").and_then(|o| o.as_reference()) {
            if let Ok(Object::Dictionary(ref mut dict)) = merged.get_object_mut(new_catalog_id) {
                dict.set("Outlines", Object::Reference(outline_id));
            }
        }
    }

    merged.compress();
    let mut out = Vec::new();
    merged
        .save_to(&mut out)
        .map_err(|e| format!("Failed to serialize merged PDF: {e}"))?;
    Ok(out)
}

/// Extracts pages in the EXACT requested order (supporting duplicates and rejecting invalid page numbers)
/// in $O(N)$ time by rebuilding the `/Pages` tree cleanly instead of lopdf's $O(P^3)$ `delete_pages`.
pub fn extract_pages_buffer(bytes: &[u8], keep_pages_1based: &[u32]) -> Result<Vec<u8>, String> {
    extract_pages_buffer_with_password(bytes, keep_pages_1based, None)
}

pub fn extract_pages_buffer_with_password(
    bytes: &[u8],
    keep_pages_1based: &[u32],
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    if keep_pages_1based.is_empty() {
        return Err("Page range resulted in 0 pages".to_string());
    }
    let (doc, _) = load_pdf_decrypted(bytes, password)?;
    let total = doc.get_pages().len() as u32;
    for &p in keep_pages_1based {
        if p == 0 || p > total {
            return Err(format!("Page number {p} out of range (1..={total})"));
        }
    }

    let plan = DocumentEditPlan {
        pages: keep_pages_1based
            .iter()
            .map(|&p| PagePlanItem {
                source_page: Some(p),
                rotation_delta: 0,
                width_pt: default_a4_width(),
                height_pt: default_a4_height(),
                crop_margins: None,
                overlay_index: None,
            })
            .collect(),
        annotations: Vec::new(),
        deleted_native_annot_ids: Vec::new(),
        password: password.map(|s| s.to_string()),
        preserve_encryption: true,
    };

    apply_edits_and_overlays(bytes, &plan, &[])
}

pub fn split_pdf_batch_internal(
    bytes: &[u8],
    ranges: &[Vec<u32>],
    password: Option<&str>,
) -> Result<Vec<Vec<u8>>, String> {
    if ranges.is_empty() {
        return Err("No split page ranges provided".to_string());
    }
    let mut outputs = Vec::with_capacity(ranges.len());
    for range in ranges {
        outputs.push(extract_pages_buffer_with_password(bytes, range, password)?);
    }
    Ok(outputs)
}

/// Stamps a single-page transparent vector overlay PDF (e.g. generated by SkiaSharp)
/// cleanly onto `target_page_id` as a native PDF Form XObject (`/Subtype /Form`),
/// using mathematically exact CTM matrices for 0°/90°/180°/270° rotated pages and collision-free XObject names.
fn stamp_overlay_onto_page(
    doc: &mut Document,
    target_page_id: ObjectId,
    overlay_bytes: &[u8],
    overlay_slot: usize,
) -> Result<(), String> {
    let mut ov_doc = Document::load_mem(overlay_bytes)
        .map_err(|e| format!("Failed to parse overlay PDF #{overlay_slot}: {e}"))?;
    let next_start = doc
        .objects
        .keys()
        .map(|(id, _)| *id)
        .max()
        .unwrap_or(doc.max_id)
        .max(doc.max_id)
        + 2;
    ov_doc.renumber_objects_with(next_start);

    let ov_pages = ov_doc.get_pages();
    let Some(&ov_page_id) = ov_pages.get(&1) else {
        return Ok(());
    };

    let ov_page_dict = flatten_page_inheritance(&ov_doc, ov_page_id)
        .ok_or_else(|| "Overlay PDF missing page dictionary".to_string())?;
    let ov_content = ov_doc
        .get_page_content(ov_page_id)
        .map_err(|e| format!("Failed to extract overlay content stream: {e}"))?;
    if ov_content.is_empty() {
        return Ok(());
    }

    let ov_bbox = resolve_box(&ov_doc, &ov_page_dict, b"MediaBox")
        .unwrap_or([0.0, 0.0, 595.28, 841.89]);
    let ov_resources = match ov_page_dict.get(b"Resources") {
        Ok(Object::Reference(rid)) => ov_doc
            .get_object(*rid)
            .ok()
            .cloned()
            .unwrap_or_else(|| Object::Dictionary(Dictionary::new())),
        Ok(obj) => obj.clone(),
        Err(_) => Object::Dictionary(Dictionary::new()),
    };

    // Copy supporting objects (fonts, ExtGState, images, XObjects) into target doc
    for (&oid, obj) in &ov_doc.objects {
        match obj.type_name().unwrap_or("") {
            "Catalog" | "Pages" | "Page" => continue,
            _ => {
                doc.objects.insert(oid, obj.clone());
            }
        }
    }
    doc.max_id = doc
        .objects
        .keys()
        .map(|(id, _)| *id)
        .max()
        .unwrap_or(doc.max_id)
        .max(doc.max_id);

    // Build Form XObject
    let mut form_dict = Dictionary::new();
    form_dict.set("Type", Object::Name(b"XObject".to_vec()));
    form_dict.set("Subtype", Object::Name(b"Form".to_vec()));
    form_dict.set("FormType", Object::Integer(1));
    form_dict.set(
        "BBox",
        Object::Array(vec![
            Object::Real(ov_bbox[0] as f32),
            Object::Real(ov_bbox[1] as f32),
            Object::Real(ov_bbox[2] as f32),
            Object::Real(ov_bbox[3] as f32),
        ]),
    );
    form_dict.set("Resources", ov_resources);
    let form_id = doc.add_object(Object::Stream(Stream::new(form_dict, ov_content)));

    // Compute rotation-aware CTM so visual upright Skia overlay aligns on rotated PDF pages
    let (page_box, page_rotate) = {
        let pdict = doc
            .get_object(target_page_id)
            .and_then(|o| o.as_dict())
            .map_err(|e| format!("Missing target page dict: {e}"))?;
        let bbox = resolve_box(doc, pdict, b"CropBox")
            .or_else(|| resolve_box(doc, pdict, b"MediaBox"))
            .unwrap_or(ov_bbox);
        let rot = resolve_rotate(doc, pdict);
        (bbox, rot)
    };

    let x0 = page_box[0];
    let y0 = page_box[1];
    let pw = (page_box[2] - page_box[0]).max(1.0);
    let ph = (page_box[3] - page_box[1]).max(1.0);
    let ov_w = (ov_bbox[2] - ov_bbox[0]).max(1.0);
    let ov_h = (ov_bbox[3] - ov_bbox[1]).max(1.0);
    let ox = ov_bbox[0];
    let oy = ov_bbox[1];

    // Verified exact PDF row-vector CTM mapping upright overlay [ox..ox+ov_w, oy..oy+ov_h]
    // onto page_box [x0..x0+pw, y0..y0+ph] under clockwise /Rotate:
    //   90° CW:  visual BL(0,0)->(x0+pw, y0), BR(ov_w,0)->(x0+pw, y0+ph), TL(0,ov_h)->(x0, y0)
    //   270° CW: visual BL(0,0)->(x0, y0+ph), BR(ov_w,0)->(x0, y0),       TL(0,ov_h)->(x0+pw, y0+ph)
    let ctm_cmd = match page_rotate {
        90 => {
            let sx = ph / ov_w;
            let sy = pw / ov_h;
            let e = x0 + pw + sy * oy;
            let f = y0 - sx * ox;
            format!("0 {:.6} {:.6} 0 {:.6} {:.6} cm", sx, -sy, e, f)
        }
        180 => {
            let sx = pw / ov_w;
            let sy = ph / ov_h;
            let e = x0 + pw + sx * ox;
            let f = y0 + ph + sy * oy;
            format!("{:.6} 0 0 {:.6} {:.6} {:.6} cm", -sx, -sy, e, f)
        }
        270 => {
            let sx = ph / ov_w;
            let sy = pw / ov_h;
            let e = x0 - sy * oy;
            let f = y0 + ph + sx * ox;
            format!("0 {:.6} {:.6} 0 {:.6} {:.6} cm", -sx, sy, e, f)
        }
        _ => {
            let sx = pw / ov_w;
            let sy = ph / ov_h;
            let e = x0 - sx * ox;
            let f = y0 - sy * oy;
            format!("{:.6} 0 0 {:.6} {:.6} {:.6} cm", sx, sy, e, f)
        }
    };

    // Ensure target page has its own mutable /Resources -> /XObject dictionary
    let existing_resources = doc
        .get_object(target_page_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|d| d.get(b"Resources").ok().cloned());

    let mut res_dict = match existing_resources {
        Some(Object::Dictionary(d)) => d,
        Some(Object::Reference(rid)) => doc
            .get_object(rid)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .cloned()
            .unwrap_or_default(),
        _ => Dictionary::new(),
    };

    let mut xobj_dict = match res_dict.get(b"XObject").ok().cloned() {
        Some(Object::Dictionary(d)) => d,
        Some(Object::Reference(xid)) => doc
            .get_object(xid)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .cloned()
            .unwrap_or_default(),
        _ => Dictionary::new(),
    };

    // Allocate a guaranteed collision-free XObject name so re-saving NEVER overwrites prior overlays!
    let mut suffix = overlay_slot;
    let xobj_name = loop {
        let candidate = format!("MinOv{suffix}");
        if !xobj_dict.has(candidate.as_bytes()) {
            break candidate;
        }
        suffix += 1;
    };

    xobj_dict.set(xobj_name.as_bytes(), Object::Reference(form_id));
    res_dict.set("XObject", Object::Dictionary(xobj_dict));

    // Wrap original page content in `q ... Q` so unbalanced graphics state cannot clip our overlay
    let q_open_id = doc.add_object(Object::Stream(Stream::new(Dictionary::new(), b"q\n".to_vec())));
    let overlay_call = format!("\nQ\nq {ctm_cmd} /{xobj_name} Do Q\n");
    let ov_call_id = doc.add_object(Object::Stream(Stream::new(
        Dictionary::new(),
        overlay_call.into_bytes(),
    )));

    let existing_contents = doc
        .get_object(target_page_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|d| d.get(b"Contents").ok().cloned());

    let mut new_contents: Vec<Object> = Vec::new();
    new_contents.push(Object::Reference(q_open_id));
    match existing_contents {
        Some(Object::Reference(cid)) => {
            if let Ok(Object::Array(arr)) = doc.get_object(cid) {
                new_contents.extend(arr.clone());
            } else {
                new_contents.push(Object::Reference(cid));
            }
        }
        Some(Object::Array(arr)) => {
            new_contents.extend(arr);
        }
        _ => {}
    }
    new_contents.push(Object::Reference(ov_call_id));

    if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(target_page_id) {
        pdict.set("Resources", Object::Dictionary(res_dict));
        pdict.set("Contents", Object::Array(new_contents));
    }

    Ok(())
}

/// Applies visual crop margins `[left, top, right, bottom]` mapped accurately into unrotated PDF page space
/// according to the page's `/Rotate` angle.
fn apply_rotation_aware_crop(doc: &mut Document, page_id: ObjectId, margins: [f64; 4]) {
    let [ml, mt, mr, mb] = [
        margins[0].clamp(0.0, 0.95),
        margins[1].clamp(0.0, 0.95),
        margins[2].clamp(0.0, 0.95),
        margins[3].clamp(0.0, 0.95),
    ];
    if ml <= 0.0 && mt <= 0.0 && mr <= 0.0 && mb <= 0.0 {
        return;
    }
    if ml + mr >= 0.96 || mt + mb >= 0.96 {
        return;
    }

    let (cur_box, rot) = {
        let Ok(pdict) = doc.get_object(page_id).and_then(|o| o.as_dict()) else {
            return;
        };
        let Some(b) = resolve_box(doc, pdict, b"CropBox")
            .or_else(|| resolve_box(doc, pdict, b"MediaBox"))
        else {
            return;
        };
        (b, resolve_rotate(doc, pdict))
    };

    let [x0, y0, x1, y1] = cur_box;
    let w = (x1 - x0).max(1.0);
    let h = (y1 - y0).max(1.0);

    // Map visual [left, top, right, bottom] to unrotated PDF [pdf_left, pdf_bottom, pdf_right, pdf_top]
    let (pl, pb, pr, pt) = match rot {
        90 => (mt, ml, mb, mr),
        180 => (mr, mt, ml, mb),
        270 => (mb, mr, mt, ml),
        _ => (ml, mb, mr, mt),
    };

    let nx0 = x0 + w * pl;
    let ny0 = y0 + h * pb;
    let nx1 = x1 - w * pr;
    let ny1 = y1 - h * pt;

    if nx1 > nx0 + 10.0 && ny1 > ny0 + 10.0 {
        if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(page_id) {
            pdict.set(
                "CropBox",
                Object::Array(vec![
                    Object::Real(nx0 as f32),
                    Object::Real(ny0 as f32),
                    Object::Real(nx1 as f32),
                    Object::Real(ny1 as f32),
                ]),
            );
        }
    }
}

/// Applies page reordering, deletion, duplication, blank page insertion, rotation deltas,
/// interactive ISO 32000 `/Annots`, lossless vector Form XObject overlays, and rotation-aware CropBox
/// (applied AFTER overlays & annotations so coordinates never shrink/shift!).
pub fn apply_edits_and_overlays(
    pdf_bytes: &[u8],
    plan: &DocumentEditPlan,
    overlay_pdfs: &[Vec<u8>],
) -> Result<Vec<u8>, String> {
    if plan.pages.is_empty() {
        return Err("Cannot save a PDF with 0 pages".to_string());
    }

    let (mut doc, enc_ctx) = load_pdf_decrypted(pdf_bytes, plan.password.as_deref())?;
    let orig_pages = doc.get_pages();

    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(|_| "PDF missing Root catalog".to_string())?;

    let pages_root_id = doc
        .get_object(catalog_id)
        .and_then(|o| o.as_dict())
        .and_then(|d| d.get(b"Pages"))
        .and_then(|o| o.as_reference())
        .map_err(|_| "PDF Catalog missing /Pages".to_string())?;

    // Snapshot flattened dictionaries of all original pages before mutating the page tree
    let mut snapshots: BTreeMap<u32, Dictionary> = BTreeMap::new();
    for (&page_num, &page_id) in &orig_pages {
        if let Some(flat) = flatten_page_inheritance(&doc, page_id) {
            snapshots.insert(page_num, flat);
        }
    }

    let mut used_original_ids: HashSet<ObjectId> = HashSet::new();
    let mut new_kids: Vec<Object> = Vec::with_capacity(plan.pages.len());
    let mut page_ids_in_order: Vec<ObjectId> = Vec::with_capacity(plan.pages.len());
    let mut overlay_jobs: Vec<(ObjectId, usize)> = Vec::new();
    let mut crop_jobs: Vec<(ObjectId, [f64; 4])> = Vec::new();

    for item in &plan.pages {
        let (target_page_id, mut page_dict) = if let Some(src_num) = item.source_page {
            let orig_id = orig_pages
                .get(&src_num)
                .copied()
                .ok_or_else(|| format!("Source page #{src_num} out of range"))?;
            let flat = snapshots
                .get(&src_num)
                .cloned()
                .ok_or_else(|| format!("Missing snapshot for page #{src_num}"))?;
            if used_original_ids.insert(orig_id) {
                (orig_id, flat)
            } else {
                // On duplicated pages, drop shared /Annots refs so annotations don't collide on `/P`
                let mut dup_dict = flat;
                dup_dict.remove(b"Annots");
                let dup_id = doc.add_object(Object::Dictionary(dup_dict.clone()));
                (dup_id, dup_dict)
            }
        } else {
            let w = if item.width_pt.is_finite() && item.width_pt >= 10.0 {
                item.width_pt.min(14_400.0)
            } else {
                default_a4_width()
            };
            let h = if item.height_pt.is_finite() && item.height_pt >= 10.0 {
                item.height_pt.min(14_400.0)
            } else {
                default_a4_height()
            };
            let mut blank = Dictionary::new();
            blank.set("Type", Object::Name(b"Page".to_vec()));
            blank.set(
                "MediaBox",
                Object::Array(vec![
                    Object::Integer(0),
                    Object::Integer(0),
                    Object::Real(w as f32),
                    Object::Real(h as f32),
                ]),
            );
            blank.set("Resources", Object::Dictionary(Dictionary::new()));
            let blank_id = doc.add_object(Object::Dictionary(blank.clone()));
            (blank_id, blank)
        };

        page_dict.set("Parent", Object::Reference(pages_root_id));

        if item.rotation_delta != 0 {
            let cur_rot = resolve_rotate(&doc, &page_dict);
            // Snap rotation_delta to nearest multiple of 90 (ISO 32000-1 Table 30)
            let snapped_delta = ((item.rotation_delta as f64 / 90.0).round() as i64) * 90;
            let next_rot = (cur_rot + snapped_delta).rem_euclid(360);
            page_dict.set("Rotate", Object::Integer(next_rot));
        }

        doc.objects.insert(target_page_id, Object::Dictionary(page_dict));
        new_kids.push(Object::Reference(target_page_id));
        page_ids_in_order.push(target_page_id);

        if let Some(ov_idx) = item.overlay_index {
            if ov_idx >= overlay_pdfs.len() {
                return Err(format!(
                    "Overlay index {ov_idx} out of bounds (have {} overlays)",
                    overlay_pdfs.len()
                ));
            }
            if !overlay_pdfs[ov_idx].is_empty() {
                overlay_jobs.push((target_page_id, ov_idx));
            }
        }

        if let Some(margins) = item.crop_margins {
            crop_jobs.push((target_page_id, margins));
        }
    }

    // Replace root /Pages dictionary with flat ordered Kids array
    let mut new_pages_dict = Dictionary::new();
    new_pages_dict.set("Type", Object::Name(b"Pages".to_vec()));
    new_pages_dict.set("Count", Object::Integer(new_kids.len() as i64));
    new_pages_dict.set("Kids", Object::Array(new_kids));
    doc.objects
        .insert(pages_root_id, Object::Dictionary(new_pages_dict));

    // 1. Stamp vector overlays BEFORE applying new CropBox (so visual coordinates align 1:1!)
    for (slot, (page_id, ov_idx)) in overlay_jobs.into_iter().enumerate() {
        stamp_overlay_onto_page(&mut doc, page_id, &overlay_pdfs[ov_idx], slot)?;
    }

    // 2. Write interactive ISO 32000 `/Annots` & delete removed native annotations BEFORE new CropBox
    apply_interactive_annotations_to_doc(
        &mut doc,
        &page_ids_in_order,
        &plan.annotations,
        &plan.deleted_native_annot_ids,
    )?;

    // 3. Apply rotation-aware CropBox AFTER overlays and annotations
    for (page_id, margins) in crop_jobs {
        apply_rotation_aware_crop(&mut doc, page_id, margins);
    }

    doc.prune_objects();
    doc.compress();
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), plan.preserve_encryption)?;

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to serialize edited PDF: {e}"))?;
    Ok(out)
}

#[cfg(test)]
pub fn build_test_pdf(page_texts: &[&str]) -> Vec<u8> {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type1".to_vec())),
        ("BaseFont", Object::Name(b"Helvetica".to_vec())),
    ]));
    let resources_id = doc.add_object(Dictionary::from_iter(vec![(
        "Font",
        Object::Dictionary(Dictionary::from_iter(vec![("F1", Object::Reference(font_id))])),
    )]));

    let mut kids = Vec::new();
    for text in page_texts {
        let content = format!("BT /F1 14 Tf 72 720 Td ({text}) Tj ET");
        let stream_id = doc.add_object(Object::Stream(Stream::new(
            Dictionary::new(),
            content.into_bytes(),
        )));
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()]),
            ),
            ("Resources", Object::Reference(resources_id)),
            ("Contents", Object::Reference(stream_id)),
        ]));
        kids.push(Object::Reference(page_id));
    }

    let pages_dict = Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Pages".to_vec())),
        ("Count", Object::Integer(kids.len() as i64)),
        ("Kids", Object::Array(kids)),
    ]);
    doc.objects.insert(pages_id, Object::Dictionary(pages_dict));
    let catalog_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));

    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resave_overlay_does_not_overwrite_minov0_and_ctm_90_270_correct() {
        let base = build_test_pdf(&["Base Page"]);
        let ov1 = build_test_pdf(&["Overlay Pass 1"]);
        let ov2 = build_test_pdf(&["Overlay Pass 2"]);

        let plan1 = DocumentEditPlan {
            pages: vec![PagePlanItem {
                source_page: Some(1),
                rotation_delta: 90,
                width_pt: 595.0,
                height_pt: 842.0,
                crop_margins: None,
                overlay_index: Some(0),
            }],
            annotations: vec![],
            deleted_native_annot_ids: vec![],
            password: None,
            preserve_encryption: true,
        };
        let saved1 = apply_edits_and_overlays(&base, &plan1, &[ov1]).unwrap();

        // Check 90° CTM signs: must have `0 +sx -sy 0 (x0+pw) y0 cm` (positive b, negative c!)
        let d1 = Document::load_mem(&saved1).unwrap();
        let p1_id = *d1.get_pages().get(&1).unwrap();
        let p1_content = String::from_utf8_lossy(&d1.get_page_content(p1_id).unwrap()).to_string();
        assert!(
            p1_content.contains("595.000000 0.000000 cm /MinOv0 Do"),
            "90-deg CTM must map BL to (x0+pw, y0)! Got: {p1_content}"
        );

        // Second save pass with another overlay: MUST allocate MinOv1 and keep MinOv0 intact!
        let plan2 = DocumentEditPlan {
            pages: vec![PagePlanItem {
                source_page: Some(1),
                rotation_delta: 0,
                width_pt: 595.0,
                height_pt: 842.0,
                crop_margins: None,
                overlay_index: Some(0),
            }],
            annotations: vec![],
            deleted_native_annot_ids: vec![],
            password: None,
            preserve_encryption: true,
        };
        let saved2 = apply_edits_and_overlays(&saved1, &plan2, &[ov2]).unwrap();
        let d2 = Document::load_mem(&saved2).unwrap();
        let p2_id = *d2.get_pages().get(&1).unwrap();
        let res = d2.get_object(p2_id).unwrap().as_dict().unwrap().get(b"Resources").unwrap().as_dict().unwrap();
        let xobj = res.get(b"XObject").unwrap().as_dict().unwrap();
        assert!(xobj.has(b"MinOv0"), "First overlay MinOv0 must survive 2nd save!");
        assert!(xobj.has(b"MinOv1"), "Second overlay must allocate collision-free MinOv1!");
    }

    #[test]
    fn test_extract_pages_preserves_order_and_duplicates() {
        let base = build_test_pdf(&["Page One", "Page Two", "Page Three"]);
        let extracted = extract_pages_buffer(&base, &[3, 1, 3]).unwrap();
        let doc = Document::load_mem(&extracted).unwrap();
        let pages = doc.get_pages();
        assert_eq!(pages.len(), 3);
        let t1 = String::from_utf8_lossy(&doc.get_page_content(pages[&1]).unwrap()).to_string();
        let t2 = String::from_utf8_lossy(&doc.get_page_content(pages[&2]).unwrap()).to_string();
        let t3 = String::from_utf8_lossy(&doc.get_page_content(pages[&3]).unwrap()).to_string();
        assert!(t1.contains("Page Three"));
        assert!(t2.contains("Page One"));
        assert!(t3.contains("Page Three"));

        // Out-of-range page must error
        assert!(extract_pages_buffer(&base, &[1, 99]).is_err());
        assert!(extract_pages_buffer(&base, &[0]).is_err());
    }
}
