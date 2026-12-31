//! Writing a buffer over its file without losing what the file carries.
//!
//! On Unix an existing file is rewritten in place: its hard links, owner, extended attributes and
//! ACLs stay, which a rename over it would drop (macOS ACLs cannot even be read without `unsafe`).
//! VS Code saves the same way. A new file, and any file on Windows, is written by temp file and
//! rename.

use std::path::Path;

#[cfg(unix)]
use lumen_common::fs_atomic::sync_file;
use lumen_core::fsutil::{Step, write_atomic_steps};

#[cfg(unix)]
use super::safety;
use super::safety::Kept;

/// The error text of a save that found the file without write permission.
pub const READ_ONLY: &str = "file is read-only";

/// The start of the error text of a save that could not keep the old bytes first. Nothing was
/// written.
pub const NO_SAFETY_COPY: &str = "no safety copy could be kept";

/// Whether `target` exists and nothing may write it.
pub(super) fn is_read_only(target: &Path) -> bool {
    std::fs::metadata(target).is_ok_and(|meta| meta.permissions().readonly())
}

/// Replace the content of `target` with `bytes`. `keep` says which buffer the old bytes belong
/// to; without it no safety copy is made.
pub(super) fn write(target: &Path, bytes: &[u8], keep: Option<&Kept>) -> Result<(), String> {
    // The user's own save of what the editor shows: no tool call running meanwhile wrote it.
    lumen_core::guarded::write(target, bytes, true, || put(target, bytes, keep))
}

fn put(target: &Path, bytes: &[u8], keep: Option<&Kept>) -> Result<(), String> {
    #[cfg(unix)]
    // Not `is_file`: the target was resolved, so a link here appeared since and must not be
    // written through. The rename below replaces the link itself.
    if std::fs::symlink_metadata(target).is_ok_and(|meta| meta.is_file()) {
        return in_place(target, bytes, keep);
    }
    #[cfg(not(unix))]
    let _ = keep;
    write_atomic_steps(target, bytes).map_err(|failed| {
        let err = failed.error;
        match failed.step {
            Step::Create => format!("could not create temp file: {err}"),
            Step::Write | Step::Flush => format!("could not write temp file: {err}"),
            Step::Rename => format!("could not replace file: {err}"),
        }
    })
}

/// The user chose to overwrite a read-only file: allow the owner to write it for this one save.
pub(super) fn write_read_only(
    target: &Path,
    bytes: &[u8],
    keep: Option<&Kept>,
) -> Result<(), String> {
    let original = std::fs::metadata(target)
        .map_err(|err| format!("could not read file: {err}"))?
        .permissions();
    let mut writable = original.clone();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        writable.set_mode(writable.mode() | 0o200);
    }
    #[cfg(not(unix))]
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "Windows has one read-only attribute; the lint is about Unix mode bits"
    )]
    writable.set_readonly(false);
    std::fs::set_permissions(target, writable)
        .map_err(|err| format!("could not make the file writable: {err}"))?;
    let written = write(target, bytes, keep);
    let restored = std::fs::set_permissions(target, original)
        .map_err(|err| format!("could not restore the file permissions: {err}"));
    written.and(restored)
}

/// Rewrite `target` in place. The old bytes are in `keep` until the new ones are on disk, so a
/// crash in between is found and offered back at the next start.
#[cfg(unix)]
fn in_place(target: &Path, bytes: &[u8], keep: Option<&Kept>) -> Result<(), String> {
    use std::io::Write as _;

    let old = std::fs::read(target).map_err(|err| format!("could not read file: {err}"))?;
    let copy = keep
        .map(|kept| safety::keep(kept, &old, bytes))
        .transpose()
        .map_err(|err| format!("{NO_SAFETY_COPY}: {err}"))?;
    let put = |content: &[u8]| {
        let mut file = std::fs::OpenOptions::new().write(true).open(target)?;
        // Room first: a full disk fails before any of the old text is overwritten.
        let length = content.len() as u64;
        if length > file.metadata()?.len() {
            use std::io::Seek as _;
            file.seek(std::io::SeekFrom::End(0))?;
            let held = file.metadata()?.len();
            // Another process may have grown the file since the length was read.
            let grown = file.write_all(content.get(held as usize..).unwrap_or_default());
            if let Err(err) = grown.and_then(|()| sync_file(&file)) {
                file.set_len(held)?;
                return Err(err);
            }
            file.seek(std::io::SeekFrom::Start(0))?;
        }
        file.write_all(content)?;
        file.set_len(length)?;
        sync_file(&file)
    };
    match put(bytes) {
        Ok(()) => {
            if let Some(copy) = copy {
                copy.remove();
            }
            Ok(())
        }
        Err(err) => match put(&old) {
            Ok(()) => {
                if let Some(copy) = copy {
                    copy.remove();
                }
                Err(format!("could not write file: {err}"))
            }
            Err(_) => Err(match copy {
                Some(copy) => format!(
                    "could not write file: {err}; its previous text is in {}",
                    copy.path().display()
                ),
                None => format!("could not write file: {err}"),
            }),
        },
    }
}
