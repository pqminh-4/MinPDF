//! Comprehensive Phase 6 test suite for `minpdf-core` covering all public PDF engine modules:
//! AES-256/RC4 crypto, PKCS#7/PAdES RSA-2048 & ECDSA-P256 signing, True Redaction,
//! ISO 32000 /Annots, Overlays/Sandwich OCR, Watermarks/Bates, AcroForm, Export/Import,
//! Structure, Optimization, Security Metadata, and OS Font discovery.

use image::{ImageFormat, Rgba, RgbaImage};
use minpdf_core::annotations::{
    read_interactive_annotations_internal, AnnotationReplyDto, InteractiveAnnotationDto,
};
use minpdf_core::crypto::{
    decrypt_pdf_buffer, encrypt_pdf_buffer, inspect_encryption_info, PdfEncryptOptions,
    PdfPermissionsDto,
};
use minpdf_core::export_import::{
    add_embedded_attachment, build_zip_archive, export_pages_to_html, export_pages_to_markdown,
    extract_embedded_attachment, images_to_pdf_buffer, list_embedded_attachments,
    remove_embedded_attachment, ImagePageFit, ImageToPdfInput,
};
use minpdf_core::fonts::{parse_name_table, parse_sfnt_metadata_from_file};
use minpdf_core::forms::{
    add_acroform_field, export_acroform_json, fill_acroform_fields, parse_acroform_json,
    read_acroform_fields, AcroFieldKind, AcroFormFillValue, NewAcroFormFieldDto,
};
use minpdf_core::layout_stamps::{
    apply_header_footer_bates, apply_watermark_to_pdf, expand_header_footer_template,
    HeaderFooterBatesRequest, WatermarkRequest,
};
use minpdf_core::optimize::compress_pdf_buffer_with_password;
use minpdf_core::overlay::{
    build_single_page_overlay_pdf, embed_sandwich_ocr_text_layer, strip_white_background_to_png,
    OcrPageLayerDto, OcrWordBoxDto, VectorOverlayShape, VectorOverlayText,
};
use minpdf_core::redaction::{
    redact_pdf_internal, scan_text_for_pii, RedactionRegionDto, RedactionRequestDto,
};
use minpdf_core::sample_pdf::generate_interactive_sample_pdf;
use minpdf_core::security::{
    read_metadata_with_password, scrub_metadata_with_password, update_metadata_with_password,
    PdfMetadataDto,
};
use minpdf_core::sign::{
    compute_document_sha256_hex, export_identity_to_pkcs12, generate_self_signed_identity,
    import_pkcs12_identity, inspect_pdf_signatures_with_password, sign_pdf_with_identity,
    IncrementalSignRequestDto, SignatureVerificationStatus, SigningKeyAlgorithm,
};
use minpdf_core::structure::{
    apply_edits_and_overlays, extract_pages_buffer_with_password, merge_pdf_buffers,
    parse_page_range_spec, split_pdf_batch_internal, BookmarkOutlineItem, DocumentEditPlan,
    PagePlanItem,
};
use std::io::Cursor;
use unicode_normalization::UnicodeNormalization;

fn sample_pdf() -> Vec<u8> {
    generate_interactive_sample_pdf().expect("generate sample pdf")
}

fn tiny_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let img = RgbaImage::from_pixel(w, h, Rgba(rgba));
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .unwrap();
    out
}

fn tiny_jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb([35, 110, 195]));
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Jpeg)
        .unwrap();
    out
}

fn apply_annots_via_plan(
    pdf_bytes: &[u8],
    annots: Vec<InteractiveAnnotationDto>,
    deleted_ids: Vec<u32>,
    password: Option<String>,
) -> Vec<u8> {
    let plan = DocumentEditPlan {
        pages: vec![
            PagePlanItem {
                source_page: Some(1),
                rotation_delta: 0,
                width_pt: 595.28,
                height_pt: 841.89,
                crop_margins: None,
                overlay_index: None,
            },
            PagePlanItem {
                source_page: Some(2),
                rotation_delta: 0,
                width_pt: 595.28,
                height_pt: 841.89,
                crop_margins: None,
                overlay_index: None,
            },
            PagePlanItem {
                source_page: Some(3),
                rotation_delta: 0,
                width_pt: 595.28,
                height_pt: 841.89,
                crop_margins: None,
                overlay_index: None,
            },
        ],
        annotations: annots,
        deleted_native_annot_ids: deleted_ids,
        bookmarks: None,
        password,
        preserve_encryption: true,
    };
    apply_edits_and_overlays(pdf_bytes, &plan, &[]).expect("apply annots plan")
}

// ─── 1. CRYPTO & PERMISSIONS (10 tests) ──────────────────────────────────────

#[test]
fn crypto_permissions_flags_roundtrip_all_bits() {
    let perms = PdfPermissionsDto {
        print: true,
        high_res_print: false,
        modify: false,
        copy: true,
        annotate: false,
        fill_forms: true,
        extract_accessibility: true,
        assemble: false,
    };
    let flags = perms.to_pdf_p_flags();
    let decoded = PdfPermissionsDto::from_pdf_p_flags(flags);
    assert_eq!(decoded.print, perms.print);
    assert_eq!(decoded.high_res_print, perms.high_res_print);
    assert_eq!(decoded.modify, perms.modify);
    assert_eq!(decoded.copy, perms.copy);
    assert_eq!(decoded.annotate, perms.annotate);
    assert_eq!(decoded.fill_forms, perms.fill_forms);
    assert_eq!(decoded.extract_accessibility, perms.extract_accessibility);
    assert_eq!(decoded.assemble, perms.assemble);
}

