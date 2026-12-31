//! Token usage scanners and rollups for external agents.
//!
//! Claude rows dedupe by response (`message id + request id`), Codex rollouts apply the
//! `last_token_usage`/total delta rules, OpenCode reads the session accounting columns. Results
//! roll up by UTC day, model, session and provider with estimated USD cost.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{ScanLimits, Source, SourcePrefs};
use crate::pricing::{CostEstimate, TokenCounts, estimate_cost, estimate_total_cost};
use crate::scanners::claude;
use crate::scanners::codex::{CodexUsageTracker, raw_usage};
use crate::scanners::sqlite::{column_exists, open_read_only, table_exists};
use crate::scanners::walk_files;
use crate::util::{
    json_lines, millis_to_secs, parse_iso_secs, read_prefix, str_of, u64_of, utc_date,
};
use lumen_core::fsutil::write_private_with_parents;

/// One billable response or session summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageEvent {
    pub source: Source,
    pub session_id: String,
    /// Unix seconds of the response.
    pub timestamp: u64,
    pub model: String,
    pub cwd: Option<PathBuf>,
    pub branch: Option<String>,
    pub tokens: TokenCounts,
    pub cost_usd: f64,
    /// False when the model had no price-table entry.
    pub priced: bool,
}

/// Usage aggregated per UTC day.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DayUsage {
    pub day: String,
    pub tokens: TokenCounts,
    pub cost_usd: f64,
    pub events: usize,
}

/// Usage aggregated per model and provider.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelUsage {
    pub source: Source,
    pub model: String,
    pub tokens: TokenCounts,
    pub cost_usd: f64,
    pub events: usize,
    pub priced: bool,
}

/// Usage aggregated per session.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionUsage {
    pub source: Source,
    pub session_id: String,
    pub cwd: Option<PathBuf>,
    pub tokens: TokenCounts,
    pub cost_usd: f64,
    pub events: usize,
    pub first: u64,
    pub last: u64,
}

/// Usage aggregated per provider.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsage {
    pub source: Source,
    pub tokens: TokenCounts,
    pub cost_usd: f64,
    pub events: usize,
    pub unpriced_models: Vec<String>,
}

/// Everything the Usage settings pane needs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageReport {
    pub totals: TokenCounts,
    pub cost_usd: f64,
    pub events: usize,
    pub active_days: usize,
    pub best_day: Option<String>,
    pub cache_share: f64,
    pub unpriced_models: Vec<String>,
    pub days: Vec<DayUsage>,
    pub models: Vec<ModelUsage>,
    pub sessions: Vec<SessionUsage>,
    pub providers: Vec<ProviderUsage>,
}

/// Scan one source regardless of preferences.
pub fn scan_source_usage(home: &Path, source: Source, limits: &ScanLimits) -> Vec<UsageEvent> {
    match source {
        Source::Claude => scan_claude(home, limits),
        Source::Codex => scan_codex(home, limits),
        Source::OpenCode => scan_opencode(home, limits),
        Source::Gemini => scan_gemini(home, limits),
        Source::Copilot | Source::Cursor => Vec::new(),
    }
}

