use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

/// 8-byte trailer magic identifying an appended MinPDF Solid Zstd SFX archive.
pub const SFX_MAGIC: &[u8; 8] = b"MPDFSFX2";
/// Footer layout: [payload_len: u64 LE (8B)] [sha256: 32B] [magic: 8B] = 48 bytes total.
pub const FOOTER_LEN: u64 = 48;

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
/// writing the final self-extracting executable to `output_path`.
pub fn pack_sfx(
    stub_path: &Path,
    stage_dir: &Path,
    output_path: &Path,
    zstd_level: i32,
) -> io::Result<(SfxFooter, u64, u64)> {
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

    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }

    // 1. Copy stub bytes into output executable
    let stub_bytes = fs::read(stub_path)?;
    let payload_offset = stub_bytes.len() as u64;

    let out_file = File::create(output_path)?;
    let mut writer = BufWriter::with_capacity(256 * 1024, out_file);
    writer.write_all(&stub_bytes)?;

    // 2. Stream tar -> Zstd -> HashingWriter directly into output file (zero giant RAM spike!)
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
            append_dir_sorted(&mut tar_builder, stage_dir, stage_dir, &mut raw_bytes)?;
            tar_builder.finish()?;
        }
        encoder.finish()?;
    }

    let payload_len = hw.written;
    let digest = hw.hasher.finalize();
    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&digest);

    // 3. Append 48-byte footer: [payload_len: u64 LE][sha256: 32B][magic: 8B]
    writer.write_all(&payload_len.to_le_bytes())?;
    writer.write_all(&sha256)?;
    writer.write_all(SFX_MAGIC)?;
    writer.flush()?;

    Ok((
        SfxFooter {
            payload_offset,
            payload_len,
            sha256,
        },
        raw_bytes,
        payload_offset + payload_len + FOOTER_LEN,
    ))
}

fn append_dir_sorted<W: Write>(
    builder: &mut tar::Builder<W>,
    root: &Path,
    current: &Path,
    raw_bytes: &mut u64,
) -> io::Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(current)?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .collect();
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
        let meta = fs::metadata(&path)?;
        if meta.is_dir() {
            append_dir_sorted(builder, root, &path, raw_bytes)?;
        } else if meta.is_file() {
            *raw_bytes += meta.len();
            builder.append_path_with_name(&path, rel)?;
        }
    }
    Ok(())
}

/// Reads and validates the 48-byte footer at the end of a self-extracting executable.
pub fn read_footer(sfx_path: &Path) -> io::Result<SfxFooter> {
    let mut file = File::open(sfx_path)?;
    let total_len = file.metadata()?.len();
    if total_len < FOOTER_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Executable too small to contain MinPDF SFX footer",
        ));
    }

    file.seek(SeekFrom::End(-(FOOTER_LEN as i64)))?;
    let mut buf = [0u8; FOOTER_LEN as usize];
    file.read_exact(&mut buf)?;

    if &buf[40..48] != SFX_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Missing MinPDF SFX magic header (corrupted or unbundled stub)",
        ));
    }

    let payload_len = u64::from_le_bytes(buf[0..8].try_into().unwrap());
    if payload_len == 0 || payload_len + FOOTER_LEN > total_len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid payload length in MinPDF SFX footer",
        ));
    }

    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&buf[8..40]);

    Ok(SfxFooter {
        payload_offset: total_len - FOOTER_LEN - payload_len,
        payload_len,
        sha256,
    })
}