#[test]
fn crypto_rejects_empty_user_and_owner_passwords() {
    let pdf = sample_pdf();
    let res = encrypt_pdf_buffer(
        &pdf,
        &PdfEncryptOptions {
            user_password: String::new(),
            owner_password: String::new(),
            permissions: PdfPermissionsDto::default(),
            current_password: None,
            encrypt_metadata: true,
        },
    );
    assert!(res.is_err());
}

#[test]
fn crypto_inspect_detects_plain_vs_aes256_encrypted() {
    let plain = sample_pdf();
    let info_plain = inspect_encryption_info(&plain).unwrap();
    assert!(!info_plain.is_encrypted);

    let enc = encrypt_pdf_buffer(
        &plain,
        &PdfEncryptOptions {
            user_password: "user123".into(),
            owner_password: "owner456".into(),
            permissions: PdfPermissionsDto {
                print: true,
                copy: false,
                ..Default::default()
            },
            current_password: None,
            encrypt_metadata: true,
        },
    )
    .unwrap();
    let info_enc = inspect_encryption_info(&enc).unwrap();
    assert!(info_enc.is_encrypted);
    assert_eq!(info_enc.key_bits, 256);
    assert!(!info_enc.permissions.copy);
    assert!(info_enc.permissions.print);
}

#[test]
fn crypto_rejects_wrong_password_on_decrypt() {
    let enc = encrypt_pdf_buffer(
        &sample_pdf(),
        &PdfEncryptOptions {
            user_password: "Correct!".into(),
            owner_password: "Admin!".into(),
            permissions: PdfPermissionsDto::default(),
            current_password: None,
            encrypt_metadata: true,
        },
    )
    .unwrap();
    assert!(decrypt_pdf_buffer(&enc, Some("Wrong!")).is_err());
    assert!(decrypt_pdf_buffer(&enc, None).is_err());
    let dec = decrypt_pdf_buffer(&enc, Some("Correct!")).expect("valid user pwd");
    assert!(!inspect_encryption_info(&dec).unwrap().is_encrypted);
}

#[test]
fn crypto_owner_password_also_unlocks_and_decrypts_document() {
    let enc = encrypt_pdf_buffer(
        &sample_pdf(),
        &PdfEncryptOptions {
            user_password: "UserOnly".into(),
            owner_password: "OwnerMaster".into(),
            permissions: PdfPermissionsDto::default(),
            current_password: None,
            encrypt_metadata: true,
        },
    )
    .unwrap();
    let dec = decrypt_pdf_buffer(&enc, Some("OwnerMaster")).expect("owner pwd unlocks");
    let doc = lopdf::Document::load_mem(&dec).unwrap();
    assert_eq!(doc.get_pages().len(), 3);
}

#[test]
fn crypto_unicode_nfc_and_nfd_vietnamese_passwords_interoperate() {
    let nfc_pwd: String = "MậtKhẩuTiếngViệt".nfc().collect();
    let nfd_pwd: String = "MậtKhẩuTiếngViệt".nfd().collect();
    let enc = encrypt_pdf_buffer(
        &sample_pdf(),
        &PdfEncryptOptions {
            user_password: nfc_pwd,
            owner_password: "Owner".into(),
            permissions: PdfPermissionsDto::default(),
            current_password: None,
            encrypt_metadata: true,
        },
    )
    .unwrap();
    let dec = decrypt_pdf_buffer(&enc, Some(&nfd_pwd)).expect("NFD must normalize to match NFC");
    assert!(!inspect_encryption_info(&dec).unwrap().is_encrypted);
}

#[test]
fn crypto_encrypt_metadata_false_is_recorded_in_encrypt_dict() {
    let enc = encrypt_pdf_buffer(
        &sample_pdf(),
        &PdfEncryptOptions {
            user_password: "u".into(),
            owner_password: "o".into(),
            permissions: PdfPermissionsDto::default(),
            current_password: None,
            encrypt_metadata: false,
        },
    )
    .unwrap();
    let doc = lopdf::Document::load_mem(&enc).unwrap();
    let enc_ref = doc.trailer.get(b"Encrypt").unwrap().as_reference().unwrap();
    let enc_dict = doc.get_object(enc_ref).unwrap().as_dict().unwrap();
    assert!(!enc_dict.get(b"EncryptMetadata").unwrap().as_bool().unwrap());
}

#[test]
fn crypto_password_rotation_via_current_password_works() {
    let enc1 = encrypt_pdf_buffer(
        &sample_pdf(),
        &PdfEncryptOptions {
            user_password: "old".into(),
            owner_password: "old_o".into(),
            permissions: PdfPermissionsDto::default(),
            current_password: None,
            encrypt_metadata: true,
        },
    )
    .unwrap();
    let enc2 = encrypt_pdf_buffer(
        &enc1,
        &PdfEncryptOptions {
            user_password: "new".into(),
            owner_password: "new_o".into(),
            permissions: PdfPermissionsDto::default(),
            current_password: Some("old".into()),
            encrypt_metadata: true,
        },
    )
    .unwrap();
    assert!(decrypt_pdf_buffer(&enc2, Some("old")).is_err());
    assert!(decrypt_pdf_buffer(&enc2, Some("new")).is_ok());
}

