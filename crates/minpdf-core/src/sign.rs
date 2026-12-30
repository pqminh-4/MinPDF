use crate::annotations::{normalize_box, visual_rect_to_pdf_rect};
use crate::crypto::load_pdf_decrypted;
use crate::security::{decode_pdf_string_bytes, encode_pdf_unicode};
use cms::builder::{create_signing_time_attribute, SignedDataBuilder, SignerInfoBuilder};
use cms::cert::CertificateChoices;
use cms::content_info::ContentInfo;
use cms::signed_data::{EncapsulatedContentInfo, SignedData, SignerIdentifier};
use const_oid::db::rfc5911::{ID_DATA, ID_MESSAGE_DIGEST, ID_SIGNED_DATA};
use const_oid::db::rfc5912::{
    ECDSA_WITH_SHA_256, ID_EC_PUBLIC_KEY, ID_SHA_256, ID_SHA_384, ID_SHA_512, RSA_ENCRYPTION,
    SHA_256_WITH_RSA_ENCRYPTION, SHA_384_WITH_RSA_ENCRYPTION, SHA_512_WITH_RSA_ENCRYPTION,
};
use const_oid::ObjectIdentifier;
use der::asn1::{OctetString, SetOfVec};
use der::{Decode, Encode};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use p12_keystore::{Certificate as P12Cert, KeyStore, KeyStoreEntry, PrivateKeyChain};
use pkcs8::{DecodePrivateKey, EncodePrivateKey};
use rand::RngCore;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs1v15::{
    Signature as RsaSignature, SigningKey as RsaSigningKey, VerifyingKey as RsaVerifyingKey,
};
use rsa::{RsaPrivateKey, RsaPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha384, Sha512};
use signature::Verifier;
use spki::{AlgorithmIdentifierOwned, DecodePublicKey, EncodePublicKey, SubjectPublicKeyInfoOwned};
use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::str::FromStr;
use std::time::{Duration, SystemTime};
use x509_cert::attr::{Attribute, AttributeValue};
use x509_cert::builder::{Builder, CertificateBuilder, Profile};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::time::Validity;
use x509_cert::Certificate;

/// 16 KiB raw DER buffer = 32,768 hex chars inside `/Contents <...>` (fits CMS + full CA chain + TSA).
const SIG_CONTENTS_HEX_LEN: usize = 32_768;
const BYTERANGE_PLACEHOLDER: &str = "[0000000000 0000000000 0000000000 0000000000]";
/// RFC 5035 / ETSI EN 319 142-1 (PAdES-B-B) `id-aa-signingCertificateV2`.
const OID_SIGNING_CERT_V2: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.16.2.47");
const OID_ECDSA_WITH_SHA_384: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.3");
const OID_SECP384R1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.132.0.34");
const OID_SUBJECT_KEY_IDENTIFIER: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.14");
const OID_KEY_USAGE: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.15");
const OID_BASIC_CONSTRAINTS: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.19");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SigningKeyAlgorithm {
    Rsa2048,
    EcdsaP256,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SigningIdentity {
    pub cert_der: Vec<u8>,
    pub chain_der: Vec<Vec<u8>>,
    pub private_key_pkcs8_der: Vec<u8>,
    pub subject_cn: String,
    pub issuer_cn: String,
    pub serial_hex: String,
    pub not_before: String,
    pub not_after: String,
    pub algorithm: String,
    pub is_self_signed: bool,
    pub fingerprint_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SignatureVerificationStatus {
    /// Cryptographically valid CMS/PAdES signature anchored in the OS Trusted Root Store, unexpired, covering the whole PDF.
    TrustedValid,
    /// Cryptographically valid CMS/PAdES signature covering the whole PDF, signed by a self-signed certificate.
    SelfSignedValid,
    /// Cryptographically valid CMS/PAdES signature with CA-issued cert whose root is NOT trusted by the OS root store or missing chain.
    UnverifiedIssuer,
    /// Cryptographically valid CMS/PAdES signature, but the signer or issuer certificate is expired / not yet valid.
    Expired,
    /// Cryptographically valid for its signed revision, but incremental bytes were appended afterward.
    ModifiedAfterSigning,
    /// Container is not a valid RFC 5652 CMS SignedData (e.g., legacy local envelope).
    LegacyUnverified,
    /// ByteRange Shadow Attack, tampered digest, broken X.509 chain, or failed RSA/ECDSA cryptographic verification.
    Invalid,
}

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
    pub verification_status: SignatureVerificationStatus,
    pub verification_detail: String,
    pub cert_subject: String,
    pub cert_issuer: String,
    pub cert_serial_number: String,
    pub cert_valid_from: String,
    pub cert_valid_to: String,
    pub cert_algorithm: String,
    pub cert_fingerprint_sha256: String,
    pub cert_self_signed: bool,
    pub cert_chain_verified: bool,
    pub cert_chain_length: usize,
    pub cert_expired: bool,
    #[serde(default)]
    pub cert_trusted_by_os: bool,
}

fn deref<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Object> {
    match obj {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    }
}

fn escape_rfc4514_value(s: &str) -> String {
    let trimmed = s.trim();
    let mut out = String::with_capacity(trimmed.len() + 8);
    let chars: Vec<char> = trimmed.chars().collect();
    for (i, &ch) in chars.iter().enumerate() {
        let needs_escape = matches!(ch, ',' | '+' | '"' | '\\' | '<' | '>' | ';' | '=')
            || (i == 0 && (ch == ' ' || ch == '#'))
            || (i + 1 == chars.len() && ch == ' ');
        if needs_escape {
            out.push('\\');
        }
        out.push(ch);
    }
    if out.is_empty() {
        "MinPDF Signer".to_string()
    } else {
        out
    }
}

fn extract_cn_from_name(name: &Name) -> String {
    let full = name.to_string();
    let mut cn = None;
    let mut org = None;
    for part in full.split(',') {
        let t = part.trim();
        if let Some(rest) = t.strip_prefix("CN=").or_else(|| t.strip_prefix("cn=")) {
            cn = Some(rest.to_string());
        } else if let Some(rest) = t.strip_prefix("O=").or_else(|| t.strip_prefix("o=")) {
            org = Some(rest.to_string());
        }
    }
    match (cn, org) {
        (Some(c), Some(o)) if c != o => format!("{c} ({o})"),
        (Some(c), _) => c,
        _ => full,
    }
}

fn format_fingerprint_colon(hex_upper: &str) -> String {
    let mut out = String::with_capacity(hex_upper.len() + hex_upper.len() / 2);
    for (i, ch) in hex_upper.chars().enumerate() {
        if i > 0 && i % 2 == 0 {
            out.push(':');
        }
        out.push(ch);
    }
    out
}

fn describe_spki_algorithm(cert: &Certificate) -> String {
    let oid = cert.tbs_certificate.subject_public_key_info.algorithm.oid;
    if oid == RSA_ENCRYPTION {
        if let Ok(spki_der) = cert.tbs_certificate.subject_public_key_info.to_der() {
            if let Ok(pk) = RsaPublicKey::from_public_key_der(&spki_der) {
                return format!("RSA-{}", rsa::traits::PublicKeyParts::size(&pk) * 8);
            }
        }
        "RSA".to_string()
    } else if oid == ID_EC_PUBLIC_KEY {
        let is_p384 = cert
            .tbs_certificate
            .subject_public_key_info
            .algorithm
            .parameters
            .as_ref()
            .and_then(|p| p.decode_as::<ObjectIdentifier>().ok())
            == Some(OID_SECP384R1);
        if is_p384 {
            "ECDSA-P384".to_string()
        } else {
            "ECDSA-P256".to_string()
        }
    } else {
        oid.to_string()
    }
}

fn build_identity_from_cert_and_key(
    cert_der: Vec<u8>,
    chain_der: Vec<Vec<u8>>,
    private_key_pkcs8_der: Vec<u8>,
) -> Result<SigningIdentity, String> {
    let cert = Certificate::from_der(&cert_der)
        .map_err(|e| format!("Invalid X.509 certificate DER: {e}"))?;
    let subject_cn = extract_cn_from_name(&cert.tbs_certificate.subject);
    let issuer_cn = extract_cn_from_name(&cert.tbs_certificate.issuer);
    let serial_hex = bytes_to_hex_upper(cert.tbs_certificate.serial_number.as_bytes());
    let not_before = cert.tbs_certificate.validity.not_before.to_string();
    let not_after = cert.tbs_certificate.validity.not_after.to_string();
    let algorithm = describe_spki_algorithm(&cert);
    let is_self_signed = cert.tbs_certificate.subject == cert.tbs_certificate.issuer;
    let fingerprint_sha256 = format_fingerprint_colon(&compute_document_sha256_hex(&cert_der));

    Ok(SigningIdentity {
        cert_der,
        chain_der,
        private_key_pkcs8_der,
        subject_cn,
        issuer_cn,
        serial_hex,
        not_before,
        not_after,
        algorithm,
        is_self_signed,
        fingerprint_sha256,
    })
}

