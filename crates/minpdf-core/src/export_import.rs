use crate::crypto::{load_pdf_decrypted, reencrypt_if_needed};
use crate::overlay::embed_image_xobject_in_doc;
use crate::pdf_utils::{deref, protect_metadata_streams_from_compression};
use flate2::{write::DeflateEncoder, Compression, Crc};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImagePageFit {
    FitA4,
    FitLetter,
    OriginalSize,
}

#[derive(Debug, Clone)]
pub struct ImageToPdfInput {
    pub bytes: Vec<u8>,
    pub fit: ImagePageFit,
    pub margin_pt: f64,
}

/// Converts a list of PNG/JPG/WebP image buffers into a clean multi-page PDF document.
pub fn images_to_pdf_buffer(images: &[ImageToPdfInput]) -> Result<Vec<u8>, String> {
    if images.is_empty() {
        return Err("No images provided to convert to PDF".into());
    }

    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::with_capacity(images.len());

    for (idx, item) in images.iter().enumerate() {
        let (img_id, px_w, px_h) = embed_image_xobject_in_doc(&mut doc, &item.bytes)
            .map_err(|e| format!("Image #{}: {e}", idx + 1))?;
        let iw = (px_w as f64).max(1.0);
        let ih = (px_h as f64).max(1.0);
        let margin = item.margin_pt.clamp(0.0, 144.0);

        let (page_w, page_h, draw_x, draw_y, draw_w, draw_h) = match item.fit {
            ImagePageFit::OriginalSize => {
                let pw = iw * 0.75 + margin * 2.0; // 96 DPI -> 72 pt/in
                let ph = ih * 0.75 + margin * 2.0;
                (pw, ph, margin, margin, iw * 0.75, ih * 0.75)
            }
            ImagePageFit::FitA4 | ImagePageFit::FitLetter => {
                let (base_w, base_h) = match item.fit {
                    ImagePageFit::FitA4 => (595.28, 841.89),
                    _ => (612.0, 792.0),
                };
                // Auto-landscape if image is wider than tall
                let (pw, ph) = if iw > ih {
                    (base_h, base_w)
                } else {
                    (base_w, base_h)
                };
                let avail_w = (pw - margin * 2.0).max(36.0);
                let avail_h = (ph - margin * 2.0).max(36.0);
                let scale = (avail_w / iw).min(avail_h / ih);
                let dw = iw * scale;
                let dh = ih * scale;
                let dx = (pw - dw) * 0.5;
                let dy = (ph - dh) * 0.5;
                (pw, ph, dx, dy, dw, dh)
            }
        };

        let mut xobjs = Dictionary::new();
        xobjs.set("Im0", Object::Reference(img_id));
        let mut resources = Dictionary::new();
        resources.set("XObject", Object::Dictionary(xobjs));

        let ops = format!("q {draw_w:.3} 0 0 {draw_h:.3} {draw_x:.3} {draw_y:.3} cm /Im0 Do Q\n");
        let content_id = doc.add_object(Stream::new(Dictionary::new(), ops.into_bytes()));

        let mut page = Dictionary::new();
        page.set("Type", Object::Name(b"Page".to_vec()));
        page.set("Parent", Object::Reference(pages_id));
        page.set(
            "MediaBox",
            Object::Array(vec![
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(page_w as f32),
                Object::Real(page_h as f32),
            ]),
        );
        page.set("Resources", Object::Dictionary(resources));
        page.set("Contents", Object::Reference(content_id));
        let page_id = doc.add_object(page);
        kids.push(Object::Reference(page_id));
    }

    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set("Count", Object::Integer(kids.len() as i64));
    pages.set("Kids", Object::Array(kids));
    doc.objects.insert(pages_id, Object::Dictionary(pages));

    let mut catalog = Dictionary::new();
    catalog.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog.set("Pages", Object::Reference(pages_id));
    let catalog_id = doc.add_object(catalog);
    doc.trailer.set("Root", Object::Reference(catalog_id));

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed saving Images->PDF document: {e}"))?;
    Ok(out)
}

