use crate::crypto::{load_pdf_decrypted, reencrypt_if_needed};
use crate::pdf_utils::{deref, protect_metadata_streams_from_compression};
use flate2::read::ZlibDecoder;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, RgbImage};
use lopdf::{Dictionary, Document, Object, ObjectId};
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Read;

/// Maximum decompressed raw image pixel buffer (128 MiB) to defeat zlib decompression bombs.
const MAX_DECOMPRESSED_IMAGE_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy)]
struct OptimizeProfile {
    max_image_dim: Option<u32>,
    jpeg_quality: u8,
}

fn profile_for(preset: &str) -> Result<OptimizeProfile, String> {
    match preset.trim().to_ascii_lowercase().as_str() {
        "extreme" => Ok(OptimizeProfile {
            max_image_dim: Some(1000),
            jpeg_quality: 58,
        }),
        "balanced" => Ok(OptimizeProfile {
            max_image_dim: Some(1650),
            jpeg_quality: 76,
        }),
        "lossless" | "" => Ok(OptimizeProfile {
            max_image_dim: None,
            jpeg_quality: 90,
        }),
        other => Err(format!(
            "Invalid compression preset '{other}' (expected 'lossless', 'balanced', or 'extreme')"
        )),
    }
}

enum ImageJobKind {
    Jpeg {
        raw: Vec<u8>,
        allow_resize: bool,
        is_grayscale: bool,
    },
    FlateRaw {
        compressed: Vec<u8>,
        width: u32,
        height: u32,
        channels: u8,
        allow_resize: bool,
    },
    UncompressedRaw {
        pixels: Vec<u8>,
        width: u32,
        height: u32,
        channels: u8,
        allow_resize: bool,
    },
}

struct OptimizedImageResult {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
    color_space: &'static [u8],
}

fn encode_dynamic_jpeg(
    img: DynamicImage,
    max_dim: u32,
    allow_resize: bool,
    quality: u8,
    original_len: usize,
    preserve_grayscale: bool,
) -> Option<OptimizedImageResult> {
    let (w, h) = (img.width(), img.height());
    let resized = if allow_resize && (w > max_dim || h > max_dim) {
        img.resize(max_dim, max_dim, FilterType::Lanczos3)
    } else {
        img
    };

    let mut encoded = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut encoded, quality);
    let (nw, nh, color_space): (u32, u32, &'static [u8]) = if preserve_grayscale {
        let gray = resized.to_luma8();
        let (gw, gh) = (gray.width(), gray.height());
        encoder.encode_image(&gray).ok()?;
        (gw, gh, b"DeviceGray")
    } else {
        let rgb = resized.to_rgb8();
        let (rw, rh) = (rgb.width(), rgb.height());
        encoder.encode_image(&rgb).ok()?;
        (rw, rh, b"DeviceRGB")
    };

    if encoded.len() + 64 < original_len {
        Some(OptimizedImageResult {
            bytes: encoded,
            width: nw,
            height: nh,
            color_space,
        })
    } else {
        None
    }
}

fn build_raw_image(
    pixels: Vec<u8>,
    width: u32,
    height: u32,
    channels: u8,
) -> Option<(DynamicImage, bool)> {
    match channels {
        3 => Some((
            DynamicImage::ImageRgb8(RgbImage::from_raw(width, height, pixels)?),
            false,
        )),
        1 => Some((
            DynamicImage::ImageLuma8(GrayImage::from_raw(width, height, pixels)?),
            true,
        )),
        _ => None,
    }
}

