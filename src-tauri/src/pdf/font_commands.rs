use crate::pdf::io_commands::{
    is_forbidden_system_path, normalize_windows_display_path, to_windows_fs_path, AuthorizedPaths,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use tauri::ipc::Response;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemFontFamilyDto {
    pub family: String,
    pub regular_path: Option<String>,
    pub bold_path: Option<String>,
    pub italic_path: Option<String>,
    pub bold_italic_path: Option<String>,
    pub default_path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FontVariantSlot {
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

#[derive(Debug, Clone)]
pub struct ParsedFontMeta {
    pub family: String,
    pub subfamily: String,
}

fn read_u16_be(buf: &[u8], offset: usize) -> Option<u16> {
    let slice = buf.get(offset..offset + 2)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_u32_be(buf: &[u8], offset: usize) -> Option<u32> {
    let slice = buf.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn decode_name_bytes(platform_id: u16, encoding_id: u16, raw: &[u8]) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    if platform_id == 0 || (platform_id == 3 && (encoding_id == 1 || encoding_id == 10)) {
        if !raw.len().is_multiple_of(2) {
            return None;
        }
        let u16s: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        let s = String::from_utf16_lossy(&u16s).trim().replace('\0', "");
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    } else if platform_id == 1 && encoding_id == 0 {
        let s: String = raw
            .iter()
            .filter(|&&b| b != 0)
            .map(|&b| b as char)
            .collect::<String>()
            .trim()
            .to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    } else {
        None
    }
}

fn platform_priority(platform_id: u16, encoding_id: u16, language_id: u16) -> u8 {
    if platform_id == 3 && (encoding_id == 1 || encoding_id == 10) {
        if language_id == 0x0409 {
            return 5; // Windows Unicode English US
        }
        return 4;
    }
    if platform_id == 0 {
        return 3; // Generic Unicode
    }
    if platform_id == 1 && encoding_id == 0 {
        if language_id == 0 {
            return 2; // Mac Roman English
        }
        return 1;
    }
    0
}

/// Fast SFNT header + `name` table reader that seeks directly to the `name` table without loading
/// glyph outlines into memory. Rejects TTC font collections and non-SFNT files cleanly.
pub fn parse_sfnt_metadata_from_file(path: &Path) -> Option<ParsedFontMeta> {
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; 12];
    file.read_exact(&mut header).ok()?;

    // Supported SFNT tags: TrueType (0x00010000), OpenType CFF ("OTTO"), Apple TrueType ("true")
    let sfnt_tag = &header[0..4];
    if sfnt_tag != [0x00, 0x01, 0x00, 0x00] && sfnt_tag != b"OTTO" && sfnt_tag != b"true" {
        return None;
    }

    let num_tables = read_u16_be(&header, 4)? as usize;
    if num_tables == 0 || num_tables > 256 {
        return None;
    }

    let mut dir_buf = vec![0u8; num_tables * 16];
    file.read_exact(&mut dir_buf).ok()?;

    let mut name_offset = 0u32;
    let mut name_length = 0u32;
    for i in 0..num_tables {
        let base = i * 16;
        if &dir_buf[base..base + 4] == b"name" {
            name_offset = read_u32_be(&dir_buf, base + 8)?;
            name_length = read_u32_be(&dir_buf, base + 12)?;
            break;
        }
    }

    if name_offset == 0 || !(6..=2 * 1024 * 1024).contains(&name_length) {
        return None;
    }

    file.seek(SeekFrom::Start(name_offset as u64)).ok()?;
    let mut name_buf = vec![0u8; name_length as usize];
    file.read_exact(&mut name_buf).ok()?;

    parse_name_table(&name_buf)
}

fn parse_name_table(buf: &[u8]) -> Option<ParsedFontMeta> {
    let count = read_u16_be(buf, 2)? as usize;
    let string_offset = read_u16_be(buf, 4)? as usize;
    if string_offset > buf.len() {
        return None;
    }

    let mut fam_1: Option<(u8, String)> = None;
    let mut fam_16: Option<(u8, String)> = None;
    let mut sub_2: Option<(u8, String)> = None;
    let mut sub_17: Option<(u8, String)> = None;

    for i in 0..count {
        let rec = 6 + i * 12;
        if rec + 12 > buf.len() {
            break;
        }
        let platform_id = read_u16_be(buf, rec)?;
        let encoding_id = read_u16_be(buf, rec + 2)?;
        let language_id = read_u16_be(buf, rec + 4)?;
        let name_id = read_u16_be(buf, rec + 6)?;
        let length = read_u16_be(buf, rec + 8)? as usize;
        let offset = read_u16_be(buf, rec + 10)? as usize;

        if name_id != 1 && name_id != 2 && name_id != 16 && name_id != 17 {
            continue;
        }

        let prio = platform_priority(platform_id, encoding_id, language_id);
        if prio == 0 {
            continue;
        }

        let start = string_offset.checked_add(offset)?;
        let end = start.checked_add(length)?;
        let slice = buf.get(start..end)?;
        let Some(text) = decode_name_bytes(platform_id, encoding_id, slice) else {
            continue;
        };

        let target = match name_id {
            1 => &mut fam_1,
            2 => &mut sub_2,
            16 => &mut fam_16,
            17 => &mut sub_17,
            _ => continue,
        };
        if target.as_ref().map(|(p, _)| prio > *p).unwrap_or(true) {
            *target = Some((prio, text));
        }
    }

    let family = fam_16
        .map(|(_, s)| s)
        .or_else(|| fam_1.map(|(_, s)| s))?;
    let subfamily = sub_17
        .map(|(_, s)| s)
        .or_else(|| sub_2.map(|(_, s)| s))
        .unwrap_or_else(|| "Regular".to_string());

    if family.starts_with('.') {
        // Skip hidden internal OS system fonts (e.g., macOS `.SFNS`)
        return None;
    }

    Some(ParsedFontMeta { family, subfamily })
}

/// Classifies subfamily into one of 4 slots + a specificity priority score (higher wins).
fn classify_subfamily(subfamily: &str) -> (FontVariantSlot, u8) {
    let low = subfamily.trim().to_ascii_lowercase();
    let is_italic = low.contains("italic") || low.contains("oblique") || low.contains("slanted");
    let is_exact_bold = low == "bold" || low == "bold italic" || low == "bold oblique";
    let is_heavy_bold = low.contains("bold")
        && !low.contains("semibold")
        && !low.contains("semi bold")
        && !low.contains("demibold")
        && !low.contains("extrabold")
        && !low.contains("ultrabold");
    let is_any_bold = low.contains("bold") || low.contains("heavy") || low.contains("black");

    if is_any_bold && is_italic {
        let score = if is_exact_bold {
            100
        } else if is_heavy_bold {
            85
        } else {
            50
        };
        return (FontVariantSlot::BoldItalic, score);
    }

    if is_any_bold {
        let score = if is_exact_bold {
            100
        } else if is_heavy_bold {
            85
        } else {
            50
        };
        return (FontVariantSlot::Bold, score);
    }

    if is_italic {
        let score = if low == "italic" || low == "oblique" {
            100
        } else if low.contains("regular") || low.contains("normal") || low.contains("book") {
            85
        } else {
            55
        };
        return (FontVariantSlot::Italic, score);
    }

    let score = if low == "regular" || low == "normal" || low == "roman" || low.is_empty() {
        100
    } else if low == "book" || low == "medium" {
        80
    } else if low.contains("light") || low.contains("thin") || low.contains("condensed") {
        40
    } else {
        60
    };
    (FontVariantSlot::Regular, score)
}

pub fn allowed_system_font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    #[cfg(target_os = "windows")]
    {
        if let Ok(windir) = std::env::var("WINDIR") {
            dirs.push(PathBuf::from(windir).join("Fonts"));
        } else {
            dirs.push(PathBuf::from(r"C:\Windows\Fonts"));
        }
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            dirs.push(
                PathBuf::from(local_app)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Fonts"),
            );
        }
    }

    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/Library/Fonts"));
        if let Ok(home) = std::env::var("HOME") {
            dirs.push(PathBuf::from(home).join("Library").join("Fonts"));
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        if let Ok(home) = std::env::var("HOME") {
            dirs.push(PathBuf::from(&home).join(".local/share/fonts"));
            dirs.push(PathBuf::from(home).join(".fonts"));
        }
    }

    dirs.into_iter()
        .filter(|d| d.is_dir())
        .map(|d| d.canonicalize().unwrap_or(d))
        .collect()
}

fn collect_font_files_recursive(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_font_files_recursive(&path, depth - 1, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf") {
                out.push(path);
            }
        }
    }
}

