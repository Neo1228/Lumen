//! Structural search over the workspace and the repository symbol map: the walker's file rules
//! with [`lumen_editor::structural`] reading each file.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::fmt::Write as _;
use std::hash::{Hash as _, Hasher as _};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime};

use lumen_editor::structural::{Grammar, Hit, MAX_SOURCE_BYTES, Rule, RuleError, Symbol, outline};

use super::walker::{read_text, walk};
use super::{
    RawMatch, SearchDone, SearchEngineKind, SearchEvent, SearchMatch, SearchOptions, build_match,
    glob_filters,
};

/// Longest matched text or replacement a result row keeps; a longer match is listed but cannot
/// be applied on its own.
const MAX_ROW_BYTES: usize = 16 * 1024;
/// Most symbols the map lists for one file, so the byte budget reaches more files.
const MAX_FILE_SYMBOLS: usize = 16;
/// A scope this small is asked for its detail: its files list up to [`MAX_NARROW_SYMBOLS`].
const NARROW_FILES: usize = 4;
const MAX_NARROW_SYMBOLS: usize = 80;
/// Most files the symbol map reads to rank them.
const MAX_RANKED_FILES: usize = 5_000;
/// Ranked files that may be too long for the room left before the map stops trying.
const MAX_MAP_MISSES: usize = 16;
/// Shorter names are not counted: they are locals and type parameters more than references.
const MIN_NAME_BYTES: usize = 3;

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
    /// Files were left out because `max_files`, `max_bytes` or the ranking limit was reached.
    pub truncated: bool,
}

/// Whether `word` introduces a named declaration the map ranks a file by.
fn declares(word: &str) -> bool {
    matches!(
        word,
        "fn" | "struct"
            | "enum"
            | "union"
            | "trait"
            | "type"
            | "const"
            | "static"
            | "macro_rules"
            | "class"
            | "def"
            | "func"
            | "function"
            | "interface"
            | "namespace"
    )
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
}

/// The name `line` declares, read from its first words. Ranking needs no parse: a miss only
/// moves a file down, and the listed files are parsed.
fn declared(line: &str) -> Option<&str> {
    let code = line.trim_start();
    let mut rest = words(code);
    let mut word = rest.find(|word| {
        !matches!(
            *word,
            "pub"
                | "crate"
                | "super"
                | "in"
                | "export"
                | "default"
                | "async"
                | "unsafe"
                | "extern"
                | "C"
                | "abstract"
                | "declare"
        )
    })?;
    if !declares(word) {
        return None;
    }
    // An indented `const` in TypeScript is a local.
    let indented = code.len() < line.len();
    if indented && matches!(word, "const" | "static") {
        return None;
    }
    // A Go method: the name follows the receiver.
    if word == "func"
        && let Some(receiver) = code.strip_prefix("func (")
    {
        rest = words(receiver.split_once(')')?.1);
    }
    while declares(word) {
        word = rest.next()?;
    }
    Some(word)
}

/// A file changed this recently is read again next time: a second write within the file
/// system's timestamp granularity would leave its stamp as it was.
const SETTLE: Duration = Duration::from_secs(2);
/// Most mapped folders whose index is held between calls.
const MAX_HELD_INDEXES: usize = 4;

/// What must be unchanged for what was read from a file to still stand for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    /// Change time and inode, where the platform reports them. A program cannot set the
    /// change time, so a rewrite that restores length and modification time still differs.
    identity: Option<(i64, i64, u64, u64)>,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt as _;
            Some((meta.ctime(), meta.ctime_nsec(), meta.dev(), meta.ino()))
        };
        #[cfg(not(unix))]
        let identity = None;
        Some(Self {
            len: meta.len(),
            modified: meta.modified().ok(),
            identity,
        })
    }
}

/// What the map keeps of one file.
#[derive(Debug, Default)]
struct Indexed {
    stamp: Option<Stamp>,
    /// The file was old enough when read for its stamp to be trusted.
    settled: bool,
    /// The names it declares.
    names: Vec<String>,
    /// The hashes of its distinct words.
    words: Vec<u64>,
    /// Its declarations, parsed the first time it is listed.
    symbols: OnceLock<Vec<Symbol>>,
}

