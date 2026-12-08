use crate::pdf::{extract_header_params, extract_raw_body};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, RgbImage};
use lopdf::{Document, Object, ObjectId};
use rayon::prelude::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use tauri::ipc::{Request, Response};

#[derive(Clone, Copy)]
struct OptimizeProfile {
    max_image_dim: Option<u32>,
    jpeg_quality: u8,
}

fn profile_for(preset: &str) -> OptimizeProfile {
    match preset {
        "extreme" => OptimizeProfile {
            max_image_dim: Some(1000),
            jpeg_quality: 58,
        },
        "balanced" => OptimizeProfile {
            max_image_dim: Some(1650),
            jpeg_quality: 76,
        },
        _ => OptimizeProfile {
            max_image_dim: None,
            jpeg_quality: 90,
        },
    }
}

enum ImageJobKind {
    Jpeg { raw: Vec<u8>, allow_resize: bool },
    FlateRaw {
        compressed: Vec<u8>,
        width: u32,
        height: u32,
        channels: u8, // 1 = DeviceGray, 3 = DeviceRGB
        allow_resize: bool,
    },
}

fn encode_dynamic_jpeg(
    img: DynamicImage,
    max_dim: u32,
    allow_resize: bool,
    quality: u8,
    original_len: usize,
) -> Option<(Vec<u8>, u32, u32)> {
    let (w, h) = (img.width(), img.height());
    let resized = if allow_resize && (w > max_dim || h > max_dim) {
        img.resize(max_dim, max_dim, FilterType::Lanczos3)
    } else {
        img
    };
    let rgb = resized.to_rgb8();
    let (nw, nh) = (rgb.width(), rgb.height());
    let mut encoded = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut encoded, quality);
    encoder.encode_image(&rgb).ok()?;
    if encoded.len() + 64 < original_len {
        Some((encoded, nw, nh))
    } else {
        None
    }
}

fn process_image_job(job: ImageJobKind, max_dim: u32, quality: u8) -> Option<(Vec<u8>, u32, u32)> {
    match job {
        ImageJobKind::Jpeg { raw, allow_resize } => {
            let img = image::load_from_memory(&raw).ok()?;
            encode_dynamic_jpeg(img, max_dim, allow_resize, quality, raw.len())
        }
        ImageJobKind::FlateRaw {
            compressed,
            width,
            height,
            channels,
            allow_resize,
        } => {
            let mut decoder = ZlibDecoder::new(compressed.as_slice());
            let mut pixels = Vec::new();
            decoder.read_to_end(&mut pixels).ok()?;
            let expected = (width as usize)
                .checked_mul(height as usize)?
                .checked_mul(channels as usize)?;
            if pixels.len() != expected {
                return None;
            }
            let img = match channels {
                3 => DynamicImage::ImageRgb8(RgbImage::from_raw(width, height, pixels)?),
                1 => DynamicImage::ImageLuma8(GrayImage::from_raw(width, height, pixels)?),
                _ => return None,
            };
            encode_dynamic_jpeg(img, max_dim, allow_resize, quality, compressed.len())
        }
    }
}

fn stream_filter_name(dict: &lopdf::Dictionary) -> Option<&str> {
    match dict.get(b"Filter").ok()? {
        Object::Name(n) => std::str::from_utf8(n).ok(),
        Object::Array(arr) if arr.len() == 1 => arr[0].as_name_str().ok(),
        _ => None,
    }
}