fn clean_display_path(p: &Path) -> String {
    p.canonicalize()
        .unwrap_or_else(|_| p.to_path_buf())
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string()
}

struct FamilyAccumulator {
    display_name: String,
    regular: Option<(u8, String)>,
    bold: Option<(u8, String)>,
    italic: Option<(u8, String)>,
    bold_italic: Option<(u8, String)>,
}

pub fn list_system_fonts_internal() -> Vec<SystemFontFamilyDto> {
    let dirs = allowed_system_font_dirs();
    let mut font_files = Vec::new();
    for dir in &dirs {
        collect_font_files_recursive(dir, 3, &mut font_files);
    }

    let mut families: BTreeMap<String, FamilyAccumulator> = BTreeMap::new();

    for file_path in font_files {
        let Some(meta) = parse_sfnt_metadata_from_file(&file_path) else {
            continue;
        };
        let key = meta.family.to_ascii_lowercase();
        let (slot, score) = classify_subfamily(&meta.subfamily);
        let path_str = clean_display_path(&file_path);

        let entry = families.entry(key).or_insert_with(|| FamilyAccumulator {
            display_name: meta.family.clone(),
            regular: None,
            bold: None,
            italic: None,
            bold_italic: None,
        });

        let target = match slot {
            FontVariantSlot::Regular => &mut entry.regular,
            FontVariantSlot::Bold => &mut entry.bold,
            FontVariantSlot::Italic => &mut entry.italic,
            FontVariantSlot::BoldItalic => &mut entry.bold_italic,
        };
        if target.as_ref().map(|(prev, _)| score > *prev).unwrap_or(true) {
            *target = Some((score, path_str));
        }
    }

    families
        .into_values()
        .filter_map(|acc| {
            let regular_path = acc.regular.map(|(_, p)| p);
            let bold_path = acc.bold.map(|(_, p)| p);
            let italic_path = acc.italic.map(|(_, p)| p);
            let bold_italic_path = acc.bold_italic.map(|(_, p)| p);
            let default_path = regular_path
                .clone()
                .or_else(|| bold_path.clone())
                .or_else(|| italic_path.clone())
                .or_else(|| bold_italic_path.clone())?;

            Some(SystemFontFamilyDto {
                family: acc.display_name,
                regular_path,
                bold_path,
                italic_path,
                bold_italic_path,
                default_path,
            })
        })
        .collect()
}

