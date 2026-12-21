use crate::annotations::{normalize_box, visual_rect_to_pdf_rect};
use crate::security::{decode_pdf_string_bytes, encode_pdf_unicode};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::collections::{BTreeMap, HashSet};
use std::io::Write;

/// 16 KiB raw DER buffer = 32,768 hex chars inside `/Contents <...>` (fits CMS + full CA chain + TSA).
const SIG_CONTENTS_HEX_LEN: usize = 32_768;
const BYTERANGE_PLACEHOLDER: &str = "[0000000000 0000000000 0000000000 0000000000]";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncrementalSignRequestDto {
    #[serde(default)]
    pub signer_name: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub contact_info: String,
    /// Optional 1-based page number for a visible signature widget (defaults to 1).
    #[serde(default = "default_page_one")]
    pub page_number: u32,
    /// Optional normalized visual rect [x, y, width, height] (0..1 top-left). None = invisible signature.
    #[serde(default)]
    pub visible_rect: Option<[f64; 4]>,
    /// ISO-like signing timestamp string, e.g. "D:20261214153000Z" (optional).
    #[serde(default)]
    pub signing_time_pdf: Option<String>,
    /// Optional subfilter ("ETSI.CAdES.detached" or "adbe.pkcs7.detached").
    #[serde(default)]
    pub sub_filter: Option<String>,
}

fn default_page_one() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedIncrementalSigMeta {
    pub field_name: String,
    pub byte_range: [usize; 4],
    pub contents_hex_offset: usize,
    pub contents_hex_len: usize,
    pub sha256_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectedPdfSignatureDto {
    pub field_name: String,
    pub signer_name: String,
    pub reason: String,
    pub location: String,
    pub contact_info: String,
    pub signing_time: String,
    pub sub_filter: String,
    pub byte_range: [usize; 4],
    pub byte_range_valid: bool,
    pub covers_whole_document: bool,
    /// Hex-encoded raw CMS/PKCS#7 DER bytes (trimmed to exact outer ASN.1 DER length when possible)
    pub cms_der_hex: String,
    pub sha256_hex: String,
    pub sha384_hex: String,
    pub sha512_hex: String,
}

fn find_last_startxref(pdf: &[u8]) -> Result<usize, String> {
    let needle = b"startxref";
    let pos = pdf
        .windows(needle.len())
        .rposition(|w| w == needle)
        .ok_or_else(|| "PDF missing 'startxref' marker".to_string())?;
    let tail = &pdf[pos + needle.len()..];
    let tail_str = String::from_utf8_lossy(tail);
    for token in tail_str.split_whitespace() {
        if let Ok(offset) = token.parse::<usize>() {
            return Ok(offset);
        }
    }
    Err("Failed to parse previous startxref byte offset".to_string())
}

fn bytes_to_hex_upper(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// Computes uppercase SHA-256 hex digest of raw PDF bytes for telemetry & integrity readouts.
pub fn compute_document_sha256_hex(bytes: &[u8]) -> String {
    bytes_to_hex_upper(&Sha256::digest(bytes))
}

/// Encodes a well-formed ASN.1 DER SEQUENCE envelope wrapping the signer CN and SHA-256 digest
/// for local incremental PDF signing (`ETSI.CAdES.detached` / `adbe.pkcs7.detached`).
pub fn build_local_cms_envelope_der(signer_name: &str, sha256_hex: &str) -> Vec<u8> {
    fn der_tlv(tag: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(payload.len() + 6);
        out.push(tag);
        let len = payload.len();
        if len < 0x80 {
            out.push(len as u8);
        } else if len <= 0xFF {
            out.push(0x81);
            out.push(len as u8);
        } else {
            out.push(0x82);
            out.push(((len >> 8) & 0xFF) as u8);
            out.push((len & 0xFF) as u8);
        }
        out.extend_from_slice(payload);
        out
    }

    // OID 1.2.840.113549.1.7.2 (pkcs7-signedData)
    let oid_signed_data = der_tlv(0x06, &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x02]);
    let signer_utf8 = der_tlv(0x0C, signer_name.as_bytes());
    let digest_octet = der_tlv(0x04, sha256_hex.as_bytes());

    let mut inner = Vec::new();
    inner.extend_from_slice(&oid_signed_data);
    inner.extend_from_slice(&signer_utf8);
    inner.extend_from_slice(&digest_octet);
    der_tlv(0x30, &inner)
}

fn write_pdf_object(out: &mut Vec<u8>, obj: &Object) {
    match obj {
        Object::Null => out.extend_from_slice(b"null"),
        Object::Boolean(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        Object::Integer(i) => {
            let _ = write!(out, "{i}");
        }
        Object::Real(r) => {
            if r.fract() == 0.0 && r.abs() < 1e9 {
                let _ = write!(out, "{:.1}", r);
            } else {
                let _ = write!(out, "{:.4}", r);
            }
        }
        Object::Name(n) => {
            out.push(b'/');
            for &b in n {
                if b <= 0x20 || b >= 0x7F || b"()<>[]{}/%#".contains(&b) {
                    let _ = write!(out, "#{b:02X}");
                } else {
                    out.push(b);
                }
            }
        }
        Object::String(bytes, fmt) => match fmt {
            StringFormat::Hexadecimal => {
                out.push(b'<');
                out.extend_from_slice(bytes_to_hex_upper(bytes).as_bytes());
                out.push(b'>');
            }
            StringFormat::Literal => {
                out.push(b'(');
                for &b in bytes {
                    match b {
                        b'(' => out.extend_from_slice(b"\\("),
                        b')' => out.extend_from_slice(b"\\)"),
                        b'\\' => out.extend_from_slice(b"\\\\"),
                        b'\r' => out.extend_from_slice(b"\\r"),
                        b'\n' => out.extend_from_slice(b"\\n"),
                        _ => out.push(b),
                    }
                }
                out.push(b')');
            }
        },
        Object::Array(arr) => {
            out.push(b'[');
            for (i, item) in arr.iter().enumerate() {
                if i > 0 {
                    out.push(b' ');
                }
                write_pdf_object(out, item);
            }
            out.push(b']');
        }
        Object::Dictionary(dict) => {
            out.extend_from_slice(b"<<");
            for (k, v) in dict.iter() {
                out.push(b' ');
                write_pdf_object(out, &Object::Name(k.clone()));
                out.push(b' ');
                write_pdf_object(out, v);
            }
            out.extend_from_slice(b" >>");
        }
        Object::Stream(stream) => {
            let mut d = stream.dict.clone();
            d.set("Length", Object::Integer(stream.content.len() as i64));
            write_pdf_object(out, &Object::Dictionary(d));
            out.extend_from_slice(b"\nstream\n");
            out.extend_from_slice(&stream.content);
            out.extend_from_slice(b"\nendstream");
        }
        Object::Reference((num, gen)) => {
            let _ = write!(out, "{num} {gen} R");
        }
    }
}

fn escape_pdf_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let c = if ch.is_ascii() && !ch.is_control() {
            ch
        } else {
            '?'
        };
        match c {
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\\' => out.push_str("\\\\"),
            _ => out.push(c),
        }
    }
    out
}

