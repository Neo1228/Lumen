//! In-tree walker: sorted recursive scan respecting `.gitignore`, secret paths, symlinks and the
//! 5 MB file cap. The text search falls back to it without ripgrep; structural search and the
//! repository map always use it.

use std::fs;
use std::io::Read;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use lumen_common::text_encoding::{self, Encoding};

use super::glob::IgnoreRules;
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
/// `cancel` is set.
pub(crate) fn walk(
    root: &Path,
    scope: &str,
    cancel: &AtomicBool,
    file: &mut dyn FnMut(&Path, &str) -> ControlFlow<()>,
) {
    let mut ignores = IgnoreRules::default();
    read_ignores(&mut ignores, root, "");
    let mut state = Walk {
        scope: scope.trim_matches('/'),
        cancel,
        file,
    };
    let _ = state.visit_dir(root, "", &ignores, 0);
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

/// The ignore files ripgrep reads in a directory; `.ignore` wins, so it is read last.
fn read_ignores(ignores: &mut IgnoreRules, dir: &Path, rel_dir: &str) {
    for name in [".gitignore", ".ignore"] {
        if let Ok(content) = fs::read_to_string(dir.join(name)) {
            ignores.extend(IgnoreRules::parse(&content, rel_dir));
        }
    }
}

/// Whether `path` is `folder` or below it.
fn under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

struct Walk<'a> {
    scope: &'a str,
    cancel: &'a AtomicBool,
    file: &'a mut dyn FnMut(&Path, &str) -> ControlFlow<()>,
}

impl Walk<'_> {
    fn visit_dir(
        &mut self,
        dir: &Path,
        rel_dir: &str,
        inherited: &IgnoreRules,
        depth: usize,
    ) -> ControlFlow<()> {
        if depth > MAX_DEPTH {
            return ControlFlow::Continue(());
        }
        let mut ignores = inherited.clone();
        if !rel_dir.is_empty() {
            read_ignores(&mut ignores, dir, rel_dir);
        }
        let Ok(read) = fs::read_dir(dir) else {
            return ControlFlow::Continue(());
        };
        let mut entries: Vec<_> = read.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            if self.cancel.load(Ordering::Relaxed) {
                return ControlFlow::Break(());
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" || name == ".jj" || is_secret_component(&name) {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let rel = if rel_dir.is_empty() {
                name
            } else {
                format!("{rel_dir}/{name}")
            };
            let inside = self.scope.is_empty() || under(&rel, self.scope);
            let path = entry.path();
            if file_type.is_dir() {
                if (inside || under(self.scope, &rel)) && !ignores.ignored(&rel, true) {
                    self.visit_dir(&path, &rel, &ignores, depth + 1)?;
                }
            } else if file_type.is_file() && inside && !ignores.ignored(&rel, false) {
                (self.file)(&path, &rel)?;
            }
        }
        ControlFlow::Continue(())
    }
}
