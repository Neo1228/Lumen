//! Codex rollouts: `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`, `archived_sessions`, and the
//! `threads` table of `state_*.sqlite` for metadata backfill.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use lumen_core::session::Msg;
use serde_json::Value;

use crate::model::{ScanLimits, SessionMeta, Source, StoreKind};
use crate::scanners::sqlite::{column_exists, open_read_only, table_exists};
use crate::scanners::walk_files;
use crate::util::{
    content_text, json_lines, millis_to_secs, parse_iso_secs, prompt_title, read_capped, str_any,
    str_of, title_text, u64_of,
};

/// Discover Codex sessions from rollouts and SQLite thread rows.
pub(crate) fn discover(home: &Path, limits: &ScanLimits) -> Vec<SessionMeta> {
    let codex_home = home.join(".codex");
    let titles = thread_titles(&codex_home);
    let mut sessions: Vec<SessionMeta> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    for dir in ["sessions", "archived_sessions"] {
        let root = codex_home.join(dir);
        let files = walk_files(&root, limits.max_entries, limits.max_files, &|path| {
            path.extension()
                .is_some_and(|ext| ext == "jsonl" || ext == "jsonl.zst")
        });
        for file in files {
            // Only plain JSONL is read here; compressed rollouts are left to the CLI.
            if file.path.extension().is_some_and(|ext| ext == "zst") {
                continue;
            }
            if let Some(mut meta) = parse_meta(&file.path, file.modified, limits) {
                if let Some(title) = titles.get(&meta.id) {
                    meta.title = title_text(title, limits.max_title_chars);
                }
                seen.insert(meta.id.clone());
                sessions.push(meta);
            }
        }
    }

    for sqlite_meta in sqlite_threads(&codex_home, &titles, limits) {
        if !seen.contains(&sqlite_meta.id) && sessions.len() < limits.max_sessions * 2 {
            sessions.push(sqlite_meta);
        }
    }
    sessions
}

/// Parse a rollout file into Lumen messages.
pub(crate) fn load(meta: &SessionMeta, limits: &ScanLimits) -> Option<Vec<Msg>> {
    match meta.store {
        StoreKind::File => {
            let bytes = read_capped(&meta.path, limits.max_file_bytes)?;
            Some(messages_from_bytes(&bytes))
        }
        StoreKind::Sqlite => sqlite_messages(&meta.path, &meta.id, limits),
    }
}

fn thread_titles(codex_home: &Path) -> HashMap<String, String> {
    let mut titles = HashMap::new();
    let Ok(text) = fs::read_to_string(codex_home.join("session_index.jsonl")) else {
        return titles;
    };
    for record in json_lines(text.as_bytes()) {
        if let (Some(id), Some(name)) = (str_of(&record, "id"), str_of(&record, "thread_name")) {
            titles.insert(id.to_owned(), name.to_owned());
        }
    }
    titles
}