/// Generates a real pure-Rust self-signed X.509 v3 PDF document signing certificate
/// (RSA-2048 or ECDSA-P256) with `DigitalSignature | NonRepudiation` KeyUsage.
pub fn generate_self_signed_identity(
    common_name: &str,
    org: &str,
    algo: SigningKeyAlgorithm,
    valid_days: u32,
) -> Result<SigningIdentity, String> {
    let cn_esc = escape_rfc4514_value(common_name);
    let dn_str = if org.trim().is_empty() {
        format!("CN={cn_esc},O=MinPDF Studio")
    } else {
        format!("CN={cn_esc},O={}", escape_rfc4514_value(org))
    };
    let subject =
        Name::from_str(&dn_str).map_err(|e| format!("Invalid X.509 Subject DN '{dn_str}': {e}"))?;

    let mut serial_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut serial_bytes);
    serial_bytes[0] &= 0x7F;
    serial_bytes[0] |= 0x01;
    let serial = SerialNumber::new(&serial_bytes)
        .map_err(|e| format!("Failed creating X.509 serial: {e}"))?;

    let secs = (valid_days.clamp(1, 3650) as u64) * 86_400;
    let validity = Validity::from_now(Duration::from_secs(secs))
        .map_err(|e| format!("Validity error: {e}"))?;
    let profile = Profile::Leaf {
        issuer: subject.clone(),
        enable_key_agreement: false,
        enable_key_encipherment: false,
    };

    let (cert, pkcs8_der) = match algo {
        SigningKeyAlgorithm::Rsa2048 => {
            let mut rng = rand::thread_rng();
            let priv_key = RsaPrivateKey::new(&mut rng, 2048)
                .map_err(|e| format!("RSA-2048 key generation failed: {e}"))?;
            let pkcs8 = priv_key
                .to_pkcs8_der()
                .map_err(|e| format!("PKCS#8 encode failed: {e}"))?
                .as_bytes()
                .to_vec();
            let pub_der = priv_key
                .to_public_key()
                .to_public_key_der()
                .map_err(|e| format!("SPKI encode failed: {e}"))?;
            let spki = SubjectPublicKeyInfoOwned::from_der(pub_der.as_bytes())
                .map_err(|e| format!("SPKI parse failed: {e}"))?;
            let signer = RsaSigningKey::<Sha256>::new(priv_key);
            let builder =
                CertificateBuilder::new(profile, serial, validity, subject, spki, &signer)
                    .map_err(|e| format!("CertificateBuilder init failed: {e}"))?;
            let cert = builder
                .build::<RsaSignature>()
                .map_err(|e| format!("Certificate signing failed: {e}"))?;
            (cert, pkcs8)
        }
        SigningKeyAlgorithm::EcdsaP256 => {
            let signing_key = p256::ecdsa::SigningKey::random(&mut rand::thread_rng());
            let pkcs8 = signing_key
                .to_pkcs8_der()
                .map_err(|e| format!("ECDSA PKCS#8 encode failed: {e}"))?
                .as_bytes()
                .to_vec();
            let pub_der = signing_key
                .verifying_key()
                .to_public_key_der()
                .map_err(|e| format!("ECDSA SPKI encode failed: {e}"))?;
            let spki = SubjectPublicKeyInfoOwned::from_der(pub_der.as_bytes())
                .map_err(|e| format!("ECDSA SPKI parse failed: {e}"))?;
            let builder =
                CertificateBuilder::new(profile, serial, validity, subject, spki, &signing_key)
                    .map_err(|e| format!("CertificateBuilder init failed: {e}"))?;
            let cert = builder
                .build::<p256::ecdsa::DerSignature>()
                .map_err(|e| format!("ECDSA certificate signing failed: {e}"))?;
            (cert, pkcs8)
        }
    };

    let cert_der = cert
        .to_der()
        .map_err(|e| format!("Certificate DER encoding failed: {e}"))?;
    build_identity_from_cert_and_key(cert_der, Vec::new(), pkcs8_der)
}

/// Exports a `SigningIdentity` as a password-protected PKCS#12 (`.p12` / `.pfx`) keystore.
pub fn export_identity_to_pkcs12(
    identity: &SigningIdentity,
    password: &str,
    alias: &str,
) -> Result<Vec<u8>, String> {
    let mut chain = Vec::with_capacity(1 + identity.chain_der.len());
    chain.push(
        P12Cert::from_der(&identity.cert_der)
            .map_err(|e| format!("Invalid leaf cert for PKCS#12 export: {e}"))?,
    );
    for ca_der in &identity.chain_der {
        if let Ok(c) = P12Cert::from_der(ca_der) {
            chain.push(c);
        }
    }
    let key_id: [u8; 20] = {
        let h = Sha256::digest(&identity.cert_der);
        let mut id = [0u8; 20];
        id.copy_from_slice(&h[..20]);
        id
    };
    let mut ks = KeyStore::new();
    let entry_alias = if alias.trim().is_empty() {
        &identity.subject_cn
    } else {
        alias.trim()
    };
    ks.add_entry(
        entry_alias,
        KeyStoreEntry::PrivateKeyChain(PrivateKeyChain::new(
            &identity.private_key_pkcs8_der,
            key_id,
            chain,
        )),
    );
    ks.writer(password)
        .write()
        .map_err(|e| format!("PKCS#12 export failed: {e}"))
}

/// Imports a real X.509 signing certificate + private key from a password-protected `.p12`/`.pfx` file.
pub fn import_pkcs12_identity(p12_bytes: &[u8], password: &str) -> Result<SigningIdentity, String> {
    let ks = KeyStore::from_pkcs12(p12_bytes, password).map_err(|e| {
        format!("Không thể mở chứng chỉ .p12/.pfx (sai mật khẩu hoặc tệp hỏng): {e}")
    })?;
    let (_, key_chain) = ks.private_key_chain().ok_or_else(|| {
        "PKCS#12 keystore does not contain a private key + certificate chain".to_string()
    })?;
    let certs = key_chain.chain();
    if certs.is_empty() {
        return Err("PKCS#12 private key entry has no X.509 certificate".to_string());
    }
    let leaf_der = certs[0].as_der().to_vec();
    let chain_der: Vec<Vec<u8>> = certs[1..].iter().map(|c| c.as_der().to_vec()).collect();

    // Normalize private key to PKCS#8 DER (handles raw PKCS#8, PKCS#1 RSA, and SEC1 ECDSA P-256).
    let raw_key = key_chain.key();
    let pkcs8_der = if RsaPrivateKey::from_pkcs8_der(raw_key).is_ok()
        || p256::ecdsa::SigningKey::from_pkcs8_der(raw_key).is_ok()
    {
        raw_key.to_vec()
    } else if let Ok(rsa_k) = RsaPrivateKey::from_pkcs1_der(raw_key) {
        rsa_k
            .to_pkcs8_der()
            .map_err(|e| format!("Failed converting PKCS#1 RSA key to PKCS#8: {e}"))?
            .as_bytes()
            .to_vec()
    } else if let Ok(sec1_k) = p256::SecretKey::from_sec1_der(raw_key) {
        p256::ecdsa::SigningKey::from(sec1_k)
            .to_pkcs8_der()
            .map_err(|e| format!("Failed converting SEC1 ECDSA key to PKCS#8: {e}"))?
            .as_bytes()
            .to_vec()
    } else {
        return Err(
            "Unsupported private key algorithm in PKCS#12 (supported: RSA-2048/3072/4096 and ECDSA P-256)"
                .to_string(),
        );
    };

    build_identity_from_cert_and_key(leaf_der, chain_der, pkcs8_der)
}

/// Builds a PAdES-B-B `signingCertificateV2` signed attribute (RFC 5035 / ETSI EN 319 142-1).
fn create_signing_cert_v2_attribute(leaf_cert_der: &[u8]) -> Result<Attribute, String> {
    let cert_hash = Sha256::digest(leaf_cert_der);
    // SigningCertificateV2 ::= SEQUENCE { certs SEQUENCE OF ESSCertIDv2 }
    // ESSCertIDv2 ::= SEQUENCE { certHash OCTET STRING } (default hashAlgorithm = SHA-256)
    let mut der_val = Vec::with_capacity(40);
    der_val.extend_from_slice(&[0x30, 0x26, 0x30, 0x24, 0x30, 0x22, 0x04, 0x20]);
    der_val.extend_from_slice(&cert_hash);

    let attr_val = AttributeValue::from_der(&der_val)
        .map_err(|e| format!("signingCertificateV2 DER error: {e}"))?;
    let mut values = SetOfVec::new();
    values
        .insert(attr_val)
        .map_err(|e| format!("signingCertificateV2 set error: {e}"))?;
    Ok(Attribute {
        oid: OID_SIGNING_CERT_V2,
        values,
    })
}

/// Builds a standards-compliant RFC 5652 CMS `SignedData` DER package (PAdES-B-B / `adbe.pkcs7.detached`)
/// signing the exact two `/ByteRange` slices with the identity's X.509 certificate & private key.
pub fn build_cms_signed_data_der(
    identity: &SigningIdentity,
    slice1: &[u8],
    slice2: &[u8],
    is_cades: bool,
) -> Result<Vec<u8>, String> {
    let leaf_cert = Certificate::from_der(&identity.cert_der)
        .map_err(|e| format!("Invalid signer X.509 certificate: {e}"))?;

    let mut hasher = Sha256::new();
    hasher.update(slice1);
    hasher.update(slice2);
    let content_digest = hasher.finalize();

    let digest_alg = AlgorithmIdentifierOwned {
        oid: ID_SHA_256,
        parameters: None,
    };
    let encap = EncapsulatedContentInfo {
        econtent_type: ID_DATA,
        econtent: None,
    };
    let sid = SignerIdentifier::IssuerAndSerialNumber(cms::cert::IssuerAndSerialNumber {
        issuer: leaf_cert.tbs_certificate.issuer.clone(),
        serial_number: leaf_cert.tbs_certificate.serial_number.clone(),
    });

    let mut sd_builder = SignedDataBuilder::new(&encap);
    sd_builder
        .add_digest_algorithm(digest_alg.clone())
        .map_err(|e| format!("CMS add_digest_algorithm failed: {e}"))?;
    sd_builder
        .add_certificate(CertificateChoices::Certificate(leaf_cert))
        .map_err(|e| format!("CMS add_certificate failed: {e}"))?;
    for ca_der in &identity.chain_der {
        if let Ok(ca_cert) = Certificate::from_der(ca_der) {
            let _ = sd_builder.add_certificate(CertificateChoices::Certificate(ca_cert));
        }
    }

    let signing_time_attr = create_signing_time_attribute()
        .map_err(|e| format!("CMS signingTime attribute error: {e}"))?;
    let cades_attr = if is_cades {
        Some(create_signing_cert_v2_attribute(&identity.cert_der)?)
    } else {
        None
    };

    if let Ok(rsa_priv) = RsaPrivateKey::from_pkcs8_der(&identity.private_key_pkcs8_der) {
        let signer = RsaSigningKey::<Sha256>::new(rsa_priv);
        let mut sib = SignerInfoBuilder::new(
            &signer,
            sid,
            digest_alg,
            &encap,
            Some(content_digest.as_slice()),
        )
        .map_err(|e| format!("CMS RSA SignerInfoBuilder error: {e}"))?;
        sib.add_signed_attribute(signing_time_attr)
            .map_err(|e| format!("CMS add signingTime error: {e}"))?;
        if let Some(ca) = cades_attr {
            sib.add_signed_attribute(ca)
                .map_err(|e| format!("CMS add signingCertificateV2 error: {e}"))?;
        }
        sd_builder
            .add_signer_info::<RsaSigningKey<Sha256>, RsaSignature>(sib)
            .map_err(|e| format!("CMS RSA signing failed: {e}"))?;
    } else if let Ok(ec_priv) =
        p256::ecdsa::SigningKey::from_pkcs8_der(&identity.private_key_pkcs8_der)
    {
        let mut sib = SignerInfoBuilder::new(
            &ec_priv,
            sid,
            digest_alg,
            &encap,
            Some(content_digest.as_slice()),
        )
        .map_err(|e| format!("CMS ECDSA SignerInfoBuilder error: {e}"))?;
        sib.add_signed_attribute(signing_time_attr)
            .map_err(|e| format!("CMS add signingTime error: {e}"))?;
        if let Some(ca) = cades_attr {
            sib.add_signed_attribute(ca)
                .map_err(|e| format!("CMS add signingCertificateV2 error: {e}"))?;
        }
        sd_builder
            .add_signer_info::<p256::ecdsa::SigningKey, p256::ecdsa::DerSignature>(sib)
            .map_err(|e| format!("CMS ECDSA signing failed: {e}"))?;
    } else {
        return Err("Signer private key is neither RSA nor ECDSA P-256 PKCS#8".to_string());
    }

    let content_info = sd_builder
        .build()
        .map_err(|e| format!("CMS SignedData build failed: {e}"))?;
    content_info
        .to_der()
        .map_err(|e| format!("CMS DER serialization failed: {e}"))
}