pub fn compress_pdf_buffer(bytes: &[u8], preset: &str) -> Result<Vec<u8>, String> {
    let profile = profile_for(preset);
    let mut doc = Document::load_mem(bytes).map_err(|e| format!("Failed to load PDF: {e}"))?;

    // 1. Optimize JPEG & large FlateDecode RGB/Gray image XObjects in parallel
    if let Some(max_dim) = profile.max_image_dim {
        let image_candidates: Vec<(ObjectId, ImageJobKind)> = doc
            .objects
            .iter()
            .filter_map(|(&id, obj)| {
                let Object::Stream(stream) = obj else {
                    return None;
                };
                let is_image = stream
                    .dict
                    .get(b"Subtype")
                    .ok()
                    .and_then(|v| v.as_name_str().ok())
                    == Some("Image");
                if !is_image || stream.content.len() <= 8_192 {
                    return None;
                }
                // Never corrupt stencil masks or explicitly masked images
                if stream.dict.get(b"ImageMask").ok().and_then(|v| v.as_bool().ok()) == Some(true)
                    || stream.dict.has(b"Mask")
                {
                    return None;
                }
                // Preserve exact pixel dimensions if an alpha SMask is attached
                let has_smask = stream.dict.has(b"SMask");
                let filter = stream_filter_name(&stream.dict);

                if filter == Some("DCTDecode") {
                    // Skip CMYK JPEGs with custom Decode arrays unless standard decode applies cleanly
                    let is_cmyk = stream
                        .dict
                        .get(b"ColorSpace")
                        .ok()
                        .and_then(|v| v.as_name_str().ok())
                        == Some("DeviceCMYK");
                    if is_cmyk && stream.dict.has(b"Decode") {
                        return None;
                    }
                    return Some((
                        id,
                        ImageJobKind::Jpeg {
                            raw: stream.content.clone(),
                            allow_resize: !has_smask,
                        },
                    ));
                }

                if filter == Some("FlateDecode") && !stream.dict.has(b"DecodeParms") && !stream.dict.has(b"Decode") {
                    let bpc = stream
                        .dict
                        .get(b"BitsPerComponent")
                        .ok()
                        .and_then(|v| v.as_i64().ok());
                    if bpc != Some(8) {
                        return None;
                    }
                    let cs = stream
                        .dict
                        .get(b"ColorSpace")
                        .ok()
                        .and_then(|v| v.as_name_str().ok());
                    let channels = match cs {
                        Some("DeviceRGB") => 3u8,
                        Some("DeviceGray") => 1u8,
                        _ => return None,
                    };
                    let width = stream.dict.get(b"Width").ok().and_then(|v| v.as_i64().ok())? as u32;
                    let height = stream.dict.get(b"Height").ok().and_then(|v| v.as_i64().ok())? as u32;
                    if width > 64 && height > 64 {
                        return Some((
                            id,
                            ImageJobKind::FlateRaw {
                                compressed: stream.content.clone(),
                                width,
                                height,
                                channels,
                                allow_resize: !has_smask,
                            },
                        ));
                    }
                }
                None
            })
            .collect();

        let optimized: Vec<(ObjectId, Vec<u8>, u32, u32)> = image_candidates
            .into_par_iter()
            .filter_map(|(id, job)| {
                process_image_job(job, max_dim, profile.jpeg_quality)
                    .map(|(new_bytes, w, h)| (id, new_bytes, w, h))
            })
            .collect();

        for (id, new_bytes, w, h) in optimized {
            if let Some(Object::Stream(stream)) = doc.objects.get_mut(&id) {
                stream.dict.set("Width", Object::Integer(w as i64));
                stream.dict.set("Height", Object::Integer(h as i64));
                stream.dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
                stream.dict.set("BitsPerComponent", Object::Integer(8));
                stream.dict.set("Filter", Object::Name(b"DCTDecode".to_vec()));
                stream.dict.remove(b"Decode");
                stream.dict.remove(b"DecodeParms");
                stream.set_content(new_bytes);
            }
        }
    }

    // 2. Recompress general uncompressed streams with maximum zlib compression
    let stream_ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    for id in stream_ids {
        if let Some(Object::Stream(stream)) = doc.objects.get_mut(&id) {
            if !stream.dict.has(b"Filter") && stream.content.len() > 128 {
                let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
                if encoder.write_all(&stream.content).is_ok() {
                    if let Ok(compressed) = encoder.finish() {
                        if compressed.len() + 16 < stream.content.len() {
                            stream.dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
                            stream.set_content(compressed);
                        }
                    }
                }
            }
        }
    }

    // 3. Deduplicate identical Image XObject streams using content + critical metadata signature
    let mut hash_to_canonical: HashMap<[u8; 32], ObjectId> = HashMap::new();
    let mut remap: HashMap<ObjectId, ObjectId> = HashMap::new();
    for (&id, obj) in &doc.objects {
        if let Object::Stream(stream) = obj {
            let is_xobj = stream
                .dict
                .get(b"Subtype")
                .ok()
                .and_then(|v| v.as_name_str().ok())
                == Some("Image");
            if is_xobj && stream.content.len() > 256 {
                let mut hasher = Sha256::new();
                hasher.update(&stream.content);
                for key in [
                    b"Width".as_slice(),
                    b"Height".as_slice(),
                    b"ColorSpace".as_slice(),
                    b"BitsPerComponent".as_slice(),
                    b"Filter".as_slice(),
                    b"Decode".as_slice(),
                    b"SMask".as_slice(),
                    b"Mask".as_slice(),
                ] {
                    hasher.update(key);
                    if let Ok(v) = stream.dict.get(key) {
                        hasher.update(format!("{v:?}").as_bytes());
                    }
                }
                let digest: [u8; 32] = hasher.finalize().into();
                if let Some(&existing_id) = hash_to_canonical.get(&digest) {
                    remap.insert(id, existing_id);
                } else {
                    hash_to_canonical.insert(digest, id);
                }
            }
        }
    }

    if !remap.is_empty() {
        for obj in doc.objects.values_mut() {
            remap_references(obj, &remap);
        }
    }

    doc.prune_objects();
    doc.compress();

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to serialize compressed PDF: {e}"))?;
    Ok(out)
}

fn remap_references(obj: &mut Object, remap: &HashMap<ObjectId, ObjectId>) {
    match obj {
        Object::Reference(id) => {
            if let Some(&target) = remap.get(id) {
                *id = target;
            }
        }
        Object::Array(arr) => {
            for item in arr {
                remap_references(item, remap);
            }
        }
        Object::Dictionary(dict) => {
            for (_, val) in dict.iter_mut() {
                remap_references(val, remap);
            }
        }
        Object::Stream(stream) => {
            for (_, val) in stream.dict.iter_mut() {
                remap_references(val, remap);
            }
        }
        _ => {}
    }
}

#[derive(Deserialize)]
struct CompressParams {
    preset: String,
}

#[tauri::command]
pub fn compress_pdf_native(request: Request<'_>) -> Result<Response, String> {
    let params: CompressParams = extract_header_params(&request)?;
    let bytes = extract_raw_body(&request)?;
    let out = compress_pdf_buffer(bytes, &params.preset)?;
    Ok(Response::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::structure_commands::build_test_pdf;

    #[test]
    fn test_compress_reduces_repetitive_stream_and_stays_valid() {
        let repeated = "MinPDF Obsidian Glass Specular Test Content ".repeat(200);
        let pdf = build_test_pdf(&[&repeated]);
        let compressed = compress_pdf_buffer(&pdf, "lossless").expect("compression succeeded");
        assert!(compressed.len() < pdf.len());
        let parsed = Document::load_mem(&compressed).expect("compressed PDF must remain valid");
        assert_eq!(parsed.get_pages().len(), 1);
    }
}
