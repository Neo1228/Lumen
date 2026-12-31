//! Ranking paths against a Quick Open query: our path tiers, ordered within by `frizbee`.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

use frizbee::{Config, Match, Matcher, SortStrategy};
use lumen_common::text::compose_hangul;

use super::{QuickIndex, parse_location};

/// Shorter queries are too easy to find with a character wrong.
const MIN_TYPO_QUERY: usize = 4;
/// Paths ranked between two looks at the stop flag.
const CHUNK: usize = 4096;

/// Score a candidate path against a fuzzy query.
///
/// Filename matches score higher than parent-path matches. Multi-segment
/// queries (`provider/sr`) match path segments in order. Returns `None` when
/// no match exists.
pub fn fuzzy_score(path: &str, query: &str) -> Option<i32> {
    let query = PreparedQuery::new(query);
    let mut scratch = String::new();
    let mut grades = Grades::default();
    score_prepared(path, &query, &mut scratch, &mut grades, None).or_else(|| {
        if !query.allows_typos() {
            return None;
        }
        grades.typo(file_name(path), &query.text)
    })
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
            .map_or(0, |found| graded(found.score, cap))
    }

    /// The score of a file name that holds `query` with one character wrong or missing.
    fn typo(&mut self, filename: &str, query: &str) -> Option<i32> {
        let matcher = self.typo.get_or_insert_with(|| typo_matcher(query));
        matcher.match_one(filename, 0).map(typo_score)
    }
}

fn graded(score: u16, cap: i32) -> i32 {
    (i32::from(score) / 2).min(cap)
}

fn typo_matcher(query: &str) -> Matcher {
    Matcher::new(query, &batch_config().max_typos(Some(1)))
}

fn typo_score(found: Match) -> i32 {
    30 + (i32::from(found.score) / 4).min(29)
}

