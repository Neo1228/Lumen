//! `companion-state.json` with several Lumen windows on one data folder, and kept under the size
//! the phone server reads.
//!
//! Each window keeps its own snapshot as a part in `companion-state-live/` and holds a lock
//! beside it while it lives. Under `companion-state.lock` a writer combines its part with those of
//! the other running windows; a part whose lock is free was left by a window that is gone and is
//! removed. A snapshot the phone server would refuse to read is trimmed, never left out.

use std::collections::{BTreeSet, HashSet};
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use lumen_core::fsutil::{FileLock, ensure_private_dir, write_private};
use lumen_core::paths::COMPANION_STATE_FILE;
use lumen_core::textutil::fnv1a64;
use serde_json::{Map, Value, json};

/// The phone server reads at most 2 MiB; the rest is room for what it adds to a card.
const PHONE_STATE_LIMIT: usize = 2 * 1024 * 1024 - 64 * 1024;
/// Largest part of another window read back.
const MAX_PART_BYTES: u64 = 4 * 1024 * 1024;
const LOCK_FILE: &str = "companion-state.lock";
const LIVE_DIR: &str = "companion-state-live";
const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
/// Diff text the cards of a trimmed snapshot carry together; the rest is read in parts.
const DIFF_BUDGET: usize = 512 * 1024;
/// Longest session title in a trimmed snapshot.
const TITLE_BYTES: usize = 120;

static SEQ: AtomicU64 = AtomicU64::new(0);

/// This window's share of the phone snapshot.
#[derive(Debug)]
pub struct CompanionShare {
    data_dir: PathBuf,
    name: String,
    own: Mutex<Own>,
}

#[derive(Debug, Default)]
struct Own {
    /// Held while this window lives.
    alive: Option<FileLock>,
    /// The sessions of the last part, and those that have left it since: another window that
    /// has not read the deletion yet must not put them back.
    listed: HashSet<String>,
    gone: BTreeSet<String>,
}

/// A running window's part, and when it was written.
struct Part {
    name: String,
    written: SystemTime,
    value: Value,
}

impl CompanionShare {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            name: format!(
                "{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ),
            own: Mutex::default(),
        }
    }

    fn part_path(&self, name: &str) -> PathBuf {
        self.data_dir.join(LIVE_DIR).join(format!("{name}.json"))
    }

    fn lock(&self) -> io::Result<FileLock> {
        FileLock::acquire(&self.data_dir.join(LOCK_FILE), LOCK_TIMEOUT)
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))
    }

    /// Changes when another window starts or stops, so this one then writes again.
    pub fn peers_digest(&self) -> u64 {
        let mut names: Vec<String> = self
            .part_names()
            .into_iter()
            .filter(|name| *name != self.name && self.running(name))
            .collect();
        names.sort();
        if names.is_empty() {
            0
        } else {
            fnv1a64(names.join(",").as_bytes())
        }
    }

    fn part_names(&self) -> BTreeSet<String> {
        std::fs::read_dir(self.data_dir.join(LIVE_DIR))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let kind = path.extension()?.to_str()?;
                matches!(kind, "json" | "lock")
                    .then(|| path.file_stem()?.to_str().map(str::to_owned))?
            })
            .collect()
    }

    fn running(&self, name: &str) -> bool {
        File::options()
            .write(true)
            .open(self.part_path(name).with_extension("lock"))
            .is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
    }

    /// The parts of the other running windows, newest first. Those of windows that are gone
    /// are removed. Call under the lock.
    fn peers(&self) -> Vec<Part> {
        let mut peers = Vec::new();
        for name in self.part_names() {
            if name == self.name {
                continue;
            }
            let path = self.part_path(&name);
            if !self.running(&name) {
                let _ = std::fs::remove_file(&path);
                let _ = std::fs::remove_file(path.with_extension("lock"));
                continue;
            }
            let Some(meta) = std::fs::metadata(&path)
                .ok()
                .filter(|meta| meta.len() <= MAX_PART_BYTES)
            else {
                continue;
            };
            // lossy-read: parts other windows publish; rewritten by their owner.
            let value = std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
            if let Some(value) = value {
                let written = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                peers.push(Part {
                    name,
                    written,
                    value,
                });
            }
        }
        peers.sort_by(|a, b| (b.written, &b.name).cmp(&(a.written, &a.name)));
        peers
    }

    /// Store `json`, this window's snapshot, and write what phones see: it together with the
    /// other running windows'.
    ///
    /// # Errors
    /// The folder is busy or cannot be written; the snapshot on disk then stays as it was.
    pub fn publish(&self, json: &str) -> io::Result<()> {
        let mut value: Value = serde_json::from_str(json)?;
        ensure_private_dir(&self.data_dir.join(LIVE_DIR))?;
        let _lock = self.lock()?;
        let mut own = self.own.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.part_path(&self.name);
        if own.alive.is_none() {
            own.alive = FileLock::acquire(&path.with_extension("lock"), LOCK_TIMEOUT);
        }
        let listed: HashSet<String> = sessions(&value)
            .filter_map(|session| session["id"].as_str().map(str::to_owned))
            .collect();
        let left: Vec<String> = own.listed.difference(&listed).cloned().collect();
        own.gone.extend(left);
        own.gone.retain(|id| !listed.contains(id));
        own.listed = listed;
        if own.gone.is_empty() {
            write_private(&path, json)?;
        } else {
            value["gone"] = json!(own.gone);
            write_private(&path, value.to_string())?;
        }
        let peers = self.peers();
        let target = self.data_dir.join(COMPANION_STATE_FILE);
        if peers.is_empty() {
            return write_private(&target, json);
        }
        write_private(&target, combine(value, peers)?)
    }
}

