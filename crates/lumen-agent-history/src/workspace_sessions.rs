//! Existing Claude and Codex sessions for a workspace: their prompt, model, usage and the
//! arguments that resume them in a terminal tab.
//!
//! Scanning reads session files written by the CLIs themselves:
//! - Claude: `~/.claude/projects/<encoded cwd>/<session-id>.jsonl`
//! - Codex: `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` (and `archived_sessions`), whose first
//!   record carries the working directory.
//!
//! Everything here is bounded and runs on a worker: at most a few dozen files are parsed and
//! each file is read up to a cap, so a huge transcript cannot stall a frame.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Deserialize;

/// Sessions listed per agent.
const MAX_SESSIONS_PER_AGENT: usize = 12;
/// Bytes read from one session file while parsing usage and prompt.
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// Bytes read from a Codex rollout head to find its `session_meta`.
const MAX_HEAD_BYTES: u64 = 256 * 1024;
/// Codex rollout files examined per scan, newest first.
const MAX_CODEX_FILES: usize = 300;
/// Directory entries walked while looking for Codex rollouts.
const MAX_WALK_ENTRIES: usize = 6_000;
/// Longest prompt kept as a session title (chars).
const MAX_TITLE_CHARS: usize = 120;

/// The id and display name of every agent whose sessions are scanned here.
const AGENT_NAMES: [(&str, &str); 2] = [("claude", "Claude"), ("codex", "Codex")];

/// A resumable session of an external CLI agent in the current workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSessionEntry {
    /// `"claude"` or `"codex"`.
    pub agent: &'static str,
    /// Provider session id passed to the resume command.
    pub id: String,
    /// First user prompt of the session, shortened.
    pub title: String,
    /// Last write time of the session file, Unix seconds.
    pub updated: u64,
    /// Total tokens recorded by the session.
    pub tokens: u64,
    /// Last model seen in the session, when it records one.
    pub model: String,
    /// The newest thing either side said, shortened.
    pub preview: String,
}

impl AgentSessionEntry {
    /// Display name of the agent owning this session.
    pub fn agent_name(&self) -> &'static str {
        AGENT_NAMES
            .iter()
            .find(|(id, _)| *id == self.agent)
            .map_or("Agent", |(_, name)| *name)
    }
}

/// Folder name Claude uses for `workspace`: every non-alphanumeric character becomes `-`.
pub fn claude_project_slug(workspace: &Path) -> String {
    let text = workspace.to_string_lossy();
    let trimmed = text.trim_end_matches(std::path::is_separator);
    trimmed
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect()
}

fn modified_secs(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read_bytes_capped(path: &Path, cap: u64) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(cap).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn shorten_title(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    lumen_common::text::truncate_chars(&collapsed, MAX_TITLE_CHARS, "\u{2026}")
}

fn useful_prompt(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.starts_with('<') {
        return None;
    }
    Some(shorten_title(trimmed))
}

/// Claude JSONL records (only the fields used here).
#[derive(Deserialize)]
struct ClaudeLine {
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(rename = "isSidechain")]
    is_sidechain: Option<bool>,
    message: Option<ClaudeMessage>,
}

#[derive(Deserialize)]
struct ClaudeMessage {
    role: Option<String>,
    content: Option<serde_json::Value>,
    model: Option<String>,
    usage: Option<ClaudeUsage>,
}

#[derive(Default, Deserialize)]
struct ClaudeUsage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
}

fn claude_content_text(content: &serde_json::Value) -> Option<String> {
    match content {
        serde_json::Value::String(text) => Some(text.clone()),
        serde_json::Value::Array(parts) => {
            for part in parts {
                let kind = part.get("type").and_then(serde_json::Value::as_str);
                if kind == Some("tool_result") {
                    return None;
                }
                if let Some(text) = part.get("text").and_then(serde_json::Value::as_str) {
                    return Some(text.to_owned());
                }
            }
            None
        }
        _ => None,
    }
}

