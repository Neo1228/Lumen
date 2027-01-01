//! What differs inside the submodules. The status of the repository itself does not look into
//! them: git would do that with the settings of each, which a command may have written. Here each
//! is read as a repository of its own, through [`git_text`].

use std::path::{Component, Path};
use std::time::{Duration, Instant};

use super::{ScmArea, ScmEntry, ScmKind, ScmSnapshot, git_text};

const MAX_FILE_BYTES: u64 = 256 * 1024;
/// Submodules looked into on each read of the panel.
const MAX_LOOKED_INTO: usize = 32;

/// Add the changes inside the submodules `.gitmodules` names to `snapshot`.
pub(super) fn add(root: &Path, snapshot: &mut ScmSnapshot, timeout: Duration) {
    let file = root.join(".gitmodules");
    let small = std::fs::symlink_metadata(&file)
        .is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_FILE_BYTES);
    if !small {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    let mut added = false;
    // For all of them together.
    let started = Instant::now();
    for path in paths(&text)
        .filter(|path| is_checked_out(root, path))
        .take(MAX_LOOKED_INTO)
    {
        let folder = root.join(path);
        let args = ["status", "--porcelain=v1", "-z", "--untracked-files=normal"];
        let left = timeout.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        let Ok(said) = git_text(&folder, &args, left) else {
            continue;
        };
        let untracked = said.split('\0').any(|entry| entry.starts_with("??"));
        let modified = said
            .split('\0')
            .any(|entry| !entry.is_empty() && !entry.starts_with("??"));
        if !untracked && !modified {
            continue;
        }
        let state = snapshot.submodules.entry(path.to_owned()).or_default();
        state.modified |= modified;
        state.untracked |= untracked;
        let listed = |entry: &ScmEntry| entry.path == path && entry.area == ScmArea::Changes;
        if !snapshot.entries.iter().any(listed) {
            added = true;
            snapshot.entries.push(ScmEntry {
                path: path.to_owned(),
                old_path: None,
                area: ScmArea::Changes,
                kind: ScmKind::Modified,
                counts: None,
                conflict: None,
            });
        }
    }
    if added {
        snapshot
            .entries
            .sort_by_cached_key(|entry| entry.path.to_lowercase());
    }
}

/// The `path` values of a `.gitmodules` file.
fn paths(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("path"))
        .map(|(_, path)| path.trim().trim_matches('"'))
}

/// Whether a repository lies at `path` below `root`, reached through no link.
fn is_checked_out(root: &Path, path: &str) -> bool {
    let relative = Path::new(path);
    let plain = !path.is_empty()
        && relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    let mut folder = root.to_path_buf();
    plain
        && relative.components().all(|part| {
            folder.push(part);
            std::fs::symlink_metadata(&folder).is_ok_and(|meta| meta.is_dir())
        })
        && std::fs::symlink_metadata(folder.join(".git")).is_ok()
}
