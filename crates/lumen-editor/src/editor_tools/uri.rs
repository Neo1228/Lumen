//! `file://` URI and path conversion for LSP.

use std::path::{Path, PathBuf};

pub(crate) fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

pub(crate) fn path_to_uri(path: &Path) -> String {
    let absolute = absolute_path(path);
    let text = lumen_core::paths::simplified(&absolute)
        .to_string_lossy()
        .replace('\\', "/");
    // A Windows share (`//server/share`) puts the server where the URL names its host.
    let share = cfg!(windows) && text.starts_with("//") && !text.starts_with("//?/");
    let mut uri = String::from(if share { "file:" } else { "file://" });
    if !text.starts_with('/') {
        uri.push('/');
    }
    for byte in text.bytes() {
        let keep =
            byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~' | b':');
        if keep {
            uri.push(char::from(byte));
        } else {
            uri.push('%');
            uri.push(hex_digit(byte >> 4));
            uri.push(hex_digit(byte & 0x0f));
        }
    }
    uri
}

fn hex_digit(nibble: u8) -> char {
    char::from_digit(u32::from(nibble & 0x0f), 16)
        .map(|ch| ch.to_ascii_uppercase())
        .unwrap_or('0')
}

pub(crate) fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = percent_decode(rest);
    let decoded = String::from_utf8_lossy(&bytes);
    Some(PathBuf::from(path_text(&decoded, cfg!(windows))))
}

/// The path a decoded URI names after `file://`. Windows writes a drive as `/C:/dir` and a share
/// as `server/share`.
fn path_text(rest: &str, windows: bool) -> String {
    let rest = match rest.strip_prefix("localhost") {
        Some(path) if path.starts_with('/') => path,
        _ => rest,
    };
    if !windows {
        return rest.to_owned();
    }
    match rest.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => rest[1..].replace('/', "\\"),
        [drive, b':', ..] if drive.is_ascii_alphabetic() => rest.replace('/', "\\"),
        [b'/', b'/', ..] => rest.replace('/', "\\"),
        [b'/', ..] | [] => rest.to_owned(),
        _ => format!("//{rest}").replace('/', "\\"),
    }
}

fn percent_decode(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = char::from(bytes[index + 1]).to_digit(16);
            let low = char::from(bytes[index + 2]).to_digit(16);
            if let (Some(high), Some(low)) = (high, low)
                && let Ok(byte) = u8::try_from(high * 16 + low)
            {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    out
}

pub(crate) fn diagnostic_path(root: &Path, uri: &str) -> String {
    let Some(path) = uri_to_path(uri) else {
        return uri.to_string();
    };
    let mut roots = vec![root.to_path_buf()];
    if let Ok(canonical) = lumen_core::paths::canonicalize(root)
        && canonical.as_path() != root
    {
        roots.push(canonical);
    }
    let absolute_root = absolute_path(root);
    if absolute_root.as_path() != root {
        roots.push(absolute_root);
    }
    for candidate in &roots {
        if let Ok(relative) = path.strip_prefix(candidate) {
            return relative.to_string_lossy().replace('\\', "/");
        }
    }
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_survives_the_trip_through_its_uri() {
        let path = std::env::temp_dir().join("a b#c%d").join("한.rs");
        let uri = path_to_uri(&path);
        assert!(uri.starts_with("file:///"), "{uri}");
        assert!(!uri.contains([' ', '#', '\\']), "{uri}");
        assert_eq!(
            uri_to_path(&uri).as_deref(),
            Some(lumen_core::paths::simplified(&path))
        );
    }

    #[test]
    fn windows_drive_and_share_uris_name_native_paths() {
        for (rest, path) in [
            ("/C:/dir/a.rs", r"C:\dir\a.rs"),
            ("localhost/c:/a.rs", r"c:\a.rs"),
            ("server/share/a.rs", r"\\server\share\a.rs"),
            ("//server/share/a.rs", r"\\server\share\a.rs"),
            ("/w/a.rs", "/w/a.rs"),
        ] {
            assert_eq!(path_text(rest, true), path, "{rest}");
        }
        assert_eq!(path_text("/C:/a.rs", false), "/C:/a.rs");
    }

    #[cfg(windows)]
    #[test]
    fn a_share_path_round_trips_through_a_host_uri() {
        let path = Path::new(r"\\server\share\dir\a b.rs");
        let uri = path_to_uri(path);
        assert_eq!(uri, "file://server/share/dir/a%20b.rs");
        assert_eq!(uri_to_path(&uri).as_deref(), Some(path));
    }
}
