//! Design Mode annotations: persistence per workspace and chat formatting.

use crate::error::IntegrationsError;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::store;
use super::workspace::workspace_key;

const ANNOTATIONS_FILE: &str = "design-annotations.json";
const MAX_ANNOTATIONS_PER_WORKSPACE: usize = 200;
const MAX_URL_CHARS: usize = 4096;
const MAX_SELECTOR_CHARS: usize = 2048;
const MAX_HTML_CHARS: usize = 128 * 1024;
const MAX_CSS_CHARS: usize = 64 * 1024;
const MAX_NOTE_CHARS: usize = 16 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DesignAnnotation {
    pub id: String,
    pub url: String,
    pub selector: String,
    pub html: String,
    pub css: String,
    pub note: String,
    pub created_unix: u64,
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|dur| u64::try_from(dur.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn cap_chars(text: &str, max_chars: usize) -> String {
    lumen_core::textutil::ellipsize(text, max_chars)
}

/// Add a Design Mode annotation for `workspace`.
pub fn add_annotation(
    workspace: &Path,
    data_dir: &Path,
    url: &str,
    selector: &str,
    html: &str,
    css: &str,
    note: &str,
) -> Result<DesignAnnotation, IntegrationsError> {
    let url = url.trim();
    let selector = selector.trim();
    if url.is_empty() {
        return Err("url must not be empty".to_owned().into());
    }
    if selector.is_empty() {
        return Err("selector must not be empty".to_owned().into());
    }
    static ID_COUNTER: AtomicU64 = AtomicU64::new(0);
    let signature = lumen_core::textutil::fnv1a64(format!("{url}|{selector}|{note}").as_bytes());
    let annotation = DesignAnnotation {
        id: format!(
            "ann-{:x}-{:x}-{:x}",
            now_millis(),
            ID_COUNTER.fetch_add(1, Ordering::Relaxed),
            signature & 0xffff_ffff
        ),
        url: cap_chars(url, MAX_URL_CHARS),
        selector: cap_chars(selector, MAX_SELECTOR_CHARS),
        html: cap_chars(html, MAX_HTML_CHARS),
        css: cap_chars(css, MAX_CSS_CHARS),
        note: cap_chars(note, MAX_NOTE_CHARS),
        created_unix: lumen_core::timeutil::now_secs(),
    };
    let path = data_dir.join(ANNOTATIONS_FILE);
    store::update_list(
        &path,
        &workspace_key(workspace),
        |list: &mut Vec<DesignAnnotation>| {
            list.insert(0, annotation.clone());
            list.truncate(MAX_ANNOTATIONS_PER_WORKSPACE);
            ((), true)
        },
    )?;
    Ok(annotation)
}

/// Return all annotations for `workspace`, newest first.
pub fn annotations(
    workspace: &Path,
    data_dir: &Path,
) -> Result<Vec<DesignAnnotation>, IntegrationsError> {
    store::load_list(&data_dir.join(ANNOTATIONS_FILE), &workspace_key(workspace))
}

/// Remove an annotation by id; returns whether anything was removed.
pub fn remove_annotation(
    workspace: &Path,
    data_dir: &Path,
    id: &str,
) -> Result<bool, IntegrationsError> {
    store::update_list(
        &data_dir.join(ANNOTATIONS_FILE),
        &workspace_key(workspace),
        |list: &mut Vec<DesignAnnotation>| {
            let before = list.len();
            list.retain(|annotation| annotation.id != id);
            let removed = list.len() != before;
            (removed, removed)
        },
    )
}

/// Markdown fence longer than any backtick run inside `body`.
fn fenced_block(language: &str, body: &str) -> String {
    let trimmed = body.trim();
    let longest = trimmed
        .split(|ch| ch != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}{language}\n{trimmed}\n{fence}")
}

/// Format one annotation as markdown for chat/agent context.
pub fn format_annotation_for_chat(annotation: &DesignAnnotation) -> String {
    let note = annotation.note.trim();
    let note = if note.is_empty() { "_No note._" } else { note };
    format!(
        "### Design annotation `{}`\n\n- **URL:** {}\n- **Selector:** `{}`\n\n**HTML**\n\n{}\n\n**CSS**\n\n{}\n\n**Note:**\n\n{note}\n",
        annotation.id,
        annotation.url,
        annotation.selector,
        fenced_block("html", &annotation.html),
        fenced_block("css", &annotation.css),
    )
}

/// Format multiple annotations as markdown sections for chat/agent context.
pub fn format_annotations_for_chat(annotations: &[DesignAnnotation]) -> String {
    let mut out = String::new();
    for (index, annotation) in annotations.iter().enumerate() {
        if index > 0 {
            out.push_str("\n---\n\n");
        }
        out.push_str(&format_annotation_for_chat(annotation));
    }
    out
}

#[cfg(test)]
mod tests {}