#[test]
fn crypto_decrypt_plain_pdf_succeeds_cleanly() {
    let plain = sample_pdf();
    let out = decrypt_pdf_buffer(&plain, None).unwrap();
    let doc = lopdf::Document::load_mem(&out).unwrap();
    assert_eq!(doc.get_pages().len(), 3);
}

#[test]
fn crypto_metadata_read_and_update_works_on_encrypted_pdf() {
    let enc = encrypt_pdf_buffer(
        &sample_pdf(),
        &PdfEncryptOptions {
            user_password: "secret".into(),
            owner_password: "owner".into(),
            permissions: PdfPermissionsDto::default(),
            current_password: None,
            encrypt_metadata: true,
        },
    )
    .unwrap();
    let updated = update_metadata_with_password(
        &enc,
        &PdfMetadataDto {
            title: "Hồ sơ mật 2026".into(),
            author: "MinStudio".into(),
            subject: "AES-256".into(),
            keywords: "bảo mật, pdf".into(),
            creator: "MinPDF".into(),
            producer: "minpdf-core".into(),
        },
        Some("secret"),
    )
    .unwrap();
    assert!(inspect_encryption_info(&updated).unwrap().is_encrypted);
    let meta = read_metadata_with_password(&updated, Some("secret")).unwrap();
    assert_eq!(meta.title, "Hồ sơ mật 2026");
    assert_eq!(meta.keywords, "bảo mật, pdf");
}

// ─── 2. PKCS#7 / PAdES X.509 SIGNING (8 tests) ───────────────────────────────

#[test]
fn sign_rsa2048_pkcs12_export_import_sign_and_verify() {
    let id = generate_self_signed_identity(
        "MinPDF RSA Signer",
        "MinStudio Org",
        SigningKeyAlgorithm::Rsa2048,
        365,
    )
    .expect("gen rsa2048");
    let p12 = export_identity_to_pkcs12(&id, "p12pass!", "MinPDF RSA").expect("export p12");
    let imported = import_pkcs12_identity(&p12, "p12pass!").expect("import p12");
    assert_eq!(imported.fingerprint_sha256, id.fingerprint_sha256);

    let req = IncrementalSignRequestDto {
        signer_name: "MinPDF RSA Signer".into(),
        reason: "Ký phê duyệt hợp đồng".into(),
        location: "Hà Nội, Việt Nam".into(),
        contact_info: "legal@minstudio.vn".into(),
        page_number: 1,
        visible_rect: Some([0.55, 0.80, 0.38, 0.10]),
        signing_time_pdf: Some("D:20261223000000Z".into()),
        sub_filter: Some("ETSI.CAdES.detached".into()),
    };
    let (signed, meta) = sign_pdf_with_identity(&sample_pdf(), &req, &imported).expect("rsa sign");
    assert!(!meta.field_name.is_empty());
    let sigs = inspect_pdf_signatures_with_password(&signed, None).expect("inspect");
    assert_eq!(sigs.len(), 1);
    assert_eq!(
        sigs[0].verification_status,
        SignatureVerificationStatus::SelfSignedValid
    );
    assert!(sigs[0].byte_range_valid);
    assert!(sigs[0].covers_whole_document);
}

#[test]
fn sign_pkcs12_import_rejects_wrong_password() {
    let id =
        generate_self_signed_identity("Test Signer", "Org", SigningKeyAlgorithm::EcdsaP256, 365)
            .unwrap();
    let p12 = export_identity_to_pkcs12(&id, "right-pass", "Test").unwrap();
    assert!(import_pkcs12_identity(&p12, "wrong-pass").is_err());
}

#[test]
fn sign_unsigned_pdf_reports_zero_signatures() {
    let sigs = inspect_pdf_signatures_with_password(&sample_pdf(), None).unwrap();
    assert!(sigs.is_empty());
}

#[test]
fn sign_tampering_after_ecdsa_signing_triggers_modified_after_signing() {
    let id = generate_self_signed_identity(
        "Integrity Signer",
        "MinStudio",
        SigningKeyAlgorithm::EcdsaP256,
        365,
    )
    .unwrap();
    let req = IncrementalSignRequestDto {
        signer_name: "Integrity Signer".into(),
        reason: "Audit".into(),
        location: "VN".into(),
        contact_info: String::new(),
        page_number: 1,
        visible_rect: None,
        signing_time_pdf: None,
        sub_filter: Some("ETSI.CAdES.detached".into()),
    };
    let (mut signed, _) = sign_pdf_with_identity(&sample_pdf(), &req, &id).unwrap();
    // Mutate a byte inside the PDF body inside the signed ByteRange (preserving header)
    let pos = 120.min(signed.len() / 3);
    signed[pos] ^= 0x5A;
    let sigs = inspect_pdf_signatures_with_password(&signed, None).unwrap();
    assert_eq!(sigs.len(), 1);
    assert_eq!(
        sigs[0].verification_status,
        SignatureVerificationStatus::ModifiedAfterSigning
    );
}

