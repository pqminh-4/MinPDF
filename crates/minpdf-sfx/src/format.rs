use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use tar::EntryType;

/// 8-byte trailer magic identifying an appended MinPDF Solid Zstd SFX archive.
pub const SFX_MAGIC: &[u8; 8] = b"MPDFSFX2";
/// Footer layout: [payload_len: u64 LE (8B)] [sha256: 32B] [magic: 8B] = 48 bytes total.
pub const FOOTER_LEN: u64 = 48;
/// Safety ceiling on total extracted payload size (1 GiB) to defend against decompression bombs.
const MAX_EXTRACTED_BYTES: u64 = 1024 * 1024 * 1024;
/// Safety ceiling on raw decompressed Zstd stream bytes (extracted limit + 64 MiB for tar headers/padding).
const MAX_DECOMPRESSED_STREAM_BYTES: u64 = MAX_EXTRACTED_BYTES + 64 * 1024 * 1024;
/// Safety ceiling on archive entry count.
const MAX_ARCHIVE_ENTRIES: usize = 10_000;

/// Reader wrapper that aborts immediately if a decompressed stream exceeds `max_bytes`.
struct BombLimitedReader<R: Read> {
    inner: R,
    read_bytes: u64,
    max_bytes: u64,
}

impl<R: Read> BombLimitedReader<R> {
    fn new(inner: R, max_bytes: u64) -> Self {
        Self {
            inner,
            read_bytes: 0,
            max_bytes,
        }
    }
}

impl<R: Read> Read for BombLimitedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read_bytes = self.read_bytes.saturating_add(n as u64);
        if self.read_bytes > self.max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Decompressed Zstd stream exceeds security limit (possible decompression bomb)",
            ));
        }
        Ok(n)
    }
}

#[cfg(windows)]
fn replace_file_atomically(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
    let ok = unsafe {
        MoveFileExW(
            src_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
fn replace_file_atomically(src: &Path, dst: &Path) -> io::Result<()> {
    fs::rename(src, dst)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SfxFooter {
    pub payload_offset: u64,
    pub payload_len: u64,
    pub sha256: [u8; 32],
}

impl SfxFooter {
    pub fn short_hex(&self) -> String {
        hex::encode(&self.sha256[..6])
    }

    pub fn full_hex(&self) -> String {
        hex::encode(self.sha256)
    }
}

/// Packs `stage_dir` into a single solid Zstd-compressed tar stream appended to `stub_path`,
/// writing atomically to `output_path`.
pub fn pack_sfx(
    stub_path: &Path,
    stage_dir: &Path,
    output_path: &Path,
    zstd_level: i32,
) -> io::Result<(SfxFooter, u64, u64)> {
    if !(1..=22).contains(&zstd_level) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Invalid Zstd compression level {zstd_level} (must be 1..=22)"),
        ));
    }
    if !stub_path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("SFX stub not found: {}", stub_path.display()),
        ));
    }
    if !stage_dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Stage directory not found: {}", stage_dir.display()),
        ));
    }

    let parent = output_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let stub_bytes = fs::read(stub_path)?;
    if stub_bytes.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "SFX stub executable is empty",
        ));
    }
    let payload_offset = stub_bytes.len() as u64;

    // Write into a temporary file next to `output_path` and rename atomically on success
    let temp_name = format!(
        ".{}.tmp-{}",
        output_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("minpdf-sfx"),
        std::process::id()
    );
    let temp_path = parent.join(temp_name);

    let result = (|| -> io::Result<(SfxFooter, u64, u64)> {
        let out_file = File::create(&temp_path)?;
        let mut writer = BufWriter::with_capacity(256 * 1024, out_file);
        writer.write_all(&stub_bytes)?;

        struct HashingWriter<'a, W: Write> {
            inner: &'a mut W,
            hasher: Sha256,
            written: u64,
        }
        impl<'a, W: Write> Write for HashingWriter<'a, W> {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                let n = self.inner.write(buf)?;
                self.hasher.update(&buf[..n]);
                self.written += n as u64;
                Ok(n)
            }
            fn flush(&mut self) -> io::Result<()> {
                self.inner.flush()
            }
        }

        let mut hw = HashingWriter {
            inner: &mut writer,
            hasher: Sha256::new(),
            written: 0,
        };

        let mut raw_bytes: u64 = 0;
        let mut file_count: usize = 0;
        {
            let mut encoder = zstd::stream::write::Encoder::new(&mut hw, zstd_level)?;
            let _ = encoder.multithread(
                std::thread::available_parallelism()
                    .map(|n| n.get() as u32)
                    .unwrap_or(4),
            );
            {
                let mut tar_builder = tar::Builder::new(&mut encoder);
                tar_builder.follow_symlinks(false);
                append_dir_sorted(
                    &mut tar_builder,
                    stage_dir,
                    stage_dir,
                    &mut raw_bytes,
                    &mut file_count,
                )?;
                tar_builder.finish()?;
            }
            encoder.finish()?;
        }

        if file_count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Stage directory contains 0 regular files",
            ));
        }

        let payload_len = hw.written;
        let digest = hw.hasher.finalize();
        let mut sha256 = [0u8; 32];
        sha256.copy_from_slice(&digest);

        // Append 48-byte footer: [payload_len: u64 LE][sha256: 32B][magic: 8B]
        writer.write_all(&payload_len.to_le_bytes())?;
        writer.write_all(&sha256)?;
        writer.write_all(SFX_MAGIC)?;
        writer.flush()?;
        writer.into_inner()?.sync_all()?;

        let total_len = payload_offset
            .checked_add(payload_len)
            .and_then(|v| v.checked_add(FOOTER_LEN))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "SFX size overflow"))?;

        Ok((
            SfxFooter {
                payload_offset,
                payload_len,
                sha256,
            },
            raw_bytes,
            total_len,
        ))
    })();

    match result {
        Ok(res) => {
            if let Err(e) = replace_file_atomically(&temp_path, output_path) {
                let _ = fs::remove_file(&temp_path);
                return Err(e);
            }
            Ok(res)
        }
        Err(e) => {
            let _ = fs::remove_file(&temp_path);
            Err(e)
        }
    }
}