fn process_image_job(job: ImageJobKind, max_dim: u32, quality: u8) -> Option<OptimizedImageResult> {
    match job {
        ImageJobKind::Jpeg {
            raw,
            allow_resize,
            is_grayscale,
        } => {
            let img = image::load_from_memory(&raw).ok()?;
            let preserve_gray = is_grayscale || matches!(img, DynamicImage::ImageLuma8(_));
            encode_dynamic_jpeg(
                img,
                max_dim,
                allow_resize,
                quality,
                raw.len(),
                preserve_gray,
            )
        }
        ImageJobKind::FlateRaw {
            compressed,
            width,
            height,
            channels,
            allow_resize,
        } => {
            let expected = (width as usize)
                .checked_mul(height as usize)?
                .checked_mul(channels as usize)?;
            if expected == 0 || expected > MAX_DECOMPRESSED_IMAGE_BYTES {
                return None;
            }
            let decoder = ZlibDecoder::new(compressed.as_slice());
            let mut bounded = decoder.take((expected + 1) as u64);
            let mut pixels = Vec::with_capacity(expected.min(4 * 1024 * 1024));
            bounded.read_to_end(&mut pixels).ok()?;
            if pixels.len() != expected {
                return None;
            }
            let (img, is_gray) = build_raw_image(pixels, width, height, channels)?;
            encode_dynamic_jpeg(
                img,
                max_dim,
                allow_resize,
                quality,
                compressed.len(),
                is_gray,
            )
        }
        ImageJobKind::UncompressedRaw {
            pixels,
            width,
            height,
            channels,
            allow_resize,
        } => {
            let expected = (width as usize)
                .checked_mul(height as usize)?
                .checked_mul(channels as usize)?;
            if expected == 0 || pixels.len() != expected || expected > MAX_DECOMPRESSED_IMAGE_BYTES
            {
                return None;
            }
            let orig_len = pixels.len();
            let (img, is_gray) = build_raw_image(pixels, width, height, channels)?;
            encode_dynamic_jpeg(img, max_dim, allow_resize, quality, orig_len, is_gray)
        }
    }
}

fn dict_name_str<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a str> {
    let val = deref(doc, dict.get(key).ok()?)?;
    match val {
        Object::Name(n) => std::str::from_utf8(n).ok(),
        Object::Array(arr) if arr.len() == 1 => deref(doc, &arr[0])?.as_name_str().ok(),
        _ => None,
    }
}