/// Aggregate events into day/model/session/provider rollups.
pub fn rollup(events: &[UsageEvent]) -> UsageReport {
    let mut report = UsageReport::default();
    let mut days: BTreeMap<String, DayUsage> = BTreeMap::new();
    let mut models: BTreeMap<(Source, String), ModelUsage> = BTreeMap::new();
    let mut sessions: BTreeMap<(Source, String), SessionUsage> = BTreeMap::new();
    let mut providers: BTreeMap<Source, ProviderUsage> = BTreeMap::new();
    let mut unpriced: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    for event in events {
        report.totals.add(event.tokens);
        report.cost_usd += event.cost_usd;
        report.events += 1;
        if !event.priced {
            let name = if event.model.is_empty() {
                "(unknown)".to_owned()
            } else {
                event.model.clone()
            };
            unpriced.insert(name);
        }
        let day = utc_date(event.timestamp);
        let day_entry = days.entry(day.clone()).or_insert_with(|| DayUsage {
            day,
            ..DayUsage::default()
        });
        day_entry.tokens.add(event.tokens);
        day_entry.cost_usd += event.cost_usd;
        day_entry.events += 1;

        let model_entry = models
            .entry((event.source, event.model.clone()))
            .or_insert_with(|| ModelUsage {
                source: event.source,
                model: if event.model.is_empty() {
                    "(unknown)".to_owned()
                } else {
                    event.model.clone()
                },
                priced: true,
                ..ModelUsage::default()
            });
        model_entry.tokens.add(event.tokens);
        model_entry.cost_usd += event.cost_usd;
        model_entry.events += 1;
        model_entry.priced &= event.priced;

        let session_entry = sessions
            .entry((event.source, event.session_id.clone()))
            .or_insert_with(|| SessionUsage {
                source: event.source,
                session_id: event.session_id.clone(),
                cwd: event.cwd.clone(),
                first: event.timestamp,
                last: event.timestamp,
                ..SessionUsage::default()
            });
        session_entry.tokens.add(event.tokens);
        session_entry.cost_usd += event.cost_usd;
        session_entry.events += 1;
        session_entry.first = session_entry.first.min(event.timestamp);
        session_entry.last = session_entry.last.max(event.timestamp);
        if session_entry.cwd.is_none() {
            session_entry.cwd = event.cwd.clone();
        }

        let provider_entry = providers
            .entry(event.source)
            .or_insert_with(|| ProviderUsage {
                source: event.source,
                ..ProviderUsage::default()
            });
        provider_entry.tokens.add(event.tokens);
        provider_entry.cost_usd += event.cost_usd;
        provider_entry.events += 1;
        if !event.priced
            && !event.model.is_empty()
            && !provider_entry.unpriced_models.contains(&event.model)
        {
            provider_entry.unpriced_models.push(event.model.clone());
        }
    }

    report.days = days.into_values().collect();
    report.active_days = report.days.len();
    report.best_day = report
        .days
        .iter()
        .max_by_key(|day| day.tokens.total())
        .map(|day| day.day.clone());
    let total_tokens = report.totals.total();
    report.cache_share = if total_tokens == 0 {
        0.0
    } else {
        report.totals.cache_read as f64 / total_tokens as f64
    };
    report.models = models.into_values().collect();
    report.unpriced_models = unpriced.into_iter().collect();
    report.sessions = sessions.into_values().collect();
    report
        .sessions
        .sort_by_key(|session| std::cmp::Reverse(session.last));
    report.providers = providers.into_values().collect();
    report
}

fn scan_claude(home: &Path, limits: &ScanLimits) -> Vec<UsageEvent> {
    let root = home.join(".claude").join("projects");
    let files = walk_files(&root, limits.max_entries, limits.max_files, &|path| {
        path.extension().is_some_and(|ext| ext == "jsonl")
    });
    let mut raw = Vec::new();
    for file in files {
        raw.extend(claude_file_events(&file.path, limits));
    }
    dedupe_claude(raw)
}