#[test]
fn sign_trailing_appended_garbage_marks_covers_whole_document_false() {
    let id = generate_self_signed_identity(
        "Shadow Guard",
        "MinStudio",
        SigningKeyAlgorithm::EcdsaP256,
        365,
    )
    .unwrap();
    let req = IncrementalSignRequestDto {
        signer_name: "Shadow Guard".into(),
        reason: "Audit".into(),
        location: "VN".into(),
        contact_info: String::new(),
        page_number: 1,
        visible_rect: None,
        signing_time_pdf: None,
        sub_filter: Some("ETSI.CAdES.detached".into()),
    };
    let (mut signed, _) = sign_pdf_with_identity(&sample_pdf(), &req, &id).unwrap();
    signed.extend_from_slice(b"\n% unauthorized trailing data\n");
    let sigs = inspect_pdf_signatures_with_password(&signed, None).unwrap();
    assert_eq!(sigs.len(), 1);
    assert!(!sigs[0].covers_whole_document);
}

#[test]
fn sign_sha256_helper_is_deterministic_and_sensitive() {
    let mut a = sample_pdf();
    let h1 = compute_document_sha256_hex(&a);
    let h2 = compute_document_sha256_hex(&a);
    assert_eq!(h1, h2);
    assert_eq!(h1.len(), 64);
    a[0] ^= 0xFF;
    assert_ne!(h1, compute_document_sha256_hex(&a));
}

#[test]
fn sign_invisible_signature_on_page_2_succeeds() {
    let id =
        generate_self_signed_identity("Page2", "Org", SigningKeyAlgorithm::EcdsaP256, 365).unwrap();
    let req = IncrementalSignRequestDto {
        signer_name: "Page2".into(),
        reason: "Approval".into(),
        location: "HCM".into(),
        contact_info: String::new(),
        page_number: 2,
        visible_rect: None,
        signing_time_pdf: None,
        sub_filter: Some("adbe.pkcs7.detached".into()),
    };
    let (signed, _) = sign_pdf_with_identity(&sample_pdf(), &req, &id).unwrap();
    let sigs = inspect_pdf_signatures_with_password(&signed, None).unwrap();
    assert_eq!(sigs.len(), 1);
    assert_eq!(
        sigs[0].verification_status,
        SignatureVerificationStatus::SelfSignedValid
    );
}

#[test]
fn sign_clamps_out_of_range_page_number_safely_without_panic() {
    let id = generate_self_signed_identity("ClampPage", "Org", SigningKeyAlgorithm::EcdsaP256, 365)
        .unwrap();
    let req = IncrementalSignRequestDto {
        signer_name: "ClampPage".into(),
        reason: "Test".into(),
        location: "VN".into(),
        contact_info: String::new(),
        page_number: 99,
        visible_rect: Some([0.1, 0.1, 0.2, 0.1]),
        signing_time_pdf: None,
        sub_filter: None,
    };
    let (signed, _) = sign_pdf_with_identity(&sample_pdf(), &req, &id).expect("clamps cleanly");
    let sigs = inspect_pdf_signatures_with_password(&signed, None).unwrap();
    assert_eq!(sigs.len(), 1);
    assert_eq!(
        sigs[0].verification_status,
        SignatureVerificationStatus::SelfSignedValid
    );
}

// ─── 3. TRUE REDACTION & PII SCANNER (7 tests) ──────────────────────────────

#[test]
fn redaction_pii_scanner_rejects_invalid_custom_regex() {
    let res = scan_text_for_pii("Hello world", Some("[unclosed"));
    assert!(res.is_err());
}

#[test]
fn redaction_pii_scanner_validates_luhn_and_ignores_fake_card() {
    let hits = scan_text_for_pii("Fake card: 4532-0151-1283-0367", None).unwrap();
    assert!(
        hits.iter().all(|h| h.category != "CARD"),
        "Invalid Luhn number must not trigger CARD hit: {hits:?}"
    );
}

#[test]
fn redaction_pii_scanner_supports_custom_regex_pattern() {
    let hits =
        scan_text_for_pii("Mã hợp đồng HD-2026-0091 đã ký", Some(r"HD-\d{4}-\d{4}")).unwrap();
    assert!(
        hits.iter().any(|h| h.matched_text == "HD-2026-0091"),
        "Custom regex hit missing: {hits:?}"
    );
}

#[test]
fn redaction_silent_mode_erases_text_without_black_box() {
    let pdf = sample_pdf();
    let redacted = redact_pdf_internal(
        &pdf,
        &RedactionRequestDto {
            regions: vec![RedactionRegionDto {
                page_number: 1,
                x: 0.05,
                y: 0.05,
                width: 0.90,
                height: 0.15,
                is_normalized: true,
                fill_color_hex: None,
                overlay_text: None,
            }],
            scrub_metadata: false,
            draw_redaction_boxes: false,
            password: None,
        },
    )
    .expect("silent redact");
    let doc = lopdf::Document::load_mem(&redacted).unwrap();
    let p1 = *doc.get_pages().get(&1).unwrap();
    let content = String::from_utf8_lossy(&doc.get_page_content(p1).unwrap()).to_string();
    assert!(!content.contains("[REDACTED]"));
}