fn append_dir_sorted<W: Write>(
    builder: &mut tar::Builder<W>,
    root: &Path,
    current: &Path,
    raw_bytes: &mut u64,
    file_count: &mut usize,
) -> io::Result<()> {
    let mut entries: Vec<PathBuf> = Vec::new();
    for entry_res in fs::read_dir(current)? {
        let entry = entry_res?;
        entries.push(entry.path());
    }
    // Group by extension then filename to maximize solid Zstd dictionary reuse across similar DLLs!
    entries.sort_by(|a, b| {
        let ext_a = a.extension().and_then(|s| s.to_str()).unwrap_or("");
        let ext_b = b.extension().and_then(|s| s.to_str()).unwrap_or("");
        ext_a.cmp(ext_b).then_with(|| a.cmp(b))
    });

    for path in entries {
        let rel = path.strip_prefix(root).map_err(|e| {
            io::Error::new(io::ErrorKind::InvalidInput, format!("strip_prefix: {e}"))
        })?;
        // Use symlink_metadata (NOT metadata) so symlinks are never followed or packed!
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Refusing to pack symlink in stage dir: {}", path.display()),
            ));
        }
        if meta.is_dir() {
            append_dir_sorted(builder, root, &path, raw_bytes, file_count)?;
        } else if meta.is_file() {
            *raw_bytes = raw_bytes.saturating_add(meta.len());
            *file_count += 1;
            builder.append_path_with_name(&path, rel)?;
        }
    }
    Ok(())
}

