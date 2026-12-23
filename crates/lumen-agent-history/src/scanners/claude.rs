//! Claude Code transcripts: `~/.claude/projects/<project-slug>/<session-id>.jsonl`.

use std::path::Path;

use lumen_core::session::{Msg, ToolNote};
use serde_json::Value;

use crate::model::{ScanLimits, SessionMeta, Source, StoreKind};
use crate::scanners::{FoundFile, walk_files};
use crate::util::{
    content_text, json_lines, parse_iso_secs, prompt_title, read_capped, str_any, str_of,
    title_text, u64_of,
};

/// Discover Claude Code sessions under an explicit home directory.
pub(crate) fn discover(home: &Path, limits: &ScanLimits) -> Vec<SessionMeta> {
    let root = home.join(".claude").join("projects");
    let files = walk_files(&root, limits.max_entries, limits.max_files, &|path| {
        path.extension().is_some_and(|ext| ext == "jsonl")
    });
    let mut sessions = Vec::new();
    for file in files {
        if let Some(meta) = parse_meta(&file, limits) {
            sessions.push(meta);
        }
    }
    sessions
}

/// Parse one transcript into Lumen messages for import or transcript view.
pub(crate) fn load(meta: &SessionMeta, limits: &ScanLimits) -> Option<Vec<Msg>> {
    let bytes = read_capped(&meta.path, limits.max_file_bytes)?;
    Some(messages_from_bytes(&bytes))
}

