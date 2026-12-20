//! Resumable payload download: a `<name>.part` file grows with `Range` requests, so an
//! interrupted or cancelled download continues instead of restarting. Integrity is checked by
//! the caller against the release's SHA-256 once the file is complete.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::error::{PlatformError, Result};
use crate::http;

/// Download progress for the pill and the notes card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub received: u64,
    pub total: Option<u64>,
}

impl Progress {
    /// Whole percent, when the total is known.
    #[must_use]
    pub fn percent(self) -> Option<u8> {
        let total = self.total.filter(|total| *total > 0)?;
        u8::try_from((self.received.min(total) * 100) / total).ok()
    }
}

/// A file name with no directory part, usable inside the update directory.
pub fn safe_name(name: &str) -> Result<&str> {
    let ok = !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && !name.starts_with('.');
    if ok {
        Ok(name)
    } else {
        Err(PlatformError::Config(format!("unsafe file name {name:?}")))
    }
}

/// Where the partial download of `name` lives.
#[must_use]
pub fn part_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.part"))
}

fn content_range_start(value: &str) -> Option<u64> {
    value
        .trim()
        .strip_prefix("bytes ")?
        .split(['-', '/'])
        .next()?
        .parse()
        .ok()
}

/// Download `url` into `dir/name`, resuming a `.part` file. `expected_size` (when known) lets a
/// complete partial file skip the network and bounds the transfer. Returns the final path.
/// Cancelling returns [`PlatformError::Cancelled`] and keeps the partial file.
pub fn download(
    url: &str,
    dir: &Path,
    name: &str,
    expected_size: Option<u64>,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<PathBuf> {
    let name = safe_name(name)?;
    lumen_core::fsutil::ensure_private_dir(dir)?;
    let part = part_path(dir, name);
    let target = dir.join(name);
    let mut restarted = false;
    loop {
        let mut have = fs::metadata(&part).map_or(0, |meta| meta.len());
        if expected_size.is_some_and(|size| have > size) {
            let _ = fs::remove_file(&part);
            have = 0;
        }
        if expected_size == Some(have) && have > 0 {
            fs::rename(&part, &target)?;
            on_progress(Progress {
                received: have,
                total: expected_size,
            });
            return Ok(target);
        }
        let range = format!("bytes={have}-");
        let headers: Vec<(&str, &str)> = if have > 0 {
            vec![("Range", range.as_str())]
        } else {
            Vec::new()
        };
        let reply = http::get(url, &headers, Duration::from_secs(3600))?;
        let (append, total) = match reply.status {
            206 => {
                let start = reply.header("content-range").and_then(content_range_start);
                if start != Some(have) {
                    return Err(PlatformError::Http(
                        "server resumed at the wrong offset".to_owned(),
                    ));
                }
                (true, reply.content_length().map(|len| len + have))
            }
            200 => (false, reply.content_length()),
            416 if !restarted => {
                let _ = fs::remove_file(&part);
                restarted = true;
                continue;
            }
            status => {
                return Err(PlatformError::Http(format!(
                    "download failed: HTTP {status} from {}",
                    http::redact_url(url)
                )));
            }
        };
        let total = expected_size.or(total);
        let mut file = if append {
            OpenOptions::new().append(true).open(&part)?
        } else {
            File::create(&part)?
        };
        let mut received = if append { have } else { 0 };
        let mut reader = reply.reader();
        let mut buf = vec![0u8; 64 * 1024];
        on_progress(Progress { received, total });
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = file.flush();
                return Err(PlatformError::Cancelled);
            }
            let read = reader
                .read(&mut buf)
                .map_err(|err| PlatformError::Http(format!("download interrupted: {err}")))?;
            if read == 0 {
                break;
            }
            file.write_all(&buf[..read])?;
            received += read as u64;
            if total.is_some_and(|limit| received > limit) {
                let _ = fs::remove_file(&part);
                return Err(PlatformError::Http(
                    "server sent more than the announced size".to_owned(),
                ));
            }
            on_progress(Progress { received, total });
        }
        file.sync_all()?;
        if total.is_some_and(|limit| received < limit) {
            return Err(PlatformError::Http(
                "download ended early; retry to resume".to_owned(),
            ));
        }
        fs::rename(&part, &target)?;
        return Ok(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_directories_are_refused() {
        assert!(safe_name("Lumen-0.2.0.tar.gz").is_ok());
        for bad in ["", "..", "a/b", "a\\b", ".hidden", "x\0y"] {
            assert!(safe_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn progress_percent_is_bounded() {
        assert_eq!(
            Progress {
                received: 50,
                total: Some(200)
            }
            .percent(),
            Some(25)
        );
        assert_eq!(
            Progress {
                received: 500,
                total: Some(200)
            }
            .percent(),
            Some(100)
        );
        assert_eq!(
            Progress {
                received: 5,
                total: None
            }
            .percent(),
            None
        );
        assert_eq!(content_range_start("bytes 100-199/200"), Some(100));
    }
}