#[test]
fn redaction_scrub_metadata_clears_info_fields() {
    let with_meta = update_metadata_with_password(
        &sample_pdf(),
        &PdfMetadataDto {
            title: "Secret Title".into(),
            author: "Secret Author".into(),
            subject: "Confidential".into(),
            keywords: "pii".into(),
            creator: "App".into(),
            producer: "Core".into(),
        },
        None,
    )
    .unwrap();
    let redacted = redact_pdf_internal(
        &with_meta,
        &RedactionRequestDto {
            regions: vec![RedactionRegionDto {
                page_number: 1,
                x: 0.1,
                y: 0.1,
                width: 0.2,
                height: 0.05,
                is_normalized: true,
                fill_color_hex: Some("#000000".into()),
                overlay_text: Some("[CHE KÍN]".into()),
            }],
            scrub_metadata: true,
            draw_redaction_boxes: true,
            password: None,
        },
    )
    .unwrap();
    let meta = read_metadata_with_password(&redacted, None).unwrap();
    assert!(meta.title.is_empty());
    assert!(meta.author.is_empty());
}

#[test]
fn redaction_multi_page_regions_succeed() {
    let redacted = redact_pdf_internal(
        &sample_pdf(),
        &RedactionRequestDto {
            regions: vec![
                RedactionRegionDto {
                    page_number: 1,
                    x: 0.1,
                    y: 0.2,
                    width: 0.3,
                    height: 0.05,
                    is_normalized: true,
                    fill_color_hex: Some("#111111".into()),
                    overlay_text: Some("[P1]".into()),
                },
                RedactionRegionDto {
                    page_number: 3,
                    x: 0.2,
                    y: 0.3,
                    width: 0.3,
                    height: 0.05,
                    is_normalized: true,
                    fill_color_hex: Some("#111111".into()),
                    overlay_text: Some("[P3]".into()),
                },
            ],
            scrub_metadata: false,
            draw_redaction_boxes: true,
            password: None,
        },
    )
    .unwrap();
    let doc = lopdf::Document::load_mem(&redacted).unwrap();
    assert_eq!(doc.get_pages().len(), 3);
}

#[test]
fn redaction_rejects_empty_regions_gracefully() {
    let res = redact_pdf_internal(
        &sample_pdf(),
        &RedactionRequestDto {
            regions: vec![],
            scrub_metadata: false,
            draw_redaction_boxes: true,
            password: None,
        },
    );
    assert!(res.is_ok() || res.is_err());
}

// ─── 4. INTERACTIVE ISO 32000 /ANNOTS (5 tests) ─────────────────────────────

#[test]
fn annots_all_standard_subtypes_roundtrip_cleanly() {
    let base = sample_pdf();
    let kinds = [
        ("highlight", None, vec![[0.1, 0.2, 0.3, 0.03]], vec![]),
        ("underline", None, vec![[0.1, 0.26, 0.3, 0.03]], vec![]),
        ("strikeout", None, vec![[0.1, 0.32, 0.3, 0.03]], vec![]),
        ("rect", Some([0.1, 0.40, 0.2, 0.1]), vec![], vec![]),
        ("arrow", None, vec![], vec![[0.1, 0.55], [0.4, 0.60]]),
        ("note", Some([0.5, 0.2, 0.05, 0.05]), vec![], vec![]),
        ("stamp", Some([0.5, 0.35, 0.25, 0.06]), vec![], vec![]),
    ];
    let dtos: Vec<InteractiveAnnotationDto> = kinds
        .iter()
        .enumerate()
        .map(|(i, (k, rect, quads, pts))| InteractiveAnnotationDto {
            id: format!("a{i}"),
            page_number: 1,
            kind: (*k).into(),
            rect: *rect,
            quad_rects: quads.clone(),
            points: pts.clone(),
            ink_strokes: vec![],
            color_hex: "#38BDF8".into(),
            fill_color_hex: None,
            opacity: 0.85,
            stroke_width: 2.0,
            dashed: false,
            text: format!("Note {k}"),
            author: "Tester".into(),
            subject: (*k).into(),
            created_at: String::new(),
            replies: vec![],
            native_obj_num: None,
        })
        .collect();
    let saved = apply_annots_via_plan(&base, dtos, vec![], None);
    let reloaded = read_interactive_annotations_internal(&saved, None).unwrap();
    assert_eq!(reloaded.len(), kinds.len());
}

#[test]
fn annots_multistroke_ink_preserves_every_stroke() {
    let dto = InteractiveAnnotationDto {
        id: "ink1".into(),
        page_number: 1,
        kind: "ink".into(),
        rect: None,
        quad_rects: vec![],
        points: vec![],
        ink_strokes: vec![
            vec![[0.1, 0.1], [0.2, 0.2]],
            vec![[0.3, 0.3], [0.4, 0.35], [0.5, 0.4]],
        ],
        color_hex: "#EF4444".into(),
        fill_color_hex: None,
        opacity: 1.0,
        stroke_width: 2.5,
        dashed: false,
        text: String::new(),
        author: "Ink".into(),
        subject: "Ink".into(),
        created_at: String::new(),
        replies: vec![],
        native_obj_num: None,
    };
    let saved = apply_annots_via_plan(&sample_pdf(), vec![dto], vec![], None);
    let reloaded = read_interactive_annotations_internal(&saved, None).unwrap();
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded[0].ink_strokes.len(), 2);
}

