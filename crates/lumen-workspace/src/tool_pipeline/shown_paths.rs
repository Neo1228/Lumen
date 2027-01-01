//! How a gate rule reads the path of a call: the file as it is on disk.

use std::path::{Component, Path, PathBuf};

use lumen_common::paths::lexical_normalize;

/// `path` as a gate rule reads it: links, `..`, letter case and Windows' verbatim prefix resolved
/// as far as the path exists, then relative to `root` with `/` separators when inside it. A path
/// whose `..` follows a link leads to two places, and both are returned.
#[must_use]
pub fn shown_paths(root: &Path, path: &str) -> Vec<String> {
    let root = lumen_common::paths::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let written = root.join(path);
    let lexical = lexical_normalize(&written);
    let shown = |full: PathBuf| {
        let full = plain(&full);
        full.strip_prefix(plain(&root))
            .unwrap_or(&full)
            .to_string_lossy()
            .replace('\\', "/")
    };
    let mut paths = vec![shown(on_disk(&lexical))];
    // A write through a link whose target is missing creates that target.
    if let Some(target) = through_broken_links(&lexical) {
        let followed = shown(on_disk(&target));
        if !paths.contains(&followed) {
            paths.push(followed);
        }
    }
    // The file tools resolve `..` as written; the system resolves it after following links.
    if written
        .components()
        .any(|part| part == Component::ParentDir)
        && let (Some(folder), Some(name)) = (written.parent(), written.file_name())
        && let Ok(folder) = lumen_common::paths::canonicalize(folder)
    {
        let followed = shown(folder.join(name));
        if !paths.contains(&followed) {
            paths.push(followed);
        }
    }
    paths
}

/// `path` without Windows' verbatim disk prefix, which only some spellings of a path keep.
pub(super) fn plain(path: &Path) -> PathBuf {
    if cfg!(windows) {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\")
            && rest.as_bytes().get(1) == Some(&b':')
        {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// `name` as Windows creates it: trailing dots and spaces are dropped.
pub(super) fn windows_name(name: &str) -> &str {
    let trimmed = name.trim_end_matches(['.', ' ']);
    if trimmed.is_empty() { name } else { trimmed }
}

/// Where `path` leads through links whose target does not exist; `None` without such a link.
fn through_broken_links(path: &Path) -> Option<PathBuf> {
    let mut current = path.to_path_buf();
    let mut followed = false;
    // As many hops as the system follows; a loop fails the write itself.
    for _ in 0..16 {
        let mut probe = PathBuf::new();
        let mut rest = current.components();
        let mut next = None;
        while let Some(component) = rest.next() {
            probe.push(component);
            let broken = std::fs::symlink_metadata(&probe).is_ok_and(|meta| meta.is_symlink())
                && std::fs::metadata(&probe).is_err();
            if broken {
                let mut target = probe.parent()?.join(std::fs::read_link(&probe).ok()?);
                if rest.clone().next().is_some() {
                    target.push(rest.as_path());
                }
                next = Some(lexical_normalize(&target));
                break;
            }
        }
        match next {
            Some(next) => current = next,
            None => break,
        }
        followed = true;
    }
    followed.then_some(current)
}

/// `path` with its existing part spelled as the file system spells it.
fn on_disk(path: &Path) -> PathBuf {
    let mut missing: Vec<std::ffi::OsString> = Vec::new();
    let mut probe = path.to_path_buf();
    loop {
        if let Ok(mut real) = lumen_common::paths::canonicalize(&probe) {
            for name in missing.iter().rev() {
                match name.to_str() {
                    Some(text) if cfg!(windows) => real.push(windows_name(text)),
                    _ => real.push(name),
                }
            }
            return real;
        }
        let Some(name) = probe.file_name().map(std::ffi::OsStr::to_os_string) else {
            return path.to_path_buf();
        };
        missing.push(name);
        if !probe.pop() {
            return path.to_path_buf();
        }
    }
}