fn parse_claude_session(path: &Path, id: String, updated: u64) -> Option<AgentSessionEntry> {
    let bytes = read_bytes_capped(path, MAX_FILE_BYTES)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut title = String::new();
    let mut model = String::new();
    let mut tokens = 0_u64;
    let mut preview = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_str::<ClaudeLine>(line) else {
            continue;
        };
        let Some(message) = record.message else {
            continue;
        };
        let role = message.role.as_deref().or(record.kind.as_deref());
        if !record.is_sidechain.unwrap_or(false)
            && let Some(text) = message.content.as_ref().and_then(claude_content_text)
            && let Some(said) = useful_prompt(&text)
        {
            preview = said;
        }
        if role == Some("assistant") {
            if let Some(usage) = message.usage {
                tokens = tokens
                    .saturating_add(usage.input_tokens.unwrap_or(0))
                    .saturating_add(usage.cache_creation_input_tokens.unwrap_or(0))
                    .saturating_add(usage.cache_read_input_tokens.unwrap_or(0))
                    .saturating_add(usage.output_tokens.unwrap_or(0));
            }
            if let Some(name) = message.model
                && !name.is_empty()
            {
                model = name;
            }
        } else if role == Some("user")
            && title.is_empty()
            && !record.is_sidechain.unwrap_or(false)
            && let Some(content) = message.content.as_ref()
            && let Some(text) = claude_content_text(content)
            && let Some(prompt) = useful_prompt(&text)
        {
            title = prompt;
        }
    }
    if title.is_empty() {
        title = "Untitled session".into();
    }
    Some(AgentSessionEntry {
        agent: "claude",
        id,
        title,
        updated,
        tokens,
        model,
        preview,
    })
}

fn claude_sessions(home: &Path, workspace: &Path) -> Vec<AgentSessionEntry> {
    let projects = home.join(".claude").join("projects");
    let mut slugs = Vec::new();
    for candidate in [
        workspace.to_path_buf(),
        lumen_common::paths::canonicalize(workspace).unwrap_or_default(),
    ] {
        if candidate.as_os_str().is_empty() {
            continue;
        }
        let slug = claude_project_slug(&candidate);
        if !slug.is_empty() && !slugs.contains(&slug) {
            slugs.push(slug);
        }
    }
    let mut entries = Vec::new();
    for slug in slugs {
        let Ok(read) = fs::read_dir(projects.join(&slug)) else {
            continue;
        };
        let mut files: Vec<(u64, PathBuf, String)> = Vec::new();
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
                continue;
            }
            let Some(stem) = path
                .file_stem()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            files.push((modified_secs(&meta), path, stem));
        }
        files.sort_by_key(|(updated, ..)| std::cmp::Reverse(*updated));
        for (updated, path, id) in files.into_iter().take(MAX_SESSIONS_PER_AGENT) {
            if entries
                .iter()
                .any(|entry: &AgentSessionEntry| entry.id == id)
            {
                continue;
            }
            if let Some(session) = parse_claude_session(&path, id, updated) {
                entries.push(session);
            }
        }
    }
    entries
}

fn collect_codex_files(
    dir: &Path,
    depth: usize,
    out: &mut Vec<(u64, PathBuf)>,
    budget: &mut usize,
) {
    if depth > 5 || *budget == 0 {
        return;
    }
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            collect_codex_files(&path, depth + 1, out, budget);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("jsonl") {
            out.push((modified_secs(&meta), path));
        }
    }
}

fn same_workspace(session_cwd: &str, workspace: &str, canonical: Option<&str>) -> bool {
    // Windows paths ignore ASCII case and take either separator; agents record what they got.
    let normalize = |value: &str| {
        let value = value.trim_end_matches(std::path::is_separator);
        if cfg!(windows) {
            value.replace('/', "\\").to_ascii_lowercase()
        } else {
            value.to_owned()
        }
    };
    let session = normalize(session_cwd);
    if session.is_empty() {
        return false;
    }
    session == normalize(workspace) || canonical.is_some_and(|path| session == normalize(path))
}

fn codex_head_meta(path: &Path) -> Option<(String, String)> {
    let bytes = read_bytes_capped(path, MAX_HEAD_BYTES)?;
    let text = String::from_utf8_lossy(&bytes);
    let first = text.lines().find(|line| !line.trim().is_empty())?;
    let value: serde_json::Value = serde_json::from_str(first).ok()?;
    if value.get("type").and_then(serde_json::Value::as_str) != Some("session_meta") {
        return None;
    }
    let payload = value.get("payload")?;
    let cwd = payload
        .get("cwd")
        .and_then(serde_json::Value::as_str)?
        .to_owned();
    let id = payload
        .get("id")
        .or_else(|| payload.get("session_id"))
        .and_then(serde_json::Value::as_str)?
        .to_owned();
    Some((id, cwd))
}

fn codex_user_text(payload: &serde_json::Value) -> Option<String> {
    if payload.get("type").and_then(serde_json::Value::as_str) != Some("message")
        || payload.get("role").and_then(serde_json::Value::as_str) != Some("user")
    {
        return None;
    }
    let content = payload.get("content")?.as_array()?;
    for part in content {
        let text = part.get("text").and_then(serde_json::Value::as_str)?;
        if text.trim_start().starts_with('<') {
            continue;
        }
        return Some(text.to_owned());
    }
    None
}