fn claude_file_events(path: &Path, limits: &ScanLimits) -> Vec<UsageEvent> {
    let Some(bytes) = read_prefix(path, limits.max_file_bytes) else {
        return Vec::new();
    };
    let fallback_id = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("")
        .to_owned();
    let mut by_key: HashMap<String, UsageEvent> = HashMap::new();
    for record in json_lines(&bytes) {
        let Some((input, output, cache_read, cache_write, cache_write_1h)) =
            claude::assistant_usage(&record)
        else {
            continue;
        };
        let Some(timestamp) = claude::record_time(&record) else {
            continue;
        };
        let session_id =
            str_of(&record, "sessionId").map_or_else(|| fallback_id.clone(), str::to_owned);
        let model = record
            .get("message")
            .and_then(|message| str_of(message, "model"))
            .unwrap_or("")
            .to_owned();
        let tokens = TokenCounts {
            input,
            output,
            cache_read,
            cache_write,
            cache_write_1h,
            reasoning: 0,
        };
        let estimate = estimate_cost(&model, &tokens);
        let key = claude::record_identity(&record)
            .unwrap_or_else(|| format!("{session_id}:{timestamp}:{}", tokens.total()));
        let event = UsageEvent {
            source: Source::Claude,
            session_id,
            timestamp,
            model,
            cwd: str_of(&record, "cwd").map(Into::into),
            branch: str_of(&record, "gitBranch").map(str::to_owned),
            tokens,
            cost_usd: estimate.usd,
            priced: estimate.priced,
        };
        if let Some(existing) = by_key.get_mut(&key) {
            // Streaming rows repeat the response with growing usage; keep maxima.
            existing.tokens.input = existing.tokens.input.max(event.tokens.input);
            existing.tokens.output = existing.tokens.output.max(event.tokens.output);
            existing.tokens.cache_read = existing.tokens.cache_read.max(event.tokens.cache_read);
            existing.tokens.cache_write = existing.tokens.cache_write.max(event.tokens.cache_write);
            existing.tokens.cache_write_1h = existing
                .tokens
                .cache_write_1h
                .max(event.tokens.cache_write_1h);
            let estimate = estimate_cost(&existing.model, &existing.tokens);
            existing.cost_usd = estimate.usd;
            existing.priced = estimate.priced;
        } else {
            by_key.insert(key, event);
        }
    }
    let mut out: Vec<UsageEvent> = by_key.into_values().collect();
    out.sort_by_key(|event| event.timestamp);
    out
}

fn dedupe_claude(events: Vec<UsageEvent>) -> Vec<UsageEvent> {
    // Dedupe globally by message/request key, keeping the largest usage per key.
    let mut by_key: HashMap<String, UsageEvent> = HashMap::new();
    let mut unkeyed: Vec<UsageEvent> = Vec::new();
    for event in events {
        let key = format!(
            "{}:{}:{}:{}:{}:{}",
            event.session_id,
            event.timestamp,
            event.model,
            event.tokens.input,
            event.tokens.output,
            event.tokens.cache_read
        );
        // Timestamp+model+usage tuples are identical for repeated streaming rows; message-level
        // keys were applied inside the file parser, so merge exact duplicates here.
        by_key.entry(key).or_insert(event);
    }
    unkeyed.extend(by_key.into_values());
    unkeyed.sort_by_key(|event| event.timestamp);
    unkeyed
}

fn scan_codex(home: &Path, limits: &ScanLimits) -> Vec<UsageEvent> {
    let codex_home = home.join(".codex");
    let mut out = Vec::new();
    for dir in ["sessions", "archived_sessions"] {
        let root = codex_home.join(dir);
        let files = walk_files(&root, limits.max_entries, limits.max_files, &|path| {
            path.extension().is_some_and(|ext| ext == "jsonl")
        });
        for file in files {
            out.extend(codex_file_events(&file.path, limits));
        }
    }
    dedupe_codex(out)
}

fn codex_file_events(path: &Path, limits: &ScanLimits) -> Vec<UsageEvent> {
    let Some(bytes) = read_prefix(path, limits.max_file_bytes) else {
        return Vec::new();
    };
    let mut session_id = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("")
        .to_owned();
    if session_id.len() >= 36 {
        let tail = &session_id[session_id.len() - 36..];
        if tail.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-') {
            session_id = tail.to_owned();
        }
    }
    let mut cwd: Option<String> = None;
    let mut branch: Option<String> = None;
    let mut model = String::new();
    let mut tracker = CodexUsageTracker::default();
    let mut out = Vec::new();
    for record in json_lines(&bytes) {
        let kind = str_of(&record, "type").unwrap_or("");
        let timestamp = str_of(&record, "timestamp")
            .and_then(parse_iso_secs)
            .unwrap_or(0);
        let payload = record.get("payload").unwrap_or(&record);
        match kind {
            "session_meta" => {
                if let Some(found) = str_of(payload, "id") {
                    session_id = found.to_owned();
                }
                cwd = cwd.or_else(|| str_of(payload, "cwd").map(str::to_owned));
                branch = branch.or_else(|| str_of(payload, "git_branch").map(str::to_owned));
            }
            "turn_context" => {
                if let Some(found) = str_of(payload, "model") {
                    model = found.to_owned();
                }
                cwd = cwd.or_else(|| str_of(payload, "cwd").map(str::to_owned));
            }
            "event_msg" if str_of(payload, "type") == Some("token_count") => {
                let Some(info) = payload.get("info").filter(|value| value.is_object()) else {
                    continue;
                };
                let total = info.get("total_token_usage").and_then(raw_usage);
                let last = info.get("last_token_usage").and_then(raw_usage);
                let Some(delta) = tracker.consume_delta(total, last) else {
                    continue;
                };
                let cached = delta.cached_input.min(delta.input);
                let fresh_input = delta.input.saturating_sub(cached);
                let tokens = TokenCounts {
                    input: fresh_input,
                    output: delta.output,
                    cache_read: cached,
                    cache_write: 0,
                    cache_write_1h: 0,
                    reasoning: delta.reasoning,
                };
                let resolved_model = str_of(payload, "model").unwrap_or(&model).to_owned();
                let estimate = estimate_cost(&resolved_model, &tokens);
                out.push(UsageEvent {
                    source: Source::Codex,
                    session_id: session_id.clone(),
                    timestamp,
                    model: resolved_model,
                    cwd: cwd.clone().map(Into::into),
                    branch: branch.clone(),
                    tokens,
                    cost_usd: estimate.usd,
                    priced: estimate.priced,
                });
            }
            _ => {}
        }
    }
    out
}

