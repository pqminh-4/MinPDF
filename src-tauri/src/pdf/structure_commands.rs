use crate::pdf::{extract_header_params, extract_raw_body, pack_binary_buffers, unpack_binary_buffers};
use lopdf::content::{Content, Operation};
use lopdf::{Bookmark, Dictionary, Document, Object, ObjectId};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use tauri::ipc::{Request, Response};

/// Flattens inherited Page attributes (MediaBox, CropBox, Resources, Rotate) from ancestor
/// Pages tree nodes directly onto each Page dictionary before merging documents.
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

        let pages_map = doc.get_pages(); // BTreeMap<u32 page_number, ObjectId> -> ordered by page number!
        if !pages_map.is_empty() {
            doc_start_page_indices.push(ordered_pages.len() + 1); // 1-based logical start page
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
                // Prefer the first document's Catalog so AcroForm/Names stay consistent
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

    // Build Outlines AFTER renumber_objects() using the fresh Catalog ID and renumbered Page IDs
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

fn obj_to_f64(obj: &Object) -> Option<f64> {
    match obj {
        Object::Real(v) => Some(*v as f64),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

/// 2D PDF affine matrix [a, b, c, d, e, f] matching ISO 32000 row-vector convention:
/// [x', y', 1] = [x, y, 1] * [[a, b, 0], [c, d, 0], [e, f, 1]]
type Matrix = [f64; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn mat_mul(m1: Matrix, m2: Matrix) -> Matrix {
    [
        m1[0] * m2[0] + m1[1] * m2[2],
        m1[0] * m2[1] + m1[1] * m2[3],
        m1[2] * m2[0] + m1[3] * m2[2],
        m1[2] * m2[1] + m1[3] * m2[3],
        m1[4] * m2[0] + m1[5] * m2[2] + m2[4],
        m1[4] * m2[1] + m1[5] * m2[3] + m2[5],
    ]
}

fn transform_point(m: Matrix, x: f64, y: f64) -> (f64, f64) {
    (
        x * m[0] + y * m[2] + m[4],
        x * m[1] + y * m[3] + m[5],
    )
}

fn rects_intersect(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

fn rect_for_span(total_mat: Matrix, local_x0: f64, local_x1: f64, font_size: f64) -> [f64; 4] {
    let y_bot = -0.22 * font_size;
    let y_top = 0.88 * font_size;
    let corners = [
        transform_point(total_mat, local_x0, y_bot),
        transform_point(total_mat, local_x1, y_bot),
        transform_point(total_mat, local_x0, y_top),
        transform_point(total_mat, local_x1, y_top),
    ];
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (cx, cy) in corners {
        if cx < min_x {
            min_x = cx;
        }
        if cy < min_y {
            min_y = cy;
        }
        if cx > max_x {
            max_x = cx;
        }
        if cy > max_y {
            max_y = cy;
        }
    }
    [min_x, min_y, max_x, max_y]
}

/// Checks if a byte slice looks like single-byte Latin/ASCII text (as opposed to 2-byte CID glyph IDs).
fn is_printable_single_byte(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    let printable = bytes
        .iter()
        .filter(|&&b| (0x20..=0x7E).contains(&b) || b == b'\t')
        .count();
    printable * 10 >= bytes.len() * 8
}

/// Surgically removes or masks characters inside a PDF string operand that overlap `target_rect`.
/// Returns `(Option<Object>, advance_local_x)`.
fn filter_text_string_operand(
    obj: &Object,
    total_mat: Matrix,
    font_size: f64,
    horiz_scale: f64,
    char_space: f64,
    target_rect: [f64; 4],
) -> (Option<Object>, f64) {
    let Object::String(bytes, fmt) = obj else {
        return (Some(obj.clone()), 0.0);
    };
    if bytes.is_empty() {
        return (Some(obj.clone()), 0.0);
    }

    // Estimate glyph width in text space (proportional average ~0.52 * fontSize)
    let is_single_byte = is_printable_single_byte(bytes);
    let glyph_count = if is_single_byte {
        bytes.len()
    } else {
        (bytes.len() / 2).max(1)
    };
    let approx_glyph_w = (font_size * 0.52 + char_space) * horiz_scale;
    let total_w = approx_glyph_w * (glyph_count as f64);

    let full_bbox = rect_for_span(total_mat, 0.0, total_w, font_size);
    if !rects_intersect(full_bbox, target_rect) {
        return (Some(obj.clone()), total_w);
    }

    // Partial character-level redaction for single-byte strings so non-redacted prefix/suffix remains intact!
    if is_single_byte {
        let mut out_bytes = Vec::with_capacity(bytes.len());
        let mut kept_any_visible = false;
        for (idx, &ch) in bytes.iter().enumerate() {
            let cx0 = (idx as f64) * approx_glyph_w;
            let cx1 = cx0 + approx_glyph_w;
            let char_bbox = rect_for_span(total_mat, cx0, cx1, font_size);
            if rects_intersect(char_bbox, target_rect) {
                out_bytes.push(b' ');
            } else {
                out_bytes.push(ch);
                if ch != b' ' {
                    kept_any_visible = true;
                }
            }
        }
        if !kept_any_visible {
            return (None, total_w);
        }
        return (Some(Object::String(out_bytes, *fmt)), total_w);
    }

    // For CID/Identity-H multi-byte encoded strings, drop the overlapping run completely so zero sensitive bytes remain
    (None, total_w)
}

fn resolve_xobject_dict(doc: &Document, resources_obj: &Object) -> Option<Dictionary> {
    let res_dict = match resources_obj {
        Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok()?,
        Object::Dictionary(d) => d,
        _ => return None,
    };
    let xobj = res_dict.get(b"XObject").ok()?;
    match xobj {
        Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok().cloned(),
        Object::Dictionary(d) => Some(d.clone()),
        _ => None,
    }
}

fn strip_stream_operations(
    doc: &mut Document,
    content_bytes: &[u8],
    resources_opt: Option<Object>,
    initial_ctm: Matrix,
    target_rect: [f64; 4],
    depth: u8,
) -> Result<(Vec<u8>, bool), String> {
    let content = Content::decode(content_bytes)
        .map_err(|e| format!("Failed to decode content stream: {e}"))?;

    let mut ctm = initial_ctm;
    let mut ctm_stack: Vec<Matrix> = Vec::new();
    let mut tm = IDENTITY;
    let mut tlm = IDENTITY;
    let mut in_text = false;
    let mut font_size = 12.0f64;
    let mut leading = 0.0f64;
    let mut horiz_scale = 1.0f64;
    let mut char_space = 0.0f64;
    let mut modified = false;

    let mut new_ops: Vec<Operation> = Vec::with_capacity(content.operations.len());

    for op in content.operations {
        match op.operator.as_str() {
            "q" => {
                ctm_stack.push(ctm);
                new_ops.push(op);
            }
            "Q" => {
                if let Some(prev) = ctm_stack.pop() {
                    ctm = prev;
                }
                new_ops.push(op);
            }
            "cm" if op.operands.len() >= 6 => {
                if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                    obj_to_f64(&op.operands[0]),
                    obj_to_f64(&op.operands[1]),
                    obj_to_f64(&op.operands[2]),
                    obj_to_f64(&op.operands[3]),
                    obj_to_f64(&op.operands[4]),
                    obj_to_f64(&op.operands[5]),
                ) {
                    ctm = mat_mul([a, b, c, d, e, f], ctm);
                }
                new_ops.push(op);
            }
            "BT" => {
                in_text = true;
                tm = IDENTITY;
                tlm = IDENTITY;
                new_ops.push(op);
            }
            "ET" => {
                in_text = false;
                new_ops.push(op);
            }
            "Tf" if op.operands.len() >= 2 => {
                if let Some(sz) = obj_to_f64(&op.operands[1]) {
                    font_size = sz.abs().max(1.0);
                }
                new_ops.push(op);
            }
            "TL" if !op.operands.is_empty() => {
                if let Some(l) = obj_to_f64(&op.operands[0]) {
                    leading = l;
                }
                new_ops.push(op);
            }
            "Tz" if !op.operands.is_empty() => {
                if let Some(s) = obj_to_f64(&op.operands[0]) {
                    horiz_scale = (s / 100.0).max(0.05);
                }
                new_ops.push(op);
            }
            "Tc" if !op.operands.is_empty() => {
                if let Some(c) = obj_to_f64(&op.operands[0]) {
                    char_space = c;
                }
                new_ops.push(op);
            }
            "Tm" if op.operands.len() >= 6 => {
                if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                    obj_to_f64(&op.operands[0]),
                    obj_to_f64(&op.operands[1]),
                    obj_to_f64(&op.operands[2]),
                    obj_to_f64(&op.operands[3]),
                    obj_to_f64(&op.operands[4]),
                    obj_to_f64(&op.operands[5]),
                ) {
                    tm = [a, b, c, d, e, f];
                    tlm = tm;
                }
                new_ops.push(op);
            }
            "Td" if op.operands.len() >= 2 => {
                if let (Some(tx), Some(ty)) = (obj_to_f64(&op.operands[0]), obj_to_f64(&op.operands[1])) {
                    tlm = mat_mul([1.0, 0.0, 0.0, 1.0, tx, ty], tlm);
                    tm = tlm;
                }
                new_ops.push(op);
            }
            "TD" if op.operands.len() >= 2 => {
                if let (Some(tx), Some(ty)) = (obj_to_f64(&op.operands[0]), obj_to_f64(&op.operands[1])) {
                    leading = -ty;
                    tlm = mat_mul([1.0, 0.0, 0.0, 1.0, tx, ty], tlm);
                    tm = tlm;
                }
                new_ops.push(op);
            }
            "T*" => {
                tlm = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -leading], tlm);
                tm = tlm;
                new_ops.push(op);
            }
            "Tj" | "'" | "\"" if in_text => {
                if op.operator == "'" || op.operator == "\"" {
                    tlm = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -leading], tlm);
                    tm = tlm;
                }
                let str_idx = if op.operator == "\"" { 2 } else { 0 };
                if let Some(str_obj) = op.operands.get(str_idx) {
                    let total_mat = mat_mul(tm, ctm);
                    let (filtered, adv) = filter_text_string_operand(
                        str_obj,
                        total_mat,
                        font_size,
                        horiz_scale,
                        char_space,
                        target_rect,
                    );
                    tm = mat_mul([1.0, 0.0, 0.0, 1.0, adv, 0.0], tm);
                    match filtered {
                        Some(new_obj) => {
                            if new_obj != *str_obj {
                                modified = true;
                            }
                            let mut next_operands = op.operands.clone();
                            next_operands[str_idx] = new_obj;
                            new_ops.push(Operation::new(&op.operator, next_operands));
                        }
                        None => {
                            modified = true;
                            if op.operator == "'" || op.operator == "\"" {
                                // Preserve line advancement even when string is removed
                                new_ops.push(Operation::new("T*", vec![]));
                            }
                        }
                    }
                } else {
                    new_ops.push(op);
                }
            }
            "TJ" if in_text => {
                if let Some(Object::Array(items)) = op.operands.first() {
                    let mut next_items: Vec<Object> = Vec::with_capacity(items.len());
                    let mut any_string_kept = false;
                    for item in items {
                        match item {
                            Object::String(_, _) => {
                                let total_mat = mat_mul(tm, ctm);
                                let (filtered, adv) = filter_text_string_operand(
                                    item,
                                    total_mat,
                                    font_size,
                                    horiz_scale,
                                    char_space,
                                    target_rect,
                                );
                                tm = mat_mul([1.0, 0.0, 0.0, 1.0, adv, 0.0], tm);
                                match filtered {
                                    Some(kept) => {
                                        if kept != *item {
                                            modified = true;
                                        }
                                        next_items.push(kept);
                                        any_string_kept = true;
                                    }
                                    None => {
                                        modified = true;
                                        // Advance cursor in TJ units (-1000 * adv / font_size) to keep subsequent text aligned
                                        let tj_shift = -(adv / (font_size * horiz_scale)) * 1000.0;
                                        next_items.push(Object::Real(tj_shift as f32));
                                    }
                                }
                            }
                            Object::Integer(n) => {
                                let dx = -(*n as f64) / 1000.0 * font_size * horiz_scale;
                                tm = mat_mul([1.0, 0.0, 0.0, 1.0, dx, 0.0], tm);
                                next_items.push(item.clone());
                            }
                            Object::Real(n) => {
                                let dx = -(*n as f64) / 1000.0 * font_size * horiz_scale;
                                tm = mat_mul([1.0, 0.0, 0.0, 1.0, dx, 0.0], tm);
                                next_items.push(item.clone());
                            }
                            _ => next_items.push(item.clone()),
                        }
                    }
                    if any_string_kept {
                        new_ops.push(Operation::new("TJ", vec![Object::Array(next_items)]));
                    }
                } else {
                    new_ops.push(op);
                }
            }
            "Do" if depth < 4 && !op.operands.is_empty() => {
                // Recurse into Form XObjects so text hidden inside forms is also sanitized
                if let (Some(res_obj), Ok(name_bytes)) = (&resources_opt, op.operands[0].as_name()) {
                    if let Some(xobj_dict) = resolve_xobject_dict(doc, res_obj) {
                        if let Ok(xobj_ref) = xobj_dict.get(name_bytes).and_then(|o| o.as_reference()) {
                            let form_info = doc.get_object(xobj_ref).ok().and_then(|o| {
                                if let Object::Stream(s) = o {
                                    let is_form = s
                                        .dict
                                        .get(b"Subtype")
                                        .ok()
                                        .and_then(|v| v.as_name_str().ok())
                                        == Some("Form");
                                    if !is_form {
                                        return None;
                                    }
                                    let form_matrix = s
                                        .dict
                                        .get(b"Matrix")
                                        .ok()
                                        .and_then(|m| m.as_array().ok())
                                        .and_then(|arr| {
                                            if arr.len() >= 6 {
                                                Some([
                                                    obj_to_f64(&arr[0])?,
                                                    obj_to_f64(&arr[1])?,
                                                    obj_to_f64(&arr[2])?,
                                                    obj_to_f64(&arr[3])?,
                                                    obj_to_f64(&arr[4])?,
                                                    obj_to_f64(&arr[5])?,
                                                ])
                                            } else {
                                                None
                                            }
                                        })
                                        .unwrap_or(IDENTITY);
                                    let form_res = s.dict.get(b"Resources").ok().cloned();
                                    let decompressed = s.decompressed_content().unwrap_or_else(|_| s.content.clone());
                                    Some((decompressed, form_matrix, form_res))
                                } else {
                                    None
                                }
                            });

                            if let Some((form_bytes, form_mat, form_res)) = form_info {
                                let combined_ctm = mat_mul(form_mat, ctm);
                                if let Ok((updated_form_bytes, form_mod)) = strip_stream_operations(
                                    doc,
                                    &form_bytes,
                                    form_res.or_else(|| resources_opt.clone()),
                                    combined_ctm,
                                    target_rect,
                                    depth + 1,
                                ) {
                                    if form_mod {
                                        if let Ok(Object::Stream(ref mut s)) = doc.get_object_mut(xobj_ref) {
                                            s.dict.remove(b"Filter");
                                            s.set_content(updated_form_bytes);
                                        }
                                        modified = true;
                                    }
                                }
                            }
                        }
                    }
                }
                new_ops.push(op);
            }
            _ => new_ops.push(op),
        }
    }

    let encoded = Content {
        operations: new_ops,
    }
    .encode()
    .map_err(|e| format!("Failed to encode updated content stream: {e}"))?;

    Ok((encoded, modified))
}

