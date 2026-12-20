//! Cursor Agent transcripts: `~/.cursor/projects/<slug>/agent-transcripts/<chat-id>/` (JSON or
//! JSONL, plus legacy `events.jsonl`/`transcript.jsonl`/`messages.jsonl`).

use std::fs;
use std::path::Path;

use lumen_core::session::Msg;
use serde_json::Value;

use crate::model::{ScanLimits, SessionMeta, Source, StoreKind};
use crate::scanners::walk_files;
use crate::util::{content_text, json_lines, prompt_title, read_capped, str_of, title_text};

/// Discover Cursor Agent sessions under an explicit home directory.
pub(crate) fn discover(home: &Path, limits: &ScanLimits) -> Vec<SessionMeta> {
    let root = home.join(".cursor").join("projects");
    let files = walk_files(&root, limits.max_entries, limits.max_files, &|path| {
        path.extension()
            .is_some_and(|ext| ext == "jsonl" || ext == "json" || ext == "jsonl")
            && is_transcript_path(path)
    });
    files
        .into_iter()
        .filter_map(|file| parse_meta(&file.path, file.modified, limits))
        .collect()
}

/// Parse a Cursor transcript into Lumen messages.
pub(crate) fn load(meta: &SessionMeta, limits: &ScanLimits) -> Option<Vec<Msg>> {
    let bytes = read_capped(&meta.path, limits.max_file_bytes)?;
    let jsonl = meta.path.extension().is_some_and(|ext| ext == "jsonl");
    Some(messages_from_bytes(&bytes, jsonl))
}

fn is_transcript_path(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    if matches!(name, "events.jsonl" | "transcript.jsonl" | "messages.jsonl") {
        return path
            .parent()
            .and_then(|parent| parent.parent())
            .and_then(|up| up.file_name())
            .and_then(|dir| dir.to_str())
            .is_some_and(|dir| dir == "agent-transcripts");
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    // New layout: <chat-id>/<chat-id>.json[l] under agent-transcripts.
    parent.file_name().and_then(|name| name.to_str())
        == path.file_stem().and_then(|stem| stem.to_str())
        && parent
            .parent()
            .and_then(|up| up.file_name())
            .and_then(|dir| dir.to_str())
            == Some("agent-transcripts")
}

fn parse_meta(path: &Path, modified: u64, limits: &ScanLimits) -> Option<SessionMeta> {
    let bytes = read_capped(path, limits.max_file_bytes)?;
    let records = records_from_bytes(&bytes, path.extension().is_some_and(|ext| ext == "jsonl"));
    let id_from_path = session_id_from_path(path);
    if id_from_path.is_empty() {
        return None;
    }
    let mut title: Option<String> = None;
    let mut model = String::new();
    let mut message_count = 0_usize;
    for record in &records {
        let role = str_of(record, "role").unwrap_or("");
        let content = record_content(record);
        if role == "user" {
            let unwrapped = unwrap_user_content(content);
            if let Some(text) = prompt_title(&unwrapped, limits.max_title_chars) {
                title.get_or_insert(text);
                message_count += 1;
            }
        } else if role == "assistant" {
            if !content.trim().is_empty() {
                message_count += 1;
            }
            if let Some(found) = str_of(record, "model") {
                model = found.to_owned();
            }
        }
    }
    let cwd = cwd_for(path);
    Some(SessionMeta {
        source: Source::Cursor,
        id: id_from_path.clone(),
        title: title.unwrap_or_else(|| title_text(&id_from_path, limits.max_title_chars)),
        cwd,
        path: path.to_path_buf(),
        sqlite_key: None,
        store: StoreKind::File,
        branch: None,
        model,
        created: 0,
        updated: modified,
        message_count,
        tokens: 0,
    })
}

fn session_id_from_path(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    if matches!(name, "events.jsonl" | "transcript.jsonl" | "messages.jsonl") {
        return path
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_owned();
    }
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("")
        .to_owned()
}

fn cwd_for(path: &Path) -> Option<std::path::PathBuf> {
    // <root>/<project-slug>/agent-transcripts/<id>/<file>
    let mut current = path.parent()?;
    for _ in 0..2 {
        current = current.parent()?;
    }
    let slug = current.file_name().and_then(|name| name.to_str())?;
    let decoded = slug.replace('-', "/");
    // Cursor encodes the absolute path; a leading slash becomes a leading dash in the slug.
    if decoded.starts_with('/') {
        Some(std::path::PathBuf::from(decoded))
    } else {
        Some(std::path::PathBuf::from(format!("/{decoded}")))
    }
}

fn records_from_bytes(bytes: &[u8], jsonl: bool) -> Vec<Value> {
    if jsonl {
        return json_lines(bytes).collect();
    }
    if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
        if let Some(items) = value.get("messages").and_then(Value::as_array) {
            return items.clone();
        }
        if let Some(items) = value.get("events").and_then(Value::as_array) {
            return items.clone();
        }
        if value.is_array() {
            return value.as_array().cloned().unwrap_or_default();
        }
        return vec![value];
    }
    // Some `.json` files are JSONL in practice.
    json_lines(bytes).collect()
}

fn record_content(record: &Value) -> String {
    if let Some(message) = record.get("message")
        && let Some(content) = message.get("content").or_else(|| message.get("text"))
    {
        return content_text(content);
    }
    if let Some(content) = record.get("content").or_else(|| record.get("text")) {
        return content_text(content);
    }
    String::new()
}

fn messages_from_bytes(bytes: &[u8], jsonl: bool) -> Vec<Msg> {
    let records = records_from_bytes(bytes, jsonl);
    let mut out = Vec::new();
    for record in records {
        let role = str_of(&record, "role")
            .or_else(|| {
                record
                    .get("message")
                    .and_then(|message| str_of(message, "role"))
            })
            .unwrap_or("");
        if role != "user" && role != "assistant" {
            continue;
        }
        let mut text = record_content(&record);
        if role == "user" {
            text = unwrap_user_content(text);
        }
        if text.trim().is_empty() {
            continue;
        }
        out.push(if role == "user" {
            Msg::user(text)
        } else {
            Msg::assistant(text)
        });
    }
    out
}

fn unwrap_user_content(text: String) -> String {
    let trimmed = text.trim();
    for tag in ["user_query", "user_message"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        if let (Some(start), Some(end)) = (trimmed.find(&open), trimmed.rfind(&close)) {
            let inner = &trimmed[start + open.len()..end];
            if !inner.trim().is_empty() {
                return inner.trim().to_owned();
            }
        }
    }
    trimmed.to_owned()
}

/// Prevent unused-import warnings if the path layout changes.
#[allow(dead_code)]
fn _fs_probe(path: &Path) -> bool {
    fs::metadata(path).is_ok()
}