fn dedupe_codex(events: Vec<UsageEvent>) -> Vec<UsageEvent> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for event in events {
        let key = format!(
            "{}:{}:{}:{}:{}:{}:{}",
            event.session_id,
            event.timestamp,
            event.model,
            event.tokens.input,
            event.tokens.output,
            event.tokens.cache_read,
            event.tokens.reasoning
        );
        if seen.insert(key) {
            out.push(event);
        }
    }
    out.sort_by_key(|event| event.timestamp);
    out
}

/// OpenCode's recorded cost; a zero or missing one is not a price, so the table estimates it.
/// OpenCode counts reasoning apart from output; it is billed as output.
fn opencode_cost(model: &str, tokens: &TokenCounts, recorded: Option<f64>) -> CostEstimate {
    match recorded {
        Some(usd) if usd > 0.0 => CostEstimate { usd, priced: true },
        _ => estimate_total_cost(
            model,
            &TokenCounts {
                output: tokens.output + tokens.reasoning,
                ..*tokens
            },
        ),
    }
}

fn scan_opencode(home: &Path, limits: &ScanLimits) -> Vec<UsageEvent> {
    let root = home.join(".local").join("share").join("opencode");
    let mut dbs = Vec::new();
    if root.join("opencode.db").is_file() {
        dbs.push(root.join("opencode.db"));
    }
    if let Ok(entries) = fs::read_dir(&root) {
        let mut extra: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("");
                name.starts_with("opencode-") && name.ends_with(".db") && path.is_file()
            })
            .collect();
        extra.sort();
        dbs.extend(extra);
    }
    dbs.truncate(8);
    let mut out = Vec::new();
    for db in dbs {
        let Some(conn) = open_read_only(&db) else {
            continue;
        };
        if table_exists(&conn, "session") && column_exists(&conn, "session", "tokens_input") {
            let sql = "SELECT id, directory, model, time_created, time_updated, \
                       tokens_input, tokens_output, tokens_reasoning, tokens_cache_read, \
                       tokens_cache_write, cost FROM session ORDER BY time_updated DESC LIMIT ?1";
            if let Ok(mut stmt) = conn.prepare(sql) {
                let limit = i64::try_from(limits.max_sessions).unwrap_or(i64::MAX);
                if let Ok(rows) = stmt.query_map([limit], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<i64>>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                        row.get::<_, Option<i64>>(5)?,
                        row.get::<_, Option<i64>>(6)?,
                        row.get::<_, Option<i64>>(7)?,
                        row.get::<_, Option<i64>>(8)?,
                        row.get::<_, Option<i64>>(9)?,
                        row.get::<_, Option<f64>>(10)?,
                    ))
                }) {
                    for row in rows.flatten() {
                        let (
                            id,
                            directory,
                            model_json,
                            created,
                            updated,
                            input,
                            output,
                            reasoning,
                            cache_read,
                            cache_write,
                            cost,
                        ) = row;
                        let fresh_input = input.unwrap_or(0).max(0) as u64;
                        let cache_read = cache_read.unwrap_or(0).max(0) as u64;
                        let tokens = TokenCounts {
                            input: fresh_input,
                            output: output.unwrap_or(0).max(0) as u64,
                            cache_read,
                            cache_write: cache_write.unwrap_or(0).max(0) as u64,
                            cache_write_1h: 0,
                            reasoning: reasoning.unwrap_or(0).max(0) as u64,
                        };
                        if tokens.total() == 0 {
                            continue;
                        }
                        let model = model_json
                            .as_deref()
                            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
                            .and_then(|value| {
                                str_of(&value, "id")
                                    .or_else(|| str_of(&value, "modelID"))
                                    .map(str::to_owned)
                            })
                            .unwrap_or_default();
                        let timestamp = updated
                            .or(created)
                            .map_or(0, |value| millis_to_secs(value.max(0) as u64));
                        let estimate = opencode_cost(&model, &tokens, cost);
                        out.push(UsageEvent {
                            source: Source::OpenCode,
                            session_id: id,
                            timestamp: timestamp.max(1),
                            model,
                            cwd: directory.map(Into::into),
                            branch: None,
                            tokens,
                            cost_usd: estimate.usd,
                            priced: estimate.priced,
                        });
                    }
                }
            }
        }
    }
    out
}

