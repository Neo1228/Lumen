mod glob;
mod read;
mod search;
mod symbols;
mod write;
pub(super) use glob::tool_glob;
use read::marked_text;
pub(super) use read::{tool_file_hash, tool_list_dir, tool_read_file};
pub(super) use search::tool_search_files;
pub(super) use symbols::tool_symbol_map;
pub(super) use write::{
    FileToolRun, preview_write_or_replace, run_replace_in_file, run_write_file, write_atomic,
};

use super::error::ToolError;

use super::unseen::{Content, PREVIEW_TEXT_LIMIT};

use crate::config::{truncate_bytes, truncate_chars};

use crate::native::defs::{LIST_LIMIT, arg_str};

use crate::native::paths::{is_secret_path, protected_write_target, resolve_tool_path};

use lumen_common::text_encoding::{self, Encoding};

use lumen_workspace::search::{
    LinePattern, SearchBackend, SearchEvent, SearchOptions, repo_map, run_search,
};

use serde_json::Value;

use std::collections::HashMap;

use std::ffi::OsString;

use std::fs;

use std::io::{BufRead, BufReader, Cursor, Read, Seek, Write};

use std::path::{Path, PathBuf};

use std::sync::atomic::{AtomicU64, Ordering};

/// Largest read_file response (bytes) before truncation.
const FILE_READ_LIMIT: usize = 65_536;

/// Lines and bytes `read_file` returns when the model names no range.
const READ_PAGE_LINES: usize = 500;

const READ_PAGE_BYTES: usize = 16 * 1024;

/// Most directory entries list_dir reports before truncating.
const MAX_LIST_ENTRIES: usize = 1_000;

/// Largest file read_file accepts for a full rewrite or write_file content, in bytes.
pub(super) const MAX_FILE_CONTENT_BYTES: usize = 1_000_000;

/// Largest file search_files scans, in bytes.
const MAX_SEARCH_FILE_BYTES: u64 = 262_144;

/// Longest search_files match line shown, in characters.
const MAX_SEARCH_LINE_CHARS: usize = 200;

/// Most search_files matches returned before truncation.
const MAX_SEARCH_RESULTS: usize = 200;

/// Longest path shown in a tool refusal message, in characters.
const PATH_DISPLAY_CHARS: usize = 120;

static TMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Whether the file at `path` can be run as a program; always false where files carry no mode.
pub(super) fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::metadata(path)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

/// Most lines a ranged `read_file` returns in one call.
const READ_MAX_LINES: usize = 2_000;

/// Longest single line `read_file` shows as one row. A longer one is cut, and says so; stored
/// text of an earlier request continues on the next row instead.
const READ_LINE_BYTES: usize = 8 * 1024;

/// Default result cap for `glob`; larger values clamp to [`GLOB_MAX_LIMIT`].
const GLOB_DEFAULT_RESULTS: usize = 200;

const GLOB_MAX_LIMIT: usize = 1_000;

/// Directories `glob` does not descend into unless the pattern names them; hidden directories are
/// always skipped, like `search_files`.
const SKIPPED_DIRS: [&str; 5] = ["target", "node_modules", "dist", "build", "vendor"];

pub(crate) enum ToolOutcome {
    Done(String),
    Denied(String),
    Error(String),
}

fn secret_refusal(tool: &str, path: &str) -> String {
    format!(
        "{tool} refuses {}: it looks like a credentials file. Ask the user to paste what you need, or run in Full mode",
        truncate_chars(path, PATH_DISPLAY_CHARS)
    )
}

fn protected_refusal(tool: &str, protected: &str) -> String {
    format!("{tool} refuses to modify {protected} inside the workspace")
}

/// Stable FNV-1a 64-bit content hash used as a lightweight edit snapshot anchor.
pub(crate) fn content_hash(bytes: &[u8]) -> String {
    let mut hash: u64 = 1469598103934665603;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(1099511628211);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_and_search_caps_stay_in_order() {
        const {
            assert!(FILE_READ_LIMIT > 0);
            assert!(
                FILE_READ_LIMIT <= MAX_FILE_CONTENT_BYTES,
                "read cap must not exceed the content cap"
            );
            assert!(
                MAX_SEARCH_FILE_BYTES >= FILE_READ_LIMIT as u64,
                "search must be able to probe at least one read window"
            );
            assert!(MAX_LIST_ENTRIES > 0);
            assert!(MAX_SEARCH_RESULTS <= MAX_LIST_ENTRIES);
        }
    }
}