fn dict_i64(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<i64> {
    let val = deref(doc, dict.get(key).ok()?)?;
    val.as_i64().ok()
}

fn dict_bool(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<bool> {
    let val = deref(doc, dict.get(key).ok()?)?;
    val.as_bool().ok()
}

fn stream_filter_name<'a>(doc: &'a Document, dict: &'a Dictionary) -> Option<&'a str> {
    let val = deref(doc, dict.get(b"Filter").ok()?)?;
    match val {
        Object::Name(n) => std::str::from_utf8(n).ok(),
        Object::Array(arr) if arr.len() == 1 => deref(doc, &arr[0])?.as_name_str().ok(),
        _ => None,
    }
}

/// Checks if a referenced `/SMask` stream declares `/Matte` (pre-multiplied alpha edges).
fn smask_has_matte(doc: &Document, img_dict: &Dictionary) -> bool {
    let Ok(smask_obj) = img_dict.get(b"SMask") else {
        return false;
    };
    let Some(Object::Stream(sm)) = deref(doc, smask_obj) else {
        return false;
    };
    sm.dict.has(b"Matte")
}

/// Collects every `ObjectId` referenced by any `/SMask` or `/Mask` entry across the entire PDF.
/// Per ISO 32000-1 Table 145, SMask streams MUST remain `/DeviceGray` with intact alpha dimensions!
fn collect_protected_mask_ids(doc: &Document) -> HashSet<ObjectId> {
    fn walk(obj: &Object, out: &mut HashSet<ObjectId>) {
        match obj {
            Object::Dictionary(d) => {
                for key in [b"SMask".as_slice(), b"Mask".as_slice()] {
                    if let Ok(Object::Reference(id)) = d.get(key) {
                        out.insert(*id);
                    }
                }
                for (_, v) in d.iter() {
                    walk(v, out);
                }
            }
            Object::Stream(s) => {
                for key in [b"SMask".as_slice(), b"Mask".as_slice()] {
                    if let Ok(Object::Reference(id)) = s.dict.get(key) {
                        out.insert(*id);
                    }
                }
                for (_, v) in s.dict.iter() {
                    walk(v, out);
                }
            }
            Object::Array(arr) => {
                for item in arr {
                    walk(item, out);
                }
            }
            _ => {}
        }
    }

    let mut protected = HashSet::new();
    for obj in doc.objects.values() {
        walk(obj, &mut protected);
    }
    protected
}

pub fn compress_pdf_buffer(bytes: &[u8], preset: &str) -> Result<Vec<u8>, String> {
    compress_pdf_buffer_with_password(bytes, preset, None)
}

pub fn compress_pdf_buffer_with_password(
    bytes: &[u8],
    preset: &str,
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    let profile = profile_for(preset)?;
    let (mut doc, enc_ctx) = load_pdf_decrypted(bytes, password)?;

    let protected_masks = collect_protected_mask_ids(&doc);

    if let Some(max_dim) = profile.max_image_dim {
        let image_candidates: Vec<(ObjectId, ImageJobKind)> = doc
            .objects
            .iter()
            .filter_map(|(&id, obj)| {
                if protected_masks.contains(&id) {
                    return None;
                }
                let Object::Stream(stream) = obj else {
                    return None;
                };
                if dict_name_str(&doc, &stream.dict, b"Subtype") != Some("Image") {
                    return None;
                }
                if stream.content.len() <= 8_192 {
                    return None;
                }
                if dict_bool(&doc, &stream.dict, b"ImageMask") == Some(true)
                    || stream.dict.has(b"Mask")
                {
                    return None;
                }
                // Protect custom /Decode arrays & /DecodeParms (ColorTransform/Predictors)
                if stream.dict.has(b"Decode") || stream.dict.has(b"DecodeParms") {
                    return None;
                }
                // Protect premultiplied-alpha `/Matte` images from lossy JPEG halo artifacts!
                let has_smask = stream.dict.has(b"SMask");
                if has_smask && smask_has_matte(&doc, &stream.dict) {
                    return None;
                }

                // Only re-encode simple DeviceRGB / DeviceGray color spaces (including 1-element arrays)
                let cs_name = dict_name_str(&doc, &stream.dict, b"ColorSpace")?;
                let (channels, is_gray) = match cs_name {
                    "DeviceRGB" => (3u8, false),
                    "DeviceGray" => (1u8, true),
                    _ => return None,
                };

                let filter = stream_filter_name(&doc, &stream.dict);

                if filter == Some("DCTDecode") {
                    return Some((
                        id,
                        ImageJobKind::Jpeg {
                            raw: stream.content.clone(),
                            allow_resize: !has_smask,
                            is_grayscale: is_gray,
                        },
                    ));
                }

                if filter == Some("FlateDecode") {
                    if dict_i64(&doc, &stream.dict, b"BitsPerComponent") != Some(8) {
                        return None;
                    }
                    let width = u32::try_from(dict_i64(&doc, &stream.dict, b"Width")?).ok()?;
                    let height = u32::try_from(dict_i64(&doc, &stream.dict, b"Height")?).ok()?;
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

                if filter.is_none() && !stream.dict.has(b"Filter") {
                    if dict_i64(&doc, &stream.dict, b"BitsPerComponent") != Some(8) {
                        return None;
                    }
                    let width = u32::try_from(dict_i64(&doc, &stream.dict, b"Width")?).ok()?;
                    let height = u32::try_from(dict_i64(&doc, &stream.dict, b"Height")?).ok()?;
                    if width > 64 && height > 64 {
                        return Some((
                            id,
                            ImageJobKind::UncompressedRaw {
                                pixels: stream.content.clone(),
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

        let optimized: Vec<(ObjectId, OptimizedImageResult)> = image_candidates
            .into_par_iter()
            .filter_map(|(id, job)| {
                process_image_job(job, max_dim, profile.jpeg_quality).map(|res| (id, res))
            })
            .collect();

        for (id, res) in optimized {
            if let Some(Object::Stream(stream)) = doc.objects.get_mut(&id) {
                stream.dict.set("Width", Object::Integer(res.width as i64));
                stream
                    .dict
                    .set("Height", Object::Integer(res.height as i64));
                stream
                    .dict
                    .set("ColorSpace", Object::Name(res.color_space.to_vec()));
                stream.dict.set("BitsPerComponent", Object::Integer(8));
                stream
                    .dict
                    .set("Filter", Object::Name(b"DCTDecode".to_vec()));
                stream.set_content(res.bytes);
            }
        }
    }

    // Preserve PDF/A compliance: never compress /Type /Metadata XMP streams
    protect_metadata_streams_from_compression(&mut doc);

    // Deduplicate identical image XObjects (hashing all semantically critical dictionary keys)
    let mut hash_to_canonical: HashMap<[u8; 32], ObjectId> = HashMap::new();
    let mut remap: HashMap<ObjectId, ObjectId> = HashMap::new();
    let dedup_keys: [&[u8]; 20] = [
        b"Width",
        b"Height",
        b"ColorSpace",
        b"BitsPerComponent",
        b"Filter",
        b"Decode",
        b"DecodeParms",
        b"SMask",
        b"SMaskInData",
        b"Mask",
        b"ImageMask",
        b"Matte",
        b"OC",
        b"StructParent",
        b"Intent",
        b"Interpolate",
        b"Metadata",
        b"Alternates",
        b"OPI",
        b"Measure",
    ];

    for (&id, obj) in &doc.objects {
        if let Object::Stream(stream) = obj {
            let is_xobj = dict_name_str(&doc, &stream.dict, b"Subtype") == Some("Image");
            if is_xobj && stream.content.len() > 256 {
                let mut hasher = Sha256::new();
                hasher.update((stream.content.len() as u64).to_le_bytes());
                hasher.update(&stream.content);
                for key in dedup_keys {
                    hasher.update((key.len() as u32).to_le_bytes());
                    hasher.update(key);
                    match stream.dict.get(key) {
                        Ok(v) => {
                            let resolved = deref(&doc, v).unwrap_or(v);
                            let repr = format!("{resolved:?}");
                            hasher.update([1u8]);
                            hasher.update((repr.len() as u32).to_le_bytes());
                            hasher.update(repr.as_bytes());
                        }
                        Err(_) => {
                            hasher.update([0u8]);
                        }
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
    reencrypt_if_needed(&mut doc, enc_ctx.as_ref(), true)?;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::build_test_pdf;
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use lopdf::Stream;
    use std::io::Write;

    #[test]
    fn test_compress_preserves_smask_colorspace_matte_and_rejects_unknown_preset() {
        let base = build_test_pdf(&["SMask Preservation"]);
        let mut doc = Document::load_mem(&base).unwrap();

        let mut smask_pixels = vec![0u8; 100 * 100];
        for (i, b) in smask_pixels.iter_mut().enumerate() {
            *b = ((i * 73 + 17) % 251) as u8;
        }
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::none());
        enc.write_all(&smask_pixels).unwrap();
        let smask_compressed = enc.finish().unwrap();

        let mut smask_dict = Dictionary::new();
        smask_dict.set("Type", Object::Name(b"XObject".to_vec()));
        smask_dict.set("Subtype", Object::Name(b"Image".to_vec()));
        smask_dict.set("Width", Object::Integer(100));
        smask_dict.set("Height", Object::Integer(100));
        smask_dict.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
        smask_dict.set("BitsPerComponent", Object::Integer(8));
        smask_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
        smask_dict.set(
            "Matte",
            Object::Array(vec![1.0f32.into(), 1.0f32.into(), 1.0f32.into()]),
        );
        let smask_id = doc.add_object(Object::Stream(Stream::new(smask_dict, smask_compressed)));

        // Parent RGB image referencing SMask with Matte -> MUST NOT be JPEG re-encoded!
        let mut img_dict = Dictionary::new();
        img_dict.set("Type", Object::Name(b"XObject".to_vec()));
        img_dict.set("Subtype", Object::Name(b"Image".to_vec()));
        img_dict.set("Width", Object::Integer(100));
        img_dict.set("Height", Object::Integer(100));
        img_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
        img_dict.set("BitsPerComponent", Object::Integer(8));
        img_dict.set("SMask", Object::Reference(smask_id));
        let img_id = doc.add_object(Object::Stream(Stream::new(img_dict, vec![128; 30000])));

        let p1 = *doc.get_pages().get(&1).unwrap();
        let mut xobjs = Dictionary::new();
        xobjs.set("Im0", Object::Reference(img_id));
        if let Ok(Object::Dictionary(ref mut pdict)) = doc.get_object_mut(p1) {
            let mut res = Dictionary::new();
            res.set("XObject", Object::Dictionary(xobjs));
            pdict.set("Resources", Object::Dictionary(res));
        }

        let mut raw = Vec::new();
        doc.save_to(&mut raw).unwrap();

        assert!(compress_pdf_buffer(&raw, "bogus").is_err());

        let compressed = compress_pdf_buffer(&raw, "extreme").unwrap();
        let out_doc = Document::load_mem(&compressed).unwrap();
        let protected = collect_protected_mask_ids(&out_doc);
        assert_eq!(protected.len(), 1);
        let &sm_id = protected.iter().next().unwrap();
        let sm_stream = out_doc.get_object(sm_id).unwrap().as_stream().unwrap();
        assert_eq!(
            sm_stream
                .dict
                .get(b"ColorSpace")
                .unwrap()
                .as_name_str()
                .unwrap(),
            "DeviceGray"
        );
    }
}