/// Pure-Rust PKZIP 2.0 archive writer (UTF-8 filenames + IEEE CRC-32 + Deflate compression).
/// Used when exporting multi-page PNG/JPG/WebP renders into a single downloadable `.zip`.
pub fn build_zip_archive(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut count: u16 = 0;

    for (raw_name, data) in entries {
        let name = raw_name.replace('\\', "/");
        let name_bytes = name.as_bytes();
        if name_bytes.len() > u16::MAX as usize {
            return Err("ZIP entry filename too long".into());
        }

        let mut crc = Crc::new();
        crc.update(data);
        let crc32 = crc.sum();

        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        let (method, payload): (u16, Vec<u8>) = if enc.write_all(data).is_ok() {
            match enc.finish() {
                Ok(comp) if comp.len() < data.len() => (8, comp),
                _ => (0, data.clone()),
            }
        } else {
            (0, data.clone())
        };

        let local_offset = out.len() as u32;
        let comp_size = payload.len() as u32;
        let uncomp_size = data.len() as u32;
        let name_len = name_bytes.len() as u16;
        let flags: u16 = 0x0800; // UTF-8 filename

        // Local file header
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0x5821u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc32.to_le_bytes());
        out.extend_from_slice(&comp_size.to_le_bytes());
        out.extend_from_slice(&uncomp_size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&payload);

        // Central directory file header
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&flags.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0x5821u16.to_le_bytes());
        central.extend_from_slice(&crc32.to_le_bytes());
        central.extend_from_slice(&comp_size.to_le_bytes());
        central.extend_from_slice(&uncomp_size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        central.extend_from_slice(&0u32.to_le_bytes()); // external attr
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name_bytes);

        count = count
            .checked_add(1)
            .ok_or_else(|| "Too many entries for standard ZIP archive".to_string())?;
    }

    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);

    // End of central directory record
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk num
    out.extend_from_slice(&0u16.to_le_bytes()); // start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    Ok(out)
}

/// Formats per-page extracted PDF/OCR text into clean Markdown.
pub fn export_pages_to_markdown(title: &str, pages: &[(usize, String)]) -> String {
    let mut md = String::new();
    let heading = title.trim();
    if !heading.is_empty() {
        md.push_str("# ");
        md.push_str(heading);
        md.push_str("\n\n");
    }
    for (page_num, content) in pages {
        md.push_str(&format!("## Page {page_num}\n\n"));
        let trimmed = content.trim();
        if trimmed.is_empty() {
            md.push_str("*(No selectable text on this page)*\n\n");
        } else {
            md.push_str(trimmed);
            md.push_str("\n\n");
        }
    }
    md
}

/// Formats per-page extracted PDF/OCR text into clean standalone semantic HTML5.
pub fn export_pages_to_html(title: &str, pages: &[(usize, String)]) -> String {
    let escaped_title = escape_html(title.trim());
    let mut html = format!(
        "<!DOCTYPE html>\n<html lang=\"vi\">\n<head>\n<meta charset=\"utf-8\">\n<title>{escaped_title}</title>\n\
        <style>body{{font-family:system-ui,-apple-system,Segoe UI,sans-serif;max-width:860px;margin:2rem auto;padding:0 1.25rem;line-height:1.65;color:#111827;background:#f9fafb;}}\
        section{{background:#fff;border:1px solid #e5e7eb;border-radius:12px;padding:1.5rem 2rem;margin-bottom:1.5rem;box-shadow:0 2px 8px rgba(0,0,0,.04);}}\
        h1{{font-size:1.6rem;margin-bottom:1.25rem;}}h2{{font-size:1.05rem;color:#0284c7;border-bottom:1px solid #e5e7eb;padding-bottom:.4rem;margin-top:0;}}\
        pre{{white-space:pre-wrap;font-family:inherit;margin:0;}}</style>\n</head>\n<body>\n<h1>{escaped_title}</h1>\n"
    );
    for (page_num, content) in pages {
        html.push_str(&format!(
            "<section><h2>Page {page_num}</h2><pre>{}</pre></section>\n",
            escape_html(content.trim())
        ));
    }
    html.push_str("</body>\n</html>\n");
    html
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfAttachmentInfo {
    pub name: String,
    pub description: String,
    pub size_bytes: usize,
    pub filespec_obj_num: u32,
}

fn decode_pdf_name_string(obj: &Object) -> String {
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

fn collect_name_tree_entries(
    doc: &Document,
    node: &Dictionary,
    visited: &mut HashSet<ObjectId>,
    out: &mut Vec<(String, ObjectId)>,
) {
    if let Ok(Object::Array(names)) = node.get(b"Names") {
        let mut iter = names.iter();
        while let (Some(k), Some(v)) = (iter.next(), iter.next()) {
            let key = decode_pdf_name_string(k);
            if let Ok(fs_id) = v.as_reference() {
                out.push((key, fs_id));
            }
        }
    }
    if let Ok(Object::Array(kids)) = node.get(b"Kids") {
        for kid in kids {
            if let Ok(kid_id) = kid.as_reference() {
                if !visited.insert(kid_id) {
                    continue;
                }
                if let Ok(Object::Dictionary(kid_dict)) = doc.get_object(kid_id) {
                    collect_name_tree_entries(doc, kid_dict, visited, out);
                }
            }
        }
    }
}

fn embedded_stream_from_filespec(
    doc: &Document,
    fs_dict: &Dictionary,
) -> Option<(String, String, Vec<u8>)> {
    let fname = fs_dict
        .get(b"UF")
        .or_else(|_| fs_dict.get(b"F"))
        .ok()
        .map(decode_pdf_name_string)
        .unwrap_or_default();
    let desc = fs_dict
        .get(b"Desc")
        .ok()
        .map(decode_pdf_name_string)
        .unwrap_or_default();
    let ef = fs_dict
        .get(b"EF")
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_dict().ok())?;
    let stream_ref = ef.get(b"UF").or_else(|_| ef.get(b"F")).ok()?;
    let stream_obj = deref(doc, stream_ref)?;
    let stream = stream_obj.as_stream().ok()?;
    let data = stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone());
    Some((fname, desc, data))
}

