//! Session search: the query matcher and what it keeps between keystrokes.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use lumen_common::text::compose_hangul;

use crate::model::{Msg, Session};
use crate::view_jobs::LoadCache;

/// A search query, lowercased, that finds itself in text the way
/// `text.to_lowercase().contains(query)` would, without allocating in the common cases.
/// A query with non-ASCII characters also matches text that spells its Hangul in jamo.
#[derive(Clone, Debug)]
pub(crate) struct Needle {
    lower: String,
    /// Every cased letter is ASCII, so the text can be compared as it is (Hangul included).
    in_place: bool,
    /// It has ASCII letters, so the comparison must ignore case.
    folds: bool,
}

impl Needle {
    pub(crate) fn new(query: &str) -> Self {
        let lower = compose_hangul(&query.trim().to_lowercase()).into_owned();
        // U+0307 is the one uncased character lowercasing can produce (from U+0130).
        let in_place = lower
            .chars()
            .all(|c| c.is_ascii() || !(c.is_lowercase() || c.is_uppercase() || c == '\u{307}'));
        let folds = lower.bytes().any(|b| b.is_ascii_alphabetic());
        Self {
            lower,
            in_place,
            folds,
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.lower
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.lower.is_empty()
    }

    pub(crate) fn matches(&self, text: &str) -> bool {
        let text = if self.lower.is_ascii() {
            Cow::Borrowed(text)
        } else {
            compose_hangul(text)
        };
        let text = text.as_ref();
        if !self.in_place {
            return text.to_lowercase().contains(&self.lower);
        }
        if !self.folds {
            return text.contains(&self.lower);
        }
        // U+0130 and U+212A are the non-ASCII letters that lowercase to ASCII ones.
        if self.lower.contains(['i', 'k'])
            && !text.is_ascii()
            && text.contains(['\u{130}', '\u{212a}'])
        {
            return text.to_lowercase().contains(&self.lower);
        }
        contains_ignoring_ascii_case(text, &self.lower)
    }

    pub(crate) fn matches_any(&self, messages: &[Msg]) -> bool {
        messages.iter().any(|msg| self.matches(&msg.text))
    }
}

/// ASCII letters from the rarest to the commonest in prose and code.
const RARE_FIRST: &[u8] = b"zqxjkvbpygwfmculdrhsnioate ";

/// `needle` is lowercase and has an ASCII letter. Jumps between the places its rarest ASCII byte
/// occurs with the standard library's byte search, which stays fast in unoptimized builds.
fn contains_ignoring_ascii_case(text: &str, needle: &str) -> bool {
    let needle = needle.as_bytes();
    let Some((at, anchor)) = needle
        .iter()
        .enumerate()
        .filter(|(_, byte)| byte.is_ascii())
        .min_by_key(|(_, byte)| {
            RARE_FIRST
                .iter()
                .position(|rare| rare == *byte)
                .unwrap_or(RARE_FIRST.len() / 2)
        })
    else {
        return false;
    };
    let next = |from: usize, byte: u8| {
        text.get(from..)
            .and_then(|rest| rest.find(char::from(byte)))
            .map(|found| from + found)
    };
    let here = |hit: usize| {
        hit.checked_sub(at)
            .and_then(|start| text.as_bytes().get(start..start + needle.len()))
            .is_some_and(|window| window.eq_ignore_ascii_case(needle))
    };
    [*anchor, anchor.to_ascii_uppercase()]
        .into_iter()
        .take(if anchor.is_ascii_lowercase() { 2 } else { 1 })
        .any(|byte| std::iter::successors(next(0, byte), |hit| next(hit + 1, byte)).any(here))
}

/// The cold sessions (ids) whose transcript files hold a query.
pub(crate) type ColdHits = Option<Arc<HashSet<String>>>;

/// A query and the spill files (session id, path, length) it is looked up in.
pub(crate) type ScanKey = (String, Vec<(String, PathBuf, usize)>);

/// What session search keeps between keystrokes.
pub(crate) struct SearchIndex {
    /// Lowercased transcripts by session id, with the shape they were made from. Only queries
    /// with non-ASCII cased letters need them.
    lowered: HashMap<String, (u64, String)>,
    /// Answers from the worker that reads cold transcripts.
    pub(crate) scans: LoadCache<ScanKey, ColdHits>,
    /// The newest scan started; the next one waits for it, so keystrokes do not pile up workers.
    pub(crate) scanning: Option<ScanKey>,
}

impl Default for SearchIndex {
    fn default() -> Self {
        Self {
            lowered: HashMap::new(),
            scans: LoadCache::new(4),
            scanning: None,
        }
    }
}

impl SearchIndex {
    /// Whether a message of `session` that is in memory holds `needle`.
    pub(crate) fn contains(&mut self, session: &Session, needle: &Needle) -> bool {
        if needle.in_place {
            return needle.matches_any(&session.messages);
        }
        let shape = lumen_core::session::sessions_shape(std::slice::from_ref(session));
        let entry = self.lowered.entry(session.id.clone()).or_default();
        if entry.0 != shape {
            let mut joined = String::new();
            for msg in &session.messages {
                joined.push_str(&compose_hangul(&msg.text).to_lowercase());
                // Typed queries hold no NUL, so no match spans two messages.
                joined.push('\0');
            }
            *entry = (shape, joined);
        }
        entry.1.contains(needle.as_str())
    }

    /// Drop the lowercased copies once a search is over.
    pub(crate) fn release(&mut self) {
        self.lowered = HashMap::new();
    }
}