/// If `file` is a PE executable signed with Authenticode (`IMAGE_DIRECTORY_ENTRY_SECURITY`),
/// returns the file offset where the appended Authenticode Certificate Table begins so we
/// can locate the `MPDFSFX2` footer immediately before the signature (and its 0..7B alignment pad).
fn pe_security_table_offset(file: &mut File, total_len: u64) -> Option<u64> {
    if total_len < 0x40 {
        return None;
    }
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos).ok()?;
    if &dos[0..2] != b"MZ" {
        return None;
    }
    let e_lfanew = u32::from_le_bytes(dos[60..64].try_into().ok()?) as u64;
    if e_lfanew.checked_add(24)? > total_len {
        return None;
    }
    file.seek(SeekFrom::Start(e_lfanew)).ok()?;
    let mut pe_hdr = [0u8; 24];
    file.read_exact(&mut pe_hdr).ok()?;
    if &pe_hdr[0..4] != b"PE\0\0" {
        return None;
    }
    let opt_size = u16::from_le_bytes(pe_hdr[20..22].try_into().ok()?) as u64;
    let opt_offset = e_lfanew + 24;
    if opt_size < 128 || opt_offset.checked_add(opt_size)? > total_len {
        return None;
    }

    let mut opt = vec![0u8; opt_size.min(512) as usize];
    file.read_exact(&mut opt).ok()?;
    let magic = u16::from_le_bytes(opt[0..2].try_into().ok()?);
    // DataDirectory starts at offset 96 (PE32) or 112 (PE32+); entry #4 (Security) is +32 bytes.
    let (num_rva_off, sec_dir_off) = match magic {
        0x010B => (92usize, 96usize + 4 * 8),
        0x020B => (108usize, 112usize + 4 * 8),
        _ => return None,
    };
    if sec_dir_off + 8 > opt.len() {
        return None;
    }
    let num_rva = u32::from_le_bytes(opt[num_rva_off..num_rva_off + 4].try_into().ok()?);
    if num_rva <= 4 {
        return None;
    }
    // For IMAGE_DIRECTORY_ENTRY_SECURITY, VirtualAddress is actually a FILE OFFSET!
    let cert_file_offset =
        u32::from_le_bytes(opt[sec_dir_off..sec_dir_off + 4].try_into().ok()?) as u64;
    let cert_size =
        u32::from_le_bytes(opt[sec_dir_off + 4..sec_dir_off + 8].try_into().ok()?) as u64;
    if cert_file_offset >= FOOTER_LEN
        && cert_size > 0
        && cert_file_offset
            .checked_add(cert_size)
            .is_some_and(|end| end <= total_len)
    {
        Some(cert_file_offset)
    } else {
        None
    }
}

fn try_read_footer_ending_at(file: &mut File, footer_end: u64) -> io::Result<Option<SfxFooter>> {
    if footer_end < FOOTER_LEN {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(footer_end - FOOTER_LEN))?;
    let mut buf = [0u8; FOOTER_LEN as usize];
    file.read_exact(&mut buf)?;
    if &buf[40..48] != SFX_MAGIC {
        return Ok(None);
    }

    let payload_len = u64::from_le_bytes(buf[0..8].try_into().unwrap());
    let max_payload = footer_end.saturating_sub(FOOTER_LEN);
    if payload_len == 0 || payload_len >= max_payload {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid payload length in MinPDF SFX footer",
        ));
    }

    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&buf[8..40]);

    Ok(Some(SfxFooter {
        payload_offset: max_payload - payload_len,
        payload_len,
        sha256,
    }))
}

/// Reads and validates the 48-byte footer at the end of a self-extracting executable,
/// transparently handling Authenticode-signed executables (`IMAGE_DIRECTORY_ENTRY_SECURITY` + 8-byte alignment).
pub fn read_footer(sfx_path: &Path) -> io::Result<SfxFooter> {
    let mut file = File::open(sfx_path)?;
    let total_len = file.metadata()?.len();
    if total_len < FOOTER_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Executable too small to contain MinPDF SFX footer",
        ));
    }

    // 1. Standard unsigned EOF footer
    if let Some(footer) = try_read_footer_ending_at(&mut file, total_len)? {
        return Ok(footer);
    }

    // 2. Authenticode-signed PE: certificate table sits after the footer (+ 0..7 zero alignment bytes)
    if let Some(cert_offset) = pe_security_table_offset(&mut file, total_len) {
        for pad in 0u64..8 {
            if let Some(end) = cert_offset.checked_sub(pad) {
                if pad > 0 {
                    let mut pad_buf = [0u8; 7];
                    file.seek(SeekFrom::Start(end))?;
                    file.read_exact(&mut pad_buf[..pad as usize])?;
                    if !pad_buf[..pad as usize].iter().all(|&b| b == 0) {
                        continue;
                    }
                }
                if let Some(footer) = try_read_footer_ending_at(&mut file, end)? {
                    return Ok(footer);
                }
            }
        }
    }

    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "Missing MinPDF SFX magic header (corrupted or unbundled stub)",
    ))
}

