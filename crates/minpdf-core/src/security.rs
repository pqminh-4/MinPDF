use crate::crypto::{load_pdf_decrypted, reencrypt_if_needed};
use lopdf::{Dictionary, Document, Object, StringFormat};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PdfMetadataDto {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub keywords: String,
    #[serde(default)]
    pub creator: String,
    #[serde(default)]
    pub producer: String,
}

fn decode_pdf_doc_encoding(bytes: &[u8]) -> String {
    // ISO 32000-1 Annex D.2: 0x18..=0x1F diacritics + 0x80..=0xA0 special chars
    const TABLE_18_1F: [char; 8] = [
        '\u{02D8}', '\u{02C7}', '\u{02C6}', '\u{02D9}', '\u{02DD}', '\u{02DB}', '\u{02DA}',
        '\u{02DC}',
    ];
    const TABLE_80_9F: [char; 32] = [
        '\u{2022}', '\u{2020}', '\u{2021}', '\u{2026}', '\u{2014}', '\u{2013}', '\u{0192}',
        '\u{2044}', '\u{2039}', '\u{203A}', '\u{2212}', '\u{2030}', '\u{201E}', '\u{201C}',
        '\u{201D}', '\u{2018}', '\u{2019}', '\u{201A}', '\u{2122}', '\u{FB01}', '\u{FB02}',
        '\u{0141}', '\u{0152}', '\u{0160}', '\u{0178}', '\u{017D}', '\u{0131}', '\u{0142}',
        '\u{0153}', '\u{0161}', '\u{017E}', '\u{FFFD}',
    ];
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            0x18..=0x1F => out.push(TABLE_18_1F[(b - 0x18) as usize]),
            0x00..=0x17 | 0x20..=0x7E => out.push(b as char),
            0x7F => {}
            0x80..=0x9F => out.push(TABLE_80_9F[(b - 0x80) as usize]),
            0xA0 => out.push('\u{20AC}'),
            0xAD => {}
            _ => out.push(b as char),
        }
    }
    out
}

pub fn decode_pdf_string_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() >= 2 {
        let u16s: Vec<u16> = bytes[2..]
            .as_chunks::<2>().0.iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else if bytes.starts_with(&[0xFF, 0xFE]) && bytes.len() >= 2 {
        let u16s: Vec<u16> = bytes[2..]
            .as_chunks::<2>().0.iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        // PDF 2.0 UTF-8 string with BOM
        String::from_utf8_lossy(&bytes[3..]).into_owned()
    } else if bytes.is_ascii() {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        // Prefer PDFDocEncoding per ISO 32000-1 §7.9.2.2 unless valid multi-byte UTF-8
        decode_pdf_doc_encoding(bytes)
    }
}

pub fn encode_pdf_unicode(value: &str) -> Object {
    if value.is_ascii() {
        Object::String(value.as_bytes().to_vec(), StringFormat::Literal)
    } else {
        let mut bytes = vec![0xFE, 0xFF];
        for unit in value.encode_utf16() {
            bytes.extend_from_slice(&unit.to_be_bytes());
        }
        Object::String(bytes, StringFormat::Hexadecimal)
    }
}

fn extract_str(doc: &Document, dict: &Dictionary, key: &[u8]) -> String {
    let raw_obj = match dict.get(key) {
        Ok(Object::Reference(id)) => doc.get_object(*id).ok(),
        Ok(other) => Some(other),
        Err(_) => None,
    };
    match raw_obj {
        Some(Object::String(bytes, _)) => decode_pdf_string_bytes(bytes),
        _ => String::new(),
    }
}

/// Lightweight XMP tag extractor fallback for PDF 2.0 / XMP-only documents.
fn extract_xmp_tag(xml: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    if let Some(start_idx) = xml.find(&open) {
        if let Some(gt_rel) = xml[start_idx..].find('>') {
            let content_start = start_idx + gt_rel + 1;
            if let Some(end_rel) = xml[content_start..].find(&close) {
                let inner = &xml[content_start..content_start + end_rel];
                // Handle <rdf:Alt><rdf:li ...>text</rdf:li></rdf:Alt> or <rdf:Seq><rdf:li>...</rdf:li></rdf:Seq>
                if let Some(li_start) = inner.find("<rdf:li") {
                    if let Some(li_gt) = inner[li_start..].find('>') {
                        let text_start = li_start + li_gt + 1;
                        if let Some(li_end) = inner[text_start..].find("</rdf:li>") {
                            return inner[text_start..text_start + li_end].trim().to_string();
                        }
                    }
                }
                return inner.trim().to_string();
            }
        }
    }
    String::new()
}