/// Lists all embedded file attachments stored in `/Catalog /Names /EmbeddedFiles`.
pub fn list_embedded_attachments(
    pdf_bytes: &[u8],
    password: Option<&str>,
) -> Result<Vec<PdfAttachmentInfo>, String> {
    let (doc, _) = load_pdf_decrypted(pdf_bytes, password)?;
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(|_| "Missing PDF Catalog".to_string())?;
    let Ok(Object::Dictionary(cat)) = doc.get_object(catalog_id) else {
        return Ok(Vec::new());
    };
    let Some(names_dict) = cat
        .get(b"Names")
        .ok()
        .and_then(|o| deref(&doc, o))
        .and_then(|o| o.as_dict().ok())
    else {
        return Ok(Vec::new());
    };
    let Some(ef_tree) = names_dict
        .get(b"EmbeddedFiles")
        .ok()
        .and_then(|o| deref(&doc, o))
        .and_then(|o| o.as_dict().ok())
    else {
        return Ok(Vec::new());
    };

    let mut entries = Vec::new();
    let mut visited = HashSet::new();
    collect_name_tree_entries(&doc, ef_tree, &mut visited, &mut entries);

    let mut result = Vec::new();
    for (tree_key, fs_id) in entries {
        if let Ok(Object::Dictionary(fs_dict)) = doc.get_object(fs_id) {
            if let Some((fname, desc, data)) = embedded_stream_from_filespec(&doc, fs_dict) {
                let name = if fname.is_empty() { tree_key } else { fname };
                result.push(PdfAttachmentInfo {
                    name,
                    description: desc,
                    size_bytes: data.len(),
                    filespec_obj_num: fs_id.0,
                });
            }
        }
    }
    Ok(result)
}

/// Extracts raw bytes of an embedded file attachment by its `filespec_obj_num`.
pub fn extract_embedded_attachment(
    pdf_bytes: &[u8],
    password: Option<&str>,
    filespec_obj_num: u32,
) -> Result<(String, Vec<u8>), String> {
    let (doc, _) = load_pdf_decrypted(pdf_bytes, password)?;
    let fs_dict = doc
        .get_object((filespec_obj_num, 0))
        .and_then(|o| o.as_dict())
        .map_err(|_| format!("Attachment object #{filespec_obj_num} not found"))?;
    let (fname, _, data) = embedded_stream_from_filespec(&doc, fs_dict)
        .ok_or_else(|| "Attachment stream missing".to_string())?;
    Ok((
        if fname.is_empty() {
            format!("attachment_{filespec_obj_num}.bin")
        } else {
            fname
        },
        data,
    ))
}