fn is_windows_reserved_name(segment: &str) -> bool {
    let stem = segment
        .split('.')
        .next()
        .unwrap_or(segment)
        .trim_end_matches([' ', '.']);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub fn validate_safe_archive_path(rel_path: &Path) -> io::Result<()> {
    if rel_path.as_os_str().is_empty() || rel_path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Unsafe empty or absolute archive path: {}",
                rel_path.display()
            ),
        ));
    }
    let raw_str = rel_path.to_string_lossy();
    if raw_str.contains('\\') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Backslash path separator rejected in tar entry: {}",
                rel_path.display()
            ),
        ));
    }
    let mut normal_count = 0usize;
    for comp in rel_path.components() {
        match comp {
            Component::Normal(seg) => {
                normal_count += 1;
                let s = seg.to_string_lossy();
                let has_forbidden_char = s.chars().any(|c| {
                    (c as u32) < 0x20
                        || matches!(c, '<' | '>' | '"' | '|' | '?' | '*' | ':' | '\\' | '/')
                });
                if s.is_empty()
                    || has_forbidden_char
                    || s.ends_with(' ')
                    || s.ends_with('.')
                    || is_windows_reserved_name(&s)
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("Unsafe Windows filename segment rejected: '{}'", s),
                    ));
                }
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "Unsafe archive path component rejected: {}",
                        rel_path.display()
                    ),
                ));
            }
        }
    }
    if normal_count == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Archive entry resolves to root directory",
        ));
    }
    Ok(())
}

/// Verifies SHA-256 of the bounded payload **BEFORE** writing any file to disk,
/// then safely extracts regular files & directories into `dest_dir` with full
/// symlink/hardlink/traversal/ADS/bomb protection and automatic cleanup on error.
pub fn verify_and_extract(sfx_path: &Path, footer: &SfxFooter, dest_dir: &Path) -> io::Result<()> {
    verify_and_extract_with_limits(
        sfx_path,
        footer,
        dest_dir,
        MAX_EXTRACTED_BYTES,
        MAX_DECOMPRESSED_STREAM_BYTES,
    )
}

