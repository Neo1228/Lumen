//! Bounded full-text search over external sessions, kept in Lumen's own SQLite file
//! `<data_dir>/agent-index/index.db` (mode 0600).
//!
//! Text is looked up as substrings, so a word is found with a Korean particle attached and inside
//! unspaced Chinese or Japanese. The FTS5 trigram table without positions (`detail=none`) stays
//! near the size of the text; `LIKE` uses it for terms of three characters and more and reads
//! the text for shorter ones.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, params, params_from_iter};
use sha2::{Digest, Sha256};

use crate::model::{ScanLimits, SessionMeta, Source, SourcePrefs};
use crate::scanners::scan;
use crate::transcript::load_transcript;
use lumen_common::text::compose_hangul;
use lumen_core::fsutil::write_private_with_parents;

/// Index format version (`user_version`); a mismatch rebuilds.
const INDEX_VERSION: i64 = 2;
/// Sessions kept in the index.
const MAX_DOCS: usize = 4_000;
/// Text indexed of one session: its beginning and its end when it is longer.
pub const MAX_DOC_BYTES: usize = 256 * 1024;
/// Text indexed in full over all sessions, in the order given (newest first).
const MAX_TOTAL_BYTES: usize = 32 * 1024 * 1024;
/// Text kept of each session past [`MAX_TOTAL_BYTES`].
const SMALL_DOC_BYTES: usize = 4 * 1024;
/// Terms of one query that are looked up.
const MAX_TERMS: usize = 16;
/// Another window may be writing.
const BUSY_TIMEOUT: Duration = Duration::from_secs(2);

/// Handle on the index file; the text itself stays on disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchIndex {
    path: Option<PathBuf>,
}

/// One search result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub source: Source,
    pub session_id: String,
    pub title: String,
    pub cwd: Option<PathBuf>,
    pub updated: u64,
    /// First message excerpt for result rows.
    pub preview: String,
}

/// Path of the index file for a data directory.
pub fn index_path(data_dir: &Path) -> PathBuf {
    data_dir.join("agent-index").join("index.db")
}

/// The index on disk; missing, damaged or wrong-version files yield an empty index.
pub fn load_index(data_dir: &Path) -> SearchIndex {
    let path = index_path(data_dir);
    let usable = open_read(&path).and_then(|db| version(&db)).ok() == Some(INDEX_VERSION);
    SearchIndex {
        path: usable.then_some(path),
    }
}

/// Build or refresh the index for the opted-in sources.
pub fn build_index(
    home: &Path,
    data_dir: &Path,
    prefs: &SourcePrefs,
    limits: &ScanLimits,
) -> SearchIndex {
    refresh_index(data_dir, &scan(home, prefs, limits), limits)
}

/// Bring the index in line with `sessions`: unchanged ones are kept, missing ones are erased.
pub fn refresh_index(
    data_dir: &Path,
    sessions: &[SessionMeta],
    limits: &ScanLimits,
) -> SearchIndex {
    let path = index_path(data_dir);
    // The index of earlier versions.
    let _ = fs::remove_file(path.with_extension("json"));
    let write = || open_write(&path).and_then(|mut db| update(&mut db, sessions, limits));
    let done = write().or_else(|err| {
        if busy(&err) {
            // Another window is refreshing the same sessions.
            return Ok(());
        }
        // A damaged file is a cache: start over.
        let _ = fs::remove_file(&path);
        write()
    });
    if done.is_err() {
        return SearchIndex::default();
    }
    load_index(data_dir)
}

