//! Workspace text search: ripgrep when available, an in-tree walker otherwise.
//!
//! Both backends share one option set, one match shape (clipped preview around the hit) and one
//! cancellation flag. Results stream as `SearchEvent::Matches` chunks so the UI can show them
//! while the scan runs; `SearchEvent::Done` closes the scan with an honest truncation flag.

pub(crate) mod glob;
mod rg;
mod walker;

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use lumen_editor::search::{FindOptions, Finder};

use self::glob::GlobSet;

/// Default cap on matches returned across the workspace.
pub const DEFAULT_MAX_RESULTS: usize = 2000;
/// Largest file either backend reads (`rg --max-filesize 5M`).
pub const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
/// Longest preview line kept for a match.
pub const MAX_LINE_CHARS: usize = 500;

/// One text search. Empty `include_pattern`/`exclude_pattern` mean no filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchOptions {
    pub query: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
    pub include_pattern: String,
    pub exclude_pattern: String,
    pub max_results: usize,
}

impl SearchOptions {
    pub fn new(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            case_sensitive: false,
            whole_word: false,
            use_regex: false,
            include_pattern: String::new(),
            exclude_pattern: String::new(),
            max_results: DEFAULT_MAX_RESULTS,
        }
    }

    pub(crate) fn cap(&self) -> usize {
        self.max_results.clamp(1, DEFAULT_MAX_RESULTS)
    }

    pub(crate) fn finder(&self) -> Result<Finder, String> {
        Finder::new(
            &self.query,
            FindOptions {
                case_sensitive: self.case_sensitive,
                whole_word: self.whole_word,
                regex: self.use_regex,
            },
        )
        .map_err(|error| error.to_string())
    }
}

/// One hit inside a file line. `column`/`match_length` are 1-based char position and char count in
/// the full line; `display_column`/`display_length` point at the clipped `line_content`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    pub line: u32,
    pub column: u32,
    pub match_length: u32,
    pub line_content: String,
    pub display_column: u32,
    pub display_length: u32,
}

/// All hits in one workspace file, grouped by file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchFileResult {
    pub path: String,
    pub matches: Vec<SearchMatch>,
}

/// Which backend produced a scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SearchEngineKind {
    #[default]
    Walker,
    Ripgrep,
}

impl SearchEngineKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ripgrep => "rg",
            Self::Walker => "walker",
        }
    }
}

/// Backend choice; `Auto` uses `rg` when it can be spawned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SearchBackend {
    #[default]
    Auto,
    Ripgrep,
    Walker,
}

/// End-of-scan facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchDone {
    pub engine: SearchEngineKind,
    pub truncated: bool,
    pub error: Option<String>,
}

/// Streaming output of one scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchEvent {
    Matches {
        path: String,
        matches: Vec<SearchMatch>,
    },
    Done(SearchDone),
}

/// Raw match details shared by both backends before the line preview is clipped.
pub(crate) struct RawMatch<'a> {
    pub line: u32,
    pub text: &'a str,
    pub start: usize,
    pub end: usize,
}

/// Build the clipped match the UI paints from byte offsets into `text`.
pub(crate) fn build_match(raw: RawMatch<'_>) -> Option<SearchMatch> {
    let text = raw.text.strip_suffix('\r').unwrap_or(raw.text);
    let len = text.len();
    if raw.start >= raw.end || raw.end > len {
        return None;
    }
    if !text.is_char_boundary(raw.start) || !text.is_char_boundary(raw.end) {
        return None;
    }
    let char_start = text[..raw.start].chars().count();
    let char_len = text[raw.start..raw.end].chars().count();
    if char_len == 0 {
        return None;
    }
    let total_chars = text.chars().count();
    let (line_content, display_column, display_length) = if total_chars <= MAX_LINE_CHARS {
        (text.to_owned(), char_start + 1, char_len)
    } else {
        let clamped_len = char_len.min(MAX_LINE_CHARS);
        let remaining = MAX_LINE_CHARS.saturating_sub(clamped_len);
        let left_budget = remaining / 2;
        let mut window_start = char_start.saturating_sub(left_budget);
        let window_end = (window_start + MAX_LINE_CHARS).min(total_chars);
        window_start = window_end.saturating_sub(MAX_LINE_CHARS);
        let snippet: String = text
            .chars()
            .skip(window_start)
            .take(window_end - window_start)
            .collect();
        let display_start = char_start.clamp(window_start, window_end);
        let display_end = (char_start + char_len).clamp(window_start, window_end);
        let mut shown = snippet;
        let mut column = (display_start - window_start) + 1;
        if window_start > 0 {
            shown.insert(0, '…');
            column += 1;
        }
        if window_end < total_chars {
            shown.push('…');
        }
        (shown, column, display_end.saturating_sub(display_start))
    };
    Some(SearchMatch {
        line: raw.line,
        column: u32::try_from(char_start + 1).unwrap_or(u32::MAX),
        match_length: u32::try_from(char_len).unwrap_or(u32::MAX),
        line_content,
        display_column: u32::try_from(display_column).unwrap_or(u32::MAX),
        display_length: u32::try_from(display_length).unwrap_or(u32::MAX),
    })
}

