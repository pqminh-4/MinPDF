use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as FmtWrite;
use std::io::Write;
use ttf_parser::Face;

/// Embedded Vietnamese-capable TrueType fonts reused from repo `public/fonts/`.
pub const FONT_SANS_REGULAR: &[u8] = include_bytes!("../../../public/fonts/sans-regular.ttf");
pub const FONT_SANS_BOLD: &[u8] = include_bytes!("../../../public/fonts/sans-bold.ttf");
pub const FONT_MONO_REGULAR: &[u8] = include_bytes!("../../../public/fonts/mono-regular.ttf");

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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorOverlayShape {
    /// highlight | underline | strikeout | ink | rect | arrow | note | stamp
    pub kind: String,
    pub color_hex: String,
    pub opacity: f64,
    pub stroke_width: f64,
    pub dashed: bool,
    pub rect: Option<[f64; 4]>,
    pub quad_rects: Vec<[f64; 4]>,
    pub points: Vec<[f64; 2]>,
    pub text: String,
}

/// Pure-Rust TrueType Type0 `/Identity-H` CIDFont embedder with exact `/W` widths & `/ToUnicode` CMap.
/// Renders 100% crisp Vietnamese Unicode text in Google PDFium, Acrobat, Chrome, and Edge!
pub struct EmbeddedUnicodeFont {
    pub bytes: &'static [u8],
    pub postscript_name: String,
    pub units_per_em: f64,
    /// Maps Glyph ID -> (advance_width_in_1000_units, original_unicode_char)
    pub used_glyphs: BTreeMap<u16, (i64, char)>,
}

impl EmbeddedUnicodeFont {
    pub fn new(bytes: &'static [u8], name: &str) -> Self {
        let upm = Face::parse(bytes, 0)
            .map(|f| f.units_per_em() as f64)
            .unwrap_or(2048.0);
        Self {
            bytes,
            postscript_name: name.to_string(),
            units_per_em: upm,
            used_glyphs: BTreeMap::new(),
        }
    }

    /// Encodes a UTF-8 string into big-endian 16-bit GlyphID hex `<GGGG...>` and tracks used glyphs.
    pub fn encode_hex_and_measure(&mut self, text: &str, font_size: f64) -> (String, f64) {
        let Ok(face) = Face::parse(self.bytes, 0) else {
            return ("<>".to_string(), 0.0);
        };
        let scale = 1000.0 / self.units_per_em;
        let mut hex = String::with_capacity(text.len() * 4 + 2);
        hex.push('<');
        let mut total_1000 = 0.0;
        for ch in text.chars() {
            let gid = face.glyph_index(ch).map(|g| g.0).unwrap_or(0);
            let adv = face
                .glyph_hor_advance(ttf_parser::GlyphId(gid))
                .map(|a| (a as f64 * scale).round() as i64)
                .unwrap_or(500);
            self.used_glyphs.entry(gid).or_insert((adv, ch));
            let _ = write!(hex, "{:04X}", gid);
            total_1000 += adv as f64;
        }
        hex.push('>');
        (hex, total_1000 * font_size / 1000.0)
    }

    /// Writes the Type0 Font, CIDFontType2, FontDescriptor, zlib-compressed TTF stream, and ToUnicode CMap into `doc`.
    pub fn write_to_doc(&self, doc: &mut Document) -> ObjectId {
        // 1. Compress TTF stream
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        let _ = enc.write_all(self.bytes);
        let compressed = enc.finish().unwrap_or_else(|_| self.bytes.to_vec());

        let mut ff_dict = Dictionary::new();
        ff_dict.set("Length1", Object::Integer(self.bytes.len() as i64));
        ff_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
        let font_file_id = doc.add_object(Stream::new(ff_dict, compressed));

        // 2. FontDescriptor
        let mut desc = Dictionary::new();
        desc.set("Type", Object::Name(b"FontDescriptor".to_vec()));
        desc.set("FontName", Object::Name(self.postscript_name.as_bytes().to_vec()));
        desc.set("Flags", Object::Integer(32));
        desc.set(
            "FontBBox",
            Object::Array(vec![
                Object::Integer(-500),
                Object::Integer(-300),
                Object::Integer(1400),
                Object::Integer(1100),
            ]),
        );
        desc.set("ItalicAngle", Object::Integer(0));
        desc.set("Ascent", Object::Integer(920));
        desc.set("Descent", Object::Integer(-240));
        desc.set("CapHeight", Object::Integer(720));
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
        sys.set("Registry", Object::String(b"Adobe".to_vec(), StringFormat::Literal));
        sys.set("Ordering", Object::String(b"Identity".to_vec(), StringFormat::Literal));
        sys.set("Supplement", Object::Integer(0));

        // 5. CIDFontType2
        let mut cid = Dictionary::new();
        cid.set("Type", Object::Name(b"Font".to_vec()));
        cid.set("Subtype", Object::Name(b"CIDFontType2".to_vec()));
        cid.set("BaseFont", Object::Name(self.postscript_name.as_bytes().to_vec()));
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
        type0.set("BaseFont", Object::Name(self.postscript_name.as_bytes().to_vec()));
        type0.set("Encoding", Object::Name(b"Identity-H".to_vec()));
        type0.set("DescendantFonts", Object::Array(vec![Object::Reference(cid_id)]));
        type0.set("ToUnicode", Object::Reference(tounicode_id));
        doc.add_object(type0)
    }
}

