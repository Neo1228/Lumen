//! The content of a plugin folder: the hash that trust and consent bind to, and a copy that is
//! made of the very bytes that were hashed.

use super::Plugin;
use super::discover::{MANIFEST_FILE, MANIFEST_TOML_FILE};
use super::manifest::read_manifest_file;
use super::v2;
use crate::error::WorkspaceError;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) const MAX_DIGEST_FILES: usize = 256;
const MAX_DIGEST_BYTES: u64 = 8 * 1024 * 1024;

/// What trust covers in a plugin folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Content {
    /// Every name and byte, and where the folder is.
    pub(crate) hash: String,
    /// Which files are programs. Kept beside the hash, which older records hold without it.
    pub(crate) programs: String,
}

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
    bind_hash(dir, &hash, "local", Path::new(""))
        .map(|content| content.hash)
        .map_err(String::from)
}

/// SHA-256 over the manifest hash, the scope and every regular file under `dir` (sorted, relative names).
/// Symbolic links are hashed by name and target, never followed. A directory too large to digest is
/// refused: trust must cover everything that could run.
pub(super) fn bind_hash(
    dir: &Path,
    manifest_hash: &str,
    source: &str,
    scope: &Path,
) -> Result<Content, WorkspaceError> {
    digest(dir, manifest_hash, source, scope, None, &mut |_| Ok(()))
}

/// [`bind_hash`] that also hands each entry to `each`, with the bytes that were hashed. With `only`
/// everything else in the folder is passed over.
fn digest(
    dir: &Path,
    manifest_hash: &str,
    source: &str,
    scope: &Path,
    only: Option<&BTreeSet<PathBuf>>,
    each: &mut dyn FnMut(Entry<'_>) -> Result<(), String>,
) -> Result<Content, WorkspaceError> {
    use sha2::{Digest, Sha256};
    let mut files: Vec<PathBuf> = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries =
            fs::read_dir(&current).map_err(|err| format!("cannot read plugin directory: {err}"))?;
        for entry in entries {
            let entry = entry.map_err(|err| format!("cannot read plugin directory: {err}"))?;
            let path = entry.path();
            let kind = entry
                .file_type()
                .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
            if kind.is_dir() {
                stack.push(path);
            } else if only
                .is_none_or(|only| path.strip_prefix(dir).is_ok_and(|name| only.contains(name)))
            {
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
    let mut programs = Sha256::new();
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
        let bytes = read_regular(&path, MAX_DIGEST_BYTES)
            .map_err(|err| format!("cannot read {}: {err}", relative.display()))?;
        if is_program(&meta) {
            programs.update(relative.to_string_lossy().as_bytes());
            programs.update([0]);
        }
        hasher.update(&bytes);
        hasher.update([0xff]);
        each(Entry::File {
            name: relative,
            bytes: &bytes,
            meta: &meta,
        })?;
    }
    Ok(Content {
        hash: lumen_core::hash::hex_encode(&hasher.finalize()),
        programs: lumen_core::hash::hex_encode(&programs.finalize()),
    })
}

/// The content of a regular file of at most `max` bytes. Nothing else is read or waited for.
fn read_regular(path: &Path, max: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    lumen_common::scratch::open_regular(path)?
        .take(max.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(std::io::Error::other("it grew while it was read"));
    }
    Ok(bytes)
}

#[cfg(unix)]
fn is_program(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_program(_meta: &fs::Metadata) -> bool {
    false
}

/// What a plugin folder held when the user allowed it.
#[derive(Clone, Debug)]
pub(crate) struct Allowed {
    dir: PathBuf,
    source: String,
    scope: PathBuf,
    content: Content,
}

impl Allowed {
    pub(crate) fn of(plugin: &Plugin) -> Self {
        let programs = plugin.v2.as_ref().map(|v2| v2.programs.clone());
        Self {
            dir: plugin.dir.clone(),
            source: plugin.source.clone(),
            scope: plugin.repo(),
            content: Content {
                hash: plugin.manifest_hash.clone(),
                programs: programs.unwrap_or_default(),
            },
        }
    }

    /// Whether `dir` holds what the user allowed; each entry goes to `each` as it was read.
    fn holds(
        &self,
        dir: &Path,
        only: Option<&BTreeSet<PathBuf>>,
        each: &mut dyn FnMut(Entry<'_>) -> Result<(), String>,
    ) -> Result<bool, String> {
        let manifest = manifest_of(dir)?;
        let (_, hash) = read_manifest_file(&manifest, v2::manifest::MAX_MANIFEST_BYTES)?;
        let found =
            digest(dir, &hash, &self.source, &self.scope, only, each).map_err(String::from)?;
        Ok(found == self.content)
    }

    /// Whether the plugin's own folder still holds what the user allowed.
    pub(crate) fn stands(&self) -> bool {
        self.holds(&self.dir, None, &mut |_| Ok(()))
            .unwrap_or(false)
    }

    /// A private copy of the folder in `data_dir` when it still holds what the user allowed. The
    /// copy is written from the bytes that were hashed, so nothing can change between the check
    /// and the run.
    pub(crate) fn copy(&self, data_dir: &Path) -> Result<Copy, String> {
        let folder = lumen_common::scratch::CopyFolder::make(data_dir)
            .map_err(|err| format!("no private copy can be made: {err}"))?;
        let mut copy = Copy {
            folder,
            names: BTreeSet::new(),
        };
        if !self.holds(&self.dir, None, &mut |entry| copy.put(&entry))? {
            return Err("it changed since you allowed it".to_owned());
        }
        copy.close()?;
        Ok(copy)
    }

    /// Whether `copy` still is what it was made as.
    ///
    /// # Errors
    /// What is wrong with it, for the person.
    pub(crate) fn check(&self, copy: &Copy) -> Result<(), String> {
        let as_made = |only| {
            self.holds(copy.dir(), only, &mut |_| Ok(()))
                .unwrap_or(false)
        };
        if as_made(None) {
            return Ok(());
        }
        Err(if as_made(Some(&copy.names)) {
            "new files appeared in the copy it runs from; the plugin may have written them itself, \
             and has to keep such files in the folder LUMEN_PLUGIN_DATA names"
        } else {
            "the copy it runs from was changed"
        }
        .to_owned())
    }
}

/// The checked files a plugin runs from, removed when dropped.
#[derive(Debug)]
pub(crate) struct Copy {
    folder: lumen_common::scratch::CopyFolder,
    names: BTreeSet<PathBuf>,
}

impl Copy {
    pub(crate) fn dir(&self) -> &Path {
        self.folder.path()
    }

    /// Nobody adds a file any more, the plugin included. Only Unix keeps folders closed so.
    fn close(&self) -> Result<(), String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let folders: BTreeSet<&Path> = self
                .names
                .iter()
                .flat_map(|name| name.ancestors().skip(1))
                .collect();
            for folder in folders {
                fs::set_permissions(self.dir().join(folder), fs::Permissions::from_mode(0o500))
                    .map_err(|err| format!("cannot close the copy: {err}"))?;
            }
        }
        Ok(())
    }

    fn put(&mut self, entry: &Entry<'_>) -> Result<(), String> {
        let (Entry::File { name, .. } | Entry::Link { name, .. }) = entry;
        self.names.insert(name.to_path_buf());
        let path = self.dir().join(name);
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
    let mode = if is_program(meta) { 0o500 } else { 0o400 };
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
