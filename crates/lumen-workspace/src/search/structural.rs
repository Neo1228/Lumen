//! Structural search over the workspace and the repository symbol map: the walker's file rules
//! with [`lumen_editor::structural`] reading each file.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use lumen_editor::structural::{Grammar, Hit, MAX_SOURCE_BYTES, Rule, RuleError, outline};

use super::walker::{read_text, walk};
use super::{
    RawMatch, SearchDone, SearchEngineKind, SearchEvent, SearchMatch, SearchOptions, build_match,
    glob_filters,
};

/// Longest matched text or replacement a result row keeps; a longer match is listed but cannot
/// be applied on its own.
const MAX_ROW_BYTES: usize = 16 * 1024;
/// Most symbols the map lists for one file.
const MAX_FILE_SYMBOLS: usize = 80;

/// What a structural result row holds besides its first line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructuralMatch {
    /// The whole matched code.
    pub text: String,
    /// What the rewrite puts there.
    pub rewrite: Option<String>,
}

/// The rules of one structural query, one per grammar that can read its pattern.
#[derive(Clone, Debug)]
pub struct StructuralQuery {
    rules: HashMap<Grammar, Rule>,
}

impl StructuralQuery {
    /// Compile the query of `options` with the replacement in `options.rewrite`. Fails only
    /// when no grammar can use it.
    pub fn new(options: &SearchOptions) -> Result<Self, String> {
        let mut rules = HashMap::new();
        let mut failure: Option<RuleError> = None;
        for grammar in Grammar::ALL {
            match Rule::new(grammar, &options.query, options.rewrite.as_deref()) {
                Ok(rule) => {
                    rules.insert(grammar, rule);
                }
                // A missing capture says more than a grammar that cannot read the pattern.
                Err(error) => {
                    if failure.is_none() || matches!(error, RuleError::UnknownVariable(_)) {
                        failure = Some(error);
                    }
                }
            }
        }
        match failure {
            Some(error) if rules.is_empty() => Err(error.to_string()),
            _ => Ok(Self { rules }),
        }
    }

    fn rule(&self, path: &str) -> Option<&Rule> {
        self.rules.get(&Grammar::for_path(path)?)
    }

    /// `text` of `path` with every match rewritten, and how many there were.
    pub fn rewrite_all(&self, path: &str, text: &str) -> Result<(String, usize), String> {
        match self.rule(path) {
            Some(rule) => rule.apply(text).map_err(|error| error.to_string()),
            None => Ok((text.to_owned(), 0)),
        }
    }

    /// Apply the rewrite of the one result `shown`. `None` when that code is no longer there as
    /// the row showed it, or the result would not parse.
    #[must_use]
    pub fn rewrite_match(&self, path: &str, text: &str, shown: &SearchMatch) -> Option<String> {
        let wanted = shown.structural.as_deref()?;
        let replacement = wanted.rewrite.as_deref()?;
        let rule = self.rule(path)?;
        let hit = rule.find(text, usize::MAX).into_iter().find(|hit| {
            position(text, hit.range.start) == (shown.line, shown.column)
                && text.get(hit.range.clone()) == Some(wanted.text.as_str())
                && hit.replacement.as_deref() == Some(replacement)
        })?;
        let mut out = text.to_owned();
        out.replace_range(hit.range, replacement);
        Some(out)
    }
}

/// 1-based line and character column of `offset`.
fn position(text: &str, offset: usize) -> (u32, u32) {
    let head = &text[..offset];
    let start = head.rfind('\n').map_or(0, |at| at + 1);
    let line = head.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = head[start..].chars().count() + 1;
    (
        u32::try_from(line).unwrap_or(u32::MAX),
        u32::try_from(column).unwrap_or(u32::MAX),
    )
}

