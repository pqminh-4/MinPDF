use lopdf::{Bookmark, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePlanItem {
    /// 1-based original source page number, or None for a newly inserted blank page.
    pub source_page: Option<u32>,
    /// Additional clockwise rotation in degrees (0, 90, 180, 270).
    #[serde(default)]
    pub rotation_delta: i32,
    /// Blank page dimensions in PDF points (used when source_page is None).
    #[serde(default = "default_a4_width")]
    pub width_pt: f64,
    #[serde(default = "default_a4_height")]
    pub height_pt: f64,
    /// Optional normalized crop margins [left, top, right, bottom] in 0..0.45.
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentEditPlan {
    pub pages: Vec<PagePlanItem>,
}

fn obj_to_f64(o: &Object) -> Option<f64> {
    match o {
        Object::Real(v) => Some(*v as f64),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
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
    let arr = match obj {
        Object::Array(a) => a,
        Object::Reference(id) => doc.get_object(*id).ok()?.as_array().ok()?,
        _ => return None,
    };
    if arr.len() < 4 {
        return None;
    }
    Some([
        obj_to_f64(&arr[0])?,
        obj_to_f64(&arr[1])?,
        obj_to_f64(&arr[2])?,
        obj_to_f64(&arr[3])?,
    ])
}

pub fn merge_pdf_buffers(buffers: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    if buffers.is_empty() {
        return Err("No PDF files provided to merge".to_string());
    }
    if buffers.len() == 1 {
        return Ok(buffers[0].clone());
    }

    let mut documents = Vec::with_capacity(buffers.len());
    for (idx, buf) in buffers.iter().enumerate() {
        let doc = Document::load_mem(buf)
            .map_err(|e| format!("Failed to parse PDF #{}: {e}", idx + 1))?;
        documents.push(doc);
    }

    let mut max_id = 1u32;
    let mut ordered_pages: Vec<(ObjectId, Dictionary)> = Vec::new();
    let mut doc_start_page_indices: Vec<usize> = Vec::new();
    let mut documents_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut merged = Document::with_version("1.7");

    for mut doc in documents {
        doc.renumber_objects_with(max_id);
        max_id = doc
            .objects
            .keys()
            .map(|(id, _)| *id)
            .max()
            .unwrap_or(doc.max_id)
            + 1;

        let pages_map = doc.get_pages();
        if !pages_map.is_empty() {
            doc_start_page_indices.push(ordered_pages.len() + 1);
        }
        for (_, object_id) in pages_map {
            if let Some(flattened) = flatten_page_inheritance(&doc, object_id) {
                ordered_pages.push((object_id, flattened));
            }
        }
        documents_objects.extend(doc.objects);
    }

    if ordered_pages.is_empty() {
        return Err("Source PDFs contain 0 pages".to_string());
    }

    let mut catalog_object: Option<(ObjectId, Dictionary)> = None;
    let mut pages_object_id: Option<ObjectId> = None;

    for (object_id, object) in documents_objects.iter() {
        match object.type_name().unwrap_or("") {
            "Catalog" => {
                if catalog_object.is_none() {
                    if let Ok(dict) = object.as_dict() {
                        catalog_object = Some((*object_id, dict.clone()));
                    }
                }
            }
            "Pages" => {
                if pages_object_id.is_none() {
                    pages_object_id = Some(*object_id);
                }
            }
            "Page" | "Outlines" | "Outline" => {}
            _ => {
                merged.objects.insert(*object_id, object.clone());
            }
        }
    }

    let pages_id = pages_object_id.ok_or("Missing Pages dictionary in source PDFs")?;
    let (catalog_id, mut catalog_dict) =
        catalog_object.ok_or("Missing Catalog dictionary in source PDFs")?;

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
    merged
        .objects
        .insert(catalog_id, Object::Dictionary(catalog_dict));

    merged.trailer.set("Root", Object::Reference(catalog_id));
    merged.max_id = merged.objects.keys().map(|(id, _)| *id).max().unwrap_or(1);
    merged.renumber_objects();
    merged.adjust_zero_pages();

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

pub fn extract_pages_buffer(bytes: &[u8], keep_pages_1based: &[u32]) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?;
    let all_pages = doc.get_pages();
    let total = all_pages.len() as u32;
    let to_delete: Vec<u32> = (1..=total)
        .filter(|p| !keep_pages_1based.contains(p))
        .collect();

    if to_delete.len() == total as usize {
        return Err("Page range resulted in 0 pages".to_string());
    }

    doc.delete_pages(&to_delete);
    doc.prune_objects();
    doc.compress();

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to serialize extracted PDF: {e}"))?;
    Ok(out)
}

/// Stamps a single-page transparent vector overlay PDF (e.g. generated by SkiaSharp)
/// cleanly onto `target_page_id` as a native PDF Form XObject (`/Subtype /Form`),
/// preserving 100% of original page text, vector paths, links, and fonts.
fn stamp_overlay_onto_page(
    doc: &mut Document,
    target_page_id: ObjectId,
    overlay_bytes: &[u8],
    overlay_slot: usize,
) -> Result<(), String> {
    let mut ov_doc = Document::load_mem(overlay_bytes)
        .map_err(|e| format!("Failed to parse overlay PDF #{overlay_slot}: {e}"))?;
    let next_start = doc.objects.keys().map(|(id, _)| *id).max().unwrap_or(doc.max_id) + 2;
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

    let ov_bbox = resolve_box(&ov_doc, &ov_page_dict, b"MediaBox").unwrap_or([0.0, 0.0, 595.28, 841.89]);
    let ov_resources = match ov_page_dict.get(b"Resources") {
        Ok(Object::Reference(rid)) => ov_doc
            .get_object(*rid)
            .ok()
            .cloned()
            .unwrap_or_else(|| Object::Dictionary(Dictionary::new())),
        Ok(obj) => obj.clone(),
        Err(_) => Object::Dictionary(Dictionary::new()),
    };

    // Copy all supporting objects (fonts, font descriptors, ExtGState, images, XObjects) into target doc
    for (&oid, obj) in &ov_doc.objects {
        match obj.type_name().unwrap_or("") {
            "Catalog" | "Pages" | "Page" => continue,
            _ => {
                doc.objects.insert(oid, obj.clone());
            }
        }
    }
    doc.max_id = doc.objects.keys().map(|(id, _)| *id).max().unwrap_or(doc.max_id);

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
        let rot = pdict
            .get(b"Rotate")
            .ok()
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(0)
            .rem_euclid(360);
        (bbox, rot)
    };

    let x0 = page_box[0];
    let y0 = page_box[1];
    let pw = (page_box[2] - page_box[0]).max(1.0);
    let ph = (page_box[3] - page_box[1]).max(1.0);
    let ov_w = (ov_bbox[2] - ov_bbox[0]).max(1.0);
    let ov_h = (ov_bbox[3] - ov_bbox[1]).max(1.0);

    let ctm_cmd = match page_rotate {
        90 => {
            let sx = ph / ov_w;
            let sy = pw / ov_h;
            format!("0 {:.6} {:.6} 0 {:.6} {:.6} cm", -sx, sy, x0, y0 + ph)
        }
        180 => {
            let sx = pw / ov_w;
            let sy = ph / ov_h;
            format!("{:.6} 0 0 {:.6} {:.6} {:.6} cm", -sx, -sy, x0 + pw, y0 + ph)
        }
        270 => {
            let sx = ph / ov_w;
            let sy = pw / ov_h;
            format!("0 {:.6} {:.6} 0 {:.6} {:.6} cm", sx, -sy, x0 + pw, y0)
        }
        _ => {
            let sx = pw / ov_w;
            let sy = ph / ov_h;
            format!("{:.6} 0 0 {:.6} {:.6} {:.6} cm", sx, sy, x0, y0)
        }
    };

    let xobj_name = format!("MinOv{overlay_slot}");

    // Ensure target page has its own mutable /Resources -> /XObject dictionary containing xobj_name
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
    xobj_dict.set(xobj_name.as_bytes(), Object::Reference(form_id));
    res_dict.set("XObject", Object::Dictionary(xobj_dict));

    // Wrap original page content in `q ... Q` so unbalanced graphics state cannot clip our overlay
    let q_open_id = doc.add_object(Object::Stream(Stream::new(Dictionary::new(), b"q\n".to_vec())));
    let overlay_call = format!("Q\nq {ctm_cmd} /{xobj_name} Do Q\n");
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

/// Applies page reordering, deletion, duplication, blank page insertion, rotation deltas,
/// crop margins, and lossless Skia Form XObject vector overlay stamping in one native pass.
pub fn apply_edits_and_overlays(
    pdf_bytes: &[u8],
    plan: &DocumentEditPlan,
    overlay_pdfs: &[Vec<u8>],
) -> Result<Vec<u8>, String> {
    if plan.pages.is_empty() {
        return Err("Cannot save a PDF with 0 pages".to_string());
    }

    let mut doc = Document::load_mem(pdf_bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?;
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
    let mut overlay_jobs: Vec<(ObjectId, usize)> = Vec::new();

    for (slot_idx, item) in plan.pages.iter().enumerate() {
        let (target_page_id, mut page_dict) = if let Some(src_num) = item.source_page {
            let orig_id = orig_pages
                .get(&src_num)
                .copied()
                .ok_or_else(|| format!("Source page #{src_num} out of range"))?;
            let flat = snapshots
                .get(&src_num)
                .cloned()
                .ok_or_else(|| format!("Missing snapshot for page #{src_num}"))?;
            // Reuse original ObjectId on first occurrence (keeps internal links/bookmarks valid),
            // allocate a fresh ObjectId if the same source page was duplicated!
            if used_original_ids.insert(orig_id) {
                (orig_id, flat)
            } else {
                let dup_id = doc.add_object(Object::Dictionary(flat.clone()));
                (dup_id, flat)
            }
        } else {
            let mut blank = Dictionary::new();
            blank.set("Type", Object::Name(b"Page".to_vec()));
            blank.set(
                "MediaBox",
                Object::Array(vec![
                    Object::Integer(0),
                    Object::Integer(0),
                    Object::Real(item.width_pt as f32),
                    Object::Real(item.height_pt as f32),
                ]),
            );
            blank.set("Resources", Object::Dictionary(Dictionary::new()));
            let blank_id = doc.add_object(Object::Dictionary(blank.clone()));
            (blank_id, blank)
        };

        page_dict.set("Parent", Object::Reference(pages_root_id));

        if item.rotation_delta != 0 {
            let cur_rot = page_dict
                .get(b"Rotate")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0);
            let next_rot = (cur_rot + item.rotation_delta as i64).rem_euclid(360);
            page_dict.set("Rotate", Object::Integer(next_rot));
        }

        if let Some([ml, mt, mr, mb]) = item.crop_margins {
            if ml > 0.0 || mt > 0.0 || mr > 0.0 || mb > 0.0 {
                if let Some([x0, y0, x1, y1]) = resolve_box(&doc, &page_dict, b"CropBox")
                    .or_else(|| resolve_box(&doc, &page_dict, b"MediaBox"))
                {
                    let w = (x1 - x0).max(1.0);
                    let h = (y1 - y0).max(1.0);
                    let nx0 = x0 + w * ml.clamp(0.0, 0.45);
                    let ny0 = y0 + h * mb.clamp(0.0, 0.45);
                    let nx1 = x1 - w * mr.clamp(0.0, 0.45);
                    let ny1 = y1 - h * mt.clamp(0.0, 0.45);
                    if nx1 > nx0 + 10.0 && ny1 > ny0 + 10.0 {
                        page_dict.set(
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
        }

        doc.objects.insert(target_page_id, Object::Dictionary(page_dict));
        new_kids.push(Object::Reference(target_page_id));

        if let Some(ov_idx) = item.overlay_index {
            if ov_idx < overlay_pdfs.len() && !overlay_pdfs[ov_idx].is_empty() {
                overlay_jobs.push((target_page_id, ov_idx + slot_idx * 0));
            }
        }
    }

    // Replace root /Pages dictionary with flat ordered Kids array
    let mut new_pages_dict = Dictionary::new();
    new_pages_dict.set("Type", Object::Name(b"Pages".to_vec()));
    new_pages_dict.set("Count", Object::Integer(new_kids.len() as i64));
    new_pages_dict.set("Kids", Object::Array(new_kids));
    doc.objects
        .insert(pages_root_id, Object::Dictionary(new_pages_dict));

    // Stamp vector overlays onto their target pages
    for (slot, (page_id, ov_idx)) in overlay_jobs.into_iter().enumerate() {
        stamp_overlay_onto_page(&mut doc, page_id, &overlay_pdfs[ov_idx], slot)?;
    }

    doc.prune_objects();
    doc.compress();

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
