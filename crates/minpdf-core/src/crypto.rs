use crate::pdf_utils::{deref, protect_metadata_streams_from_compression};
use aes::cipher::{
    block_padding::{NoPadding, Pkcs7},
    BlockDecrypt, BlockDecryptMut, BlockEncrypt, BlockEncryptMut, KeyInit, KeyIvInit,
};
use aes::{Aes128, Aes256};
use lopdf::{Dictionary, Document, Object, ObjectId, ObjectStream, Stream, StringFormat};
use md5::Md5;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha384, Sha512};
use unicode_normalization::UnicodeNormalization;

type Aes128CbcEnc = cbc::Encryptor<Aes128>;
type Aes128CbcDec = cbc::Decryptor<Aes128>;
type Aes256CbcEnc = cbc::Encryptor<Aes256>;
type Aes256CbcDec = cbc::Decryptor<Aes256>;

const PADDING_STRING: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPermissionsDto {
    #[serde(default = "default_true")]
    pub print: bool,
    #[serde(default = "default_true")]
    pub high_res_print: bool,
    #[serde(default = "default_true")]
    pub modify: bool,
    #[serde(default = "default_true")]
    pub copy: bool,
    #[serde(default = "default_true")]
    pub annotate: bool,
    #[serde(default = "default_true")]
    pub fill_forms: bool,
    #[serde(default = "default_true")]
    pub extract_accessibility: bool,
    #[serde(default = "default_true")]
    pub assemble: bool,
}

fn default_true() -> bool {
    true
}

impl Default for PdfPermissionsDto {
    fn default() -> Self {
        Self {
            print: true,
            high_res_print: true,
            modify: true,
            copy: true,
            annotate: true,
            fill_forms: true,
            extract_accessibility: true,
            assemble: true,
        }
    }
}

impl PdfPermissionsDto {
    pub fn to_pdf_p_flags(&self) -> i32 {
        // ISO 32000-1 Table 22: bits 1-2 = 0, bits 7-8 = 1, bits 13-32 = 1 -> 0xFFFFF0C0 = -3904
        let mut p: u32 = 0xFFFF_F0C0;
        if self.print {
            p |= 1 << 2; // bit 3
        }
        if self.modify {
            p |= 1 << 3; // bit 4
        }
        if self.copy {
            p |= 1 << 4; // bit 5
        }
        if self.annotate {
            p |= 1 << 5; // bit 6
        }
        if self.fill_forms {
            p |= 1 << 8; // bit 9
        }
        if self.extract_accessibility {
            p |= 1 << 9; // bit 10
        }
        if self.assemble {
            p |= 1 << 10; // bit 11
        }
        if self.high_res_print {
            p |= 1 << 11; // bit 12
        }
        p as i32
    }

