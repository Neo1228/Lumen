//! Pasted terminal images: decode-checked PNG copies in `<data dir>/pasted-images`, a recent
//! chip list (4 per pane) and a bounded temp store garbage-collected on insert.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use lumen_editor::image_decode::{decode_image, encode_png};

/// Most recent images kept as chips for one terminal pane.
pub(crate) const MAX_RECENT_IMAGES: usize = 4;
/// Total bytes the temp image folder may hold before the oldest files are removed.
pub(crate) const MAX_PASTED_BYTES: u64 = 64 * 1024 * 1024;
/// Largest image accepted from a paste or drop.
pub(crate) const MAX_PASTED_IMAGE_BYTES: usize = 16 * 1024 * 1024;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// One pasted image chip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalImageChip {
    pub path: PathBuf,
    pub label: String,
}

/// Folder holding pasted terminal images under the Lumen data dir.
#[must_use]
pub(crate) fn pasted_images_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("pasted-images")
}

/// Validate `bytes` as a decodable raster image, re-encode it as PNG and write it with mode
/// 0600 under `pasted-images`, returning the new path.
pub(crate) fn save_pasted_image(data_dir: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.is_empty() {
        return Err("empty image".into());
    }
    if bytes.len() > MAX_PASTED_IMAGE_BYTES {
        return Err(crate::i18n::tr("korean.msg.image_too_large"));
    }
    let decoded = decode_image(bytes)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| crate::i18n::tr("korean.msg.unsupported_image_format"))?;
    let png = encode_png(decoded.width, decoded.height, &decoded.rgba)
        .ok_or_else(|| crate::i18n::tr("korean.msg.could_not_encode_the_image"))?;
    let dir = pasted_images_dir(data_dir);
    fs::create_dir_all(&dir)
        .map_err(|err| crate::i18n::tr_with("korean.msg.pasted_images_folder", &[("err", &err)]))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    for attempt in 0..64 {
        let path = dir.join(format!(
            "pasted-{}-{stamp}-{sequence}-{attempt}.png",
            std::process::id()
        ));
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(mut file) => {
                if let Err(err) = file.write_all(&png) {
                    let _ = fs::remove_file(&path);
                    return Err(crate::i18n::tr_with(
                        "korean.msg.write_pasted_image",
                        &[("err", &err)],
                    ));
                }
                let _ = gc_pasted_images(&dir, MAX_PASTED_BYTES);
                return Ok(path);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(crate::i18n::tr_with(
                    "korean.msg.create_pasted_image",
                    &[("err", &err)],
                ));
            }
        }
    }
    Err(crate::i18n::tr(
        "korean.msg.could_not_allocate_a_pasted_image_name",
    ))
}

/// Remove the oldest files in `dir` until its total size is at most `max_bytes`.
pub(crate) fn gc_pasted_images(dir: &Path, max_bytes: u64) -> usize {
    let Ok(read) = fs::read_dir(dir) else {
        return 0;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    let mut total = 0u64;
    for entry in read.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let age = meta.modified().unwrap_or(UNIX_EPOCH);
        total = total.saturating_add(meta.len());
        files.push((age, meta.len(), path));
    }
    if total <= max_bytes {
        return 0;
    }
    files.sort_by_key(|(age, _, _)| *age);
    let mut removed = 0;
    for (_, len, path) in files {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    fn solid_png() -> Vec<u8> {
        encode_png(
            2,
            2,
            &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 9, 9, 9, 255],
        )
        .expect("png")
    }

    #[test]
    fn saves_a_decoded_png_with_a_unique_name() {
        let data = TestDir::new("pasted-img");
        let png = solid_png();
        let first = save_pasted_image(&data, &png).expect("save");
        let second = save_pasted_image(&data, &png).expect("save");
        assert_ne!(first, second);
        assert!(first.starts_with(pasted_images_dir(&data)));
        let saved = fs::read(&first).expect("read");
        assert!(saved.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(decode_image(&saved).expect("decode").is_some());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&first).expect("meta").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn rejects_bad_bytes_and_enforces_the_size_bound() {
        let data = TestDir::new("pasted-bad");
        assert!(save_pasted_image(&data, b"plain text").is_err());
        assert!(save_pasted_image(&data, &[]).is_err());
        let huge = vec![0u8; MAX_PASTED_IMAGE_BYTES + 1];
        assert!(save_pasted_image(&data, &huge).is_err());
    }

    #[test]
    fn gc_removes_oldest_files_until_under_the_cap() {
        let dir = TestDir::new("pasted-gc");
        let folder = pasted_images_dir(&dir);
        fs::create_dir_all(&folder).expect("mkdir");
        for index in 0..4 {
            fs::write(folder.join(format!("f{index}.png")), vec![0u8; 100]).expect("write");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let removed = gc_pasted_images(&folder, 250);
        assert!(removed >= 2);
        let left: u64 = fs::read_dir(&folder)
            .expect("read")
            .flatten()
            .filter_map(|entry| entry.metadata().ok())
            .map(|meta| meta.len())
            .sum();
        assert!(left <= 250, "{left}");
    }
}