/// Path components that hold credentials and never appear in search results.
const SECRET_DIRS: [&str; 6] = [".git", ".ssh", ".aws", ".gnupg", ".kube", ".azure"];
const SECRET_FILES: [&str; 6] = [
    ".npmrc",
    ".netrc",
    ".pypirc",
    ".git-credentials",
    ".htpasswd",
    "terraform.tfvars",
];
const SECRET_EXTENSIONS: [&str; 8] = ["pem", "key", "p12", "pfx", "jks", "keystore", "kdbx", "ppk"];

pub(crate) fn is_secret_component(part: &str) -> bool {
    let lower = part.to_ascii_lowercase();
    if SECRET_DIRS.contains(&lower.as_str()) || SECRET_FILES.contains(&lower.as_str()) {
        return true;
    }
    if lower == ".env" || lower.starts_with(".env.") {
        return true;
    }
    if lower.starts_with("id_") && !lower.ends_with(".pub") {
        return true;
    }
    if lower.starts_with("credentials") {
        return true;
    }
    Path::new(&lower)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| SECRET_EXTENSIONS.contains(&ext))
}

pub(crate) fn is_secret_path(path: &str) -> bool {
    path.split('/').any(is_secret_component)
}

/// Shared compiled state for a scan.
pub(crate) struct Prepared {
    pub finder: Finder,
    pub include: Option<GlobSet>,
    pub exclude: Option<GlobSet>,
    pub cap: usize,
}

impl Prepared {
    pub(crate) fn allows(&self, path: &str) -> bool {
        if let Some(include) = &self.include
            && !include.matches(path)
        {
            return false;
        }
        if let Some(exclude) = &self.exclude
            && exclude.matches(path)
        {
            return false;
        }
        true
    }
}

pub(crate) fn prepare(options: &SearchOptions) -> Result<Prepared, String> {
    if options.query.trim().is_empty() {
        return Err("Empty search".to_owned());
    }
    let finder = options.finder()?;
    let include = if options.include_pattern.trim().is_empty() {
        None
    } else {
        let set = GlobSet::from_user(&options.include_pattern, false);
        if set.is_empty() {
            Some(GlobSet::from_user("", false))
        } else {
            Some(set)
        }
    };
    let exclude = if options.exclude_pattern.trim().is_empty() {
        None
    } else {
        let set = GlobSet::from_user(&options.exclude_pattern, false);
        (!set.is_empty()).then_some(set)
    };
    Ok(Prepared {
        finder,
        include,
        exclude,
        cap: options.cap(),
    })
}

/// Scan `root` for `options`, streaming chunks to `emit` and finishing with `SearchEvent::Done`.
pub fn run_search(
    root: &Path,
    options: &SearchOptions,
    backend: SearchBackend,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(SearchEvent),
) -> SearchDone {
    let prepared = match prepare(options) {
        Ok(prepared) => prepared,
        Err(error) => {
            let done = SearchDone {
                engine: SearchEngineKind::Walker,
                truncated: false,
                error: Some(error),
            };
            emit(SearchEvent::Done(done.clone()));
            return done;
        }
    };
    let use_rg = matches!(backend, SearchBackend::Auto | SearchBackend::Ripgrep);
    if use_rg {
        match rg::spawn(root, options, &prepared) {
            Ok(mut child) => {
                let done = rg::stream(&mut child, root, &prepared, cancel, emit);
                emit(SearchEvent::Done(done.clone()));
                return done;
            }
            Err(error) if matches!(backend, SearchBackend::Ripgrep) => {
                let done = SearchDone {
                    engine: SearchEngineKind::Ripgrep,
                    truncated: false,
                    error: Some(format!("ripgrep could not start: {error}")),
                };
                emit(SearchEvent::Done(done.clone()));
                return done;
            }
            Err(_) => {}
        }
    }
    let done = walker::run(root, &prepared, cancel, emit);
    emit(SearchEvent::Done(done.clone()));
    done
}

/// Replace every match in `text` using the same options as a search.
pub fn replace_all_in_text(
    text: &str,
    options: &SearchOptions,
    replacement: &str,
) -> Result<(String, usize), String> {
    let finder = options.finder()?;
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    // Line by line, on the content without its ending, exactly as the results were found: a
    // pattern must not reach across lines, and empty matches are never listed.
    for segment in text.split_inclusive('\n') {
        let content = line_content(segment);
        let mut copied = 0;
        for found in finder
            .regex()
            .find_all(content, usize::MAX)
            .map_err(|error| error.to_string())?
        {
            if found.end <= found.start {
                continue;
            }
            out.push_str(&content[copied..found.start]);
            out.push_str(&finder.regex().expand(content, &found, replacement));
            copied = found.end;
            count += 1;
        }
        out.push_str(&segment[copied..]);
    }
    Ok((out, count))
}

