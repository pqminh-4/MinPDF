use lopdf::{Dictionary, Document, Object, StringFormat};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PdfMetadataDto {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub keywords: String,
    pub creator: String,
    pub producer: String,
}

fn decode_pdf_doc_encoding(bytes: &[u8]) -> String {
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
            0x00..=0x7F => out.push(b as char),
            0x80..=0x9F => out.push(TABLE_80_9F[(b - 0x80) as usize]),
            0xA0 => out.push('\u{20AC}'),
            _ => out.push(b as char),
        }
    }
    out
}

fn extract_str(dict: &Dictionary, key: &[u8]) -> String {
    match dict.get(key) {
        Ok(Object::String(bytes, _)) => {
            if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() >= 2 {
                let u16s: Vec<u16> = bytes[2..]
                    .chunks_exact(2)
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                String::from_utf16_lossy(&u16s)
            } else if bytes.starts_with(&[0xFF, 0xFE]) && bytes.len() >= 2 {
                let u16s: Vec<u16> = bytes[2..]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                String::from_utf16_lossy(&u16s)
            } else if let Ok(utf8) = std::str::from_utf8(bytes) {
                utf8.to_string()
            } else {
                decode_pdf_doc_encoding(bytes)
            }
        }
        _ => String::new(),
    }
}

fn encode_pdf_unicode(value: &str) -> Object {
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

pub fn read_metadata_internal(bytes: &[u8]) -> Result<PdfMetadataDto, String> {
    let doc = Document::load_mem(bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?;
    let mut dto = PdfMetadataDto::default();

    if let Ok(info_ref) = doc.trailer.get(b"Info") {
        let dict_opt = match info_ref {
            Object::Reference(id) => doc.get_object(*id).ok().and_then(|o| o.as_dict().ok()),
            Object::Dictionary(d) => Some(d),
            _ => None,
        };
        if let Some(dict) = dict_opt {
            dto.title = extract_str(dict, b"Title");
            dto.author = extract_str(dict, b"Author");
            dto.subject = extract_str(dict, b"Subject");
            dto.keywords = extract_str(dict, b"Keywords");
            dto.creator = extract_str(dict, b"Creator");
            dto.producer = extract_str(dict, b"Producer");
        }
    }
    Ok(dto)
}

pub fn update_metadata_internal(bytes: &[u8], meta: &PdfMetadataDto) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?;

    let mut info_dict = Dictionary::new();
    info_dict.set("Title", encode_pdf_unicode(&meta.title));
    info_dict.set("Author", encode_pdf_unicode(&meta.author));
    info_dict.set("Subject", encode_pdf_unicode(&meta.subject));
    info_dict.set("Keywords", encode_pdf_unicode(&meta.keywords));
    info_dict.set("Creator", encode_pdf_unicode(&meta.creator));
    info_dict.set(
        "Producer",
        encode_pdf_unicode(if meta.producer.is_empty() {
            "MinPDF Native Studio"
        } else {
            &meta.producer
        }),
    );

    let info_id = doc.add_object(Object::Dictionary(info_dict));
    doc.trailer.set("Info", Object::Reference(info_id));

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to write PDF metadata: {e}"))?;
    Ok(out)
}

pub fn scrub_metadata_internal(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?;
    doc.trailer.remove(b"Info");

    if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
        if let Ok(Object::Dictionary(ref mut catalog)) = doc.get_object_mut(root_id) {
            catalog.remove(b"Metadata");
            catalog.remove(b"PieceInfo");
            catalog.remove(b"SpiderInfo");
        }
    }

    for obj in doc.objects.values_mut() {
        match obj {
            Object::Dictionary(ref mut d) => {
                d.remove(b"Metadata");
                d.remove(b"PieceInfo");
                d.remove(b"DocChecksum");
            }
            Object::Stream(ref mut s) => {
                s.dict.remove(b"Metadata");
                s.dict.remove(b"PieceInfo");
            }
            _ => {}
        }
    }

    doc.prune_objects();
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to save scrubbed PDF: {e}"))?;
    Ok(out)
}
