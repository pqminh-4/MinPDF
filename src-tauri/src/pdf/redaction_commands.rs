use crate::pdf::security_commands::scrub_metadata_internal;
use crate::pdf::structure_commands::remove_text_operators_in_rect_internal;
use crate::pdf::{extract_header_params, extract_raw_body};
use lopdf::{Document, Object};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Request, Response};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedactionRegionDto {
    pub page_number: u32,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

fn obj_to_f64(o: &Object) -> Option<f64> {
    match o {
        Object::Real(v) => Some(*v as f64),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

fn annot_intersects_region(doc: &Document, annot_obj: &Object, region: &RedactionRegionDto) -> bool {
    let dict = match annot_obj {
        Object::Reference(id) => match doc.get_object(*id) {
            Ok(Object::Dictionary(d)) => d,
            _ => return false,
        },
        Object::Dictionary(d) => d,
        _ => return false,
    };
    let Ok(Object::Array(rect_arr)) = dict.get(b"Rect") else {
        return false;
    };
    if rect_arr.len() < 4 {
        return false;
    }
    let (Some(ax0), Some(ay0), Some(ax1), Some(ay1)) = (
        obj_to_f64(&rect_arr[0]),
        obj_to_f64(&rect_arr[1]),
        obj_to_f64(&rect_arr[2]),
        obj_to_f64(&rect_arr[3]),
    ) else {
        return false;
    };
    let a = [ax0.min(ax1), ay0.min(ay1), ax0.max(ax1), ay0.max(ay1)];
    let b = [
        region.x0.min(region.x1),
        region.y0.min(region.y1),
        region.x0.max(region.x1),
        region.y0.max(region.y1),
    ];
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

pub fn sanitize_redacted_pdf_internal(
    bytes: &[u8],
    regions: &[RedactionRegionDto],
) -> Result<Vec<u8>, String> {
    let mut current = bytes.to_vec();

    // 1. Surgically strip underlying text operators inside every redacted rectangle (CTM + Form XObjects aware)
    for region in regions {
        current = remove_text_operators_in_rect_internal(
            &current,
            region.page_number,
            [region.x0, region.y0, region.x1, region.y1],
        )?;
    }

    // 2. Strip ONLY annotations whose /Rect intersects a redaction region (preserving non-redacted links/comments)
    let mut doc = Document::load_mem(&current).map_err(|e| format!("Failed to parse PDF: {e}"))?;
    let pages = doc.get_pages();

    let mut page_nums: Vec<u32> = regions.iter().map(|r| r.page_number).collect();
    page_nums.sort_unstable();
    page_nums.dedup();

    for page_num in page_nums {
        let Some(&page_id) = pages.get(&page_num) else {
            continue;
        };
        let page_regions: Vec<&RedactionRegionDto> = regions
            .iter()
            .filter(|r| r.page_number == page_num)
            .collect();

        // Read existing /Annots array (direct or indirect)
        let annots_entry = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Annots").ok().cloned());

        let Some(annots_obj) = annots_entry else {
            continue;
        };

        let (annots_ref_id, items) = match annots_obj {
            Object::Array(arr) => (None, arr),
            Object::Reference(arr_id) => match doc.get_object(arr_id) {
                Ok(Object::Array(arr)) => (Some(arr_id), arr.clone()),
                _ => continue,
            },
            _ => continue,
        };

        let kept: Vec<Object> = items
            .into_iter()
            .filter(|item| {
                !page_regions
                    .iter()
                    .any(|reg| annot_intersects_region(&doc, item, reg))
            })
            .collect();

        if let Some(arr_id) = annots_ref_id {
            doc.objects.insert(arr_id, Object::Array(kept));
        } else if let Ok(Object::Dictionary(ref mut page_dict)) = doc.get_object_mut(page_id) {
            if kept.is_empty() {
                page_dict.remove(b"Annots");
            } else {
                page_dict.set("Annots", Object::Array(kept));
            }
        }
    }

    doc.prune_objects();
    let mut sanitized = Vec::new();
    doc.save_to(&mut sanitized)
        .map_err(|e| format!("Failed to serialize sanitized PDF: {e}"))?;

    // 3. Scrub residual XMP/Info metadata fragments
    scrub_metadata_internal(&sanitized)
}

#[derive(Deserialize)]
struct SanitizeParams {
    regions: Vec<RedactionRegionDto>,
}

#[tauri::command]
pub fn sanitize_redacted_pdf_native(request: Request<'_>) -> Result<Response, String> {
    let params: SanitizeParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?;
    let out = sanitize_redacted_pdf_internal(bytes, &params.regions)?;
    Ok(Response::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::structure_commands::build_test_pdf;
    use lopdf::Dictionary;

    #[test]
    fn test_true_redaction_purges_sensitive_text_and_keeps_unrelated_annots() {
        let pdf = build_test_pdf(&["CCCD: 079200123456"]);
        // Add two annotations: one overlapping the redacted area, one far away (bottom of page)
        let mut doc = Document::load_mem(&pdf).unwrap();
        let page_id = *doc.get_pages().get(&1).unwrap();
        let hit_annot = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Annot".to_vec())),
            ("Subtype", Object::Name(b"Link".to_vec())),
            ("Rect", Object::Array(vec![70.into(), 712.into(), 220.into(), 732.into()])),
        ]));
        let safe_annot = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Annot".to_vec())),
            ("Subtype", Object::Name(b"Link".to_vec())),
            ("Rect", Object::Array(vec![50.into(), 40.into(), 180.into(), 60.into()])),
        ]));
        if let Ok(Object::Dictionary(ref mut pd)) = doc.get_object_mut(page_id) {
            pd.set(
                "Annots",
                Object::Array(vec![Object::Reference(hit_annot), Object::Reference(safe_annot)]),
            );
        }
        let mut with_annots = Vec::new();
        doc.save_to(&mut with_annots).unwrap();

        let out = sanitize_redacted_pdf_internal(
            &with_annots,
            &[RedactionRegionDto {
                page_number: 1,
                x0: 65.0,
                y0: 710.0,
                x1: 300.0,
                y1: 735.0,
            }],
        )
        .expect("redaction sanitization succeeds");

        let raw = String::from_utf8_lossy(&out);
        assert!(
            !raw.contains("079200123456"),
            "Sensitive string must be irreversibly purged from PDF stream"
        );

        let reloaded = Document::load_mem(&out).unwrap();
        let p1 = *reloaded.get_pages().get(&1).unwrap();
        let p1_dict = reloaded.get_object(p1).unwrap().as_dict().unwrap();
        let annots = p1_dict.get(b"Annots").unwrap().as_array().unwrap();
        assert_eq!(annots.len(), 1, "Only intersecting annotation should be removed");
    }
}