pub fn validate_system_font_path(path: &str) -> Result<PathBuf, String> {
    let raw = PathBuf::from(path);
    let is_font = raw
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"))
        .unwrap_or(false);
    if !is_font {
        return Err(format!("Refusing to read non-TTF/OTF font path: '{path}'"));
    }

    let canon = raw
        .canonicalize()
        .map_err(|e| format!("Font file not found at '{path}': {e}"))?;

    let allowed = allowed_system_font_dirs();
    let within_allowed = allowed.iter().any(|dir| canon.starts_with(dir));
    if !within_allowed {
        return Err(format!(
            "Refusing to read font outside system font directories: '{path}'"
        ));
    }

    Ok(canon)
}

#[tauri::command]
pub async fn list_system_fonts() -> Result<Vec<SystemFontFamilyDto>, String> {
    tauri::async_runtime::spawn_blocking(list_system_fonts_internal)
        .await
        .map_err(|e| format!("list_system_fonts task failed: {e}"))
}

#[tauri::command]
pub async fn read_system_font_bytes(path: String) -> Result<Response, String> {
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let validated = validate_system_font_path(&path)?;
        fs::read(&validated)
            .map_err(|e| format!("Failed to read font file '{}': {e}", validated.display()))
    })
    .await
    .map_err(|e| format!("read_system_font_bytes task failed: {e}"))??;
    Ok(Response::new(bytes))
}

#[tauri::command]
pub async fn read_user_font_bytes(
    path: String,
    auth: tauri::State<'_, AuthorizedPaths>,
) -> Result<Response, String> {
    if !auth.is_authorized(&path) {
        return Err(format!(
            "Refusing to read unauthorized user font path: '{path}'"
        ));
    }
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let p = to_windows_fs_path(&path);
        if is_forbidden_system_path(&p) {
            return Err(format!(
                "Refusing to read font inside protected system directory: '{path}'"
            ));
        }
        let is_font = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"))
            .unwrap_or(false);
        if !is_font {
            return Err(format!("Refusing to read non-TTF/OTF file: '{path}'"));
        }
        if parse_sfnt_metadata_from_file(&p).is_none() {
            return Err(format!("File is not a valid TrueType/OpenType font: '{path}'"));
        }
        let display = normalize_windows_display_path(&p);
        fs::read(&p).map_err(|e| format!("Failed to read font file '{display}': {e}"))
    })
    .await
    .map_err(|e| format!("read_user_font_bytes task failed: {e}"))??;
    Ok(Response::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_bundled_ttf_font_name_table() {
        let bundled = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("public")
            .join("fonts")
            .join("sans-regular.ttf");
        assert!(bundled.exists(), "bundled sans-regular.ttf must exist");
        let meta = parse_sfnt_metadata_from_file(&bundled).expect("parse sfnt name table");
        assert!(!meta.family.trim().is_empty());
        let (slot, _) = classify_subfamily(&meta.subfamily);
        assert_eq!(slot, FontVariantSlot::Regular);
    }

    #[test]
    fn test_read_system_font_rejects_outside_font_dirs() {
        assert!(validate_system_font_path("C:\\Windows\\win.ini").is_err());
        let bundled = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("public")
            .join("fonts")
            .join("sans-regular.ttf");
        // Even a valid .ttf outside OS font directories must be rejected by read_system_font_bytes
        assert!(validate_system_font_path(bundled.to_str().unwrap()).is_err());
    }

    #[test]
    fn test_list_system_fonts_discovers_installed_fonts() {
        let fonts = list_system_fonts_internal();
        // On Windows/macOS/Linux desktop dev machines, system fonts directory has installed fonts
        assert!(
            !fonts.is_empty(),
            "expected at least one installed TTF/OTF system font"
        );
        // Verify sorted alphabetically (case-insensitive)
        for pair in fonts.windows(2) {
            assert!(
                pair[0].family.to_ascii_lowercase() <= pair[1].family.to_ascii_lowercase(),
                "system fonts must be sorted: {} vs {}",
                pair[0].family,
                pair[1].family
            );
        }
    }
}
