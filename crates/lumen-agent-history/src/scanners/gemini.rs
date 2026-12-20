//! Gemini CLI chats: `~/.gemini/tmp/<project>/chats/session-*.json` (older) and `.jsonl` (current).

use std::fs;
use std::path::Path;

use lumen_core::session::Msg;
use serde_json::Value;

use crate::model::{ScanLimits, SessionMeta, Source, StoreKind};
use crate::scanners::walk_files;
use crate::util::{
    content_text, json_lines, parse_iso_secs, prompt_title, read_capped, str_of, title_text, u64_of,
};

/// Discover Gemini CLI sessions under an explicit home directory.
pub(crate) fn discover(home: &Path, limits: &ScanLimits) -> Vec<SessionMeta> {
    let root = home.join(".gemini").join("tmp");
    let files = walk_files(&root, limits.max_entries, limits.max_files, &|path| {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return false;
        };
        name.starts_with("session-")
            && (path.extension().is_some_and(|ext| ext == "json")
                || path.extension().is_some_and(|ext| ext == "jsonl"))
    });
    files
        .into_iter()
        .filter_map(|file| parse_meta(&file.path, file.modified, limits))
        .collect()
}

/// Parse a Gemini chat document into Lumen messages.
pub(crate) fn load(meta: &SessionMeta, limits: &ScanLimits) -> Option<Vec<Msg>> {
    let bytes = read_capped(&meta.path, limits.max_file_bytes)?;
    let records = records_from_bytes(
        &bytes,
        meta.path.extension().is_some_and(|ext| ext == "jsonl"),
    );
    let mut out = Vec::new();
    for record in records {
        let role = str_of(&record, "type")
            .or_else(|| str_of(&record, "role"))
            .unwrap_or("");
        let is_user = matches!(role, "user" | "human");
        let is_assistant = matches!(role, "gemini" | "model" | "assistant");
        if !is_user && !is_assistant {
            continue;
        }
        let text = record.get("content").map(content_text).unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }
        let mut msg = if is_user {
            Msg::user(text)
        } else {
            Msg::assistant(text)
        };
        msg.timestamp = str_of(&record, "timestamp")
            .and_then(parse_iso_secs)
            .unwrap_or(0);
        if let Some(tokens) = record.get("tokens") {
            let total = u64_of(tokens, "total").unwrap_or(0);
            msg.tokens = total;
        }
        out.push(msg);
    }
    Some(out)
}

fn records_from_bytes(bytes: &[u8], jsonl: bool) -> Vec<Value> {
    if !jsonl {
        if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
            return value
                .get("messages")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
        }
        return Vec::new();
    }
    let mut messages: Vec<Value> = Vec::new();
    for line in json_lines(bytes) {
        if let Some(set) = line.get("$set") {
            if let Some(Value::Array(items)) = set.get("messages") {
                messages = items.clone();
            }
            continue;
        }
        if let Some(rewind) = str_of(&line, "$rewindTo") {
            if let Some(index) = messages
                .iter()
                .position(|message| str_of(message, "id") == Some(rewind))
            {
                messages.truncate(index);
            }
            continue;
        }
        if line.get("id").is_some() && (line.get("type").is_some() || line.get("role").is_some()) {
            messages.push(line);
        }
    }
    messages
}

fn parse_meta(path: &Path, modified: u64, limits: &ScanLimits) -> Option<SessionMeta> {
    let bytes = read_capped(path, limits.max_file_bytes)?;
    let jsonl = path.extension().is_some_and(|ext| ext == "jsonl");
    let mut session_id = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("")
        .to_owned();
    let mut created = 0_u64;
    let mut updated = modified;
    let mut title: Option<String> = None;
    let mut model = String::new();
    let mut message_count = 0_usize;
    let mut tokens = 0_u64;

    if !jsonl {
        if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
            if let Some(id) = str_of(&value, "sessionId") {
                session_id = id.to_owned();
            }
            created = str_of(&value, "startTime")
                .and_then(parse_iso_secs)
                .unwrap_or(0);
            updated = str_of(&value, "lastUpdated")
                .and_then(parse_iso_secs)
                .unwrap_or(modified)
                .max(modified);
            for message in records_from_bytes(&bytes, false) {
                consume_message(
                    &message,
                    limits,
                    &mut title,
                    &mut model,
                    &mut message_count,
                    &mut tokens,
                );
            }
        }
    } else {
        for line in json_lines(&bytes) {
            if let Some(set) = line.get("$set") {
                updated = str_of(set, "lastUpdated")
                    .and_then(parse_iso_secs)
                    .unwrap_or(updated);
                if let Some(Value::Array(items)) = set.get("messages") {
                    for message in items {
                        consume_message(
                            message,
                            limits,
                            &mut title,
                            &mut model,
                            &mut message_count,
                            &mut tokens,
                        );
                    }
                }
                continue;
            }
            if let Some(stamp) = str_of(&line, "timestamp").and_then(parse_iso_secs) {
                if created == 0 || stamp < created {
                    created = stamp;
                }
                updated = updated.max(stamp);
            }
            if let Some(id) = str_of(&line, "sessionId") {
                session_id = id.to_owned();
            }
            consume_message(
                &line,
                limits,
                &mut title,
                &mut model,
                &mut message_count,
                &mut tokens,
            );
        }
    }
    let _ = fs::metadata(path);
    let title = title.unwrap_or_else(|| title_text(&session_id, limits.max_title_chars));
    Some(SessionMeta {
        source: Source::Gemini,
        id: session_id,
        title,
        cwd: None,
        path: path.to_path_buf(),
        sqlite_key: None,
        store: StoreKind::File,
        branch: None,
        model,
        created,
        updated,
        message_count,
        tokens,
    })
}

fn consume_message(
    message: &Value,
    limits: &ScanLimits,
    title: &mut Option<String>,
    model: &mut String,
    message_count: &mut usize,
    tokens: &mut u64,
) {
    let role = str_of(message, "type")
        .or_else(|| str_of(message, "role"))
        .unwrap_or("");
    let is_user = matches!(role, "user" | "human");
    let is_assistant = matches!(role, "gemini" | "model" | "assistant");
    if !is_user && !is_assistant {
        return;
    }
    let text = message.get("content").map(content_text).unwrap_or_default();
    if is_user {
        if let Some(found) = prompt_title(&text, limits.max_title_chars) {
            title.get_or_insert(found);
            *message_count += 1;
        }
    } else if !text.trim().is_empty() {
        *message_count += 1;
        if let Some(found) = str_of(message, "model") {
            *model = found.to_owned();
        }
        if let Some(tokens_value) = message.get("tokens") {
            *tokens += u64_of(tokens_value, "total").unwrap_or(0);
        }
    }
}