fn scan_gemini(home: &Path, limits: &ScanLimits) -> Vec<UsageEvent> {
    let root = home.join(".gemini").join("tmp");
    let files = walk_files(&root, limits.max_entries, limits.max_files, &|path| {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return false;
        };
        name.starts_with("session-")
            && (path.extension().is_some_and(|ext| ext == "json")
                || path.extension().is_some_and(|ext| ext == "jsonl"))
    });
    let mut out = Vec::new();
    for file in files {
        let Some(bytes) = read_prefix(&file.path, limits.max_file_bytes) else {
            continue;
        };
        let jsonl = file.path.extension().is_some_and(|ext| ext == "jsonl");
        let mut session_id = file
            .path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("")
            .to_owned();
        let mut messages: Vec<Value> = Vec::new();
        if jsonl {
            for line in json_lines(&bytes) {
                if let Some(set) = line.get("$set") {
                    if let Some(Value::Array(items)) = set.get("messages") {
                        messages = items.clone();
                    }
                    continue;
                }
                if let Some(id) = str_of(&line, "sessionId") {
                    session_id = id.to_owned();
                }
                messages.push(line);
            }
        } else if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
            if let Some(id) = str_of(&value, "sessionId") {
                session_id = id.to_owned();
            }
            if let Some(items) = value.get("messages").and_then(Value::as_array) {
                messages = items.clone();
            }
        }
        let mut model = String::new();
        let mut total = TokenCounts::default();
        // The newest message timestamp wins; the file's mtime is only the fallback, otherwise a
        // fresh checkout would move every old session to today.
        let mut latest: Option<u64> = None;
        for message in &messages {
            if let Some(found) = str_of(message, "model") {
                model = found.to_owned();
            }
            if let Some(stamp) = str_of(message, "timestamp").and_then(parse_iso_secs) {
                latest = Some(latest.map_or(stamp, |known| known.max(stamp)));
            }
            if let Some(tokens) = message.get("tokens") {
                total.input += u64_of(tokens, "input").unwrap_or(0);
                total.output += u64_of(tokens, "output").unwrap_or(0);
                total.cache_read += u64_of(tokens, "cached").unwrap_or(0);
                total.reasoning += u64_of(tokens, "thoughts").unwrap_or(0);
            }
        }
        if total.total() == 0 {
            continue;
        }
        let timestamp = latest.unwrap_or(file.modified);
        let priced = false;
        out.push(UsageEvent {
            source: Source::Gemini,
            session_id,
            timestamp: timestamp.max(1),
            model,
            cwd: None,
            branch: None,
            tokens: total,
            cost_usd: 0.0,
            priced,
        });
    }
    out
}

