use minpdf_sfx::format::pack_sfx;
use std::env;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().collect();
    if args.len() < 4 {
        eprintln!(
            "Usage: minpdf_sfx_pack <stub.exe> <stage_dir> <output_setup.exe> [zstd_level=19]"
        );
        return ExitCode::from(2);
    }

    let stub_path = PathBuf::from(&args[1]);
    let stage_dir = PathBuf::from(&args[2]);
    let output_path = PathBuf::from(&args[3]);
    let level: i32 = match args.get(4) {
        None => 19,
        Some(raw) => match raw.to_string_lossy().parse::<i32>() {
            Ok(v) if (1..=22).contains(&v) => v,
            _ => {
                eprintln!(
                    "ERROR: invalid zstd_level '{}' (expected integer 1..=22)",
                    raw.to_string_lossy()
                );
                return ExitCode::from(2);
            }
        },
    };

    match pack_sfx(&stub_path, &stage_dir, &output_path, level) {
        Ok((footer, raw_bytes, total_bytes)) => {
            let ratio = if raw_bytes > 0 {
                (footer.payload_len as f64 / raw_bytes as f64) * 100.0
            } else {
                100.0
            };
            println!(
                "Packed {} successfully!\n  Raw payload : {:.2} MB\n  Zstd-{level:<2}     : {:.2} MB ({:.1}%)\n  Final EXE   : {:.2} MB\n  SHA-256     : {}",
                output_path.display(),
                raw_bytes as f64 / (1024.0 * 1024.0),
                footer.payload_len as f64 / (1024.0 * 1024.0),
                ratio,
                total_bytes as f64 / (1024.0 * 1024.0),
                footer.full_hex()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("ERROR packing SFX: {e}");
            ExitCode::from(1)
        }
    }
}