/// Attaches a file into `/Catalog /Names /EmbeddedFiles` per ISO 32000-1 §7.11.4.
pub fn add_embedded_attachment(
    pdf_bytes: &[u8],
    password: Option<&str>,
    file_name: &str,
    description: &str,
    payload: &[u8],
) -> Result<Vec<u8>, String> {
    let clean_name = file_name.trim();
    if clean_name.is_empty() {
        return Err("Attachment filename cannot be empty".into());
    }
    let (mut doc, enc_ctx) = load_pdf_decrypted(pdf_bytes, password)?;

    // Build /EmbeddedFile stream
    let mut ef_stream_dict = Dictionary::new();
    ef_stream_dict.set("Type", Object::Name(b"EmbeddedFile".to_vec()));
    let mut params = Dictionary::new();
    params.set("Size", Object::Integer(payload.len() as i64));
    ef_stream_dict.set("Params", Object::Dictionary(params));
    let mut ef_stream = Stream::new(ef_stream_dict, payload.to_vec());
    let _ = ef_stream.compress();
    let ef_stream_id = doc.add_object(Object::Stream(ef_stream));

    // Build /Filespec dictionary
    let mut ef_dict = Dictionary::new();
    ef_dict.set("F", Object::Reference(ef_stream_id));
    ef_dict.set("UF", Object::Reference(ef_stream_id));

    let uf_bytes = encode_utf16be_pdf_string(clean_name);
    let mut fs_dict = Dictionary::new();
    fs_dict.set("Type", Object::Name(b"Filespec".to_vec()));
    fs_dict.set(
        "F",
        Object::String(clean_name.as_bytes().to_vec(), StringFormat::Literal),
    );
    fs_dict.set(
        "UF",
        Object::String(uf_bytes.clone(), StringFormat::Hexadecimal),
    );
    if !description.trim().is_empty() {
        fs_dict.set(
            "Desc",
            Object::String(
                encode_utf16be_pdf_string(description.trim()),
                StringFormat::Hexadecimal,
            ),
        );
    }
    fs_dict.set("EF", Object::Dictionary(ef_dict));
    let fs_id = doc.add_object(Object::Dictionary(fs_dict));

    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(|_| "Missing PDF Catalog".to_string())?;

    // Collect any existing entries so we preserve all previous attachments cleanly
    let mut existing_entries = Vec::new();
    if let Ok(Object::Dictionary(cat)) = doc.get_object(catalog_id) {
        if let Some(ef_tree) = cat
            .get(b"Names")
            .ok()
            .and_then(|o| deref(&doc, o))
            .and_then(|o| o.as_dict().ok())
            .and_then(|n| n.get(b"EmbeddedFiles").ok())
            .and_then(|o| deref(&doc, o))
            .and_then(|o| o.as_dict().ok())
        {
            let mut visited = HashSet::new();
            collect_name_tree_entries(&doc, ef_tree, &mut visited, &mut existing_entries);
        }
    }
    existing_entries.push((clean_name.to_string(), fs_id));
    existing_entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut flat_names = Vec::with_capacity(existing_entries.len() * 2);
    for (k, id) in existing_entries {
        flat_names.push(Object::String(
            encode_utf16be_pdf_string(&k),
            StringFormat::Hexadecimal,
        ));
        flat_names.push(Object::Reference(id));
    }
    let mut ef_tree_dict = Dictionary::new();
    ef_tree_dict.set("Names", Object::Array(flat_names));
    let ef_tree_id = doc.add_object(Object::Dictionary(ef_tree_dict));

    let existing_names_dict = doc
        .get_object(catalog_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|c| c.get(b"Names").ok())
        .and_then(|o| deref(&doc, o))
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    let mut new_names_dict = existing_names_dict;
    new_names_dict.set("EmbeddedFiles", Object::Reference(ef_tree_id));
    let names_id = doc.add_object(Object::Dictionary(new_names_dict));

    if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(catalog_id) {
        cat.set("Names", Object::Reference(names_id));
    }

    protect_metadata_streams_from_compression(&mut doc);
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed saving PDF with attachment: {e}"))?;
    Ok(out)
}