fn parse_meta(file: &FoundFile, limits: &ScanLimits) -> Option<SessionMeta> {
    let bytes = read_capped(&file.path, limits.max_file_bytes)?;
    let id = file
        .path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("")
        .to_owned();
    if id.is_empty() {
        return None;
    }
    let mut custom_title: Option<String> = None;
    let mut ai_title: Option<String> = None;
    let mut first_prompt: Option<String> = None;
    let mut cwd: Option<String> = None;
    let mut branch: Option<String> = None;
    let mut model = String::new();
    let mut created = 0_u64;
    let mut updated = file.modified;
    let mut message_count = 0_usize;
    let mut seen_messages: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut usage_by_key: std::collections::HashMap<String, (u64, u64, u64, u64)> =
        std::collections::HashMap::new();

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
        match kind {
            "custom-title" => {
                if let Some(title) = str_of(&record, "customTitle") {
                    custom_title = Some(title_text(title, limits.max_title_chars));
                }
            }
            "summary" => {
                if let Some(title) = str_of(&record, "summary") {
                    ai_title = Some(title_text(title, limits.max_title_chars));
                }
            }
            "user" => {
                cwd = cwd.or_else(|| str_of(&record, "cwd").map(str::to_owned));
                branch = branch.or_else(|| str_of(&record, "gitBranch").map(str::to_owned));
                if record.get("isMeta").and_then(Value::as_bool) == Some(true)
                    || record.get("isSidechain").and_then(Value::as_bool) == Some(true)
                {
                    continue;
                }
                if let Some(message) = record.get("message")
                    && let Some(text) = message.get("content").and_then(content_or_blocks)
                    && let Some(title) = prompt_title(&text, limits.max_title_chars)
                {
                    first_prompt.get_or_insert(title);
                    if message_key(&record).is_none_or(|key| seen_messages.insert(key)) {
                        message_count += 1;
                    }
                }
            }
            "assistant" => {
                cwd = cwd.or_else(|| str_of(&record, "cwd").map(str::to_owned));
                branch = branch.or_else(|| str_of(&record, "gitBranch").map(str::to_owned));
                if record.get("isSidechain").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                let Some(message) = record.get("message") else {
                    continue;
                };
                if let Some(text) = message.get("content").and_then(content_or_blocks)
                    && !text.trim().is_empty()
                    && message_key(&record).is_none_or(|key| seen_messages.insert(key))
                {
                    message_count += 1;
                }
                if let Some(found) = str_of(message, "model") {
                    model = found.to_owned();
                }
                if let Some(usage) = message.get("usage") {
                    let input = u64_of(usage, "input_tokens").unwrap_or(0);
                    let output = u64_of(usage, "output_tokens").unwrap_or(0);
                    let cache_read = u64_of(usage, "cache_read_input_tokens").unwrap_or(0);
                    let cache_write = u64_of(usage, "cache_creation_input_tokens").unwrap_or(0);
                    if input + output + cache_read + cache_write > 0 {
                        let key =
                            dedupe_key(&record).unwrap_or_else(|| format!("line:{}", updated));
                        let slot = usage_by_key.entry(key).or_insert((0, 0, 0, 0));
                        slot.0 = slot.0.max(input);
                        slot.1 = slot.1.max(output);
                        slot.2 = slot.2.max(cache_read);
                        slot.3 = slot.3.max(cache_write);
                    }
                }
            }
            _ => {}
        }
    }

    let tokens = usage_by_key
        .values()
        .map(|(i, o, r, w)| i + o + r + w)
        .sum();
    let title = custom_title
        .or(ai_title)
        .or(first_prompt)
        .unwrap_or_else(|| title_text(&id, limits.max_title_chars));
    Some(SessionMeta {
        source: Source::Claude,
        id,
        title,
        cwd: cwd.map(Into::into),
        path: file.path.clone(),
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

fn message_key(record: &Value) -> Option<String> {
    record
        .get("message")
        .and_then(|message| str_of(message, "id"))
        .map(|id| format!("id:{id}"))
        .or_else(|| str_of(record, "uuid").map(|uuid| format!("uuid:{uuid}")))
}

fn content_or_blocks(value: &Value) -> Option<String> {
    let text = content_text(value);
    (!text.trim().is_empty()).then_some(text)
}

/// Dedupe key shared with usage rollups: `msg:request`, `msg:id`, or `uuid:<uuid>`.
pub(crate) fn dedupe_key(record: &Value) -> Option<String> {
    let message_id = record
        .get("message")
        .and_then(|message| str_of(message, "id"))
        .map(str::to_owned);
    let request_id = str_of(record, "requestId").map(str::to_owned);
    if let (Some(message_id), Some(request_id)) = (message_id.clone(), request_id) {
        return Some(format!("{message_id}:{request_id}"));
    }
    if let Some(message_id) = message_id {
        return Some(format!("msg:{message_id}"));
    }
    str_of(record, "uuid").map(|uuid| format!("uuid:{uuid}"))
}

fn messages_from_bytes(bytes: &[u8]) -> Vec<Msg> {
    let mut out = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for record in json_lines(bytes) {
        let timestamp = str_of(&record, "timestamp")
            .and_then(parse_iso_secs)
            .unwrap_or(0);
        let kind = str_of(&record, "type").unwrap_or("");
        if record.get("isSidechain").and_then(Value::as_bool) == Some(true)
            || record.get("isMeta").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let role_is_user = kind == "user";
        if kind != "user" && kind != "assistant" {
            continue;
        }
        if let Some(key) = message_key(&record)
            && !seen.insert(format!("{kind}:{key}"))
        {
            continue;
        }
        let Some(message) = record.get("message") else {
            continue;
        };
        let content = message.get("content");
        let text = content.map(content_text).unwrap_or_default();
        let mut tools = Vec::new();
        if let Some(Value::Array(blocks)) = content {
            for block in blocks {
                if str_of(block, "type") == Some("tool_use") {
                    let name = str_of(block, "name").unwrap_or("tool").to_owned();
                    let detail = block
                        .get("input")
                        .map(|input| title_text(&input.to_string(), 160))
                        .unwrap_or_default();
                    tools.push(ToolNote {
                        id: String::new(),
                        parent: String::new(),
                        name,
                        detail,
                        status: "completed".to_owned(),
                        result: String::new(),
                    });
                }
            }
        }
        if text.trim().is_empty() && tools.is_empty() {
            continue;
        }
        let usage = message.get("usage");
        let input = usage.and_then(|u| u64_of(u, "input_tokens")).unwrap_or(0);
        let output = usage.and_then(|u| u64_of(u, "output_tokens")).unwrap_or(0);
        let cached = usage
            .and_then(|u| u64_of(u, "cache_read_input_tokens"))
            .unwrap_or(0);
        let mut msg = if role_is_user {
            Msg::user(text)
        } else {
            let mut msg = Msg::assistant(text);
            msg.tools = tools;
            msg
        };
        msg.timestamp = timestamp;
        if !role_is_user && input + output + cached > 0 {
            msg.tokens = input + output + cached;
            msg.cached_tokens = cached;
        }
        out.push(msg);
    }
    out
}

/// Re-exported for the usage scanner to reuse line helpers without duplicating field names.
pub(crate) fn assistant_usage(record: &Value) -> Option<(u64, u64, u64, u64, u64)> {
    if str_of(record, "type") != Some("assistant") {
        return None;
    }
    let message = record.get("message")?;
    let usage = message.get("usage")?;
    let input = u64_of(usage, "input_tokens").unwrap_or(0);
    let output = u64_of(usage, "output_tokens").unwrap_or(0);
    let cache_read = u64_of(usage, "cache_read_input_tokens").unwrap_or(0);
    let cache_write = u64_of(usage, "cache_creation_input_tokens").unwrap_or(0);
    if input + output + cache_read + cache_write == 0 {
        return None;
    }
    let cache_write_1h = usage
        .get("cache_creation")
        .and_then(|value| u64_of(value, "ephemeral_1h_input_tokens"))
        .unwrap_or(0)
        .min(cache_write);
    Some((input, output, cache_read, cache_write, cache_write_1h))
}

/// Record fields used by usage rollups.
pub(crate) fn record_identity(record: &Value) -> Option<String> {
    dedupe_key(record)
}

/// Record timestamp in Unix seconds.
pub(crate) fn record_time(record: &Value) -> Option<u64> {
    str_any(record, &["timestamp"]).and_then(parse_iso_secs)
}
