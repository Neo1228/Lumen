//! The content of a plugin folder: the hash that trust and consent bind to, and a copy that is
//! made of the very bytes that were hashed.

use super::Plugin;
use super::discover::{MANIFEST_FILE, MANIFEST_TOML_FILE};
use super::manifest::read_manifest_file;
use super::v2;
use crate::error::WorkspaceError;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) const MAX_DIGEST_FILES: usize = 256;
const MAX_DIGEST_BYTES: u64 = 8 * 1024 * 1024;

/// One hashed entry of a plugin folder, named relative to it.
enum Entry<'a> {
    File {
        name: &'a Path,
        bytes: &'a [u8],
        meta: &'a fs::Metadata,
    },
    Link {
        name: &'a Path,
        target: &'a Path,
    },
}

fn manifest_of(dir: &Path) -> Result<PathBuf, String> {
    [MANIFEST_FILE, MANIFEST_TOML_FILE]
        .into_iter()
        .map(|name| dir.join(name))
        .find(|path| path.exists())
        .ok_or_else(|| {
            format!(
                "no {MANIFEST_FILE} or {MANIFEST_TOML_FILE} in {}",
                dir.display()
            )
        })
}

/// The content hash a plugin folder has once it sits in the data directory: what consent binds to.
pub(crate) fn installed_content_hash(dir: &Path) -> Result<String, String> {
    let (_, hash) = read_manifest_file(&manifest_of(dir)?, v2::manifest::MAX_MANIFEST_BYTES)?;
    bind_hash(dir, &hash, "local", Path::new("")).map_err(String::from)
}

/// SHA-256 over the manifest hash, the scope and every regular file under `dir` (sorted, relative names).
/// Symbolic links are hashed by name and target, never followed. A directory too large to digest is
/// refused: trust must cover everything that could run.
pub(super) fn bind_hash(
    dir: &Path,
    manifest_hash: &str,
    source: &str,
    scope: &Path,
) -> Result<String, WorkspaceError> {
    digest(dir, manifest_hash, source, scope, &mut |_| Ok(()))
}

/// [`bind_hash`] that also hands each entry to `each`, with the bytes that were hashed.
fn digest(
    dir: &Path,
    manifest_hash: &str,
    source: &str,
    scope: &Path,
    each: &mut dyn FnMut(Entry<'_>) -> Result<(), String>,
) -> Result<String, WorkspaceError> {
    use sha2::{Digest, Sha256};
    let mut files: Vec<PathBuf> = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries =
            fs::read_dir(&current).map_err(|err| format!("cannot read plugin directory: {err}"))?;
        for entry in entries.filter_map(|entry| entry.ok()) {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
            if files.len() > MAX_DIGEST_FILES {
                return Err(format!(
                    "the plugin has more than {MAX_DIGEST_FILES} files; trust must cover all of them, so it is not loaded"
                ).into());
            }
        }
    }
    files.sort();
    let mut hasher = Sha256::new();
    hasher.update(manifest_hash.as_bytes());
    hasher.update(source.as_bytes());
    if source == "repo" {
        hasher.update(scope.to_string_lossy().as_bytes());
    }
    let mut total = 0u64;
    for path in files {
        let relative = path.strip_prefix(dir).unwrap_or(&path);
        hasher.update(relative.to_string_lossy().as_bytes());
        hasher.update([0]);
        let meta = fs::symlink_metadata(&path)
            .map_err(|err| format!("cannot read {}: {err}", relative.display()))?;
        if meta.file_type().is_symlink() {
            let target = fs::read_link(&path).unwrap_or_default();
            hasher.update(b"->");
            hasher.update(target.to_string_lossy().as_bytes());
            each(Entry::Link {
                name: relative,
                target: &target,
            })?;
            continue;
        }
        total += meta.len();
        if total > MAX_DIGEST_BYTES {
            return Err(format!(
                "the plugin is larger than {} MiB; it is not loaded",
                MAX_DIGEST_BYTES / (1024 * 1024)
            )
            .into());
        }
        let bytes =
            fs::read(&path).map_err(|err| format!("cannot read {}: {err}", relative.display()))?;
        hasher.update(&bytes);
        hasher.update([0xff]);
        each(Entry::File {
            name: relative,
            bytes: &bytes,
            meta: &meta,
        })?;
    }
    Ok(lumen_core::hash::hex_encode(&hasher.finalize()))
}