pub fn read_metadata_internal(bytes: &[u8]) -> Result<PdfMetadataDto, String> {
    read_metadata_with_password(bytes, None)
}

pub fn read_metadata_with_password(
    bytes: &[u8],
    password: Option<&str>,
) -> Result<PdfMetadataDto, String> {
    let (doc, _) = load_pdf_decrypted(bytes, password)?;
    let mut dto = PdfMetadataDto::default();

    if let Ok(info_ref) = doc.trailer.get(b"Info") {
        let dict_opt = match info_ref {
            Object::Reference(id) => doc.get_object(*id).ok().and_then(|o| o.as_dict().ok()),
            Object::Dictionary(d) => Some(d),
            _ => None,
        };
        if let Some(dict) = dict_opt {
            dto.title = extract_str(&doc, dict, b"Title");
            dto.author = extract_str(&doc, dict, b"Author");
            dto.subject = extract_str(&doc, dict, b"Subject");
            dto.keywords = extract_str(&doc, dict, b"Keywords");
            dto.creator = extract_str(&doc, dict, b"Creator");
            dto.producer = extract_str(&doc, dict, b"Producer");
        }
    }

    // Fallback to Catalog /Metadata XMP stream if any /Info field is empty
    if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
        if let Ok(catalog) = doc.get_object(root_id).and_then(|o| o.as_dict()) {
            if let Ok(Object::Reference(meta_id)) = catalog.get(b"Metadata") {
                if let Ok(Object::Stream(stream)) = doc.get_object(*meta_id) {
                    let raw = stream
                        .decompressed_content()
                        .unwrap_or_else(|_| stream.content.clone());
                    if let Ok(xml) = std::str::from_utf8(&raw) {
                        if dto.title.is_empty() {
                            dto.title = extract_xmp_tag(xml, "dc:title");
                        }
                        if dto.author.is_empty() {
                            dto.author = extract_xmp_tag(xml, "dc:creator");
                        }
                        if dto.subject.is_empty() {
                            dto.subject = extract_xmp_tag(xml, "dc:description");
                        }
                        if dto.keywords.is_empty() {
                            dto.keywords = extract_xmp_tag(xml, "pdf:Keywords");
                        }
                        if dto.creator.is_empty() {
                            dto.creator = extract_xmp_tag(xml, "xmp:CreatorTool");
                        }
                        if dto.producer.is_empty() {
                            dto.producer = extract_xmp_tag(xml, "pdf:Producer");
                        }
                    }
                }
            }
        }
    }

    Ok(dto)
}

pub fn update_metadata_internal(bytes: &[u8], meta: &PdfMetadataDto) -> Result<Vec<u8>, String> {
    update_metadata_with_password(bytes, meta, None)
}

pub fn update_metadata_with_password(
    bytes: &[u8],
    meta: &PdfMetadataDto,
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    let (mut doc, enc_ctx) = load_pdf_decrypted(bytes, password)?;

    // Preserve existing /Info entries (CreationDate, ModDate, Trapped, custom keys)
    let (existing_info_id, mut info_dict) = match doc.trailer.get(b"Info").ok().cloned() {
        Some(Object::Reference(id)) => {
            let dict = doc
                .get_object(id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            (Some(id), dict)
        }
        Some(Object::Dictionary(d)) => (None, d),
        _ => (None, Dictionary::new()),
    };

    let set_or_remove = |dict: &mut Dictionary, key: &[u8], val: &str| {
        if val.is_empty() {
            dict.remove(key);
        } else {
            dict.set(key, encode_pdf_unicode(val));
        }
    };

    set_or_remove(&mut info_dict, b"Title", &meta.title);
    set_or_remove(&mut info_dict, b"Author", &meta.author);
    set_or_remove(&mut info_dict, b"Subject", &meta.subject);
    set_or_remove(&mut info_dict, b"Keywords", &meta.keywords);
    set_or_remove(&mut info_dict, b"Creator", &meta.creator);
    set_or_remove(&mut info_dict, b"Producer", &meta.producer);

    if let Some(info_id) = existing_info_id {
        doc.objects.insert(info_id, Object::Dictionary(info_dict));
    } else {
        let info_id = doc.add_object(Object::Dictionary(info_dict));
        doc.trailer.set("Info", Object::Reference(info_id));
    }

    // Remove stale XMP /Metadata stream so viewers don't display outdated XMP values over updated /Info
    if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
        if let Ok(Object::Dictionary(ref mut catalog)) = doc.get_object_mut(root_id) {
            catalog.remove(b"Metadata");
        }
    }

    doc.prune_objects();
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to write PDF metadata: {e}"))?;
    Ok(out)
}