pub fn remove_text_operators_in_rect_internal(
    bytes: &[u8],
    page_number: u32,
    rect: [f64; 4], // [x0, y0, x1, y1] in raw PDF user-space points (bottom-left origin)
) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?;
    let pages = doc.get_pages();
    let page_id = *pages
        .get(&page_number)
        .ok_or_else(|| format!("Page {page_number} does not exist"))?;

    let content_bytes = doc
        .get_page_content(page_id)
        .map_err(|e| format!("Failed to read page content stream: {e}"))?;

    let page_resources = flatten_page_inheritance(&doc, page_id)
        .and_then(|d| d.get(b"Resources").ok().cloned());

    let target_rect = [
        rect[0].min(rect[2]) - 1.5,
        rect[1].min(rect[3]) - 1.5,
        rect[0].max(rect[2]) + 1.5,
        rect[1].max(rect[3]) + 1.5,
    ];

    let (encoded, _) = strip_stream_operations(
        &mut doc,
        &content_bytes,
        page_resources,
        IDENTITY,
        target_rect,
        0,
    )?;

    doc.change_page_content(page_id, encoded)
        .map_err(|e| format!("Failed to update page content stream: {e}"))?;

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to serialize modified PDF: {e}"))?;
    Ok(out)
}

#[derive(Deserialize)]
struct SplitParams {
    ranges: Vec<Vec<u32>>,
}