/// Results in the order of the haystacks: our own heap orders them.
fn batch_config() -> Config {
    Config::default().sort(SortStrategy::IndexAsc)
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Query normalised once per keystroke (`mem-reuse-collections`, `perf-profile-first` R9).
struct PreparedQuery {
    text: String,
    /// Non-empty `/`-separated segments; only populated for multi-segment queries.
    segments: Vec<String>,
    ascii: bool,
}

impl PreparedQuery {
    fn allows_typos(&self) -> bool {
        !self.text.contains('/') && self.text.chars().count() >= MIN_TYPO_QUERY
    }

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
    // macOS keeps names from some tools as separate jamo; a typed query has whole syllables.
    if let Cow::Owned(composed) = compose_hangul(scratch) {
        *scratch = composed;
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
    whole: Option<u16>,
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
        if !is_subsequence(path_lower, &query.text, query.ascii) {
            return None;
        }
        return Some(score_single(
            path, path_lower, filename, query, grades, whole,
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
    rank_until(index, query, recent, limit, &AtomicBool::new(false)).unwrap_or_default()
}

/// [`rank`] that gives up with `None` soon after `stop` is set.
pub fn rank_until(
    index: &QuickIndex,
    query: &str,
    recent: &[String],
    limit: usize,
    stop: &AtomicBool,
) -> Option<Vec<String>> {
    if limit == 0 {
        return Some(Vec::new());
    }
    let query = PreparedQuery::new(&parse_location(query).query);
    if query.text.is_empty() {
        return Some(recent_first(index, recent, limit));
    }
    let mut ranking = Ranking::new(&query, recent, limit, index);
    for (list, ignored) in [(&index.tracked, false), (&index.ignored, true)] {
        for chunk in list.chunks(CHUNK) {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            ranking.add(chunk, ignored);
        }
    }
    Some(ranking.best())
}

fn recent_first(index: &QuickIndex, recent: &[String], limit: usize) -> Vec<String> {
    let all = || index.tracked.iter().chain(index.ignored.iter());
    let known: HashSet<&str> = all().map(String::as_str).collect();
    let mut seen: HashSet<&str> = HashSet::new();
    recent
        .iter()
        .filter(|entry| known.contains(entry.as_str()))
        .chain(all())
        .filter(|entry| seen.insert(entry.as_str()))
        .take(limit)
        .cloned()
        .collect()
}

/// One query over the index, a chunk at a time.
struct Ranking<'q, 'p> {
    query: &'q PreparedQuery,
    /// `frizbee`'s batch filter and whole-path score.
    matcher: Matcher,
    typos: Option<Matcher>,
    recent: HashMap<&'p str, usize>,
    limit: usize,
    /// Bounded top-k: min-heap of the best `limit` keys (`mem-with-capacity`).
    heap: BinaryHeap<Reverse<RankKey<'p>>>,
    scratch: String,
    grades: Grades,
}

impl<'q, 'p> Ranking<'q, 'p> {
    fn new(
        query: &'q PreparedQuery,
        recent: &'p [String],
        limit: usize,
        index: &QuickIndex,
    ) -> Self {
        // Segments are matched in order by the tiers; the filter only needs their letters.
        let needle = if query.segments.is_empty() {
            query.text.replace('/', "")
        } else {
            query.segments.concat()
        };
        let total = index.tracked.len() + index.ignored.len();
        Self {
            query,
            matcher: Matcher::new(needle.as_str(), &batch_config()),
            typos: query.allows_typos().then(|| typo_matcher(&query.text)),
            recent: recent
                .iter()
                .enumerate()
                .map(|(i, entry)| (entry.as_str(), i))
                .collect(),
            limit,
            heap: BinaryHeap::with_capacity(limit.min(total) + 1),
            scratch: String::new(),
            grades: Grades::default(),
        }
    }

    fn add(&mut self, paths: &'p [String], ignored: bool) {
        // Names of separate jamo, as `lower_path_into` reads them.
        let composed: Vec<Cow<'_, str>> = paths.iter().map(|path| compose_hangul(path)).collect();
        let found = self.matcher.match_list(&composed);
        for hit in &found {
            let Some(path) = paths.get(hit.index as usize) else {
                continue;
            };
            let score = score_prepared(
                path,
                self.query,
                &mut self.scratch,
                &mut self.grades,
                Some(hit.score),
            );
            if let Some(score) = score {
                self.push(path, score, ignored);
            }
        }
        let Some(typos) = self.typos.as_mut() else {
            return;
        };
        let mut matched = found.iter().map(|hit| hit.index as usize).peekable();
        let missed: Vec<usize> = (0..paths.len())
            .filter(|at| matched.next_if_eq(at).is_none())
            .collect();
        let names: Vec<&str> = missed.iter().map(|&at| file_name(&composed[at])).collect();
        for hit in typos.match_list(&names) {
            if let Some(&at) = missed.get(hit.index as usize) {
                self.push(&paths[at], typo_score(hit), ignored);
            }
        }
    }

    fn push(&mut self, path: &'p str, mut score: i32, ignored: bool) {
        if ignored {
            score = score.saturating_sub(120);
        }
        if let Some(pos) = self.recent.get(path) {
            score = score.saturating_add(recency_bonus(*pos));
        }
        let key = RankKey {
            score,
            ignored,
            path,
        };
        if self.heap.len() < self.limit {
            self.heap.push(Reverse(key));
        } else if self.heap.peek().is_some_and(|worst| key > worst.0) {
            self.heap.pop();
            self.heap.push(Reverse(key));
        }
    }

    fn best(self) -> Vec<String> {
        let mut best = self.heap.into_vec();
        best.sort_unstable_by(|a, b| b.0.cmp(&a.0));
        best.into_iter().map(|key| key.0.path.to_string()).collect()
    }
}

fn recency_bonus(position: usize) -> i32 {
    let pos = i32::try_from(position).unwrap_or(i32::MAX);
    (220 - pos.saturating_mul(10)).max(40)
}

fn score_single(
    path: &str,
    path_lower: &str,
    filename: &str,
    prepared: &PreparedQuery,
    grades: &mut Grades,
    whole: Option<u16>,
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
        // The name as written, so that `frizbee` sees its word boundaries.
        return 160 + grades.exact(file_name(path), query, 59);
    }
    // Caller verified the whole path is a subsequence of the query.
    90 + whole.map_or_else(|| grades.exact(path, query, 69), |score| graded(score, 69))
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
    compose_hangul(query)
        .replace('\\', "/")
        .trim()
        .trim_start_matches("./")
        .to_ascii_lowercase()
}
