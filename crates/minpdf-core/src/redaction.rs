use crate::annotations::{normalize_box, visual_rect_to_pdf_rect};
use crate::crypto::{load_pdf_decrypted, reencrypt_if_needed};
use crate::security::scrub_metadata_in_doc;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactionRegionDto {
    /// 1-based page number
    pub page_number: u32,
    /// Normalized visual rect [x, y, width, height] in 0..1 (top-left origin),
    /// OR raw PDF rect [x, y, width, height] when `is_normalized == false`.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default = "default_true")]
    pub is_normalized: bool,
    #[serde(default)]
    pub fill_color_hex: Option<String>,
    #[serde(default)]
    pub overlay_text: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactionRequestDto {
    pub regions: Vec<RedactionRegionDto>,
    #[serde(default = "default_true")]
    pub scrub_metadata: bool,
    #[serde(default = "default_true")]
    pub draw_redaction_boxes: bool,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Clone, Copy)]
struct Matrix {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Matrix {
    const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    fn multiply(self, m: Self) -> Self {
        // PDF row-vector concatenation: new_point = p * m * self
        Self {
            a: m.a * self.a + m.b * self.c,
            b: m.a * self.b + m.b * self.d,
            c: m.c * self.a + m.d * self.c,
            d: m.c * self.b + m.d * self.d,
            e: m.e * self.a + m.f * self.c + self.e,
            f: m.e * self.b + m.f * self.d + self.f,
        }
    }

    fn transform_point(self, x: f64, y: f64) -> (f64, f64) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }
}

#[derive(Clone)]
struct FontMetrics {
    is_two_byte: bool,
    default_width: f64, // in 1/1000 em
    widths: HashMap<u16, f64>,
}

impl Default for FontMetrics {
    fn default() -> Self {
        Self {
            is_two_byte: false,
            default_width: 550.0,
            widths: HashMap::new(),
        }
    }
}

impl FontMetrics {
    fn glyph_width_thousandths(&self, code: u16) -> f64 {
        self.widths.get(&code).copied().unwrap_or(self.default_width)
    }
}

#[derive(Clone)]
struct GraphicsState {
    ctm: Matrix,
    font_name: Vec<u8>,
    font_size: f64,
    leading: f64,
    horiz_scale: f64,
    char_space: f64,
    word_space: f64,
    text_rise: f64,
}

impl Default for GraphicsState {
    fn default() -> Self {
        Self {
            ctm: Matrix::IDENTITY,
            font_name: Vec::new(),
            font_size: 12.0,
            leading: 0.0,
            horiz_scale: 1.0,
            char_space: 0.0,
            word_space: 0.0,
            text_rise: 0.0,
        }
    }
}

fn obj_f64(o: &Object) -> Option<f64> {
    match o {
        Object::Real(v) => Some(*v as f64),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

fn deref<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Object> {
    match obj {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    }
}

fn parse_font_metrics(doc: &Document, resources: Option<&Dictionary>) -> HashMap<Vec<u8>, FontMetrics> {
    let mut map = HashMap::new();
    let Some(res) = resources else {
        return map;
    };
    let Some(font_dict) = res
        .get(b"Font")
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_dict().ok())
    else {
        return map;
    };

    for (name, val) in font_dict.iter() {
        let Some(fdict) = deref(doc, val).and_then(|o| o.as_dict().ok()) else {
            continue;
        };
        let subtype = fdict
            .get(b"Subtype")
            .ok()
            .and_then(|o| o.as_name_str().ok())
            .unwrap_or("");
        let mut metrics = FontMetrics::default();

        if subtype == "Type0" {
            metrics.is_two_byte = true;
            metrics.default_width = 1000.0;
            if let Some(desc_arr) = fdict
                .get(b"DescendantFonts")
                .ok()
                .and_then(|o| deref(doc, o))
                .and_then(|o| o.as_array().ok())
            {
                if let Some(cid_dict) = desc_arr
                    .first()
                    .and_then(|o| deref(doc, o))
                    .and_then(|o| o.as_dict().ok())
                {
                    if let Some(dw) = cid_dict.get(b"DW").ok().and_then(obj_f64) {
                        metrics.default_width = dw;
                    }
                    if let Some(w_arr) = cid_dict
                        .get(b"W")
                        .ok()
                        .and_then(|o| deref(doc, o))
                        .and_then(|o| o.as_array().ok())
                    {
                        let mut i = 0;
                        while i + 1 < w_arr.len() {
                            let start_cid = w_arr[i].as_i64().unwrap_or(0) as u16;
                            match deref(doc, &w_arr[i + 1]) {
                                Some(Object::Array(widths)) => {
                                    for (off, wv) in widths.iter().enumerate() {
                                        if let Some(w) = obj_f64(wv) {
                                            metrics
                                                .widths
                                                .insert(start_cid.saturating_add(off as u16), w);
                                        }
                                    }
                                    i += 2;
                                }
                                Some(other) => {
                                    if i + 2 < w_arr.len() {
                                        let end_cid = other.as_i64().unwrap_or(start_cid as i64) as u16;
                                        if let Some(w) = obj_f64(&w_arr[i + 2]) {
                                            for c in start_cid..=end_cid.min(start_cid.saturating_add(4096)) {
                                                metrics.widths.insert(c, w);
                                            }
                                        }
                                        i += 3;
                                    } else {
                                        break;
                                    }
                                }
                                None => break,
                            }
                        }
                    }
                }
            }
        } else {
            let first_char = fdict
                .get(b"FirstChar")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0) as u16;
            if let Some(fd) = fdict
                .get(b"FontDescriptor")
                .ok()
                .and_then(|o| deref(doc, o))
                .and_then(|o| o.as_dict().ok())
            {
                if let Some(mw) = fd.get(b"MissingWidth").ok().and_then(obj_f64) {
                    if mw > 0.0 {
                        metrics.default_width = mw;
                    }
                }
            }
            if let Some(w_arr) = fdict
                .get(b"Widths")
                .ok()
                .and_then(|o| deref(doc, o))
                .and_then(|o| o.as_array().ok())
            {
                for (off, wv) in w_arr.iter().enumerate() {
                    if let Some(w) = obj_f64(wv) {
                        metrics
                            .widths
                            .insert(first_char.saturating_add(off as u16), w);
                    }
                }
            }
        }
        map.insert(name.clone(), metrics);
    }

    map
}