    pub fn from_pdf_p_flags(p: i32) -> Self {
        let u = p as u32;
        Self {
            print: (u & (1 << 2)) != 0,
            modify: (u & (1 << 3)) != 0,
            copy: (u & (1 << 4)) != 0,
            annotate: (u & (1 << 5)) != 0,
            fill_forms: (u & (1 << 8)) != 0,
            extract_accessibility: (u & (1 << 9)) != 0,
            assemble: (u & (1 << 10)) != 0,
            high_res_print: (u & (1 << 11)) != 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfEncryptOptions {
    #[serde(default)]
    pub user_password: String,
    #[serde(default)]
    pub owner_password: String,
    #[serde(default)]
    pub permissions: PdfPermissionsDto,
    /// If source PDF is already encrypted, provide current password to decrypt before re-encrypting.
    #[serde(default)]
    pub current_password: Option<String>,
    /// Whether to encrypt `/Type /Metadata` streams (defaults to true per ISO 32000-2).
    #[serde(default = "default_true")]
    pub encrypt_metadata: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CipherKind {
    Identity,
    Rc4,
    Aes128,
    Aes256,
}

#[derive(Debug, Clone)]
pub struct EncryptionContext {
    pub was_encrypted: bool,
    pub password_used: String,
    pub permissions: PdfPermissionsDto,
    pub encrypt_metadata: bool,
    file_key: Vec<u8>,
    str_cipher: CipherKind,
    stm_cipher: CipherKind,
    original_encrypt_dict: Dictionary,
    original_id: Option<Object>,
    original_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfEncryptionInfo {
    pub is_encrypted: bool,
    pub version: i64,
    pub revision: i64,
    pub key_bits: i64,
    pub permissions: PdfPermissionsDto,
}

// =========================================================================
// ISO 32000-2 Algorithm 2.B — Hardened Password Hash for R=6 (AES-256)
// =========================================================================

fn compute_hash_2b(password: &[u8], salt: &[u8], udata: &[u8]) -> [u8; 32] {
    let pwd = &password[..password.len().min(127)];
    let mut k = {
        let mut h = Sha256::new();
        h.update(pwd);
        h.update(salt);
        h.update(udata);
        h.finalize().to_vec()
    };

    let mut round: usize = 0;
    loop {
        let unit_len = pwd.len() + k.len() + udata.len();
        let mut k1 = Vec::with_capacity(unit_len * 64);
        for _ in 0..64 {
            k1.extend_from_slice(pwd);
            k1.extend_from_slice(&k);
            k1.extend_from_slice(udata);
        }

        // AES-128-CBC with zero padding (k1.len() is a multiple of 64, hence multiple of 16)
        let key: [u8; 16] = k[0..16].try_into().unwrap();
        let iv: [u8; 16] = k[16..32].try_into().unwrap();
        let mut e = k1;
        let e_len = e.len();
        let enc = Aes128CbcEnc::new(&key.into(), &iv.into());
        let ct_len = enc
            .encrypt_padded_mut::<NoPadding>(&mut e, e_len)
            .expect("k1 length is always multiple of 16")
            .len();
        e.truncate(ct_len);

        // big_endian_uint(e[0..16]) mod 3 == sum(e[0..16]) mod 3 since 256 ≡ 1 (mod 3)
        let sum_mod_3: u32 = e[0..16].iter().map(|&b| b as u32).sum::<u32>() % 3;
        k = match sum_mod_3 {
            0 => Sha256::digest(&e).to_vec(),
            1 => Sha384::digest(&e).to_vec(),
            _ => Sha512::digest(&e).to_vec(),
        };

        round += 1;
        let last_byte = *e.last().unwrap_or(&0) as usize;
        if round >= 64 && last_byte <= round - 32 {
            break;
        }
    }

    let mut out = [0u8; 32];
    out.copy_from_slice(&k[0..32]);
    out
}

fn aes256_cbc_encrypt_nopad(key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Result<Vec<u8>, String> {
    if !data.len().is_multiple_of(16) {
        return Err("AES-256-CBC no-pad input must be multiple of 16 bytes".into());
    }
    let mut buf = data.to_vec();
    let enc = Aes256CbcEnc::new(key.into(), iv.into());
    let len = enc
        .encrypt_padded_mut::<NoPadding>(&mut buf, data.len())
        .map_err(|e| format!("AES-256-CBC encrypt error: {e:?}"))?
        .len();
    buf.truncate(len);
    Ok(buf)
}

fn aes256_cbc_decrypt_nopad(key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Result<Vec<u8>, String> {
    if !data.len().is_multiple_of(16) {
        return Err("AES-256-CBC no-pad ciphertext must be multiple of 16 bytes".into());
    }
    let mut buf = data.to_vec();
    let dec = Aes256CbcDec::new(key.into(), iv.into());
    let pt = dec
        .decrypt_padded_mut::<NoPadding>(&mut buf)
        .map_err(|e| format!("AES-256-CBC decrypt error: {e:?}"))?;
    Ok(pt.to_vec())
}

fn aes256_cbc_encrypt_pkcs7(key: &[u8; 32], plaintext: &[u8]) -> Vec<u8> {
    let mut iv = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut iv);
    let mut buf = vec![0u8; plaintext.len() + 16];
    buf[..plaintext.len()].copy_from_slice(plaintext);
    let enc = Aes256CbcEnc::new(key.into(), &iv.into());
    let ct_len = enc
        .encrypt_padded_mut::<Pkcs7>(&mut buf, plaintext.len())
        .expect("buffer has room for PKCS#7 padding")
        .len();
    let mut out = Vec::with_capacity(16 + ct_len);
    out.extend_from_slice(&iv);
    out.extend_from_slice(&buf[..ct_len]);
    out
}

fn aes128_cbc_encrypt_pkcs7(key: &[u8; 16], plaintext: &[u8]) -> Vec<u8> {
    let mut iv = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut iv);
    let mut buf = vec![0u8; plaintext.len() + 16];
    buf[..plaintext.len()].copy_from_slice(plaintext);
    let enc = Aes128CbcEnc::new(key.into(), &iv.into());
    let ct_len = enc
        .encrypt_padded_mut::<Pkcs7>(&mut buf, plaintext.len())
        .expect("buffer has room for PKCS#7 padding")
        .len();
    let mut out = Vec::with_capacity(16 + ct_len);
    out.extend_from_slice(&iv);
    out.extend_from_slice(&buf[..ct_len]);
    out
}

fn aes256_cbc_decrypt_pkcs7(key: &[u8; 32], iv_and_ct: &[u8]) -> Result<Vec<u8>, String> {
    if iv_and_ct.is_empty() {
        return Ok(Vec::new());
    }
    if iv_and_ct.len() < 32 {
        return Err(format!(
            "Truncated AES-256 ciphertext ({} bytes; expected >= 32 bytes for IV + block)",
            iv_and_ct.len()
        ));
    }
    let iv: [u8; 16] = iv_and_ct[0..16].try_into().unwrap();
    let ct = &iv_and_ct[16..];
    if !ct.len().is_multiple_of(16) {
        return Err("Invalid AES-256 ciphertext block length".into());
    }
    let mut buf = ct.to_vec();
    let dec = Aes256CbcDec::new(key.into(), &iv.into());
    let pt = dec
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .map_err(|_| "AES-256 PKCS#7 padding verification failed".to_string())?;
    Ok(pt.to_vec())
}

fn aes128_cbc_decrypt_pkcs7(key: &[u8; 16], iv_and_ct: &[u8]) -> Result<Vec<u8>, String> {
    if iv_and_ct.is_empty() {
        return Ok(Vec::new());
    }
    if iv_and_ct.len() < 32 {
        return Err(format!(
            "Truncated AES-128 ciphertext ({} bytes; expected >= 32 bytes for IV + block)",
            iv_and_ct.len()
        ));
    }
    let iv: [u8; 16] = iv_and_ct[0..16].try_into().unwrap();
    let ct = &iv_and_ct[16..];
    if !ct.len().is_multiple_of(16) {
        return Err("Invalid AES-128 ciphertext block length".into());
    }
    let mut buf = ct.to_vec();
    let dec = Aes128CbcDec::new(key.into(), &iv.into());
    let pt = dec
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .map_err(|_| "AES-128 PKCS#7 padding verification failed".to_string())?;
    Ok(pt.to_vec())
}

fn rc4_crypt(key: &[u8], data: &[u8]) -> Vec<u8> {
    if key.is_empty() || data.is_empty() {
        return data.to_vec();
    }
    let mut s = [0u8; 256];
    for (i, v) in s.iter_mut().enumerate() {
        *v = i as u8;
    }
    let mut j: u8 = 0;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let mut i: u8 = 0;
    let mut j: u8 = 0;
    let mut out = Vec::with_capacity(data.len());
    for &b in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        let k = s[s[i as usize].wrapping_add(s[j as usize]) as usize];
        out.push(b ^ k);
    }
    out
}

fn pad_legacy_password(pwd: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    let n = pwd.len().min(32);
    out[..n].copy_from_slice(&pwd[..n]);
    if n < 32 {
        out[n..].copy_from_slice(&PADDING_STRING[..32 - n]);
    }
    out
}

fn compute_legacy_file_key(
    password: &[u8],
    o_val: &[u8],
    p_val: i32,
    id0: &[u8],
    rev: i64,
    key_len_bytes: usize,
    encrypt_metadata: bool,
) -> Vec<u8> {
    let padded = pad_legacy_password(password);
    let mut hasher = Md5::new();
    hasher.update(padded);
    hasher.update(o_val);
    hasher.update(p_val.to_le_bytes());
    hasher.update(id0);
    if rev >= 4 && !encrypt_metadata {
        hasher.update([0xFF, 0xFF, 0xFF, 0xFF]);
    }
    let mut digest = hasher.finalize().to_vec();
    if rev >= 3 {
        for _ in 0..50 {
            digest = Md5::digest(&digest[..key_len_bytes]).to_vec();
        }
    }
    digest[..key_len_bytes].to_vec()
}

fn verify_legacy_user_password(file_key: &[u8], u_val: &[u8], id0: &[u8], rev: i64) -> bool {
    if rev == 2 {
        let computed = rc4_crypt(file_key, &PADDING_STRING);
        u_val.len() >= 32 && u_val[..32] == computed[..]
    } else {
        let mut hasher = Md5::new();
        hasher.update(PADDING_STRING);
        hasher.update(id0);
        let mut h = hasher.finalize().to_vec();
        h = rc4_crypt(file_key, &h);
        for i in 1u8..=19 {
            let k: Vec<u8> = file_key.iter().map(|&b| b ^ i).collect();
            h = rc4_crypt(&k, &h);
        }
        u_val.len() >= 16 && u_val[..16] == h[..16]
    }
}

fn try_legacy_owner_password(
    owner_pwd: &[u8],
    o_val: &[u8],
    rev: i64,
    key_len_bytes: usize,
) -> Vec<u8> {
    let padded = pad_legacy_password(owner_pwd);
    let mut digest = Md5::digest(padded).to_vec();
    if rev >= 3 {
        for _ in 0..50 {
            digest = Md5::digest(&digest).to_vec();
        }
    }
    let key = &digest[..key_len_bytes];
    if rev == 2 {
        rc4_crypt(key, o_val)
    } else {
        let mut cur = o_val.to_vec();
        for i in (0u8..=19).rev() {
            let k: Vec<u8> = key.iter().map(|&b| b ^ i).collect();
            cur = rc4_crypt(&k, &cur);
        }
        cur
    }
}

fn derive_object_key_legacy(file_key: &[u8], obj_id: ObjectId, use_aes: bool) -> Vec<u8> {
    let mut input = Vec::with_capacity(file_key.len() + 9);
    input.extend_from_slice(file_key);
    input.push((obj_id.0 & 0xFF) as u8);
    input.push(((obj_id.0 >> 8) & 0xFF) as u8);
    input.push(((obj_id.0 >> 16) & 0xFF) as u8);
    input.push((obj_id.1 & 0xFF) as u8);
    input.push(((obj_id.1 >> 8) & 0xFF) as u8);
    if use_aes {
        input.extend_from_slice(b"sAlT");
    }
    let digest = Md5::digest(&input);
    let out_len = (file_key.len() + 5).min(16);
    digest[..out_len].to_vec()
}

fn resolve_encrypt_dict(doc: &Document) -> Option<(Option<ObjectId>, &Dictionary)> {
    let enc_obj = doc.trailer.get(b"Encrypt").ok()?;
    match enc_obj {
        Object::Reference(id) => doc
            .get_object(*id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .map(|d| (Some(*id), d)),
        Object::Dictionary(d) => Some((None, d)),
        _ => None,
    }
}

fn get_bytes_entry(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<Vec<u8>> {
    match deref(doc, dict.get(key).ok()?)? {
        Object::String(b, _) => Some(b.clone()),
        _ => None,
    }
}

fn get_trailer_id0(doc: &Document) -> Vec<u8> {
    if let Ok(id_obj) = doc.trailer.get(b"ID") {
        if let Some(Object::Array(arr)) = deref(doc, id_obj) {
            if let Some(Object::String(b, _)) = arr.first() {
                return b.clone();
            }
        }
    }
    Vec::new()
}

/// Checks if a stream explicitly uses `/Filter /Crypt` with `/Name /Identity` (unencrypted).
fn stream_uses_identity_crypt_filter(stream: &Stream) -> bool {
    let is_crypt = match stream.dict.get(b"Filter").ok() {
        Some(Object::Name(n)) => n == b"Crypt",
        Some(Object::Array(arr)) => arr
            .first()
            .and_then(|o| o.as_name_str().ok())
            .is_some_and(|n| n == "Crypt"),
        _ => false,
    };
    if !is_crypt {
        return false;
    }
    match stream.dict.get(b"DecodeParms").ok() {
        Some(Object::Dictionary(dp)) => dp
            .get(b"Name")
            .ok()
            .and_then(|o| o.as_name_str().ok())
            .is_none_or(|n| n == "Identity"),
        Some(Object::Array(arr)) => match arr.first() {
            Some(Object::Dictionary(dp)) => dp
                .get(b"Name")
                .ok()
                .and_then(|o| o.as_name_str().ok())
                .is_none_or(|n| n == "Identity"),
            _ => true,
        },
        _ => true,
    }
}

pub fn inspect_encryption_info(bytes: &[u8]) -> Result<PdfEncryptionInfo, String> {
    let doc = Document::load_mem(bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?;
    if !doc.is_encrypted() {
        return Ok(PdfEncryptionInfo {
            is_encrypted: false,
            version: 0,
            revision: 0,
            key_bits: 0,
            permissions: PdfPermissionsDto::default(),
        });
    }
    let (_, enc) = resolve_encrypt_dict(&doc)
        .ok_or_else(|| "Encrypted PDF missing /Encrypt dictionary".to_string())?;
    let v = enc
        .get(b"V")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    let r = enc
        .get(b"R")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    let len = resolve_key_bits(&doc, enc, v);
    let p = enc
        .get(b"P")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(-4) as i32;
    Ok(PdfEncryptionInfo {
        is_encrypted: true,
        version: v,
        revision: r,
        key_bits: len,
        permissions: PdfPermissionsDto::from_pdf_p_flags(p),
    })
}

fn resolve_key_bits(doc: &Document, enc: &Dictionary, v: i64) -> i64 {
    if let Some(l) = enc.get(b"Length").ok().and_then(|o| o.as_i64().ok()) {
        if (40..=256).contains(&l) {
            return l;
        }
    }
    if v >= 4 {
        let cf_name = enc
            .get(b"StmF")
            .ok()
            .and_then(|o| o.as_name_str().ok())
            .unwrap_or("StdCF");
        if let Some(Object::Dictionary(cf_dict)) = enc.get(b"CF").ok().and_then(|o| deref(doc, o)) {
            if let Some(Object::Dictionary(entry)) = cf_dict
                .get(cf_name.as_bytes())
                .ok()
                .and_then(|o| deref(doc, o))
            {
                if let Some(bytes_len) = entry.get(b"Length").ok().and_then(|o| o.as_i64().ok()) {
                    if (5..=32).contains(&bytes_len) {
                        return bytes_len * 8;
                    }
                }
            }
        }
    }
    match v {
        5 => 256,
        4 => 128,
        // Per ISO 32000-1 Table 20, omitted /Length defaults to 40 for V=1 and V=2!
        _ => 40,
    }
}

fn decrypt_object_strings_and_streams(
    obj: &mut Object,
    obj_id: ObjectId,
    file_key: &[u8],
    str_cipher: CipherKind,
    stm_cipher: CipherKind,
    encrypt_metadata: bool,
) -> Result<(), String> {
    match obj {
        Object::String(bytes, _) => {
            if !bytes.is_empty() && str_cipher != CipherKind::Identity {
                *bytes = decrypt_payload(bytes, obj_id, file_key, str_cipher)?;
            }
        }
        Object::Array(arr) => {
            for item in arr {
                decrypt_object_strings_and_streams(
                    item,
                    obj_id,
                    file_key,
                    str_cipher,
                    stm_cipher,
                    encrypt_metadata,
                )?;
            }
        }
        Object::Dictionary(dict) => {
            // ISO 32000-1 §7.6.1: /Contents of a /Type /Sig dictionary is NEVER encrypted!
            let is_sig = dict.get(b"Type").ok().and_then(|o| o.as_name_str().ok()) == Some("Sig");
            for (k, val) in dict.iter_mut() {
                if is_sig && k == b"Contents" {
                    continue;
                }
                decrypt_object_strings_and_streams(
                    val,
                    obj_id,
                    file_key,
                    str_cipher,
                    stm_cipher,
                    encrypt_metadata,
                )?;
            }
        }
        Object::Stream(stream) => {
            let is_metadata = stream
                .dict
                .get(b"Type")
                .ok()
                .and_then(|o| o.as_name_str().ok())
                == Some("Metadata");
            let is_xref = stream
                .dict
                .get(b"Type")
                .ok()
                .and_then(|o| o.as_name_str().ok())
                == Some("XRef");
            let is_identity_crypt = stream_uses_identity_crypt_filter(stream);

            for (k, val) in stream.dict.iter_mut() {
                // ISO 32000-1 §7.6.1: /ID in XRef stream trailer dictionary is NEVER encrypted!
                if is_xref && k == b"ID" {
                    continue;
                }
                decrypt_object_strings_and_streams(
                    val,
                    obj_id,
                    file_key,
                    str_cipher,
                    stm_cipher,
                    encrypt_metadata,
                )?;
            }
            if !is_xref
                && !is_identity_crypt
                && stm_cipher != CipherKind::Identity
                && (!is_metadata || encrypt_metadata)
                && !stream.content.is_empty()
            {
                let decrypted = decrypt_payload(&stream.content, obj_id, file_key, stm_cipher)?;
                stream.set_content(decrypted);
            }
        }
        _ => {}
    }
    Ok(())
}

fn decrypt_payload(
    data: &[u8],
    obj_id: ObjectId,
    file_key: &[u8],
    cipher: CipherKind,
) -> Result<Vec<u8>, String> {
    match cipher {
        CipherKind::Identity => Ok(data.to_vec()),
        CipherKind::Aes256 => {
            let k: [u8; 32] = file_key
                .try_into()
                .map_err(|_| "Invalid AES-256 key length".to_string())?;
            aes256_cbc_decrypt_pkcs7(&k, data)
        }
        CipherKind::Aes128 => {
            let obj_key = derive_object_key_legacy(file_key, obj_id, true);
            let k: [u8; 16] = obj_key
                .as_slice()
                .try_into()
                .map_err(|_| "Invalid AES-128 object key length".to_string())?;
            aes128_cbc_decrypt_pkcs7(&k, data)
        }
        CipherKind::Rc4 => {
            let obj_key = derive_object_key_legacy(file_key, obj_id, false);
            Ok(rc4_crypt(&obj_key, data))
        }
    }
}

fn encrypt_payload(
    data: &[u8],
    obj_id: ObjectId,
    file_key: &[u8],
    cipher: CipherKind,
) -> Result<Vec<u8>, String> {
    match cipher {
        CipherKind::Identity => Ok(data.to_vec()),
        CipherKind::Aes256 => {
            let k: [u8; 32] = file_key
                .try_into()
                .map_err(|_| "Invalid AES-256 key length".to_string())?;
            Ok(aes256_cbc_encrypt_pkcs7(&k, data))
        }
        CipherKind::Aes128 => {
            let obj_key = derive_object_key_legacy(file_key, obj_id, true);
            let k: [u8; 16] = obj_key
                .as_slice()
                .try_into()
                .map_err(|_| "Invalid AES-128 object key length".to_string())?;
            Ok(aes128_cbc_encrypt_pkcs7(&k, data))
        }
        CipherKind::Rc4 => {
            let obj_key = derive_object_key_legacy(file_key, obj_id, false);
            Ok(rc4_crypt(&obj_key, data))
        }
    }
}

fn detect_crypt_filter_cipher(
    doc: &Document,
    enc: &Dictionary,
    filter_key: &[u8],
    default_cipher: CipherKind,
) -> CipherKind {
    let cf_name = enc
        .get(filter_key)
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_name_str().ok())
        .unwrap_or("Identity");
    if cf_name == "Identity" {
        return CipherKind::Identity;
    }
    if let Some(Object::Dictionary(cf_dict)) = enc.get(b"CF").ok().and_then(|o| deref(doc, o)) {
        if let Some(Object::Dictionary(entry)) = cf_dict
            .get(cf_name.as_bytes())
            .ok()
            .and_then(|o| deref(doc, o))
        {
            if let Some(cfm) = entry
                .get(b"CFM")
                .ok()
                .and_then(|o| deref(doc, o))
                .and_then(|o| o.as_name_str().ok())
            {
                return match cfm {
                    "None" => CipherKind::Identity,
                    "AESV3" => CipherKind::Aes256,
                    "AESV2" => CipherKind::Aes128,
                    "V2" => CipherKind::Rc4,
                    _ => default_cipher,
                };
            }
        }
    }
    default_cipher
}

fn verify_r6_perms(
    doc: &Document,
    enc: &Dictionary,
    file_key: &[u8; 32],
    p_flags: i32,
    encrypt_metadata: bool,
) -> Result<(), String> {
    let Some(perms_bytes) = get_bytes_entry(doc, enc, b"Perms") else {
        return Ok(());
    };
    if perms_bytes.len() < 16 {
        return Err("ENCRYPTED_PDF: Malformed /Perms entry (< 16 bytes)".into());
    }
    let mut block = aes::Block::from_iter(perms_bytes[..16].iter().copied());
    let cipher = Aes256::new(file_key.into());
    cipher.decrypt_block(&mut block);
    if &block[9..12] != b"adb" {
        return Err("ENCRYPTED_PDF: /Perms integrity tag mismatch".into());
    }
    let perm_p = u32::from_le_bytes([block[0], block[1], block[2], block[3]]);
    if perm_p != p_flags as u32 {
        return Err("ENCRYPTED_PDF: /Perms permission bits do not match /P".into());
    }
    let expected_meta = if encrypt_metadata { b'T' } else { b'F' };
    if block[8] != expected_meta {
        return Err("ENCRYPTED_PDF: /Perms EncryptMetadata flag mismatch".into());
    }
    Ok(())
}

fn try_recover_file_key_r5_r6(
    doc: &Document,
    enc: &Dictionary,
    rev: i64,
    password: &[u8],
) -> Option<[u8; 32]> {
    let u_val = get_bytes_entry(doc, enc, b"U")?;
    let o_val = get_bytes_entry(doc, enc, b"O")?;
    let ue_val = get_bytes_entry(doc, enc, b"UE")?;
    let oe_val = get_bytes_entry(doc, enc, b"OE")?;
    if u_val.len() < 48 || o_val.len() < 48 || ue_val.len() < 32 || oe_val.len() < 32 {
        return None;
    }

    let pwd = &password[..password.len().min(127)];
    let zero_iv = [0u8; 16];

    let hash_fn = |p: &[u8], salt: &[u8], ud: &[u8]| -> [u8; 32] {
        if rev == 5 {
            let mut h = Sha256::new();
            h.update(p);
            h.update(salt);
            h.update(ud);
            let mut out = [0u8; 32];
            out.copy_from_slice(&h.finalize());
            out
        } else {
            compute_hash_2b(p, salt, ud)
        }
    };

    // 1. Test User password
    let u_hash = hash_fn(pwd, &u_val[32..40], &[]);
    if u_hash[..] == u_val[0..32] {
        let u_key = hash_fn(pwd, &u_val[40..48], &[]);
        if let Ok(fk) = aes256_cbc_decrypt_nopad(&u_key, &zero_iv, &ue_val[0..32]) {
            if fk.len() == 32 {
                let mut arr = [0u8; 32];
                arr.copy_from_slice(&fk);
                return Some(arr);
            }
        }
    }

    // 2. Test Owner password
    let o_hash = hash_fn(pwd, &o_val[32..40], &u_val[0..48]);
    if o_hash[..] == o_val[0..32] {
        let o_key = hash_fn(pwd, &o_val[40..48], &u_val[0..48]);
        if let Ok(fk) = aes256_cbc_decrypt_nopad(&o_key, &zero_iv, &oe_val[0..32]) {
            if fk.len() == 32 {
                let mut arr = [0u8; 32];
                arr.copy_from_slice(&fk);
                return Some(arr);
            }
        }
    }

    None
}

/// Loads a PDF from memory and decrypts it cleanly if encrypted (supports RC4, AES-128, AES-256 R=5/6),
/// including unpacking encrypted PDF 1.5+ `/Type /ObjStm` object streams and respecting ISO exemptions.
pub fn load_pdf_decrypted(
    bytes: &[u8],
    password: Option<&str>,
) -> Result<(Document, Option<EncryptionContext>), String> {
    let mut doc = Document::load_mem(bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?;
    if !doc.is_encrypted() {
        return Ok((doc, None));
    }

    let (enc_id_opt, enc_dict) = {
        let (id_opt, d) = resolve_encrypt_dict(&doc)
            .ok_or_else(|| "ENCRYPTED_PDF: Missing /Encrypt dictionary".to_string())?;
        (id_opt, d.clone())
    };
    let original_id = doc.trailer.get(b"ID").ok().cloned();
    let original_version = doc.version.clone();

    let filter = enc_dict
        .get(b"Filter")
        .ok()
        .and_then(|o| o.as_name_str().ok())
        .unwrap_or("Standard");
    if filter != "Standard" {
        return Err(format!(
            "ENCRYPTED_PDF: Unsupported security handler '/{filter}'"
        ));
    }

    let v = enc_dict
        .get(b"V")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    let r = enc_dict
        .get(b"R")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    let p_flags = enc_dict
        .get(b"P")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(-4) as i32;
    let encrypt_metadata = enc_dict
        .get(b"EncryptMetadata")
        .ok()
        .and_then(|o| o.as_bool().ok())
        .unwrap_or(true);

    // Candidate passwords: NFC-normalized caller password, raw caller password (if different), then empty (owner-only PDFs)
    let mut candidates: Vec<String> = Vec::new();
    if let Some(pwd) = password {
        let nfc: String = pwd.nfc().collect();
        candidates.push(nfc.clone());
        if nfc != pwd {
            candidates.push(pwd.to_string());
        }
    }
    if candidates.iter().all(|c| !c.is_empty()) {
        candidates.push(String::new());
    }

    let (file_key, matched_password, str_cipher, stm_cipher): (
        Vec<u8>,
        String,
        CipherKind,
        CipherKind,
    ) = if v == 5 && (r == 5 || r == 6) {
        let mut found = None;
        for cand in &candidates {
            if let Some(fk) = try_recover_file_key_r5_r6(&doc, &enc_dict, r, cand.as_bytes()) {
                found = Some((fk, cand.clone()));
                break;
            }
        }
        let (fk, used) = found
            .ok_or_else(|| "ENCRYPTED_PDF: Password required or incorrect password".to_string())?;
        if r == 6 {
            verify_r6_perms(&doc, &enc_dict, &fk, p_flags, encrypt_metadata)?;
        }
        let sc = detect_crypt_filter_cipher(&doc, &enc_dict, b"StrF", CipherKind::Aes256);
        let stmc = detect_crypt_filter_cipher(&doc, &enc_dict, b"StmF", CipherKind::Aes256);
        (fk.to_vec(), used, sc, stmc)
    } else if (1..=4).contains(&v) {
        let u_val = get_bytes_entry(&doc, &enc_dict, b"U")
            .ok_or_else(|| "ENCRYPTED_PDF: Missing /U entry".to_string())?;
        let o_val = get_bytes_entry(&doc, &enc_dict, b"O")
            .ok_or_else(|| "ENCRYPTED_PDF: Missing /O entry".to_string())?;
        let id0 = get_trailer_id0(&doc);
        let key_bits = resolve_key_bits(&doc, &enc_dict, v).clamp(40, 128) as usize;
        let key_len_bytes = (key_bits / 8).clamp(5, 16);

        let mut found = None;
        for cand in &candidates {
            let fk = compute_legacy_file_key(
                cand.as_bytes(),
                &o_val,
                p_flags,
                &id0,
                r,
                key_len_bytes,
                encrypt_metadata,
            );
            if verify_legacy_user_password(&fk, &u_val, &id0, r) {
                found = Some((fk, cand.clone()));
                break;
            }
            let recovered_user =
                try_legacy_owner_password(cand.as_bytes(), &o_val, r, key_len_bytes);
            let fk_owner = compute_legacy_file_key(
                &recovered_user,
                &o_val,
                p_flags,
                &id0,
                r,
                key_len_bytes,
                encrypt_metadata,
            );
            if verify_legacy_user_password(&fk_owner, &u_val, &id0, r) {
                found = Some((fk_owner, cand.clone()));
                break;
            }
        }
        let (fk, used) = found
            .ok_or_else(|| "ENCRYPTED_PDF: Password required or incorrect password".to_string())?;
        let (sc, stmc) = if v == 4 {
            (
                detect_crypt_filter_cipher(&doc, &enc_dict, b"StrF", CipherKind::Rc4),
                detect_crypt_filter_cipher(&doc, &enc_dict, b"StmF", CipherKind::Rc4),
            )
        } else {
            (CipherKind::Rc4, CipherKind::Rc4)
        };
        (fk, used, sc, stmc)
    } else {
        return Err(format!(
            "ENCRYPTED_PDF: Unsupported PDF encryption V={v} R={r}"
        ));
    };

    // 1. Decrypt every object except /Encrypt dictionary
    let obj_ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    for oid in obj_ids {
        if Some(oid) == enc_id_opt {
            continue;
        }
        if let Some(obj) = doc.objects.get_mut(&oid) {
            decrypt_object_strings_and_streams(
                obj,
                oid,
                &file_key,
                str_cipher,
                stm_cipher,
                encrypt_metadata,
            )?;
        }
    }

    // 2. Unpack now-decrypted PDF 1.5+ `/Type /ObjStm` compressed object streams!
    let obj_stm_ids: Vec<ObjectId> = doc
        .objects
        .iter()
        .filter_map(|(&oid, obj)| {
            if let Object::Stream(st) = obj {
                if st.dict.get(b"Type").ok().and_then(|v| v.as_name_str().ok()) == Some("ObjStm") {
                    return Some(oid);
                }
            }
            None
        })
        .collect();
    for stm_id in obj_stm_ids {
        if let Some(Object::Stream(mut st)) = doc.objects.remove(&stm_id) {
            match ObjectStream::new(&mut st) {
                Ok(os) => {
                    for (oid, obj) in os.objects {
                        doc.objects.entry(oid).or_insert(obj);
                        if oid.0 > doc.max_id {
                            doc.max_id = oid.0;
                        }
                    }
                }
                Err(_) => {
                    // Keep stream intact if malformed
                    doc.objects.insert(stm_id, Object::Stream(st));
                }
            }
        }
    }

    // 3. Remove /Encrypt from trailer and delete encrypt object so `Document` is cleanly decrypted
    doc.trailer.remove(b"Encrypt");
    if let Some(enc_id) = enc_id_opt {
        doc.objects.remove(&enc_id);
    }

    Ok((
        doc,
        Some(EncryptionContext {
            was_encrypted: true,
            password_used: matched_password,
            permissions: PdfPermissionsDto::from_pdf_p_flags(p_flags),
            encrypt_metadata,
            file_key,
            str_cipher,
            stm_cipher,
            original_encrypt_dict: enc_dict,
            original_id,
            original_version,
        }),
    ))
}

fn encrypt_object_with_cipher(
    obj: &mut Object,
    obj_id: ObjectId,
    file_key: &[u8],
    str_cipher: CipherKind,
    stm_cipher: CipherKind,
    encrypt_metadata: bool,
) -> Result<(), String> {
    match obj {
        Object::String(bytes, fmt) => {
            if !bytes.is_empty() && str_cipher != CipherKind::Identity {
                *bytes = encrypt_payload(bytes, obj_id, file_key, str_cipher)?;
                *fmt = StringFormat::Hexadecimal;
            }
        }
        Object::Array(arr) => {
            for item in arr {
                encrypt_object_with_cipher(
                    item,
                    obj_id,
                    file_key,
                    str_cipher,
                    stm_cipher,
                    encrypt_metadata,
                )?;
            }
        }
        Object::Dictionary(dict) => {
            let is_sig = dict.get(b"Type").ok().and_then(|o| o.as_name_str().ok()) == Some("Sig");
            for (k, val) in dict.iter_mut() {
                if is_sig && k == b"Contents" {
                    continue;
                }
                encrypt_object_with_cipher(
                    val,
                    obj_id,
                    file_key,
                    str_cipher,
                    stm_cipher,
                    encrypt_metadata,
                )?;
            }
        }
        Object::Stream(stream) => {
            let is_metadata = stream
                .dict
                .get(b"Type")
                .ok()
                .and_then(|o| o.as_name_str().ok())
                == Some("Metadata");
            let is_xref = stream
                .dict
                .get(b"Type")
                .ok()
                .and_then(|o| o.as_name_str().ok())
                == Some("XRef");
            let is_identity_crypt = stream_uses_identity_crypt_filter(stream);

            for (k, val) in stream.dict.iter_mut() {
                if is_xref && k == b"ID" {
                    continue;
                }
                encrypt_object_with_cipher(
                    val,
                    obj_id,
                    file_key,
                    str_cipher,
                    stm_cipher,
                    encrypt_metadata,
                )?;
            }
            if !is_xref
                && !is_identity_crypt
                && stm_cipher != CipherKind::Identity
                && (!is_metadata || encrypt_metadata)
                && !stream.content.is_empty()
            {
                let encrypted = encrypt_payload(&stream.content, obj_id, file_key, stm_cipher)?;
                stream.set_content(encrypted);
            }
        }
        _ => {}
    }
    Ok(())
}

/// Encrypts a decrypted `lopdf::Document` in-place using ISO 32000-2 AES-256 (V=5, R=6).
pub fn encrypt_document_aes256(
    doc: &mut Document,
    user_password: &str,
    owner_password: &str,
    permissions: &PdfPermissionsDto,
) -> Result<(), String> {
    encrypt_document_aes256_with_metadata_flag(
        doc,
        user_password,
        owner_password,
        permissions,
        true,
    )
}

pub fn encrypt_document_aes256_with_metadata_flag(
    doc: &mut Document,
    user_password: &str,
    owner_password: &str,
    permissions: &PdfPermissionsDto,
    encrypt_metadata: bool,
) -> Result<(), String> {
    if doc.is_encrypted() {
        return Err("Document is already encrypted; decrypt first".into());
    }

    let user_nfc: String = user_password.nfc().collect();
    let owner_raw = if owner_password.is_empty() {
        user_password
    } else {
        owner_password
    };
    let owner_nfc: String = owner_raw.nfc().collect();

    let mut rng = rand::thread_rng();
    let mut file_key = [0u8; 32];
    rng.fill_bytes(&mut file_key);

    let mut u_val_salt = [0u8; 8];
    let mut u_key_salt = [0u8; 8];
    let mut o_val_salt = [0u8; 8];
    let mut o_key_salt = [0u8; 8];
    rng.fill_bytes(&mut u_val_salt);
    rng.fill_bytes(&mut u_key_salt);
    rng.fill_bytes(&mut o_val_salt);
    rng.fill_bytes(&mut o_key_salt);

    let zero_iv = [0u8; 16];

    // U (48 bytes) & UE (32 bytes)
    let u_hash = compute_hash_2b(user_nfc.as_bytes(), &u_val_salt, &[]);
    let mut u_entry = Vec::with_capacity(48);
    u_entry.extend_from_slice(&u_hash);
    u_entry.extend_from_slice(&u_val_salt);
    u_entry.extend_from_slice(&u_key_salt);

    let u_enc_key = compute_hash_2b(user_nfc.as_bytes(), &u_key_salt, &[]);
    let ue_entry = aes256_cbc_encrypt_nopad(&u_enc_key, &zero_iv, &file_key)?;

    // O (48 bytes) & OE (32 bytes)
    let o_hash = compute_hash_2b(owner_nfc.as_bytes(), &o_val_salt, &u_entry);
    let mut o_entry = Vec::with_capacity(48);
    o_entry.extend_from_slice(&o_hash);
    o_entry.extend_from_slice(&o_val_salt);
    o_entry.extend_from_slice(&o_key_salt);

    let o_enc_key = compute_hash_2b(owner_nfc.as_bytes(), &o_key_salt, &u_entry);
    let oe_entry = aes256_cbc_encrypt_nopad(&o_enc_key, &zero_iv, &file_key)?;

    // P & Perms (16 bytes encrypted via AES-256-ECB)
    let p_flags = permissions.to_pdf_p_flags();
    let mut perms_plain = [0u8; 16];
    perms_plain[0..4].copy_from_slice(&(p_flags as u32).to_le_bytes());
    perms_plain[4..8].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
    perms_plain[8] = if encrypt_metadata { b'T' } else { b'F' };
    perms_plain[9..12].copy_from_slice(b"adb");
    rng.fill_bytes(&mut perms_plain[12..16]);

    let cipher = Aes256::new((&file_key).into());
    let mut perms_block = aes::Block::from(perms_plain);
    cipher.encrypt_block(&mut perms_block);
    let perms_entry = perms_block.to_vec();

    // Ensure trailer /ID exists
    if !doc.trailer.has(b"ID") {
        let mut id_bytes = [0u8; 16];
        rng.fill_bytes(&mut id_bytes);
        doc.trailer.set(
            "ID",
            Object::Array(vec![
                Object::String(id_bytes.to_vec(), StringFormat::Hexadecimal),
                Object::String(id_bytes.to_vec(), StringFormat::Hexadecimal),
            ]),
        );
    }

    // Add PDF 1.7 ADBE ExtensionLevel 3 to Catalog for R=6 interoperability (ISO 32000-2 / Acrobat)
    if doc.version.as_str() <= "1.7" {
        if doc.version.as_str() < "1.7" {
            doc.version = "1.7".to_string();
        }
        if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
            if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(root_id) {
                let mut adbe = Dictionary::new();
                adbe.set("BaseVersion", Object::Name(b"1.7".to_vec()));
                adbe.set("ExtensionLevel", Object::Integer(3));
                let mut exts = Dictionary::new();
                exts.set("ADBE", Object::Dictionary(adbe));
                cat.set("Extensions", Object::Dictionary(exts));
            }
        }
    }

    // Encrypt all existing objects before inserting /Encrypt dictionary
    let obj_ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    for oid in obj_ids {
        if let Some(obj) = doc.objects.get_mut(&oid) {
            encrypt_object_with_cipher(
                obj,
                oid,
                &file_key,
                CipherKind::Aes256,
                CipherKind::Aes256,
                encrypt_metadata,
            )?;
        }
    }

    let mut std_cf = Dictionary::new();
    std_cf.set("AuthEvent", Object::Name(b"DocOpen".to_vec()));
    std_cf.set("CFM", Object::Name(b"AESV3".to_vec()));
    std_cf.set("Length", Object::Integer(32));

    let mut cf = Dictionary::new();
    cf.set("StdCF", Object::Dictionary(std_cf));

    let mut enc_dict = Dictionary::new();
    enc_dict.set("Filter", Object::Name(b"Standard".to_vec()));
    enc_dict.set("V", Object::Integer(5));
    enc_dict.set("R", Object::Integer(6));
    enc_dict.set("Length", Object::Integer(256));
    enc_dict.set("CF", Object::Dictionary(cf));
    enc_dict.set("StmF", Object::Name(b"StdCF".to_vec()));
    enc_dict.set("StrF", Object::Name(b"StdCF".to_vec()));
    enc_dict.set("EncryptMetadata", Object::Boolean(encrypt_metadata));
    enc_dict.set("P", Object::Integer(p_flags as i64));
    enc_dict.set("U", Object::String(u_entry, StringFormat::Hexadecimal));
    enc_dict.set("UE", Object::String(ue_entry, StringFormat::Hexadecimal));
    enc_dict.set("O", Object::String(o_entry, StringFormat::Hexadecimal));
    enc_dict.set("OE", Object::String(oe_entry, StringFormat::Hexadecimal));
    enc_dict.set(
        "Perms",
        Object::String(perms_entry, StringFormat::Hexadecimal),
    );

    let enc_id = doc.add_object(Object::Dictionary(enc_dict));
    doc.trailer.set("Encrypt", Object::Reference(enc_id));

    Ok(())
}

/// Re-encrypts `doc` preserving the EXACT original `/Encrypt` dictionary, file key,
/// separate User/Owner passwords, permissions, and `EncryptMetadata` flag!
pub fn reencrypt_if_needed(
    doc: &mut Document,
    ctx: Option<&EncryptionContext>,
    preserve_encryption: bool,
) -> Result<(), String> {
    if !preserve_encryption {
        return Ok(());
    }
    let Some(c) = ctx else {
        return Ok(());
    };
    if !c.was_encrypted {
        return Ok(());
    }

    // Ensure /ID is present (legacy V=1..4 key derivation depends on original /ID[0])
    if !doc.trailer.has(b"ID") {
        if let Some(ref orig_id) = c.original_id {
            doc.trailer.set("ID", orig_id.clone());
        } else {
            let mut id_bytes = [0u8; 16];
            rand::thread_rng().fill_bytes(&mut id_bytes);
            doc.trailer.set(
                "ID",
                Object::Array(vec![
                    Object::String(id_bytes.to_vec(), StringFormat::Hexadecimal),
                    Object::String(id_bytes.to_vec(), StringFormat::Hexadecimal),
                ]),
            );
        }
    }

    let obj_ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    for oid in obj_ids {
        if let Some(obj) = doc.objects.get_mut(&oid) {
            encrypt_object_with_cipher(
                obj,
                oid,
                &c.file_key,
                c.str_cipher,
                c.stm_cipher,
                c.encrypt_metadata,
            )?;
        }
    }

    let enc_id = doc.add_object(Object::Dictionary(c.original_encrypt_dict.clone()));
    doc.trailer.set("Encrypt", Object::Reference(enc_id));
    if doc.version < c.original_version {
        doc.version = c.original_version.clone();
    }
    Ok(())
}

pub fn encrypt_pdf_buffer(bytes: &[u8], opts: &PdfEncryptOptions) -> Result<Vec<u8>, String> {
    if opts.user_password.is_empty() && opts.owner_password.is_empty() {
        return Err("At least one of userPassword or ownerPassword must be provided".into());
    }
    let (mut doc, _) = load_pdf_decrypted(bytes, opts.current_password.as_deref())?;
    protect_metadata_streams_from_compression(&mut doc);
    doc.compress();
    encrypt_document_aes256_with_metadata_flag(
        &mut doc,
        &opts.user_password,
        &opts.owner_password,
        &opts.permissions,
        opts.encrypt_metadata,
    )?;
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to serialize encrypted PDF: {e}"))?;
    Ok(out)
}

pub fn decrypt_pdf_buffer(bytes: &[u8], password: Option<&str>) -> Result<Vec<u8>, String> {
    let (mut doc, _) = load_pdf_decrypted(bytes, password)?;
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed to serialize decrypted PDF: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::build_test_pdf;

    #[test]
    fn test_aes256_r6_encrypt_and_decrypt_roundtrip_with_unicode_password() {
        let plain = build_test_pdf(&["Secret Contract 2026"]);
        let opts = PdfEncryptOptions {
            user_password: "mật-khẩu-123".into(),
            owner_password: "chủ-sở-hữu-999".into(),
            permissions: PdfPermissionsDto {
                print: true,
                high_res_print: false,
                modify: false,
                copy: false,
                annotate: true,
                fill_forms: true,
                extract_accessibility: true,
                assemble: false,
            },
            current_password: None,
            encrypt_metadata: true,
        };

        let encrypted = encrypt_pdf_buffer(&plain, &opts).unwrap();
        let info = inspect_encryption_info(&encrypted).unwrap();
        assert!(info.is_encrypted);
        assert_eq!(info.version, 5);
        assert_eq!(info.revision, 6);
        assert_eq!(info.key_bits, 256);
        assert!(info.permissions.print);
        assert!(!info.permissions.copy);
        assert!(!info.permissions.modify);

        // Wrong password must fail
        assert!(load_pdf_decrypted(&encrypted, Some("wrong")).is_err());
        assert!(load_pdf_decrypted(&encrypted, None).is_err());

        // NFD decomposed Vietnamese password MUST match NFC encrypted password!
        let nfd_user: String = "mật-khẩu-123".nfd().collect();
        let (mut doc_u, ctx_u) = load_pdf_decrypted(&encrypted, Some(&nfd_user)).unwrap();
        assert!(!doc_u.is_encrypted());
        assert!(ctx_u.as_ref().unwrap().was_encrypted);
        let p1 = *doc_u.get_pages().get(&1).unwrap();
        let content = String::from_utf8_lossy(&doc_u.get_page_content(p1).unwrap()).to_string();
        assert!(content.contains("Secret Contract 2026"));

        // Re-encrypting after opening with USER password MUST preserve separate OWNER password!
        reencrypt_if_needed(&mut doc_u, ctx_u.as_ref(), true).unwrap();
        let mut resaved = Vec::new();
        doc_u.save_to(&mut resaved).unwrap();
        assert!(load_pdf_decrypted(&resaved, Some("mật-khẩu-123")).is_ok());
        assert!(
            load_pdf_decrypted(&resaved, Some("chủ-sở-hữu-999")).is_ok(),
            "Owner password must survive reencrypt_if_needed after opening with user password!"
        );
    }

    #[test]
    fn test_owner_only_reencrypt_preserves_owner_password_and_sig_contents_exempt() {
        let plain = build_test_pdf(&["Owner Protected PDF"]);
        let mut doc = Document::load_mem(&plain).unwrap();
        // Add a /Type /Sig dict with raw hex /Contents that MUST NOT be encrypted!
        let mut sig = Dictionary::new();
        sig.set("Type", Object::Name(b"Sig".to_vec()));
        sig.set(
            "Contents",
            Object::String(vec![0x30, 0x82, 0x01, 0x0A], StringFormat::Hexadecimal),
        );
        let sig_id = doc.add_object(Object::Dictionary(sig));
        let mut plain_with_sig = Vec::new();
        doc.save_to(&mut plain_with_sig).unwrap();

        let encrypted = encrypt_pdf_buffer(
            &plain_with_sig,
            &PdfEncryptOptions {
                user_password: String::new(),
                owner_password: "secret-owner".into(),
                permissions: PdfPermissionsDto::default(),
                current_password: None,
                encrypt_metadata: false,
            },
        )
        .unwrap();

        // Check /Sig /Contents stayed unencrypted in raw encrypted PDF
        let raw_enc_doc = Document::load_mem(&encrypted).unwrap();
        let raw_sig = raw_enc_doc.get_object(sig_id).unwrap().as_dict().unwrap();
        assert_eq!(
            raw_sig.get(b"Contents").unwrap().as_str().unwrap(),
            &[0x30, 0x82, 0x01, 0x0A],
            "/Type /Sig /Contents MUST be exempt from encryption per ISO 32000-1 §7.6.1!"
        );

        // Opening with None (empty user password) and re-encrypting MUST keep owner password intact!
        let (mut dec, ctx) = load_pdf_decrypted(&encrypted, None).unwrap();
        assert!(!ctx.as_ref().unwrap().encrypt_metadata);
        reencrypt_if_needed(&mut dec, ctx.as_ref(), true).unwrap();
        let mut resaved = Vec::new();
        dec.save_to(&mut resaved).unwrap();
        assert!(load_pdf_decrypted(&resaved, Some("secret-owner")).is_ok());
        assert!(load_pdf_decrypted(&resaved, None).is_ok());
    }

    #[test]
    fn test_short_malformed_aes_ciphertext_errors_and_rc4_empty_key_safe() {
        let key = [0x42u8; 32];
        assert!(aes256_cbc_decrypt_pkcs7(&key, &[1, 2, 3, 4]).is_err());
        assert!(aes256_cbc_decrypt_pkcs7(&key, &[0u8; 16]).is_err());
        assert_eq!(
            aes256_cbc_decrypt_pkcs7(&key, &[]).unwrap(),
            Vec::<u8>::new()
        );
        assert_eq!(rc4_crypt(&[], b"abc"), b"abc");
    }
}