/// The result row of one hit: the first line of the match.
fn row(text: &str, hit: Hit) -> Option<SearchMatch> {
    let start = text[..hit.range.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[hit.range.start..]
        .find('\n')
        .map_or(text.len(), |at| hit.range.start + at);
    let line = text[start..end].trim_end_matches('\r');
    let from = hit.range.start - start;
    let (number, _) = position(text, hit.range.start);
    let mut built = build_match(RawMatch {
        line: number,
        text: line,
        start: from,
        end: (hit.range.end - start).min(line.len()),
    })?;
    let matched = &text[hit.range];
    let fits = matched.len() <= MAX_ROW_BYTES
        && hit
            .replacement
            .as_ref()
            .is_none_or(|with| with.len() <= MAX_ROW_BYTES);
    if fits {
        built.structural = Some(Box::new(StructuralMatch {
            text: matched.to_owned(),
            rewrite: hit.replacement,
        }));
    }
    Some(built)
}

pub(super) fn run(
    root: &Path,
    options: &SearchOptions,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(SearchEvent),
) -> SearchDone {
    let done = |truncated, error| SearchDone {
        engine: SearchEngineKind::Structural,
        truncated,
        error,
    };
    let query = match StructuralQuery::new(options) {
        Ok(query) => query,
        Err(error) => return done(false, Some(error)),
    };
    let (include, exclude) = glob_filters(options);
    let cap = options.cap();
    let mut total = 0;
    let mut truncated = false;
    walk(root, "", cancel, &mut |path, rel| {
        let Some(rule) = query.rule(rel) else {
            return ControlFlow::Continue(());
        };
        if include.as_ref().is_some_and(|set| !set.matches(rel))
            || exclude.as_ref().is_some_and(|set| set.matches(rel))
        {
            return ControlFlow::Continue(());
        }
        let Some(text) = read_text(path).filter(|text| text.len() <= MAX_SOURCE_BYTES) else {
            return ControlFlow::Continue(());
        };
        let mut hits = rule.find(&text, cap - total + 1);
        if hits.len() > cap - total {
            hits.truncate(cap - total);
            truncated = true;
        }
        total += hits.len();
        let matches: Vec<SearchMatch> =
            hits.into_iter().filter_map(|hit| row(&text, hit)).collect();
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
    done(truncated, None)
}

/// The declarations of a workspace, file by file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoMap {
    /// A path line, then one indented line per declaration ending in its line number.
    pub text: String,
    /// Files listed.
    pub files: usize,
    /// Files were left out because `max_files` or `max_bytes` was reached.
    pub truncated: bool,
}

/// Map the Rust, TypeScript, JavaScript, Python and Go files below `scope` (all of `root` when
/// empty), skipping ignored and secret files as the search does, and any folder named in
/// `skipped` (build output and dependencies).
#[must_use]
pub fn repo_map(
    root: &Path,
    scope: &str,
    skipped: &[&str],
    max_files: usize,
    max_bytes: usize,
    cancel: &AtomicBool,
) -> RepoMap {
    let mut map = RepoMap::default();
    walk(root, scope, cancel, &mut |path, rel| {
        if cancel.load(Ordering::Relaxed) {
            return ControlFlow::Break(());
        }
        // A folder asked for by name is mapped even when it is one that is normally skipped.
        let below = rel.strip_prefix(scope).unwrap_or(rel);
        if below
            .rsplit_once('/')
            .is_some_and(|(folders, _)| folders.split('/').any(|name| skipped.contains(&name)))
        {
            return ControlFlow::Continue(());
        }
        let Some(grammar) = Grammar::for_path(rel) else {
            return ControlFlow::Continue(());
        };
        let Some(text) = read_text(path).filter(|text| text.len() <= MAX_SOURCE_BYTES) else {
            return ControlFlow::Continue(());
        };
        let symbols = outline(grammar, &text);
        if symbols.is_empty() {
            return ControlFlow::Continue(());
        }
        let mut entry = format!("{rel}\n");
        for symbol in symbols.iter().take(MAX_FILE_SYMBOLS) {
            let indent = usize::from(symbol.depth) + 1;
            let _ = writeln!(
                entry,
                "{:indent$}{} {} {}",
                "", symbol.kind, symbol.name, symbol.line
            );
        }
        if symbols.len() > MAX_FILE_SYMBOLS {
            let _ = writeln!(entry, " … {} more", symbols.len() - MAX_FILE_SYMBOLS);
        }
        if map.files >= max_files || map.text.len() + entry.len() > max_bytes {
            map.truncated = true;
            return ControlFlow::Break(());
        }
        map.text.push_str(&entry);
        map.files += 1;
        ControlFlow::Continue(())
    });
    map
}