#[cfg(test)]
mod paging_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_long_file_is_returned_one_page_at_a_time() {
        let dir = std::env::temp_dir().join(format!("lumen-paging-{}", std::process::id()));
        fs::create_dir_all(&dir).ok();
        // Tools take the canonical root; the temporary folder can sit behind a link.
        let dir = lumen_common::paths::canonicalize(&dir).expect("canonical folder");
        let body: String = (1..=1200).map(|n| format!("line {n}\n")).collect();
        fs::write(dir.join("long.txt"), body).ok();
        let read = |args| match tool_read_file(&dir, &args, false) {
            ToolOutcome::Done(text) => text,
            ToolOutcome::Denied(text) | ToolOutcome::Error(text) => text,
        };
        let first = read(json!({"path": "long.txt"}));
        assert!(first.starts_with("line 1\n"));
        assert!(
            first.ends_with("lines 1-500 of 1200; continue with offset=501"),
            "{first}"
        );
        let next = read(json!({"path": "long.txt", "offset": 501, "limit": 2}));
        assert!(next.contains("501| line 501"));
        assert!(next.contains("lines 501-502 of 1200"), "{next}");
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;
    use lumen_common::testutil::TestDir;
    use serde_json::json;

    #[test]
    fn the_symbol_map_answers_with_workspace_paths() {
        let dir = TestDir::with_prefix("lumen-tools", "symbol-map");
        fs::create_dir_all(dir.join("src")).expect("folder");
        fs::write(dir.join("src/a.rs"), "fn alpha() {}\n").expect("write");
        fs::write(dir.join("src/b.rs"), "fn beta() {}\n").expect("write");
        let root = lumen_common::paths::canonicalize(&dir).expect("canonical folder");
        let map = |args| match tool_symbol_map(&root, &args, false) {
            ToolOutcome::Done(text) => text,
            ToolOutcome::Denied(text) | ToolOutcome::Error(text) => text,
        };
        assert_eq!(
            map(json!({})),
            "src/a.rs\n fn alpha 1\nsrc/b.rs\n fn beta 1\n"
        );
        assert_eq!(map(json!({"path": "src/b.rs"})), "src/b.rs\n fn beta 1\n");
        assert!(map(json!({"max_files": 1})).contains("truncated"));
        assert!(map(json!({"path": ".."})).contains("escapes workspace root"));
    }

    #[test]
    fn search_reads_a_regex_unless_asked_for_text() {
        let dir = TestDir::with_prefix("lumen-agent-search", "regex");
        let root = dir.canonical();
        fs::write(
            root.join("a.rs"),
            "fn one() {}\nfn two() {}\nlet a = \"fn (\";\n",
        )
        .expect("write");
        for path in [".", "a.rs"] {
            let search = |extra: Value| {
                let mut args = json!({"path": path});
                for (key, value) in extra.as_object().expect("object") {
                    args[key] = value.clone();
                }
                tool_search_files(&root, &args, false)
            };
            let ToolOutcome::Done(found) = search(json!({"query": r"fn \w+\("})) else {
                panic!("search failed");
            };
            assert_eq!(found, "a.rs:1: fn one() {}\na.rs:2: fn two() {}");
            let ToolOutcome::Done(found) = search(json!({"query": "fn (", "literal": true})) else {
                panic!("search failed");
            };
            assert_eq!(found, "a.rs:3: let a = \"fn (\";");
            let ToolOutcome::Error(error) = search(json!({"query": "fn ("})) else {
                panic!("an unclosed group is an error, not an empty result");
            };
            assert_eq!(
                error,
                "invalid regex: unclosed group (literal=true searches the text as written)"
            );
            let ToolOutcome::Done(found) = search(json!({"query": "fn", "max_results": 1})) else {
                panic!("search failed");
            };
            assert_eq!(found, "a.rs:1: fn one() {}\n… [more matches truncated]");
        }
    }

    #[test]
    fn search_reads_marked_files_with_their_line_numbers() {
        use lumen_common::text_encoding::{Encoding, encode};
        let dir = TestDir::with_prefix("lumen-agent-search", "utf16");
        let root = dir.canonical();
        for (name, encoding) in [
            ("le.txt", Encoding::Utf16Le),
            ("be.txt", Encoding::Utf16Be),
            ("bom.txt", Encoding::Utf8Bom),
        ] {
            fs::write(
                root.join(name),
                encode("needle 😀\r\nno\r\nneedle\r\n", encoding),
            )
            .expect("write");
            let args = json!({"path": name, "query": "^needle"});
            let ToolOutcome::Done(found) = tool_search_files(&root, &args, false) else {
                panic!("search failed");
            };
            assert_eq!(found, format!("{name}:1: needle 😀\n{name}:3: needle"));
        }
    }
}
