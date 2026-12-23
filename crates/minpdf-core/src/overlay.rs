use crate::crypto::{load_pdf_decrypted, reencrypt_if_needed};
use crate::fonts::read_system_font_bytes;
use crate::pdf_utils::{
    deref, finite_clamp, parse_hex_rgb as safe_parse_hex_rgb,
    protect_metadata_streams_from_compression, resolve_page_box_and_rot,
};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::{GenericImageView, ImageFormat};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as FmtWrite;
use std::io::{Cursor, Write};
use ttf_parser::Face;
use unicode_normalization::UnicodeNormalization;

/// Embedded Vietnamese-capable TrueType fonts from `crates/assets/fonts/`.
pub const FONT_SANS_REGULAR: &[u8] = include_bytes!("../../assets/fonts/sans-regular.ttf");
pub const FONT_SANS_BOLD: &[u8] = include_bytes!("../../assets/fonts/sans-bold.ttf");
pub const FONT_MONO_REGULAR: &[u8] = include_bytes!("../../assets/fonts/mono-regular.ttf");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorOverlayText {
    pub x_norm: f64,
    pub y_norm: f64,
    pub w_norm: f64,
    pub h_norm: f64,
    pub text: String,
    pub font_size: f64,
    pub bold: bool,
    pub mono: bool,
    pub color_hex: String,
    pub opacity: f64,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub strike: bool,
    /// `"left"` | `"center"` | `"right"`
    #[serde(default)]
    pub align: String,
    #[serde(default = "default_line_height")]
    pub line_height: f64,
    #[serde(default)]
    pub letter_spacing: f64,
    #[serde(default)]
    pub bg_color_hex: Option<String>,
    #[serde(default)]
    pub border_color_hex: Option<String>,
    #[serde(default)]
    pub border_width: f64,
    #[serde(default)]
    pub padding: f64,
    #[serde(default)]
    pub rotation_deg: f64,
    /// Optional OS TrueType font path discovered via `minpdf_core::fonts::list_system_fonts()`.
    #[serde(default)]
    pub font_path: Option<String>,
    /// When true, emits PDF text rendering mode `3 Tr` (invisible searchable Sandwich OCR text).
    #[serde(default)]
    pub invisible_ocr: bool,
}

fn default_line_height() -> f64 {
    1.32
}

