//! Bounded full-text search over external sessions, stored as Lumen's own inverted-index file.
//!
//! No SQLite FTS extension is used: postings map a token to `(doc, hits)` and the JSON file lives
//! under `<data_dir>/agent-index/index.json` with mode 0600. Size is bounded by document count,
//! tokens per document, unique terms and postings per term.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::{ScanLimits, SessionMeta, Source, SourcePrefs};
use crate::scanners::scan;
use crate::transcript::load_transcript;
use lumen_core::fsutil::write_private_with_parents;

/// Index format version; a mismatch rebuilds.
pub(crate) const INDEX_VERSION: u32 = 1;
/// Documents kept in the index.
pub(crate) const MAX_DOCS: usize = 4_000;
/// Tokens indexed per document.
pub const MAX_TOKENS_PER_DOC: usize = 2_500;
/// Unique terms kept across the index.
pub(crate) const MAX_TERMS: usize = 40_000;
/// Posting list length cap per term.
pub(crate) const MAX_POSTINGS_PER_TERM: usize = 1_500;
/// Longest token kept, in characters.
pub const MAX_TOKEN_CHARS: usize = 32;
/// Minimum token length.
pub(crate) const MIN_TOKEN_LEN: usize = 2;

/// One indexed session document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocEntry {
    pub source: Source,
    pub session_id: String,
    pub title: String,
    pub cwd: Option<PathBuf>,
    pub updated: u64,
    /// First assistant/user text excerpt for result rows.
    pub preview: String,
    /// Content fingerprint of (path, size/mtime, updated) to skip re-reading unchanged sessions.
    pub fingerprint: String,
    /// Indexed tokens, kept so the postings rebuild without re-reading transcripts.
    pub tokens: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Posting {
    pub doc: usize,
    pub hits: u32,
}

/// Persisted inverted index.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchIndex {
    pub version: u32,
    pub docs: Vec<DocEntry>,
    pub postings: BTreeMap<String, Vec<Posting>>,
}

/// One search result.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    pub source: Source,
    pub session_id: String,
    pub title: String,
    pub cwd: Option<PathBuf>,
    pub updated: u64,
    pub preview: String,
    pub score: u32,
}

/// Path of the index file for a data directory.
pub fn index_path(data_dir: &Path) -> PathBuf {
    data_dir.join("agent-index").join("index.json")
}

/// Load the index from disk; missing, damaged or wrong-version files yield an empty index.
pub fn load_index(data_dir: &Path) -> SearchIndex {
    let Ok(text) = fs::read_to_string(index_path(data_dir)) else {
        return SearchIndex::default();
    };
    let mut index: SearchIndex = serde_json::from_str(&text).unwrap_or_default();
    if index.version != INDEX_VERSION {
        return SearchIndex::default();
    }
    index.docs.truncate(MAX_DOCS);
    index
}

/// Write the index atomically with mode 0600.
pub fn save_index(data_dir: &Path, index: &SearchIndex) -> std::io::Result<()> {
    let body = serde_json::to_vec(index)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    write_private_with_parents(&index_path(data_dir), &body)
}

/// Build or refresh the index for the opted-in sources.
pub fn build_index(
    home: &Path,
    data_dir: &Path,
    prefs: &SourcePrefs,
    limits: &ScanLimits,
) -> SearchIndex {
    let sessions = scan(home, prefs, limits);
    refresh_index(home, data_dir, &sessions, limits)
}

/// Refresh an index from an existing session list, reusing unchanged documents.
pub fn refresh_index(
    home: &Path,
    data_dir: &Path,
    sessions: &[SessionMeta],
    limits: &ScanLimits,
) -> SearchIndex {
    let _ = home;
    let old = load_index(data_dir);
    let mut old_docs: BTreeMap<String, DocEntry> = old
        .docs
        .into_iter()
        .map(|doc| (doc_key(doc.source, &doc.session_id), doc))
        .collect();
    let mut docs = Vec::new();
    for meta in sessions.iter().take(MAX_DOCS) {
        let key = doc_key(meta.source, &meta.id);
        let fingerprint = fingerprint(meta);
        if let Some(mut reused) = old_docs.remove(&key)
            && reused.fingerprint == fingerprint
        {
            reused.title = meta.title.clone();
            reused.cwd = meta.cwd.clone();
            reused.updated = meta.updated;
            docs.push(reused);
            continue;
        }
        let (text, preview) = match load_transcript(meta, limits) {
            Some(imported) => {
                let preview = imported
                    .messages
                    .iter()
                    .find(|msg| !msg.text.trim().is_empty())
                    .map(|msg| snippet(&msg.text, 240))
                    .unwrap_or_default();
                let mut full = meta.title.clone();
                full.push('\n');
                full.push_str(&crate::transcript::transcript_text(&imported.messages));
                (full, preview)
            }
            None => (meta.title.clone(), String::new()),
        };
        let mut tokens = tokenize(&text);
        tokens.truncate(MAX_TOKENS_PER_DOC);
        docs.push(DocEntry {
            source: meta.source,
            session_id: meta.id.clone(),
            title: meta.title.clone(),
            cwd: meta.cwd.clone(),
            updated: meta.updated,
            preview,
            fingerprint,
            tokens,
        });
    }
    let mut index = SearchIndex {
        version: INDEX_VERSION,
        docs,
        postings: BTreeMap::new(),
    };
    index.rebuild_postings();
    index
}