/// Cached wrapper: unchanged transcript files reuse their parsed events; SQLite stores rescan.
/// Cache lives at `<data_dir>/usage-cache/usage.json` with mode 0600.
pub fn scan_usage_cached(
    home: &Path,
    data_dir: &Path,
    prefs: &SourcePrefs,
    limits: &ScanLimits,
) -> UsageReport {
    let mut events = Vec::new();
    for source in Source::ALL {
        if !prefs.allows(source) {
            continue;
        }
        match source {
            Source::Claude | Source::Codex => {
                events.extend(cached_file_events(home, data_dir, source, limits));
            }
            _ => events.extend(scan_source_usage(home, source, limits)),
        }
    }
    rollup(&events)
}

/// Per-source file scan checkpoint cache.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct UsageCache {
    #[serde(default)]
    files: BTreeMap<String, CachedFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CachedFile {
    size: u64,
    mtime: u64,
    events: Vec<UsageEvent>,
}

fn cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join("usage-cache").join("usage.json")
}

fn cached_file_events(
    home: &Path,
    data_dir: &Path,
    source: Source,
    limits: &ScanLimits,
) -> Vec<UsageEvent> {
    // lossy-read: a cache, rebuilt from the histories.
    let mut cache = fs::read_to_string(cache_path(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str::<UsageCache>(&text).ok())
        .unwrap_or_default();
    let root = match source {
        Source::Claude => home.join(".claude").join("projects"),
        _ => home.join(".codex").join("sessions"),
    };
    let files = walk_files(&root, limits.max_entries, limits.max_files, &|path| {
        path.extension().is_some_and(|ext| ext == "jsonl")
    });
    let mut events = Vec::new();
    for file in files {
        let key = format!("{}:{}", source.as_str(), file.path.to_string_lossy());
        let size = fs::metadata(&file.path).map_or(0, |meta| meta.len());
        let fresh = cache
            .files
            .get(&key)
            .filter(|cached| cached.size == size && cached.mtime == file.modified);
        let file_events = match fresh {
            Some(cached) => cached.events.clone(),
            None => {
                let parsed = match source {
                    Source::Claude => claude_file_events(&file.path, limits),
                    _ => codex_file_events(&file.path, limits),
                };
                cache.files.insert(
                    key,
                    CachedFile {
                        size,
                        mtime: file.modified,
                        events: parsed.clone(),
                    },
                );
                parsed
            }
        };
        events.extend(file_events);
    }
    // Cached events keep the price of the day they were parsed: estimate them again.
    for event in &mut events {
        let estimate = estimate_cost(&event.model, &event.tokens);
        event.cost_usd = estimate.usd;
        event.priced = estimate.priced;
    }
    let events = match source {
        Source::Claude => dedupe_claude(events),
        _ => dedupe_codex(events),
    };
    // Keep the cache bounded: retain newest entries by mtime.
    if cache.files.len() > limits.max_files {
        let mut entries: Vec<(String, u64)> = cache
            .files
            .iter()
            .map(|(key, cached)| (key.clone(), cached.mtime))
            .collect();
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.1));
        let keep: std::collections::HashSet<String> = entries
            .into_iter()
            .take(limits.max_files)
            .map(|(key, _)| key)
            .collect();
        cache.files.retain(|key, _| keep.contains(key));
    }
    if let Ok(body) = serde_json::to_vec(&cache) {
        let _ = write_private_with_parents(&cache_path(data_dir), &body);
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_cost_of_zero_is_not_a_price() {
        let tokens = TokenCounts {
            input: 1_000_000,
            ..TokenCounts::default()
        };
        let estimated = opencode_cost("claude-sonnet-5-6", &tokens, Some(0.0));
        assert!(estimated.priced);
        assert!((estimated.usd - 2.0).abs() < 1e-9, "{}", estimated.usd);
        assert!(!opencode_cost("local-model", &tokens, Some(0.0)).priced);
        let recorded = opencode_cost("local-model", &tokens, Some(0.25));
        assert!(recorded.priced && (recorded.usd - 0.25).abs() < 1e-9);
    }
}