/// Text of a message from either side of a Codex rollout.
fn codex_said(payload: &serde_json::Value) -> Option<String> {
    if payload.get("type").and_then(serde_json::Value::as_str) != Some("message") {
        return None;
    }
    let content = payload.get("content")?.as_array()?;
    content
        .iter()
        .filter_map(|part| part.get("text").and_then(serde_json::Value::as_str))
        .find(|text| !text.trim_start().starts_with('<'))
        .map(str::to_owned)
}

/// Token count in a usage object: `total_tokens`, else input plus output.
fn usage_total(usage: &serde_json::Value) -> u64 {
    usage
        .get("total_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_else(|| {
            usage
                .get("input_tokens")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
                .saturating_add(
                    usage
                        .get("output_tokens")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(0),
                )
        })
}

fn parse_codex_session(path: &Path, id: String, updated: u64) -> Option<AgentSessionEntry> {
    let bytes = read_bytes_capped(path, MAX_FILE_BYTES)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut title = String::new();
    let mut model = String::new();
    let mut cumulative_tokens = 0_u64;
    let mut summed_tokens = 0_u64;
    let mut preview = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(payload) = record.get("payload") else {
            continue;
        };
        let kind = record
            .get("type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        match kind {
            "turn_context" => {
                if let Some(name) = payload.get("model").and_then(serde_json::Value::as_str)
                    && !name.is_empty()
                {
                    model = name.to_owned();
                }
            }
            "event_msg" => {
                if payload.get("type").and_then(serde_json::Value::as_str) == Some("token_count")
                    && let Some(info) = payload.get("info")
                    && let Some(total) = info.get("total_token_usage")
                {
                    cumulative_tokens = cumulative_tokens.max(usage_total(total));
                }
                if payload.get("type").and_then(serde_json::Value::as_str) == Some("user_message")
                    && title.is_empty()
                    && let Some(message) =
                        payload.get("message").and_then(serde_json::Value::as_str)
                    && let Some(prompt) = useful_prompt(message)
                {
                    title = prompt;
                }
            }
            "token_usage_record" => {
                if let Some(usage) = payload.get("usage") {
                    summed_tokens = summed_tokens.saturating_add(usage_total(usage));
                }
            }
            "response_item" => {
                if let Some(text) = codex_said(payload)
                    && let Some(said) = useful_prompt(&text)
                {
                    preview = said;
                }
                if title.is_empty()
                    && let Some(text) = codex_user_text(payload)
                    && let Some(prompt) = useful_prompt(&text)
                {
                    title = prompt;
                }
            }
            _ => {}
        }
    }
    if title.is_empty() {
        title = "Untitled session".into();
    }
    Some(AgentSessionEntry {
        agent: "codex",
        id,
        title,
        updated,
        tokens: cumulative_tokens.max(summed_tokens),
        model,
        preview,
    })
}

fn codex_sessions(home: &Path, workspace: &Path) -> Vec<AgentSessionEntry> {
    let codex_home = home.join(".codex");
    let mut files: Vec<(u64, PathBuf)> = Vec::new();
    let mut budget = MAX_WALK_ENTRIES;
    for dir in [
        codex_home.join("sessions"),
        codex_home.join("archived_sessions"),
    ] {
        collect_codex_files(&dir, 0, &mut files, &mut budget);
    }
    files.sort_by_key(|(updated, ..)| std::cmp::Reverse(*updated));
    let workspace_text = workspace.to_string_lossy();
    let canonical = lumen_common::paths::canonicalize(workspace)
        .ok()
        .map(|path| path.to_string_lossy().into_owned());
    let mut entries = Vec::new();
    for (updated, path) in files.into_iter().take(MAX_CODEX_FILES) {
        let Some((id, cwd)) = codex_head_meta(&path) else {
            continue;
        };
        if !same_workspace(&cwd, &workspace_text, canonical.as_deref()) {
            continue;
        }
        if let Some(session) = parse_codex_session(&path, id, updated) {
            entries.push(session);
        }
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.updated));
    entries.truncate(MAX_SESSIONS_PER_AGENT);
    entries
}