fn busy(err: &rusqlite::Error) -> bool {
    matches!(
        err.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

fn version(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("PRAGMA user_version", [], |row| row.get(0))
}

fn open_read(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(BUSY_TIMEOUT)?;
    Ok(db)
}

fn open_write(path: &Path) -> rusqlite::Result<Connection> {
    if !path.exists() {
        // SQLite takes an empty file as a new database and keeps its mode for the journal too.
        write_private_with_parents(path, b"")
            .map_err(|_| rusqlite::Error::InvalidPath(path.to_owned()))?;
    }
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(BUSY_TIMEOUT)?;
    // Text of a source that was switched off must not linger in free pages.
    db.pragma_update(None, "secure_delete", true)?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if version(&tx)? != INDEX_VERSION {
        tx.execute_batch(
            "DROP TABLE IF EXISTS body;
             DROP TABLE IF EXISTS docs;
             CREATE TABLE docs (
                 id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, source TEXT NOT NULL,
                 session_id TEXT NOT NULL, title TEXT NOT NULL, title_text TEXT NOT NULL,
                 cwd TEXT, updated INTEGER NOT NULL, preview TEXT NOT NULL,
                 fingerprint TEXT NOT NULL, bytes INTEGER NOT NULL);
             CREATE VIRTUAL TABLE body USING fts5(text, tokenize = 'trigram', detail = none);
             INSERT INTO body(body, rank) VALUES ('secure-delete', 1);",
        )?;
        tx.pragma_update(None, "user_version", INDEX_VERSION)?;
    }
    tx.commit()?;
    Ok(db)
}

fn update(
    db: &mut Connection,
    sessions: &[SessionMeta],
    limits: &ScanLimits,
) -> rusqlite::Result<()> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let mut old: HashMap<String, (i64, String, usize)> = tx
        .prepare("SELECT key, id, fingerprint, bytes FROM docs")?
        .query_map([], |row| {
            let bytes: u32 = row.get(3)?;
            Ok((row.get(0)?, (row.get(1)?, row.get(2)?, bytes as usize)))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut total = 0;
    for meta in sessions.iter().take(MAX_DOCS) {
        let key = format!("{}:{}", meta.source.as_str(), meta.id);
        let fingerprint = fingerprint(meta);
        let room = if total < MAX_TOTAL_BYTES {
            MAX_DOC_BYTES
        } else {
            SMALL_DOC_BYTES
        };
        if let Some((id, known, bytes)) = old.remove(&key) {
            if known == fingerprint && bytes <= room {
                total += bytes;
                continue;
            }
            erase(&tx, id)?;
        }
        total += insert(&tx, &key, &fingerprint, meta, room, limits)?;
    }
    for (id, _, _) in old.into_values() {
        erase(&tx, id)?;
    }
    tx.commit()
}

fn erase(db: &Connection, id: i64) -> rusqlite::Result<()> {
    db.execute("DELETE FROM body WHERE rowid = ?1", [id])?;
    db.execute("DELETE FROM docs WHERE id = ?1", [id])?;
    Ok(())
}

/// Index one session with at most `room` bytes of its text; the bytes it took.
fn insert(
    db: &Connection,
    key: &str,
    fingerprint: &str,
    meta: &SessionMeta,
    room: usize,
    limits: &ScanLimits,
) -> rusqlite::Result<usize> {
    let (text, preview) = match load_transcript(meta, limits) {
        Some(imported) => (
            crate::transcript::transcript_text(&imported.messages),
            imported
                .messages
                .iter()
                .find(|msg| !msg.text.trim().is_empty())
                .map(|msg| snippet(&msg.text, 240))
                .unwrap_or_default(),
        ),
        None => Default::default(),
    };
    let title_text = folded(&meta.title);
    let body = format!("{title_text}\n{}", folded(ends(&text, room).as_str()));
    // Folding may grow the text a little; the cut decides what counts as fitting.
    let bytes = body.len().min(room);
    db.execute(
        "INSERT INTO docs (key, source, session_id, title, title_text, cwd, updated, preview,
             fingerprint, bytes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            key,
            meta.source.as_str(),
            meta.id,
            meta.title,
            title_text,
            meta.cwd.as_ref().map(|cwd| cwd.to_string_lossy()),
            i64::try_from(meta.updated).unwrap_or(i64::MAX),
            preview,
            fingerprint,
            u32::try_from(bytes).unwrap_or(u32::MAX),
        ],
    )?;
    db.execute(
        "INSERT INTO body (rowid, text) VALUES (?1, ?2)",
        params![db.last_insert_rowid(), body],
    )?;
    Ok(bytes)
}

/// `text`, or its first and last halves of `room` bytes when it is longer.
fn ends(text: &str, room: usize) -> String {
    if text.len() <= room {
        return text.to_owned();
    }
    let head = text.floor_char_boundary(room / 2);
    let tail = text.ceil_char_boundary(text.len() - room / 2);
    format!("{}\n{}", &text[..head], &text[tail..])
}

/// The form text and queries are compared in.
fn folded(text: &str) -> String {
    compose_hangul(text).to_lowercase()
}

impl SearchIndex {
    /// Sessions that hold every word of `query`, as part of a word too: those with all of them
    /// in the title first, then the newest.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        let terms = terms(query);
        let Some(path) = self.path.as_ref().filter(|_| !terms.is_empty()) else {
            return Vec::new();
        };
        open_read(path)
            .and_then(|db| find(&db, &terms, limit.min(200)))
            .unwrap_or_default()
    }

    /// Number of indexed sessions.
    pub fn doc_count(&self) -> usize {
        self.path
            .as_ref()
            .and_then(|path| {
                let db = open_read(path).ok()?;
                let count: u32 = db
                    .query_row("SELECT count(*) FROM docs", [], |row| row.get(0))
                    .ok()?;
                Some(count as usize)
            })
            .unwrap_or(0)
    }
}

fn find(db: &Connection, terms: &[String], limit: usize) -> rusqlite::Result<Vec<SearchHit>> {
    let all = |column: &str| {
        let each: Vec<String> = (1..=terms.len())
            .map(|n| format!("{column} LIKE ?{n}"))
            .collect();
        each.join(" AND ")
    };
    let sql = format!(
        "SELECT d.source, d.session_id, d.title, d.cwd, d.updated, d.preview
         FROM body JOIN docs d ON d.id = body.rowid
         WHERE {}
         ORDER BY ({}) DESC, d.updated DESC, d.id
         LIMIT {limit}",
        all("body.text"),
        all("d.title_text"),
    );
    // Terms are letters and digits only: nothing for LIKE to read as a pattern.
    let patterns = terms.iter().map(|term| format!("%{term}%"));
    db.prepare(&sql)?
        .query_map(params_from_iter(patterns), |row| {
            let source: String = row.get(0)?;
            let cwd: Option<String> = row.get(3)?;
            let updated: i64 = row.get(4)?;
            let Some(source) = Source::parse(&source) else {
                return Ok(None);
            };
            Ok(Some(SearchHit {
                source,
                session_id: row.get(1)?,
                title: row.get(2)?,
                cwd: cwd.map(PathBuf::from),
                updated: u64::try_from(updated).unwrap_or(0),
                preview: row.get(5)?,
            }))
        })?
        .filter_map(Result::transpose)
        .collect()
}

/// The words of a query: runs of letters and digits. A lone ASCII character finds everything and
/// is left out; a lone Chinese character is a word.
fn terms(query: &str) -> Vec<String> {
    let query = folded(query);
    let mut terms: Vec<String> = Vec::new();
    for word in query.split(|ch: char| !ch.is_alphanumeric()) {
        if word.len() >= 2 && !terms.iter().any(|known| known == word) {
            terms.push(word.to_owned());
        }
    }
    terms.truncate(MAX_TERMS);
    terms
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

fn snippet(text: &str, max_chars: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    lumen_common::text::ellipsize_chars(&flat, max_chars)
}