impl Drop for CompanionShare {
    /// A window that closes takes its entries out of the snapshot while others still run. The
    /// last one leaves the snapshot as it was.
    fn drop(&mut self) {
        let own = self.own.get_mut().unwrap_or_else(PoisonError::into_inner);
        if own.alive.is_none() {
            return;
        }
        let gone = std::mem::take(&mut own.gone);
        let Ok(_lock) = self.lock() else {
            return;
        };
        let path = self.part_path(&self.name);
        let _ = std::fs::remove_file(&path);
        let mut peers = self.peers();
        if !peers.is_empty() {
            let mut base = peers.remove(0).value;
            if !gone.is_empty() {
                let mut all: BTreeSet<String> = strings(&base["gone"]).collect();
                all.extend(gone);
                base["gone"] = json!(all);
            }
            if let Ok(text) = combine(base, peers) {
                let _ = write_private(&self.data_dir.join(COMPANION_STATE_FILE), text);
            }
        }
        self.own
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .alive = None;
        let _ = std::fs::remove_file(path.with_extension("lock"));
    }
}

fn sessions(state: &Value) -> impl Iterator<Item = &Value> {
    state["sessions"].as_array().into_iter().flatten()
}

fn strings(list: &Value) -> impl Iterator<Item = String> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_owned))
}

fn updated(session: &Value) -> u64 {
    session["updated"].as_u64().unwrap_or(0)
}

