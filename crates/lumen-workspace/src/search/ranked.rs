//! Files ordered by how well they answer a few words: BM25 over each file's path, declared
//! names and text. No index is kept; every call reads the tree once.

use std::collections::BinaryHeap;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use super::walker::{read_text, walk};

/// What a word counts for in the path, in a declared name and in the text.
const PATH_WEIGHT: f64 = 3.0;
const NAME_WEIGHT: f64 = 2.0;
const TEXT_WEIGHT: f64 = 1.0;
/// The usual BM25 saturation and length correction.
const K1: f64 = 1.2;
const B: f64 = 0.75;
/// Most words of one query that count.
const MAX_TERMS: usize = 32;
/// Characters kept of the line shown for a file: a minified file is one line.
const MAX_LINE: usize = 300;
/// Words that say nothing about which file is meant.
const STOP: [&str; 25] = [
    "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "in", "into", "is", "it",
    "its", "of", "on", "or", "that", "the", "this", "to", "with", "when", "what",
];
/// The words after which a declared name follows.
const DECLARES: [&str; 12] = [
    "fn",
    "struct",
    "enum",
    "trait",
    "mod",
    "const",
    "static",
    "type",
    "class",
    "def",
    "function",
    "macro_rules",
];

/// One file of a ranked answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankedFile {
    /// Relative to the searched folder, `/` separated.
    pub path: String,
    /// The 1-based line holding the most of the query's words, when the text holds any.
    pub line: Option<(usize, String)>,
}

/// Call `found` with every word of `text`, and with the parts of a `camelCase` one.
fn words(text: &str, found: &mut dyn FnMut(&str)) {
    for word in text.split(|c: char| !c.is_alphanumeric()) {
        let mut start = 0;
        let mut before: Option<char> = None;
        let mut chars = word.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            let boundary = before.is_some_and(|before| {
                c.is_uppercase()
                    && (!before.is_uppercase()
                        || chars.peek().is_some_and(|(_, next)| next.is_lowercase()))
            });
            if boundary {
                found(&word[start..at]);
                start = at;
            }
            before = Some(c);
        }
        if start > 0 {
            found(&word[start..]);
        }
        if word.len() > 1 {
            found(word);
        }
    }
}

/// The query word that `word` stands for. Korean joins particles to a word, and Chinese and
/// Japanese write none apart, so a term outside ASCII also counts inside a longer word.
fn term_of(terms: &[String], word: &str) -> Option<usize> {
    if word.is_ascii() {
        return terms
            .iter()
            .position(|term| term.eq_ignore_ascii_case(word));
    }
    let word = word.to_lowercase();
    terms
        .iter()
        .position(|term| *term == word || (!term.is_ascii() && word.contains(term.as_str())))
}

fn query_terms(query: &str) -> Vec<String> {
    let mut terms = Vec::new();
    words(query, &mut |word| {
        let word = word.to_lowercase();
        if word.len() > 1 && !STOP.contains(&word.as_str()) && !terms.contains(&word) {
            terms.push(word);
        }
    });
    terms.truncate(MAX_TERMS);
    terms
}

/// The name a line declares, if it declares one.
fn declared(line: &str) -> Option<&str> {
    let mut parts = line
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|part| !part.is_empty());
    parts.find(|part| DECLARES.contains(part))?;
    parts.next()
}

struct Seen {
    file: RankedFile,
    weighted: Vec<f64>,
    length: usize,
}