#[derive(Debug, Default)]
struct Index {
    files: HashMap<String, Arc<Indexed>>,
    /// In how many files each word appears.
    mentions: Arc<HashMap<u64, u32>>,
}

type Held = Vec<((PathBuf, String), Arc<Index>)>;

/// The indexes by root and scope, least recently used first.
static HELD: Mutex<Held> = Mutex::new(Vec::new());

fn word_hash(word: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    word.hash(&mut hasher);
    hasher.finish()
}

fn index_file(path: &Path, stamp: Option<Stamp>, settle: Duration) -> Indexed {
    // Taken before the read, so a write during it leaves the file unsettled.
    let settled = stamp
        .and_then(|stamp| stamp.modified)
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age >= settle);
    let mut indexed = Indexed {
        stamp,
        settled,
        ..Indexed::default()
    };
    let Some(text) = read_text(path).filter(|text| text.len() <= MAX_SOURCE_BYTES) else {
        return indexed;
    };
    indexed.words = words(&text)
        .filter(|word| word.len() >= MIN_NAME_BYTES)
        .map(word_hash)
        .collect();
    indexed.words.sort_unstable();
    indexed.words.dedup();
    indexed.words.shrink_to_fit();
    indexed.names = text
        .lines()
        .filter_map(declared)
        .filter(|name| name.len() >= MIN_NAME_BYTES)
        .map(str::to_owned)
        .collect();
    indexed.names.sort_unstable();
    indexed.names.dedup();
    indexed
}

/// The index of `files`, reading only those whose stamp differs from the one held for `key`.
/// Reading is spread over the cores: it is most of the time a first map takes.
fn index(
    key: (PathBuf, String),
    files: &[(PathBuf, String, Grammar)],
    settle: Duration,
    cancel: &AtomicBool,
) -> Arc<Index> {
    let previous = {
        let held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        held.iter()
            .find(|(of, _)| *of == key)
            .map(|(_, index)| Arc::clone(index))
    };
    let next = AtomicUsize::new(0);
    let fresh = AtomicBool::new(false);
    let threads = std::thread::available_parallelism().map_or(1, |cores| cores.get().min(8));
    let read = || {
        let mut found = Vec::new();
        while !cancel.load(Ordering::Relaxed) {
            let Some((path, rel, _)) = files.get(next.fetch_add(1, Ordering::Relaxed)) else {
                break;
            };
            let stamp = Stamp::of(path);
            let held = previous
                .as_ref()
                .and_then(|index| index.files.get(rel))
                .filter(|held| held.settled && held.stamp == stamp);
            let indexed = held.map_or_else(
                || {
                    fresh.store(true, Ordering::Relaxed);
                    Arc::new(index_file(path, stamp, settle))
                },
                Arc::clone,
            );
            found.push((rel.clone(), indexed));
        }
        found
    };
    let mut built = Index::default();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(read)).collect();
        for worker in workers {
            match worker.join() {
                Ok(found) => built.files.extend(found),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
    });
    match &previous {
        Some(index) if !fresh.load(Ordering::Relaxed) && index.files.len() == built.files.len() => {
            built.mentions = Arc::clone(&index.mentions);
        }
        _ => {
            let mut mentions: HashMap<u64, u32> = HashMap::new();
            for word in built.files.values().flat_map(|file| &file.words) {
                *mentions.entry(*word).or_default() += 1;
            }
            built.mentions = Arc::new(mentions);
        }
    }
    let built = Arc::new(built);
    // A cancelled call read only some of the files.
    if !cancel.load(Ordering::Relaxed) {
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|(of, _)| *of != key);
        if held.len() >= MAX_HELD_INDEXES {
            held.remove(0);
        }
        held.push((key, Arc::clone(&built)));
    }
    built
}