/// `own` with what the other windows show: their sessions, folders, projects and outcomes, and
/// their turn when this one runs none. Waiting requests stay `own`'s: the phone server adds
/// those of the other windows itself.
fn combine(mut own: Value, peers: Vec<Part>) -> io::Result<String> {
    let gone: HashSet<String> = strings(&own["gone"])
        .chain(peers.iter().flat_map(|peer| strings(&peer.value["gone"])))
        .collect();
    let Some(state) = own.as_object_mut() else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    state.remove("gone");
    let mut listed: Vec<Value> = take_list(state, "sessions");
    listed.retain(|session| session["id"].as_str().is_none_or(|id| !gone.contains(id)));
    for peer in &peers {
        for theirs in sessions(&peer.value) {
            let Some(id) = theirs["id"].as_str().filter(|id| !gone.contains(*id)) else {
                continue;
            };
            let mut theirs = theirs.clone();
            match listed.iter_mut().find(|session| session["id"] == id) {
                Some(mine) if updated(&theirs) > updated(mine) => {
                    theirs["active"] = mine["active"].take();
                    *mine = theirs;
                }
                Some(_) => {}
                None => {
                    theirs["active"] = Value::Bool(false);
                    listed.push(theirs);
                }
            }
        }
        for (list, key) in [
            ("workspaces", "path"),
            ("projects", "root"),
            ("results", "request"),
        ] {
            let mut merged = take_list(state, list);
            for theirs in peer.value[list].as_array().into_iter().flatten() {
                if !merged.iter().any(|mine| mine[key] == theirs[key]) {
                    merged.push(theirs.clone());
                }
            }
            state.insert(list.to_owned(), Value::Array(merged));
        }
        if state.get("running_session").is_none_or(Value::is_null) {
            let running = peer.value["running_session"].clone();
            state.insert("running_session".to_owned(), running);
        }
        if peer.value["status"] == "working"
            && state.get("status").is_none_or(|status| status != "working")
        {
            for key in ["status", "detail"] {
                state.insert(key.to_owned(), peer.value[key].clone());
            }
        }
    }
    state.insert("sessions".to_owned(), Value::Array(listed));
    Ok(render(own)?.0)
}

fn take_list(state: &mut Map<String, Value>, key: &str) -> Vec<Value> {
    match state.remove(key) {
        Some(Value::Array(list)) => list,
        _ => Vec::new(),
    }
}

/// How much of a snapshot each pass of [`render`] takes away.
enum Trim {
    /// Keep this much diff text on the cards.
    Diffs(usize),
    /// Cut what a card says to this.
    Words(usize),
    /// Keep this many of the newest sessions.
    Sessions(usize),
    /// Drop projects and old outcomes.
    Lists,
}

const PASSES: [Trim; 9] = [
    Trim::Diffs(DIFF_BUDGET),
    Trim::Diffs(0),
    Trim::Words(8 * 1024),
    Trim::Sessions(1000),
    Trim::Words(2 * 1024),
    Trim::Lists,
    Trim::Words(512),
    Trim::Sessions(100),
    Trim::Words(128),
];

#[derive(Default)]
struct Trimmed {
    diffs: Vec<u64>,
    details: HashSet<u64>,
    sessions: usize,
    approvals: usize,
}

/// `state` as the text the phone server reads, and the requests whose diff it had to leave
/// out. What was taken is counted in `trimmed`; a snapshot that fits is not touched.
///
/// # Errors
/// The value cannot be encoded.
pub fn render(mut state: Value) -> io::Result<(String, Vec<u64>)> {
    let mut text = serde_json::to_string_pretty(&state)?;
    let mut trimmed = Trimmed::default();
    let mut passes = PASSES.iter();
    while text.len() > PHONE_STATE_LIMIT {
        match passes.next() {
            Some(Trim::Diffs(budget)) => trim_diffs(&mut state, *budget, &mut trimmed),
            Some(Trim::Words(max)) => trim_words(&mut state, *max, &mut trimmed),
            Some(Trim::Sessions(keep)) => trim_sessions(&mut state, *keep, &mut trimmed),
            Some(Trim::Lists) => trim_lists(&mut state),
            // Thousands of requests: the first ones, which the computer answers first.
            None => {
                let Some(cards) = state["approvals"]
                    .as_array_mut()
                    .filter(|cards| !cards.is_empty())
                else {
                    break;
                };
                let keep = cards.len() * 3 / 4;
                trimmed.approvals += cards.len() - keep;
                cards.truncate(keep);
            }
        }
        state["trimmed"] = json!({
            "diffs": trimmed.diffs.len(),
            "details": trimmed.details.len(),
            "sessions": trimmed.sessions,
            "approvals": trimmed.approvals,
        });
        text = serde_json::to_string_pretty(&state)?;
    }
    Ok((text, trimmed.diffs))
}

