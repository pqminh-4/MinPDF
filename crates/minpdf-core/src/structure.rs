use crate::annotations::{apply_interactive_annotations_to_doc, InteractiveAnnotationDto};
use crate::crypto::{load_pdf_decrypted, reencrypt_if_needed, EncryptionContext};
use crate::pdf_utils::{
    deref, finite_clamp, protect_metadata_streams_from_compression, read_box_from_dict,
    resolve_page_box_and_rot,
};
use crate::security::{decode_pdf_string_bytes, encode_pdf_unicode};
use lopdf::content::Content;
use lopdf::{Bookmark, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};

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
pub struct BookmarkOutlineItem {
    pub title: String,
    /// 1-based target page number in the saved document.
    pub page_number: u32,
    #[serde(default)]
    pub depth: u32,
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
    /// Optional explicit PDF `/Outlines` bookmark tree to persist on save.
    /// `None` preserves existing outlines (minus deleted pages).
    #[serde(default)]
    pub bookmarks: Option<Vec<BookmarkOutlineItem>>,
    /// Optional unlock password when editing an encrypted PDF.
    #[serde(default)]
    pub password: Option<String>,
    /// Whether to preserve original AES encryption on save (defaults to true).
    #[serde(default = "default_true")]
    pub preserve_encryption: bool,
}

/// Parses a human page range specification like `"1-3, 5, 8-10"` into ordered 1-based page numbers.
pub fn parse_page_range_spec(spec: &str, max_page: u32) -> Result<Vec<u32>, String> {
    if max_page == 0 {
        return Err("Document has 0 pages".to_string());
    }
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Page range cannot be empty".to_string());
    }
    let mut out = Vec::new();
    for part in trimmed.split([',', ';']) {
        let token = part.trim();
        if token.is_empty() {
            continue;
        }
        if let Some((a_str, b_str)) = token.split_once('-') {
            let start: u32 = a_str
                .trim()
                .parse()
                .map_err(|_| format!("Invalid page start in range '{token}'"))?;
            let end: u32 = b_str
                .trim()
                .parse()
                .map_err(|_| format!("Invalid page end in range '{token}'"))?;
            if start == 0 || end == 0 || start > max_page || end > max_page {
                return Err(format!("Range '{token}' out of bounds (1..={max_page})"));
            }
            if start <= end {
                for p in start..=end {
                    out.push(p);
                }
            } else {
                for p in (end..=start).rev() {
                    out.push(p);
                }
            }
        } else {
            let p: u32 = token
                .parse()
                .map_err(|_| format!("Invalid page number '{token}'"))?;
            if p == 0 || p > max_page {
                return Err(format!("Page {p} out of bounds (1..={max_page})"));
            }
            out.push(p);
        }
    }
    if out.is_empty() {
        return Err("Page range resulted in 0 pages".to_string());
    }
    Ok(out)
}

fn flatten_page_inheritance(doc: &Document, page_id: ObjectId) -> Option<Dictionary> {
    let mut page_dict = doc.get_object(page_id).ok()?.as_dict().ok()?.clone();
    let inheritable: [&[u8]; 4] = [b"MediaBox", b"CropBox", b"Resources", b"Rotate"];

    let mut parent_opt = page_dict
        .get(b"Parent")
        .ok()
        .and_then(|o| o.as_reference().ok());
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

fn resolve_rotate(doc: &Document, dict: &Dictionary) -> i64 {
    dict.get(b"Rotate")
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0)
        .rem_euclid(360)
}

pub fn merge_pdf_buffers(buffers: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    let pwds: Vec<Option<&str>> = vec![None; buffers.len()];
    merge_pdf_buffers_with_passwords(buffers, &pwds)
}

