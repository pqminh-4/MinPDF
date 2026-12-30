use aes::cipher::{
    block_padding::{NoPadding, Pkcs7},
    BlockDecryptMut, BlockEncrypt, BlockEncryptMut, KeyInit, KeyIvInit,
};
use aes::{Aes128, Aes256};
use lopdf::{Dictionary, Document, Object, ObjectId, ObjectStream, Reader, StringFormat};
use md5::Md5;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha384, Sha512};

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchedPasswordRole {
    User,
    Owner,
    EmptyUserOwnerOnly,
}

#[derive(Debug, Clone)]
pub struct EncryptionContext {
    pub was_encrypted: bool,
    pub password_used: String,
    pub matched_role: MatchedPasswordRole,
    pub has_user_password: bool,
    pub permissions: PdfPermissionsDto,
    pub encrypt_metadata: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfEncryptionInfo {
    pub is_encrypted: bool,
    pub version: i64,
    pub revision: i64,
    pub key_bits: i64,
    #[serde(default)]
    pub has_user_password: bool,
    pub permissions: PdfPermissionsDto,
}

/// Temporary marker substituted for `/Type /ObjStm` during `lopdf::Reader::read` so `lopdf 0.34`
/// does NOT try to zlib-decompress encrypted object streams before we decrypt them.
const DEFERRED_OBJSTM_TYPE: &[u8] = b"MinPdfDeferredObjStm";

fn defer_objstm_filter(id: ObjectId, obj: &mut Object) -> Option<(ObjectId, Object)> {
    if let Ok(stream) = obj.as_stream_mut() {
        if stream.dict.type_is(b"ObjStm") {
            stream
                .dict
                .set("Type", Object::Name(DEFERRED_OBJSTM_TYPE.to_vec()));
        }
    }
    Some((id, Object::Null))
}

fn load_document_preserving_objstm(bytes: &[u8]) -> Result<Document, String> {
    Reader {
        buffer: bytes,
        document: Document::new(),
    }
    .read(Some(defer_objstm_filter))
    .map_err(|e| format!("Failed to parse PDF: {e}"))
}

fn unpack_deferred_object_streams(doc: &mut Document) -> Result<(), String> {
    let objstm_ids: Vec<ObjectId> = doc
        .objects
        .iter()
        .filter_map(|(&oid, obj)| match obj {
            Object::Stream(s) if s.dict.type_is(DEFERRED_OBJSTM_TYPE) => Some(oid),
            _ => None,
        })
        .collect();

    for oid in objstm_ids {
        let Some(Object::Stream(mut stream)) = doc.objects.remove(&oid) else {
            continue;
        };
        stream.dict.set("Type", Object::Name(b"ObjStm".to_vec()));
        let obj_stream = ObjectStream::new(&mut stream).map_err(|e| {
            format!("Failed to unpack PDF /ObjStm ({} {}): {e}", oid.0, oid.1)
        })?;
        for (child_id, child_obj) in obj_stream.objects {
            doc.objects.entry(child_id).or_insert(child_obj);
        }
    }
    Ok(())
}

fn is_signature_dictionary(dict: &Dictionary) -> bool {
    dict.get(b"Type")
        .ok()
        .and_then(|o| o.as_name_str().ok())
        == Some("Sig")
        || dict.has(b"ByteRange")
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

fn aes256_cbc_decrypt_pkcs7(key: &[u8; 32], iv_and_ct: &[u8]) -> Result<Vec<u8>, String> {
    if iv_and_ct.len() < 16 {
        return Ok(Vec::new());
    }
    if iv_and_ct.len() == 16 {
        return Ok(Vec::new());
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
    if iv_and_ct.len() <= 16 {
        return Ok(Vec::new());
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

fn verify_legacy_user_password(
    file_key: &[u8],
    u_val: &[u8],
    id0: &[u8],
    rev: i64,
) -> bool {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum CipherKind {
    Rc4,
    Aes128,
    Aes256,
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

fn get_bytes_entry(dict: &Dictionary, key: &[u8]) -> Option<Vec<u8>> {
    match dict.get(key).ok()? {
        Object::String(b, _) => Some(b.clone()),
        _ => None,
    }
}

fn get_trailer_id0(doc: &Document) -> Vec<u8> {
    if let Ok(id_obj) = doc.trailer.get(b"ID") {
        let arr_opt = match id_obj {
            Object::Array(a) => Some(a),
            Object::Reference(rid) => doc.get_object(*rid).ok().and_then(|o| o.as_array().ok()),
            _ => None,
        };
        if let Some(arr) = arr_opt {
            if let Some(Object::String(b, _)) = arr.first() {
                return b.clone();
            }
        }
    }
    Vec::new()
}

pub fn inspect_encryption_info(bytes: &[u8]) -> Result<PdfEncryptionInfo, String> {
    let doc = load_document_preserving_objstm(bytes)?;
    if !doc.is_encrypted() {
        return Ok(PdfEncryptionInfo {
            is_encrypted: false,
            version: 0,
            revision: 0,
            key_bits: 0,
            has_user_password: false,
            permissions: PdfPermissionsDto::default(),
        });
    }
    let (_, enc) = resolve_encrypt_dict(&doc)
        .ok_or_else(|| "Encrypted PDF missing /Encrypt dictionary".to_string())?;
    let v = enc.get(b"V").ok().and_then(|o| o.as_i64().ok()).unwrap_or(0);
    let r = enc.get(b"R").ok().and_then(|o| o.as_i64().ok()).unwrap_or(0);
    let len = enc
        .get(b"Length")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(if v >= 5 { 256 } else if v == 4 { 128 } else { 40 });
    let p = enc.get(b"P").ok().and_then(|o| o.as_i64().ok()).unwrap_or(-4) as i32;
    let encrypt_metadata = enc
        .get(b"EncryptMetadata")
        .ok()
        .and_then(|o| o.as_bool().ok())
        .unwrap_or(true);

    // Check whether empty string "" unlocks as the User password (owner-only restriction PDF)
    let empty_unlocks_user = if v == 5 && (r == 5 || r == 6) {
        matches!(
            try_recover_file_key_r5_r6_with_role(enc, r, b""),
            Some((_, MatchedPasswordRole::User))
        )
    } else if (1..=4).contains(&v) {
        if let (Some(u_val), Some(o_val)) = (get_bytes_entry(enc, b"U"), get_bytes_entry(enc, b"O"))
        {
            let id0 = get_trailer_id0(&doc);
            let key_len_bytes = ((len as usize) / 8).clamp(5, 16);
            let fk = compute_legacy_file_key(
                b"",
                &o_val,
                p,
                &id0,
                r,
                key_len_bytes,
                encrypt_metadata,
            );
            verify_legacy_user_password(&fk, &u_val, &id0, r)
        } else {
            false
        }
    } else {
        false
    };

    Ok(PdfEncryptionInfo {
        is_encrypted: true,
        version: v,
        revision: r,
        key_bits: len,
        has_user_password: !empty_unlocks_user,
        permissions: PdfPermissionsDto::from_pdf_p_flags(p),
    })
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
            if !bytes.is_empty() {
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
            // ISO 32000-1 §7.6.1 & §12.8.1: /Contents inside a /Type /Sig dictionary is NEVER encrypted.
            let skip_sig_contents = is_signature_dictionary(dict);
            for (key, val) in dict.iter_mut() {
                if skip_sig_contents && key.as_slice() == b"Contents" {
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
            let skip_sig_contents = is_signature_dictionary(&stream.dict);
            for (key, val) in stream.dict.iter_mut() {
                if skip_sig_contents && key.as_slice() == b"Contents" {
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
            if !is_xref && (!is_metadata || encrypt_metadata) && !stream.content.is_empty() {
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

fn detect_v4_cipher(enc: &Dictionary, filter_key: &[u8]) -> CipherKind {
    let cf_name = enc
        .get(filter_key)
        .ok()
        .and_then(|o| o.as_name_str().ok())
        .unwrap_or("StdCF");
    if let Ok(Object::Dictionary(cf_dict)) = enc.get(b"CF") {
        if let Ok(Object::Dictionary(entry)) = cf_dict.get(cf_name.as_bytes()) {
            if let Ok(cfm) = entry.get(b"CFM").and_then(|o| o.as_name_str()) {
                return match cfm {
                    "AESV3" => CipherKind::Aes256,
                    "AESV2" => CipherKind::Aes128,
                    _ => CipherKind::Rc4,
                };
            }
        }
    }
    CipherKind::Rc4
}

fn try_recover_file_key_r5_r6_with_role(
    enc: &Dictionary,
    rev: i64,
    password: &[u8],
) -> Option<([u8; 32], MatchedPasswordRole)> {
    let u_val = get_bytes_entry(enc, b"U")?;
    let o_val = get_bytes_entry(enc, b"O")?;
    let ue_val = get_bytes_entry(enc, b"UE")?;
    let oe_val = get_bytes_entry(enc, b"OE")?;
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

    // 1. Test Owner password first when non-empty (so identical user+owner passwords or explicit owner unlock keep Owner role)
    if !pwd.is_empty() {
        let o_hash = hash_fn(pwd, &o_val[32..40], &u_val[0..48]);
        if o_hash[..] == o_val[0..32] {
            let o_key = hash_fn(pwd, &o_val[40..48], &u_val[0..48]);
            if let Ok(fk) = aes256_cbc_decrypt_nopad(&o_key, &zero_iv, &oe_val[0..32]) {
                if fk.len() == 32 {
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&fk);
                    return Some((arr, MatchedPasswordRole::Owner));
                }
            }
        }
    }

    // 2. Test User password
    let u_hash = hash_fn(pwd, &u_val[32..40], &[]);
    if u_hash[..] == u_val[0..32] {
        let u_key = hash_fn(pwd, &u_val[40..48], &[]);
        if let Ok(fk) = aes256_cbc_decrypt_nopad(&u_key, &zero_iv, &ue_val[0..32]) {
            if fk.len() == 32 {
                let mut arr = [0u8; 32];
                arr.copy_from_slice(&fk);
                return Some((arr, MatchedPasswordRole::User));
            }
        }
    }

    // 3. Test Owner password for empty password edge case
    if pwd.is_empty() {
        let o_hash = hash_fn(pwd, &o_val[32..40], &u_val[0..48]);
        if o_hash[..] == o_val[0..32] {
            let o_key = hash_fn(pwd, &o_val[40..48], &u_val[0..48]);
            if let Ok(fk) = aes256_cbc_decrypt_nopad(&o_key, &zero_iv, &oe_val[0..32]) {
                if fk.len() == 32 {
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&fk);
                    return Some((arr, MatchedPasswordRole::Owner));
                }
            }
        }
    }

    None
}

/// Loads a PDF from memory and decrypts it cleanly if encrypted (supports RC4, AES-128, AES-256 R=5/6),
/// including PDF 1.5+ compressed `/Type /ObjStm` streams and ISO 32000-1 `/Type /Sig` exemptions.
pub fn load_pdf_decrypted(
    bytes: &[u8],
    password: Option<&str>,
) -> Result<(Document, Option<EncryptionContext>), String> {
    let mut doc = load_document_preserving_objstm(bytes)?;
    if !doc.is_encrypted() {
        unpack_deferred_object_streams(&mut doc)?;
        return Ok((doc, None));
    }

    let (enc_id_opt, enc_dict) = {
        let (id_opt, d) = resolve_encrypt_dict(&doc)
            .ok_or_else(|| "ENCRYPTED_PDF: Missing /Encrypt dictionary".to_string())?;
        (id_opt, d.clone())
    };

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

    let v = enc_dict.get(b"V").ok().and_then(|o| o.as_i64().ok()).unwrap_or(0);
    let r = enc_dict.get(b"R").ok().and_then(|o| o.as_i64().ok()).unwrap_or(0);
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

    // Candidate passwords: caller-supplied password first, then empty password (for owner-only PDFs)
    let mut candidates: Vec<String> = Vec::new();
    if let Some(pwd) = password {
        candidates.push(pwd.to_string());
    }
    if candidates.iter().all(|c| !c.is_empty()) {
        candidates.push(String::new());
    }

    let (file_key, matched_password, matched_role, has_user_password, str_cipher, stm_cipher): (
        Vec<u8>,
        String,
        MatchedPasswordRole,
        bool,
        CipherKind,
        CipherKind,
    ) = if v == 5 && (r == 5 || r == 6) {
        let empty_unlocks_user = matches!(
            try_recover_file_key_r5_r6_with_role(&enc_dict, r, b""),
            Some((_, MatchedPasswordRole::User))
        );
        let mut found = None;
        for cand in &candidates {
            if let Some((fk, role)) =
                try_recover_file_key_r5_r6_with_role(&enc_dict, r, cand.as_bytes())
            {
                let effective_role = if cand.is_empty() && empty_unlocks_user {
                    MatchedPasswordRole::EmptyUserOwnerOnly
                } else {
                    role
                };
                found = Some((fk.to_vec(), cand.clone(), effective_role));
                break;
            }
        }
        let (fk, used, role) = found.ok_or_else(|| {
            "ENCRYPTED_PDF: Password required or incorrect password".to_string()
        })?;
        (
            fk,
            used,
            role,
            !empty_unlocks_user,
            CipherKind::Aes256,
            CipherKind::Aes256,
        )
    } else if (1..=4).contains(&v) {
        let u_val = get_bytes_entry(&enc_dict, b"U")
            .ok_or_else(|| "ENCRYPTED_PDF: Missing /U entry".to_string())?;
        let o_val = get_bytes_entry(&enc_dict, b"O")
            .ok_or_else(|| "ENCRYPTED_PDF: Missing /O entry".to_string())?;
        let id0 = get_trailer_id0(&doc);
        let key_bits = enc_dict
            .get(b"Length")
            .ok()
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(if v == 1 { 40 } else { 128 }) as usize;
        let key_len_bytes = (key_bits / 8).clamp(5, 16);

        let empty_fk = compute_legacy_file_key(
            b"",
            &o_val,
            p_flags,
            &id0,
            r,
            key_len_bytes,
            encrypt_metadata,
        );
        let empty_unlocks_user = verify_legacy_user_password(&empty_fk, &u_val, &id0, r);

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
                let role = if cand.is_empty() && empty_unlocks_user {
                    MatchedPasswordRole::EmptyUserOwnerOnly
                } else {
                    MatchedPasswordRole::User
                };
                found = Some((fk, cand.clone(), role));
                break;
            }
            // Try as owner password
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
                found = Some((fk_owner, cand.clone(), MatchedPasswordRole::Owner));
                break;
            }
        }
        let (fk, used, role) = found.ok_or_else(|| {
            "ENCRYPTED_PDF: Password required or incorrect password".to_string()
        })?;
        let (sc, stmc) = if v == 4 {
            (
                detect_v4_cipher(&enc_dict, b"StrF"),
                detect_v4_cipher(&enc_dict, b"StmF"),
            )
        } else {
            (CipherKind::Rc4, CipherKind::Rc4)
        };
        (fk, used, role, !empty_unlocks_user, sc, stmc)
    } else {
        return Err(format!(
            "ENCRYPTED_PDF: Unsupported PDF encryption V={v} R={r}"
        ));
    };

    // Decrypt every object except /Encrypt dictionary (deferred /ObjStm streams are decrypted here!)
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

    // Now that `/ObjStm` streams are decrypted, decompress and unpack their contained objects
    // (per ISO 32000-1 §7.6.1, objects inside an ObjectStream are NOT individually encrypted).
    unpack_deferred_object_streams(&mut doc)?;

    // Remove /Encrypt from trailer and delete encrypt object so `Document` is cleanly decrypted
    doc.trailer.remove(b"Encrypt");
    if let Some(enc_id) = enc_id_opt {
        doc.objects.remove(&enc_id);
    }

    Ok((
        doc,
        Some(EncryptionContext {
            was_encrypted: true,
            password_used: matched_password,
            matched_role,
            has_user_password,
            permissions: PdfPermissionsDto::from_pdf_p_flags(p_flags),
            encrypt_metadata,
        }),
    ))
}

fn encrypt_object_aes256(obj: &mut Object, file_key: &[u8; 32], encrypt_metadata: bool) {
    match obj {
        Object::String(bytes, fmt) => {
            if !bytes.is_empty() {
                *bytes = aes256_cbc_encrypt_pkcs7(file_key, bytes);
                *fmt = StringFormat::Hexadecimal;
            }
        }
        Object::Array(arr) => {
            for item in arr {
                encrypt_object_aes256(item, file_key, encrypt_metadata);
            }
        }
        Object::Dictionary(dict) => {
            let skip_sig_contents = is_signature_dictionary(dict);
            for (key, val) in dict.iter_mut() {
                if skip_sig_contents && key.as_slice() == b"Contents" {
                    continue;
                }
                encrypt_object_aes256(val, file_key, encrypt_metadata);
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
            let skip_sig_contents = is_signature_dictionary(&stream.dict);
            for (key, val) in stream.dict.iter_mut() {
                if skip_sig_contents && key.as_slice() == b"Contents" {
                    continue;
                }
                encrypt_object_aes256(val, file_key, encrypt_metadata);
            }
            if !is_xref && (!is_metadata || encrypt_metadata) && !stream.content.is_empty() {
                let encrypted = aes256_cbc_encrypt_pkcs7(file_key, &stream.content);
                stream.set_content(encrypted);
            }
        }
        _ => {}
    }
}

/// Encrypts a decrypted `lopdf::Document` in-place using ISO 32000-2 AES-256 (V=5, R=6).
pub fn encrypt_document_aes256(
    doc: &mut Document,
    user_password: &str,
    owner_password: &str,
    permissions: &PdfPermissionsDto,
) -> Result<(), String> {
    encrypt_document_aes256_with_metadata(doc, user_password, owner_password, permissions, true)
}

pub fn encrypt_document_aes256_with_metadata(
    doc: &mut Document,
    user_password: &str,
    owner_password: &str,
    permissions: &PdfPermissionsDto,
    encrypt_metadata: bool,
) -> Result<(), String> {
    if doc.is_encrypted() {
        return Err("Document is already encrypted; decrypt first".into());
    }

    let owner_eff = if owner_password.is_empty() {
        user_password
    } else {
        owner_password
    };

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
    let u_hash = compute_hash_2b(user_password.as_bytes(), &u_val_salt, &[]);
    let mut u_entry = Vec::with_capacity(48);
    u_entry.extend_from_slice(&u_hash);
    u_entry.extend_from_slice(&u_val_salt);
    u_entry.extend_from_slice(&u_key_salt);

    let u_enc_key = compute_hash_2b(user_password.as_bytes(), &u_key_salt, &[]);
    let ue_entry = aes256_cbc_encrypt_nopad(&u_enc_key, &zero_iv, &file_key)?;

    // O (48 bytes) & OE (32 bytes)
    let o_hash = compute_hash_2b(owner_eff.as_bytes(), &o_val_salt, &u_entry);
    let mut o_entry = Vec::with_capacity(48);
    o_entry.extend_from_slice(&o_hash);
    o_entry.extend_from_slice(&o_val_salt);
    o_entry.extend_from_slice(&o_key_salt);

    let o_enc_key = compute_hash_2b(owner_eff.as_bytes(), &o_key_salt, &u_entry);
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

    // Encrypt all existing objects before inserting /Encrypt dictionary
    let obj_ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    for oid in obj_ids {
        if let Some(obj) = doc.objects.get_mut(&oid) {
            encrypt_object_aes256(obj, &file_key, encrypt_metadata);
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

    // AES-256 V=5 R=6 requires PDF 1.7+ (or 2.0)
    if doc.version.as_str() < "1.7" {
        doc.version = "1.7".to_string();
    }

    Ok(())
}

fn generate_ephemeral_owner_password() -> String {
    let mut raw = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut raw);
    raw.iter().map(|b| format!("{b:02x}")).collect()
}

/// Helper to re-encrypt `doc` if it originally had encryption and preservation is desired.
/// Preserves Owner-only restrictions (empty user password + non-empty owner password),
/// `EncryptMetadata` flag, and full permission bits without silently stripping or locking users out.
pub fn reencrypt_if_needed(
    doc: &mut Document,
    ctx: Option<&EncryptionContext>,
    preserve_encryption: bool,
) -> Result<(), String> {
    if preserve_encryption {
        if let Some(c) = ctx {
            if c.was_encrypted {
                let (user_pw, owner_pw): (String, String) = if !c.has_user_password {
                    // Owner-only restriction PDF: keep user password empty so viewing remains open,
                    // while preserving owner password (or strong random owner password) to enforce permissions.
                    let owner = if !c.password_used.is_empty() {
                        c.password_used.clone()
                    } else {
                        generate_ephemeral_owner_password()
                    };
                    (String::new(), owner)
                } else {
                    match c.matched_role {
                        MatchedPasswordRole::User => (
                            c.password_used.clone(),
                            generate_ephemeral_owner_password(),
                        ),
                        MatchedPasswordRole::Owner | MatchedPasswordRole::EmptyUserOwnerOnly => {
                            (c.password_used.clone(), c.password_used.clone())
                        }
                    }
                };

                encrypt_document_aes256_with_metadata(
                    doc,
                    &user_pw,
                    &owner_pw,
                    &c.permissions,
                    c.encrypt_metadata,
                )?;
            }
        }
    }
    Ok(())
}

pub fn encrypt_pdf_buffer(bytes: &[u8], opts: &PdfEncryptOptions) -> Result<Vec<u8>, String> {
    if opts.user_password.is_empty() && opts.owner_password.is_empty() {
        return Err("At least one of userPassword or ownerPassword must be provided".into());
    }
    let (mut doc, _) = load_pdf_decrypted(bytes, opts.current_password.as_deref())?;
    doc.compress();
    encrypt_document_aes256(
        &mut doc,
        &opts.user_password,
        &opts.owner_password,
        &opts.permissions,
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

        // User password decrypts cleanly
        let (doc_u, ctx_u) = load_pdf_decrypted(&encrypted, Some("mật-khẩu-123")).unwrap();
        assert!(!doc_u.is_encrypted());
        assert!(ctx_u.unwrap().was_encrypted);
        let p1 = *doc_u.get_pages().get(&1).unwrap();
        let content = String::from_utf8_lossy(&doc_u.get_page_content(p1).unwrap()).to_string();
        assert!(content.contains("Secret Contract 2026"));

        // Owner password also decrypts cleanly
        let (doc_o, ctx_o) = load_pdf_decrypted(&encrypted, Some("chủ-sở-hữu-999")).unwrap();
        assert!(!doc_o.is_encrypted());
        assert_eq!(ctx_o.unwrap().matched_role, MatchedPasswordRole::Owner);
    }

    #[test]
    fn test_encrypted_pdf_15_objstm_and_sig_contents_preserved() {
        use flate2::write::ZlibEncoder;
        use flate2::Compression;
        use std::io::Write;

        let plain = build_test_pdf(&["ObjStm Regression"]);
        let mut doc = Document::load_mem(&plain).unwrap();
        doc.version = "1.5".to_string();

        // Add a /Type /Sig dictionary whose /Contents MUST remain unencrypted per ISO 32000-1
        let sig_raw = b"\x30\x82\x01\x02MOCK_CMS_SIG_UNENCRYPTED".to_vec();
        let mut sig_dict = Dictionary::new();
        sig_dict.set("Type", Object::Name(b"Sig".to_vec()));
        sig_dict.set("Filter", Object::Name(b"Adobe.PPKLite".to_vec()));
        sig_dict.set(
            "Contents",
            Object::String(sig_raw.clone(), StringFormat::Hexadecimal),
        );
        sig_dict.set(
            "ByteRange",
            Object::Array(vec![0.into(), 10.into(), 50.into(), 10.into()]),
        );
        let sig_id = doc.add_object(Object::Dictionary(sig_dict));

        // Build a real PDF 1.5 /Type /ObjStm containing an indirect Info dictionary (object 999 0)
        let info_obj_body = b"<</Title (Encrypted ObjStm Title) /Author (MinPDF Test)>>";
        let header = "999 0 ";
        let mut objstm_plain = Vec::new();
        objstm_plain.extend_from_slice(header.as_bytes());
        objstm_plain.extend_from_slice(info_obj_body);
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&objstm_plain).unwrap();
        let compressed_objstm = encoder.finish().unwrap();

        let mut objstm_dict = Dictionary::new();
        // Use same-length placeholder name so lopdf's writer emits the stream, then patch to `/ObjStm    `
        objstm_dict.set("Type", Object::Name(b"FakeObjStm".to_vec()));
        objstm_dict.set("N", Object::Integer(1));
        objstm_dict.set("First", Object::Integer(header.len() as i64));
        objstm_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
        let objstm_stream = lopdf::Stream::new(objstm_dict, compressed_objstm);
        doc.add_object(Object::Stream(objstm_stream));
        doc.trailer.set("Info", Object::Reference((999, 0)));

        // Encrypt the whole document using AES-256 R=6 (this encrypts the /ObjStm stream but exempts /Sig /Contents)
        encrypt_document_aes256(
            &mut doc,
            "open123",
            "owner456",
            &PdfPermissionsDto::default(),
        )
        .unwrap();

        // Confirm /Sig /Contents remained unencrypted in the encrypted doc
        let enc_sig_contents = doc
            .get_object(sig_id)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Contents")
            .unwrap()
            .as_str()
            .unwrap()
            .to_vec();
        assert_eq!(
            enc_sig_contents, sig_raw,
            "/Type /Sig /Contents must NEVER be encrypted per ISO 32000-1"
        );

        let mut encrypted_bytes = Vec::new();
        doc.save_to(&mut encrypted_bytes).unwrap();
        // Patch `/FakeObjStm` -> `/ObjStm    ` (identical 11-byte length preserves all xref offsets)
        let needle = b"/FakeObjStm";
        let patch_pos = encrypted_bytes
            .windows(needle.len())
            .position(|w| w == needle)
            .expect("FakeObjStm marker written");
        encrypted_bytes[patch_pos..patch_pos + needle.len()].copy_from_slice(b"/ObjStm    ");

        // Decrypt via load_pdf_decrypted -> MUST recover compressed object (999, 0) AND keep /Sig /Contents intact
        let (decrypted_doc, _) = load_pdf_decrypted(&encrypted_bytes, Some("open123")).unwrap();
        let recovered_info = decrypted_doc
            .get_object((999, 0))
            .expect("Compressed object inside encrypted /ObjStm must be recovered!")
            .as_dict()
            .unwrap();
        assert_eq!(
            recovered_info.get(b"Title").unwrap().as_str().unwrap(),
            b"Encrypted ObjStm Title"
        );
        let dec_sig_contents = decrypted_doc
            .get_object(sig_id)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Contents")
            .unwrap()
            .as_str()
            .unwrap()
            .to_vec();
        assert_eq!(dec_sig_contents, sig_raw);
    }

    #[test]
    fn test_owner_only_reencrypt_preserves_empty_user_password_and_permissions() {
        let plain = build_test_pdf(&["Owner Restricted"]);
        let opts = PdfEncryptOptions {
            user_password: String::new(),
            owner_password: "admin-secret".into(),
            permissions: PdfPermissionsDto {
                print: false,
                copy: false,
                modify: false,
                ..PdfPermissionsDto::default()
            },
            current_password: None,
        };
        let encrypted = encrypt_pdf_buffer(&plain, &opts).unwrap();
        let info = inspect_encryption_info(&encrypted).unwrap();
        assert!(info.is_encrypted);
        assert!(!info.has_user_password);
        assert!(!info.permissions.print);
        assert!(!info.permissions.copy);

        // Open without password (as viewer does), then reencrypt_if_needed
        let (mut doc, ctx) = load_pdf_decrypted(&encrypted, None).unwrap();
        let ctx_ref = ctx.as_ref().unwrap();
        assert_eq!(ctx_ref.matched_role, MatchedPasswordRole::EmptyUserOwnerOnly);
        reencrypt_if_needed(&mut doc, ctx.as_ref(), true).unwrap();

        let mut resaved = Vec::new();
        doc.save_to(&mut resaved).unwrap();
        let info2 = inspect_encryption_info(&resaved).unwrap();
        assert!(info2.is_encrypted);
        assert!(!info2.has_user_password, "User must still be able to open without password");
        assert!(!info2.permissions.print, "Print restriction must be preserved");
        assert!(!info2.permissions.copy, "Copy restriction must be preserved");
        // Must still decrypt cleanly with None
        assert!(load_pdf_decrypted(&resaved, None).is_ok());
    }
}