fn rects_intersect(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

fn glyph_bbox_in_page_space(
    x_text: f64,
    glyph_w: f64,
    gs: &GraphicsState,
    tm: Matrix,
) -> [f64; 4] {
    let trm = gs.ctm.multiply(tm);
    let fs = gs.font_size.abs().max(0.001);
    let y_bot = gs.text_rise - fs * 0.25;
    let y_top = gs.text_rise + fs * 0.95;
    let pts = [
        trm.transform_point(x_text, y_bot),
        trm.transform_point(x_text + glyph_w, y_bot),
        trm.transform_point(x_text, y_top),
        trm.transform_point(x_text + glyph_w, y_top),
    ];
    let min_x = pts.iter().map(|p| p.0).fold(f64::MAX, f64::min);
    let min_y = pts.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let max_x = pts.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    let max_y = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    [min_x, min_y, max_x, max_y]
}

/// Processes a PDF string operand glyph-by-glyph using real font `/Widths`/`/W` metrics,
/// replacing any glyph intersecting `targets` with a TJ numeric displacement so surviving
/// adjacent text on the same line stays perfectly aligned AND zero secret bytes remain!
fn filter_text_bytes_to_tj_array(
    bytes: &[u8],
    fmt: StringFormat,
    gs: &GraphicsState,
    tm: &mut Matrix,
    metrics: &FontMetrics,
    targets: &[[f64; 4]],
) -> (Vec<Object>, bool) {
    let mut tj_items: Vec<Object> = Vec::new();
    let mut cur_run: Vec<u8> = Vec::new();
    let mut removed_any = false;
    let mut skip_displacement_thousandths = 0.0f64;
    let mut x_cursor = 0.0f64;

    let step = if metrics.is_two_byte && bytes.len() >= 2 && bytes.len().is_multiple_of(2) {
        2usize
    } else {
        1usize
    };

    let fs_eff = if gs.font_size.abs() < 1e-6 {
        1.0
    } else {
        gs.font_size
    };

    let mut i = 0;
    while i < bytes.len() {
        let end = (i + step).min(bytes.len());
        let chunk = &bytes[i..end];
        let code = if chunk.len() == 2 {
            u16::from_be_bytes([chunk[0], chunk[1]])
        } else {
            chunk[0] as u16
        };

        let w_thousandths = metrics.glyph_width_thousandths(code);
        let word_sp = if step == 1 && chunk[0] == b' ' {
            gs.word_space
        } else {
            0.0
        };
        let adv = ((w_thousandths / 1000.0) * fs_eff + gs.char_space + word_sp) * gs.horiz_scale;
        let bbox = glyph_bbox_in_page_space(x_cursor, adv.abs().max(0.01), gs, *tm);

        let hit = targets.iter().any(|&t| rects_intersect(bbox, t));
        if hit {
            removed_any = true;
            if !cur_run.is_empty() {
                tj_items.push(Object::String(std::mem::take(&mut cur_run), fmt));
            }
            // In PDF TJ, negative numbers shift right by (-val / 1000) * fontSize * horizScale
            let tj_delta = -(adv / (fs_eff * gs.horiz_scale.max(0.01))) * 1000.0;
            skip_displacement_thousandths += tj_delta;
        } else {
            if skip_displacement_thousandths.abs() > 0.01 {
                tj_items.push(Object::Real(skip_displacement_thousandths as f32));
                skip_displacement_thousandths = 0.0;
            }
            cur_run.extend_from_slice(chunk);
        }

        x_cursor += adv;
        i = end;
    }

    if !cur_run.is_empty() {
        tj_items.push(Object::String(cur_run, fmt));
    }
    if skip_displacement_thousandths.abs() > 0.01 {
        tj_items.push(Object::Real(skip_displacement_thousandths as f32));
    }

    // Advance Tm horizontally by total string width
    *tm = tm.multiply(Matrix {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: x_cursor,
        f: 0.0,
    });

    (tj_items, removed_any)
}

/// Safely reads all page content streams separated by whitespace (preventing `ET`+`BT` token fusion).
fn get_page_content_safe(doc: &Document, page_id: ObjectId) -> Result<Vec<u8>, String> {
    let pdict = doc
        .get_object(page_id)
        .and_then(|o| o.as_dict())
        .map_err(|e| format!("Page dict error: {e}"))?;
    let Ok(contents) = pdict.get(b"Contents") else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    let mut append_stream = |sid: ObjectId| -> Result<(), String> {
        if let Ok(Object::Stream(st)) = doc.get_object(sid) {
            let decoded = st
                .decompressed_content()
                .unwrap_or_else(|_| st.content.clone());
            if !out.is_empty() {
                out.push(b'\n');
            }
            out.extend_from_slice(&decoded);
        }
        Ok(())
    };

    match contents {
        Object::Reference(id) => match doc.get_object(*id) {
            Ok(Object::Stream(_)) => append_stream(*id)?,
            Ok(Object::Array(arr)) => {
                for item in arr {
                    if let Ok(sid) = item.as_reference() {
                        append_stream(sid)?;
                    }
                }
            }
            _ => {}
        },
        Object::Array(arr) => {
            for item in arr {
                if let Ok(sid) = item.as_reference() {
                    append_stream(sid)?;
                }
            }
        }
        _ => {}
    }

    Ok(out)
}

fn resolve_page_resources(doc: &Document, page_id: ObjectId) -> Option<Dictionary> {
    let mut cur = Some(page_id);
    let mut visited = HashSet::new();
    while let Some(id) = cur {
        if !visited.insert(id) {
            break;
        }
        let Ok(d) = doc.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        if let Ok(res_obj) = d.get(b"Resources") {
            if let Some(res_dict) = deref(doc, res_obj).and_then(|o| o.as_dict().ok()) {
                return Some(res_dict.clone());
            }
        }
        cur = d.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    None
}

#[allow(clippy::type_complexity)]
fn redact_content_stream_recursive(
    doc: &mut Document,
    content_bytes: &[u8],
    resources: Option<&Dictionary>,
    targets: &[[f64; 4]],
    initial_ctm: Matrix,
    depth: usize,
) -> Result<(Vec<u8>, bool, Vec<(Vec<u8>, ObjectId)>), String> {
    if depth > 8 || content_bytes.is_empty() {
        return Ok((content_bytes.to_vec(), false, Vec::new()));
    }

    let decoded = Content::decode(content_bytes)
        .map_err(|e| format!("Failed to decode content stream: {e}"))?;
    let fonts = parse_font_metrics(doc, resources);
    let default_metrics = FontMetrics::default();

    let mut gs = GraphicsState {
        ctm: initial_ctm,
        ..Default::default()
    };
    let mut stack: Vec<GraphicsState> = Vec::new();
    let mut tm = Matrix::IDENTITY;
    let mut tlm = Matrix::IDENTITY;
    let mut new_ops: Vec<Operation> = Vec::with_capacity(decoded.operations.len());
    let mut modified = false;
    let mut cloned_xobjects: Vec<(Vec<u8>, ObjectId)> = Vec::new();

    for op in decoded.operations {
        match op.operator.as_str() {
            "q" => {
                stack.push(gs.clone());
                new_ops.push(op);
            }
            "Q" => {
                if let Some(prev) = stack.pop() {
                    gs = prev;
                }
                new_ops.push(op);
            }
            "cm" => {
                if op.operands.len() >= 6 {
                    if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                        obj_f64(&op.operands[0]),
                        obj_f64(&op.operands[1]),
                        obj_f64(&op.operands[2]),
                        obj_f64(&op.operands[3]),
                        obj_f64(&op.operands[4]),
                        obj_f64(&op.operands[5]),
                    ) {
                        gs.ctm = gs.ctm.multiply(Matrix { a, b, c, d, e, f });
                    }
                }
                new_ops.push(op);
            }
            "BT" => {
                tm = Matrix::IDENTITY;
                tlm = Matrix::IDENTITY;
                new_ops.push(op);
            }
            "ET" => {
                new_ops.push(op);
            }
            "Tf" => {
                if op.operands.len() >= 2 {
                    if let Ok(name) = op.operands[0].as_name() {
                        gs.font_name = name.to_vec();
                    }
                    if let Some(sz) = obj_f64(&op.operands[1]) {
                        gs.font_size = sz;
                    }
                }
                new_ops.push(op);
            }
            "TL" => {
                if let Some(l) = op.operands.first().and_then(obj_f64) {
                    gs.leading = l;
                }
                new_ops.push(op);
            }
            "Tz" => {
                if let Some(z) = op.operands.first().and_then(obj_f64) {
                    gs.horiz_scale = z / 100.0;
                }
                new_ops.push(op);
            }
            "Tc" => {
                if let Some(c) = op.operands.first().and_then(obj_f64) {
                    gs.char_space = c;
                }
                new_ops.push(op);
            }
            "Tw" => {
                if let Some(w) = op.operands.first().and_then(obj_f64) {
                    gs.word_space = w;
                }
                new_ops.push(op);
            }
            "Ts" => {
                if let Some(r) = op.operands.first().and_then(obj_f64) {
                    gs.text_rise = r;
                }
                new_ops.push(op);
            }
            "Tm" => {
                if op.operands.len() >= 6 {
                    if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                        obj_f64(&op.operands[0]),
                        obj_f64(&op.operands[1]),
                        obj_f64(&op.operands[2]),
                        obj_f64(&op.operands[3]),
                        obj_f64(&op.operands[4]),
                        obj_f64(&op.operands[5]),
                    ) {
                        tm = Matrix { a, b, c, d, e, f };
                        tlm = tm;
                    }
                }
                new_ops.push(op);
            }
            "Td" | "TD" => {
                if op.operands.len() >= 2 {
                    if let (Some(tx), Some(ty)) =
                        (obj_f64(&op.operands[0]), obj_f64(&op.operands[1]))
                    {
                        if op.operator == "TD" {
                            gs.leading = -ty;
                        }
                        tlm = tlm.multiply(Matrix {
                            a: 1.0,
                            b: 0.0,
                            c: 0.0,
                            d: 1.0,
                            e: tx,
                            f: ty,
                        });
                        tm = tlm;
                    }
                }
                new_ops.push(op);
            }
            "T*" => {
                tlm = tlm.multiply(Matrix {
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: 1.0,
                    e: 0.0,
                    f: -gs.leading,
                });
                tm = tlm;
                new_ops.push(op);
            }
            "Tj" | "'" | "\"" => {
                let str_idx = if op.operator == "\"" { 2 } else { 0 };
                if op.operator == "\"" && op.operands.len() >= 3 {
                    if let Some(aw) = obj_f64(&op.operands[0]) {
                        gs.word_space = aw;
                    }
                    if let Some(ac) = obj_f64(&op.operands[1]) {
                        gs.char_space = ac;
                    }
                }
                if op.operator == "'" || op.operator == "\"" {
                    tlm = tlm.multiply(Matrix {
                        a: 1.0,
                        b: 0.0,
                        c: 0.0,
                        d: 1.0,
                        e: 0.0,
                        f: -gs.leading,
                    });
                    tm = tlm;
                }

                if let Some(Object::String(bytes, fmt)) = op.operands.get(str_idx) {
                    let metrics = fonts.get(&gs.font_name).unwrap_or(&default_metrics);
                    let (tj_items, removed) =
                        filter_text_bytes_to_tj_array(bytes, *fmt, &gs, &mut tm, metrics, targets);
                    if removed {
                        modified = true;
                        if op.operator == "\"" {
                            new_ops.push(Operation::new("Tw", vec![op.operands[0].clone()]));
                            new_ops.push(Operation::new("Tc", vec![op.operands[1].clone()]));
                            new_ops.push(Operation::new("T*", vec![]));
                        } else if op.operator == "'" {
                            new_ops.push(Operation::new("T*", vec![]));
                        }
                        if !tj_items.is_empty() {
                            new_ops.push(Operation::new("TJ", vec![Object::Array(tj_items)]));
                        }
                    } else {
                        new_ops.push(op);
                    }
                } else {
                    new_ops.push(op);
                }
            }
            "TJ" => {
                if let Some(Object::Array(items)) = op.operands.first() {
                    let metrics = fonts.get(&gs.font_name).unwrap_or(&default_metrics);
                    let mut out_items = Vec::with_capacity(items.len());
                    let mut op_modified = false;
                    let fs_eff = if gs.font_size.abs() < 1e-6 {
                        1.0
                    } else {
                        gs.font_size
                    };
                    for item in items {
                        match item {
                            Object::String(bytes, fmt) => {
                                let (sub, rem) = filter_text_bytes_to_tj_array(
                                    bytes, *fmt, &gs, &mut tm, metrics, targets,
                                );
                                if rem {
                                    op_modified = true;
                                }
                                out_items.extend(sub);
                            }
                            other => {
                                if let Some(adj) = obj_f64(other) {
                                    let shift = -(adj / 1000.0) * fs_eff * gs.horiz_scale;
                                    tm = tm.multiply(Matrix {
                                        a: 1.0,
                                        b: 0.0,
                                        c: 0.0,
                                        d: 1.0,
                                        e: shift,
                                        f: 0.0,
                                    });
                                }
                                out_items.push(other.clone());
                            }
                        }
                    }
                    if op_modified {
                        modified = true;
                        if !out_items.is_empty() {
                            new_ops.push(Operation::new("TJ", vec![Object::Array(out_items)]));
                        }
                    } else {
                        new_ops.push(op);
                    }
                } else {
                    new_ops.push(op);
                }
            }
            "Do" => {
                // Recurse into Form XObjects safely using clone-on-write so shared XObjects on other pages aren't corrupted!
                if let Some(Ok(xname)) = op.operands.first().map(|o| o.as_name()) {
                    let xobj_ref_opt = resources
                        .and_then(|r| r.get(b"XObject").ok())
                        .and_then(|o| deref(doc, o))
                        .and_then(|o| o.as_dict().ok())
                        .and_then(|xd| xd.get(xname).ok())
                        .and_then(|o| o.as_reference().ok());

                    if let Some(xid) = xobj_ref_opt {
                        let form_info = doc.get_object(xid).ok().and_then(|o| o.as_stream().ok()).and_then(|st| {
                            if st.dict.get(b"Subtype").ok().and_then(|v| v.as_name_str().ok()) != Some("Form") {
                                return None;
                            }
                            let raw = st.decompressed_content().ok()?;
                            let form_res = st
                                .dict
                                .get(b"Resources")
                                .ok()
                                .and_then(|r| deref(doc, r))
                                .and_then(|r| r.as_dict().ok())
                                .cloned();
                            let form_mat = st
                                .dict
                                .get(b"Matrix")
                                .ok()
                                .and_then(|m| m.as_array().ok())
                                .and_then(|a| {
                                    if a.len() >= 6 {
                                        Some(Matrix {
                                            a: obj_f64(&a[0])?,
                                            b: obj_f64(&a[1])?,
                                            c: obj_f64(&a[2])?,
                                            d: obj_f64(&a[3])?,
                                            e: obj_f64(&a[4])?,
                                            f: obj_f64(&a[5])?,
                                        })
                                    } else {
                                        None
                                    }
                                })
                                .unwrap_or(Matrix::IDENTITY);
                            Some((raw, st.dict.clone(), form_res, form_mat))
                        });

                        if let Some((raw, mut form_dict, form_res, form_mat)) = form_info {
                            let combined_ctm = gs.ctm.multiply(form_mat);
                            if let Ok((new_raw, form_mod, nested_clones)) =
                                redact_content_stream_recursive(
                                    doc,
                                    &raw,
                                    form_res.as_ref().or(resources),
                                    targets,
                                    combined_ctm,
                                    depth + 1,
                                )
                            {
                                if form_mod {
                                    modified = true;
                                    // Clone Form XObject cleanly with updated content & stripped stale Filter/DecodeParms
                                    form_dict.remove(b"Filter");
                                    form_dict.remove(b"DecodeParms");
                                    if !nested_clones.is_empty() {
                                        let mut res_d = form_res.unwrap_or_default();
                                        let mut xdict = res_d
                                            .get(b"XObject")
                                            .ok()
                                            .and_then(|o| deref(doc, o))
                                            .and_then(|o| o.as_dict().ok())
                                            .cloned()
                                            .unwrap_or_default();
                                        for (cn, cid) in nested_clones {
                                            xdict.set(cn, Object::Reference(cid));
                                        }
                                        res_d.set("XObject", Object::Dictionary(xdict));
                                        form_dict.set("Resources", Object::Dictionary(res_d));
                                    }
                                    let new_form_id =
                                        doc.add_object(Object::Stream(Stream::new(form_dict, new_raw)));
                                    cloned_xobjects.push((xname.to_vec(), new_form_id));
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

    if !modified {
        return Ok((content_bytes.to_vec(), false, Vec::new()));
    }

    let encoded = Content {
        operations: new_ops,
    }
    .encode()
    .map_err(|e| format!("Failed to encode redacted content stream: {e}"))?;

    Ok((encoded, true, cloned_xobjects))
}

fn parse_hex_rgb(hex: &str) -> [f64; 3] {
    let clean = hex.trim().trim_start_matches('#');
    let rgb = if clean.len() == 8 {
        &clean[2..8]
    } else if clean.len() >= 6 {
        &clean[0..6]
    } else {
        "000000"
    };
    let r = u8::from_str_radix(&rgb[0..2], 16).unwrap_or(0) as f64 / 255.0;
    let g = u8::from_str_radix(&rgb[2..4], 16).unwrap_or(0) as f64 / 255.0;
    let b = u8::from_str_radix(&rgb[4..6], 16).unwrap_or(0) as f64 / 255.0;
    [r, g, b]
}

fn escape_ascii(s: &str) -> String {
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

/// Removes text operators in a single target rect (used for Edit Original Text replacement).
pub fn remove_text_in_rect_internal(
    pdf_bytes: &[u8],
    region: &RedactionRegionDto,
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    redact_pdf_internal(
        pdf_bytes,
        &RedactionRequestDto {
            regions: vec![region.clone()],
            scrub_metadata: false,
            draw_redaction_boxes: false,
            password: password.map(|s| s.to_string()),
        },
    )
}

/// Hardened single-pass True PDF Redaction:
/// 1. Decrypts encrypted PDFs cleanly before redaction (and re-encrypts at the end).
/// 2. Purges intersecting text glyphs from page content streams AND nested Form XObjects
///    (with real font `/Widths`/`/W` metrics and indirect `/Contents` array support).
/// 3. Removes intersecting `/Annots`, linked `/Popup`s, AND removes redacted widgets from `/AcroForm /Fields`.
/// 4. Draws solid redaction boxes + overlay labels AFTER text purge (so labels are never stripped!).
/// 5. Optionally scrubs metadata & prunes every orphaned object containing original sensitive text.
pub fn redact_pdf_internal(
    pdf_bytes: &[u8],
    req: &RedactionRequestDto,
) -> Result<Vec<u8>, String> {
    if req.regions.is_empty() {
        return Ok(pdf_bytes.to_vec());
    }

    let (mut doc, enc_ctx) = load_pdf_decrypted(pdf_bytes, req.password.as_deref())?;
    let pages = doc.get_pages();

    // Group target rects by page_number
    let mut by_page: HashMap<u32, Vec<&RedactionRegionDto>> = HashMap::new();
    for r in &req.regions {
        by_page.entry(r.page_number).or_default().push(r);
    }

    let mut removed_widget_ids: HashSet<ObjectId> = HashSet::new();

    for (page_num, page_regions) in by_page {
        let Some(&page_id) = pages.get(&page_num) else {
            continue;
        };

        // Resolve page box & /Rotate
        let (page_box, page_rot) = {
            let mut pb = None;
            let mut mb = None;
            let mut rot = 0i64;
            let mut cur = Some(page_id);
            let mut vis = HashSet::new();
            while let Some(cid) = cur {
                if !vis.insert(cid) {
                    break;
                }
                let Ok(pd) = doc.get_object(cid).and_then(|o| o.as_dict()) else {
                    break;
                };
                for (slot, key) in [(&mut pb, b"CropBox".as_slice()), (&mut mb, b"MediaBox".as_slice())] {
                    if slot.is_none() {
                        if let Some(arr) = pd.get(key).ok().and_then(|o| deref(&doc, o)).and_then(|o| o.as_array().ok()) {
                            if arr.len() >= 4 {
                                if let (Some(a), Some(b), Some(c), Some(d)) = (
                                    obj_f64(&arr[0]),
                                    obj_f64(&arr[1]),
                                    obj_f64(&arr[2]),
                                    obj_f64(&arr[3]),
                                ) {
                                    *slot = Some(normalize_box([a, b, c, d]));
                                }
                            }
                        }
                    }
                }
                if rot == 0 {
                    if let Some(r) = pd.get(b"Rotate").ok().and_then(|o| deref(&doc, o)).and_then(|o| o.as_i64().ok()) {
                        rot = r.rem_euclid(360);
                    }
                }
                cur = pd.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
            }
            (pb.or(mb).unwrap_or([0.0, 0.0, 595.28, 841.89]), rot)
        };

        let pdf_targets: Vec<[f64; 4]> = page_regions
            .iter()
            .map(|r| {
                if r.is_normalized {
                    visual_rect_to_pdf_rect([r.x, r.y, r.width, r.height], page_box, page_rot)
                } else {
                    normalize_box([r.x, r.y, r.x + r.width, r.y + r.height])
                }
            })
            .collect();

        // 1. Purge text operators in page content + nested Form XObjects
        let content_bytes = get_page_content_safe(&doc, page_id)?;
        let res_opt = resolve_page_resources(&doc, page_id);
        let (mut new_content, content_modified, cloned_xobjs) = redact_content_stream_recursive(
            &mut doc,
            &content_bytes,
            res_opt.as_ref(),
            &pdf_targets,
            Matrix::IDENTITY,
            0,
        )?;

        // 2. Append opaque redaction boxes & overlay labels AFTER text purge
        let mut drew_boxes = false;
        if req.draw_redaction_boxes {
            let mut box_ops = String::from("\nq\n");
            for (idx, pr) in pdf_targets.iter().enumerate() {
                let reg = page_regions[idx];
                let rgb = parse_hex_rgb(reg.fill_color_hex.as_deref().unwrap_or("#000000"));
                let (rx, ry, rw, rh) = (pr[0], pr[1], (pr[2] - pr[0]).max(1.0), (pr[3] - pr[1]).max(1.0));
                box_ops.push_str(&format!(
                    "{:.4} {:.4} {:.4} rg {:.2} {:.2} {:.2} {:.2} re f\n",
                    rgb[0], rgb[1], rgb[2], rx, ry, rw, rh
                ));
                if let Some(ref label) = reg.overlay_text {
                    if !label.trim().is_empty() {
                        let safe = escape_ascii(label.trim());
                        let fs = (rh * 0.55).clamp(7.0, 14.0);
                        box_ops.push_str(&format!(
                            "BT /MinRedFont {:.1} Tf 1 1 1 rg {:.2} {:.2} Td ({safe}) Tj ET\n",
                            fs,
                            rx + 3.0,
                            ry + (rh - fs) * 0.5 + 1.0
                        ));
                    }
                }
            }
            box_ops.push_str("Q\n");
            new_content.extend_from_slice(box_ops.as_bytes());
            drew_boxes = true;
        }

        if content_modified || drew_boxes {
            // Write a brand-new stream and assign directly to `/Contents` (fixes lopdf silent no-op on indirect arrays!)
            let new_stream_id = doc.add_object(Object::Stream(Stream::new(Dictionary::new(), new_content)));
            let mut updated_res = res_opt.unwrap_or_default();
            if !cloned_xobjs.is_empty() {
                let mut xdict = updated_res
                    .get(b"XObject")
                    .ok()
                    .and_then(|o| deref(&doc, o))
                    .and_then(|o| o.as_dict().ok())
                    .cloned()
                    .unwrap_or_default();
                for (xn, xid) in cloned_xobjs {
                    xdict.set(xn, Object::Reference(xid));
                }
                updated_res.set("XObject", Object::Dictionary(xdict));
            }
            if drew_boxes {
                let mut fdict = updated_res
                    .get(b"Font")
                    .ok()
                    .and_then(|o| deref(&doc, o))
                    .and_then(|o| o.as_dict().ok())
                    .cloned()
                    .unwrap_or_default();
                if !fdict.has(b"MinRedFont") {
                    let mut hf = Dictionary::new();
                    hf.set("Type", Object::Name(b"Font".to_vec()));
                    hf.set("Subtype", Object::Name(b"Type1".to_vec()));
                    hf.set("BaseFont", Object::Name(b"Helvetica-Bold".to_vec()));
                    let hf_id = doc.add_object(Object::Dictionary(hf));
                    fdict.set("MinRedFont", Object::Reference(hf_id));
                    updated_res.set("Font", Object::Dictionary(fdict));
                }
            }
            if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(page_id) {
                pdict.set("Contents", Object::Reference(new_stream_id));
                pdict.set("Resources", Object::Dictionary(updated_res));
            }
        }

        // 3. Remove intersecting annotations (dereferencing indirect /Rect) & linked /Popups
        let annots_opt = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Annots").ok().cloned());
        if let Some(aobj) = annots_opt {
            let arr = match aobj {
                Object::Array(a) => a,
                Object::Reference(aid) => doc
                    .get_object(aid)
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .cloned()
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            let mut hit_annot_ids: HashSet<ObjectId> = HashSet::new();
            for item in &arr {
                if let Object::Reference(aid) = item {
                    if let Ok(adict) = doc.get_object(*aid).and_then(|o| o.as_dict()) {
                        let rect_opt = adict
                            .get(b"Rect")
                            .ok()
                            .and_then(|o| deref(&doc, o))
                            .and_then(|o| o.as_array().ok())
                            .and_then(|ra| {
                                if ra.len() >= 4 {
                                    Some(normalize_box([
                                        obj_f64(&ra[0])?,
                                        obj_f64(&ra[1])?,
                                        obj_f64(&ra[2])?,
                                        obj_f64(&ra[3])?,
                                    ]))
                                } else {
                                    None
                                }
                            });
                        if let Some(ar) = rect_opt {
                            if pdf_targets.iter().any(|&t| rects_intersect(ar, t)) {
                                hit_annot_ids.insert(*aid);
                                if let Ok(Object::Reference(pid)) = adict.get(b"Popup") {
                                    hit_annot_ids.insert(*pid);
                                }
                                if adict.get(b"Subtype").ok().and_then(|o| o.as_name_str().ok())
                                    == Some("Widget")
                                {
                                    removed_widget_ids.insert(*aid);
                                }
                            }
                        }
                    }
                }
            }
            if !hit_annot_ids.is_empty() {
                let kept: Vec<Object> = arr
                    .into_iter()
                    .filter(|item| match item {
                        Object::Reference(aid) => !hit_annot_ids.contains(aid),
                        _ => true,
                    })
                    .collect();
                if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(page_id) {
                    if kept.is_empty() {
                        pdict.remove(b"Annots");
                    } else {
                        pdict.set("Annots", Object::Array(kept));
                    }
                }
            }
        }
    }

    // 4. Purge redacted Widget fields from /Catalog -> /AcroForm -> /Fields so /V values don't leak!
    if !removed_widget_ids.is_empty() {
        if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
            let acro_ref = doc
                .get_object(root_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|c| c.get(b"AcroForm").ok().cloned());
            match acro_ref {
                Some(Object::Reference(af_id)) => {
                    if let Ok(Object::Dictionary(ref mut af_dict)) = doc.get_object_mut(af_id) {
                        if let Ok(Object::Array(ref mut fields)) = af_dict.get_mut(b"Fields") {
                            fields.retain(|f| match f {
                                Object::Reference(fid) => !removed_widget_ids.contains(fid),
                                _ => true,
                            });
                        }
                    }
                }
                Some(Object::Dictionary(mut af_dict)) => {
                    if let Ok(Object::Array(ref mut fields)) = af_dict.get_mut(b"Fields") {
                        fields.retain(|f| match f {
                            Object::Reference(fid) => !removed_widget_ids.contains(fid),
                            _ => true,
                        });
                    }
                    if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(root_id) {
                        cat.set("AcroForm", Object::Dictionary(af_dict));
                    }
                }
                _ => {}
            }
        }
    }

    if req.scrub_metadata {
        scrub_metadata_in_doc(&mut doc);
    } else {
        doc.prune_objects();
    }

    doc.compress();
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to serialize redacted PDF: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{encrypt_pdf_buffer, PdfEncryptOptions, PdfPermissionsDto};
    use crate::structure::build_test_pdf;

    #[test]
    fn test_true_redaction_purges_secret_on_encrypted_pdf_and_keeps_label() {
        let plain = build_test_pdf(&["SECRET_CCCD_012345678901"]);
        let encrypted = encrypt_pdf_buffer(
            &plain,
            &PdfEncryptOptions {
                user_password: "pass".into(),
                owner_password: "pass".into(),
                permissions: PdfPermissionsDto::default(),
                current_password: None,
            },
        )
        .unwrap();

        // Text is drawn at PDF y=720 on height 842 -> visual y ≈ (842 - 734)/842 = 0.128
        let redacted = redact_pdf_internal(
            &encrypted,
            &RedactionRequestDto {
                regions: vec![RedactionRegionDto {
                    page_number: 1,
                    x: 0.05,
                    y: 0.10,
                    width: 0.60,
                    height: 0.08,
                    is_normalized: true,
                    fill_color_hex: Some("#000000".into()),
                    overlay_text: Some("[REDACTED]".into()),
                }],
                scrub_metadata: true,
                draw_redaction_boxes: true,
                password: Some("pass".into()),
            },
        )
        .unwrap();

        // Must STILL be encrypted after redaction!
        assert!(Document::load_mem(&redacted).unwrap().is_encrypted());

        // Decrypt and inspect content stream: secret text MUST be gone, label MUST remain!
        let (doc, _) = load_pdf_decrypted(&redacted, Some("pass")).unwrap();
        let p1 = *doc.get_pages().get(&1).unwrap();
        let stream_text = String::from_utf8_lossy(&get_page_content_safe(&doc, p1).unwrap()).to_string();
        assert!(!stream_text.contains("SECRET_CCCD"), "Secret text must be purged! Got: {stream_text}");
        assert!(stream_text.contains("[REDACTED]"), "Overlay label must remain! Got: {stream_text}");
    }
}