fn line_content(segment: &str) -> &str {
    let content = segment.strip_suffix('\n').unwrap_or(segment);
    content.strip_suffix('\r').unwrap_or(content)
}

/// Whether the match listed as `shown` still sits on its line of `text`.
#[must_use]
pub fn match_still_reads(text: &str, shown: &SearchMatch) -> bool {
    let Some(segment) = (shown.line as usize)
        .checked_sub(1)
        .and_then(|index| text.split_inclusive('\n').nth(index))
    else {
        return false;
    };
    let content = line_content(segment);
    let at = |chars: usize| {
        content
            .char_indices()
            .nth(chars)
            .map_or(content.len(), |(index, _)| index)
    };
    let column = shown.column.saturating_sub(1) as usize;
    build_match(RawMatch {
        line: shown.line,
        text: content,
        start: at(column),
        end: at(column + shown.match_length as usize),
    })
    .is_some_and(|built| built.line_content == shown.line_content)
}

/// Replace the one match at `line` (1-based), `column` (1-based char) with length `length` chars.
/// Returns the new text and whether a match was replaced.
pub fn replace_match_in_text(
    text: &str,
    options: &SearchOptions,
    line: u32,
    column: u32,
    length: u32,
    replacement: &str,
) -> Result<(String, bool), String> {
    let finder = options.finder()?;
    let mut offset = 0usize;
    let mut target_line = None;
    for (index, segment) in text.split_inclusive('\n').enumerate() {
        if index as u32 + 1 == line {
            target_line = Some((offset, segment));
            break;
        }
        offset += segment.len();
    }
    let Some((line_start, segment)) = target_line else {
        return Ok((text.to_owned(), false));
    };
    let content = line_content(segment);
    let wanted_char = column.saturating_sub(1) as usize;
    let wanted_len = length as usize;
    let found = finder
        .regex()
        .find_all(content, DEFAULT_MAX_RESULTS)
        .map_err(|error| error.to_string())?
        .into_iter()
        .find(|found| {
            let char_col = content[..found.start].chars().count();
            let char_len = content[found.start..found.end].chars().count();
            char_col == wanted_char && char_len == wanted_len
        });
    let Some(found) = found else {
        return Ok((text.to_owned(), false));
    };
    let expanded = finder.regex().expand(content, &found, replacement);
    let mut out =
        String::with_capacity(text.len() + expanded.len().saturating_sub(found.end - found.start));
    out.push_str(&text[..line_start + found.start]);
    out.push_str(&expanded);
    out.push_str(&text[line_start + found.end..]);
    Ok((out, true))
}

/// Split path into normalized relative form (`/` separators, no leading `./`).
pub(crate) fn normalize_relative(raw: &str, root: &Path) -> String {
    let raw = raw.replace('\\', "/");
    let root_str = root.to_string_lossy().replace('\\', "/");
    let root_str = root_str.trim_end_matches('/');
    let stripped = raw
        .strip_prefix(root_str)
        .map(|rest| rest.trim_start_matches('/'))
        .unwrap_or(raw.as_str());
    let mut out = stripped;
    while let Some(rest) = out.strip_prefix("./") {
        out = rest;
    }
    out.trim_start_matches('/').to_owned()
}

#[cfg(test)]
pub(crate) fn sorted(results: &mut [SearchFileResult]) {
    results.sort_by(|a, b| a.path.cmp(&b.path));
    for file in results.iter_mut() {
        file.matches
            .sort_by_key(|m| (m.line, m.column, m.match_length));
    }
}

#[cfg(test)]
mod replace_tests {
    use super::*;

    fn regex(query: &str) -> SearchOptions {
        SearchOptions {
            use_regex: true,
            ..SearchOptions::new(query)
        }
    }

    #[test]
    fn replacing_stays_inside_each_line_like_the_listed_matches() {
        let text = "def f():  \r\n    return 1\n\n\ndef g():\n    pass\n";
        let (out, count) = replace_all_in_text(text, &regex(r"\s+$"), "").expect("replace");
        assert_eq!(count, 1);
        assert_eq!(out, "def f():\r\n    return 1\n\n\ndef g():\n    pass\n");
        let (out, _) =
            replace_all_in_text("id,name\n1,a\n", &regex(",[^,]+$"), "").expect("replace");
        assert_eq!(out, "id\n1\n");
    }

    #[test]
    fn a_line_end_anchor_matches_before_crlf_with_every_backend() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-search", "crlf");
        std::fs::write(dir.join("a.c"), "int x;\r\nint y;\r\n").expect("write");
        for backend in [SearchBackend::Auto, SearchBackend::Walker] {
            let mut found = 0;
            run_search(
                &dir,
                &regex(";$"),
                backend,
                &AtomicBool::new(false),
                &mut |event| {
                    if let SearchEvent::Matches { matches, .. } = event {
                        found += matches.len();
                    }
                },
            );
            assert_eq!(found, 2, "{backend:?}");
        }
    }
}