/// The files the map may list, most referenced first: a file counts, for each name it declares,
/// the square root of the other files that mention the name, so one common word does not decide,
/// shared between the files declaring it. Ties keep walk order.
fn ranked<'a>(
    files: &'a [(PathBuf, String, Grammar)],
    index: &'a Index,
) -> impl Iterator<Item = (&'a (PathBuf, String, Grammar), &'a Indexed)> {
    let mut declaring: HashMap<&str, u32> = HashMap::new();
    for name in index.files.values().flat_map(|file| &file.names) {
        *declaring.entry(name).or_default() += 1;
    }
    let mut scored: Vec<_> = files
        .iter()
        .filter_map(|file| {
            let indexed: &Indexed = index.files.get(&file.1)?;
            // Folded from +0.0: an empty `sum` is -0.0, which sorts after a file with no
            // mentions.
            let score = indexed.names.iter().fold(0.0, |score, name| {
                let others = index
                    .mentions
                    .get(&word_hash(name))
                    .map_or(0, |count| count.saturating_sub(1));
                score + f64::from(others).sqrt() / f64::from(declaring[name.as_str()])
            });
            Some((score, file, indexed))
        })
        .collect();
    scored.sort_by(|a, b| f64::total_cmp(&b.0, &a.0));
    scored.into_iter().map(|(_, file, indexed)| (file, indexed))
}

/// The declarations of one file, none when it cannot be read.
fn declarations(path: &Path, grammar: Grammar) -> Vec<Symbol> {
    read_text(path)
        .filter(|text| text.len() <= MAX_SOURCE_BYTES)
        .map_or_else(Vec::new, |text| outline(grammar, &text))
}

/// The map lines of one file, at most `cap` of its symbols.
fn entry(rel: &str, symbols: &[Symbol], cap: usize) -> String {
    let mut entry = format!("{rel}\n");
    for symbol in symbols.iter().take(cap) {
        let indent = usize::from(symbol.depth) + 1;
        let _ = writeln!(
            entry,
            "{:indent$}{} {} {}",
            "", symbol.kind, symbol.name, symbol.line
        );
    }
    if symbols.len() > cap {
        let _ = writeln!(entry, " … {} more", symbols.len() - cap);
    }
    entry
}

/// The files `repo_map` reads, in walk order. The flag is set when files were left out.
fn mapped_files(
    root: &Path,
    scope: &str,
    skipped: &[&str],
    cancel: &AtomicBool,
) -> (Vec<(PathBuf, String, Grammar)>, bool) {
    let mut files = Vec::new();
    let mut cut = false;
    walk(root, scope, cancel, &mut |path, rel| {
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
        if files.len() >= MAX_RANKED_FILES {
            cut = true;
            return ControlFlow::Break(());
        }
        files.push((path.to_path_buf(), rel.to_owned(), grammar));
        ControlFlow::Continue(())
    });
    (files, cut)
}

/// Map the Rust, TypeScript, JavaScript, Python and Go files below `scope` (all of `root` when
/// empty), skipping ignored and secret files as the search does, and any folder named in
/// `skipped` (build output and dependencies). Files other files refer to most come first.
/// What was read is held, so a later call reads only the files that changed.
#[must_use]
pub fn repo_map(
    root: &Path,
    scope: &str,
    skipped: &[&str],
    max_files: usize,
    max_bytes: usize,
    cancel: &AtomicBool,
) -> RepoMap {
    let (files, cut) = mapped_files(root, scope, skipped, cancel);
    let index = index(
        (root.to_path_buf(), scope.to_owned()),
        &files,
        SETTLE,
        cancel,
    );
    let mut map = RepoMap {
        truncated: cut,
        ..RepoMap::default()
    };
    let cap = if files.len() <= NARROW_FILES {
        MAX_NARROW_SYMBOLS
    } else {
        MAX_FILE_SYMBOLS
    };
    let mut misses = 0;
    for ((path, rel, grammar), indexed) in ranked(&files, &index) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let symbols = indexed.symbols.get_or_init(|| declarations(path, *grammar));
        if symbols.is_empty() {
            continue;
        }
        if map.files >= max_files {
            map.truncated = true;
            break;
        }
        let entry = entry(rel, symbols, cap);
        if map.text.len() + entry.len() > max_bytes {
            map.truncated = true;
            misses += 1;
            if misses > MAX_MAP_MISSES {
                break;
            }
            continue;
        }
        map.text.push_str(&entry);
        map.files += 1;
    }
    map
}