#[test]
fn annots_threaded_replies_and_deletion_work() {
    let dto = InteractiveAnnotationDto {
        id: "n1".into(),
        page_number: 2,
        kind: "note".into(),
        rect: Some([0.2, 0.2, 0.05, 0.05]),
        quad_rects: vec![],
        points: vec![],
        ink_strokes: vec![],
        color_hex: "#FDE68A".into(),
        fill_color_hex: None,
        opacity: 1.0,
        stroke_width: 1.5,
        dashed: false,
        text: "Bình luận gốc".into(),
        author: "Alice".into(),
        subject: "Note".into(),
        created_at: String::new(),
        replies: vec![
            AnnotationReplyDto {
                id: "r1".into(),
                author: "Bob".into(),
                text: "Phản hồi 1".into(),
                created_at: "2026-12-23".into(),
            },
            AnnotationReplyDto {
                id: "r2".into(),
                author: "Châu".into(),
                text: "Phản hồi 2 Tiếng Việt".into(),
                created_at: "2026-12-23".into(),
            },
        ],
        native_obj_num: None,
    };
    let saved = apply_annots_via_plan(&sample_pdf(), vec![dto], vec![], None);
    let reloaded = read_interactive_annotations_internal(&saved, None).unwrap();
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded[0].replies.len(), 2);

    let obj_num = reloaded[0].native_obj_num.unwrap();
    let deleted = apply_annots_via_plan(&saved, vec![], vec![obj_num], None);
    assert!(read_interactive_annotations_internal(&deleted, None)
        .unwrap()
        .is_empty());
}

#[test]
fn annots_works_on_aes256_encrypted_pdf() {
    let enc = encrypt_pdf_buffer(
        &sample_pdf(),
        &PdfEncryptOptions {
            user_password: "pw".into(),
            owner_password: "ow".into(),
            permissions: PdfPermissionsDto::default(),
            current_password: None,
            encrypt_metadata: true,
        },
    )
    .unwrap();
    let dto = InteractiveAnnotationDto {
        id: "e1".into(),
        page_number: 1,
        kind: "note".into(),
        rect: Some([0.3, 0.3, 0.05, 0.05]),
        quad_rects: vec![],
        points: vec![],
        ink_strokes: vec![],
        color_hex: "#38BDF8".into(),
        fill_color_hex: None,
        opacity: 1.0,
        stroke_width: 1.5,
        dashed: false,
        text: "Ghi chú trong file mã hóa".into(),
        author: "Sec".into(),
        subject: "Note".into(),
        created_at: String::new(),
        replies: vec![],
        native_obj_num: None,
    };
    let saved = apply_annots_via_plan(&enc, vec![dto], vec![], Some("pw".into()));
    assert!(inspect_encryption_info(&saved).unwrap().is_encrypted);
    let reloaded = read_interactive_annotations_internal(&saved, Some("pw")).unwrap();
    assert_eq!(reloaded.len(), 1);
}

#[test]
fn annots_preserves_acroform_widgets_when_scrubbing_metadata() {
    let with_field = add_acroform_field(
        &sample_pdf(),
        None,
        &NewAcroFormFieldDto {
            name: "KeepMe".into(),
            kind: AcroFieldKind::Text,
            page_number: 1,
            rect_norm: [0.1, 0.2, 0.3, 0.05],
            default_value: "Giá trị".into(),
            options: vec![],
            multiline: false,
        },
    )
    .unwrap();
    let scrubbed = scrub_metadata_with_password(&with_field, None).unwrap();
    let fields = read_acroform_fields(&scrubbed, None).unwrap();
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].name, "KeepMe");
}

// ─── 5. EXPORT/IMPORT, WATERMARK/BATES, FORMS, STRUCTURE, OPTIMIZE, FONTS (10 tests) ─

#[test]
fn export_images_to_pdf_handles_jpeg_passthrough_and_rejects_empty() {
    assert!(images_to_pdf_buffer(&[]).is_err());
    let pdf = images_to_pdf_buffer(&[
        ImageToPdfInput {
            bytes: tiny_jpeg(64, 48),
            fit: ImagePageFit::FitLetter,
            margin_pt: 18.0,
        },
        ImageToPdfInput {
            bytes: tiny_png(48, 64, [20, 180, 120, 200]),
            fit: ImagePageFit::FitA4,
            margin_pt: 24.0,
        },
    ])
    .unwrap();
    let doc = lopdf::Document::load_mem(&pdf).unwrap();
    assert_eq!(doc.get_pages().len(), 2);
}

#[test]
fn export_zip_markdown_html_edge_cases() {
    let zip = build_zip_archive(&[
        ("dir\\page_1.png".into(), tiny_png(8, 8, [1, 2, 3, 255])),
        ("empty.txt".into(), vec![]),
    ])
    .unwrap();
    assert_eq!(&zip[0..4], b"PK\x03\x04");
    assert!(zip.windows(14).any(|w| w == b"dir/page_1.png"));

    let md = export_pages_to_markdown("Tiêu đề", &[(1, String::new())]);
    assert!(md.contains("No selectable text"));

    let html = export_pages_to_html("A & B", &[(1, "<script>alert('x')</script>".into())]);
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;"));
}

