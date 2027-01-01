use percent_encoding::percent_decode_str;
use std::path::{Path, PathBuf};

pub fn data_dir() -> PathBuf {
    let dir = std::env::var_os("DZDM_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| {
        dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("DzDownloadManager")
    });
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Makes any text safe to use as a single Windows file name.
pub fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            // Bidi overrides can disguise an .exe as something else.
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let mut s = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    // NTFS allows 255 UTF-16 units; leave room for our temporary suffix.
    while s.encode_utf16().count() > 200 {
        let (stem, ext) = split_ext(&s);
        let mut stem: Vec<char> = stem.chars().collect();
        if stem.len() < 2 {
            s = s.chars().take(100).collect();
            break;
        }
        stem.pop();
        s = format!("{}{}", stem.into_iter().collect::<String>().trim_end(), ext);
    }
    if s.is_empty() {
        return "download".into();
    }
    let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.as_bytes()[3].is_ascii_digit();
    if numbered || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        s.insert(0, '_');
    }
    s
}

/// Splits "a.tar" into ("a", ".tar"). Only short alphanumeric endings count as an extension.
pub fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => {
            let ext = &name[i + 1..];
            if !ext.is_empty() && ext.len() <= 10 && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
                (&name[..i], &name[i..])
            } else {
                (name, "")
            }
        }
        _ => (name, ""),
    }
}

pub fn name_from_disposition(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(raw);
    let mut plain = None;
    for (key, value) in params(&text) {
        if key == "filename*" {
            let mut parts = value.splitn(3, '\'');
            if let (Some(charset), Some(_), Some(data)) = (parts.next(), parts.next(), parts.next()) {
                let bytes: Vec<u8> = percent_decode_str(data).collect();
                let name = if charset.eq_ignore_ascii_case("utf-8") {
                    String::from_utf8_lossy(&bytes).into_owned()
                } else {
                    bytes.iter().map(|b| *b as char).collect()
                };
                if !name.trim().is_empty() {
                    return Some(name);
                }
            }
        } else if key == "filename" && !value.trim().is_empty() {
            plain = Some(if value.contains('%') {
                percent_decode_str(&value).decode_utf8_lossy().into_owned()
            } else {
                value
            });
        }
    }
    plain
}

/// Header parameters, honouring quotes so a ';' inside a name does not split it.
fn params(text: &str) -> Vec<(String, String)> {
    let (mut out, mut cur, mut quoted, mut escape) = (vec![], String::new(), false, false);
    for c in text.chars() {
        if escape {
            cur.push(c);
            escape = false;
        } else if quoted && c == '\\' {
            escape = true;
        } else if c == '"' {
            quoted = !quoted;
        } else if c == ';' && !quoted {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out.iter()
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect()
}

pub fn name_from_url(url: &reqwest::Url) -> Option<String> {
    let last = url.path_segments()?.rfind(|s| !s.is_empty())?;
    Some(percent_decode_str(last).decode_utf8_lossy().into_owned())
}

pub fn ext_for_mime(mime: &str) -> Option<&'static str> {
    Some(match mime.split(';').next()?.trim().to_ascii_lowercase().as_str() {
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        "video/quicktime" => "mov",
        "video/x-flv" => "flv",
        "audio/mpeg" => "mp3",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "audio/ogg" => "ogg",
        "audio/wav" | "audio/x-wav" => "wav",
        "application/pdf" => "pdf",
        "application/zip" | "application/x-zip-compressed" => "zip",
        "application/x-7z-compressed" => "7z",
        "application/x-rar-compressed" | "application/vnd.rar" => "rar",
        "application/gzip" => "gz",
        "application/x-msdownload" => "exe",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "text/plain" => "txt",
        "text/html" => "html",
        "application/json" => "json",
        _ => return None,
    })
}

pub fn category(name: &str) -> &'static str {
    match split_ext(name).1.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "flv" | "wmv" | "m4v" | "ts" | "mpg" | "mpeg" | "3gp" => "video",
        "mp3" | "m4a" | "wav" | "flac" | "ogg" | "opus" | "aac" | "wma" => "audio",
        "zip" | "rar" | "7z" | "gz" | "tar" | "xz" | "bz2" | "tgz" | "zst" | "iso" | "cab" => "archive",
        "exe" | "msi" | "apk" | "dmg" | "deb" | "appimage" | "msix" | "jar" | "bat" => "program",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "epub" | "csv" | "odt" | "rtf" => "document",
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "bmp" | "psd" | "avif" => "image",
        _ => "other",
    }
}

pub fn category_folder(cat: &str) -> &'static str {
    match cat {
        "video" => "Videos",
        "audio" => "Music",
        "archive" => "Archives",
        "program" => "Programs",
        "document" => "Documents",
        "image" => "Images",
        _ => "Other",
    }
}

/// "file.zip" -> "file (1).zip" until `taken` says the name is free.
pub fn unique_name(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> String {
    let (stem, ext) = split_ext(name);
    let mut candidate = name.to_string();
    for n in 1.. {
        let p = dir.join(&candidate);
        if !p.exists() && !taken(&p) {
            break;
        }
        candidate = format!("{stem} ({n}){ext}");
    }
    candidate
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Writes through a temporary file so a crash never leaves half a file behind.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(data)?;
    f.sync_data()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

pub fn is_http(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe() {
        assert_eq!(sanitize("../../a:b?.zip"), ".._.._a_b_.zip");
        assert_eq!(sanitize("CON.txt"), "_CON.txt");
        assert_eq!(sanitize("com1"), "_com1");
        assert_eq!(sanitize("  ..  "), "download");
        assert_eq!(sanitize("تقرير 2026.pdf"), "تقرير 2026.pdf");
        assert!(sanitize(&format!("{}.mp4", "ش".repeat(400))).ends_with(".mp4"));
        assert!(!sanitize("photo\u{202e}gpj.exe").contains('\u{202e}'));
    }

    #[test]
    fn disposition() {
        let n = |s: &str| name_from_disposition(s.as_bytes());
        assert_eq!(n("attachment; filename=\"a;b.zip\"").unwrap(), "a;b.zip");
        assert_eq!(n("attachment; filename=x.zip; filename*=UTF-8''%D8%B4.zip").unwrap(), "ش.zip");
        assert_eq!(n("inline"), None);
    }
}