/// Removes an embedded file attachment by its `filespec_obj_num`.
pub fn remove_embedded_attachment(
    pdf_bytes: &[u8],
    password: Option<&str>,
    filespec_obj_num: u32,
) -> Result<Vec<u8>, String> {
    let (mut doc, enc_ctx) = load_pdf_decrypted(pdf_bytes, password)?;
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(|_| "Missing PDF Catalog".to_string())?;

    let mut existing_entries = Vec::new();
    if let Ok(Object::Dictionary(cat)) = doc.get_object(catalog_id) {
        if let Some(ef_tree) = cat
            .get(b"Names")
            .ok()
            .and_then(|o| deref(&doc, o))
            .and_then(|o| o.as_dict().ok())
            .and_then(|n| n.get(b"EmbeddedFiles").ok())
            .and_then(|o| deref(&doc, o))
            .and_then(|o| o.as_dict().ok())
        {
            let mut visited = HashSet::new();
            collect_name_tree_entries(&doc, ef_tree, &mut visited, &mut existing_entries);
        }
    }
    existing_entries.retain(|(_, id)| id.0 != filespec_obj_num);

    let existing_names_dict = doc
        .get_object(catalog_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|c| c.get(b"Names").ok())
        .and_then(|o| deref(&doc, o))
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    let mut new_names_dict = existing_names_dict;
    if existing_entries.is_empty() {
        new_names_dict.remove(b"EmbeddedFiles");
    } else {
        let mut flat_names = Vec::with_capacity(existing_entries.len() * 2);
        for (k, id) in existing_entries {
            flat_names.push(Object::String(
                encode_utf16be_pdf_string(&k),
                StringFormat::Hexadecimal,
            ));
            flat_names.push(Object::Reference(id));
        }
        let mut ef_tree_dict = Dictionary::new();
        ef_tree_dict.set("Names", Object::Array(flat_names));
        let ef_tree_id = doc.add_object(Object::Dictionary(ef_tree_dict));
        new_names_dict.set("EmbeddedFiles", Object::Reference(ef_tree_id));
    }
    let names_id = doc.add_object(Object::Dictionary(new_names_dict));
    if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(catalog_id) {
        cat.set("Names", Object::Reference(names_id));
    }
    doc.prune_objects();

    protect_metadata_streams_from_compression(&mut doc);
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed saving PDF after removing attachment: {e}"))?;
    Ok(out)
}

fn encode_utf16be_pdf_string(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + s.len() * 2);
    out.push(0xFE);
    out.push(0xFF);
    for u in s.encode_utf16() {
        out.extend_from_slice(&u.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample_pdf::generate_interactive_sample_pdf;
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    #[test]
    fn images_to_pdf_zip_markdown_html_and_attachments_roundtrip() {
        // 1. Create a tiny PNG and convert to PDF
        let mut img = RgbaImage::from_pixel(32, 24, Rgba([20, 140, 220, 255]));
        img.put_pixel(0, 0, Rgba([255, 0, 0, 128]));
        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();

        let pdf = images_to_pdf_buffer(&[
            ImageToPdfInput {
                bytes: png_bytes.clone(),
                fit: ImagePageFit::FitA4,
                margin_pt: 24.0,
            },
            ImageToPdfInput {
                bytes: png_bytes.clone(),
                fit: ImagePageFit::OriginalSize,
                margin_pt: 0.0,
            },
        ])
        .expect("images_to_pdf");
        let doc = Document::load_mem(&pdf).unwrap();
        assert_eq!(doc.get_pages().len(), 2);

        // 2. Pure-Rust ZIP archive check (magic header + EOCD)
        let zip = build_zip_archive(&[
            ("page_001.png".into(), png_bytes.clone()),
            ("chú_thích.txt".into(), b"Xin chao MinPDF".to_vec()),
        ])
        .expect("zip");
        assert_eq!(&zip[0..4], b"PK\x03\x04");
        assert!(zip.windows(4).any(|w| w == b"PK\x05\x06"));

        // 3. Markdown & HTML escaping
        let md = export_pages_to_markdown("Báo cáo <2026>", &[(1, "Nội dung & <tag>".into())]);
        assert!(md.contains("# Báo cáo <2026>"));
        assert!(md.contains("## Page 1"));
        let html = export_pages_to_html("Báo cáo <2026>", &[(1, "Nội dung & <tag>".into())]);
        assert!(html.contains("&lt;2026&gt;"));
        assert!(html.contains("&amp; &lt;tag&gt;"));

        // 4. Embedded Attachments roundtrip (add -> list -> extract -> remove)
        let sample = generate_interactive_sample_pdf().unwrap();
        let with_att = add_embedded_attachment(
            &sample,
            None,
            "HopDong_2026.txt",
            "Phụ lục đính kèm",
            b"Noi dung phu luc Tieng Viet",
        )
        .expect("add attachment");
        let list = list_embedded_attachments(&with_att, None).expect("list");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "HopDong_2026.txt");
        assert_eq!(list[0].size_bytes, 27);

        let (ename, edata) = extract_embedded_attachment(&with_att, None, list[0].filespec_obj_num)
            .expect("extract");
        assert_eq!(ename, "HopDong_2026.txt");
        assert_eq!(edata, b"Noi dung phu luc Tieng Viet");

        let removed =
            remove_embedded_attachment(&with_att, None, list[0].filespec_obj_num).expect("remove");
        assert!(list_embedded_attachments(&removed, None)
            .unwrap()
            .is_empty());
    }
}
