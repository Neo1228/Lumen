//! Ranking paths against a Quick Open query: our path tiers, ordered within by `frizbee`.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

use frizbee::{Config, Matcher};

use super::{QuickIndex, parse_location};

/// Shorter queries are too easy to find with a character wrong.
const MIN_TYPO_QUERY: usize = 4;

/// Score a candidate path against a fuzzy query.
///
/// Filename matches score higher than parent-path matches. Multi-segment
/// queries (`provider/sr`) match path segments in order. Returns `None` when
/// no match exists.
pub fn fuzzy_score(path: &str, query: &str) -> Option<i32> {
    let query = PreparedQuery::new(query);
    let mut scratch = String::new();
    score_prepared(path, &query, &mut scratch, &mut Grades::default())
}

/// The `frizbee` matchers of one query, built when a path first needs one. They order the paths
/// that share a tier of ours.
#[derive(Default)]
struct Grades {
    exact: Option<Matcher>,
    typo: Option<Matcher>,
}

impl Grades {
    /// How well `query` sits in `haystack`, at most `cap`.
    fn exact(&mut self, haystack: &str, query: &str, cap: i32) -> i32 {
        let matcher = self
            .exact
            .get_or_insert_with(|| Matcher::new(query, &Config::default()));
        matcher
            .match_one(haystack, 0)
            .map_or(0, |found| (i32::from(found.score) / 2).min(cap))
    }

    /// The score of a file name that holds `query` with one character wrong or missing.
    fn typo(&mut self, filename: &str, query: &str) -> Option<i32> {
        if query.chars().count() < MIN_TYPO_QUERY {
            return None;
        }
        let matcher = self
            .typo
            .get_or_insert_with(|| Matcher::new(query, &Config::default().max_typos(Some(1))));
        let found = matcher.match_one(filename, 0)?;
        Some(30 + (i32::from(found.score) / 4).min(29))
    }
}

/// Query normalised once per keystroke (`mem-reuse-collections`, `perf-profile-first` R9).
struct PreparedQuery {
    text: String,
    /// Non-empty `/`-separated segments; only populated for multi-segment queries.
    segments: Vec<String>,
    ascii: bool,
}

impl PreparedQuery {
    fn new(raw: &str) -> Self {
        let text = normalize_query(raw);
        let segments = if text.contains('/') {
            text.split('/')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        } else {
            Vec::new()
        };
        let ascii = text.is_ascii();
        Self {
            text,
            segments,
            ascii,
        }
    }
}

/// Fill `scratch` with the normalised lowercase form of `path`: `\` -> `/`,
/// leading `./` and `/` stripped. Returns the start offset of the result.
fn lower_path_into(path: &str, scratch: &mut String) -> usize {
    scratch.clear();
    scratch.push_str(path);
    if scratch.contains('\\') {
        *scratch = scratch.replace('\\', "/");
    }
    scratch.make_ascii_lowercase();
    let mut start = 0;
    while scratch[start..].starts_with("./") {
        start += 2;
    }
    while scratch[start..].starts_with('/') {
        start += 1;
    }
    start
}

fn segments_of(path: &str) -> impl DoubleEndedIterator<Item = &str> {
    path.split('/').filter(|s| !s.is_empty())
}

fn score_prepared(
    path: &str,
    query: &PreparedQuery,
    scratch: &mut String,
    grades: &mut Grades,
) -> Option<i32> {
    if query.text.is_empty() {
        return Some(0);
    }
    let start = lower_path_into(path, scratch);
    let path_lower = &scratch[start..];
    let filename = segments_of(path_lower).next_back()?;

    if query.segments.is_empty() && !query.text.contains('/') {
        // Every single-segment branch implies the query is a subsequence of
        // the whole path: reject misses in one pass.
        // The name as written, so that `frizbee` sees its word boundaries.
        let written = path.rsplit(['/', '\\']).next().unwrap_or(path);
        if !is_subsequence(path_lower, &query.text, query.ascii) {
            return grades.typo(written, &query.text);
        }
        return Some(score_single(
            path, written, path_lower, filename, query, grades,
        ));
    }

    if query.segments.is_empty() {
        return Some(0);
    }
    let total = segments_of(path_lower).count();
    let last_path_segment = total.saturating_sub(1);
    let mut score = 0_i32;
    let mut remaining = segments_of(path_lower).enumerate();
    for (qi, qseg) in query.segments.iter().enumerate() {
        let is_last = qi + 1 == query.segments.len();
        let found = remaining
            .by_ref()
            .find_map(|(pi, pseg)| score_segment(pseg, qseg, query.ascii).map(|s| (pi, s)));
        let (pi, s) = found?;
        score = score.saturating_add(s);
        if pi == last_path_segment {
            score = score.saturating_add(120);
        }
        if is_last && pi == last_path_segment {
            score = score.saturating_add(180);
        }
    }
    Some(score)
}

/// Heap key: greater is better (score, tracked before ignored, then path order).
#[derive(PartialEq, Eq)]
struct RankKey<'a> {
    score: i32,
    ignored: bool,
    path: &'a str,
}

impl Ord for RankKey<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.score
            .cmp(&other.score)
            .then_with(|| other.ignored.cmp(&self.ignored))
            .then_with(|| other.path.cmp(self.path))
    }
}