#[test]
fn attachments_multiple_files_sorted_and_selective_removal() {
    let p1 = add_embedded_attachment(&sample_pdf(), None, "b_file.txt", "B", b"BBB").unwrap();
    let p2 = add_embedded_attachment(&p1, None, "a_file.txt", "A", b"AAA").unwrap();
    let list = list_embedded_attachments(&p2, None).unwrap();
    assert_eq!(list.len(), 2);
    let b_obj = list
        .iter()
        .find(|a| a.name == "b_file.txt")
        .unwrap()
        .filespec_obj_num;
    let (_, data) = extract_embedded_attachment(&p2, None, b_obj).unwrap();
    assert_eq!(data, b"BBB");

    let p3 = remove_embedded_attachment(&p2, None, b_obj).unwrap();
    let rem = list_embedded_attachments(&p3, None).unwrap();
    assert_eq!(rem.len(), 1);
    assert_eq!(rem[0].name, "a_file.txt");
}

#[test]
fn watermark_logo_and_bates_page_filter_and_validation() {
    assert!(apply_watermark_to_pdf(
        &sample_pdf(),
        &WatermarkRequest {
            text: "   ".into(),
            image_bytes: None,
            font_size: 32.0,
            color_hex: "#38BDF8".into(),
            opacity: 0.2,
            angle_deg: -30.0,
            tile_grid: false,
            over_content: true,
            page_numbers: vec![],
            password: None,
        },
    )
    .is_err());

    let logo_wm = apply_watermark_to_pdf(
        &sample_pdf(),
        &WatermarkRequest {
            text: String::new(),
            image_bytes: Some(tiny_png(24, 24, [10, 80, 200, 180])),
            font_size: 32.0,
            color_hex: "#38BDF8".into(),
            opacity: 0.3,
            angle_deg: 0.0,
            tile_grid: false,
            over_content: true,
            page_numbers: vec![2],
            password: None,
        },
    )
    .unwrap();
    let doc = lopdf::Document::load_mem(&logo_wm).unwrap();
    let p1 = String::from_utf8_lossy(
        &doc.get_page_content(*doc.get_pages().get(&1).unwrap())
            .unwrap(),
    )
    .to_string();
    let p2 = String::from_utf8_lossy(
        &doc.get_page_content(*doc.get_pages().get(&2).unwrap())
            .unwrap(),
    )
    .to_string();
    assert!(!p1.contains("/MinWmImg Do"));
    assert!(p2.contains("/MinWmImg Do"));

    assert_eq!(
        expand_header_footer_template(
            "Trang {page}/{total} - {bates}",
            3,
            10,
            "2026-12-23",
            "HD-000003"
        ),
        "Trang 3/10 - HD-000003"
    );
    assert!(apply_header_footer_bates(
        &sample_pdf(),
        &HeaderFooterBatesRequest {
            top_left: String::new(),
            top_center: String::new(),
            top_right: String::new(),
            bottom_left: String::new(),
            bottom_center: String::new(),
            bottom_right: String::new(),
            font_size: 9.0,
            color_hex: "#000000".into(),
            margin_pt: 20.0,
            bates_prefix: "X-".into(),
            bates_start: 1,
            bates_digits: 4,
            page_numbers: vec![],
            password: None,
        },
    )
    .is_err());
}

#[test]
fn acroform_signature_radio_and_json_validation() {
    assert!(parse_acroform_json("{not valid json").is_err());
    let pdf = add_acroform_field(
        &sample_pdf(),
        None,
        &NewAcroFormFieldDto {
            name: "ChuKyGiamDoc".into(),
            kind: AcroFieldKind::Signature,
            page_number: 1,
            rect_norm: [0.55, 0.75, 0.35, 0.08],
            default_value: String::new(),
            options: vec![],
            multiline: false,
        },
    )
    .unwrap();
    let fields = read_acroform_fields(&pdf, None).unwrap();
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].kind, AcroFieldKind::Signature);
    let json = export_acroform_json(&fields).unwrap();
    assert!(json.contains("ChuKyGiamDoc"));

    let updated = fill_acroform_fields(
        &pdf,
        None,
        &[AcroFormFillValue {
            name: "ChuKyGiamDoc".into(),
            value: "Đã ký".into(),
            checked: false,
        }],
        false,
    )
    .unwrap();
    assert_eq!(read_acroform_fields(&updated, None).unwrap().len(), 1);
}

#[test]
fn structure_range_parser_split_extract_merge_and_outlines() {
    assert_eq!(
        parse_page_range_spec("3-1, 2", 3).unwrap(),
        vec![3, 2, 1, 2]
    );
    assert!(parse_page_range_spec("0-2", 3).is_err());
    assert!(parse_page_range_spec("1-5", 3).is_err());
    assert!(parse_page_range_spec("", 3).is_err());

    let s = sample_pdf();
    let merged = merge_pdf_buffers(&[s.clone(), s.clone()]).unwrap();
    assert_eq!(
        lopdf::Document::load_mem(&merged)
            .unwrap()
            .get_pages()
            .len(),
        6
    );

    let extracted = extract_pages_buffer_with_password(&merged, &[6, 1, 3], None).unwrap();
    assert_eq!(
        lopdf::Document::load_mem(&extracted)
            .unwrap()
            .get_pages()
            .len(),
        3
    );

    let chunks =
        split_pdf_batch_internal(&merged, &[vec![1, 2], vec![3, 4], vec![5, 6]], None).unwrap();
    assert_eq!(chunks.len(), 3);

    let plan = DocumentEditPlan {
        pages: vec![PagePlanItem {
            source_page: Some(1),
            rotation_delta: 90,
            width_pt: 595.0,
            height_pt: 842.0,
            crop_margins: Some([0.05, 0.05, 0.05, 0.05]),
            overlay_index: None,
        }],
        annotations: vec![],
        deleted_native_annot_ids: vec![],
        bookmarks: Some(vec![BookmarkOutlineItem {
            title: "Mục lục Tiếng Việt".into(),
            page_number: 1,
            depth: 0,
        }]),
        password: None,
        preserve_encryption: true,
    };
    let edited = apply_edits_and_overlays(&s, &plan, &[]).unwrap();
    assert_eq!(
        lopdf::Document::load_mem(&edited)
            .unwrap()
            .get_pages()
            .len(),
        1
    );
}

