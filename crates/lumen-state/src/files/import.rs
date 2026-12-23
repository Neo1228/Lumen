//! Copy OS-dropped files and folders into a workspace folder without overwriting anything.

use std::fs;
use std::path::{Component, Path, PathBuf};

/// Most files copied by one drop.
const MAX_IMPORT_FILES: usize = 2000;
/// Most bytes copied by one drop.
const MAX_IMPORT_BYTES: u64 = 512 * 1024 * 1024;
/// Most directory levels descended while copying a dropped folder.
const MAX_IMPORT_DEPTH: usize = 32;

/// Result of importing dropped paths.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ImportReport {
    /// Workspace-relative paths that were created.
    pub imported: Vec<String>,
    /// Source paths that were refused (already inside the target, symlinks, over budget).
    pub skipped: Vec<String>,
    /// Total bytes copied.
    pub bytes: u64,
}

/// Validate a workspace-relative folder and return its absolute path under `root`.
pub(super) fn resolve_target_dir(root: &Path, dir_rel: &str) -> Result<PathBuf, String> {
    let rel = dir_rel.trim_matches('/');
    for component in Path::new(rel).components() {
        match component {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(crate::i18n::tr(
                    "korean.msg.target_folder_leaves_the_workspace",
                ));
            }
        }
    }
    let root = lumen_common::paths::canonicalize(root)
        .map_err(|err| crate::i18n::tr_with("korean.msg.workspace_root", &[("err", &err)]))?;
    let target = if rel.is_empty() {
        root.clone()
    } else {
        let joined = root.join(rel);
        lumen_common::paths::canonicalize(&joined)
            .map_err(|err| crate::i18n::tr_with("korean.msg.target_folder", &[("err", &err)]))?
    };
    if !target.starts_with(&root) {
        return Err(crate::i18n::tr(
            "korean.msg.target_folder_leaves_the_workspace",
        ));
    }
    if !target.is_dir() {
        return Err(crate::i18n::tr("korean.msg.target_is_not_a_folder"));
    }
    Ok(target)
}

/// A destination name in `dir` that does not exist yet: `name`, then `name (2)`, `name (3)`…
fn unique_destination(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, extension) = if is_dir {
        (name.to_owned(), String::new())
    } else {
        match name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => (stem.to_owned(), format!(".{ext}")),
            _ => (name.to_owned(), String::new()),
        }
    };
    for index in 2..1000 {
        let candidate = dir.join(format!("{stem} ({index}){extension}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{name} (copy)"))
}

struct Budget {
    files: usize,
    bytes: u64,
}

/// Copy `sources` into workspace folder `dir_rel` (`""` for the root), renaming on collision.
///
/// Symlinks, sockets and other special files are skipped; loops and oversized drops stop at
/// the bounds in this module and report the remaining sources as skipped.
pub(super) fn import_paths(
    root: &Path,
    dir_rel: &str,
    sources: &[PathBuf],
) -> Result<ImportReport, String> {
    let target = resolve_target_dir(root, dir_rel)?;
    let root = lumen_common::paths::canonicalize(root)
        .map_err(|err| crate::i18n::tr_with("korean.msg.workspace_root", &[("err", &err)]))?;
    let mut report = ImportReport::default();
    let mut budget = Budget { files: 0, bytes: 0 };
    for source in sources {
        let meta = match fs::symlink_metadata(source) {
            Ok(meta) => meta,
            Err(_) => {
                report.skipped.push(source.display().to_string());
                continue;
            }
        };
        if meta.is_symlink() || !(meta.is_file() || meta.is_dir()) {
            report.skipped.push(source.display().to_string());
            continue;
        }
        // A source already inside the destination would copy onto itself.
        if let Ok(canonical) = lumen_common::paths::canonicalize(source)
            && canonical.starts_with(&target)
        {
            report.skipped.push(source.display().to_string());
            continue;
        }
        let Some(name) = source.file_name() else {
            report.skipped.push(source.display().to_string());
            continue;
        };
        let Some(name) = name.to_str() else {
            report.skipped.push(source.display().to_string());
            continue;
        };
        let destination = unique_destination(&target, name, meta.is_dir());
        let copied = if meta.is_dir() {
            copy_dir(source, &destination, 0, &mut budget, &mut report)
        } else {
            copy_file(source, &destination, &meta, &mut budget, &mut report)
        };
        if copied {
            if let Ok(rel) = destination.strip_prefix(&root) {
                report
                    .imported
                    .push(rel.to_string_lossy().replace('\\', "/"));
            }
        } else {
            report.skipped.push(source.display().to_string());
        }
    }
    Ok(report)
}