pub fn parse_hex_rgb(hex: &str) -> (f64, f64, f64) {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        ) {
            return (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
        }
    }
    (0.22, 0.74, 0.97)
}

/// Generates a single-page transparent vector PDF buffer containing all overlays for one page,
/// ready to be stamped losslessly as a Form XObject by `structure::apply_document_edits`.
pub fn build_single_page_overlay_pdf(
    width_pt: f64,
    height_pt: f64,
    shapes: &[VectorOverlayShape],
    texts: &[VectorOverlayText],
) -> Result<Vec<u8>, String> {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();

    let mut f_reg = EmbeddedUnicodeFont::new(FONT_SANS_REGULAR, "MinPDFSans-Regular");
    let mut f_bold = EmbeddedUnicodeFont::new(FONT_SANS_BOLD, "MinPDFSans-Bold");
    let mut f_mono = EmbeddedUnicodeFont::new(FONT_MONO_REGULAR, "MinPDFMono-Regular");

    let mut ops = String::new();
    let mut ext_gstates = Dictionary::new();
    let mut gs_idx = 0usize;

    let mut push_gs = |doc: &mut Document, alpha: f64, multiply: bool| -> String {
        gs_idx += 1;
        let name = format!("GS{gs_idx}");
        let mut gs = Dictionary::new();
        gs.set("Type", Object::Name(b"ExtGState".to_vec()));
        gs.set("ca", Object::Real(alpha.clamp(0.05, 1.0) as f32));
        gs.set("CA", Object::Real(alpha.clamp(0.05, 1.0) as f32));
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
            shape.opacity.min(0.42)
        } else {
            shape.opacity.clamp(0.1, 1.0)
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
                    let x = q[0] * width_pt;
                    let y = height_pt - (q[1] + q[3]) * height_pt;
                    let rw = q[2] * width_pt;
                    let rh = q[3] * height_pt;
                    let _ = writeln!(ops, "{x:.2} {y:.2} {rw:.2} {rh:.2} re f");
                }
            }
            "underline" | "strikeout" => {
                let _ = writeln!(
                    ops,
                    "{r:.4} {g:.4} {b:.4} RG {:.2} w 1 J",
                    shape.stroke_width.clamp(1.0, 6.0)
                );
                let rects: Vec<[f64; 4]> = if !shape.quad_rects.is_empty() {
                    shape.quad_rects.clone()
                } else {
                    shape.rect.into_iter().collect()
                };
                for q in rects {
                    let x1 = q[0] * width_pt;
                    let x2 = (q[0] + q[2]) * width_pt;
                    let line_y = if kind == "underline" {
                        height_pt - (q[1] + q[3]) * height_pt + 1.0
                    } else {
                        height_pt - (q[1] + q[3] * 0.5) * height_pt
                    };
                    let _ = writeln!(ops, "{x1:.2} {line_y:.2} m {x2:.2} {line_y:.2} l S");
                }
            }
            "ink" => {
                if shape.points.len() >= 2 {
                    let _ = writeln!(
                        ops,
                        "{r:.4} {g:.4} {b:.4} RG {:.2} w 1 J 1 j",
                        shape.stroke_width.clamp(0.8, 18.0)
                    );
                    if shape.dashed {
                        ops.push_str("[6 4] 0 d\n");
                    }
                    let p0 = shape.points[0];
                    let _ = writeln!(
                        ops,
                        "{:.2} {:.2} m",
                        p0[0] * width_pt,
                        height_pt - p0[1] * height_pt
                    );
                    for pt in &shape.points[1..] {
                        let _ = writeln!(
                            ops,
                            "{:.2} {:.2} l",
                            pt[0] * width_pt,
                            height_pt - pt[1] * height_pt
                        );
                    }
                    ops.push_str("S\n");
                }
            }
            "rect" => {
                if let Some(q) = shape.rect {
                    let _ = writeln!(
                        ops,
                        "{r:.4} {g:.4} {b:.4} RG {:.2} w 1 j",
                        shape.stroke_width.clamp(1.0, 14.0)
                    );
                    if shape.dashed {
                        ops.push_str("[6 4] 0 d\n");
                    }
                    let x = q[0] * width_pt;
                    let y = height_pt - (q[1] + q[3]) * height_pt;
                    let rw = q[2] * width_pt;
                    let rh = q[3] * height_pt;
                    let _ = writeln!(ops, "{x:.2} {y:.2} {rw:.2} {rh:.2} re S");
                }
            }
            "arrow" => {
                if shape.points.len() >= 2 {
                    let p0 = shape.points[0];
                    let p1 = shape.points[shape.points.len() - 1];
                    let x1 = p0[0] * width_pt;
                    let y1 = height_pt - p0[1] * height_pt;
                    let x2 = p1[0] * width_pt;
                    let y2 = height_pt - p1[1] * height_pt;
                    let _ = writeln!(
                        ops,
                        "{r:.4} {g:.4} {b:.4} RG {:.2} w 1 J 1 j",
                        shape.stroke_width.clamp(1.0, 12.0)
                    );
                    let _ = writeln!(ops, "{x1:.2} {y1:.2} m {x2:.2} {y2:.2} l S");
                    let ang = (y2 - y1).atan2(x2 - x1);
                    let head = 10.0 + shape.stroke_width;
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
            "note" | "stamp" => {
                if let Some(q) = shape.rect {
                    let x = q[0] * width_pt;
                    let y = height_pt - (q[1] + q[3]) * height_pt;
                    let rw = q[2] * width_pt;
                    let rh = q[3] * height_pt;
                    if kind == "note" {
                        let _ = writeln!(ops, "0.99 0.90 0.54 rg 0.85 0.65 0.13 RG 1.2 w");
                        let _ = writeln!(ops, "{x:.2} {y:.2} {rw:.2} {rh:.2} re B");
                        let (hex, _) = f_reg.encode_hex_and_measure(&shape.text, 10.5);
                        let _ = writeln!(
                            ops,
                            "BT /F1 10.5 Tf 0.12 0.12 0.14 rg {:.2} {:.2} Td {hex} Tj ET",
                            x + 8.0,
                            y + rh - 18.0
                        );
                    } else {
                        let _ = writeln!(ops, "{r:.4} {g:.4} {b:.4} RG 2.0 w");
                        let _ = writeln!(ops, "{x:.2} {y:.2} {rw:.2} {rh:.2} re S");
                        let (hex, _) = f_bold.encode_hex_and_measure(&shape.text, 11.5);
                        let _ = writeln!(
                            ops,
                            "BT /F2 11.5 Tf {r:.4} {g:.4} {b:.4} rg {:.2} {:.2} Td {hex} Tj ET",
                            x + 10.0,
                            y + rh * 0.35
                        );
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
        let size = txt.font_size.clamp(7.0, 72.0);
        let x = txt.x_norm * width_pt;
        let top_y = height_pt - txt.y_norm * height_pt - size;
        let font_tag = if txt.mono {
            "/F3"
        } else if txt.bold {
            "/F2"
        } else {
            "/F1"
        };

        let _ = writeln!(ops, "q /{gs} gs");
        for (line_idx, line) in txt.text.lines().enumerate() {
            let (hex, _) = if txt.mono {
                f_mono.encode_hex_and_measure(line, size)
            } else if txt.bold {
                f_bold.encode_hex_and_measure(line, size)
            } else {
                f_reg.encode_hex_and_measure(line, size)
            };
            let ly = top_y - (line_idx as f64) * (size * 1.32);
            let _ = writeln!(
                ops,
                "BT {font_tag} {size:.2} Tf {r:.4} {g:.4} {b:.4} rg {x:.2} {ly:.2} Td {hex} Tj ET"
            );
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

    let mut resources = Dictionary::new();
    if !fonts.is_empty() {
        resources.set("Font", Object::Dictionary(fonts));
    }
    if !ext_gstates.is_empty() {
        resources.set("ExtGState", Object::Dictionary(ext_gstates));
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

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed saving vector overlay PDF: {e}"))?;
    Ok(out)
}