impl Default for VectorOverlayText {
    fn default() -> Self {
        Self {
            x_norm: 0.1,
            y_norm: 0.1,
            w_norm: 0.4,
            h_norm: 0.08,
            text: String::new(),
            font_size: 13.0,
            bold: false,
            mono: false,
            color_hex: "#111827".to_string(),
            opacity: 1.0,
            italic: false,
            underline: false,
            strike: false,
            align: "left".to_string(),
            line_height: 1.32,
            letter_spacing: 0.0,
            bg_color_hex: None,
            border_color_hex: None,
            border_width: 0.0,
            padding: 0.0,
            rotation_deg: 0.0,
            font_path: None,
            invisible_ocr: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VectorOverlayShape {
    /// highlight | underline | strikeout | squiggly | ink | rect | ellipse | line | polygon | arrow | callout | note | stamp | image_stamp | measure_distance | measure_perimeter | measure_area
    pub kind: String,
    pub color_hex: String,
    pub opacity: f64,
    pub stroke_width: f64,
    pub dashed: bool,
    pub rect: Option<[f64; 4]>,
    pub quad_rects: Vec<[f64; 4]>,
    pub points: Vec<[f64; 2]>,
    pub text: String,
    #[serde(default)]
    pub image_bytes: Option<Vec<u8>>,
}

/// Pure-Rust TrueType Type0 `/Identity-H` CIDFont embedder with real `ttf_parser` metrics,
/// NFC Vietnamese normalization, exact `/W` widths & collision-free `/ToUnicode` CMap.
pub struct EmbeddedUnicodeFont {
    pub bytes: Cow<'static, [u8]>,
    pub postscript_name: String,
    pub units_per_em: f64,
    /// Maps Glyph ID -> (advance_width_in_1000_units, original_unicode_char)
    pub used_glyphs: BTreeMap<u16, (i64, char)>,
}

impl EmbeddedUnicodeFont {
    pub fn new(bytes: &'static [u8], name: &str) -> Self {
        let upm = Face::parse(bytes, 0)
            .map(|f| (f.units_per_em() as f64).max(1.0))
            .unwrap_or(2048.0);
        Self {
            bytes: Cow::Borrowed(bytes),
            postscript_name: name.to_string(),
            units_per_em: upm,
            used_glyphs: BTreeMap::new(),
        }
    }

    pub fn from_owned(bytes: Vec<u8>, name: &str) -> Result<Self, String> {
        let face = Face::parse(&bytes, 0).map_err(|e| format!("Invalid TTF font bytes: {e}"))?;
        let upm = (face.units_per_em() as f64).max(1.0);
        let safe_ps: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(40)
            .collect();
        let ps = if safe_ps.is_empty() {
            "MinPDFCustomFont".to_string()
        } else {
            safe_ps
        };
        Ok(Self {
            bytes: Cow::Owned(bytes),
            postscript_name: ps,
            units_per_em: upm,
            used_glyphs: BTreeMap::new(),
        })
    }

    /// Encodes a UTF-8 string (NFC normalized for Vietnamese diacritics) into big-endian
    /// 16-bit GlyphID hex `<GGGG...>` and tracks used glyphs.
    pub fn encode_hex_and_measure(&mut self, text: &str, font_size: f64) -> (String, f64) {
        let Ok(face) = Face::parse(self.bytes.as_ref(), 0) else {
            return ("<>".to_string(), 0.0);
        };
        let scale = 1000.0 / self.units_per_em;
        let normalized: String = text.nfc().collect();
        let mut hex = String::with_capacity(normalized.len() * 4 + 2);
        hex.push('<');
        let mut total_1000 = 0.0;
        for ch in normalized.chars() {
            if ch == '\r' || ch == '\n' {
                continue;
            }
            if ch == '\t' {
                for _ in 0..4 {
                    Self::push_char_glyph(
                        &mut self.used_glyphs,
                        &face,
                        scale,
                        ' ',
                        &mut hex,
                        &mut total_1000,
                    );
                }
                continue;
            }
            if ch.is_control() {
                continue;
            }
            Self::push_char_glyph(
                &mut self.used_glyphs,
                &face,
                scale,
                ch,
                &mut hex,
                &mut total_1000,
            );
        }
        hex.push('>');
        (hex, total_1000 * font_size / 1000.0)
    }

    fn push_char_glyph(
        used_glyphs: &mut BTreeMap<u16, (i64, char)>,
        face: &Face<'_>,
        scale: f64,
        ch: char,
        hex: &mut String,
        total_1000: &mut f64,
    ) {
        let gid = face.glyph_index(ch).map(|g| g.0).unwrap_or(0);
        let adv = face
            .glyph_hor_advance(ttf_parser::GlyphId(gid))
            .map(|a| (a as f64 * scale).round() as i64)
            .unwrap_or(500);
        // Never pollute ToUnicode CMap with .notdef (GID 0), and prefer ASCII space over NBSP
        if gid != 0 {
            used_glyphs
                .entry(gid)
                .and_modify(|(_, existing_ch)| {
                    if ch == ' ' && *existing_ch != ' ' {
                        *existing_ch = ' ';
                    }
                })
                .or_insert((adv, ch));
        }
        let _ = write!(hex, "{:04X}", gid);
        *total_1000 += adv as f64;
    }

    /// Word-wraps a single paragraph so each line fits within `max_width_pt`.
    pub fn wrap_line(&mut self, line: &str, font_size: f64, max_width_pt: f64) -> Vec<String> {
        if max_width_pt <= font_size * 1.5 || line.trim().is_empty() {
            return vec![line.to_string()];
        }
        let (_, full_w) = self.encode_hex_and_measure(line, font_size);
        if full_w <= max_width_pt {
            return vec![line.to_string()];
        }

        let mut lines = Vec::new();
        let mut current = String::new();
        for word in line.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            let (_, cw) = self.encode_hex_and_measure(&candidate, font_size);
            if cw <= max_width_pt || current.is_empty() {
                current = candidate;
            } else {
                lines.push(std::mem::take(&mut current));
                current = word.to_string();
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
        if lines.is_empty() {
            lines.push(String::new());
        }
        lines
    }

    /// Writes the Type0 Font, CIDFontType2, FontDescriptor, zlib-compressed TTF stream, and ToUnicode CMap into `doc`.
    pub fn write_to_doc(&self, doc: &mut Document) -> ObjectId {
        // 1. Compress TTF stream (only set /Filter /FlateDecode if compression succeeds!)
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        let raw_font = self.bytes.as_ref();
        let write_ok = enc.write_all(raw_font).is_ok();
        let (stream_bytes, is_flate) = if write_ok {
            match enc.finish() {
                Ok(c) => (c, true),
                Err(_) => (raw_font.to_vec(), false),
            }
        } else {
            (raw_font.to_vec(), false)
        };

        let mut ff_dict = Dictionary::new();
        ff_dict.set("Length1", Object::Integer(raw_font.len() as i64));
        if is_flate {
            ff_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
        }
        let font_file_id = doc.add_object(Stream::new(ff_dict, stream_bytes));

        // 2. FontDescriptor using real metrics from `ttf_parser::Face`
        let scale = 1000.0 / self.units_per_em;
        let (bbox, ascent, descent, cap_height, italic_angle) =
            if let Ok(face) = Face::parse(raw_font, 0) {
                let bb = face.global_bounding_box();
                let asc = (face.ascender() as f64 * scale).round() as i64;
                let desc = (face.descender() as f64 * scale).round() as i64;
                let cap = face
                    .capital_height()
                    .map(|c| (c as f64 * scale).round() as i64)
                    .unwrap_or((asc * 78) / 100);
                let ital = face.italic_angle().round() as i64;
                (
                    [
                        (bb.x_min as f64 * scale).round() as i64,
                        (bb.y_min as f64 * scale).round() as i64,
                        (bb.x_max as f64 * scale).round() as i64,
                        (bb.y_max as f64 * scale).round() as i64,
                    ],
                    asc,
                    desc,
                    cap,
                    ital,
                )
            } else {
                ([-500, -300, 1400, 1100], 920, -240, 720, 0)
            };

        let mut desc = Dictionary::new();
        desc.set("Type", Object::Name(b"FontDescriptor".to_vec()));
        desc.set(
            "FontName",
            Object::Name(self.postscript_name.as_bytes().to_vec()),
        );
        desc.set("Flags", Object::Integer(32));
        desc.set(
            "FontBBox",
            Object::Array(vec![
                Object::Integer(bbox[0]),
                Object::Integer(bbox[1]),
                Object::Integer(bbox[2]),
                Object::Integer(bbox[3]),
            ]),
        );
        desc.set("ItalicAngle", Object::Integer(italic_angle));
        desc.set("Ascent", Object::Integer(ascent));
        desc.set("Descent", Object::Integer(descent));
        desc.set("CapHeight", Object::Integer(cap_height));
        desc.set("StemV", Object::Integer(80));
        desc.set("FontFile2", Object::Reference(font_file_id));
        let desc_id = doc.add_object(desc);

        // 3. `/W` array: [ gid [w] ... ]
        let mut w_arr = Vec::with_capacity(self.used_glyphs.len() * 2);
        for (&gid, &(adv, _)) in &self.used_glyphs {
            w_arr.push(Object::Integer(gid as i64));
            w_arr.push(Object::Array(vec![Object::Integer(adv)]));
        }

        // 4. CIDSystemInfo
        let mut sys = Dictionary::new();
        sys.set(
            "Registry",
            Object::String(b"Adobe".to_vec(), StringFormat::Literal),
        );
        sys.set(
            "Ordering",
            Object::String(b"Identity".to_vec(), StringFormat::Literal),
        );
        sys.set("Supplement", Object::Integer(0));

        // 5. CIDFontType2
        let mut cid = Dictionary::new();
        cid.set("Type", Object::Name(b"Font".to_vec()));
        cid.set("Subtype", Object::Name(b"CIDFontType2".to_vec()));
        cid.set(
            "BaseFont",
            Object::Name(self.postscript_name.as_bytes().to_vec()),
        );
        cid.set("CIDSystemInfo", Object::Dictionary(sys));
        cid.set("FontDescriptor", Object::Reference(desc_id));
        cid.set("DW", Object::Integer(550));
        if !w_arr.is_empty() {
            cid.set("W", Object::Array(w_arr));
        }
        cid.set("CIDToGIDMap", Object::Name(b"Identity".to_vec()));
        let cid_id = doc.add_object(cid);

        // 6. ToUnicode CMap (enables PDFium text extraction & Ctrl+F search!)
        let mut cmap = String::from(
            "/CIDInit /ProcSet findresource begin\n\
             12 dict begin\n\
             begincmap\n\
             /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
             /CMapName /Adobe-Identity-UCS def\n\
             /CMapType 2 def\n\
             1 begincodespacerange\n\
             <0000> <FFFF>\n\
             endcodespacerange\n",
        );
        let pairs: Vec<(u16, char)> = self
            .used_glyphs
            .iter()
            .map(|(&gid, &(_, ch))| (gid, ch))
            .collect();
        for chunk in pairs.chunks(80) {
            let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
            for &(gid, ch) in chunk {
                let mut u16_buf = [0u16; 2];
                let encoded = ch.encode_utf16(&mut u16_buf);
                let _ = write!(cmap, "<{:04X}> <", gid);
                for code in encoded {
                    let _ = write!(cmap, "{:04X}", code);
                }
                cmap.push_str(">\n");
            }
            cmap.push_str("endbfchar\n");
        }
        cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        let tounicode_id = doc.add_object(Stream::new(Dictionary::new(), cmap.into_bytes()));

        // 7. Type0 top-level font
        let mut type0 = Dictionary::new();
        type0.set("Type", Object::Name(b"Font".to_vec()));
        type0.set("Subtype", Object::Name(b"Type0".to_vec()));
        type0.set(
            "BaseFont",
            Object::Name(self.postscript_name.as_bytes().to_vec()),
        );
        type0.set("Encoding", Object::Name(b"Identity-H".to_vec()));
        type0.set(
            "DescendantFonts",
            Object::Array(vec![Object::Reference(cid_id)]),
        );
        type0.set("ToUnicode", Object::Reference(tounicode_id));
        doc.add_object(type0)
    }
}

pub fn parse_hex_rgb(hex: &str) -> (f64, f64, f64) {
    let [r, g, b] = safe_parse_hex_rgb(hex, [0.22, 0.74, 0.97]);
    (r, g, b)
}

/// Embeds a PNG, JPEG, or WebP image into `doc` as a PDF Image XObject (preserving alpha via `/SMask`).
pub fn embed_image_xobject_in_doc(
    doc: &mut Document,
    image_bytes: &[u8],
) -> Result<(ObjectId, u32, u32), String> {
    if image_bytes.is_empty() {
        return Err("Empty image buffer".into());
    }
    // Fast-path passthrough for standard RGB/Gray JPEG (avoids double-compression loss)
    if image_bytes.len() > 3 && image_bytes[0] == 0xFF && image_bytes[1] == 0xD8 {
        if let Ok(img) = image::load_from_memory_with_format(image_bytes, ImageFormat::Jpeg) {
            let (w, h) = img.dimensions();
            let mut d = Dictionary::new();
            d.set("Type", Object::Name(b"XObject".to_vec()));
            d.set("Subtype", Object::Name(b"Image".to_vec()));
            d.set("Width", Object::Integer(w as i64));
            d.set("Height", Object::Integer(h as i64));
            d.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
            d.set("BitsPerComponent", Object::Integer(8));
            d.set("Filter", Object::Name(b"DCTDecode".to_vec()));
            let id = doc.add_object(Stream::new(d, image_bytes.to_vec()));
            return Ok((id, w, h));
        }
    }

    let dyn_img = image::load_from_memory(image_bytes)
        .map_err(|e| format!("Unsupported or corrupt image: {e}"))?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let px_count = (w as usize) * (h as usize);
    let mut rgb_raw = Vec::with_capacity(px_count * 3);
    let mut alpha_raw = Vec::with_capacity(px_count);
    let mut has_alpha = false;
    for p in rgba.pixels() {
        rgb_raw.push(p[0]);
        rgb_raw.push(p[1]);
        rgb_raw.push(p[2]);
        alpha_raw.push(p[3]);
        if p[3] < 255 {
            has_alpha = true;
        }
    }

    let smask_id = if has_alpha {
        let mut a_enc = ZlibEncoder::new(Vec::new(), Compression::default());
        a_enc
            .write_all(&alpha_raw)
            .map_err(|e| format!("Alpha deflate error: {e}"))?;
        let a_comp = a_enc
            .finish()
            .map_err(|e| format!("Alpha finish error: {e}"))?;
        let mut sm = Dictionary::new();
        sm.set("Type", Object::Name(b"XObject".to_vec()));
        sm.set("Subtype", Object::Name(b"Image".to_vec()));
        sm.set("Width", Object::Integer(w as i64));
        sm.set("Height", Object::Integer(h as i64));
        sm.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
        sm.set("BitsPerComponent", Object::Integer(8));
        sm.set("Filter", Object::Name(b"FlateDecode".to_vec()));
        Some(doc.add_object(Stream::new(sm, a_comp)))
    } else {
        None
    };

    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&rgb_raw)
        .map_err(|e| format!("RGB deflate error: {e}"))?;
    let comp = enc.finish().map_err(|e| format!("RGB finish error: {e}"))?;

    let mut d = Dictionary::new();
    d.set("Type", Object::Name(b"XObject".to_vec()));
    d.set("Subtype", Object::Name(b"Image".to_vec()));
    d.set("Width", Object::Integer(w as i64));
    d.set("Height", Object::Integer(h as i64));
    d.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    d.set("BitsPerComponent", Object::Integer(8));
    d.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    if let Some(sid) = smask_id {
        d.set("SMask", Object::Reference(sid));
    }
    let id = doc.add_object(Stream::new(d, comp));
    Ok((id, w, h))
}

/// Removes white/near-white paper backgrounds from scanned handwritten signature images,
/// returning a crisp transparent PNG ready for visual stamping.
pub fn strip_white_background_to_png(image_bytes: &[u8], threshold: u8) -> Result<Vec<u8>, String> {
    let dyn_img = image::load_from_memory(image_bytes)
        .map_err(|e| format!("Failed decoding signature image: {e}"))?;
    let mut rgba = dyn_img.to_rgba8();
    let soft_low = threshold.saturating_sub(32) as f32;
    let soft_high = threshold as f32;
    let span = (soft_high - soft_low).max(1.0);
    for px in rgba.pixels_mut() {
        let luma = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
        if luma >= soft_high {
            px[3] = 0;
        } else if luma > soft_low {
            let factor = 1.0 - (luma - soft_low) / span;
            px[3] = ((px[3] as f32) * factor).clamp(0.0, 255.0) as u8;
        }
    }
    let mut out = Vec::new();
    rgba.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| format!("Failed encoding transparent PNG: {e}"))?;
    Ok(out)
}

/// Generates a single-page transparent vector PDF buffer containing all overlays for one page,
/// ready to be stamped losslessly as a Form XObject by `structure::apply_edits_and_overlays`.
pub fn build_single_page_overlay_pdf(
    width_pt: f64,
    height_pt: f64,
    shapes: &[VectorOverlayShape],
    texts: &[VectorOverlayText],
) -> Result<Vec<u8>, String> {
    let width_pt = finite_clamp(width_pt, 10.0, 14_400.0, 595.28);
    let height_pt = finite_clamp(height_pt, 10.0, 14_400.0, 841.89);

    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();

    let mut f_reg = EmbeddedUnicodeFont::new(FONT_SANS_REGULAR, "MinPDFSans-Regular");
    let mut f_bold = EmbeddedUnicodeFont::new(FONT_SANS_BOLD, "MinPDFSans-Bold");
    let mut f_mono = EmbeddedUnicodeFont::new(FONT_MONO_REGULAR, "MinPDFMono-Regular");

    let mut ops = String::new();
    let mut ext_gstates = Dictionary::new();
    let mut xobjects = Dictionary::new();
    let mut custom_fonts: HashMap<String, (String, EmbeddedUnicodeFont)> = HashMap::new();
    let mut gs_idx = 0usize;
    let mut img_idx = 0usize;

    let mut push_gs = |doc: &mut Document, alpha: f64, multiply: bool| -> String {
        gs_idx += 1;
        let name = format!("GS{gs_idx}");
        let clamped = finite_clamp(alpha, 0.05, 1.0, 0.85) as f32;
        let mut gs = Dictionary::new();
        gs.set("Type", Object::Name(b"ExtGState".to_vec()));
        gs.set("ca", Object::Real(clamped));
        gs.set("CA", Object::Real(clamped));
        if multiply {
            gs.set("BM", Object::Name(b"Multiply".to_vec()));
        }
        let id = doc.add_object(gs);
        ext_gstates.set(name.as_bytes(), Object::Reference(id));
        name
    };

    for shape in shapes {
        let (r, g, b) = parse_hex_rgb(&shape.color_hex);
        let kind = shape.kind.to_ascii_lowercase();
        let multiply = kind == "highlight";
        let alpha = if multiply {
            finite_clamp(shape.opacity, 0.05, 0.42, 0.35)
        } else {
            finite_clamp(shape.opacity, 0.1, 1.0, 0.9)
        };
        let gs = push_gs(&mut doc, alpha, multiply);
        let _ = writeln!(ops, "q /{gs} gs");

        match kind.as_str() {
            "highlight" => {
                let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} rg");
                let rects: Vec<[f64; 4]> = if !shape.quad_rects.is_empty() {
                    shape.quad_rects.clone()
                } else {
                    shape.rect.into_iter().collect()
                };
                for q in rects {
                    let x = finite_clamp(q[0], 0.0, 1.0, 0.0) * width_pt;
                    let qy = finite_clamp(q[1], 0.0, 1.0, 0.0);
                    let qw = finite_clamp(q[2], 0.0, 1.0, 0.0);
                    let qh = finite_clamp(q[3], 0.0, 1.0, 0.0);
                    let y = height_pt - (qy + qh) * height_pt;
                    let rw = qw * width_pt;
                    let rh = qh * height_pt;
                    let _ = writeln!(ops, "{x:.2} {y:.2} {rw:.2} {rh:.2} re f");
                }
            }
            "underline" | "strikeout" => {
                let sw = finite_clamp(shape.stroke_width, 1.0, 6.0, 2.0);
                let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} RG {sw:.2} w 1 J");
                let rects: Vec<[f64; 4]> = if !shape.quad_rects.is_empty() {
                    shape.quad_rects.clone()
                } else {
                    shape.rect.into_iter().collect()
                };
                for q in rects {
                    let qx = finite_clamp(q[0], 0.0, 1.0, 0.0);
                    let qy = finite_clamp(q[1], 0.0, 1.0, 0.0);
                    let qw = finite_clamp(q[2], 0.0, 1.0, 0.0);
                    let qh = finite_clamp(q[3], 0.0, 1.0, 0.0);
                    let x1 = qx * width_pt;
                    let x2 = (qx + qw) * width_pt;
                    let line_y = if kind == "underline" {
                        height_pt - (qy + qh) * height_pt + 1.0
                    } else {
                        height_pt - (qy + qh * 0.5) * height_pt
                    };
                    let _ = writeln!(ops, "{x1:.2} {line_y:.2} m {x2:.2} {line_y:.2} l S");
                }
            }
            "ink" => {
                if shape.points.len() >= 2 {
                    let sw = finite_clamp(shape.stroke_width, 0.8, 18.0, 2.4);
                    let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} RG {sw:.2} w 1 J 1 j");
                    if shape.dashed {
                        ops.push_str("[6 4] 0 d\n");
                    }
                    let p0 = shape.points[0];
                    let _ = writeln!(
                        ops,
                        "{:.2} {:.2} m",
                        finite_clamp(p0[0], 0.0, 1.0, 0.0) * width_pt,
                        height_pt - finite_clamp(p0[1], 0.0, 1.0, 0.0) * height_pt
                    );
                    for pt in &shape.points[1..] {
                        let _ = writeln!(
                            ops,
                            "{:.2} {:.2} l",
                            finite_clamp(pt[0], 0.0, 1.0, 0.0) * width_pt,
                            height_pt - finite_clamp(pt[1], 0.0, 1.0, 0.0) * height_pt
                        );
                    }
                    ops.push_str("S\n");
                }
            }
            "rect" => {
                if let Some(q) = shape.rect {
                    let sw = finite_clamp(shape.stroke_width, 1.0, 14.0, 2.2);
                    let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} RG {sw:.2} w 1 j");
                    if shape.dashed {
                        ops.push_str("[6 4] 0 d\n");
                    }
                    let qx = finite_clamp(q[0], 0.0, 1.0, 0.0);
                    let qy = finite_clamp(q[1], 0.0, 1.0, 0.0);
                    let qw = finite_clamp(q[2], 0.0, 1.0, 0.0);
                    let qh = finite_clamp(q[3], 0.0, 1.0, 0.0);
                    let x = qx * width_pt;
                    let y = height_pt - (qy + qh) * height_pt;
                    let rw = qw * width_pt;
                    let rh = qh * height_pt;
                    let _ = writeln!(ops, "{x:.2} {y:.2} {rw:.2} {rh:.2} re S");
                }
            }
            "arrow" => {
                if shape.points.len() >= 2 {
                    let sw = finite_clamp(shape.stroke_width, 1.0, 12.0, 2.2);
                    let p0 = shape.points[0];
                    let p1 = shape.points[shape.points.len() - 1];
                    let x1 = finite_clamp(p0[0], 0.0, 1.0, 0.0) * width_pt;
                    let y1 = height_pt - finite_clamp(p0[1], 0.0, 1.0, 0.0) * height_pt;
                    let x2 = finite_clamp(p1[0], 0.0, 1.0, 0.0) * width_pt;
                    let y2 = height_pt - finite_clamp(p1[1], 0.0, 1.0, 0.0) * height_pt;
                    let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} RG {sw:.2} w 1 J 1 j");
                    if shape.dashed {
                        ops.push_str("[6 4] 0 d\n");
                    }
                    let _ = writeln!(ops, "{x1:.2} {y1:.2} m {x2:.2} {y2:.2} l S");
                    if shape.dashed {
                        ops.push_str("[] 0 d\n");
                    }
                    let ang = (y2 - y1).atan2(x2 - x1);
                    let head = 10.0 + sw;
                    let hx1 = x2 - head * (ang - 0.45).cos();
                    let hy1 = y2 - head * (ang - 0.45).sin();
                    let hx2 = x2 - head * (ang + 0.45).cos();
                    let hy2 = y2 - head * (ang + 0.45).sin();
                    let _ = writeln!(
                        ops,
                        "{hx1:.2} {hy1:.2} m {x2:.2} {y2:.2} l {hx2:.2} {hy2:.2} l S"
                    );
                }
            }
            "squiggly" => {
                let sw = finite_clamp(shape.stroke_width, 0.8, 4.0, 1.5);
                let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} RG {sw:.2} w 1 J 1 j");
                let rects: Vec<[f64; 4]> = if !shape.quad_rects.is_empty() {
                    shape.quad_rects.clone()
                } else {
                    shape.rect.into_iter().collect()
                };
                for q in rects {
                    let x1 = finite_clamp(q[0], 0.0, 1.0, 0.0) * width_pt;
                    let x2 = (finite_clamp(q[0], 0.0, 1.0, 0.0)
                        + finite_clamp(q[2], 0.0, 1.0, 0.0))
                        * width_pt;
                    let y = height_pt
                        - (finite_clamp(q[1], 0.0, 1.0, 0.0) + finite_clamp(q[3], 0.0, 1.0, 0.0))
                            * height_pt
                        + 1.5;
                    let step = 4.0;
                    let amp = 2.0;
                    let mut cx = x1;
                    let mut up = true;
                    let _ = writeln!(ops, "{cx:.2} {y:.2} m");
                    while cx + step <= x2 {
                        cx += step;
                        let ny = if up { y + amp } else { y - amp };
                        up = !up;
                        let _ = writeln!(ops, "{cx:.2} {ny:.2} l");
                    }
                    ops.push_str("S\n");
                }
            }
            "ellipse" => {
                if let Some(q) = shape.rect {
                    let sw = finite_clamp(shape.stroke_width, 1.0, 14.0, 2.2);
                    let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} RG {sw:.2} w");
                    if shape.dashed {
                        ops.push_str("[6 4] 0 d\n");
                    }
                    let rx = (finite_clamp(q[2], 0.0, 1.0, 0.0) * width_pt) * 0.5;
                    let ry = (finite_clamp(q[3], 0.0, 1.0, 0.0) * height_pt) * 0.5;
                    let cx = finite_clamp(q[0], 0.0, 1.0, 0.0) * width_pt + rx;
                    let cy = height_pt - finite_clamp(q[1], 0.0, 1.0, 0.0) * height_pt - ry;
                    let k = 0.552_284_75;
                    let ox = rx * k;
                    let oy = ry * k;
                    let _ = writeln!(ops, "{:.2} {:.2} m", cx + rx, cy);
                    let _ = writeln!(
                        ops,
                        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
                        cx + rx,
                        cy + oy,
                        cx + ox,
                        cy + ry,
                        cx,
                        cy + ry
                    );
                    let _ = writeln!(
                        ops,
                        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
                        cx - ox,
                        cy + ry,
                        cx - rx,
                        cy + oy,
                        cx - rx,
                        cy
                    );
                    let _ = writeln!(
                        ops,
                        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
                        cx - rx,
                        cy - oy,
                        cx - ox,
                        cy - ry,
                        cx,
                        cy - ry
                    );
                    let _ = writeln!(
                        ops,
                        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c S",
                        cx + ox,
                        cy - ry,
                        cx + rx,
                        cy - oy,
                        cx + rx,
                        cy
                    );
                }
            }
            "line" | "measure_distance" => {
                if shape.points.len() >= 2 {
                    let sw = finite_clamp(shape.stroke_width, 1.0, 12.0, 2.0);
                    let p0 = shape.points[0];
                    let p1 = shape.points[shape.points.len() - 1];
                    let x1 = finite_clamp(p0[0], 0.0, 1.0, 0.0) * width_pt;
                    let y1 = height_pt - finite_clamp(p0[1], 0.0, 1.0, 0.0) * height_pt;
                    let x2 = finite_clamp(p1[0], 0.0, 1.0, 0.0) * width_pt;
                    let y2 = height_pt - finite_clamp(p1[1], 0.0, 1.0, 0.0) * height_pt;
                    let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} RG {sw:.2} w 1 J");
                    if shape.dashed {
                        ops.push_str("[6 4] 0 d\n");
                    }
                    let _ = writeln!(ops, "{x1:.2} {y1:.2} m {x2:.2} {y2:.2} l S");
                    if kind == "measure_distance" && !shape.text.trim().is_empty() {
                        let mx = (x1 + x2) * 0.5;
                        let my = (y1 + y2) * 0.5 + 6.0;
                        let (hex, tw) = f_bold.encode_hex_and_measure(shape.text.trim(), 9.5);
                        let _ = writeln!(
                            ops,
                            "0.08 0.11 0.18 rg {:.2} {:.2} {:.2} 14 re f",
                            mx - tw * 0.5 - 4.0,
                            my - 3.0,
                            tw + 8.0
                        );
                        let _ = writeln!(
                            ops,
                            "BT /F2 9.5 Tf 1 1 1 rg {:.2} {:.2} Td {hex} Tj ET",
                            mx - tw * 0.5,
                            my
                        );
                    }
                }
            }
            "polygon" | "measure_perimeter" | "measure_area" => {
                if shape.points.len() >= 2 {
                    let sw = finite_clamp(shape.stroke_width, 1.0, 12.0, 2.0);
                    let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} RG {sw:.2} w 1 J 1 j");
                    if shape.dashed {
                        ops.push_str("[6 4] 0 d\n");
                    }
                    let p0 = shape.points[0];
                    let mut sum_x = finite_clamp(p0[0], 0.0, 1.0, 0.0) * width_pt;
                    let mut sum_y = height_pt - finite_clamp(p0[1], 0.0, 1.0, 0.0) * height_pt;
                    let _ = writeln!(ops, "{sum_x:.2} {sum_y:.2} m");
                    for pt in &shape.points[1..] {
                        let px = finite_clamp(pt[0], 0.0, 1.0, 0.0) * width_pt;
                        let py = height_pt - finite_clamp(pt[1], 0.0, 1.0, 0.0) * height_pt;
                        sum_x += px;
                        sum_y += py;
                        let _ = writeln!(ops, "{px:.2} {py:.2} l");
                    }
                    if kind == "measure_area" || kind == "polygon" {
                        ops.push_str("h S\n");
                    } else {
                        ops.push_str("S\n");
                    }
                    if !shape.text.trim().is_empty() {
                        let cx = sum_x / shape.points.len() as f64;
                        let cy = sum_y / shape.points.len() as f64;
                        let (hex, tw) = f_bold.encode_hex_and_measure(shape.text.trim(), 9.5);
                        let _ = writeln!(
                            ops,
                            "0.08 0.11 0.18 rg {:.2} {:.2} {:.2} 14 re f",
                            cx - tw * 0.5 - 4.0,
                            cy - 3.0,
                            tw + 8.0
                        );
                        let _ = writeln!(
                            ops,
                            "BT /F2 9.5 Tf 1 1 1 rg {:.2} {:.2} Td {hex} Tj ET",
                            cx - tw * 0.5,
                            cy
                        );
                    }
                }
            }
            "callout" => {
                if let Some(q) = shape.rect {
                    let x = finite_clamp(q[0], 0.0, 1.0, 0.0) * width_pt;
                    let y = height_pt
                        - (finite_clamp(q[1], 0.0, 1.0, 0.0) + finite_clamp(q[3], 0.0, 1.0, 0.0))
                            * height_pt;
                    let rw = (finite_clamp(q[2], 0.0, 1.0, 0.0) * width_pt).max(60.0);
                    let rh = (finite_clamp(q[3], 0.0, 1.0, 0.0) * height_pt).max(26.0);
                    if let Some(anchor) = shape.points.first() {
                        let ax = finite_clamp(anchor[0], 0.0, 1.0, 0.0) * width_pt;
                        let ay = height_pt - finite_clamp(anchor[1], 0.0, 1.0, 0.0) * height_pt;
                        let _ = writeln!(
                            ops,
                            "{r:.4} {g:.4} {b:.4} RG 1.6 w {ax:.2} {ay:.2} m {:.2} {:.2} l S",
                            x,
                            y + rh * 0.5
                        );
                    }
                    let _ = writeln!(
                        ops,
                        "1 1 1 rg {r:.4} {g:.4} {b:.4} RG 1.5 w {x:.2} {y:.2} {rw:.2} {rh:.2} re B"
                    );
                    let (hex, _) = f_reg.encode_hex_and_measure(shape.text.trim(), 10.0);
                    let _ = writeln!(
                        ops,
                        "BT /F1 10.0 Tf 0.1 0.12 0.16 rg {:.2} {:.2} Td {hex} Tj ET",
                        x + 6.0,
                        y + rh - 15.0
                    );
                }
            }
            "image_stamp" => {
                if let (Some(q), Some(img_bytes)) = (shape.rect, shape.image_bytes.as_deref()) {
                    if let Ok((iid, _, _)) = embed_image_xobject_in_doc(&mut doc, img_bytes) {
                        img_idx += 1;
                        let iname = format!("Im{img_idx}");
                        xobjects.set(iname.as_bytes(), Object::Reference(iid));
                        let x = finite_clamp(q[0], 0.0, 1.0, 0.0) * width_pt;
                        let y = height_pt
                            - (finite_clamp(q[1], 0.0, 1.0, 0.0)
                                + finite_clamp(q[3], 0.0, 1.0, 0.0))
                                * height_pt;
                        let rw = (finite_clamp(q[2], 0.0, 1.0, 0.0) * width_pt).max(10.0);
                        let rh = (finite_clamp(q[3], 0.0, 1.0, 0.0) * height_pt).max(10.0);
                        let _ =
                            writeln!(ops, "q {rw:.2} 0 0 {rh:.2} {x:.2} {y:.2} cm /{iname} Do Q");
                    }
                }
            }
            "note" | "stamp" => {
                if let Some(q) = shape.rect {
                    let qx = finite_clamp(q[0], 0.0, 1.0, 0.0);
                    let qy = finite_clamp(q[1], 0.0, 1.0, 0.0);
                    let qw = finite_clamp(q[2], 0.0, 1.0, 0.0);
                    let qh = finite_clamp(q[3], 0.0, 1.0, 0.0);
                    let x = qx * width_pt;
                    let y = height_pt - (qy + qh) * height_pt;
                    let rw = (qw * width_pt).max(24.0);
                    let rh = (qh * height_pt).max(18.0);
                    if kind == "note" {
                        // Use user-chosen tint (or warm sticky yellow if default)
                        let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} rg 0.35 0.30 0.15 RG 1.2 w");
                        let _ = writeln!(ops, "{x:.2} {y:.2} {rw:.2} {rh:.2} re B");
                        let mut line_y = y + rh - 16.0;
                        for raw_line in shape.text.lines() {
                            for wrapped in f_reg.wrap_line(raw_line, 10.0, (rw - 14.0).max(20.0)) {
                                if line_y < y + 4.0 {
                                    break;
                                }
                                let (hex, _) = f_reg.encode_hex_and_measure(&wrapped, 10.0);
                                let _ = writeln!(
                                    ops,
                                    "BT /F1 10.0 Tf 0.12 0.12 0.14 rg {:.2} {:.2} Td {hex} Tj ET",
                                    x + 7.0,
                                    line_y
                                );
                                line_y -= 13.0;
                            }
                        }
                    } else {
                        let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} RG 2.0 w");
                        let _ = writeln!(ops, "{x:.2} {y:.2} {rw:.2} {rh:.2} re S");
                        let lines: Vec<&str> = shape.text.lines().collect();
                        let total_lines = lines.len().max(1);
                        let fs = (rh / (total_lines as f64 * 1.45)).clamp(8.5, 16.0);
                        let start_y = y + rh - (rh - fs * total_lines as f64) * 0.5 - fs * 0.85;
                        for (idx, line) in lines.iter().enumerate() {
                            let (hex, _) = f_bold.encode_hex_and_measure(line, fs);
                            let ly = start_y - (idx as f64) * (fs * 1.25);
                            let _ = writeln!(
                                ops,
                                "BT /F2 {fs:.1} Tf {r:.4} {g:.4} {b:.4} rg {:.2} {:.2} Td {hex} Tj ET",
                                x + 8.0,
                                ly
                            );
                        }
                    }
                }
            }
            _ => {}
        }
        ops.push_str("Q\n");
    }

    for txt in texts {
        if txt.text.trim().is_empty() {
            continue;
        }
        let (r, g, b) = parse_hex_rgb(&txt.color_hex);
        let gs = push_gs(&mut doc, txt.opacity, false);
        let size = finite_clamp(txt.font_size, 6.0, 96.0, 14.0);
        let pad = finite_clamp(txt.padding, 0.0, 36.0, 0.0);
        let line_h_mult = finite_clamp(txt.line_height, 0.85, 3.0, 1.32);
        let letter_sp = finite_clamp(txt.letter_spacing, -2.0, 12.0, 0.0);
        let x = finite_clamp(txt.x_norm, 0.0, 1.0, 0.0) * width_pt;
        let box_w = if txt.w_norm.is_finite() && txt.w_norm > 0.02 {
            (txt.w_norm.clamp(0.02, 1.0) * width_pt).max(size * 2.0)
        } else {
            (width_pt - x).max(size * 2.0)
        };
        let box_h = if txt.h_norm.is_finite() && txt.h_norm > 0.01 {
            (txt.h_norm.clamp(0.01, 1.0) * height_pt).max(size * 1.4)
        } else {
            size * 1.6
        };
        let box_top = height_pt - finite_clamp(txt.y_norm, 0.0, 1.0, 0.0) * height_pt;
        let box_bottom = box_top - box_h;

        // Resolve optional OS TrueType font from `minpdf_core::fonts`
        let custom_tag: Option<String> = txt.font_path.as_deref().and_then(|fp| {
            if let Some((tag, _)) = custom_fonts.get(fp) {
                return Some(tag.clone());
            }
            let bytes = read_system_font_bytes(fp).ok()?;
            let tag = format!("FC{}", custom_fonts.len() + 1);
            let font = EmbeddedUnicodeFont::from_owned(bytes, &tag).ok()?;
            custom_fonts.insert(fp.to_string(), (tag.clone(), font));
            Some(tag)
        });

        let font_tag = if let Some(ref tag) = custom_tag {
            format!("/{tag}")
        } else if txt.mono {
            "/F3".to_string()
        } else if txt.bold {
            "/F2".to_string()
        } else {
            "/F1".to_string()
        };

        let _ = writeln!(ops, "q /{gs} gs");
        let rot_deg = finite_clamp(txt.rotation_deg, -180.0, 180.0, 0.0);
        if rot_deg.abs() > 0.05 {
            let cx = x + box_w * 0.5;
            let cy = box_bottom + box_h * 0.5;
            let rad = (-rot_deg).to_radians();
            let (c, s) = (rad.cos(), rad.sin());
            let _ = writeln!(
                ops,
                "1 0 0 1 {cx:.2} {cy:.2} cm {c:.5} {s:.5} {:.5} {c:.5} 0 0 cm 1 0 0 1 {:.2} {:.2} cm",
                -s, -cx, -cy
            );
        }

        if let Some(ref bg) = txt.bg_color_hex {
            if !bg.trim().is_empty() {
                let (br, bgc, bb) = parse_hex_rgb(bg);
                let _ = writeln!(
                    ops,
                    "{br:.4} {bgc:.4} {bb:.4} rg {x:.2} {box_bottom:.2} {box_w:.2} {box_h:.2} re f"
                );
            }
        }
        if let Some(ref bd) = txt.border_color_hex {
            if !bd.trim().is_empty() && txt.border_width > 0.1 {
                let (dr, dg, db) = parse_hex_rgb(bd);
                let bw = finite_clamp(txt.border_width, 0.5, 10.0, 1.0);
                let _ = writeln!(
                    ops,
                    "{dr:.4} {dg:.4} {db:.4} RG {bw:.2} w {x:.2} {box_bottom:.2} {box_w:.2} {box_h:.2} re S"
                );
            }
        }

        let inner_w = (box_w - pad * 2.0).max(size * 1.5);
        let top_y = box_top - pad - size;
        let skew = if txt.italic { 0.21 } else { 0.0 };
        let tr_mode = if txt.invisible_ocr { 3 } else { 0 };

        let mut line_idx = 0usize;
        for raw_line in txt.text.lines() {
            let wrapped_lines =
                if let Some(fp) = txt.font_path.as_deref().filter(|_| custom_tag.is_some()) {
                    custom_fonts
                        .get_mut(fp)
                        .map(|(_, f)| f.wrap_line(raw_line, size, inner_w))
                        .unwrap_or_else(|| vec![raw_line.to_string()])
                } else if txt.mono {
                    f_mono.wrap_line(raw_line, size, inner_w)
                } else if txt.bold {
                    f_bold.wrap_line(raw_line, size, inner_w)
                } else {
                    f_reg.wrap_line(raw_line, size, inner_w)
                };
            for line in wrapped_lines {
                let (hex, line_w) =
                    if let Some(fp) = txt.font_path.as_deref().filter(|_| custom_tag.is_some()) {
                        custom_fonts
                            .get_mut(fp)
                            .map(|(_, f)| f.encode_hex_and_measure(&line, size))
                            .unwrap_or_else(|| ("<>".to_string(), 0.0))
                    } else if txt.mono {
                        f_mono.encode_hex_and_measure(&line, size)
                    } else if txt.bold {
                        f_bold.encode_hex_and_measure(&line, size)
                    } else {
                        f_reg.encode_hex_and_measure(&line, size)
                    };
                let lx = match txt.align.as_str() {
                    "center" => x + pad + ((inner_w - line_w) * 0.5).max(0.0),
                    "right" => x + pad + (inner_w - line_w).max(0.0),
                    _ => x + pad,
                };
                let ly = top_y - (line_idx as f64) * (size * line_h_mult);
                let _ = writeln!(
                    ops,
                    "BT {font_tag} {size:.2} Tf {tr_mode} Tr {letter_sp:.2} Tc {r:.4} {g:.4} {b:.4} rg 1 0 {skew:.3} 1 {lx:.2} {ly:.2} Tm {hex} Tj ET"
                );
                if !txt.invisible_ocr && line_w > 1.0 {
                    let dec_w = (size * 0.075).clamp(0.7, 3.0);
                    if txt.underline {
                        let uy = ly - size * 0.14;
                        let _ = writeln!(
                            ops,
                            "{r:.4} {g:.4} {b:.4} RG {dec_w:.2} w {lx:.2} {uy:.2} m {:.2} {uy:.2} l S",
                            lx + line_w
                        );
                    }
                    if txt.strike {
                        let sy = ly + size * 0.30;
                        let _ = writeln!(
                            ops,
                            "{r:.4} {g:.4} {b:.4} RG {dec_w:.2} w {lx:.2} {sy:.2} m {:.2} {sy:.2} l S",
                            lx + line_w
                        );
                    }
                }
                line_idx += 1;
            }
        }
        ops.push_str("Q\n");
    }

    let mut fonts = Dictionary::new();
    if !f_reg.used_glyphs.is_empty() {
        let id = f_reg.write_to_doc(&mut doc);
        fonts.set("F1", Object::Reference(id));
    }
    if !f_bold.used_glyphs.is_empty() {
        let id = f_bold.write_to_doc(&mut doc);
        fonts.set("F2", Object::Reference(id));
    }
    if !f_mono.used_glyphs.is_empty() {
        let id = f_mono.write_to_doc(&mut doc);
        fonts.set("F3", Object::Reference(id));
    }
    for (_, (tag, font)) in custom_fonts {
        if !font.used_glyphs.is_empty() {
            let id = font.write_to_doc(&mut doc);
            fonts.set(tag.as_bytes(), Object::Reference(id));
        }
    }

    let mut resources = Dictionary::new();
    if !fonts.is_empty() {
        resources.set("Font", Object::Dictionary(fonts));
    }
    if !ext_gstates.is_empty() {
        resources.set("ExtGState", Object::Dictionary(ext_gstates));
    }
    if !xobjects.is_empty() {
        resources.set("XObject", Object::Dictionary(xobjects));
    }

    let content_id = doc.add_object(Stream::new(Dictionary::new(), ops.into_bytes()));

    let mut page = Dictionary::new();
    page.set("Type", Object::Name(b"Page".to_vec()));
    page.set("Parent", Object::Reference(pages_id));
    page.set(
        "MediaBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(width_pt as f32),
            Object::Real(height_pt as f32),
        ]),
    );
    page.set("Resources", Object::Dictionary(resources));
    page.set("Contents", Object::Reference(content_id));
    let page_id = doc.add_object(page);

    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set("Kids", Object::Array(vec![Object::Reference(page_id)]));
    pages.set("Count", Object::Integer(1));
    doc.objects.insert(pages_id, Object::Dictionary(pages));

    let mut catalog = Dictionary::new();
    catalog.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog.set("Pages", Object::Reference(pages_id));
    let catalog_id = doc.add_object(catalog);
    doc.trailer.set("Root", Object::Reference(catalog_id));

    doc.compress();
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed saving vector overlay PDF: {e}"))?;
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrWordBoxDto {
    pub text: String,
    /// Visual normalized bounding rect `[x, y, w, h]` in 0..1 (top-left origin).
    pub rect_norm: [f64; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrPageLayerDto {
    /// 1-based page number
    pub page_number: u32,
    pub words: Vec<OcrWordBoxDto>,
}

/// Embeds an invisible searchable Vietnamese/English Unicode text layer (`3 Tr` Sandwich PDF)
/// directly onto the specified PDF pages so scanned PDFs become selectable and `Ctrl+F` searchable!
pub fn embed_sandwich_ocr_text_layer(
    pdf_bytes: &[u8],
    password: Option<&str>,
    pages_ocr: &[OcrPageLayerDto],
) -> Result<Vec<u8>, String> {
    if pages_ocr.is_empty() {
        return Err("No OCR pages supplied to embed".into());
    }
    let (mut doc, enc_ctx) = load_pdf_decrypted(pdf_bytes, password)?;
    let pages = doc.get_pages();
    let mut ocr_font = EmbeddedUnicodeFont::new(FONT_SANS_REGULAR, "MinPDFSandwichOCR");

    let mut per_page_ops: Vec<(ObjectId, Vec<u8>)> = Vec::new();
    for layer in pages_ocr {
        if layer.words.is_empty() {
            continue;
        }
        let Some(&page_id) = pages.get(&layer.page_number) else {
            continue;
        };
        let ([bx0, by0, bx1, by1], _rot) = resolve_page_box_and_rot(&doc, page_id);
        let pw = (bx1 - bx0).max(1.0);
        let ph = (by1 - by0).max(1.0);

        let mut ops = String::from("\nq\nBT 3 Tr\n");
        for w in &layer.words {
            let trimmed = w.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            let nx = finite_clamp(w.rect_norm[0], 0.0, 1.0, 0.0);
            let ny = finite_clamp(w.rect_norm[1], 0.0, 1.0, 0.0);
            let nw = finite_clamp(w.rect_norm[2], 0.002, 1.0, 0.05);
            let nh = finite_clamp(w.rect_norm[3], 0.004, 1.0, 0.02);

            let target_w = (nw * pw).max(2.0);
            let fs = (nh * ph * 0.88).clamp(5.0, 96.0);
            let x = bx0 + nx * pw;
            let y = by1 - (ny + nh) * ph + fs * 0.14;

            // Append trailing space so consecutive OCR words extract with spaces between them!
            let token = format!("{trimmed} ");
            let (hex, measured_w) = ocr_font.encode_hex_and_measure(&token, fs);
            let tz = if measured_w > 0.5 {
                ((target_w / measured_w) * 100.0).clamp(35.0, 260.0)
            } else {
                100.0
            };
            let _ = writeln!(
                ops,
                "/MinOcrF {fs:.2} Tf {tz:.1} Tz 1 0 0 1 {x:.2} {y:.2} Tm {hex} Tj"
            );
        }
        ops.push_str("0 Tr ET\nQ\n");
        per_page_ops.push((page_id, ops.into_bytes()));
    }

    if ocr_font.used_glyphs.is_empty() {
        return Err("OCR text layer contained no encodable characters".into());
    }
    let font_id = ocr_font.write_to_doc(&mut doc);

    for (page_id, ops) in per_page_ops {
        let ocr_stream_id = doc.add_object(Stream::new(Dictionary::new(), ops));
        let mut res_dict = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|p| p.get(b"Resources").ok())
            .and_then(|r| deref(&doc, r))
            .and_then(|o| o.as_dict().ok())
            .cloned()
            .unwrap_or_default();
        let mut fonts = res_dict
            .get(b"Font")
            .ok()
            .and_then(|o| deref(&doc, o))
            .and_then(|o| o.as_dict().ok())
            .cloned()
            .unwrap_or_default();
        fonts.set("MinOcrF", Object::Reference(font_id));
        res_dict.set("Font", Object::Dictionary(fonts));

        let existing_contents = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Contents").ok().cloned());
        let mut new_contents = Vec::new();
        match existing_contents {
            Some(Object::Reference(cid)) => {
                if let Ok(Object::Array(arr)) = doc.get_object(cid) {
                    new_contents.extend(arr.clone());
                } else {
                    new_contents.push(Object::Reference(cid));
                }
            }
            Some(Object::Array(arr)) => new_contents.extend(arr),
            _ => {}
        }
        new_contents.push(Object::Reference(ocr_stream_id));

        if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(page_id) {
            pdict.set("Resources", Object::Dictionary(res_dict));
            pdict.set("Contents", Object::Array(new_contents));
        }
    }

    protect_metadata_streams_from_compression(&mut doc);
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed saving Sandwich OCR PDF: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample_pdf::generate_interactive_sample_pdf;
    use image::{Rgba, RgbaImage};

    #[test]
    fn overlay_handles_utf8_hex_nan_nfd_vietnamese_and_dashed_arrow() {
        let nfd_vn: String = "Tiếng Việt mẫu thử".nfd().collect();
        let bytes = build_single_page_overlay_pdf(
            595.28,
            841.89,
            &[
                VectorOverlayShape {
                    kind: "arrow".into(),
                    color_hex: "#Việt1".into(), // non-ASCII must not panic!
                    opacity: f64::NAN,
                    stroke_width: f64::INFINITY,
                    dashed: true,
                    points: vec![[0.1, 0.2], [0.8, 0.4]],
                    ..Default::default()
                },
                VectorOverlayShape {
                    kind: "ellipse".into(),
                    color_hex: "#22D3EE".into(),
                    opacity: 0.9,
                    stroke_width: 2.0,
                    rect: Some([0.2, 0.3, 0.25, 0.15]),
                    ..Default::default()
                },
                VectorOverlayShape {
                    kind: "measure_distance".into(),
                    color_hex: "#F59E0B".into(),
                    opacity: 1.0,
                    stroke_width: 1.8,
                    points: vec![[0.1, 0.8], [0.6, 0.8]],
                    text: "105.0 mm".into(),
                    ..Default::default()
                },
            ],
            &[VectorOverlayText {
                x_norm: 0.1,
                y_norm: 0.5,
                w_norm: 0.4,
                h_norm: 0.1,
                text: nfd_vn,
                font_size: f64::NAN,
                color_hex: "#đỏ-123".into(),
                opacity: 1.0,
                italic: true,
                underline: true,
                strike: true,
                align: "center".into(),
                bg_color_hex: Some("#F8FAFC".into()),
                border_color_hex: Some("#94A3B8".into()),
                border_width: 1.0,
                padding: 4.0,
                rotation_deg: 5.0,
                ..Default::default()
            }],
        )
        .expect("overlay must succeed without panicking");

        let doc = Document::load_mem(&bytes).unwrap();
        let p1 = *doc.get_pages().get(&1).unwrap();
        let content = String::from_utf8_lossy(&doc.get_page_content(p1).unwrap()).to_string();
        assert!(
            !content.contains("NaN"),
            "No NaN tokens allowed in PDF stream!"
        );
        assert!(
            content.contains("[6 4] 0 d"),
            "Dashed arrow must emit dash pattern!"
        );
    }

    #[test]
    fn sandwich_ocr_and_signature_white_bg_strip_work() {
        // 1. White-background removal keeps dark ink and clears white paper
        let mut sig = RgbaImage::from_pixel(16, 16, Rgba([252, 252, 252, 255]));
        sig.put_pixel(8, 8, Rgba([15, 25, 60, 255]));
        let mut raw_png = Vec::new();
        sig.write_to(&mut Cursor::new(&mut raw_png), ImageFormat::Png)
            .unwrap();
        let stripped = strip_white_background_to_png(&raw_png, 235).expect("strip bg");
        let decoded = image::load_from_memory(&stripped).unwrap().to_rgba8();
        assert_eq!(
            decoded.get_pixel(0, 0)[3],
            0,
            "White background must become alpha=0"
        );
        assert_eq!(
            decoded.get_pixel(8, 8)[3],
            255,
            "Dark signature ink must remain opaque"
        );

        // 2. Sandwich PDF invisible OCR layer (3 Tr)
        let sample = generate_interactive_sample_pdf().unwrap();
        let sandwich = embed_sandwich_ocr_text_layer(
            &sample,
            None,
            &[OcrPageLayerDto {
                page_number: 1,
                words: vec![
                    OcrWordBoxDto {
                        text: "Hợp".into(),
                        rect_norm: [0.1, 0.2, 0.08, 0.03],
                    },
                    OcrWordBoxDto {
                        text: "đồng".into(),
                        rect_norm: [0.19, 0.2, 0.09, 0.03],
                    },
                ],
            }],
        )
        .expect("embed sandwich ocr");
        let doc = Document::load_mem(&sandwich).unwrap();
        let p1 = *doc.get_pages().get(&1).unwrap();
        let content = String::from_utf8_lossy(&doc.get_page_content(p1).unwrap()).to_string();
        assert!(
            content.contains("3 Tr"),
            "Sandwich OCR must use invisible rendering mode 3 Tr"
        );
        assert!(content.contains("/MinOcrF"));
    }
}