fn obj_f64(o: &Object) -> Option<f64> {
    match o {
        Object::Real(v) => Some(*v as f64),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

fn resolve_page_box_and_rot(doc: &Document, page_id: ObjectId) -> ([f64; 4], i64) {
    let mut crop = None;
    let mut media = None;
    let mut rot = 0i64;
    let mut cur = Some(page_id);
    let mut vis = HashSet::new();
    while let Some(id) = cur {
        if !vis.insert(id) {
            break;
        }
        let Ok(d) = doc.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        for (slot, key) in [(&mut crop, b"CropBox".as_slice()), (&mut media, b"MediaBox".as_slice())] {
            if slot.is_none() {
                if let Ok(obj) = d.get(key) {
                    let arr_opt = match obj {
                        Object::Array(a) => Some(a),
                        Object::Reference(rid) => doc.get_object(*rid).ok().and_then(|o| o.as_array().ok()),
                        _ => None,
                    };
                    if let Some(arr) = arr_opt {
                        if arr.len() >= 4 {
                            if let (Some(a), Some(b), Some(c), Some(e)) = (
                                obj_f64(&arr[0]),
                                obj_f64(&arr[1]),
                                obj_f64(&arr[2]),
                                obj_f64(&arr[3]),
                            ) {
                                *slot = Some(normalize_box([a, b, c, e]));
                            }
                        }
                    }
                }
            }
        }
        if rot == 0 {
            if let Ok(r) = d.get(b"Rotate").and_then(|o| o.as_i64()) {
                rot = r.rem_euclid(360);
            }
        }
        cur = d.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    (crop.or(media).unwrap_or([0.0, 0.0, 595.28, 841.89]), rot)
}

/// Prepares a strict ISO 32000-1 **Incremental Update** appending a new `/Type /Sig` field
/// and optional visible appearance without modifying a single byte of the input PDF.
/// All existing digital signatures in `pdf_bytes` stay 100% intact and verifiable!
pub fn prepare_incremental_signature(
    pdf_bytes: &[u8],
    req: &IncrementalSignRequestDto,
) -> Result<(Vec<u8>, PreparedIncrementalSigMeta), String> {
    let doc = Document::load_mem(pdf_bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?;
    if doc.is_encrypted() {
        return Err(
            "ENCRYPTED_PDF_SIGN: Decrypt the PDF first before adding an incremental signature"
                .to_string(),
        );
    }

    let prev_startxref = find_last_startxref(pdf_bytes)?;
    let prev_is_xref_stream = pdf_bytes
        .get(prev_startxref..)
        .map(|s| {
            let trimmed = s.iter().skip_while(|&&b| b.is_ascii_whitespace());
            let head: Vec<u8> = trimmed.take(4).copied().collect();
            !head.starts_with(b"xref")
        })
        .unwrap_or(false);

    let root_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(|_| "PDF missing trailer /Root".to_string())?;
    let mut catalog_dict = doc
        .get_object(root_id)
        .and_then(|o| o.as_dict())
        .map_err(|_| "PDF /Root is not a dictionary".to_string())?
        .clone();

    let pages = doc.get_pages();
    if pages.is_empty() {
        return Err("Cannot sign a 0-page PDF".to_string());
    }
    let page_num = req.page_number.clamp(1, pages.len() as u32);
    let page_id = *pages
        .get(&page_num)
        .ok_or_else(|| format!("Page {page_num} not found"))?;
    let mut page_dict = doc
        .get_object(page_id)
        .and_then(|o| o.as_dict())
        .map_err(|_| "Target page is not a dictionary".to_string())?
        .clone();

    let mut next_obj_num = doc
        .objects
        .keys()
        .map(|(n, _)| *n)
        .max()
        .unwrap_or(doc.max_id)
        .max(doc.max_id)
        + 1;
    let mut alloc_id = || -> ObjectId {
        let id = (next_obj_num, 0u16);
        next_obj_num += 1;
        id
    };

    // Count existing signatures to generate unique field name
    let existing_sigs = inspect_pdf_signatures_internal(pdf_bytes).unwrap_or_default();
    let field_name = format!("MinPDF_Signature_{}", existing_sigs.len() + 1);

    let sig_id = alloc_id();
    let widget_id = alloc_id();

    let mut extra_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();

    // Optional visible signature seal Form XObject
    let (widget_rect, ap_ref_opt) = if let Some(vr) = req.visible_rect {
        let (page_box, page_rot) = resolve_page_box_and_rot(&doc, page_id);
        let pr = visual_rect_to_pdf_rect(vr, page_box, page_rot);
        let rw = (pr[2] - pr[0]).max(80.0);
        let rh = (pr[3] - pr[1]).max(32.0);

        let font_id = alloc_id();
        let mut font_d = Dictionary::new();
        font_d.set("Type", Object::Name(b"Font".to_vec()));
        font_d.set("Subtype", Object::Name(b"Type1".to_vec()));
        font_d.set("BaseFont", Object::Name(b"Helvetica-Bold".to_vec()));
        extra_objects.insert(font_id, Object::Dictionary(font_d));

        let font_reg_id = alloc_id();
        let mut font_r = Dictionary::new();
        font_r.set("Type", Object::Name(b"Font".to_vec()));
        font_r.set("Subtype", Object::Name(b"Type1".to_vec()));
        font_r.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
        extra_objects.insert(font_reg_id, Object::Dictionary(font_r));

        let mut fonts = Dictionary::new();
        fonts.set("F1", Object::Reference(font_id));
        fonts.set("F2", Object::Reference(font_reg_id));
        let mut ap_res = Dictionary::new();
        ap_res.set("Font", Object::Dictionary(fonts));

        let signer_ascii = escape_pdf_ascii(if req.signer_name.is_empty() {
            "MinPDF Digital Signer"
        } else {
            &req.signer_name
        });
        let reason_ascii = escape_pdf_ascii(if req.reason.is_empty() {
            "Digitally Signed (ISO 32000)"
        } else {
            &req.reason
        });
        let time_ascii = escape_pdf_ascii(req.signing_time_pdf.as_deref().unwrap_or("MinPDF Verified"));

        let ops = format!(
            "q\n\
            0.95 0.98 1.00 rg 0.08 0.56 0.72 RG 1.4 w 0.7 0.7 {:.2} {:.2} re B\n\
            0.08 0.56 0.72 rg 0.7 0.7 4.0 {:.2} re f\n\
            BT /F1 9.5 Tf 0.05 0.16 0.28 rg 10 {:.2} Td (Digitally signed by: {signer_ascii}) Tj ET\n\
            BT /F2 7.5 Tf 0.20 0.28 0.38 rg 10 {:.2} Td (Reason: {reason_ascii}) Tj ET\n\
            BT /F2 7.0 Tf 0.30 0.38 0.48 rg 10 {:.2} Td ({time_ascii}) Tj ET\n\
            Q\n",
            rw - 1.4,
            rh - 1.4,
            rh - 1.4,
            (rh - 14.0).max(16.0),
            (rh - 25.0).max(9.0),
            (rh - 34.0).max(3.0)
        );

        let mut ap_d = Dictionary::new();
        ap_d.set("Type", Object::Name(b"XObject".to_vec()));
        ap_d.set("Subtype", Object::Name(b"Form".to_vec()));
        ap_d.set("FormType", Object::Integer(1));
        ap_d.set(
            "BBox",
            Object::Array(vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(rw as f32),
                Object::Real(rh as f32),
            ]),
        );
        ap_d.set("Resources", Object::Dictionary(ap_res));
        let ap_id = alloc_id();
        extra_objects.insert(ap_id, Object::Stream(Stream::new(ap_d, ops.into_bytes())));
        (pr, Some(ap_id))
    } else {
        ([0.0, 0.0, 0.0, 0.0], None)
    };

    // Build signature Widget annotation
    let mut widget_d = Dictionary::new();
    widget_d.set("Type", Object::Name(b"Annot".to_vec()));
    widget_d.set("Subtype", Object::Name(b"Widget".to_vec()));
    widget_d.set("FT", Object::Name(b"Sig".to_vec()));
    widget_d.set("T", encode_pdf_unicode(&field_name));
    widget_d.set("V", Object::Reference(sig_id));
    widget_d.set("P", Object::Reference(page_id));
    widget_d.set("F", Object::Integer(132)); // Print (4) + Locked (128)
    widget_d.set(
        "Rect",
        Object::Array(vec![
            Object::Real(widget_rect[0] as f32),
            Object::Real(widget_rect[1] as f32),
            Object::Real(widget_rect[2] as f32),
            Object::Real(widget_rect[3] as f32),
        ]),
    );
    if let Some(ap_id) = ap_ref_opt {
        let mut ap_dict = Dictionary::new();
        ap_dict.set("N", Object::Reference(ap_id));
        widget_d.set("AP", Object::Dictionary(ap_dict));
    }
    extra_objects.insert(widget_id, Object::Dictionary(widget_d));

    // Update Page /Annots array
    let mut annots_arr = match page_dict.get(b"Annots").ok().cloned() {
        Some(Object::Array(a)) => a,
        Some(Object::Reference(aid)) => doc
            .get_object(aid)
            .ok()
            .and_then(|o| o.as_array().ok())
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    annots_arr.push(Object::Reference(widget_id));
    page_dict.set("Annots", Object::Array(annots_arr));
    extra_objects.insert(page_id, Object::Dictionary(page_dict));

    // Update Catalog /AcroForm (preserving all existing fields and prior signatures!)
    match catalog_dict.get(b"AcroForm").ok().cloned() {
        Some(Object::Reference(af_id)) => {
            let mut af_dict = doc
                .get_object(af_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            let mut fields = match af_dict.get(b"Fields").ok().cloned() {
                Some(Object::Array(a)) => a,
                Some(Object::Reference(fid)) => doc
                    .get_object(fid)
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .cloned()
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            fields.push(Object::Reference(widget_id));
            af_dict.set("Fields", Object::Array(fields));
            af_dict.set("SigFlags", Object::Integer(3));
            extra_objects.insert(af_id, Object::Dictionary(af_dict));
        }
        Some(Object::Dictionary(mut af_dict)) => {
            let mut fields = match af_dict.get(b"Fields").ok().cloned() {
                Some(Object::Array(a)) => a,
                Some(Object::Reference(fid)) => doc
                    .get_object(fid)
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .cloned()
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            fields.push(Object::Reference(widget_id));
            af_dict.set("Fields", Object::Array(fields));
            af_dict.set("SigFlags", Object::Integer(3));
            catalog_dict.set("AcroForm", Object::Dictionary(af_dict));
            extra_objects.insert(root_id, Object::Dictionary(catalog_dict));
        }
        _ => {
            let mut af_dict = Dictionary::new();
            af_dict.set("Fields", Object::Array(vec![Object::Reference(widget_id)]));
            af_dict.set("SigFlags", Object::Integer(3));
            catalog_dict.set("AcroForm", Object::Dictionary(af_dict));
            extra_objects.insert(root_id, Object::Dictionary(catalog_dict));
        }
    }

    // Assemble incremental update bytes verbatim onto original `pdf_bytes`
    let mut out = Vec::with_capacity(pdf_bytes.len() + SIG_CONTENTS_HEX_LEN + 4096);
    out.extend_from_slice(pdf_bytes);
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }

    let mut offsets: BTreeMap<u32, (usize, u16)> = BTreeMap::new();

    // 1. Write the /Type /Sig object manually so we capture exact ByteRange & Contents offsets
    let sig_offset = out.len();
    offsets.insert(sig_id.0, (sig_offset, sig_id.1));
    let sub_filter = req
        .sub_filter
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("adbe.pkcs7.detached");
    let _ = write!(
        out,
        "{} {} obj\n<< /Type /Sig /Filter /Adobe.PPKLite /SubFilter /{sub_filter} /ByteRange ",
        sig_id.0, sig_id.1
    );
    let br_offset = out.len();
    out.extend_from_slice(BYTERANGE_PLACEHOLDER.as_bytes());
    out.extend_from_slice(b" /Contents <");
    let contents_hex_offset = out.len();
    out.resize(contents_hex_offset + SIG_CONTENTS_HEX_LEN, b'0');
    out.push(b'>');

    if !req.signer_name.is_empty() {
        out.extend_from_slice(b" /Name ");
        write_pdf_object(&mut out, &encode_pdf_unicode(&req.signer_name));
    }
    if !req.reason.is_empty() {
        out.extend_from_slice(b" /Reason ");
        write_pdf_object(&mut out, &encode_pdf_unicode(&req.reason));
    }
    if !req.location.is_empty() {
        out.extend_from_slice(b" /Location ");
        write_pdf_object(&mut out, &encode_pdf_unicode(&req.location));
    }
    if !req.contact_info.is_empty() {
        out.extend_from_slice(b" /ContactInfo ");
        write_pdf_object(&mut out, &encode_pdf_unicode(&req.contact_info));
    }
    if let Some(ref ts) = req.signing_time_pdf {
        if !ts.is_empty() {
            out.extend_from_slice(b" /M ");
            write_pdf_object(
                &mut out,
                &Object::String(ts.as_bytes().to_vec(), StringFormat::Literal),
            );
        }
    }
    out.extend_from_slice(b" >>\nendobj\n");

    // 2. Write all other new/modified objects
    for (oid, obj) in &extra_objects {
        let pos = out.len();
        offsets.insert(oid.0, (pos, oid.1));
        let _ = write!(out, "{} {} obj\n", oid.0, oid.1);
        write_pdf_object(&mut out, obj);
        out.extend_from_slice(b"\nendobj\n");
    }

    // 3. Write incremental cross-reference table OR XRef stream matching previous PDF style
    let new_xref_offset = out.len();
    if prev_is_xref_stream {
        let xref_stm_id = alloc_id();
        offsets.insert(xref_stm_id.0, (new_xref_offset, 0));
        let new_size = next_obj_num as i64;

        // Build /Index and binary W=[1, 4, 2] stream data (sorted by object number)
        let mut index_arr: Vec<Object> = Vec::new();
        let mut stm_data: Vec<u8> = Vec::with_capacity(offsets.len() * 7);
        let keys: Vec<u32> = offsets.keys().copied().collect();
        let mut i = 0;
        while i < keys.len() {
            let start = keys[i];
            let mut count = 1u32;
            while i + (count as usize) < keys.len() && keys[i + (count as usize)] == start + count {
                count += 1;
            }
            index_arr.push(Object::Integer(start as i64));
            index_arr.push(Object::Integer(count as i64));
            for k in start..start + count {
                let (off, gen) = offsets[&k];
                stm_data.push(1u8); // type 1 = in-use uncompressed object
                stm_data.extend_from_slice(&(off as u32).to_be_bytes());
                stm_data.extend_from_slice(&gen.to_be_bytes());
            }
            i += count as usize;
        }

        let mut xref_d = Dictionary::new();
        xref_d.set("Type", Object::Name(b"XRef".to_vec()));
        xref_d.set("Size", Object::Integer(new_size));
        xref_d.set("Prev", Object::Integer(prev_startxref as i64));
        xref_d.set("Root", Object::Reference(root_id));
        if let Ok(info) = doc.trailer.get(b"Info") {
            xref_d.set("Info", info.clone());
        }
        if let Ok(id_val) = doc.trailer.get(b"ID") {
            xref_d.set("ID", id_val.clone());
        }
        xref_d.set(
            "W",
            Object::Array(vec![Object::Integer(1), Object::Integer(4), Object::Integer(2)]),
        );
        xref_d.set("Index", Object::Array(index_arr));
        let xref_obj = Object::Stream(Stream::new(xref_d, stm_data));

        let _ = write!(out, "{} {} obj\n", xref_stm_id.0, xref_stm_id.1);
        write_pdf_object(&mut out, &xref_obj);
        out.extend_from_slice(b"\nendobj\n");
        let _ = write!(out, "startxref\n{new_xref_offset}\n%%EOF\n");
    } else {
        let new_size = next_obj_num as i64;
        out.extend_from_slice(b"xref\n");
        let keys: Vec<u32> = offsets.keys().copied().collect();
        let mut i = 0;
        while i < keys.len() {
            let start = keys[i];
            let mut count = 1u32;
            while i + (count as usize) < keys.len() && keys[i + (count as usize)] == start + count {
                count += 1;
            }
            let _ = writeln!(out, "{start} {count}");
            for k in start..start + count {
                let (off, gen) = offsets[&k];
                let _ = write!(out, "{off:010} {gen:05} n \n");
            }
            i += count as usize;
        }

        let mut tr = Dictionary::new();
        tr.set("Size", Object::Integer(new_size));
        tr.set("Prev", Object::Integer(prev_startxref as i64));
        tr.set("Root", Object::Reference(root_id));
        if let Ok(info) = doc.trailer.get(b"Info") {
            tr.set("Info", info.clone());
        }
        if let Ok(id_val) = doc.trailer.get(b"ID") {
            tr.set("ID", id_val.clone());
        }
        out.extend_from_slice(b"trailer\n");
        write_pdf_object(&mut out, &Object::Dictionary(tr));
        let _ = write!(out, "\nstartxref\n{new_xref_offset}\n%%EOF\n");
    }

    // 4. Patch exact `/ByteRange [0 b1 b2 b3]` in-place without shifting any byte offset!
    let b0 = 0usize;
    let b1 = contents_hex_offset - 1; // offset of '<'
    let b2 = contents_hex_offset + SIG_CONTENTS_HEX_LEN + 1; // byte immediately after '>'
    let b3 = out.len() - b2;
    let br_str = format!("[{b0} {b1} {b2} {b3}]");
    if br_str.len() > BYTERANGE_PLACEHOLDER.len() {
        return Err("PDF size exceeds ByteRange placeholder width".to_string());
    }
    let mut padded = br_str.into_bytes();
    padded.resize(BYTERANGE_PLACEHOLDER.len(), b' ');
    out[br_offset..br_offset + BYTERANGE_PLACEHOLDER.len()].copy_from_slice(&padded);

    // Compute SHA-256 over the two signed byte ranges
    let mut hasher = Sha256::new();
    hasher.update(&out[b0..b0 + b1]);
    hasher.update(&out[b2..b2 + b3]);
    let sha256_hex = bytes_to_hex_upper(&hasher.finalize());

    Ok((
        out,
        PreparedIncrementalSigMeta {
            field_name,
            byte_range: [b0, b1, b2, b3],
            contents_hex_offset,
            contents_hex_len: SIG_CONTENTS_HEX_LEN,
            sha256_hex,
        },
    ))
}

/// Embeds raw CMS/PKCS#7 DER signature bytes into the prepared incremental PDF's `/Contents <...>`
/// slot without touching a single byte covered by `/ByteRange`.
pub fn finalize_incremental_signature(
    prepared_pdf: &[u8],
    contents_hex_offset: usize,
    contents_hex_len: usize,
    cms_der: &[u8],
) -> Result<Vec<u8>, String> {
    let end = contents_hex_offset
        .checked_add(contents_hex_len)
        .ok_or_else(|| "Signature contents offset overflow".to_string())?;
    if end > prepared_pdf.len() {
        return Err("Signature contents range out of bounds".to_string());
    }
    let hex_sig = bytes_to_hex_upper(cms_der);
    if hex_sig.len() > contents_hex_len {
        return Err(format!(
            "CMS signature ({} bytes) exceeds reserved /Contents slot ({} bytes)",
            cms_der.len(),
            contents_hex_len / 2
        ));
    }

    let mut out = prepared_pdf.to_vec();
    out[contents_hex_offset..contents_hex_offset + hex_sig.len()].copy_from_slice(hex_sig.as_bytes());
    for b in &mut out[contents_hex_offset + hex_sig.len()..end] {
        *b = b'0';
    }
    Ok(out)
}

/// Computes the exact DER byte length of an ASN.1 SEQUENCE to strip trailing 0x00 `/Contents` padding cleanly.
fn trim_der_trailing_padding(raw: &[u8]) -> &[u8] {
    if raw.len() < 4 || raw[0] != 0x30 {
        return raw;
    }
    let len_byte = raw[1];
    let (hdr_len, content_len) = if len_byte & 0x80 == 0 {
        (2usize, len_byte as usize)
    } else {
        let num_octets = (len_byte & 0x7F) as usize;
        if num_octets == 0 || num_octets > 4 || 2 + num_octets > raw.len() {
            return raw;
        }
        let mut len = 0usize;
        for i in 0..num_octets {
            len = (len << 8) | (raw[2 + i] as usize);
        }
        (2 + num_octets, len)
    };
    let total = hdr_len.saturating_add(content_len);
    if total <= raw.len() {
        &raw[..total]
    } else {
        raw
    }
}

/// Properly inspects every `/Type /Sig` field via the PDF object graph (Catalog `/AcroForm` + Page `/Annots`),
/// never relying on fragile raw-file regex scanning.
pub fn inspect_pdf_signatures_internal(
    pdf_bytes: &[u8],
) -> Result<Vec<InspectedPdfSignatureDto>, String> {
    let doc = Document::load_mem(pdf_bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?;
    let mut results = Vec::new();
    let mut seen_sig_ids: HashSet<ObjectId> = HashSet::new();

    // Collect candidate signature widget/field dictionaries from /AcroForm /Fields and Page /Annots
    let mut field_dicts: Vec<(String, Dictionary)> = Vec::new();

    if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
        if let Ok(cat) = doc.get_object(root_id).and_then(|o| o.as_dict()) {
            let af_dict_opt = match cat.get(b"AcroForm").ok() {
                Some(Object::Dictionary(d)) => Some(d),
                Some(Object::Reference(id)) => doc.get_object(*id).ok().and_then(|o| o.as_dict().ok()),
                _ => None,
            };
            if let Some(af) = af_dict_opt {
                let fields_arr_opt = match af.get(b"Fields").ok() {
                    Some(Object::Array(a)) => Some(a),
                    Some(Object::Reference(id)) => doc.get_object(*id).ok().and_then(|o| o.as_array().ok()),
                    _ => None,
                };
                if let Some(fields) = fields_arr_opt {
                    for f in fields {
                        if let Ok(fid) = f.as_reference() {
                            if let Ok(fd) = doc.get_object(fid).and_then(|o| o.as_dict()) {
                                let name = fd
                                    .get(b"T")
                                    .ok()
                                    .and_then(|o| match o {
                                        Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                                        _ => None,
                                    })
                                    .unwrap_or_default();
                                field_dicts.push((name, fd.clone()));
                            }
                        }
                    }
                }
            }
        }
    }

    // Also inspect any direct /Type /Sig objects in case of non-AcroForm certification signatures
    for (&oid, obj) in &doc.objects {
        if let Ok(d) = obj.as_dict() {
            if d.get(b"Type").ok().and_then(|o| o.as_name_str().ok()) == Some("Sig")
                && !seen_sig_ids.contains(&oid)
            {
                // Find matching field name if present
                let field_name = field_dicts
                    .iter()
                    .find(|(_, fd)| fd.get(b"V").ok().and_then(|o| o.as_reference().ok()) == Some(oid))
                    .map(|(n, _)| n.clone())
                    .unwrap_or_else(|| format!("Sig_{}", oid.0));
                seen_sig_ids.insert(oid);

                let br_vec: Vec<usize> = d
                    .get(b"ByteRange")
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_i64().ok().and_then(|v| usize::try_from(v).ok()))
                            .collect()
                    })
                    .unwrap_or_default();

                let (byte_range, byte_range_valid, covers_whole_document) = if br_vec.len() == 4 {
                    let [b0, b1, b2, b3] = [br_vec[0], br_vec[1], br_vec[2], br_vec[3]];
                    let end1 = b0.checked_add(b1);
                    let end2 = b2.checked_add(b3);
                    let valid = b0 == 0
                        && matches!((end1, end2), (Some(e1), Some(e2)) if e1 < b2 && e2 <= pdf_bytes.len());
                    let covers_all = valid && b2 + b3 == pdf_bytes.len();
                    ([b0, b1, b2, b3], valid, covers_all)
                } else {
                    ([0, 0, 0, 0], false, false)
                };

                let (sha256_hex, sha384_hex, sha512_hex) = if byte_range_valid {
                    let [b0, b1, b2, b3] = byte_range;
                    let s1 = &pdf_bytes[b0..b0 + b1];
                    let s2 = &pdf_bytes[b2..b2 + b3];

                    let mut h256 = Sha256::new();
                    h256.update(s1);
                    h256.update(s2);

                    let mut h384 = Sha384::new();
                    h384.update(s1);
                    h384.update(s2);

                    let mut h512 = Sha512::new();
                    h512.update(s1);
                    h512.update(s2);

                    (
                        bytes_to_hex_upper(&h256.finalize()),
                        bytes_to_hex_upper(&h384.finalize()),
                        bytes_to_hex_upper(&h512.finalize()),
                    )
                } else {
                    (String::new(), String::new(), String::new())
                };

                let cms_der_hex = d
                    .get(b"Contents")
                    .ok()
                    .and_then(|o| match o {
                        Object::String(b, _) => Some(bytes_to_hex_upper(trim_der_trailing_padding(b))),
                        _ => None,
                    })
                    .unwrap_or_default();

                let read_str = |key: &[u8]| -> String {
                    d.get(key)
                        .ok()
                        .and_then(|o| match o {
                            Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                            _ => None,
                        })
                        .unwrap_or_default()
                };

                let sub_filter = d
                    .get(b"SubFilter")
                    .ok()
                    .and_then(|o| o.as_name_str().ok())
                    .unwrap_or("")
                    .to_string();

                results.push(InspectedPdfSignatureDto {
                    field_name,
                    signer_name: read_str(b"Name"),
                    reason: read_str(b"Reason"),
                    location: read_str(b"Location"),
                    contact_info: read_str(b"ContactInfo"),
                    signing_time: read_str(b"M"),
                    sub_filter,
                    byte_range,
                    byte_range_valid,
                    covers_whole_document,
                    cms_der_hex,
                    sha256_hex,
                    sha384_hex,
                    sha512_hex,
                });
            }
        }
    }

    // Sort signatures chronologically by byteRange end offset
    results.sort_by_key(|s| s.byte_range[2].saturating_add(s.byte_range[3]));
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::build_test_pdf;

    #[test]
    fn test_dual_incremental_signatures_preserve_first_signature_hash() {
        let base = build_test_pdf(&["Multi-Signature Incremental Contract"]);

        // 1st signature
        let (prep1, meta1) = prepare_incremental_signature(
            &base,
            &IncrementalSignRequestDto {
                signer_name: "Nguyễn Minh Khôi".into(),
                reason: "Phê duyệt hợp đồng".into(),
                location: "Hà Nội".into(),
                contact_info: "khoi@minpdf.vn".into(),
                page_number: 1,
                visible_rect: Some([0.60, 0.80, 0.34, 0.10]),
                signing_time_pdf: Some("D:20261214120000Z".into()),
                sub_filter: None,
            },
        )
        .unwrap();
        let fake_der1 = vec![0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x02];
        let signed1 = finalize_incremental_signature(
            &prep1,
            meta1.contents_hex_offset,
            meta1.contents_hex_len,
            &fake_der1,
        )
        .unwrap();

        // 2nd signature appended incrementally ON TOP of signed1!
        let (prep2, meta2) = prepare_incremental_signature(
            &signed1,
            &IncrementalSignRequestDto {
                signer_name: "Trần Thu Hà".into(),
                reason: "Đối soát tài chính".into(),
                location: "TP.HCM".into(),
                contact_info: "".into(),
                page_number: 1,
                visible_rect: Some([0.10, 0.80, 0.34, 0.10]),
                signing_time_pdf: Some("D:20261214130000Z".into()),
                sub_filter: None,
            },
        )
        .unwrap();
        let fake_der2 = vec![0x30, 0x06, 0x02, 0x01, 0x03, 0x02, 0x01, 0x04];
        let signed2 = finalize_incremental_signature(
            &prep2,
            meta2.contents_hex_offset,
            meta2.contents_hex_len,
            &fake_der2,
        )
        .unwrap();

        // Inspect signed2: BOTH signatures MUST be present, valid ByteRange, and Sig 1's SHA-256 MUST MATCH meta1.sha256_hex!
        let sigs = inspect_pdf_signatures_internal(&signed2).unwrap();
        assert_eq!(sigs.len(), 2);
        assert_eq!(sigs[0].signer_name, "Nguyễn Minh Khôi");
        assert!(sigs[0].byte_range_valid);
        assert!(!sigs[0].covers_whole_document); // 2nd incremental update came after it
        assert_eq!(sigs[0].sha256_hex, meta1.sha256_hex, "First signature bytes MUST remain untouched!");

        assert_eq!(sigs[1].signer_name, "Trần Thu Hà");
        assert!(sigs[1].byte_range_valid);
        assert!(sigs[1].covers_whole_document);
        assert_eq!(sigs[1].sha256_hex, meta2.sha256_hex);
    }
}