/// One-shot pure-Rust PKCS#7 / PAdES X.509 incremental signing helper:
/// prepares the incremental update, generates real CMS `SignedData` over exact ByteRange bytes,
/// and embeds the DER signature into `/Contents <...>`.
pub fn sign_pdf_with_identity(
    pdf_bytes: &[u8],
    req: &IncrementalSignRequestDto,
    identity: &SigningIdentity,
) -> Result<(Vec<u8>, PreparedIncrementalSigMeta), String> {
    let (prepared, meta) = prepare_incremental_signature(pdf_bytes, req)?;
    let [b0, b1, b2, b3] = meta.byte_range;
    let is_cades = req
        .sub_filter
        .as_deref()
        .is_none_or(|sf| sf.eq_ignore_ascii_case("ETSI.CAdES.detached"));
    let cms_der = build_cms_signed_data_der(
        identity,
        &prepared[b0..b0 + b1],
        &prepared[b2..b2 + b3],
        is_cades,
    )?;
    let signed_pdf = finalize_incremental_signature(
        &prepared,
        meta.contents_hex_offset,
        meta.contents_hex_len,
        &cms_der,
    )?;
    Ok((signed_pdf, meta))
}

/// Cryptographically verifies `child`'s X.509 `tbsCertificate` signature against `issuer`'s SPKI.
fn verify_x509_cert_signature(child: &Certificate, issuer: &Certificate) -> bool {
    let Ok(tbs_der) = child.tbs_certificate.to_der() else {
        return false;
    };
    let Ok(spki_der) = issuer.tbs_certificate.subject_public_key_info.to_der() else {
        return false;
    };
    let sig_bytes = child.signature.raw_bytes();
    let sig_oid = child.signature_algorithm.oid;
    let spki_oid = issuer.tbs_certificate.subject_public_key_info.algorithm.oid;

    if spki_oid == RSA_ENCRYPTION {
        let (Ok(pub_key), Ok(rsa_sig)) = (
            RsaPublicKey::from_public_key_der(&spki_der),
            RsaSignature::try_from(sig_bytes),
        ) else {
            return false;
        };
        if sig_oid == SHA_256_WITH_RSA_ENCRYPTION {
            RsaVerifyingKey::<Sha256>::new(pub_key)
                .verify(&tbs_der, &rsa_sig)
                .is_ok()
        } else if sig_oid == SHA_384_WITH_RSA_ENCRYPTION {
            RsaVerifyingKey::<Sha384>::new(pub_key)
                .verify(&tbs_der, &rsa_sig)
                .is_ok()
        } else if sig_oid == SHA_512_WITH_RSA_ENCRYPTION {
            RsaVerifyingKey::<Sha512>::new(pub_key)
                .verify(&tbs_der, &rsa_sig)
                .is_ok()
        } else {
            false
        }
    } else if spki_oid == ID_EC_PUBLIC_KEY && sig_oid == ECDSA_WITH_SHA_256 {
        let Ok(vk) = p256::ecdsa::VerifyingKey::from_public_key_der(&spki_der) else {
            return false;
        };
        if let Ok(der_sig) = p256::ecdsa::DerSignature::try_from(sig_bytes) {
            vk.verify(&tbs_der, &der_sig).is_ok()
        } else if let Ok(raw_sig) = p256::ecdsa::Signature::from_slice(sig_bytes) {
            vk.verify(&tbs_der, &raw_sig).is_ok()
        } else {
            false
        }
    } else if spki_oid == ID_EC_PUBLIC_KEY && sig_oid == OID_ECDSA_WITH_SHA_384 {
        let Ok(vk) = p384::ecdsa::VerifyingKey::from_public_key_der(&spki_der) else {
            return false;
        };
        if let Ok(der_sig) = p384::ecdsa::DerSignature::try_from(sig_bytes) {
            vk.verify(&tbs_der, &der_sig).is_ok()
        } else if let Ok(raw_sig) = p384::ecdsa::Signature::from_slice(sig_bytes) {
            vk.verify(&tbs_der, &raw_sig).is_ok()
        } else {
            false
        }
    } else {
        false
    }
}

/// Checks RFC 5280 §6.1.4(k)-(n) constraints for an issuer CA certificate:
/// BasicConstraints MUST have `cA = TRUE`, and if KeyUsage is present it MUST assert `keyCertSign`.
fn cert_is_authorized_ca(cert: &Certificate) -> bool {
    let Some(exts) = cert.tbs_certificate.extensions.as_ref() else {
        return false;
    };
    let mut has_ca_true = false;
    let mut key_usage_ok = true;

    for ext in exts {
        if ext.extn_id == OID_BASIC_CONSTRAINTS {
            if let Ok(bc) =
                x509_cert::ext::pkix::BasicConstraints::from_der(ext.extn_value.as_bytes())
            {
                has_ca_true = bc.ca;
            }
        } else if ext.extn_id == OID_KEY_USAGE {
            if let Ok(ku) = x509_cert::ext::pkix::KeyUsage::from_der(ext.extn_value.as_bytes()) {
                key_usage_ok = ku.0.contains(x509_cert::ext::pkix::KeyUsages::KeyCertSign);
            } else {
                key_usage_ok = false;
            }
        }
    }
    has_ca_true && key_usage_ok
}