fn over_budget(budget: &Budget, meta: &fs::Metadata) -> bool {
    budget.files >= MAX_IMPORT_FILES || budget.bytes.saturating_add(meta.len()) > MAX_IMPORT_BYTES
}

fn copy_file(
    source: &Path,
    destination: &Path,
    meta: &fs::Metadata,
    budget: &mut Budget,
    report: &mut ImportReport,
) -> bool {
    if over_budget(budget, meta) {
        return false;
    }
    match fs::copy(source, destination) {
        Ok(bytes) => {
            budget.files += 1;
            budget.bytes = budget.bytes.saturating_add(bytes);
            report.bytes = budget.bytes;
            true
        }
        Err(_) => false,
    }
}

fn copy_dir(
    source: &Path,
    destination: &Path,
    depth: usize,
    budget: &mut Budget,
    report: &mut ImportReport,
) -> bool {
    if depth > MAX_IMPORT_DEPTH || budget.files >= MAX_IMPORT_FILES {
        return false;
    }
    if fs::create_dir(destination).is_err() {
        return false;
    }
    let mut all_copied = true;
    let read = match fs::read_dir(source) {
        Ok(read) => read,
        Err(_) => return false,
    };
    for entry in read.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            all_copied = false;
            continue;
        };
        if meta.is_symlink() {
            all_copied = false;
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            all_copied = false;
            continue;
        };
        let child = destination.join(name);
        let copied = if meta.is_dir() {
            copy_dir(&path, &child, depth + 1, budget, report)
        } else if meta.is_file() {
            copy_file(&path, &child, &meta, budget, report)
        } else {
            false
        };
        if !copied {
            all_copied = false;
        }
    }
    all_copied || budget.files >= MAX_IMPORT_FILES
}

/// Short human description of an import outcome for a status line.
pub(super) fn describe(report: &ImportReport) -> String {
    match (report.imported.len(), report.skipped.len()) {
        (1, 0) => format!("Imported {}", report.imported[0]),
        (n, 0) => crate::i18n::tr_with("korean.msg.imported_items", &[("n", &n)]),
        (n, s) => {
            crate::i18n::tr_with("korean.msg.imported_items_skipped", &[("n", &n), ("s", &s)])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_files_into_the_target_folder_with_a_unique_name_on_collision() {
        let ws = lumen_core::testutil::TestDir::new("import-ws");
        let outside = lumen_core::testutil::TestDir::new("import-src");
        fs::create_dir(ws.join("docs")).expect("mkdir");
        fs::write(ws.join("docs").join("a.txt"), b"keep").expect("existing");
        let source = outside.join("a.txt");
        fs::write(&source, b"new").expect("source");
        let report = import_paths(&ws, "docs", &[source]).expect("import");
        assert_eq!(report.imported, vec!["docs/a (2).txt"]);
        assert_eq!(
            fs::read(ws.join("docs").join("a.txt")).expect("read"),
            b"keep"
        );
        assert_eq!(
            fs::read(ws.join("docs").join("a (2).txt")).expect("read"),
            b"new"
        );
    }

    #[test]
    fn copies_recursive_folders_and_skips_sources_already_inside() {
        let ws = lumen_core::testutil::TestDir::new("import-tree");
        let outside = lumen_core::testutil::TestDir::new("import-tree-src");
        fs::create_dir_all(outside.join("pack").join("deep")).expect("dirs");
        fs::write(outside.join("pack").join("one.txt"), b"1").expect("write");
        fs::write(outside.join("pack").join("deep").join("two.txt"), b"22").expect("write");
        let report = import_paths(&ws, "", &[outside.join("pack")]).expect("import");
        assert_eq!(report.imported.len(), 1);
        assert_eq!(fs::read(ws.join("pack/one.txt")).expect("read"), b"1");
        assert_eq!(fs::read(ws.join("pack/deep/two.txt")).expect("read"), b"22");
        let again = import_paths(&ws, "pack", &[ws.join("pack")]).expect("skip self");
        assert!(again.imported.is_empty());
    }

    #[test]
    fn rejects_target_outside_the_workspace() {
        let ws = lumen_core::testutil::TestDir::new("import-escape");
        assert!(import_paths(&ws, "../elsewhere", &[]).is_err());
        assert!(resolve_target_dir(&ws, "/etc").is_err());
    }
}