/// The at most `limit` files under `root` that best match `query`, best first. Ignored files,
/// symlinks, secret paths, binary and oversized files are left out. Empty when `cancel` is set.
#[must_use]
pub fn rank_files(root: &Path, query: &str, limit: usize, cancel: &AtomicBool) -> Vec<RankedFile> {
    let terms = query_terms(query);
    if terms.is_empty() {
        return Vec::new();
    }
    let mut matched: Vec<Seen> = Vec::new();
    let mut holding = vec![0_usize; terms.len()];
    let (mut files, mut total) = (0_usize, 0_usize);
    walk(root, "", cancel, &mut |path, relative| {
        let Some(text) = read_text(path) else {
            return ControlFlow::Continue(());
        };
        let mut weighted = vec![0.0; terms.len()];
        words(relative, &mut |word| {
            if let Some(term) = term_of(&terms, word) {
                weighted[term] += PATH_WEIGHT;
            }
        });
        let mut length = 0;
        let mut best: Option<(u32, usize, &str)> = None;
        for (number, line) in text.lines().enumerate() {
            let mut here = 0_u32;
            words(line, &mut |word| {
                length += 1;
                if let Some(term) = term_of(&terms, word) {
                    weighted[term] += TEXT_WEIGHT;
                    here |= 1 << term;
                }
            });
            if here != 0 && best.is_none_or(|(most, ..)| here.count_ones() > most) {
                best = Some((here.count_ones(), number + 1, line));
            }
            if let Some(name) = declared(line) {
                words(name, &mut |word| {
                    if let Some(term) = term_of(&terms, word) {
                        weighted[term] += NAME_WEIGHT;
                    }
                });
            }
        }
        files += 1;
        total += length;
        if weighted.iter().any(|count| *count > 0.0) {
            for (term, count) in weighted.iter().enumerate() {
                holding[term] += usize::from(*count > 0.0);
            }
            matched.push(Seen {
                file: RankedFile {
                    path: relative.to_owned(),
                    line: best.map(|(_, number, line)| {
                        (number, line.trim().chars().take(MAX_LINE).collect())
                    }),
                },
                weighted,
                length,
            });
        }
        ControlFlow::Continue(())
    });
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Vec::new();
    }
    let average = (total as f64 / files.max(1) as f64).max(1.0);
    let rarity: Vec<f64> = holding
        .iter()
        .map(|&held| (1.0 + (files - held) as f64 / (held as f64 + 0.5)).ln())
        .collect();
    // Scores are positive, so their bits order as the numbers do; ties go to the first path.
    let mut order: BinaryHeap<(u64, std::cmp::Reverse<usize>)> = matched
        .iter()
        .enumerate()
        .map(|(index, seen)| {
            let norm = K1 * (1.0 - B + B * seen.length as f64 / average);
            let score: f64 = seen
                .weighted
                .iter()
                .zip(&rarity)
                .map(|(count, idf)| idf * count * (K1 + 1.0) / (count + norm))
                .sum();
            (score.to_bits(), std::cmp::Reverse(index))
        })
        .collect();
    let mut slots: Vec<Option<RankedFile>> =
        matched.into_iter().map(|seen| Some(seen.file)).collect();
    std::iter::from_fn(|| order.pop())
        .take(limit)
        .filter_map(|(_, std::cmp::Reverse(index))| slots[index].take())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_named_and_declaring_the_words_comes_before_one_that_mentions_them() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-ranked", "order");
        let write = |name: &str, text: &str| {
            std::fs::write(dir.join(name), text).expect("write");
        };
        write("notes.md", "the rate of a limit\n");
        write("rateLimit.rs", "// x\npub struct RateLimit;\n");
        write("other.rs", "fn nothing() {}\n");
        let found = rank_files(&dir, "the rate limit", 5, &AtomicBool::new(false));
        let paths: Vec<&str> = found.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["rateLimit.rs", "notes.md"]);
        assert_eq!(found[0].line, Some((2, "pub struct RateLimit;".to_owned())));
    }

    #[test]
    fn korean_words_match_with_particles_and_a_long_line_is_cut() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-ranked", "korean");
        let long = format!("빌드가 {}", "x".repeat(10_000));
        std::fs::write(dir.join("a.md"), long).expect("write");
        std::fs::write(dir.join("b.md"), "배포\n").expect("write");
        let found = rank_files(&dir, "빌드", 5, &AtomicBool::new(false));
        assert_eq!(found.len(), 1);
        let (_, line) = found[0].line.as_ref().expect("line");
        assert_eq!(line.chars().count(), MAX_LINE);
    }
}