/// Claude and Codex sessions whose working directory is `workspace`, newest first per agent.
pub fn discover_agent_sessions(home: &Path, workspace: &Path) -> Vec<AgentSessionEntry> {
    let mut entries = claude_sessions(home, workspace);
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.updated));
    entries.truncate(MAX_SESSIONS_PER_AGENT);
    let mut codex = codex_sessions(home, workspace);
    entries.append(&mut codex);
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-agent-sessions", tag)
    }

    /// `path` as a JSON string, the way Codex writes it: Windows separators need escaping.
    fn json_path(path: &Path) -> String {
        serde_json::Value::from(path.to_string_lossy()).to_string()
    }

    #[test]
    fn claude_slug_matches_the_projects_folder_encoding() {
        assert_eq!(
            claude_project_slug(Path::new("/Users/me/work/app")),
            "-Users-me-work-app"
        );
        assert_eq!(
            claude_project_slug(Path::new("/Users/me/my.app/")),
            "-Users-me-my-app"
        );
    }

    #[test]
    fn claude_and_codex_sessions_for_the_workspace_are_listed_with_usage_and_resume_args() {
        let root = temp_dir("list");
        let home = root.join("home");
        let workspace = root.join("work");
        let other = root.join("other");
        fs::create_dir_all(&workspace).expect("workspace");
        fs::create_dir_all(&other).expect("other");

        let claude_dir = home
            .join(".claude/projects")
            .join(claude_project_slug(&workspace));
        fs::create_dir_all(&claude_dir).expect("claude dir");
        let claude_file = claude_dir.join("sess-claude-1.jsonl");
        fs::write(
            &claude_file,
            concat!(
                "{\"type\":\"user\",\"isSidechain\":false,\"message\":{\"role\":\"user\",\"content\":\"Fix the login bug\"}}\n",
                "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-sonnet-4\",\"content\":[{\"type\":\"text\",\"text\":\"done\"}],\"usage\":{\"input_tokens\":10,\"cache_creation_input_tokens\":100,\"cache_read_input_tokens\":50,\"output_tokens\":20}}}\n"
            ),
        )
        .expect("write claude");
        // Another workspace's folder must not leak in.
        let other_claude = home
            .join(".claude/projects")
            .join(claude_project_slug(&other));
        fs::create_dir_all(&other_claude).expect("other claude");
        fs::write(
            other_claude.join("sess-other.jsonl"),
            "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"Other project\"}}\n",
        )
        .expect("write other");

        let codex_day = home.join(".codex/sessions/2026/12/18");
        fs::create_dir_all(&codex_day).expect("codex dir");
        let meta = format!(
            "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"sess-codex-1\",\"cwd\":{}}}}}\n",
            json_path(&workspace)
        );
        fs::write(
            codex_day.join("rollout-2026-12-18T10-00-00-sess-codex-1.jsonl"),
            format!(
                "{meta}{}\n{}\n{}\n",
                "{\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"<environment_context>skip</environment_context>\"}]}}",
                "{\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Add tests\"}]}}",
                "{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"total_token_usage\":{\"input_tokens\":400,\"output_tokens\":50,\"total_tokens\":450}}}}\n{\"type\":\"turn_context\",\"payload\":{\"model\":\"gpt-5-codex\"}}"
            ),
        )
        .expect("write codex");
        // A rollout for another directory must be skipped.
        let foreign_meta = format!(
            "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"sess-other\",\"cwd\":{}}}}}\n",
            json_path(&other)
        );
        fs::write(
            codex_day.join("rollout-2026-12-18T11-00-00-sess-other.jsonl"),
            foreign_meta,
        )
        .expect("write foreign rollout");

        let sessions = discover_agent_sessions(&home, &workspace);
        assert_eq!(sessions.len(), 2);
        let claude = sessions
            .iter()
            .find(|entry| entry.agent == "claude")
            .expect("claude session");
        assert_eq!(claude.id, "sess-claude-1");
        assert_eq!(claude.title, "Fix the login bug");
        assert_eq!(claude.preview, "done");
        assert_eq!(claude.tokens, 180);
        assert_eq!(claude.model, "claude-sonnet-4");
        let codex = sessions
            .iter()
            .find(|entry| entry.agent == "codex")
            .expect("codex session");
        assert_eq!(codex.id, "sess-codex-1");
        assert_eq!(codex.title, "Add tests");
        assert_eq!(codex.tokens, 450);
        assert_eq!(codex.model, "gpt-5-codex");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn every_scanned_agent_has_a_name() {
        for (id, name) in AGENT_NAMES {
            let entry = AgentSessionEntry {
                agent: id,
                id: String::new(),
                title: String::new(),
                updated: 0,
                tokens: 0,
                model: String::new(),
                preview: String::new(),
            };
            assert!(!name.is_empty());
            assert_eq!(entry.agent_name(), name);
        }
    }
}
