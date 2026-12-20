//! GitHub Copilot CLI: `~/.copilot/session-state/<session-id>/events.jsonl`.

use std::fs;
use std::path::Path;

use lumen_core::session::Msg;
use serde_json::Value;

use crate::model::{ScanLimits, SessionMeta, Source, StoreKind};
use crate::scanners::walk_files;
use crate::util::{
    at, content_text, json_lines, parse_iso_secs, prompt_title, read_capped, str_of, title_text,
    u64_of,
};

/// Discover Copilot CLI sessions under an explicit home directory.
pub(crate) fn discover(home: &Path, limits: &ScanLimits) -> Vec<SessionMeta> {
    let root = home.join(".copilot").join("session-state");
    let files = walk_files(&root, limits.max_entries, limits.max_files, &|path| {
        path.file_name().and_then(|name| name.to_str()) == Some("events.jsonl")
    });
    files
        .into_iter()
        .filter_map(|file| parse_meta(&file.path, file.modified, limits))
        .collect()
}

/// Parse a Copilot event log into Lumen messages.
pub(crate) fn load(meta: &SessionMeta, limits: &ScanLimits) -> Option<Vec<Msg>> {
    let bytes = read_capped(&meta.path, limits.max_file_bytes)?;
    let mut out = Vec::new();
    for record in json_lines(&bytes) {
        let kind = str_of(&record, "type").unwrap_or("");
        let data = record.get("data").unwrap_or(&record);
        let timestamp = str_of(&record, "timestamp")
            .and_then(parse_iso_secs)
            .unwrap_or(0);
        let (role, text) = match kind {
            "user.message" => {
                if str_of(data, "source").is_some() && str_of(data, "content").is_none() {
                    continue;
                }
                let text = str_of(data, "content")
                    .or_else(|| str_of(data, "transformedContent"))
                    .unwrap_or("")
                    .to_owned();
                ("user", text)
            }
            "assistant.message" => (
                "assistant",
                str_of(data, "content").unwrap_or("").to_owned(),
            ),
            _ => continue,
        };
        if text.trim().is_empty() {
            continue;
        }
        let mut msg = if role == "user" {
            Msg::user(text)
        } else {
            Msg::assistant(text)
        };
        msg.timestamp = timestamp;
        out.push(msg);
    }
    Some(out)
}

fn parse_meta(path: &Path, modified: u64, limits: &ScanLimits) -> Option<SessionMeta> {
    let bytes = read_capped(path, limits.max_file_bytes)?;
    let dir = path.parent()?;
    let dir_id = dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_owned();
    let workspace = read_workspace(dir);
    let mut id = dir_id.clone();
    let mut cwd: Option<String> = workspace.get("cwd").cloned();
    let mut branch: Option<String> = workspace.get("branch").cloned();
    let mut title: Option<String> = workspace
        .get("name")
        .filter(|name| !name.trim().is_empty())
        .map(|name| title_text(name, limits.max_title_chars));
    let mut model = String::new();
    let mut created = 0_u64;
    let mut updated = modified;
    let mut message_count = 0_usize;
    let mut tokens = 0_u64;
    let mut last_cumulative: Option<u64> = None;

    for record in json_lines(&bytes) {
        let kind = str_of(&record, "type").unwrap_or("");
        let data = record.get("data").unwrap_or(&record);
        let timestamp = str_of(&record, "timestamp")
            .and_then(parse_iso_secs)
            .unwrap_or(0);
        if timestamp > 0 {
            if created == 0 || timestamp < created {
                created = timestamp;
            }
            updated = updated.max(timestamp);
        }
        match kind {
            "session.start" => {
                if let Some(found) = str_of(data, "sessionId") {
                    id = found.to_owned();
                }
                if let Some(stamp) = str_of(data, "startTime").and_then(parse_iso_secs)
                    && (created == 0 || stamp < created)
                {
                    created = stamp;
                }
                let context = data.get("context");
                cwd = cwd.or_else(|| {
                    context
                        .and_then(|value| str_of(value, "cwd").or_else(|| str_of(value, "gitRoot")))
                        .map(str::to_owned)
                });
                branch = branch.or_else(|| {
                    context
                        .and_then(|value| str_of(value, "branch"))
                        .map(str::to_owned)
                });
            }
            "session.model_change" => {
                if let Some(found) = str_of(data, "newModel") {
                    model = found.to_owned();
                }
            }
            "user.message" => {
                let source = str_of(data, "source");
                let content = str_of(data, "content");
                if source.is_some_and(|src| src != "user")
                    || (content.is_none() && source.is_some())
                {
                    continue;
                }
                let text =
                    content.unwrap_or_else(|| str_of(data, "transformedContent").unwrap_or(""));
                if let Some(found) = prompt_title(text, limits.max_title_chars) {
                    title.get_or_insert(found);
                    message_count += 1;
                }
            }
            "assistant.message" => {
                if str_of(data, "content").is_some_and(|text| !text.trim().is_empty()) {
                    message_count += 1;
                }
            }
            "session.shutdown" => {
                if let Some(found) = str_of(data, "currentModel") {
                    model = found.to_owned();
                }
                let from_metrics = data.get("modelMetrics").and_then(metrics_total);
                let counted = from_metrics
                    .or_else(|| u64_of(data, "currentTokens"))
                    .unwrap_or(0);
                let cumulative = data.get("accountingSnapshot").is_some_and(Value::is_object);
                if cumulative && let Some(previous) = last_cumulative.replace(counted) {
                    tokens = tokens.saturating_sub(previous);
                }
                tokens = tokens.saturating_add(counted);
                if !cumulative && counted > 0 {
                    last_cumulative = None;
                }
            }
            _ => {}
        }
    }
    let title = title.unwrap_or_else(|| title_text(&id, limits.max_title_chars));
    Some(SessionMeta {
        source: Source::Copilot,
        id,
        title,
        cwd: cwd.map(Into::into),
        path: path.to_path_buf(),
        sqlite_key: None,
        store: StoreKind::File,
        branch,
        model,
        created,
        updated,
        message_count,
        tokens,
    })
}

fn metrics_total(metrics: &Value) -> Option<u64> {
    let map = metrics.as_object()?;
    let mut total = 0_u64;
    for metric in map.values() {
        let usage = at(metric, "usage");
        total += usage
            .and_then(|value| u64_of(value, "inputTokens"))
            .unwrap_or(0);
        total += usage
            .and_then(|value| u64_of(value, "outputTokens"))
            .unwrap_or(0);
    }
    Some(total)
}

fn read_workspace(dir: &Path) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    let Ok(text) = fs::read_to_string(dir.join("workspace.yaml")) else {
        return map;
    };
    for line in text.lines().take(60) {
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            let value = value.trim().trim_matches('"').trim_matches('\'').trim();
            if !value.is_empty() {
                map.insert(key.trim().to_owned(), value.to_owned());
            }
        }
    }
    map
}

/// Exported field helper for the shared content reader.
#[allow(dead_code)]
fn _content(value: &Value) -> String {
    content_text(value)
}