fn verify_and_extract_with_limits(
    sfx_path: &Path,
    footer: &SfxFooter,
    dest_dir: &Path,
    max_extracted_bytes: u64,
    max_decompressed_stream: u64,
) -> io::Result<()> {
    // Open ONE File handle and reuse it across Pass 1 (SHA-256) and Pass 2 (extract) to avoid TOCTOU.
    let mut file = File::open(sfx_path)?;

    // PASS 1: Verify SHA-256 BEFORE creating directories or unpacking a single byte!
    {
        file.seek(SeekFrom::Start(footer.payload_offset))?;
        let mut reader = BufReader::with_capacity(256 * 1024, (&mut file).take(footer.payload_len));
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        let mut total_read = 0u64;
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            total_read += n as u64;
        }
        if total_read != footer.payload_len {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Truncated SFX payload during SHA-256 pre-verification",
            ));
        }
        let actual = hasher.finalize();
        if actual.as_slice() != footer.sha256 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "SHA-256 verification failed: installer package may be corrupted or incomplete",
            ));
        }
    }

    // PASS 2: Safe extraction with automatic drop-guard cleanup on any failure
    struct CleanupGuard<'a> {
        dir: &'a Path,
        created_fresh: bool,
        armed: bool,
    }
    impl<'a> Drop for CleanupGuard<'a> {
        fn drop(&mut self) {
            if self.armed && self.created_fresh {
                let _ = fs::remove_dir_all(self.dir);
            }
        }
    }

    let created_fresh = !dest_dir.exists();
    fs::create_dir_all(dest_dir)?;
    let mut guard = CleanupGuard {
        dir: dest_dir,
        created_fresh,
        armed: true,
    };

    file.seek(SeekFrom::Start(footer.payload_offset))?;
    let bounded = BufReader::with_capacity(256 * 1024, (&mut file).take(footer.payload_len));
    let decoder = zstd::stream::read::Decoder::new(bounded)?;
    let mut limited_decoder = BombLimitedReader::new(decoder, max_decompressed_stream);
    let mut archive = tar::Archive::new(&mut limited_decoder);

    let mut total_extracted: u64 = 0;
    let mut entry_count: usize = 0;

    for entry_res in archive.entries()? {
        let mut entry = entry_res?;
        entry_count += 1;
        if entry_count > MAX_ARCHIVE_ENTRIES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Archive exceeds maximum allowed entry count",
            ));
        }

        let entry_type = entry.header().entry_type();
        if !matches!(entry_type, EntryType::Regular | EntryType::Directory) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Forbidden archive entry type rejected: {entry_type:?}"),
            ));
        }

        let rel_path = entry.path()?.into_owned();
        validate_safe_archive_path(&rel_path)?;

        let entry_size = entry.header().size()?;
        total_extracted = total_extracted.saturating_add(entry_size);
        if total_extracted > max_extracted_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Archive decompressed size exceeds security limit",
            ));
        }

        entry.unpack_in(dest_dir)?;
    }

    // Drain any trailing decompressed data through the bomb limiter so hidden trailing bombs are caught too.
    let mut drain = [0u8; 8192];
    while limited_decoder.read(&mut drain)? > 0 {}

    guard.armed = false;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn roundtrip_pack_verify_extract_and_detect_corruption() {
        let dir = tempdir().unwrap();
        let stub = dir.path().join("fake_stub.exe");
        let stage = dir.path().join("stage");
        let nested = stage.join("sub");
        let output = dir.path().join("MinPDF-Setup.exe");
        let extracted = dir.path().join("out");

        fs::write(&stub, b"MZ-FAKE-STUB-BINARY-HEADER-1234567890").unwrap();
        fs::create_dir_all(&nested).unwrap();
        fs::write(stage.join("MinPDF.Setup.exe"), b"setup-payload-bytes").unwrap();
        fs::write(nested.join("data.bin"), vec![0xAB; 65536]).unwrap();

        let (footer, raw_bytes, total_bytes) = pack_sfx(&stub, &stage, &output, 3).unwrap();
        assert!(raw_bytes >= 65536);
        assert!(total_bytes > footer.payload_len);

        let read_back = read_footer(&output).unwrap();
        assert_eq!(read_back, footer);

        verify_and_extract(&output, &read_back, &extracted).unwrap();
        assert_eq!(
            fs::read(extracted.join("MinPDF.Setup.exe")).unwrap(),
            b"setup-payload-bytes"
        );
        assert_eq!(
            fs::read(extracted.join("sub").join("data.bin")).unwrap(),
            vec![0xAB; 65536]
        );

        // Corrupt 1 payload byte -> MUST fail BEFORE creating extract_corrupt directory!
        let mut raw_exe = fs::read(&output).unwrap();
        let corrupt_idx = footer.payload_offset as usize + 4;
        raw_exe[corrupt_idx] ^= 0xFF;
        fs::write(&output, &raw_exe).unwrap();

        let bad_dir = dir.path().join("out_corrupt");
        let err = verify_and_extract(&output, &read_back, &bad_dir);
        assert!(err.is_err());
        assert!(
            !bad_dir.exists(),
            "Verify-before-extract must not create dest_dir on hash mismatch"
        );
    }

    #[test]
    fn authenticode_trailing_certificate_table_preserves_footer_discovery() {
        let dir = tempdir().unwrap();
        let stub = dir.path().join("pe_stub.exe");
        let stage = dir.path().join("stage");
        let output = dir.path().join("MinPDF-Signed.exe");
        let extracted = dir.path().join("out");

        // Construct minimal valid PE32+ header (e_lfanew = 0x40, OptHdr magic 0x020B, DataDir[4] Security)
        let mut pe = vec![0u8; 512];
        pe[0..2].copy_from_slice(b"MZ");
        pe[60..64].copy_from_slice(&0x40u32.to_le_bytes());
        pe[0x40..0x44].copy_from_slice(b"PE\0\0");
        pe[0x40 + 20..0x40 + 22].copy_from_slice(&240u16.to_le_bytes()); // SizeOfOptionalHeader
        let opt = 0x40 + 24;
        pe[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes()); // PE32+
        pe[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes

        fs::write(&stub, &pe).unwrap();
        fs::create_dir_all(&stage).unwrap();
        fs::write(stage.join("MinPDF.exe"), b"hello signed native").unwrap();

        let (orig_footer, _, _) = pack_sfx(&stub, &stage, &output, 3).unwrap();

        // Simulate `signtool.exe`: align to 8 bytes with zero padding + append PKCS#7 WIN_CERTIFICATE
        let mut signed = fs::read(&output).unwrap();
        while !signed.len().is_multiple_of(8) {
            signed.push(0);
        }
        let cert_offset = signed.len() as u32;
        let fake_cert = vec![0x30u8; 128];
        let cert_size = fake_cert.len() as u32;
        signed.extend_from_slice(&fake_cert);
        // Patch IMAGE_DIRECTORY_ENTRY_SECURITY (VirtualAddress = file offset, Size = cert_size)
        let sec_dir = opt + 112 + 4 * 8;
        signed[sec_dir..sec_dir + 4].copy_from_slice(&cert_offset.to_le_bytes());
        signed[sec_dir + 4..sec_dir + 8].copy_from_slice(&cert_size.to_le_bytes());
        fs::write(&output, &signed).unwrap();

        let discovered =
            read_footer(&output).expect("Authenticode-signed SFX footer must still be found!");
        assert_eq!(discovered, orig_footer);
        verify_and_extract(&output, &discovered, &extracted).unwrap();
        assert_eq!(
            fs::read(extracted.join("MinPDF.exe")).unwrap(),
            b"hello signed native"
        );
    }

    #[test]
    fn rejects_symlink_entry_and_integer_overflow_footer() {
        let dir = tempdir().unwrap();

        // Build a crafted SFX containing a tar Symlink entry (even with valid SHA-256!)
        let stub_bytes = b"MZ-STUB-0123456789";
        let mut compressed = Vec::new();
        {
            let mut enc = zstd::stream::write::Encoder::new(&mut compressed, 3).unwrap();
            {
                let mut tb = tar::Builder::new(&mut enc);
                let mut hdr = tar::Header::new_gnu();
                hdr.set_entry_type(EntryType::Symlink);
                hdr.set_size(0);
                hdr.set_cksum();
                tb.append_link(&mut hdr, "escape_link", "C:\\Windows")
                    .unwrap();
                tb.finish().unwrap();
            }
            enc.finish().unwrap();
        }
        let hash: [u8; 32] = Sha256::digest(&compressed).into();
        let mut sfx_bytes = stub_bytes.to_vec();
        sfx_bytes.extend_from_slice(&compressed);
        sfx_bytes.extend_from_slice(&(compressed.len() as u64).to_le_bytes());
        sfx_bytes.extend_from_slice(&hash);
        sfx_bytes.extend_from_slice(SFX_MAGIC);

        let evil_exe = dir.path().join("evil.exe");
        fs::write(&evil_exe, &sfx_bytes).unwrap();
        let footer = read_footer(&evil_exe).unwrap();
        let out_dir = dir.path().join("evil_out");
        let res = verify_and_extract(&evil_exe, &footer, &out_dir);
        assert!(res.is_err(), "Symlink entry MUST be rejected");
        assert!(
            !out_dir.exists(),
            "Drop guard MUST clean up dest_dir on extraction error"
        );

        // Overflow payload_len = u64::MAX must be cleanly rejected
        let mut ovf = vec![0u8; 128];
        let start = ovf.len() - FOOTER_LEN as usize;
        ovf[start..start + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        ovf[start + 40..start + 48].copy_from_slice(SFX_MAGIC);
        let ovf_exe = dir.path().join("ovf.exe");
        fs::write(&ovf_exe, &ovf).unwrap();
        assert!(read_footer(&ovf_exe).is_err());
    }

    #[test]
    fn rejects_windows_reserved_trailing_spaces_and_forbidden_chars() {
        for bad in [
            "CON .txt",
            "con   .exe",
            "NUL.txt",
            "LPT1 .bin",
            "bad<name>.txt",
            "bad*glob.txt",
            "bad?mark.txt",
            "bad|pipe.txt",
            "bad\"quote.txt",
            "ctrl\x07char.txt",
            "ads:stream.txt",
            "../escape.txt",
            "sub\\..\\escape.txt",
            "trailing_space ",
            "trailing_dot.",
        ] {
            assert!(
                validate_safe_archive_path(Path::new(bad)).is_err(),
                "Expected path '{bad}' to be rejected"
            );
        }
        assert!(validate_safe_archive_path(Path::new("MinPDF.exe")).is_ok());
        assert!(validate_safe_archive_path(Path::new("sub/pdfium.dll")).is_ok());
    }

    #[test]
    fn blocks_zstd_decompression_bomb_and_preserves_preexisting_dir() {
        let dir = tempdir().unwrap();
        let stub_bytes = b"MZ-STUB-BOMB-TEST";

        // Build a valid tar containing a tiny file followed by 2 MiB of trailing zeros compressed via Zstd.
        let mut compressed = Vec::new();
        {
            let mut enc = zstd::stream::write::Encoder::new(&mut compressed, 3).unwrap();
            {
                let mut tb = tar::Builder::new(&mut enc);
                let mut hdr = tar::Header::new_gnu();
                hdr.set_size(4);
                hdr.set_mode(0o644);
                hdr.set_cksum();
                tb.append_data(&mut hdr, "tiny.txt", &b"abcd"[..]).unwrap();
                tb.finish().unwrap();
            }
            // Append 2 MiB of zero bomb bytes inside the Zstd stream after tar EOF
            let zeros = vec![0u8; 2 * 1024 * 1024];
            enc.write_all(&zeros).unwrap();
            enc.finish().unwrap();
        }

        let hash: [u8; 32] = Sha256::digest(&compressed).into();
        let mut sfx_bytes = stub_bytes.to_vec();
        sfx_bytes.extend_from_slice(&compressed);
        sfx_bytes.extend_from_slice(&(compressed.len() as u64).to_le_bytes());
        sfx_bytes.extend_from_slice(&hash);
        sfx_bytes.extend_from_slice(SFX_MAGIC);

        let bomb_exe = dir.path().join("bomb.exe");
        fs::write(&bomb_exe, &sfx_bytes).unwrap();
        let footer = read_footer(&bomb_exe).unwrap();

        // Pre-existing directory with user file MUST NOT be wiped on failure!
        let existing_dir = dir.path().join("preexisting");
        fs::create_dir_all(&existing_dir).unwrap();
        let sentinel = existing_dir.join("keep_me.txt");
        fs::write(&sentinel, b"important").unwrap();

        let res = verify_and_extract_with_limits(
            &bomb_exe,
            &footer,
            &existing_dir,
            256 * 1024,
            512 * 1024,
        );
        assert!(res.is_err(), "Zstd bomb stream MUST be rejected");
        assert!(
            sentinel.is_file(),
            "CleanupGuard MUST NOT delete a pre-existing directory on extraction failure"
        );
    }

    #[test]
    fn allows_zero_byte_marker_file_in_stage_dir() {
        let dir = tempdir().unwrap();
        let stub = dir.path().join("stub.exe");
        let stage = dir.path().join("stage");
        let output = dir.path().join("out.exe");
        let extracted = dir.path().join("extracted");

        fs::write(&stub, b"MZ-STUB-ZERO-BYTE").unwrap();
        fs::create_dir_all(&stage).unwrap();
        fs::write(stage.join(".marker"), b"").unwrap();

        let (footer, raw_bytes, _) = pack_sfx(&stub, &stage, &output, 3).unwrap();
        assert_eq!(raw_bytes, 0);
        verify_and_extract(&output, &footer, &extracted).unwrap();
        assert!(extracted.join(".marker").is_file());
    }
}