impl SearchIndex {
    /// Recompute postings from `docs[].tokens` with term and posting bounds.
    fn rebuild_postings(&mut self) {
        let mut postings: BTreeMap<String, Vec<Posting>> = BTreeMap::new();
        for (doc_index, doc) in self.docs.iter().enumerate() {
            let mut counts: BTreeMap<&str, u32> = BTreeMap::new();
            for token in &doc.tokens {
                *counts.entry(token.as_str()).or_insert(0) += 1;
            }
            for (token, hits) in counts {
                if postings.len() >= MAX_TERMS && !postings.contains_key(token) {
                    continue;
                }
                let list = postings.entry(token.to_owned()).or_default();
                if list.len() < MAX_POSTINGS_PER_TERM {
                    list.push(Posting {
                        doc: doc_index,
                        hits,
                    });
                }
            }
        }
        self.postings = postings;
    }

    /// Search sessions: all query tokens must occur. Results are ranked by summed term hits, then
    /// newest first.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        let mut terms = tokenize(query);
        let mut seen = HashSet::new();
        terms.retain(|term| seen.insert(term.clone()));
        if terms.is_empty() || self.docs.is_empty() {
            return Vec::new();
        }
        let mut scores: Option<BTreeMap<usize, u32>> = None;
        for term in &terms {
            let Some(list) = self.postings.get(term) else {
                return Vec::new();
            };
            let term_scores: BTreeMap<usize, u32> = list
                .iter()
                .map(|posting| (posting.doc, posting.hits + 1))
                .collect();
            scores = Some(match scores {
                None => term_scores,
                Some(mut current) => {
                    current.retain(|doc, _| term_scores.contains_key(doc));
                    for (doc, extra) in term_scores {
                        if let Some(score) = current.get_mut(&doc) {
                            *score += extra;
                        }
                    }
                    current
                }
            });
            if scores.as_ref().is_some_and(BTreeMap::is_empty) {
                return Vec::new();
            }
        }
        let mut ranked: Vec<(usize, u32)> = scores.unwrap_or_default().into_iter().collect();
        ranked.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| self.docs[b.0].updated.cmp(&self.docs[a.0].updated))
        });
        ranked
            .into_iter()
            .take(limit.min(200))
            .filter_map(|(index, score)| {
                let doc = self.docs.get(index)?;
                Some(SearchHit {
                    source: doc.source,
                    session_id: doc.session_id.clone(),
                    title: doc.title.clone(),
                    cwd: doc.cwd.clone(),
                    updated: doc.updated,
                    preview: doc.preview.clone(),
                    score,
                })
            })
            .collect()
    }

    /// Number of indexed documents.
    pub fn doc_count(&self) -> usize {
        self.docs.len()
    }
}

fn doc_key(source: Source, id: &str) -> String {
    format!("{}:{id}", source.as_str())
}

fn fingerprint(meta: &SessionMeta) -> String {
    let mut hasher = Sha256::new();
    hasher.update(meta.source.as_str().as_bytes());
    hasher.update(b"|");
    hasher.update(meta.id.as_bytes());
    hasher.update(b"|");
    hasher.update(meta.path.to_string_lossy().as_bytes());
    hasher.update(b"|");
    hasher.update(meta.updated.to_le_bytes());
    hasher.update(b"|");
    hasher.update(meta.message_count.to_le_bytes());
    hasher.update(b"|");
    hasher.update(meta.title.as_bytes());
    let digest = hasher.finalize();
    lumen_common::hash::hex_encode(&digest[..12])
}

/// Lowercase alphanumeric tokens, bounded in length.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            if current.chars().count() < MAX_TOKEN_CHARS {
                current.extend(ch.to_lowercase());
            }
        } else if !current.is_empty() {
            push_token(&mut tokens, &current);
            current.clear();
        }
    }
    if !current.is_empty() {
        push_token(&mut tokens, &current);
    }
    tokens
}

fn push_token(tokens: &mut Vec<String>, token: &str) {
    if token.chars().count() >= MIN_TOKEN_LEN {
        tokens.push(token.to_owned());
    }
}

fn snippet(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (index, ch) in collapsed.chars().enumerate() {
        if index >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}