impl PartialOrd for RankKey<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Rank paths for `query`, returning at most `limit` paths.
///
/// An empty query lists recent entries that still exist in the index first,
/// then tracked paths in stable order, then ignored paths. Non-empty queries
/// use case-insensitive fuzzy matching with a recency bonus and a penalty for
/// ignored paths.
pub fn rank(index: &QuickIndex, query: &str, recent: &[String], limit: usize) -> Vec<String> {
    if limit == 0 {
        return Vec::new();
    }
    let query = PreparedQuery::new(&parse_location(query).query);
    if query.text.is_empty() {
        let known: HashSet<&str> = index
            .tracked
            .iter()
            .chain(index.ignored.iter())
            .map(String::as_str)
            .collect();
        let mut out = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for entry in recent {
            if out.len() >= limit {
                break;
            }
            if known.contains(entry.as_str()) && seen.insert(entry.as_str()) {
                out.push(entry.clone());
            }
        }
        for entry in index.tracked.iter().chain(index.ignored.iter()) {
            if out.len() >= limit {
                break;
            }
            if seen.insert(entry.as_str()) {
                out.push(entry.clone());
            }
        }
        return out;
    }

    let recent_pos: std::collections::HashMap<&str, usize> = recent
        .iter()
        .enumerate()
        .map(|(i, entry)| (entry.as_str(), i))
        .collect();

    // Bounded top-k: min-heap of the best `limit` keys (`mem-with-capacity`).
    let mut heap: BinaryHeap<Reverse<RankKey<'_>>> =
        BinaryHeap::with_capacity(limit.min(index.tracked.len() + index.ignored.len()) + 1);
    let mut scratch = String::new();
    let mut grades = Grades::default();
    for (list, ignored) in [(&index.tracked, false), (&index.ignored, true)] {
        for path in list {
            let Some(mut score) = score_prepared(path, &query, &mut scratch, &mut grades) else {
                continue;
            };
            if ignored {
                score = score.saturating_sub(120);
            }
            if let Some(pos) = recent_pos.get(path.as_str()) {
                score = score.saturating_add(recency_bonus(*pos));
            }
            let key = RankKey {
                score,
                ignored,
                path: path.as_str(),
            };
            if heap.len() < limit {
                heap.push(Reverse(key));
            } else if heap.peek().is_some_and(|worst| key > worst.0) {
                heap.pop();
                heap.push(Reverse(key));
            }
        }
    }
    let mut best = heap.into_vec();
    best.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    best.into_iter().map(|key| key.0.path.to_string()).collect()
}

fn recency_bonus(position: usize) -> i32 {
    let pos = i32::try_from(position).unwrap_or(i32::MAX);
    (220 - pos.saturating_mul(10)).max(40)
}

fn score_single(
    path: &str,
    written: &str,
    path_lower: &str,
    filename: &str,
    prepared: &PreparedQuery,
    grades: &mut Grades,
) -> i32 {
    let (query, ascii) = (prepared.text.as_str(), prepared.ascii);
    let length_penalty = i32::try_from(filename.chars().count()).unwrap_or(0) / 8;
    let clean_filename = filename.trim_start_matches('.');

    if clean_filename == query {
        return 1000 - length_penalty;
    }
    if clean_filename.starts_with(query) {
        return 820 - length_penalty;
    }
    if let Some(pos) = clean_filename.find(query) {
        let pos = i32::try_from(pos).unwrap_or(0);
        return 620 - pos.min(100) - length_penalty;
    }
    let dir_count = segments_of(path_lower).count().saturating_sub(1);
    if segments_of(path_lower)
        .take(dir_count)
        .any(|segment| segment.starts_with(query))
    {
        return 420;
    }
    if segments_of(path_lower).any(|segment| segment.contains(query)) {
        return 320;
    }
    if path_lower.contains(query) {
        return 220;
    }
    if is_subsequence(filename, query, ascii) {
        return 160 + grades.exact(written, query, 59);
    }
    // Caller verified the whole path is a subsequence of the query.
    90 + grades.exact(path, query, 69)
}

fn score_segment(segment: &str, query: &str, ascii: bool) -> Option<i32> {
    if segment == query {
        Some(500)
    } else if segment.starts_with(query) {
        Some(400)
    } else if segment.contains(query) {
        Some(320)
    } else if is_subsequence(segment, query, ascii) {
        Some(140)
    } else {
        None
    }
}

/// `needle` must already be lowercase; `ascii` is `needle.is_ascii()`, which
/// allows an exact byte scan (ASCII bytes never occur inside a multi-byte char).
fn is_subsequence(haystack: &str, needle: &str, ascii: bool) -> bool {
    if ascii {
        let mut want = needle.bytes();
        let mut next = want.next();
        for got in haystack.bytes() {
            match next {
                Some(w) if w == got => next = want.next(),
                Some(_) => {}
                None => break,
            }
        }
        return next.is_none();
    }
    let mut chars = haystack.chars();
    'outer: for want in needle.chars() {
        for got in chars.by_ref() {
            if got == want {
                continue 'outer;
            }
        }
        return false;
    }
    true
}

fn normalize_query(query: &str) -> String {
    query
        .replace('\\', "/")
        .trim()
        .trim_start_matches("./")
        .to_ascii_lowercase()
}