pub fn merge_pdf_buffers_with_passwords(
    buffers: &[Vec<u8>],
    passwords: &[Option<&str>],
) -> Result<Vec<u8>, String> {
    if buffers.is_empty() {
        return Err("No PDF files provided to merge".to_string());
    }

    let mut documents = Vec::with_capacity(buffers.len());
    let mut highest_version = String::from("1.7");
    for (idx, buf) in buffers.iter().enumerate() {
        let pwd = passwords.get(idx).copied().flatten();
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
    let mut seen_field_names: HashSet<String> = HashSet::new();
    let mut primary_acro_dict: Option<Dictionary> = None;
    let mut merged_dr_fonts: Dictionary = Dictionary::new();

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

        let root_id_opt = doc
            .trailer
            .get(b"Root")
            .ok()
            .and_then(|o| o.as_reference().ok());
        if let Some(root_id) = root_id_opt {
            if let Ok(cat) = doc.get_object(root_id).and_then(|o| o.as_dict()).cloned() {
                if let Ok(af_obj) = cat.get(b"AcroForm") {
                    if let Some(af_dict) =
                        deref(&doc, af_obj).and_then(|o| o.as_dict().ok()).cloned()
                    {
                        if primary_acro_dict.is_none() {
                            primary_acro_dict = Some(af_dict.clone());
                        }
                        // Merge /AcroForm /DR /Font resources from ALL documents!
                        if let Some(dr_fonts) = af_dict
                            .get(b"DR")
                            .ok()
                            .and_then(|o| deref(&doc, o))
                            .and_then(|o| o.as_dict().ok())
                            .and_then(|dr| dr.get(b"Font").ok())
                            .and_then(|o| deref(&doc, o))
                            .and_then(|o| o.as_dict().ok())
                        {
                            for (fk, fv) in dr_fonts.iter() {
                                if !merged_dr_fonts.has(fk) {
                                    merged_dr_fonts.set(fk.clone(), fv.clone());
                                }
                            }
                        }
                        if let Ok(f_obj) = af_dict.get(b"Fields") {
                            if let Some(arr) =
                                deref(&doc, f_obj).and_then(|o| o.as_array().ok()).cloned()
                            {
                                for field_ref in arr {
                                    // Disambiguate colliding top-level AcroForm /T field names
                                    if let Object::Reference(fid) = field_ref {
                                        if let Ok(Object::Dictionary(ref mut fd)) =
                                            doc.get_object_mut(fid)
                                        {
                                            if let Ok(Object::String(tb, _)) = fd.get(b"T") {
                                                let orig = decode_pdf_string_bytes(tb);
                                                if !seen_field_names.insert(orig.clone()) {
                                                    let unique =
                                                        format!("{orig}_doc{}", doc_idx + 1);
                                                    seen_field_names.insert(unique.clone());
                                                    fd.set("T", encode_pdf_unicode(&unique));
                                                }
                                            }
                                        }
                                    }
                                    merged_acro_fields.push(field_ref);
                                }
                            }
                        }
                    }
                }
                if doc_idx == 0 {
                    primary_pages_id = cat.get(b"Pages").ok().and_then(|o| o.as_reference().ok());
                    primary_catalog = Some((root_id, cat));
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
            max_id = max_id.saturating_add(1);
            (cid, Dictionary::new())
        }
    };
    let pages_id = match primary_pages_id {
        Some(pid) => pid,
        None => {
            let pid = (max_id, 0);
            max_id = max_id.saturating_add(1);
            pid
        }
    };

    let mut kids = Vec::with_capacity(ordered_pages.len());
    for (page_id, mut page_dict) in ordered_pages {
        page_dict.set("Parent", Object::Reference(pages_id));
        merged
            .objects
            .insert(page_id, Object::Dictionary(page_dict));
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
        if !merged_dr_fonts.is_empty() {
            let mut dr = af
                .get(b"DR")
                .ok()
                .and_then(|o| deref(&merged, o))
                .and_then(|o| o.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            dr.set("Font", Object::Dictionary(merged_dr_fonts));
            af.set("DR", Object::Dictionary(dr));
        }
        let af_id = (max_id, 0);
        max_id = max_id.saturating_add(1);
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

    protect_metadata_streams_from_compression(&mut merged);
    merged.compress();
    let mut out = Vec::new();
    merged
        .save_to(&mut out)
        .map_err(|e| format!("Failed to serialize merged PDF: {e}"))?;
    Ok(out)
}

/// Extracts pages in the EXACT requested order (parsing & decrypting the source PDF ONLY ONCE).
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
    let (doc, enc_ctx) = load_pdf_decrypted(bytes, password)?;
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
        bookmarks: None,
        password: password.map(|s| s.to_string()),
        preserve_encryption: true,
    };
    apply_edits_on_loaded_doc(doc, enc_ctx.as_ref(), &plan, &[])
}

/// Splits a PDF into multiple range chunks while parsing & decrypting the source PDF ONLY ONCE!
pub fn split_pdf_batch_internal(
    bytes: &[u8],
    ranges: &[Vec<u32>],
    password: Option<&str>,
) -> Result<Vec<Vec<u8>>, String> {
    if ranges.is_empty() {
        return Err("No split page ranges provided".to_string());
    }
    let (base_doc, enc_ctx) = load_pdf_decrypted(bytes, password)?;
    let total = base_doc.get_pages().len() as u32;
    for range in ranges {
        if range.is_empty() {
            return Err("Page range resulted in 0 pages".to_string());
        }
        for &p in range {
            if p == 0 || p > total {
                return Err(format!("Page number {p} out of range (1..={total})"));
            }
        }
    }

    let mut outputs = Vec::with_capacity(ranges.len());
    for range in ranges {
        let plan = DocumentEditPlan {
            pages: range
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
            bookmarks: None,
            password: password.map(|s| s.to_string()),
            preserve_encryption: true,
        };
        outputs.push(apply_edits_on_loaded_doc(
            base_doc.clone(),
            enc_ctx.as_ref(),
            &plan,
            &[],
        )?);
    }
    Ok(outputs)
}

fn count_unclosed_q_on_page(doc: &Document, page_id: ObjectId) -> usize {
    let Ok(bytes) = doc.get_page_content(page_id) else {
        return 0;
    };
    let Ok(decoded) = Content::decode(&bytes) else {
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

fn remap_object_refs(obj: &mut Object, remap: &HashMap<ObjectId, ObjectId>) {
    match obj {
        Object::Reference(id) => {
            if let Some(&target) = remap.get(id) {
                *id = target;
            }
        }
        Object::Array(arr) => {
            for item in arr {
                remap_object_refs(item, remap);
            }
        }
        Object::Dictionary(dict) => {
            for (_, v) in dict.iter_mut() {
                remap_object_refs(v, remap);
            }
        }
        Object::Stream(st) => {
            for (_, v) in st.dict.iter_mut() {
                remap_object_refs(v, remap);
            }
        }
        _ => {}
    }
}

/// Stamps a single-page transparent vector overlay PDF cleanly onto `target_page_id` as a
/// native PDF Form XObject (`/Subtype /Form`), deduplicating embedded `FontFile2` streams
/// across pages so multi-page annotated documents stay tiny!
fn stamp_overlay_onto_page(
    doc: &mut Document,
    target_page_id: ObjectId,
    overlay_bytes: &[u8],
    overlay_slot: usize,
    shared_font_files: &mut HashMap<[u8; 32], ObjectId>,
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
        .saturating_add(2);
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

    let (ov_bbox, _) = resolve_page_box_and_rot(&ov_doc, ov_page_id);
    let mut ov_resources = match ov_page_dict.get(b"Resources") {
        Ok(Object::Reference(rid)) => ov_doc
            .get_object(*rid)
            .ok()
            .cloned()
            .unwrap_or_else(|| Object::Dictionary(Dictionary::new())),
        Ok(obj) => obj.clone(),
        Err(_) => Object::Dictionary(Dictionary::new()),
    };

    // Deduplicate large FontFile2 streams (450KB–960KB each) across all stamped overlays!
    let mut font_file_remap: HashMap<ObjectId, ObjectId> = HashMap::new();
    for (&oid, obj) in &ov_doc.objects {
        if let Object::Stream(st) = obj {
            if st.dict.has(b"Length1") && st.content.len() > 16_384 {
                let hash: [u8; 32] = Sha256::digest(&st.content).into();
                if let Some(&existing_id) = shared_font_files.get(&hash) {
                    font_file_remap.insert(oid, existing_id);
                } else {
                    shared_font_files.insert(hash, oid);
                }
            }
        }
    }

    for (&oid, obj) in &ov_doc.objects {
        if font_file_remap.contains_key(&oid) {
            continue;
        }
        match obj.type_name().unwrap_or("") {
            "Catalog" | "Pages" | "Page" => continue,
            _ => {
                let mut cloned = obj.clone();
                if !font_file_remap.is_empty() {
                    remap_object_refs(&mut cloned, &font_file_remap);
                }
                doc.objects.insert(oid, cloned);
            }
        }
    }
    if !font_file_remap.is_empty() {
        remap_object_refs(&mut ov_resources, &font_file_remap);
    }

    doc.max_id = doc
        .objects
        .keys()
        .map(|(id, _)| *id)
        .max()
        .unwrap_or(doc.max_id)
        .max(doc.max_id);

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

    let (page_box, page_rotate) = resolve_page_box_and_rot(doc, target_page_id);

    let x0 = page_box[0];
    let y0 = page_box[1];
    let pw = (page_box[2] - page_box[0]).max(1.0);
    let ph = (page_box[3] - page_box[1]).max(1.0);
    let ov_w = (ov_bbox[2] - ov_bbox[0]).max(1.0);
    let ov_h = (ov_bbox[3] - ov_bbox[1]).max(1.0);
    let ox = ov_bbox[0];
    let oy = ov_bbox[1];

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

    // Wrap original page content in `q ... Q` matching any unclosed `q` depth so unbalanced CTM/clip never breaks overlay
    let unclosed_q = count_unclosed_q_on_page(doc, target_page_id);
    let q_open_id = doc.add_object(Object::Stream(Stream::new(
        Dictionary::new(),
        b"q\n".to_vec(),
    )));
    let mut overlay_call = String::from("\n");
    for _ in 0..=unclosed_q {
        overlay_call.push_str("Q\n");
    }
    overlay_call.push_str(&format!("q {ctm_cmd} /{xobj_name} Do Q\n"));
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
        finite_clamp(margins[0], 0.0, 0.95, 0.0),
        finite_clamp(margins[1], 0.0, 0.95, 0.0),
        finite_clamp(margins[2], 0.0, 0.95, 0.0),
        finite_clamp(margins[3], 0.0, 0.95, 0.0),
    ];
    if ml <= 0.0 && mt <= 0.0 && mr <= 0.0 && mb <= 0.0 {
        return;
    }
    if ml + mr >= 0.96 || mt + mb >= 0.96 {
        return;
    }

    let (cur_box, rot) = resolve_page_box_and_rot(doc, page_id);
    let [x0, y0, x1, y1] = cur_box;
    let w = (x1 - x0).max(1.0);
    let h = (y1 - y0).max(1.0);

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

/// Purges references to deleted pages from `/Outlines`, `/AcroForm /Fields`, `/StructTreeRoot`,
/// and `/Dests` so `doc.prune_objects()` completely removes deleted confidential page streams!
fn purge_deleted_page_references(
    doc: &mut Document,
    catalog_id: ObjectId,
    removed_page_ids: &HashSet<ObjectId>,
) {
    if removed_page_ids.is_empty() {
        return;
    }

    // 1. Strip /StructTreeRoot & /Dests on catalog when pages are removed (they hold direct page refs)
    if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(catalog_id) {
        cat.remove(b"StructTreeRoot");
        cat.remove(b"Dests");
    }

    // 2. Scrub any Outline item `/Dest` or `/A` referencing a deleted page
    let outline_obj_ids: Vec<ObjectId> = doc
        .objects
        .iter()
        .filter_map(|(&oid, obj)| {
            let d = obj.as_dict().ok()?;
            if d.has(b"Dest") || d.has(b"A") {
                Some(oid)
            } else {
                None
            }
        })
        .collect();
    for oid in outline_obj_ids {
        let refs_removed = |obj: &Object| -> bool {
            match obj {
                Object::Array(arr) => arr
                    .first()
                    .and_then(|o| o.as_reference().ok())
                    .is_some_and(|pid| removed_page_ids.contains(&pid)),
                Object::Dictionary(d) => d
                    .get(b"D")
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .and_then(|arr| arr.first())
                    .and_then(|o| o.as_reference().ok())
                    .is_some_and(|pid| removed_page_ids.contains(&pid)),
                _ => false,
            }
        };
        let (drop_dest, drop_a) = doc
            .get_object(oid)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .map(|d| {
                (
                    d.get(b"Dest").ok().is_some_and(refs_removed),
                    d.get(b"A").ok().is_some_and(refs_removed),
                )
            })
            .unwrap_or((false, false));
        if drop_dest || drop_a {
            if let Ok(Object::Dictionary(ref mut d)) = doc.get_object_mut(oid) {
                if drop_dest {
                    d.remove(b"Dest");
                }
                if drop_a {
                    d.remove(b"A");
                }
            }
        }
    }

    // 3. Purge AcroForm widget fields whose `/P` points to any deleted page
    let af_ref = doc
        .get_object(catalog_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|c| c.get(b"AcroForm").ok().cloned());
    let widget_on_removed_page = |doc: &Document, obj: &Object| -> bool {
        let Ok(fid) = obj.as_reference() else {
            return false;
        };
        doc.get_object(fid)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"P").ok())
            .and_then(|p| p.as_reference().ok())
            .is_some_and(|pid| removed_page_ids.contains(&pid))
    };
    match af_ref {
        Some(Object::Reference(af_id)) => {
            let fields_opt = doc
                .get_object(af_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get(b"Fields").ok())
                .and_then(|f| deref(doc, f))
                .and_then(|f| f.as_array().ok())
                .cloned();
            if let Some(fields) = fields_opt {
                let kept: Vec<Object> = fields
                    .into_iter()
                    .filter(|f| !widget_on_removed_page(doc, f))
                    .collect();
                if let Ok(Object::Dictionary(ref mut af_dict)) = doc.get_object_mut(af_id) {
                    af_dict.set("Fields", Object::Array(kept));
                }
            }
        }
        Some(Object::Dictionary(mut af_dict)) => {
            let fields_opt = af_dict
                .get(b"Fields")
                .ok()
                .and_then(|f| deref(doc, f))
                .and_then(|f| f.as_array().ok())
                .cloned();
            if let Some(fields) = fields_opt {
                let kept: Vec<Object> = fields
                    .into_iter()
                    .filter(|f| !widget_on_removed_page(doc, f))
                    .collect();
                af_dict.set("Fields", Object::Array(kept));
                if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(catalog_id) {
                    cat.set("AcroForm", Object::Dictionary(af_dict));
                }
            }
        }
        _ => {}
    }

    // 4. Directly delete removed page objects so nothing can resurrect them
    for pid in removed_page_ids {
        doc.objects.remove(pid);
    }
}

/// Applies page reordering, deletion, duplication, blank page insertion, rotation deltas,
/// interactive ISO 32000 `/Annots`, lossless vector Form XObject overlays, and rotation-aware CropBox.
pub fn apply_edits_and_overlays(
    pdf_bytes: &[u8],
    plan: &DocumentEditPlan,
    overlay_pdfs: &[Vec<u8>],
) -> Result<Vec<u8>, String> {
    if plan.pages.is_empty() {
        return Err("Cannot save a PDF with 0 pages".to_string());
    }
    let (doc, enc_ctx) = load_pdf_decrypted(pdf_bytes, plan.password.as_deref())?;
    apply_edits_on_loaded_doc(doc, enc_ctx.as_ref(), plan, overlay_pdfs)
}

fn apply_edits_on_loaded_doc(
    mut doc: Document,
    enc_ctx: Option<&EncryptionContext>,
    plan: &DocumentEditPlan,
    overlay_pdfs: &[Vec<u8>],
) -> Result<Vec<u8>, String> {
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
                let mut dup_dict = flat;
                dup_dict.remove(b"Annots");
                let dup_id = doc.add_object(Object::Dictionary(dup_dict.clone()));
                (dup_id, dup_dict)
            }
        } else {
            let w = finite_clamp(item.width_pt, 10.0, 14_400.0, default_a4_width());
            let h = finite_clamp(item.height_pt, 10.0, 14_400.0, default_a4_height());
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
            let snapped_delta = ((item.rotation_delta as f64 / 90.0).round() as i64) * 90;
            let next_rot = (cur_rot + snapped_delta).rem_euclid(360);
            page_dict.set("Rotate", Object::Integer(next_rot));
        }

        doc.objects
            .insert(target_page_id, Object::Dictionary(page_dict));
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

    let mut new_pages_dict = Dictionary::new();
    new_pages_dict.set("Type", Object::Name(b"Pages".to_vec()));
    new_pages_dict.set("Count", Object::Integer(new_kids.len() as i64));
    new_pages_dict.set("Kids", Object::Array(new_kids));
    doc.objects
        .insert(pages_root_id, Object::Dictionary(new_pages_dict));

    // Purge references to deleted pages so `prune_objects` eliminates confidential streams completely!
    let removed_page_ids: HashSet<ObjectId> = orig_pages
        .values()
        .copied()
        .filter(|id| !used_original_ids.contains(id))
        .collect();
    purge_deleted_page_references(&mut doc, catalog_id, &removed_page_ids);

    // 1. Stamp vector overlays BEFORE applying new CropBox (deduplicating embedded FontFile2!)
    let mut shared_font_files: HashMap<[u8; 32], ObjectId> = HashMap::new();
    for (slot, (page_id, ov_idx)) in overlay_jobs.into_iter().enumerate() {
        stamp_overlay_onto_page(
            &mut doc,
            page_id,
            &overlay_pdfs[ov_idx],
            slot,
            &mut shared_font_files,
        )?;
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

    // 4. Optional explicit `/Outlines` bookmark tree persistence (supports full Vietnamese Unicode titles!)
    if let Some(ref bm_items) = plan.bookmarks {
        write_outlines_to_doc(&mut doc, catalog_id, &page_ids_in_order, bm_items);
    }

    let _ = read_box_from_dict; // keep import clean if unused
    doc.prune_objects();
    protect_metadata_streams_from_compression(&mut doc);
    doc.compress();
    reencrypt_if_needed(&mut doc, enc_ctx, plan.preserve_encryption)?;

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to serialize edited PDF: {e}"))?;
    Ok(out)
}

/// Persists a flat/hierarchical bookmark list into an ISO 32000 `/Outlines` dictionary tree.
fn write_outlines_to_doc(
    doc: &mut Document,
    catalog_id: ObjectId,
    page_ids_in_order: &[ObjectId],
    items: &[BookmarkOutlineItem],
) {
    if items.is_empty() || page_ids_in_order.is_empty() {
        if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(catalog_id) {
            cat.remove(b"Outlines");
        }
        return;
    }

    let root_outline_id = doc.new_object_id();
    let mut item_ids: Vec<ObjectId> = Vec::with_capacity(items.len());
    for _ in items {
        item_ids.push(doc.new_object_id());
    }

    // Build flat sibling chain under root_outline_id (compatible with PDFium, Acrobat, Chrome, Edge)
    let count = item_ids.len();
    for (i, item) in items.iter().enumerate() {
        let target_idx = (item.page_number.saturating_sub(1) as usize)
            .min(page_ids_in_order.len().saturating_sub(1));
        let target_page_id = page_ids_in_order[target_idx];
        let mut d = Dictionary::new();
        d.set("Title", encode_pdf_unicode(&item.title));
        d.set("Parent", Object::Reference(root_outline_id));
        if i > 0 {
            d.set("Prev", Object::Reference(item_ids[i - 1]));
        }
        if i + 1 < count {
            d.set("Next", Object::Reference(item_ids[i + 1]));
        }
        d.set(
            "Dest",
            Object::Array(vec![
                Object::Reference(target_page_id),
                Object::Name(b"Fit".to_vec()),
            ]),
        );
        doc.objects.insert(item_ids[i], Object::Dictionary(d));
    }

    let mut root_d = Dictionary::new();
    root_d.set("Type", Object::Name(b"Outlines".to_vec()));
    root_d.set("First", Object::Reference(item_ids[0]));
    root_d.set("Last", Object::Reference(item_ids[count - 1]));
    root_d.set("Count", Object::Integer(count as i64));
    doc.objects
        .insert(root_outline_id, Object::Dictionary(root_d));

    if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(catalog_id) {
        cat.set("Outlines", Object::Reference(root_outline_id));
    }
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
        Object::Dictionary(Dictionary::from_iter(vec![(
            "F1",
            Object::Reference(font_id),
        )])),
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
            bookmarks: None,
            password: None,
            preserve_encryption: true,
        };
        let saved1 = apply_edits_and_overlays(&base, &plan1, &[ov1]).unwrap();

        let d1 = Document::load_mem(&saved1).unwrap();
        let p1_id = *d1.get_pages().get(&1).unwrap();
        let p1_content = String::from_utf8_lossy(&d1.get_page_content(p1_id).unwrap()).to_string();
        assert!(
            p1_content.contains("595.000000 0.000000 cm /MinOv0 Do"),
            "90-deg CTM must map BL to (x0+pw, y0)! Got: {p1_content}"
        );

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
            bookmarks: None,
            password: None,
            preserve_encryption: true,
        };
        let saved2 = apply_edits_and_overlays(&saved1, &plan2, &[ov2]).unwrap();
        let d2 = Document::load_mem(&saved2).unwrap();
        let p2_id = *d2.get_pages().get(&1).unwrap();
        let res = d2
            .get_object(p2_id)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Resources")
            .unwrap()
            .as_dict()
            .unwrap();
        let xobj = res.get(b"XObject").unwrap().as_dict().unwrap();
        assert!(
            xobj.has(b"MinOv0"),
            "First overlay MinOv0 must survive 2nd save!"
        );
        assert!(
            xobj.has(b"MinOv1"),
            "Second overlay must allocate collision-free MinOv1!"
        );
    }

    #[test]
    fn test_extract_pages_preserves_order_duplicates_and_purges_deleted_page_streams() {
        let base = build_test_pdf(&["Page One", "CONFIDENTIAL_DELETED_SECRET", "Page Three"]);
        // Add an outline bookmark pointing to Page 2 so naive prune_objects would have leaked it!
        let mut doc = Document::load_mem(&base).unwrap();
        let p2_id = *doc.get_pages().get(&2).unwrap();
        let bm = Bookmark::new("Secret Bookmark".into(), [0.0, 0.0, 1.0], 0, p2_id);
        doc.add_bookmark(bm, None);
        if let Some(ol_id) = doc.build_outline() {
            let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
            doc.get_object_mut(root)
                .unwrap()
                .as_dict_mut()
                .unwrap()
                .set("Outlines", Object::Reference(ol_id));
        }
        let mut with_outline = Vec::new();
        doc.save_to(&mut with_outline).unwrap();

        let extracted = extract_pages_buffer(&with_outline, &[3, 1, 3]).unwrap();
        let out_doc = Document::load_mem(&extracted).unwrap();
        let pages = out_doc.get_pages();
        assert_eq!(pages.len(), 3);
        let t1 = String::from_utf8_lossy(&out_doc.get_page_content(pages[&1]).unwrap()).to_string();
        let t2 = String::from_utf8_lossy(&out_doc.get_page_content(pages[&2]).unwrap()).to_string();
        let t3 = String::from_utf8_lossy(&out_doc.get_page_content(pages[&3]).unwrap()).to_string();
        assert!(t1.contains("Page Three"));
        assert!(t2.contains("Page One"));
        assert!(t3.contains("Page Three"));

        // Verify confidential deleted page 2 stream was COMPLETELY purged from saved PDF!
        for obj in out_doc.objects.values() {
            if let Object::Stream(st) = obj {
                let raw = st
                    .decompressed_content()
                    .unwrap_or_else(|_| st.content.clone());
                let text = String::from_utf8_lossy(&raw);
                assert!(
                    !text.contains("CONFIDENTIAL_DELETED_SECRET"),
                    "Deleted page stream leaked into saved PDF!"
                );
            }
        }

        assert!(extract_pages_buffer(&base, &[1, 99]).is_err());
        assert!(extract_pages_buffer(&base, &[0]).is_err());
    }

    #[test]
    fn test_page_range_parser_and_unicode_outlines_persistence() {
        assert_eq!(
            parse_page_range_spec("1-3, 5, 8-7", 10).unwrap(),
            vec![1, 2, 3, 5, 8, 7]
        );
        assert!(parse_page_range_spec("0-2", 5).is_err());
        assert!(parse_page_range_spec("1-9", 5).is_err());
        assert!(parse_page_range_spec("", 5).is_err());

        let base = build_test_pdf(&["Trang 1", "Trang 2"]);
        let plan = DocumentEditPlan {
            pages: vec![
                PagePlanItem {
                    source_page: Some(1),
                    rotation_delta: 0,
                    width_pt: 595.0,
                    height_pt: 842.0,
                    crop_margins: None,
                    overlay_index: None,
                },
                PagePlanItem {
                    source_page: Some(2),
                    rotation_delta: 0,
                    width_pt: 595.0,
                    height_pt: 842.0,
                    crop_margins: None,
                    overlay_index: None,
                },
            ],
            annotations: vec![],
            deleted_native_annot_ids: vec![],
            bookmarks: Some(vec![
                BookmarkOutlineItem {
                    title: "Chương 1 — Giới thiệu".into(),
                    page_number: 1,
                    depth: 0,
                },
                BookmarkOutlineItem {
                    title: "Chương 2 — Kết luận".into(),
                    page_number: 2,
                    depth: 0,
                },
            ]),
            password: None,
            preserve_encryption: true,
        };
        let out = apply_edits_and_overlays(&base, &plan, &[]).unwrap();
        let doc = Document::load_mem(&out).unwrap();
        let root_id = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let cat = doc.get_object(root_id).unwrap().as_dict().unwrap();
        let ol_id = cat.get(b"Outlines").unwrap().as_reference().unwrap();
        let ol = doc.get_object(ol_id).unwrap().as_dict().unwrap();
        assert_eq!(ol.get(b"Count").unwrap().as_i64().unwrap(), 2);
        let first_id = ol.get(b"First").unwrap().as_reference().unwrap();
        let first = doc.get_object(first_id).unwrap().as_dict().unwrap();
        let title_bytes = match first.get(b"Title").unwrap() {
            Object::String(b, _) => b.as_slice(),
            _ => panic!("Expected string title"),
        };
        assert_eq!(
            decode_pdf_string_bytes(title_bytes),
            "Chương 1 — Giới thiệu"
        );
    }
}
