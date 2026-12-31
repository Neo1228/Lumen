//! In-tree walker: sorted recursive scan respecting git's ignore rules, secret paths, symlinks and the
//! 5 MB file cap. The text search falls back to it without ripgrep; structural search and the
//! repository map always use it.

use std::fs;
use std::io::Read;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use ignore::{DirEntry, WalkBuilder};
use lumen_common::text_encoding::{self, Encoding};

use super::{
    MAX_FILE_BYTES, Prepared, RawMatch, SearchDone, SearchEngineKind, SearchEvent, SearchMatch,
    build_match, is_secret_component,
};

const MAX_DEPTH: usize = 64;
const BINARY_PROBE: usize = 8192;

pub(crate) fn run(
    root: &Path,
    prepared: &Prepared,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(SearchEvent),
) -> SearchDone {
    let mut total = 0;
    let mut truncated = false;
    walk(root, "", cancel, &mut |path, rel| {
        if !prepared.allows(rel) {
            return ControlFlow::Continue(());
        }
        let Some(text) = read_searched(path) else {
            return ControlFlow::Continue(());
        };
        let mut matches: Vec<SearchMatch> = Vec::new();
        let remaining = prepared.cap.saturating_sub(total);
        for (index, line) in text.lines().enumerate() {
            if truncated || cancel.load(Ordering::Relaxed) {
                break;
            }
            let found = prepared
                .finder
                .regex()
                .find_ranges(line, remaining.saturating_add(1));
            for item in found {
                if total >= prepared.cap {
                    truncated = true;
                    break;
                }
                if let Some(built) = build_match(RawMatch {
                    line: u32::try_from(index + 1).unwrap_or(u32::MAX),
                    text: line,
                    start: item.start,
                    end: item.end,
                }) {
                    matches.push(built);
                    total += 1;
                }
            }
        }
        if !matches.is_empty() {
            emit(SearchEvent::Matches {
                path: rel.to_owned(),
                matches,
            });
        }
        if truncated {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    SearchDone {
        engine: SearchEngineKind::Walker,
        truncated,
        error: None,
    }
}

/// Call `file` for every searchable file under `root` (only those below `scope`, a
/// workspace-relative folder or file, when it is not empty), in name order, until it breaks or
/// `cancel` is set. Ignore rules are git's (`.gitignore`, `.git/info/exclude`,
/// `core.excludesFile` of the user's git config) plus `.ignore`; symlinks and secret paths are
/// never entered.
pub(crate) fn walk(
    root: &Path,
    scope: &str,
    cancel: &AtomicBool,
    file: &mut dyn FnMut(&Path, &str) -> ControlFlow<()>,
) {
    let repo = root.ancestors().find(|dir| dir.join(".git").exists());
    let filter = Filter {
        root: root.to_path_buf(),
        scope: scope.trim_matches('/').to_owned(),
    };
    let entries = WalkBuilder::new(root)
        .hidden(false)
        .follow_links(false)
        // Outside a repository `.gitignore` files still count, but none from above the root.
        .require_git(repo.is_some())
        .parents(repo.is_some())
        .current_dir(repo.unwrap_or(root))
        .max_depth(Some(MAX_DEPTH + 1))
        .sort_by_file_name(Ord::cmp)
        .filter_entry(move |entry| filter.enters(entry))
        .build();
    for entry in entries.flatten() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if entry.depth() > 0
            && entry.file_type().is_some_and(|kind| kind.is_file())
            && file(entry.path(), &relative(root, entry.path())).is_break()
        {
            break;
        }
    }
}

/// What the walk leaves out on top of the ignore rules.
struct Filter {
    root: PathBuf,
    scope: String,
}

impl Filter {
    fn enters(&self, entry: &DirEntry) -> bool {
        let name = entry.file_name().to_string_lossy();
        if name == ".git" || name == ".jj" || is_secret_component(&name) {
            return false;
        }
        let Some(kind) = entry.file_type().filter(|kind| !kind.is_symlink()) else {
            return false;
        };
        if self.scope.is_empty() {
            return true;
        }
        let rel = relative(&self.root, entry.path());
        under(&rel, &self.scope) || (kind.is_dir() && under(&self.scope, &rel))
    }
}

/// `path` below `root`, `/` separated.
fn relative(root: &Path, path: &Path) -> String {
    let parts: Vec<_> = path
        .strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    parts.join("/")
}

/// The text of a file within the size cap that does not look binary.
pub(crate) fn read_text(path: &Path) -> Option<String> {
    plain_text(read_capped(path)?)
}

/// What the text search reads: [`read_text`], and files that start with a byte order mark
/// decoded without it, as ripgrep reads them. Only for reading: the mark and encoding are lost.
fn read_searched(path: &Path) -> Option<String> {
    let bytes = read_capped(path)?;
    match text_encoding::decode(&bytes) {
        Ok((text, encoding)) if encoding != Encoding::Utf8 => {
            (!text.contains('\0')).then_some(text)
        }
        _ => plain_text(bytes),
    }
}

/// The bytes of a file within the size cap.
fn read_capped(path: &Path) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.by_ref()
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= MAX_FILE_BYTES).then_some(bytes)
}

/// `bytes` as UTF-8, `None` when they look binary.
fn plain_text(bytes: Vec<u8>) -> Option<String> {
    if bytes[..bytes.len().min(BINARY_PROBE)].contains(&0) {
        return None;
    }
    Some(match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
    })
}

/// Whether `path` is `folder` or below it.
fn under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}