#[cfg(test)]
mod tests {
    use lumen_common::testutil::TestDir;

    use super::*;

    #[test]
    fn declared_names_come_from_the_first_words_of_a_line() {
        for (line, name) in [
            ("pub(crate) const fn wide() {}", Some("wide")),
            ("export default async function load() {}", Some("load")),
            ("func (s *Server) Serve() error {", Some("Serve")),
            ("    def run(self):", Some("run")),
            ("    const local = 1;", None),
            ("mod paths;", None),
            ("let total = count(fn_name);", None),
        ] {
            assert_eq!(declared(line), name, "{line}");
        }
    }

    #[test]
    fn the_map_lists_the_files_other_files_refer_to_first() {
        let root = TestDir::new("symbol-map-rank");
        for (path, text) in [
            ("a.rs", "fn lonely() {}\n"),
            ("b.rs", "fn caller() { shared(); }\n"),
            ("c.rs", "fn other() { shared(); }\n"),
            ("z.rs", "pub fn shared() {}\n"),
        ] {
            std::fs::write(root.join(path), text).unwrap();
        }
        let map = repo_map(&root, "", &[], 1, 4096, &AtomicBool::new(false));
        assert_eq!(map.text, "z.rs\n fn shared 1\n");
        assert!(map.truncated);
    }

    #[test]
    fn a_file_too_long_for_the_room_left_does_not_end_the_map() {
        let root = TestDir::new("symbol-map-fill");
        let long: String = (0..40).map(|i| format!("fn filler_{i}() {{}}\n")).collect();
        std::fs::write(root.join("a.rs"), long).unwrap();
        std::fs::write(root.join("b.rs"), "fn small() {}\n").unwrap();
        let map = repo_map(&root, "", &[], 10, 64, &AtomicBool::new(false));
        assert_eq!(map.text, "b.rs\n fn small 1\n");
        assert!(map.truncated);
    }

    #[test]
    fn a_later_call_rereads_only_the_files_that_changed() {
        let root = TestDir::new("symbol-map-held");
        std::fs::write(root.join("a.rs"), "fn first() {}\n").unwrap();
        std::fs::write(root.join("b.rs"), "fn other() {}\n").unwrap();
        let cancel = AtomicBool::new(false);
        let read = || {
            let (files, _) = mapped_files(&root, "", &[], &cancel);
            index(
                (root.to_path_buf(), String::new()),
                &files,
                Duration::ZERO,
                &cancel,
            )
        };
        let before = read();
        std::fs::write(root.join("b.rs"), "fn renamed() { first(); }\n").unwrap();
        let after = read();
        assert!(Arc::ptr_eq(&before.files["a.rs"], &after.files["a.rs"]));
        assert_eq!(after.files["b.rs"].names, ["renamed"]);
        assert_eq!(after.mentions[&word_hash("first")], 2);
    }

    #[test]
    fn a_long_file_is_cut_short_unless_the_scope_is_narrow() {
        let root = TestDir::new("symbol-map-cap");
        let long: String = (0..20).map(|i| format!("fn item_{i}() {{}}\n")).collect();
        std::fs::write(root.join("a.rs"), long).unwrap();
        let cancel = AtomicBool::new(false);
        let narrow = repo_map(&root, "a.rs", &[], 10, 4096, &cancel);
        assert!(narrow.text.contains("fn item_19 20\n"));
        for name in ["b.rs", "c.rs", "d.rs", "e.rs"] {
            std::fs::write(root.join(name), "fn small() {}\n").unwrap();
        }
        let wide = repo_map(&root, "", &[], 10, 4096, &cancel);
        assert!(wide.text.contains(" … 4 more\n"), "{}", wide.text);
    }
}