/// Verifies SHA-256 and extracts the embedded solid Zstd tar payload into `dest_dir` safely
/// (rejecting any path traversal entries).
pub fn verify_and_extract(sfx_path: &Path, footer: &SfxFooter, dest_dir: &Path) -> io::Result<()> {
    let mut file = File::open(sfx_path)?;
    file.seek(SeekFrom::Start(footer.payload_offset))?;

    // Stream-verify SHA-256 while decompressing so corrupted downloads never execute!
    struct HashingReader<R: Read> {
        inner: R,
        hasher: Sha256,
        remaining: u64,
    }
    impl<R: Read> Read for HashingReader<R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.remaining == 0 {
                return Ok(0);
            }
            let max_len = (buf.len() as u64).min(self.remaining) as usize;
            let n = self.inner.read(&mut buf[..max_len])?;
            self.hasher.update(&buf[..n]);
            self.remaining -= n as u64;
            Ok(n)
        }
    }

    fs::create_dir_all(dest_dir)?;

    let mut hr = HashingReader {
        inner: BufReader::with_capacity(256 * 1024, file),
        hasher: Sha256::new(),
        remaining: footer.payload_len,
    };

    {
        let mut decoder = zstd::stream::read::Decoder::new(&mut hr)?;
        let mut archive = tar::Archive::new(&mut decoder);
        for entry_res in archive.entries()? {
            let mut entry = entry_res?;
            let rel_path = entry.path()?.into_owned();
            // Reject absolute or parent-dir traversal paths
            if rel_path.is_absolute()
                || rel_path
                    .components()
                    .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Unsafe archive path rejected: {}", rel_path.display()),
                ));
            }
            let out_path = dest_dir.join(&rel_path);
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            entry.unpack(&out_path)?;
        }
    }

    // Drain any trailing bytes of the bounded payload slice into the SHA-256 hasher
    if hr.remaining > 0 {
        let mut sink = [0u8; 8192];
        while hr.read(&mut sink)? > 0 {}
    }

    let actual = hr.hasher.finalize();
    if actual.as_slice() != footer.sha256 {
        let _ = fs::remove_dir_all(dest_dir);
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "SHA-256 verification failed: installer package may be corrupted or incomplete",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn roundtrip_pack_verify_extract_and_detect_corruption() {
        let tmp = tempdir().unwrap();
        let stub = tmp.path().join("fake_stub.exe");
        let stage = tmp.path().join("stage");
        let out_sfx = tmp.path().join("MinPDF-Test-Setup.exe");
        let extracted = tmp.path().join("extracted");

        fs::write(&stub, b"MZ_FAKE_WINDOWS_STUB_HEADER_BYTES").unwrap();
        fs::create_dir_all(stage.join("nested")).unwrap();
        fs::write(stage.join("MinPDF.exe"), b"native-binary-content-1234567890".repeat(200)).unwrap();
        fs::write(stage.join("nested").join("info.txt"), "Xin chào MinPDF Native 2.0!").unwrap();

        let (footer, raw_bytes, total_bytes) = pack_sfx(&stub, &stage, &out_sfx, 3).unwrap();
        assert!(raw_bytes > 5000);
        assert!(total_bytes < raw_bytes);

        let parsed = read_footer(&out_sfx).unwrap();
        assert_eq!(parsed, footer);

        verify_and_extract(&out_sfx, &parsed, &extracted).unwrap();
        assert_eq!(
            fs::read_to_string(extracted.join("nested").join("info.txt")).unwrap(),
            "Xin chào MinPDF Native 2.0!"
        );
        assert_eq!(
            fs::read(extracted.join("MinPDF.exe")).unwrap(),
            b"native-binary-content-1234567890".repeat(200)
        );

        // Flip 1 byte in the compressed payload and verify corruption is caught & cleaned up!
        let mut corrupted = fs::read(&out_sfx).unwrap();
        let mid = (parsed.payload_offset + parsed.payload_len / 2) as usize;
        corrupted[mid] ^= 0xFF;
        let bad_sfx = tmp.path().join("corrupted.exe");
        fs::write(&bad_sfx, &corrupted).unwrap();

        let bad_extracted = tmp.path().join("bad_out");
        let bad_footer = read_footer(&bad_sfx).unwrap();
        let err = verify_and_extract(&bad_sfx, &bad_footer, &bad_extracted);
        assert!(err.is_err(), "Corrupted SFX payload must fail extraction/SHA-256 verification");
    }
}