#[derive(Deserialize)]
struct RemoveTextParams {
    page_number: u32,
    rect: [f64; 4],
}

#[tauri::command]
pub fn merge_pdfs_native(request: Request<'_>) -> Result<Response, String> {
    let raw = extract_raw_body(&request)?;
    let files = unpack_binary_buffers(raw)?;
    let merged = merge_pdf_buffers(&files)?;
    Ok(Response::new(merged))
}

#[tauri::command]
pub fn split_pdf_native(request: Request<'_>) -> Result<Response, String> {
    let params: SplitParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?;
    let mut outputs = Vec::with_capacity(params.ranges.len());
    for range in params.ranges {
        outputs.push(extract_pages_buffer(bytes, &range)?);
    }
    Ok(Response::new(pack_binary_buffers(&outputs)))
}

#[tauri::command]
pub fn remove_text_operators_in_rect(request: Request<'_>) -> Result<Response, String> {
    let params: RemoveTextParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?;
    let updated = remove_text_operators_in_rect_internal(bytes, params.page_number, params.rect)?;
    Ok(Response::new(updated))
}

#[cfg(test)]
pub(crate) fn build_test_pdf(page_texts: &[&str]) -> Vec<u8> {
    use lopdf::Stream;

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
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Integer(14)]),
                Operation::new("Td", vec![Object::Integer(72), Object::Integer(720)]),
                Operation::new("Tj", vec![Object::string_literal(*text)]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(Dictionary::new(), content.encode().unwrap()));
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()]),
            ),
            ("Contents", Object::Reference(content_id)),
            ("Resources", Object::Reference(resources_id)),
        ]));
        kids.push(Object::Reference(page_id));
    }

    doc.objects.insert(
        pages_id,
        Object::Dictionary(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(kids)),
            ("Count", Object::Integer(page_texts.len() as i64)),
        ])),
    );

    let catalog_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", catalog_id);

    let mut buf = Vec::new();
    doc.save_to(&mut buf).unwrap();
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::Stream;

    #[test]
    fn test_merge_and_split_pdfs_preserves_order_and_outlines() {
        let pdf_a = build_test_pdf(&["Page A1", "Page A2"]);
        let pdf_b = build_test_pdf(&["Page B1"]);
        let merged = merge_pdf_buffers(&[pdf_a, pdf_b]).expect("merge should succeed");
        let loaded = Document::load_mem(&merged).expect("merged should parse");
        assert_eq!(loaded.get_pages().len(), 3);

        // Verify Outlines attached to actual renumbered Catalog
        let catalog_id = loaded.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let catalog = loaded.get_object(catalog_id).unwrap().as_dict().unwrap();
        assert!(catalog.has(b"Outlines"), "Merged PDF catalog should contain Outlines");

        let split = extract_pages_buffer(&merged, &[1, 3]).expect("split should succeed");
        let split_doc = Document::load_mem(&split).expect("split should parse");
        assert_eq!(split_doc.get_pages().len(), 2);
    }

    #[test]
    fn test_remove_text_operators_mid_line_with_ctm() {
        // Build a PDF where CTM shifts text right by +50 and a single line contains label + secret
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
        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![1.into(), 0.into(), 0.into(), 1.into(), 50.into(), 0.into()],
                ),
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Integer(14)]),
                Operation::new("Td", vec![Object::Integer(20), Object::Integer(720)]),
                Operation::new("Tj", vec![Object::string_literal("CCCD: 079200481920")]),
                Operation::new("ET", vec![]),
                Operation::new("Q", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(Dictionary::new(), content.encode().unwrap()));
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            ("MediaBox", Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()])),
            ("Contents", Object::Reference(content_id)),
            ("Resources", Object::Reference(resources_id)),
        ]));
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
                ("Count", Object::Integer(1)),
            ])),
        );
        let catalog_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", catalog_id);
        let mut pdf = Vec::new();
        doc.save_to(&mut pdf).unwrap();

        // Text starts at world x = 50 + 20 = 70. "CCCD: " is 6 chars (~43.7pt -> 70..113.7).
        // Redact ONLY the number portion (x = 114..220), leaving "CCCD:" untouched!
        let updated =
            remove_text_operators_in_rect_internal(&pdf, 1, [114.0, 710.0, 220.0, 738.0])
                .expect("mid-line CTM text surgery should succeed");
        let raw_str = String::from_utf8_lossy(&updated);
        assert!(
            !raw_str.contains("079200481920"),
            "Mid-line secret digits must be purged even when line starts outside rect"
        );
        assert!(
            raw_str.contains("CCCD:"),
            "Non-redacted prefix on same line should be preserved"
        );
    }
}