fn parse_meta(path: &Path, modified: u64, limits: &ScanLimits) -> Option<SessionMeta> {
    let bytes = read_capped(path, limits.max_file_bytes)?;
    let mut id = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("")
        .to_owned();
    // `rollout-YYYY-MM-DDThh-mm-ss-<uuid>`; the uuid is the last 36 chars.
    if id.len() >= 36 {
        let tail = &id[id.len() - 36..];
        if tail.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-') {
            id = tail.to_owned();
        }
    }
    let mut cwd: Option<String> = None;
    let mut branch: Option<String> = None;
    let mut model = String::new();
    let mut created = 0_u64;
    let mut updated = modified;
    let mut title: Option<String> = None;
    let mut message_count = 0_usize;
    let mut usage = CodexUsageTracker::default();

    for record in json_lines(&bytes) {
        let kind = str_of(&record, "type").unwrap_or("");
        let timestamp = str_of(&record, "timestamp")
            .and_then(parse_iso_secs)
            .unwrap_or(0);
        if timestamp > 0 {
            if created == 0 || timestamp < created {
                created = timestamp;
            }
            updated = updated.max(timestamp);
        }
        let payload = record.get("payload").unwrap_or(&record);
        match kind {
            "session_meta" => {
                if let Some(found) = str_of(payload, "id") {
                    id = found.to_owned();
                }
                cwd = cwd.or_else(|| str_of(payload, "cwd").map(str::to_owned));
                branch = branch
                    .or_else(|| str_any(payload, &["git_branch", "branch"]).map(str::to_owned));
            }
            "turn_context" => {
                if let Some(found) = str_of(payload, "model") {
                    model = found.to_owned();
                }
                cwd = cwd.or_else(|| str_of(payload, "cwd").map(str::to_owned));
            }
            "response_item" => {
                if str_of(payload, "type") == Some("message") {
                    if str_of(payload, "role") == Some("user") {
                        let text = payload.get("content").map(content_text).unwrap_or_default();
                        if let Some(found) = prompt_title(&text, limits.max_title_chars) {
                            title.get_or_insert(found);
                            message_count += 1;
                        }
                    } else if str_of(payload, "role") == Some("assistant") {
                        message_count += 1;
                    }
                }
            }
            "event_msg" => match str_of(payload, "type") {
                Some("user_message") => {
                    if let Some(text) = str_of(payload, "message")
                        && let Some(found) = prompt_title(text, limits.max_title_chars)
                    {
                        title.get_or_insert(found);
                        message_count += 1;
                    }
                }
                Some("agent_message") => message_count += 1,
                Some("token_count") => {
                    if let Some(info) = payload.get("info").filter(|value| value.is_object()) {
                        usage.consume(
                            info.get("total_token_usage").and_then(raw_usage),
                            info.get("last_token_usage").and_then(raw_usage),
                        );
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    let fallback_title = title.unwrap_or_else(|| title_text(&id, limits.max_title_chars));
    Some(SessionMeta {
        source: Source::Codex,
        id,
        title: fallback_title,
        cwd: cwd.map(Into::into),
        path: path.to_path_buf(),
        sqlite_key: None,
        store: StoreKind::File,
        branch,
        model,
        created,
        updated,
        message_count,
        tokens: usage.total_tokens(),
    })
}

fn messages_from_bytes(bytes: &[u8]) -> Vec<Msg> {
    let mut out = Vec::new();
    for record in json_lines(bytes) {
        let kind = str_of(&record, "type").unwrap_or("");
        let timestamp = str_of(&record, "timestamp")
            .and_then(parse_iso_secs)
            .unwrap_or(0);
        let payload = record.get("payload").unwrap_or(&record);
        match kind {
            "response_item" => {
                if str_of(payload, "type") != Some("message") {
                    continue;
                }
                let role = str_of(payload, "role").unwrap_or("");
                let text = payload.get("content").map(content_text).unwrap_or_default();
                if text.trim().is_empty() {
                    continue;
                }
                let mut msg = if role == "user" {
                    if text.trim_start().starts_with('<') && prompt_title(&text, 10).is_none() {
                        continue;
                    }
                    Msg::user(text)
                } else if role == "assistant" {
                    Msg::assistant(text)
                } else {
                    continue;
                };
                msg.timestamp = timestamp;
                out.push(msg);
            }
            "event_msg" => {
                let event_kind = str_of(payload, "type").unwrap_or("");
                let (is_user, text) = match event_kind {
                    "user_message" => (true, str_of(payload, "message").unwrap_or("").to_owned()),
                    "agent_message" => (false, str_of(payload, "message").unwrap_or("").to_owned()),
                    _ => continue,
                };
                if text.trim().is_empty() {
                    continue;
                }
                let mut msg = if is_user {
                    Msg::user(text)
                } else {
                    Msg::assistant(text)
                };
                msg.timestamp = timestamp;
                out.push(msg);
            }
            "turn_context" => {
                if let Some(model) = str_of(payload, "model")
                    && let Some(last) = out.last_mut()
                {
                    let _ = model;
                    last.timestamp = last.timestamp.max(timestamp);
                }
            }
            _ => {}
        }
    }
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RawUsage {
    pub input: u64,
    pub cached_input: u64,
    pub output: u64,
    pub reasoning: u64,
    pub total: u64,
}

impl RawUsage {
    fn magnitude(self) -> u64 {
        self.input + self.cached_input + self.output + self.reasoning
    }

    fn monotonic_from(self, previous: Self) -> bool {
        self.input >= previous.input
            && self.cached_input >= previous.cached_input
            && self.output >= previous.output
            && self.reasoning >= previous.reasoning
    }

    fn subtract(self, previous: Self) -> Self {
        Self {
            input: self.input.saturating_sub(previous.input),
            cached_input: self.cached_input.saturating_sub(previous.cached_input),
            output: self.output.saturating_sub(previous.output),
            reasoning: self.reasoning.saturating_sub(previous.reasoning),
            total: self.total.saturating_sub(previous.total),
        }
    }

    fn add(self, other: Self) -> Self {
        Self {
            input: self.input + other.input,
            cached_input: self.cached_input + other.cached_input,
            output: self.output + other.output,
            reasoning: self.reasoning + other.reasoning,
            total: self.total + other.total,
        }
    }

    fn is_empty(self) -> bool {
        self.input == 0
            && self.cached_input == 0
            && self.output == 0
            && self.reasoning == 0
            && self.total == 0
    }
}

pub(crate) fn raw_usage(value: &Value) -> Option<RawUsage> {
    if !value.is_object() {
        return None;
    }
    let input = u64_of(value, "input_tokens").unwrap_or(0);
    let cached_input = u64_of(value, "cached_input_tokens")
        .or_else(|| u64_of(value, "cache_read_input_tokens"))
        .unwrap_or(0);
    let output = u64_of(value, "output_tokens").unwrap_or(0);
    let reasoning = u64_of(value, "reasoning_output_tokens").unwrap_or(0);
    let total = u64_of(value, "total_tokens").unwrap_or(0);
    Some(RawUsage {
        input,
        cached_input,
        output,
        reasoning,
        total: if total > 0 { total } else { input + output },
    })
}

#[derive(Default)]
pub(crate) struct CodexUsageTracker {
    pub previous: Option<RawUsage>,
    pub delivered: RawUsage,
}

impl CodexUsageTracker {
    /// Apply one `token_count` record's total and last usage. Mirrors the delta rules: a repeated
    /// total is skipped, a stale regression is ignored, and otherwise `last_token_usage` is the
    /// billable increment while total-only logs subtract consecutive totals.
    pub(crate) fn consume(&mut self, total: Option<RawUsage>, last: Option<RawUsage>) {
        let _ = self.consume_delta(total, last);
    }

    /// Apply one `token_count` record and return the billable delta, if any.
    pub(crate) fn consume_delta(
        &mut self,
        total: Option<RawUsage>,
        last: Option<RawUsage>,
    ) -> Option<RawUsage> {
        let delta = match (total, last, self.previous) {
            (Some(total), Some(last), Some(previous)) => {
                if total == previous {
                    return None;
                }
                if !total.monotonic_from(previous) && looks_stale(total, previous, last) {
                    return None;
                }
                self.previous = Some(total);
                last
            }
            (Some(total), Some(last), None) => {
                self.previous = Some(total);
                last
            }
            (Some(total), None, Some(previous)) => {
                if total == previous {
                    return None;
                }
                if !total.monotonic_from(previous) {
                    self.previous = Some(total);
                    return None;
                }
                self.previous = Some(total);
                total.subtract(previous)
            }
            (Some(total), None, None) => {
                self.previous = Some(total);
                total
            }
            (None, Some(last), Some(previous)) => {
                self.previous = Some(previous.add(last));
                last
            }
            (None, Some(last), None) => last,
            (None, None, _) => return None,
        };
        let mut delta = delta;
        delta.cached_input = delta.cached_input.min(delta.input);
        if delta.is_empty() {
            return None;
        }
        self.delivered.input += delta.input;
        self.delivered.cached_input += delta.cached_input;
        self.delivered.output += delta.output;
        self.delivered.reasoning += delta.reasoning;
        self.delivered.total += delta.total;
        Some(delta)
    }

    pub(crate) fn total_tokens(&self) -> u64 {
        self.delivered
            .total
            .max(self.delivered.input + self.delivered.output)
    }
}

fn looks_stale(current: RawUsage, previous: RawUsage, last: RawUsage) -> bool {
    let previous_total = previous.magnitude();
    let current_total = current.magnitude();
    let last_total = last.magnitude();
    if previous_total == 0 || current_total == 0 || last_total == 0 {
        return false;
    }
    current_total * 100 >= previous_total * 98 || current_total + last_total * 2 >= previous_total
}

fn sqlite_threads(
    codex_home: &Path,
    titles: &HashMap<String, String>,
    limits: &ScanLimits,
) -> Vec<SessionMeta> {
    let mut dbs: Vec<(u64, PathBuf)> = fs::read_dir(codex_home)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rest = name.strip_prefix("state_")?.strip_suffix(".sqlite")?;
            let version = rest.parse::<u64>().ok()?;
            Some((version, entry.path()))
        })
        .collect();
    dbs.sort_by_key(|db| std::cmp::Reverse(db.0));
    let mut sessions = Vec::new();
    for (_, db_path) in dbs.into_iter().take(4) {
        let Some(conn) = open_read_only(&db_path) else {
            continue;
        };
        if !table_exists(&conn, "threads") {
            continue;
        }
        let has_title = column_exists(&conn, "threads", "title");
        let has_cwd = column_exists(&conn, "threads", "cwd");
        let has_rollout = column_exists(&conn, "threads", "rollout_path");
        let has_updated = column_exists(&conn, "threads", "updated_at");
        let cwd_col = if has_cwd { "cwd" } else { "''" };
        let title_col = if has_title { "title" } else { "NULL" };
        let rollout_col = if has_rollout { "rollout_path" } else { "NULL" };
        let updated_col = if has_updated { "updated_at" } else { "0" };
        let sql = format!(
            "SELECT id, {title_col}, {cwd_col}, {rollout_col}, {updated_col} FROM threads ORDER BY {updated_col} DESC LIMIT ?1"
        );
        let Ok(mut stmt) = conn.prepare(&sql) else {
            continue;
        };
        let limit = i64::try_from(limits.max_sessions).unwrap_or(i64::MAX);
        let Ok(rows) = stmt.query_map([limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<i64>>(4)?,
            ))
        }) else {
            continue;
        };
        for row in rows.flatten() {
            let (id, title, cwd, rollout_path, updated_at) = row;
            if let Some(path) = rollout_path.as_deref() {
                let path = PathBuf::from(path);
                if path.is_file() {
                    let modified = fs::metadata(&path)
                        .ok()
                        .and_then(|meta| meta.modified().ok())
                        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |duration| duration.as_secs());
                    if let Some(mut meta) = parse_meta(&path, modified, limits) {
                        if let Some(title) = titles.get(&meta.id).or(title.as_ref()) {
                            meta.title = title_text(title, limits.max_title_chars);
                        }
                        sessions.push(meta);
                        continue;
                    }
                }
            }
            let updated = updated_at.map_or(0, |value| millis_to_secs(value.max(0) as u64));
            let title = titles
                .get(&id)
                .or(title.as_ref())
                .cloned()
                .unwrap_or_else(|| title_text(&id, limits.max_title_chars));
            sessions.push(SessionMeta {
                source: Source::Codex,
                id: id.clone(),
                title: title_text(&title, limits.max_title_chars),
                cwd: cwd.map(Into::into),
                path: db_path.clone(),
                sqlite_key: Some(id),
                store: StoreKind::Sqlite,
                branch: None,
                model: String::new(),
                created: updated,
                updated,
                message_count: 0,
                tokens: 0,
            });
        }
    }
    sessions
}

fn sqlite_messages(path: &Path, id: &str, limits: &ScanLimits) -> Option<Vec<Msg>> {
    let _ = (id, limits);
    let conn = open_read_only(path)?;
    if table_exists(&conn, "thread_messages") {
        // Thread rows without a rollout carry no message payload in current schemas.
        return None;
    }
    None
}