/// What a plugin folder held when the user allowed it.
#[derive(Clone, Debug)]
pub(crate) struct Allowed {
    dir: PathBuf,
    source: String,
    scope: PathBuf,
    hash: String,
}

impl Allowed {
    pub(crate) fn of(plugin: &Plugin) -> Self {
        Self {
            dir: plugin.dir.clone(),
            source: plugin.source.clone(),
            scope: plugin.repo(),
            hash: plugin.manifest_hash.clone(),
        }
    }

    /// A private copy of the folder when it still holds what the user allowed. The copy is written
    /// from the bytes that were hashed, so nothing can change between the check and the run.
    pub(crate) fn copy(&self) -> Result<Copy, String> {
        let copy = Copy::make().map_err(|err| format!("no private copy can be made: {err}"))?;
        let manifest = manifest_of(&self.dir)?;
        let (_, hash) = read_manifest_file(&manifest, v2::manifest::MAX_MANIFEST_BYTES)?;
        let found = digest(&self.dir, &hash, &self.source, &self.scope, &mut |entry| {
            copy.put(&entry)
        })
        .map_err(String::from)?;
        if found == self.hash {
            Ok(copy)
        } else {
            Err("it changed since you allowed it".to_owned())
        }
    }
}

/// A folder only this user can enter, removed when dropped. One left by a crash goes with the
/// temporary folders of its process.
#[derive(Debug)]
pub(crate) struct Copy {
    dir: PathBuf,
}

impl Copy {
    fn make() -> std::io::Result<Self> {
        let dir = lumen_common::scratch::Folder::Plugin
            .path()?
            .join(lumen_common::random::hex(8));
        lumen_common::scratch::create_folder(&dir)?;
        Ok(Self { dir })
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    fn put(&self, entry: &Entry<'_>) -> Result<(), String> {
        let (Entry::File { name, .. } | Entry::Link { name, .. }) = entry;
        let path = self.dir.join(name);
        let failed = |err: std::io::Error| format!("cannot copy {}: {err}", name.display());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(failed)?;
        }
        match entry {
            Entry::File { bytes, meta, .. } => {
                use std::io::Write as _;
                let mut file = lumen_common::scratch::create_file(&path).map_err(failed)?;
                file.write_all(bytes).map_err(failed)?;
                drop(file);
                seal(&path, meta).map_err(failed)
            }
            Entry::Link { target, .. } => {
                if leaves(name, target) {
                    return Err(format!(
                        "{} points outside the plugin folder, which the permission does not cover",
                        name.display()
                    ));
                }
                link(target, &path).map_err(failed)
            }
        }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Whether a link at `name` leads out of the folder that `name` is relative to.
fn leaves(name: &Path, target: &Path) -> bool {
    use std::path::Component;
    let mut depth = name.components().count().saturating_sub(1);
    for part in target.components() {
        match part {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return true,
        }
    }
    false
}

/// Nobody writes the copy again; a program stays one.
#[cfg(unix)]
fn seal(path: &Path, meta: &fs::Metadata) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if meta.permissions().mode() & 0o111 == 0 {
        0o400
    } else {
        0o500
    };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn seal(_path: &Path, _meta: &fs::Metadata) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn link(target: &Path, path: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, path)
}

#[cfg(not(unix))]
fn link(_target: &Path, _path: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other("a link cannot be copied here"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_may_not_leave_the_folder() {
        let out = |name: &str, target: &str| leaves(Path::new(name), Path::new(target));
        assert!(!out("bin/tool", "../lib/tool.js"));
        assert!(!out("tool", "./lib/tool.js"));
        assert!(out("tool", "../tool"));
        assert!(out("bin/tool", "../lib/../../x"));
        assert!(out("tool", "/etc/hosts"));
    }
}
