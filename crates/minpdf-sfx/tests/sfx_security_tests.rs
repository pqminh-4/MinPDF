//! Phase 6 Security & Integrity Test Suite for `minpdf-sfx`.

use minpdf_sfx::format::{pack_sfx, read_footer, validate_safe_archive_path, verify_and_extract};
use std::fs;
use std::io::Write;
use std::path::Path;

#[test]
fn rejects_parent_traversal_unix_and_windows() {
    assert!(validate_safe_archive_path(Path::new("../evil.exe")).is_err());
    assert!(validate_safe_archive_path(Path::new(r"sub\..\..\evil.dll")).is_err());
    assert!(validate_safe_archive_path(Path::new("a/b/../../c")).is_err());
}

#[test]
fn rejects_absolute_drive_and_unc_paths() {
    assert!(validate_safe_archive_path(Path::new(r"C:\Windows\System32\evil.dll")).is_err());
    assert!(validate_safe_archive_path(Path::new("/etc/passwd")).is_err());
    assert!(validate_safe_archive_path(Path::new(r"\\attacker\share\evil.exe")).is_err());
}

#[test]
fn rejects_all_windows_dos_reserved_device_names() {
    for bad in [
        "CON",
        "PRN",
        "AUX",
        "NUL",
        "COM1",
        "COM9",
        "LPT1",
        "LPT9",
        "con.txt",
        "NUL .exe",
        "sub/AUX .dll",
        "file.",
        "file ",
    ] {
        assert!(
            validate_safe_archive_path(Path::new(bad)).is_err(),
            "Path '{bad}' must be rejected"
        );
    }
}

#[test]
fn rejects_control_characters_and_windows_forbidden_chars() {
    for bad in [
        "a<b.txt",
        "a>b.txt",
        "a\"b.txt",
        "a|b.txt",
        "a?b.txt",
        "a*b.txt",
        "a\x07b.txt",
    ] {
        assert!(
            validate_safe_archive_path(Path::new(bad)).is_err(),
            "'{bad}' must fail"
        );
    }
}

#[test]
fn accepts_clean_nested_relative_paths() {
    assert!(validate_safe_archive_path(Path::new("MinPDF.exe")).is_ok());
    assert!(validate_safe_archive_path(Path::new("assets/fonts/sans-regular.ttf")).is_ok());
    assert!(validate_safe_archive_path(Path::new("sub/v3.2.0_readme.txt")).is_ok());
}

#[test]
fn pack_and_verify_detects_single_byte_payload_corruption() {
    let tmp = tempfile::tempdir().unwrap();
    let stub = tmp.path().join("stub.exe");
    let stage = tmp.path().join("stage");
    let out = tmp.path().join("out.exe");
    fs::write(&stub, b"MZ-MOCK-STUB-BINARY-0123456789ABCDEF").unwrap();
    fs::create_dir_all(&stage).unwrap();
    fs::write(stage.join("MinPDF.exe"), b"REAL-PAYLOAD-DATA").unwrap();

    pack_sfx(&stub, &stage, &out, 3).expect("pack");
    let footer = read_footer(&out).expect("footer");

    // Flip 1 byte in the compressed payload region right after stub
    let mut bytes = fs::read(&out).unwrap();
    bytes[40] ^= 0xFF;
    fs::write(&out, &bytes).unwrap();
    let dest = tmp.path().join("extract_bad");
    assert!(verify_and_extract(&out, &footer, &dest).is_err());
}

#[test]
fn read_footer_rejects_file_without_sfx_magic_footer() {
    let tmp = tempfile::tempdir().unwrap();
    let plain = tmp.path().join("plain.exe");
    fs::write(&plain, b"MZ-JUST-A-NORMAL-EXECUTABLE-NO-FOOTER-HERE").unwrap();
    assert!(read_footer(&plain).is_err());
}

#[test]
fn pack_sfx_preserves_nested_subdirectories_on_extract() {
    let tmp = tempfile::tempdir().unwrap();
    let stub = tmp.path().join("stub.exe");
    let stage = tmp.path().join("stage");
    let out = tmp.path().join("nested.exe");
    let dest = tmp.path().join("dest");
    fs::write(&stub, b"MZ-STUB-BYTES").unwrap();
    fs::create_dir_all(stage.join("nested/dir")).unwrap();
    fs::write(stage.join("MinPDF.exe"), b"EXE").unwrap();
    fs::write(stage.join("nested/dir/data.bin"), b"NESTED-CONTENT").unwrap();

    let (_, raw_bytes, _) = pack_sfx(&stub, &stage, &out, 3).unwrap();
    assert_eq!(raw_bytes, 17);
    let footer = read_footer(&out).unwrap();
    verify_and_extract(&out, &footer, &dest).unwrap();
    assert_eq!(
        fs::read(dest.join("nested/dir/data.bin")).unwrap(),
        b"NESTED-CONTENT"
    );
}

#[test]
fn pack_sfx_atomic_replacement_overwrites_existing_output_cleanly() {
    let tmp = tempfile::tempdir().unwrap();
    let stub = tmp.path().join("stub.exe");
    let stage = tmp.path().join("stage");
    let out = tmp.path().join("existing.exe");
    fs::write(&stub, b"MZ-STUB").unwrap();
    fs::create_dir_all(&stage).unwrap();
    fs::write(stage.join("a.txt"), b"v2").unwrap();
    let mut f = fs::File::create(&out).unwrap();
    f.write_all(b"old-content").unwrap();
    drop(f);

    let (_, raw_bytes, _) = pack_sfx(&stub, &stage, &out, 3).unwrap();
    assert_eq!(raw_bytes, 2);
    assert!(read_footer(&out).is_ok());
}