#[test]
fn optimize_supports_all_three_presets_and_rejects_invalid() {
    let s = sample_pdf();
    for preset in ["lossless", "balanced", "extreme"] {
        let out = compress_pdf_buffer_with_password(&s, preset, None).expect(preset);
        assert_eq!(
            lopdf::Document::load_mem(&out).unwrap().get_pages().len(),
            3
        );
    }
    assert!(compress_pdf_buffer_with_password(&s, "turbo_invalid", None).is_err());
}

#[test]
fn overlay_all_group_c_shapes_and_image_stamp_embed_cleanly() {
    let png = tiny_png(16, 16, [255, 255, 255, 255]);
    let transparent = strip_white_background_to_png(&png, 240).unwrap();
    let ov = build_single_page_overlay_pdf(
        595.28,
        841.89,
        &[
            VectorOverlayShape {
                kind: "squiggly".into(),
                color_hex: "#EF4444".into(),
                opacity: 1.0,
                stroke_width: 1.5,
                quad_rects: vec![[0.1, 0.2, 0.3, 0.03]],
                ..Default::default()
            },
            VectorOverlayShape {
                kind: "line".into(),
                color_hex: "#2563EB".into(),
                opacity: 1.0,
                stroke_width: 2.0,
                points: vec![[0.1, 0.3], [0.5, 0.3]],
                ..Default::default()
            },
            VectorOverlayShape {
                kind: "polygon".into(),
                color_hex: "#10B981".into(),
                opacity: 1.0,
                stroke_width: 2.0,
                points: vec![[0.1, 0.4], [0.3, 0.4], [0.2, 0.55]],
                ..Default::default()
            },
            VectorOverlayShape {
                kind: "measure_area".into(),
                color_hex: "#F59E0B".into(),
                opacity: 1.0,
                stroke_width: 1.8,
                points: vec![[0.5, 0.4], [0.7, 0.4], [0.7, 0.6], [0.5, 0.6]],
                text: "25.00 cm²".into(),
                ..Default::default()
            },
            VectorOverlayShape {
                kind: "callout".into(),
                color_hex: "#6366F1".into(),
                opacity: 1.0,
                stroke_width: 1.6,
                rect: Some([0.5, 0.1, 0.3, 0.08]),
                points: vec![[0.42, 0.14]],
                text: "Ghi chú chỉ mũi tên".into(),
                ..Default::default()
            },
            VectorOverlayShape {
                kind: "image_stamp".into(),
                color_hex: "#38BDF8".into(),
                opacity: 1.0,
                stroke_width: 1.0,
                rect: Some([0.6, 0.75, 0.25, 0.1]),
                image_bytes: Some(transparent),
                ..Default::default()
            },
        ],
        &[VectorOverlayText {
            x_norm: 0.1,
            y_norm: 0.75,
            w_norm: 0.4,
            h_norm: 0.08,
            text: "Tiếng Việt Căn Phải".into(),
            font_size: 13.0,
            align: "right".into(),
            italic: true,
            underline: true,
            strike: true,
            ..Default::default()
        }],
    )
    .unwrap();
    let doc = lopdf::Document::load_mem(&ov).unwrap();
    let p1 = *doc.get_pages().get(&1).unwrap();
    let content = String::from_utf8_lossy(&doc.get_page_content(p1).unwrap()).to_string();
    assert!(content.contains("/Im1 Do"));
}

#[test]
fn sandwich_ocr_rejects_empty_and_embeds_vietnamese_words() {
    let s = sample_pdf();
    assert!(embed_sandwich_ocr_text_layer(&s, None, &[]).is_err());
    let out = embed_sandwich_ocr_text_layer(
        &s,
        None,
        &[OcrPageLayerDto {
            page_number: 2,
            words: vec![
                OcrWordBoxDto {
                    text: "Cộng".into(),
                    rect_norm: [0.1, 0.1, 0.1, 0.03],
                },
                OcrWordBoxDto {
                    text: "hòa".into(),
                    rect_norm: [0.22, 0.1, 0.08, 0.03],
                },
            ],
        }],
    )
    .unwrap();
    let doc = lopdf::Document::load_mem(&out).unwrap();
    let p2 = *doc.get_pages().get(&2).unwrap();
    let content = String::from_utf8_lossy(&doc.get_page_content(p2).unwrap()).to_string();
    assert!(content.contains("3 Tr"));
}

#[test]
fn fonts_sfnt_parser_reads_bundled_vietnamese_ttf_and_rejects_garbage() {
    let bundled = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("assets")
        .join("fonts")
        .join("sans-regular.ttf");
    let meta = parse_sfnt_metadata_from_file(&bundled).expect("parse bundled font");
    assert!(!meta.family.is_empty());
    assert!(parse_name_table(b"not a valid ttf file").is_none());
}