fn scrub_object_recursive(obj: &mut Object) {
    match obj {
        Object::Dictionary(dict) => {
            dict.remove(b"Metadata");
            dict.remove(b"PieceInfo");
            dict.remove(b"DocChecksum");
            dict.remove(b"LastModified");
            dict.remove(b"Thumb");

            // Strip identifying author / timestamp metadata from annotations
            let is_annot = dict
                .get(b"Type")
                .ok()
                .and_then(|o| o.as_name_str().ok())
                == Some("Annot");
            if is_annot {
                dict.remove(b"T");
                dict.remove(b"M");
                dict.remove(b"CreationDate");
            }

            for (_, val) in dict.iter_mut() {
                scrub_object_recursive(val);
            }
        }
        Object::Stream(stream) => {
            stream.dict.remove(b"Metadata");
            stream.dict.remove(b"PieceInfo");
            stream.dict.remove(b"DocChecksum");
            stream.dict.remove(b"LastModified");
            for (_, val) in stream.dict.iter_mut() {
                scrub_object_recursive(val);
            }
        }
        Object::Array(arr) => {
            for item in arr {
                scrub_object_recursive(item);
            }
        }
        _ => {}
    }
}

pub fn scrub_metadata_in_doc(doc: &mut Document) {
    doc.trailer.remove(b"Info");
    doc.trailer.remove(b"ID");

    if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
        if let Ok(Object::Dictionary(ref mut catalog)) = doc.get_object_mut(root_id) {
            catalog.remove(b"Metadata");
            catalog.remove(b"PieceInfo");
            catalog.remove(b"SpiderInfo");
            catalog.remove(b"AF");
        }
    }

    for obj in doc.objects.values_mut() {
        scrub_object_recursive(obj);
    }

    doc.prune_objects();
}

pub fn scrub_metadata_internal(bytes: &[u8]) -> Result<Vec<u8>, String> {
    scrub_metadata_with_password(bytes, None)
}

pub fn scrub_metadata_with_password(
    bytes: &[u8],
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    let (mut doc, enc_ctx) = load_pdf_decrypted(bytes, password)?;
    scrub_metadata_in_doc(&mut doc);
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to save scrubbed PDF: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::build_test_pdf;

    #[test]
    fn test_metadata_preserves_creation_date_clears_fields_and_scrubs_deeply() {
        let base = build_test_pdf(&["Metadata Test"]);
        let mut doc = Document::load_mem(&base).unwrap();
        let mut info = Dictionary::new();
        info.set("CreationDate", Object::String(b"D:20260101000000Z".to_vec(), StringFormat::Literal));
        info.set("Title", Object::String(b"Old Title".to_vec(), StringFormat::Literal));
        let info_id = doc.add_object(Object::Dictionary(info));
        doc.trailer.set("Info", Object::Reference(info_id));
        doc.trailer.set(
            "ID",
            Object::Array(vec![
                Object::String(vec![1; 16], StringFormat::Hexadecimal),
                Object::String(vec![1; 16], StringFormat::Hexadecimal),
            ]),
        );
        let mut raw = Vec::new();
        doc.save_to(&mut raw).unwrap();

        let updated = update_metadata_internal(
            &raw,
            &PdfMetadataDto {
                title: "Hợp đồng Tiếng Việt".into(),
                author: "".into(),
                subject: "".into(),
                keywords: "".into(),
                creator: "".into(),
                producer: "".into(),
            },
        )
        .unwrap();

        let read_back = read_metadata_internal(&updated).unwrap();
        assert_eq!(read_back.title, "Hợp đồng Tiếng Việt");
        assert_eq!(read_back.producer, ""); // User cleared producer must stay empty!

        // CreationDate must be preserved in-place
        let udoc = Document::load_mem(&updated).unwrap();
        let iid = udoc.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let idict = udoc.get_object(iid).unwrap().as_dict().unwrap();
        assert!(idict.has(b"CreationDate"));

        // Scrub removes /Info and /ID completely
        let scrubbed = scrub_metadata_internal(&updated).unwrap();
        let sdoc = Document::load_mem(&scrubbed).unwrap();
        assert!(!sdoc.trailer.has(b"Info"));
        assert!(!sdoc.trailer.has(b"ID"));
    }
}
