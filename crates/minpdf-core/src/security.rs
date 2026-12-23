use crate::crypto::{load_pdf_decrypted, reencrypt_if_needed};
use crate::pdf_utils::deref;
use lopdf::{Dictionary, Document, Object, Stream, StringFormat};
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
            0x09 | 0x0A | 0x0D | 0x20..=0x7E => out.push(b as char),
            0x18..=0x1F => out.push(TABLE_18_1F[(b - 0x18) as usize]),
            0x00..=0x17 | 0x7F | 0xAD => {}
            0x80..=0x9F => out.push(TABLE_80_9F[(b - 0x80) as usize]),
            0xA0 => out.push('\u{20AC}'),
            _ => out.push(b as char),
        }
    }
    out
}

pub fn decode_pdf_string_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() >= 2 {
        let u16s: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else if bytes.starts_with(&[0xFF, 0xFE]) && bytes.len() >= 2 {
        let u16s: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        // PDF 2.0 UTF-8 string with BOM
        String::from_utf8_lossy(&bytes[3..]).into_owned()
    } else if bytes.is_ascii() {
        String::from_utf8_lossy(bytes).into_owned()
    } else if let Ok(s) = std::str::from_utf8(bytes) {
        // Accept valid multi-byte UTF-8 emitted by modern PDF writers
        s.to_string()
    } else {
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
    let raw_obj = dict.get(key).ok().and_then(|o| deref(doc, o));
    match raw_obj {
        Some(Object::String(bytes, _)) => decode_pdf_string_bytes(bytes),
        _ => String::new(),
    }
}

fn unescape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(semi) = rest.find(';') {
            let entity = &rest[1..semi];
            match entity {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    if let Ok(cp) = u32::from_str_radix(&entity[2..], 16) {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                    }
                }
                _ if entity.starts_with('#') => {
                    if let Ok(cp) = entity[1..].parse::<u32>() {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                    }
                }
                _ => {
                    out.push('&');
                    out.push_str(entity);
                    out.push(';');
                }
            }
            rest = &rest[semi + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Hardened XMP tag extractor supporting element form (`<dc:title>`), `<rdf:Alt>`/`<rdf:Seq>` lists,
/// XML entity unescaping, self-closing tag skipping, prefix boundary checks, and attribute form (`pdf:Keywords="..."`).
fn extract_xmp_tag(xml: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");

    let mut search_from = 0usize;
    while let Some(rel) = xml[search_from..].find(&open) {
        let start_idx = search_from + rel;
        let after_name = start_idx + open.len();
        let next_ch = xml[after_name..].chars().next();
        // Prevent prefix collision e.g. <dc:titleFoo> matching <dc:title>
        if !matches!(next_ch, Some('>' | '/' | ' ' | '\t' | '\r' | '\n')) {
            search_from = after_name;
            continue;
        }
        let Some(gt_rel) = xml[after_name..].find('>') else {
            break;
        };
        let gt_idx = after_name + gt_rel;
        // Skip self-closing tags like <dc:title/>
        if xml[after_name..gt_idx].trim_end().ends_with('/') {
            search_from = gt_idx + 1;
            continue;
        }
        let content_start = gt_idx + 1;
        if let Some(end_rel) = xml[content_start..].find(&close) {
            let inner = &xml[content_start..content_start + end_rel];
            // Collect ALL <rdf:li ...> items (for multi-author dc:creator or rdf:Alt)
            let mut items = Vec::new();
            let mut li_pos = 0usize;
            while let Some(ls) = inner[li_pos..].find("<rdf:li") {
                let li_abs = li_pos + ls + 7;
                if !matches!(
                    inner[li_abs..].chars().next(),
                    Some('>' | '/' | ' ' | '\t' | '\r' | '\n')
                ) {
                    li_pos = li_abs;
                    continue;
                }
                let Some(lgt) = inner[li_abs..].find('>') else {
                    break;
                };
                if inner[li_abs..li_abs + lgt].trim_end().ends_with('/') {
                    li_pos = li_abs + lgt + 1;
                    continue;
                }
                let tstart = li_abs + lgt + 1;
                if let Some(lend) = inner[tstart..].find("</rdf:li>") {
                    let val = unescape_xml(inner[tstart..tstart + lend].trim());
                    if !val.is_empty() {
                        items.push(val);
                    }
                    li_pos = tstart + lend + 9;
                } else {
                    break;
                }
            }
            if !items.is_empty() {
                return items.join(", ");
            }
            return unescape_xml(inner.trim());
        }
        break;
    }

    // Fallback: attribute-form XMP (e.g., pdf:Keywords="alpha, beta")
    for quote in ['"', '\''] {
        let attr_pat = format!("{tag}={quote}");
        if let Some(idx) = xml.find(&attr_pat) {
            let prev_ok = idx == 0
                || xml[..idx]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_whitespace());
            if prev_ok {
                let vstart = idx + attr_pat.len();
                if let Some(vend) = xml[vstart..].find(quote) {
                    return unescape_xml(xml[vstart..vstart + vend].trim());
                }
            }
        }
    }

    String::new()
}

/// Builds a synchronized UTF-8 XMP metadata packet, preserving any existing `pdfaid:*` PDF/A tags.
fn build_synced_xmp(meta: &PdfMetadataDto, existing_xmp: Option<&str>) -> Vec<u8> {
    let mut pdfa_block = String::new();
    if let Some(old) = existing_xmp {
        let part = extract_xmp_tag(old, "pdfaid:part");
        let conf = extract_xmp_tag(old, "pdfaid:conformance");
        if !part.is_empty() {
            pdfa_block.push_str(&format!(
                "    <rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n\
                 \x20     <pdfaid:part>{}</pdfaid:part>\n",
                escape_xml(&part)
            ));
            if !conf.is_empty() {
                pdfa_block.push_str(&format!(
                    "      <pdfaid:conformance>{}</pdfaid:conformance>\n",
                    escape_xml(&conf)
                ));
            }
            pdfa_block.push_str("    </rdf:Description>\n");
        }
    }

    let xml = format!(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
  <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
    <rdf:Description rdf:about=\"\"\n\
      xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n\
      xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\"\n\
      xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">\n\
      <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{title}</rdf:li></rdf:Alt></dc:title>\n\
      <dc:creator><rdf:Seq><rdf:li>{author}</rdf:li></rdf:Seq></dc:creator>\n\
      <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{subject}</rdf:li></rdf:Alt></dc:description>\n\
      <pdf:Keywords>{keywords}</pdf:Keywords>\n\
      <xmp:CreatorTool>{creator}</xmp:CreatorTool>\n\
      <pdf:Producer>{producer}</pdf:Producer>\n\
    </rdf:Description>\n\
{pdfa_block}  </rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end=\"w\"?>\n",
        title = escape_xml(&meta.title),
        author = escape_xml(&meta.author),
        subject = escape_xml(&meta.subject),
        keywords = escape_xml(&meta.keywords),
        creator = escape_xml(&meta.creator),
        producer = escape_xml(&meta.producer),
    );
    xml.into_bytes()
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
        let dict_opt = deref(&doc, info_ref).and_then(|o| o.as_dict().ok());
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
            if let Ok(meta_obj) = catalog.get(b"Metadata") {
                if let Some(Object::Stream(stream)) = deref(&doc, meta_obj) {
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

    // Synchronize Catalog /Metadata XMP stream (preserving any pdfaid:* PDF/A tags instead of stripping!)
    if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
        let existing_xmp = doc
            .get_object(root_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|c| c.get(b"Metadata").ok())
            .and_then(|m| deref(&doc, m))
            .and_then(|o| o.as_stream().ok())
            .and_then(|st| {
                let raw = st
                    .decompressed_content()
                    .unwrap_or_else(|_| st.content.clone());
                String::from_utf8(raw).ok()
            });

        if existing_xmp.is_some()
            || !meta.title.is_empty()
            || !meta.author.is_empty()
            || !meta.subject.is_empty()
            || !meta.keywords.is_empty()
        {
            let xmp_bytes = build_synced_xmp(meta, existing_xmp.as_deref());
            let mut xmp_dict = Dictionary::new();
            xmp_dict.set("Type", Object::Name(b"Metadata".to_vec()));
            xmp_dict.set("Subtype", Object::Name(b"XML".to_vec()));
            let mut xmp_stream = Stream::new(xmp_dict, xmp_bytes);
            xmp_stream.allows_compression = false;
            let xmp_id = doc.add_object(Object::Stream(xmp_stream));
            if let Ok(Object::Dictionary(ref mut catalog)) = doc.get_object_mut(root_id) {
                catalog.set("Metadata", Object::Reference(xmp_id));
            }
        }
    }

    doc.prune_objects();
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to write PDF metadata: {e}"))?;
    Ok(out)
}

fn is_markup_annotation_dict(dict: &Dictionary) -> bool {
    let subtype = dict
        .get(b"Subtype")
        .ok()
        .and_then(|o| o.as_name_str().ok())
        .unwrap_or("");
    // CRITICAL: NEVER treat `/Subtype /Widget` as a markup annotation — `/T` on Widget is the AcroForm field name!
    if subtype == "Widget" || subtype == "Link" {
        return false;
    }
    matches!(
        subtype,
        "Text"
            | "FreeText"
            | "Line"
            | "Square"
            | "Circle"
            | "Polygon"
            | "PolyLine"
            | "Highlight"
            | "Underline"
            | "Squiggly"
            | "StrikeOut"
            | "Stamp"
            | "Caret"
            | "Ink"
            | "Popup"
            | "FileAttachment"
            | "Sound"
            | "Redact"
    )
}

fn scrub_object_recursive(obj: &mut Object) {
    match obj {
        Object::Dictionary(dict) => {
            dict.remove(b"Metadata");
            dict.remove(b"PieceInfo");
            dict.remove(b"DocChecksum");
            dict.remove(b"LastModified");
            dict.remove(b"Thumb");

            // Strip identifying author / timestamp metadata from markup annotations ONLY (never Widgets!)
            if is_markup_annotation_dict(dict) {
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
            catalog.remove(b"PageLabels");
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
        info.set(
            "CreationDate",
            Object::String(b"D:20260101000000Z".to_vec(), StringFormat::Literal),
        );
        info.set(
            "Title",
            Object::String(b"Old Title".to_vec(), StringFormat::Literal),
        );
        let info_id = doc.add_object(Object::Dictionary(info));
        doc.trailer.set("Info", Object::Reference(info_id));
        doc.trailer.set(
            "ID",
            Object::Array(vec![
                Object::String(vec![1; 16], StringFormat::Hexadecimal),
                Object::String(vec![1; 16], StringFormat::Hexadecimal),
            ]),
        );

        // Add a Form Widget annotation whose `/T` MUST survive metadata scrubbing!
        let mut widget = Dictionary::new();
        widget.set("Type", Object::Name(b"Annot".to_vec()));
        widget.set("Subtype", Object::Name(b"Widget".to_vec()));
        widget.set("FT", Object::Name(b"Tx".to_vec()));
        widget.set(
            "T",
            Object::String(b"CustomerName".to_vec(), StringFormat::Literal),
        );
        let widget_id = doc.add_object(Object::Dictionary(widget));
        let p1 = *doc.get_pages().get(&1).unwrap();
        if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(p1) {
            pdict.set("Annots", Object::Array(vec![Object::Reference(widget_id)]));
        }

        let mut raw = Vec::new();
        doc.save_to(&mut raw).unwrap();

        let updated = update_metadata_internal(
            &raw,
            &PdfMetadataDto {
                title: "Hợp đồng & Phụ lục <2026>".into(),
                author: "Nguyễn Minh".into(),
                subject: "".into(),
                keywords: "hợp đồng, bảo mật".into(),
                creator: "".into(),
                producer: "".into(),
            },
        )
        .unwrap();

        let read_back = read_metadata_internal(&updated).unwrap();
        assert_eq!(read_back.title, "Hợp đồng & Phụ lục <2026>");
        assert_eq!(read_back.keywords, "hợp đồng, bảo mật");
        assert_eq!(read_back.producer, "");

        // CreationDate must be preserved in-place
        let udoc = Document::load_mem(&updated).unwrap();
        let iid = udoc.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let idict = udoc.get_object(iid).unwrap().as_dict().unwrap();
        assert!(idict.has(b"CreationDate"));

        // Scrub removes /Info and /ID completely, while preserving Widget /T!
        let scrubbed = scrub_metadata_internal(&updated).unwrap();
        let sdoc = Document::load_mem(&scrubbed).unwrap();
        assert!(!sdoc.trailer.has(b"Info"));
        assert!(!sdoc.trailer.has(b"ID"));
        let sp1 = *sdoc.get_pages().get(&1).unwrap();
        let annots = sdoc
            .get_object(sp1)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap();
        let wdict = sdoc
            .get_object(annots[0].as_reference().unwrap())
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(
            wdict.get(b"T").unwrap().as_str().unwrap(),
            b"CustomerName",
            "Scrubbing metadata must NEVER strip /T from Form Widget annotations!"
        );
    }

    #[test]
    fn test_xmp_extractor_handles_entities_self_closing_prefix_and_attributes() {
        let xml = r#"
            <rdf:Description pdf:Keywords="alpha &amp; beta">
                <dc:titleFoo>WRONG</dc:titleFoo>
                <dc:title/>
                <dc:title><rdf:Alt><rdf:li xml:lang="x-default">A &lt;B&gt; &amp; C</rdf:li></rdf:Alt></dc:title>
                <dc:creator><rdf:Seq><rdf:li>Alice</rdf:li><rdf:li>Bob</rdf:li></rdf:Seq></dc:creator>
            </rdf:Description>
        "#;
        assert_eq!(extract_xmp_tag(xml, "dc:title"), "A <B> & C");
        assert_eq!(extract_xmp_tag(xml, "dc:creator"), "Alice, Bob");
        assert_eq!(extract_xmp_tag(xml, "pdf:Keywords"), "alpha & beta");
    }
}