fn extract_cert_ski(cert: &Certificate) -> Option<Vec<u8>> {
    let exts = cert.tbs_certificate.extensions.as_ref()?;
    for ext in exts {
        if ext.extn_id == OID_SUBJECT_KEY_IDENTIFIER {
            if let Ok(ski) = OctetString::from_der(ext.extn_value.as_bytes()) {
                return Some(ski.as_bytes().to_vec());
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn verify_windows_trust_store(leaf_der: &[u8], extra_certs_der: &[Vec<u8>]) -> bool {
    use windows::Win32::Security::Cryptography::{
        CertAddEncodedCertificateToStore, CertCloseStore, CertCreateCertificateContext,
        CertFreeCertificateChain, CertFreeCertificateContext, CertGetCertificateChain,
        CertOpenStore, CertVerifyCertificateChainPolicy, CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL,
        CERT_CHAIN_CONTEXT, CERT_CHAIN_PARA, CERT_CHAIN_POLICY_BASE, CERT_CHAIN_POLICY_PARA,
        CERT_CHAIN_POLICY_STATUS, CERT_OPEN_STORE_FLAGS, CERT_STORE_ADD_ALWAYS,
        CERT_STORE_PROV_MEMORY, PKCS_7_ASN_ENCODING, X509_ASN_ENCODING,
    };

    let encoding = X509_ASN_ENCODING | PKCS_7_ASN_ENCODING;
    unsafe {
        let leaf_ctx = CertCreateCertificateContext(encoding, leaf_der);
        if leaf_ctx.is_null() {
            return false;
        }

        let mem_store = CertOpenStore(
            CERT_STORE_PROV_MEMORY,
            encoding,
            None,
            CERT_OPEN_STORE_FLAGS(0),
            None,
        )
        .ok();

        if let Some(store) = mem_store {
            for der in extra_certs_der {
                let _ = CertAddEncodedCertificateToStore(
                    Some(store),
                    encoding,
                    der,
                    CERT_STORE_ADD_ALWAYS,
                    None,
                );
            }
        }

        let chain_para = CERT_CHAIN_PARA {
            cbSize: std::mem::size_of::<CERT_CHAIN_PARA>() as u32,
            ..Default::default()
        };
        let mut chain_ctx: *mut CERT_CHAIN_CONTEXT = std::ptr::null_mut();
        let chain_ok = CertGetCertificateChain(
            None,
            leaf_ctx,
            None,
            mem_store,
            &chain_para,
            CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL,
            None,
            &mut chain_ctx,
        )
        .is_ok();

        let mut trusted = false;
        if chain_ok && !chain_ctx.is_null() {
            let policy_para = CERT_CHAIN_POLICY_PARA {
                cbSize: std::mem::size_of::<CERT_CHAIN_POLICY_PARA>() as u32,
                ..Default::default()
            };
            let mut policy_status = CERT_CHAIN_POLICY_STATUS {
                cbSize: std::mem::size_of::<CERT_CHAIN_POLICY_STATUS>() as u32,
                ..Default::default()
            };
            if CertVerifyCertificateChainPolicy(
                CERT_CHAIN_POLICY_BASE,
                chain_ctx,
                &policy_para,
                &mut policy_status,
            )
            .as_bool()
            {
                trusted = policy_status.dwError == 0;
            }
            CertFreeCertificateChain(chain_ctx);
        }

        let _ = CertFreeCertificateContext(Some(leaf_ctx));
        if let Some(store) = mem_store {
            let _ = CertCloseStore(Some(store), 0);
        }
        trusted
    }
}

#[cfg(not(target_os = "windows"))]
fn verify_windows_trust_store(_leaf_der: &[u8], _extra_certs_der: &[Vec<u8>]) -> bool {
    false
}

struct X509ChainCheck {
    chain_verified: bool,
    chain_tampered: bool,
    chain_length: usize,
    expired: bool,
    trusted_by_os: bool,
}

/// Walks the embedded CMS certificate set from `leaf` up to its root/issuer, verifying
/// RFC 5280 BasicConstraints/KeyUsage, cryptographic link signatures, validity periods,
/// and OS Root Certificate Store trust (offline cache-only).
fn verify_x509_chain(leaf: &Certificate, all_certs: &[&Certificate]) -> X509ChainCheck {
    let now = SystemTime::now();
    let is_cert_expired = |c: &Certificate| -> bool {
        let nb = c.tbs_certificate.validity.not_before.to_system_time();
        let na = c.tbs_certificate.validity.not_after.to_system_time();
        now < nb || now > na
    };

    let leaf_der = leaf.to_der().ok();
    let extra_ders: Vec<Vec<u8>> = all_certs
        .iter()
        .filter_map(|c| c.to_der().ok())
        .collect();
    let trusted_by_os = leaf_der
        .as_deref()
        .map(|d| verify_windows_trust_store(d, &extra_ders))
        .unwrap_or(false);

    let mut expired = is_cert_expired(leaf);
    let mut visited_fps: HashSet<Vec<u8>> = HashSet::new();
    let mut current = leaf;
    let mut chain_length = 1usize;
    let mut verified_any_link = false;

    for _ in 0..8 {
        if let Ok(der) = current.to_der() {
            let fp = Sha256::digest(&der).to_vec();
            if !visited_fps.insert(fp) {
                break;
            }
        }

        if current.tbs_certificate.subject == current.tbs_certificate.issuer {
            let self_ok = verify_x509_cert_signature(current, current);
            if !self_ok {
                return X509ChainCheck {
                    chain_verified: false,
                    chain_tampered: true,
                    chain_length,
                    expired,
                    trusted_by_os: false,
                };
            }
            // If this self-signed cert is acting as an issuer for a leaf (chain_length > 1), it MUST be a valid CA
            if chain_length > 1 && !cert_is_authorized_ca(current) {
                return X509ChainCheck {
                    chain_verified: false,
                    chain_tampered: true,
                    chain_length,
                    expired,
                    trusted_by_os: false,
                };
            }
            return X509ChainCheck {
                chain_verified: true,
                chain_tampered: false,
                chain_length,
                expired,
                trusted_by_os,
            };
        }

        let parent_opt = all_certs.iter().copied().find(|cand| {
            cand.tbs_certificate.subject == current.tbs_certificate.issuer
                && cand.tbs_certificate.serial_number != current.tbs_certificate.serial_number
        });

        let Some(parent) = parent_opt else {
            // Leaf/intermediate references an external CA not embedded in CMS SignedData
            return X509ChainCheck {
                chain_verified: verified_any_link || trusted_by_os,
                chain_tampered: false,
                chain_length,
                expired,
                trusted_by_os,
            };
        };

        if !cert_is_authorized_ca(parent) || !verify_x509_cert_signature(current, parent) {
            return X509ChainCheck {
                chain_verified: false,
                chain_tampered: true,
                chain_length: chain_length + 1,
                expired: expired || is_cert_expired(parent),
                trusted_by_os: false,
            };
        }

        verified_any_link = true;
        chain_length += 1;
        if is_cert_expired(parent) {
            expired = true;
        }
        current = parent;
    }

    X509ChainCheck {
        chain_verified: verified_any_link || trusted_by_os,
        chain_tampered: false,
        chain_length,
        expired,
        trusted_by_os,
    }
}

struct VerifiedCmsSummary {
    status: SignatureVerificationStatus,
    detail: String,
    cert_subject: String,
    cert_issuer: String,
    cert_serial_number: String,
    cert_valid_from: String,
    cert_valid_to: String,
    cert_algorithm: String,
    cert_fingerprint_sha256: String,
    cert_self_signed: bool,
    cert_chain_verified: bool,
    cert_chain_length: usize,
    cert_expired: bool,
    cert_trusted_by_os: bool,
}

fn verify_cms_signature(
    cms_der: &[u8],
    slice1: &[u8],
    slice2: &[u8],
    byte_range_valid: bool,
    covers_whole_document: bool,
) -> VerifiedCmsSummary {
    let empty_summary = |status: SignatureVerificationStatus, detail: String| VerifiedCmsSummary {
        status,
        detail,
        cert_subject: String::new(),
        cert_issuer: String::new(),
        cert_serial_number: String::new(),
        cert_valid_from: String::new(),
        cert_valid_to: String::new(),
        cert_algorithm: String::new(),
        cert_fingerprint_sha256: String::new(),
        cert_self_signed: false,
        cert_chain_verified: false,
        cert_chain_length: 0,
        cert_expired: false,
        cert_trusted_by_os: false,
    };

    if !byte_range_valid {
        return empty_summary(
            SignatureVerificationStatus::Invalid,
            "ByteRange invalid or Shadow Attack detected".to_string(),
        );
    }

    let trimmed = trim_der_trailing_padding(cms_der);
    let Ok(ci) = ContentInfo::from_der(trimmed) else {
        return empty_summary(
            SignatureVerificationStatus::LegacyUnverified,
            "Legacy or non-CMS DER container (no X.509 cryptographic proof)".to_string(),
        );
    };
    if ci.content_type != ID_SIGNED_DATA {
        return empty_summary(
            SignatureVerificationStatus::LegacyUnverified,
            format!("Non-SignedData CMS OID {}", ci.content_type),
        );
    }
    let Ok(sd) = ci.content.decode_as::<SignedData>() else {
        return empty_summary(
            SignatureVerificationStatus::Invalid,
            "Malformed CMS SignedData ASN.1 structure".to_string(),
        );
    };

    let Some(si) = sd.signer_infos.0.iter().next() else {
        return empty_summary(
            SignatureVerificationStatus::Invalid,
            "CMS SignedData contains 0 SignerInfo entries".to_string(),
        );
    };

    // Locate signer X.509 certificate inside SignedData.certificates
    let certs: Vec<&Certificate> = sd
        .certificates
        .as_ref()
        .map(|set| {
            set.0
                .iter()
                .filter_map(|choice| match choice {
                    CertificateChoices::Certificate(c) => Some(c),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();

    let matched_cert = match &si.sid {
        SignerIdentifier::IssuerAndSerialNumber(ias) => certs.iter().copied().find(|c| {
            c.tbs_certificate.issuer == ias.issuer
                && c.tbs_certificate.serial_number == ias.serial_number
        }),
        SignerIdentifier::SubjectKeyIdentifier(ski) => {
            let target_ski = ski.0.as_bytes();
            certs
                .iter()
                .copied()
                .find(|c| extract_cert_ski(c).as_deref() == Some(target_ski))
        }
    }
    .or_else(|| {
        if certs.len() == 1 {
            Some(certs[0])
        } else {
            None
        }
    });

    let Some(cert) = matched_cert else {
        return empty_summary(
            SignatureVerificationStatus::Invalid,
            "Signer X.509 certificate missing from CMS SignedData".to_string(),
        );
    };

    let cert_subject = extract_cn_from_name(&cert.tbs_certificate.subject);
    let cert_issuer = extract_cn_from_name(&cert.tbs_certificate.issuer);
    let cert_serial_number = bytes_to_hex_upper(cert.tbs_certificate.serial_number.as_bytes());
    let cert_valid_from = cert.tbs_certificate.validity.not_before.to_string();
    let cert_valid_to = cert.tbs_certificate.validity.not_after.to_string();
    let cert_self_signed = cert.tbs_certificate.subject == cert.tbs_certificate.issuer;
    let cert_algorithm = describe_spki_algorithm(cert);
    let cert_fingerprint_sha256 = cert
        .to_der()
        .map(|d| format_fingerprint_colon(&compute_document_sha256_hex(&d)))
        .unwrap_or_default();

    let chain_check = verify_x509_chain(cert, &certs);

    let make_res = |status: SignatureVerificationStatus, detail: String| VerifiedCmsSummary {
        status,
        detail,
        cert_subject: cert_subject.clone(),
        cert_issuer: cert_issuer.clone(),
        cert_serial_number: cert_serial_number.clone(),
        cert_valid_from: cert_valid_from.clone(),
        cert_valid_to: cert_valid_to.clone(),
        cert_algorithm: cert_algorithm.clone(),
        cert_fingerprint_sha256: cert_fingerprint_sha256.clone(),
        cert_self_signed,
        cert_chain_verified: chain_check.chain_verified,
        cert_chain_length: chain_check.chain_length,
        cert_expired: chain_check.expired,
        cert_trusted_by_os: chain_check.trusted_by_os,
    };

    if chain_check.chain_tampered {
        return make_res(
            SignatureVerificationStatus::Invalid,
            "X.509 certificate chain cryptographic signature verification FAILED".to_string(),
        );
    }

    // Recompute digest over exact ByteRange bytes according to SignerInfo.digest_alg
    let digest_oid = si.digest_alg.oid;
    let computed_digest: Vec<u8> = if digest_oid == ID_SHA_256 {
        let mut h = Sha256::new();
        h.update(slice1);
        h.update(slice2);
        h.finalize().to_vec()
    } else if digest_oid == ID_SHA_384 {
        let mut h = Sha384::new();
        h.update(slice1);
        h.update(slice2);
        h.finalize().to_vec()
    } else if digest_oid == ID_SHA_512 {
        let mut h = Sha512::new();
        h.update(slice1);
        h.update(slice2);
        h.finalize().to_vec()
    } else {
        return make_res(
            SignatureVerificationStatus::Invalid,
            format!("Unsupported CMS digest OID {digest_oid}"),
        );
    };

    // Verify messageDigest attribute and build DER bytes to cryptographically verify
    let signed_payload = if let Some(ref signed_attrs) = si.signed_attrs {
        let md_attr = signed_attrs.iter().find(|a| a.oid == ID_MESSAGE_DIGEST);
        let Some(md_attr) = md_attr else {
            return make_res(
                SignatureVerificationStatus::Invalid,
                "CMS SignedAttributes missing required messageDigest".to_string(),
            );
        };
        let Some(first_val) = md_attr.values.iter().next() else {
            return make_res(
                SignatureVerificationStatus::Invalid,
                "CMS messageDigest attribute is empty".to_string(),
            );
        };
        let Ok(embedded_md) = first_val.decode_as::<OctetString>() else {
            return make_res(
                SignatureVerificationStatus::Invalid,
                "Malformed OCTET STRING in CMS messageDigest".to_string(),
            );
        };
        if embedded_md.as_bytes() != computed_digest.as_slice() {
            return make_res(
                SignatureVerificationStatus::Invalid,
                "Document tampered: ByteRange hash does not match CMS messageDigest".to_string(),
            );
        }
        match signed_attrs.to_der() {
            Ok(d) => d,
            Err(e) => {
                return make_res(
                    SignatureVerificationStatus::Invalid,
                    format!("Failed encoding CMS SignedAttributes for verification: {e}"),
                );
            }
        }
    } else {
        let mut raw = Vec::with_capacity(slice1.len() + slice2.len());
        raw.extend_from_slice(slice1);
        raw.extend_from_slice(slice2);
        raw
    };

    // Cryptographic verification using the signer certificate's SPKI
    let Ok(spki_der) = cert.tbs_certificate.subject_public_key_info.to_der() else {
        return make_res(
            SignatureVerificationStatus::Invalid,
            "Failed encoding signer SubjectPublicKeyInfo".to_string(),
        );
    };
    let sig_bytes = si.signature.as_bytes();
    let spki_oid = cert.tbs_certificate.subject_public_key_info.algorithm.oid;

    let crypto_ok = if spki_oid == RSA_ENCRYPTION {
        match (
            RsaPublicKey::from_public_key_der(&spki_der),
            RsaSignature::try_from(sig_bytes),
        ) {
            (Ok(pub_key), Ok(rsa_sig)) => {
                if digest_oid == ID_SHA_256 {
                    RsaVerifyingKey::<Sha256>::new(pub_key)
                        .verify(&signed_payload, &rsa_sig)
                        .is_ok()
                } else if digest_oid == ID_SHA_384 {
                    RsaVerifyingKey::<Sha384>::new(pub_key)
                        .verify(&signed_payload, &rsa_sig)
                        .is_ok()
                } else {
                    RsaVerifyingKey::<Sha512>::new(pub_key)
                        .verify(&signed_payload, &rsa_sig)
                        .is_ok()
                }
            }
            _ => false,
        }
    } else if spki_oid == ID_EC_PUBLIC_KEY {
        let is_p384 = cert
            .tbs_certificate
            .subject_public_key_info
            .algorithm
            .parameters
            .as_ref()
            .and_then(|p| p.decode_as::<ObjectIdentifier>().ok())
            == Some(OID_SECP384R1);
        if is_p384 {
            match p384::ecdsa::VerifyingKey::from_public_key_der(&spki_der) {
                Ok(vk) => {
                    if let Ok(der_sig) = p384::ecdsa::DerSignature::try_from(sig_bytes) {
                        vk.verify(&signed_payload, &der_sig).is_ok()
                    } else if let Ok(raw_sig) = p384::ecdsa::Signature::from_slice(sig_bytes) {
                        vk.verify(&signed_payload, &raw_sig).is_ok()
                    } else {
                        false
                    }
                }
                Err(_) => false,
            }
        } else {
            match p256::ecdsa::VerifyingKey::from_public_key_der(&spki_der) {
                Ok(vk) => {
                    if let Ok(der_sig) = p256::ecdsa::DerSignature::try_from(sig_bytes) {
                        vk.verify(&signed_payload, &der_sig).is_ok()
                    } else if let Ok(raw_sig) = p256::ecdsa::Signature::from_slice(sig_bytes) {
                        vk.verify(&signed_payload, &raw_sig).is_ok()
                    } else {
                        false
                    }
                }
                Err(_) => false,
            }
        }
    } else {
        return make_res(
            SignatureVerificationStatus::Invalid,
            format!("Unsupported signer public key algorithm OID {spki_oid}"),
        );
    };

    if !crypto_ok {
        return make_res(
            SignatureVerificationStatus::Invalid,
            "Cryptographic signature verification FAILED (invalid signature bytes)".to_string(),
        );
    }

    if !covers_whole_document {
        make_res(
            SignatureVerificationStatus::ModifiedAfterSigning,
            "Cryptographic signature valid for signed revision, but bytes were appended later"
                .to_string(),
        )
    } else if chain_check.expired {
        make_res(
            SignatureVerificationStatus::Expired,
            "Cryptographic signature intact, but signer or issuer X.509 certificate is expired"
                .to_string(),
        )
    } else if cert_self_signed {
        make_res(
            SignatureVerificationStatus::SelfSignedValid,
            "Cryptographically valid CMS/PAdES signature (self-signed X.509 certificate)"
                .to_string(),
        )
    } else if chain_check.trusted_by_os && chain_check.chain_verified {
        make_res(
            SignatureVerificationStatus::TrustedValid,
            format!(
                "Cryptographically valid CMS/PAdES signature trusted by OS Root Store ({} certs)",
                chain_check.chain_length
            ),
        )
    } else {
        make_res(
            SignatureVerificationStatus::UnverifiedIssuer,
            if chain_check.chain_verified {
                format!(
                    "Cryptographically valid CMS/PAdES signature, but root CA is not in OS Trusted Root Store ({} certs)",
                    chain_check.chain_length
                )
            } else {
                "Cryptographically valid CMS/PAdES signature, but issuer CA chain could not be verified"
                    .to_string()
            },
        )
    }
}

/// Anchors on the final `%%EOF` marker and scans backwards for the true `startxref <offset>` trailer.
fn find_last_startxref(pdf: &[u8]) -> Result<usize, String> {
    let eof_end = pdf
        .windows(5)
        .rposition(|w| w == b"%%EOF")
        .unwrap_or(pdf.len());
    let search_slice = &pdf[..eof_end];
    let needle = b"startxref";

    let mut cursor = search_slice.len();
    while let Some(pos) = search_slice[..cursor]
        .windows(needle.len())
        .rposition(|w| w == needle)
    {
        let before_ok = pos == 0 || search_slice[pos - 1].is_ascii_whitespace();
        let after_idx = pos + needle.len();
        let after_ok =
            after_idx < search_slice.len() && search_slice[after_idx].is_ascii_whitespace();
        if before_ok && after_ok {
            let tail = &search_slice[after_idx..];
            let tail_str = String::from_utf8_lossy(tail);
            if let Some(tok) = tail_str.split_whitespace().next() {
                if let Ok(offset) = tok.parse::<usize>() {
                    if offset < pdf.len() {
                        return Ok(offset);
                    }
                }
            }
        }
        cursor = pos;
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

/// Computes uppercase SHA-256 hex digest of raw bytes for telemetry & integrity readouts.
pub fn compute_document_sha256_hex(bytes: &[u8]) -> String {
    bytes_to_hex_upper(&Sha256::digest(bytes))
}

fn write_pdf_object(out: &mut Vec<u8>, obj: &Object) {
    match obj {
        Object::Null => out.extend_from_slice(b"null"),
        Object::Boolean(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        Object::Integer(i) => {
            let _ = write!(out, "{i}");
        }
        Object::Real(r) => {
            if !r.is_finite() {
                out.extend_from_slice(b"0.0");
            } else if r.fract() == 0.0 && r.abs() < 1e9 {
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

/// Transliterates common Vietnamese & Latin diacritics to clean ASCII for Type1 Helvetica seal fallback.
fn transliterate_to_pdf_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped = match ch {
            'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ' | 'ắ'
            | 'ặ' | 'ẳ' | 'ẵ' => 'a',
            'À' | 'Á' | 'Ạ' | 'Ả' | 'Ã' | 'Â' | 'Ầ' | 'Ấ' | 'Ậ' | 'Ẩ' | 'Ẫ' | 'Ă' | 'Ằ' | 'Ắ'
            | 'Ặ' | 'Ẳ' | 'Ẵ' => 'A',
            'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' => 'e',
            'È' | 'É' | 'Ẹ' | 'Ẻ' | 'Ẽ' | 'Ê' | 'Ề' | 'Ế' | 'Ệ' | 'Ể' | 'Ễ' => 'E',
            'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' => 'i',
            'Ì' | 'Í' | 'Ị' | 'Ỉ' | 'Ĩ' => 'I',
            'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ' | 'ớ'
            | 'ợ' | 'ở' | 'ỡ' => 'o',
            'Ò' | 'Ó' | 'Ọ' | 'Ỏ' | 'Õ' | 'Ô' | 'Ồ' | 'Ố' | 'Ộ' | 'Ổ' | 'Ỗ' | 'Ơ' | 'Ờ' | 'Ớ'
            | 'Ợ' | 'Ở' | 'Ỡ' => 'O',
            'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' => 'u',
            'Ù' | 'Ú' | 'Ụ' | 'Ủ' | 'Ũ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ự' | 'Ử' | 'Ữ' => 'U',
            'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' => 'y',
            'Ỳ' | 'Ý' | 'Ỵ' | 'Ỷ' | 'Ỹ' => 'Y',
            'đ' => 'd',
            'Đ' => 'D',
            c if c.is_ascii() && !c.is_control() => c,
            _ => ' ',
        };
        match mapped {
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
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
        for (slot, key) in [
            (&mut crop, b"CropBox".as_slice()),
            (&mut media, b"MediaBox".as_slice()),
        ] {
            if slot.is_none() {
                if let Ok(obj) = d.get(key) {
                    if let Some(arr) = deref(doc, obj).and_then(|o| o.as_array().ok()) {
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

/// Recursively collects all `/AcroForm /Fields` leaf & parent dictionaries (handling `/Kids` trees).
fn collect_acroform_fields_recursive(
    doc: &Document,
    arr: &[Object],
    prefix: &str,
    out: &mut Vec<(String, Dictionary)>,
    visited: &mut HashSet<ObjectId>,
) {
    for item in arr {
        let fd = match item {
            Object::Reference(fid) => {
                if !visited.insert(*fid) {
                    continue;
                }
                match doc.get_object(*fid).ok().and_then(|o| o.as_dict().ok()) {
                    Some(d) => d,
                    None => continue,
                }
            }
            Object::Dictionary(d) => d,
            _ => continue,
        };
        let local_t = fd
            .get(b"T")
            .ok()
            .and_then(|o| deref(doc, o))
            .and_then(|o| match o {
                Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                _ => None,
            })
            .unwrap_or_default();
        let full_name = if prefix.is_empty() {
            local_t
        } else if local_t.is_empty() {
            prefix.to_string()
        } else {
            format!("{prefix}.{local_t}")
        };
        out.push((full_name.clone(), fd.clone()));
        if let Some(Object::Array(kids)) = fd.get(b"Kids").ok().and_then(|o| deref(doc, o)) {
            collect_acroform_fields_recursive(doc, kids, &full_name, out, visited);
        }
    }
}

fn collect_all_acroform_fields(doc: &Document) -> Vec<(String, Dictionary)> {
    let mut field_dicts = Vec::new();
    let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) else {
        return field_dicts;
    };
    let Ok(cat) = doc.get_object(root_id).and_then(|o| o.as_dict()) else {
        return field_dicts;
    };
    let Some(af) = cat
        .get(b"AcroForm")
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_dict().ok())
    else {
        return field_dicts;
    };
    if let Some(fields) = af
        .get(b"Fields")
        .ok()
        .and_then(|o| deref(doc, o))
        .and_then(|o| o.as_array().ok())
    {
        let mut visited = HashSet::new();
        collect_acroform_fields_recursive(doc, fields, "", &mut field_dicts, &mut visited);
    }
    field_dicts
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

    let prev_size = doc
        .trailer
        .get(b"Size")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);
    let max_existing = doc
        .objects
        .keys()
        .map(|(n, _)| *n)
        .max()
        .unwrap_or(doc.max_id)
        .max(doc.max_id);
    let mut next_obj_num = max_existing
        .checked_add(1)
        .ok_or_else(|| "PDF object ID table overflow".to_string())?
        .max(prev_size);
    fn alloc_id(next_obj_num: &mut u32) -> Result<ObjectId, String> {
        let id = (*next_obj_num, 0u16);
        *next_obj_num = next_obj_num
            .checked_add(1)
            .ok_or_else(|| "PDF object ID table overflow".to_string())?;
        Ok(id)
    }

    let existing_fields = collect_all_acroform_fields(&doc);
    let existing_names: HashSet<String> = existing_fields.into_iter().map(|(n, _)| n).collect();
    let mut idx = 1usize;
    let field_name = loop {
        let candidate = format!("MinPDF_Signature_{idx}");
        if !existing_names.contains(&candidate) {
            break candidate;
        }
        idx += 1;
    };

    let sig_id = alloc_id(&mut next_obj_num)?;
    let widget_id = alloc_id(&mut next_obj_num)?;
    let mut extra_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();

    // Optional visible signature seal Form XObject (Editorial Warm Ochre + Ivory palette)
    let (widget_rect, ap_ref_opt, widget_rot) = if let Some(vr) = req.visible_rect {
        let (page_box, page_rot) = resolve_page_box_and_rot(&doc, page_id);
        let raw_pr = visual_rect_to_pdf_rect(vr, page_box, page_rot);
        let rw = (raw_pr[2] - raw_pr[0]).max(80.0);
        let rh = (raw_pr[3] - raw_pr[1]).max(32.0);
        let pr = [raw_pr[0], raw_pr[1], raw_pr[0] + rw, raw_pr[1] + rh];

        let font_id = alloc_id(&mut next_obj_num)?;
        let mut font_d = Dictionary::new();
        font_d.set("Type", Object::Name(b"Font".to_vec()));
        font_d.set("Subtype", Object::Name(b"Type1".to_vec()));
        font_d.set("BaseFont", Object::Name(b"Helvetica-Bold".to_vec()));
        extra_objects.insert(font_id, Object::Dictionary(font_d));

        let font_reg_id = alloc_id(&mut next_obj_num)?;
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

        let signer_ascii = transliterate_to_pdf_ascii(if req.signer_name.trim().is_empty() {
            "MinPDF Digital Signer"
        } else {
            req.signer_name.trim()
        });
        let reason_ascii = transliterate_to_pdf_ascii(if req.reason.trim().is_empty() {
            "Digitally Signed (ISO 32000)"
        } else {
            req.reason.trim()
        });
        let time_ascii = transliterate_to_pdf_ascii(
            req.signing_time_pdf
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("MinPDF Verified"),
        );

        let ops = format!(
            "q\n\
            0.99 0.97 0.94 rg 0.71 0.44 0.11 RG 1.4 w 0.7 0.7 {:.2} {:.2} re B\n\
            0.71 0.44 0.11 rg 0.7 0.7 4.0 {:.2} re f\n\
            BT /F1 9.2 Tf 0.11 0.10 0.09 rg 10 {:.2} Td (Digitally signed by: {signer_ascii}) Tj ET\n\
            BT /F2 7.4 Tf 0.35 0.32 0.29 rg 10 {:.2} Td (Reason: {reason_ascii}) Tj ET\n\
            BT /F2 6.8 Tf 0.48 0.44 0.40 rg 10 {:.2} Td ({time_ascii}) Tj ET\n\
            Q\n",
            rw - 1.4,
            rh - 1.4,
            rh - 1.4,
            (rh - 13.5).max(16.0),
            (rh - 24.0).max(9.0),
            (rh - 33.0).max(3.0)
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
        let ap_id = alloc_id(&mut next_obj_num)?;
        extra_objects.insert(ap_id, Object::Stream(Stream::new(ap_d, ops.into_bytes())));
        (pr, Some(ap_id), page_rot)
    } else {
        ([0.0, 0.0, 0.0, 0.0], None, 0)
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
    if widget_rot != 0 {
        let mut mk = Dictionary::new();
        mk.set("R", Object::Integer(widget_rot));
        widget_d.set("MK", Object::Dictionary(mk));
    }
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
    let mut out = Vec::with_capacity(pdf_bytes.len() + SIG_CONTENTS_HEX_LEN + 8192);
    out.extend_from_slice(pdf_bytes);
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }

    let mut offsets: BTreeMap<u32, (usize, u16)> = BTreeMap::new();

    // 1. Write the /Type /Sig object with properly escaped /SubFilter Name
    let sig_offset = out.len();
    offsets.insert(sig_id.0, (sig_offset, sig_id.1));
    let sub_filter = req
        .sub_filter
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("ETSI.CAdES.detached");
    let _ = writeln!(out, "{} {} obj", sig_id.0, sig_id.1);
    out.extend_from_slice(b"<< /Type /Sig /Filter /Adobe.PPKLite /SubFilter ");
    write_pdf_object(&mut out, &Object::Name(sub_filter.as_bytes().to_vec()));
    out.extend_from_slice(b" /ByteRange ");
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
        let _ = writeln!(out, "{} {} obj", oid.0, oid.1);
        write_pdf_object(&mut out, obj);
        out.extend_from_slice(b"\nendobj\n");
    }

    // 3. Write incremental cross-reference table OR XRef stream matching previous PDF style
    let new_xref_offset = out.len();
    if prev_is_xref_stream {
        let xref_stm_id = alloc_id(&mut next_obj_num)?;
        offsets.insert(xref_stm_id.0, (new_xref_offset, 0));
        let new_size = (next_obj_num as i64).max(prev_size as i64);

        let use_64bit_off = offsets.values().any(|&(off, _)| off > u32::MAX as usize);
        let off_width: i64 = if use_64bit_off { 8 } else { 4 };

        let mut index_arr: Vec<Object> = Vec::new();
        let mut stm_data: Vec<u8> = Vec::with_capacity(offsets.len() * (3 + off_width as usize));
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
                stm_data.push(1u8);
                if use_64bit_off {
                    stm_data.extend_from_slice(&(off as u64).to_be_bytes());
                } else {
                    stm_data.extend_from_slice(&(off as u32).to_be_bytes());
                }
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
            Object::Array(vec![
                Object::Integer(1),
                Object::Integer(off_width),
                Object::Integer(2),
            ]),
        );
        xref_d.set("Index", Object::Array(index_arr));
        let xref_obj = Object::Stream(Stream::new(xref_d, stm_data));

        let _ = writeln!(out, "{} {} obj", xref_stm_id.0, xref_stm_id.1);
        write_pdf_object(&mut out, &xref_obj);
        out.extend_from_slice(b"\nendobj\n");
        let _ = writeln!(out, "startxref\n{new_xref_offset}\n%%EOF");
    } else {
        let new_size = (next_obj_num as i64).max(prev_size as i64);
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
                let _ = writeln!(out, "{off:010} {gen:05} n ");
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
        let _ = writeln!(out, "\nstartxref\n{new_xref_offset}\n%%EOF");
    }

    // 4. Patch exact `/ByteRange [0 b1 b2 b3]` in-place without shifting any byte offset!
    let b0 = 0usize;
    let b1 = contents_hex_offset - 1;
    let b2 = contents_hex_offset + SIG_CONTENTS_HEX_LEN + 1;
    let b3 = out.len() - b2;
    let br_str = format!("[{b0} {b1} {b2} {b3}]");
    if br_str.len() > BYTERANGE_PLACEHOLDER.len() {
        return Err("PDF size exceeds ByteRange placeholder width".to_string());
    }
    let mut padded = br_str.into_bytes();
    padded.resize(BYTERANGE_PLACEHOLDER.len(), b' ');
    out[br_offset..br_offset + BYTERANGE_PLACEHOLDER.len()].copy_from_slice(&padded);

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
    if cms_der.is_empty() {
        return Err("Refusing to finalize empty CMS signature".to_string());
    }
    let end = contents_hex_offset
        .checked_add(contents_hex_len)
        .ok_or_else(|| "Signature contents offset overflow".to_string())?;
    if contents_hex_offset == 0 || end >= prepared_pdf.len() {
        return Err("Signature contents range out of bounds".to_string());
    }
    if prepared_pdf[contents_hex_offset - 1] != b'<' || prepared_pdf[end] != b'>' {
        return Err(
            "Prepared PDF missing expected '<...>' delimiters around /Contents slot".into(),
        );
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
    out[contents_hex_offset..contents_hex_offset + hex_sig.len()]
        .copy_from_slice(hex_sig.as_bytes());
    for b in &mut out[contents_hex_offset + hex_sig.len()..end] {
        *b = b'0';
    }
    Ok(out)
}

/// Trims trailing `0x00` padding from `/Contents` DER or BER indefinite-length CMS signatures.
fn trim_der_trailing_padding(raw: &[u8]) -> &[u8] {
    if raw.len() < 4 || raw[0] != 0x30 {
        return raw;
    }
    let len_byte = raw[1];
    if len_byte == 0x80 {
        let mut end = raw.len();
        while end > 4 && raw[end - 1] == 0x00 {
            end -= 1;
        }
        let with_eoc = (end + 2).min(raw.len());
        return &raw[..with_eoc];
    }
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

/// Strict anti-Shadow-Attack validation of `/ByteRange` gap `[b1..b2]`:
/// verifies the excluded gap starts with `<`, ends with `>`, contains ONLY hex/whitespace,
/// and decodes to the EXACT bytes of the signature's `/Contents` string!
fn validate_byterange_gap_matches_contents(
    pdf_bytes: &[u8],
    b1: usize,
    b2: usize,
    expected_contents: &[u8],
) -> bool {
    if b1 >= b2 || b2 > pdf_bytes.len() || b2 - b1 < 2 {
        return false;
    }
    let gap = &pdf_bytes[b1..b2];
    if gap[0] != b'<' || gap[gap.len() - 1] != b'>' {
        return false;
    }
    let hex_body = &gap[1..gap.len() - 1];
    if !hex_body
        .iter()
        .all(|b| b.is_ascii_hexdigit() || b.is_ascii_whitespace())
    {
        return false;
    }
    let mut decoded = Vec::with_capacity(hex_body.len() / 2);
    let mut hi: Option<u8> = None;
    for &b in hex_body {
        if b.is_ascii_whitespace() {
            continue;
        }
        let nib = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return false,
        };
        if let Some(h) = hi.take() {
            decoded.push((h << 4) | nib);
        } else {
            hi = Some(nib);
        }
    }
    if let Some(h) = hi {
        decoded.push(h << 4);
    }
    trim_der_trailing_padding(&decoded) == trim_der_trailing_padding(expected_contents)
        && decoded.len() == expected_contents.len()
}

/// Inspects every referenced `/Type /Sig` field via `/AcroForm` (recursive `/Kids`), Page `/Annots`,
/// and Catalog `/Perms`, defending against PDF Shadow Attacks and supporting encrypted PDFs.
pub fn inspect_pdf_signatures_internal(
    pdf_bytes: &[u8],
) -> Result<Vec<InspectedPdfSignatureDto>, String> {
    inspect_pdf_signatures_with_password(pdf_bytes, None)
}

pub fn inspect_pdf_signatures_with_password(
    pdf_bytes: &[u8],
    password: Option<&str>,
) -> Result<Vec<InspectedPdfSignatureDto>, String> {
    let doc = match load_pdf_decrypted(pdf_bytes, password) {
        Ok((d, _)) => d,
        Err(_) => Document::load_mem(pdf_bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?,
    };
    let mut results = Vec::new();
    let mut seen_sig_ids: HashSet<ObjectId> = HashSet::new();

    let field_dicts = collect_all_acroform_fields(&doc);
    let mut referenced_sigs: Vec<(String, ObjectId)> = Vec::new();
    for (name, fd) in &field_dicts {
        if let Ok(Object::Reference(sig_id)) = fd.get(b"V") {
            if seen_sig_ids.insert(*sig_id) {
                let fname = if name.is_empty() {
                    format!("Sig_{}", sig_id.0)
                } else {
                    name.clone()
                };
                referenced_sigs.push((fname, *sig_id));
            }
        }
    }

    for &page_id in doc.get_pages().values() {
        if let Some(arr) = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Annots").ok())
            .and_then(|o| deref(&doc, o))
            .and_then(|o| o.as_array().ok())
        {
            for a in arr {
                if let Some(ad) = deref(&doc, a).and_then(|o| o.as_dict().ok()) {
                    if ad.get(b"FT").ok().and_then(|o| o.as_name_str().ok()) == Some("Sig") {
                        if let Ok(Object::Reference(sig_id)) = ad.get(b"V") {
                            if seen_sig_ids.insert(*sig_id) {
                                let name = ad
                                    .get(b"T")
                                    .ok()
                                    .and_then(|o| deref(&doc, o))
                                    .and_then(|o| match o {
                                        Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                                        _ => None,
                                    })
                                    .unwrap_or_else(|| format!("Sig_{}", sig_id.0));
                                referenced_sigs.push((name, *sig_id));
                            }
                        }
                    }
                }
            }
        }
    }

    if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
        if let Some(perms) = doc
            .get_object(root_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|c| c.get(b"Perms").ok())
            .and_then(|o| deref(&doc, o))
            .and_then(|o| o.as_dict().ok())
        {
            for key in [b"DocMDP".as_slice(), b"UR3".as_slice()] {
                if let Ok(Object::Reference(sig_id)) = perms.get(key) {
                    if seen_sig_ids.insert(*sig_id) {
                        referenced_sigs.push((format!("Perms_{}", sig_id.0), *sig_id));
                    }
                }
            }
        }
    }

    for (field_name, oid) in referenced_sigs {
        let Ok(d) = doc.get_object(oid).and_then(|o| o.as_dict()) else {
            continue;
        };
        if d.get(b"Type").ok().and_then(|o| o.as_name_str().ok()) != Some("Sig")
            && !d.has(b"ByteRange")
        {
            continue;
        }

        let contents_bytes = d
            .get(b"Contents")
            .ok()
            .and_then(|o| deref(&doc, o))
            .and_then(|o| match o {
                Object::String(b, _) => Some(b.as_slice()),
                _ => None,
            })
            .unwrap_or(&[]);

        let br_vec: Vec<usize> = d
            .get(b"ByteRange")
            .ok()
            .and_then(|o| deref(&doc, o))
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
            let bounds_ok = b0 == 0
                && b1 > 0
                && b3 > 0
                && matches!((end1, end2), (Some(e1), Some(e2)) if e1 < b2 && e2 <= pdf_bytes.len());
            let gap_ok = bounds_ok
                && !contents_bytes.is_empty()
                && validate_byterange_gap_matches_contents(pdf_bytes, b1, b2, contents_bytes);
            let covers_all = gap_ok && b2 + b3 == pdf_bytes.len();
            ([b0, b1, b2, b3], gap_ok, covers_all)
        } else {
            ([0, 0, 0, 0], false, false)
        };

        let (sha256_hex, sha384_hex, sha512_hex, verified) = if byte_range_valid {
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

            let v = verify_cms_signature(
                contents_bytes,
                s1,
                s2,
                byte_range_valid,
                covers_whole_document,
            );
            (
                bytes_to_hex_upper(&h256.finalize()),
                bytes_to_hex_upper(&h384.finalize()),
                bytes_to_hex_upper(&h512.finalize()),
                v,
            )
        } else {
            let v = verify_cms_signature(contents_bytes, &[], &[], false, false);
            (String::new(), String::new(), String::new(), v)
        };

        let cms_der_hex = if !contents_bytes.is_empty() {
            bytes_to_hex_upper(trim_der_trailing_padding(contents_bytes))
        } else {
            String::new()
        };

        let read_str = |key: &[u8]| -> String {
            d.get(key)
                .ok()
                .and_then(|o| deref(&doc, o))
                .and_then(|o| match o {
                    Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                    _ => None,
                })
                .unwrap_or_default()
        };

        let sub_filter = d
            .get(b"SubFilter")
            .ok()
            .and_then(|o| deref(&doc, o))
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
            verification_status: verified.status,
            verification_detail: verified.detail,
            cert_subject: verified.cert_subject,
            cert_issuer: verified.cert_issuer,
            cert_serial_number: verified.cert_serial_number,
            cert_valid_from: verified.cert_valid_from,
            cert_valid_to: verified.cert_valid_to,
            cert_algorithm: verified.cert_algorithm,
            cert_fingerprint_sha256: verified.cert_fingerprint_sha256,
            cert_self_signed: verified.cert_self_signed,
            cert_chain_verified: verified.cert_chain_verified,
            cert_chain_length: verified.cert_chain_length,
            cert_expired: verified.cert_expired,
            cert_trusted_by_os: verified.cert_trusted_by_os,
        });
    }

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
                sub_filter: Some("ETSI.CAdES.detached".into()),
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

        let sigs = inspect_pdf_signatures_internal(&signed2).unwrap();
        assert_eq!(sigs.len(), 2);
        assert_eq!(sigs[0].signer_name, "Nguyễn Minh Khôi");
        assert!(sigs[0].byte_range_valid);
        assert!(!sigs[0].covers_whole_document);
        assert_eq!(sigs[0].sha256_hex, meta1.sha256_hex);
        assert_eq!(
            sigs[0].verification_status,
            SignatureVerificationStatus::LegacyUnverified
        );

        assert_eq!(sigs[1].signer_name, "Trần Thu Hà");
        assert!(sigs[1].byte_range_valid);
        assert!(sigs[1].covers_whole_document);
        assert_eq!(sigs[1].sha256_hex, meta2.sha256_hex);
        assert_eq!(
            sigs[1].verification_status,
            SignatureVerificationStatus::LegacyUnverified
        );
    }

    #[test]
    fn test_pure_rust_pades_ecdsa_rsa_pkcs12_and_tamper_detection() {
        let base = build_test_pdf(&["Hợp đồng điện tử PAdES-B-B"]);
        let id = generate_self_signed_identity(
            "Nguyễn Quốc Minh",
            "MinPDF Studio",
            SigningKeyAlgorithm::EcdsaP256,
            365,
        )
        .unwrap();
        assert!(id.is_self_signed);
        assert_eq!(id.algorithm, "ECDSA-P256");

        let p12 = export_identity_to_pkcs12(&id, "s3cr3t-p12!", "minpdf").unwrap();
        assert!(import_pkcs12_identity(&p12, "wrong-password").is_err());
        let imported = import_pkcs12_identity(&p12, "s3cr3t-p12!").unwrap();
        assert_eq!(imported.fingerprint_sha256, id.fingerprint_sha256);

        let req = IncrementalSignRequestDto {
            signer_name: imported.subject_cn.clone(),
            reason: "Xác nhận PAdES-B-B".into(),
            location: "Hà Nội".into(),
            contact_info: "sign@minpdf.vn".into(),
            page_number: 1,
            visible_rect: Some([0.58, 0.78, 0.36, 0.12]),
            signing_time_pdf: Some("D:20261227120000Z".into()),
            sub_filter: Some("ETSI.CAdES.detached".into()),
        };
        let (signed_pdf, _meta) = sign_pdf_with_identity(&base, &req, &imported).unwrap();

        let inspected = inspect_pdf_signatures_internal(&signed_pdf).unwrap();
        assert_eq!(inspected.len(), 1);
        assert_eq!(
            inspected[0].verification_status,
            SignatureVerificationStatus::SelfSignedValid
        );
        assert!(inspected[0].cert_chain_verified);
        assert_eq!(inspected[0].cert_chain_length, 1);
        assert!(!inspected[0].cert_expired);
        assert_eq!(inspected[0].cert_algorithm, "ECDSA-P256");

        // Tamper 1 byte in body -> MUST detect Invalid (never ModifiedAfterSigning!)
        let mut tampered = signed_pdf.clone();
        let body_idx = tampered
            .windows(4)
            .position(|w| w == b"PAdE")
            .expect("body token present");
        tampered[body_idx] = b'X';
        let tampered_inspected = inspect_pdf_signatures_internal(&tampered).unwrap();
        assert_eq!(
            tampered_inspected[0].verification_status,
            SignatureVerificationStatus::Invalid
        );

        // Append second RSA-2048 signature -> dual signature verification
        let rsa_id = generate_self_signed_identity(
            "Trần Thu Hà",
            "MinPDF Audit",
            SigningKeyAlgorithm::Rsa2048,
            365,
        )
        .unwrap();
        let req2 = IncrementalSignRequestDto {
            signer_name: rsa_id.subject_cn.clone(),
            reason: "Ký đồng thuận RSA-2048".into(),
            location: "TP.HCM".into(),
            contact_info: String::new(),
            page_number: 1,
            visible_rect: Some([0.10, 0.78, 0.36, 0.12]),
            signing_time_pdf: Some("D:20261227120500Z".into()),
            sub_filter: Some("adbe.pkcs7.detached".into()),
        };
        let (dual_signed, _) = sign_pdf_with_identity(&signed_pdf, &req2, &rsa_id).unwrap();
        let dual_inspected = inspect_pdf_signatures_internal(&dual_signed).unwrap();
        assert_eq!(dual_inspected.len(), 2);
        assert_eq!(
            dual_inspected[0].verification_status,
            SignatureVerificationStatus::ModifiedAfterSigning
        );
        assert_eq!(
            dual_inspected[1].verification_status,
            SignatureVerificationStatus::SelfSignedValid
        );
        assert_eq!(dual_inspected[1].cert_algorithm, "RSA-2048");
    }

    #[test]
    fn test_x509_ca_trust_chain_verification_trusted_valid() {
        // Build a Root CA (ECDSA P-256) and a CA-signed Leaf Signer (ECDSA P-256)
        let ca_key = p256::ecdsa::SigningKey::random(&mut rand::thread_rng());
        let ca_subject = Name::from_str("CN=MinPDF Root CA,O=MinPDF Trust").unwrap();
        let ca_spki = SubjectPublicKeyInfoOwned::from_der(
            ca_key.verifying_key().to_public_key_der().unwrap().as_bytes(),
        )
        .unwrap();
        let ca_cert = CertificateBuilder::new(
            Profile::Root,
            SerialNumber::new(&[0x01, 0x02, 0x03]).unwrap(),
            Validity::from_now(Duration::from_secs(365 * 86_400)).unwrap(),
            ca_subject.clone(),
            ca_spki,
            &ca_key,
        )
        .unwrap()
        .build::<p256::ecdsa::DerSignature>()
        .unwrap();

        let leaf_key = p256::ecdsa::SigningKey::random(&mut rand::thread_rng());
        let leaf_subject = Name::from_str("CN=Enterprise Signer,O=MinPDF Corp").unwrap();
        let leaf_spki = SubjectPublicKeyInfoOwned::from_der(
            leaf_key.verifying_key().to_public_key_der().unwrap().as_bytes(),
        )
        .unwrap();
        let leaf_cert = CertificateBuilder::new(
            Profile::Leaf {
                issuer: ca_subject,
                enable_key_agreement: false,
                enable_key_encipherment: false,
            },
            SerialNumber::new(&[0x04, 0x05, 0x06]).unwrap(),
            Validity::from_now(Duration::from_secs(365 * 86_400)).unwrap(),
            leaf_subject,
            leaf_spki,
            &ca_key,
        )
        .unwrap()
        .build::<p256::ecdsa::DerSignature>()
        .unwrap();

        let identity = build_identity_from_cert_and_key(
            leaf_cert.to_der().unwrap(),
            vec![ca_cert.to_der().unwrap()],
            leaf_key.to_pkcs8_der().unwrap().as_bytes().to_vec(),
        )
        .unwrap();
        assert!(!identity.is_self_signed);

        let base = build_test_pdf(&["CA-Issued X.509 Trust Chain Document"]);
        let (signed, _) = sign_pdf_with_identity(
            &base,
            &IncrementalSignRequestDto {
                signer_name: identity.subject_cn.clone(),
                reason: "CA-verified approval".into(),
                location: "Hanoi".into(),
                contact_info: String::new(),
                page_number: 1,
                visible_rect: None,
                signing_time_pdf: Some("D:20261227121000Z".into()),
                sub_filter: Some("ETSI.CAdES.detached".into()),
            },
            &identity,
        )
        .unwrap();

        let inspected = inspect_pdf_signatures_internal(&signed).unwrap();
        assert_eq!(inspected.len(), 1);
        // Ephemeral test Root CA is NOT installed in Windows Root Store -> MUST be UnverifiedIssuer (never TrustedValid!)
        assert_eq!(
            inspected[0].verification_status,
            SignatureVerificationStatus::UnverifiedIssuer,
            "Detail: {}",
            inspected[0].verification_detail
        );
        assert!(!inspected[0].cert_self_signed);
        assert!(inspected[0].cert_chain_verified);
        assert!(!inspected[0].cert_trusted_by_os);
        assert_eq!(inspected[0].cert_chain_length, 2);
        assert!(!inspected[0].cert_expired);
    }

    #[test]
    fn test_non_ca_leaf_cannot_forge_issuer_chain() {
        // A regular leaf cert (BasicConstraints cA=FALSE) attempts to sign another leaf cert
        let fake_ca_key = p256::ecdsa::SigningKey::random(&mut rand::thread_rng());
        let fake_ca_subject = Name::from_str("CN=Not A Real CA,O=Attacker").unwrap();
        let fake_ca_spki = SubjectPublicKeyInfoOwned::from_der(
            fake_ca_key
                .verifying_key()
                .to_public_key_der()
                .unwrap()
                .as_bytes(),
        )
        .unwrap();
        let fake_ca_cert = CertificateBuilder::new(
            Profile::Leaf {
                issuer: fake_ca_subject.clone(),
                enable_key_agreement: false,
                enable_key_encipherment: false,
            },
            SerialNumber::new(&[0x11, 0x22]).unwrap(),
            Validity::from_now(Duration::from_secs(365 * 86_400)).unwrap(),
            fake_ca_subject.clone(),
            fake_ca_spki,
            &fake_ca_key,
        )
        .unwrap()
        .build::<p256::ecdsa::DerSignature>()
        .unwrap();

        let leaf_key = p256::ecdsa::SigningKey::random(&mut rand::thread_rng());
        let leaf_subject = Name::from_str("CN=Forged Victim,O=Victim").unwrap();
        let leaf_spki = SubjectPublicKeyInfoOwned::from_der(
            leaf_key
                .verifying_key()
                .to_public_key_der()
                .unwrap()
                .as_bytes(),
        )
        .unwrap();
        let leaf_cert = CertificateBuilder::new(
            Profile::Leaf {
                issuer: fake_ca_subject,
                enable_key_agreement: false,
                enable_key_encipherment: false,
            },
            SerialNumber::new(&[0x33, 0x44]).unwrap(),
            Validity::from_now(Duration::from_secs(365 * 86_400)).unwrap(),
            leaf_subject,
            leaf_spki,
            &fake_ca_key,
        )
        .unwrap()
        .build::<p256::ecdsa::DerSignature>()
        .unwrap();

        let identity = build_identity_from_cert_and_key(
            leaf_cert.to_der().unwrap(),
            vec![fake_ca_cert.to_der().unwrap()],
            leaf_key.to_pkcs8_der().unwrap().as_bytes().to_vec(),
        )
        .unwrap();

        let base = build_test_pdf(&["Forged CA Rejection Test"]);
        let (signed, _) = sign_pdf_with_identity(
            &base,
            &IncrementalSignRequestDto {
                signer_name: identity.subject_cn.clone(),
                reason: "Spoof".into(),
                location: String::new(),
                contact_info: String::new(),
                page_number: 1,
                visible_rect: None,
                signing_time_pdf: None,
                sub_filter: Some("ETSI.CAdES.detached".into()),
            },
            &identity,
        )
        .unwrap();

        let inspected = inspect_pdf_signatures_internal(&signed).unwrap();
        assert_eq!(inspected.len(), 1);
        assert_eq!(
            inspected[0].verification_status,
            SignatureVerificationStatus::Invalid,
            "Leaf certificate without BasicConstraints cA=TRUE must be rejected as CA"
        );
    }
}