/// `text` cut at a word end near `max` bytes, so no half of a key is left to slip past
/// redaction. `None` when it is short enough.
fn cut(text: &str, max: usize) -> Option<String> {
    if text.len() <= max {
        return None;
    }
    let mut end = text.floor_char_boundary(max);
    if let Some(space) = text[..end].rfind(char::is_whitespace)
        && end - space < 256
    {
        end = space;
    }
    Some(format!("{}\n\u{2026}", &text[..end]))
}

fn trim_diffs(state: &mut Value, budget: usize, trimmed: &mut Trimmed) {
    let mut used = 0;
    for card in state["approvals"].as_array_mut().into_iter().flatten() {
        let Some(length) = card["diff"].as_str().map(str::len) else {
            continue;
        };
        used += length;
        if used > budget {
            card["diff"] = Value::Null;
            card["diff_truncated"] = Value::Bool(true);
            trimmed.diffs.extend(card["id"].as_u64());
        }
    }
}

/// A request cut short is not one to approve from a phone: it is marked `hidden`, and loses
/// the kind that would offer a secret field or a "done" button.
fn trim_words(state: &mut Value, max: usize, trimmed: &mut Trimmed) {
    for card in state["approvals"].as_array_mut().into_iter().flatten() {
        let Some(card) = card.as_object_mut() else {
            continue;
        };
        if let Some(short) = card.get("subagent").and_then(Value::as_str)
            && let Some(short) = cut(short, max)
        {
            card.insert("subagent".to_owned(), short.into());
        }
        let mut shortened = false;
        for key in ["detail", "instructions", "reason"] {
            if let Some(short) = card.get(key).and_then(Value::as_str)
                && let Some(short) = cut(short, max)
            {
                card.insert(key.to_owned(), short.into());
                shortened = true;
            }
        }
        if shortened {
            card.remove("kind");
            card.insert("hidden".to_owned(), Value::Bool(true));
            trimmed
                .details
                .extend(card.get("id").and_then(Value::as_u64));
        }
    }
}

/// Keep the newest sessions, and always the one on screen, the one running and those asking.
fn trim_sessions(state: &mut Value, keep: usize, trimmed: &mut Trimmed) {
    let wanted: HashSet<String> = state["approvals"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|card| card["session"].as_str())
        .chain(state["running_session"].as_str())
        .map(str::to_owned)
        .collect();
    let Some(listed) = state["sessions"].as_array_mut() else {
        return;
    };
    let mut newest: Vec<(u64, usize)> = listed
        .iter()
        .enumerate()
        .map(|(at, session)| (updated(session), at))
        .collect();
    newest.sort_unstable_by(|a, b| b.cmp(a));
    let newest: HashSet<usize> = newest.into_iter().take(keep).map(|(_, at)| at).collect();
    let before = listed.len();
    let mut at = 0;
    listed.retain(|session| {
        let stays = newest.contains(&at)
            || session["active"] == true
            || session["id"].as_str().is_some_and(|id| wanted.contains(id));
        at += 1;
        stays
    });
    trimmed.sessions += before - listed.len();
    for session in listed {
        if let Some(title) = session["title"].as_str()
            && let Some(short) = cut(title, TITLE_BYTES)
        {
            session["title"] = short.into();
        }
    }
}

fn trim_lists(state: &mut Value) {
    if let Some(projects) = state["projects"].as_array_mut() {
        projects.clear();
    }
    if let Some(workspaces) = state["workspaces"].as_array_mut() {
        workspaces.truncate(20);
    }
    if let Some(results) = state["results"].as_array_mut() {
        let old = results.len().saturating_sub(8);
        results.drain(..old);
        for result in results {
            if let Some(message) = result["message"].as_str()
                && let Some(short) = cut(message, 512)
            {
                result["message"] = short.into();
            }
        }
    }
}
