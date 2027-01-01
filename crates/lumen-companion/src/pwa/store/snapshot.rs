//! The desktop-written state snapshot (`companion-state.json`) served to paired phones.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use lumen_common::visible::{reveal, reveal_prose};
use serde_json::Value;

use super::MAX_STATE_BYTES;
use super::fsio::read_capped;

const STATE_FILE: &str = lumen_core::paths::COMPANION_STATE_FILE;

/// The snapshot re-serialised as compact JSON, or `None` when it is missing, oversized or not
/// valid JSON (callers fall back to a default state).
pub(crate) fn state_body(data_dir: &Path) -> Option<Vec<u8>> {
    let bytes = read_capped(&data_dir.join(STATE_FILE), MAX_STATE_BYTES)?;
    let mut value: Value = serde_json::from_slice(&bytes).ok()?;
    super::attention::merge(data_dir, &mut value);
    mark_answered(data_dir, &mut value);
    redact_approvals(&mut value);
    offer_content(data_dir, &mut value);
    enrich(data_dir, &mut value);
    warn_of_certificate(data_dir, &mut value);
    serde_json::to_vec(&value).ok()
}

/// The ids of every request the computer says it waits on, or `None` when it has said nothing
/// (no readable snapshot).
pub(crate) fn waiting_ids(data_dir: &Path) -> Option<Vec<u64>> {
    // Exactly what the phones are shown.
    let value: Value = serde_json::from_slice(&state_body(data_dir)?).ok()?;
    Some(
        value
            .get("approvals")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|approval| approval.get("id")?.as_u64())
            .collect(),
    )
}

/// Take answered requests off the pending list and say how the recent ones ended, so every
/// phone shows the same outcome as soon as one surface answered.
fn mark_answered(data_dir: &Path, state: &mut Value) {
    let (recent, answered) = super::approvals::recent_answers(data_dir);
    let Some(state) = state.as_object_mut() else {
        return;
    };
    if let Some(approvals) = state.get_mut("approvals").and_then(Value::as_array_mut) {
        approvals.retain(|approval| {
            approval
                .get("id")
                .and_then(Value::as_u64)
                .is_none_or(|id| !answered.contains(&id))
        });
    }
    if !recent.is_empty()
        && let Ok(recent) = serde_json::to_value(recent)
    {
        state.insert("resolved".to_owned(), recent);
    }
}

/// Longest request text a card can be read through, as on the computer.
const DETAIL_BYTES: usize = 256 * 1024;

/// Mask credentials in what a pending tool call would do, and show its hidden and
/// direction-changing characters as the desktop does. A call on a credential file shows its
/// first line only, and a private key is never shown.
fn redact_approvals(state: &mut Value) {
    let Some(approvals) = state.get_mut("approvals").and_then(Value::as_array_mut) else {
        return;
    };
    for approval in approvals.iter_mut().filter_map(Value::as_object_mut) {
        let text = |key: &str| {
            approval
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let (mut detail, diff) = (text("detail"), text("diff"));
        // A bot's or worker's words too long to show whole, as the computer's own card judges.
        if detail.len() > DETAIL_BYTES {
            detail.truncate(detail.floor_char_boundary(DETAIL_BYTES));
            approval.insert("hidden".to_owned(), Value::from(true));
        }
        let first = detail.lines().next().unwrap_or_default();
        let key_material = [&detail, &diff]
            .iter()
            .any(|part| part.contains("PRIVATE KEY-----"));
        let blocked = key_material || crate::pwa::api::names_secret_file(first);
        // Something the computer shows and the phone does not: no approval from here.
        if blocked && (detail.lines().nth(1).is_some() || !diff.is_empty()) {
            approval.insert("hidden".to_owned(), Value::from(true));
        }
        if blocked {
            detail = first.to_owned();
        }
        let detail = lumen_share::redact_text(&detail, None).0;
        approval.insert("detail".to_owned(), Value::from(reveal(&detail)));
        if let Some(Value::String(tool)) = approval.get_mut("tool") {
            *tool = reveal(tool).into_owned();
        }
        // Model-written words shown beside the field or the steps.
        for key in [
            "reason",
            "instructions",
            "title",
            "headline",
            "risk",
            "why",
            "reach",
            "unknown",
        ] {
            if let Some(Value::String(words)) = approval.get_mut(key) {
                *words = reveal_prose(&lumen_share::redact_text(words, None).0).into_owned();
            }
        }
        // The label starts with the words of the subagent's task.
        if let Some(Value::String(label)) = approval.get_mut("subagent") {
            *label = reveal_prose(&lumen_share::redact_text(label, None).0).into_owned();
        }
        if blocked {
            approval.remove("diff");
            approval.insert("blocked".to_owned(), Value::from(!diff.is_empty()));
        } else if !diff.is_empty() {
            let diff = lumen_share::redact_text(&diff, None).0;
            approval.insert("diff".to_owned(), Value::from(reveal(&diff)));
        }
    }
}

/// The whole diff of request `id` as a phone may read it: credentials masked and hidden
/// characters shown. `None` when none is kept, or it holds a private key.
pub(crate) fn readable_content(data_dir: &Path, id: u64) -> Option<String> {
    let text = super::content::approval_content(data_dir, id)?;
    if text.contains("PRIVATE KEY-----") {
        return None;
    }
    Some(reveal(&lumen_share::redact_text(&text, None).0).into_owned())
}

/// Mark each request whose diff was cut with whether the rest can be read from here.
fn offer_content(data_dir: &Path, state: &mut Value) {
    let Some(approvals) = state.get_mut("approvals").and_then(Value::as_array_mut) else {
        return;
    };
    for approval in approvals.iter_mut().filter_map(Value::as_object_mut) {
        if approval.get("diff_truncated").and_then(Value::as_bool) != Some(true)
            || approval.contains_key("hidden")
        {
            continue;
        }
        let kept = approval
            .get("id")
            .and_then(Value::as_u64)
            .is_some_and(|id| readable_content(data_dir, id).is_some());
        let key = if kept { "content" } else { "hidden" };
        approval.insert(key.to_owned(), Value::from(true));
    }
}

/// With a `tailscale cert` certificate, say when it expires if it could not be renewed; `null`
/// clears what a phone already shows.
fn warn_of_certificate(data_dir: &Path, state: &mut Value) {
    if !crate::tailscale::has_cert(data_dir) {
        return;
    }
    let Some(state) = state.as_object_mut() else {
        return;
    };
    let warning = crate::pwa::tailscale_cert::failed_renewal(data_dir).map_or(
        Value::Null,
        |expires| serde_json::json!({ "expires": expires }),
    );
    state.insert("cert_warning".to_owned(), warning);
}

/// Longest last-message preview put on a session row, in characters.
const PREVIEW_CHARS: usize = 140;

/// Add what a session row shows and the desktop's snapshot lacks: the last message and the
/// workspace's branch, plus the model in use.
fn enrich(data_dir: &Path, state: &mut Value) {
    if state.get("sessions").and_then(Value::as_array).is_none() {
        return;
    }
    let stored = stored(data_dir).unwrap_or_default();
    if let Some(model) = &stored.model
        && let Some(object) = state.as_object_mut()
    {
        object.insert("model".to_owned(), Value::from(model.clone()));
    }
    let mut branches: HashMap<String, Option<String>> = HashMap::new();
    let Some(sessions) = state.get_mut("sessions").and_then(Value::as_array_mut) else {
        return;
    };
    for session in sessions {
        let Some(object) = session.as_object_mut() else {
            continue;
        };
        if let Some(preview) = object
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| stored.previews.get(id))
        {
            object.insert("preview".to_owned(), Value::from(preview.clone()));
        }
        let Some(workspace) = object.get("workspace").and_then(Value::as_str) else {
            continue;
        };
        let branch = branches
            .entry(workspace.to_owned())
            .or_insert_with(|| branch_of(Path::new(workspace)));
        if let Some(branch) = branch.clone() {
            object.insert("branch".to_owned(), Value::from(branch));
        }
    }
}

/// `sessions.json` as last read, with what the session rows take from it.
#[derive(Default)]
pub(crate) struct Sessions {
    pub(crate) value: Value,
    model: Option<String>,
    previews: HashMap<String, String>,
}

type StoredCache = Option<(PathBuf, SystemTime, u64, Arc<Sessions>)>;

/// The stored sessions, parsed again only when the file changed: phones ask for the state and the
/// followed transcript every few seconds.
pub(crate) fn stored(data_dir: &Path) -> Option<Arc<Sessions>> {
    static CACHE: Mutex<StoredCache> = Mutex::new(None);
    let path = data_dir.join(lumen_core::paths::SESSIONS_FILE);
    let meta = std::fs::metadata(&path).ok()?;
    let stamp = (
        meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        meta.len(),
    );
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((cached, modified, len, sessions)) = cache.as_ref()
        && *cached == path
        && (*modified, *len) == stamp
    {
        return Some(Arc::clone(sessions));
    }
    let sessions = Arc::new(parse_stored(&path)?);
    *cache = Some((path, stamp.0, stamp.1, Arc::clone(&sessions)));
    Some(sessions)
}

fn parse_stored(path: &Path) -> Option<Sessions> {
    let value: Value = serde_json::from_slice(&read_capped(path, MAX_STATE_BYTES)?).ok()?;
    let previews = value
        .get("sessions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|session| {
            let id = session.get("id")?.as_str()?;
            let text = session
                .get("messages")?
                .as_array()?
                .iter()
                .rev()
                .filter_map(|message| message.get("text")?.as_str())
                .find(|text| !text.trim().is_empty())?;
            Some((id.to_owned(), preview_of(text)))
        })
        .collect();
    let model = value
        .get("model")
        .and_then(Value::as_str)
        .filter(|model| !model.is_empty())
        .map(str::to_owned);
    Some(Sessions {
        value,
        model,
        previews,
    })
}

#[cfg(test)]
mod summary_tests {
    #[test]
    fn the_summary_reaches_the_phone_masked_and_revealed() {
        let mut state = serde_json::json!({"approvals": [{
            "id": 1, "tool": "write_file", "detail": "write_file a",
            "headline": "Edits a\u{202e}b", "undo": "files", "why": "Asks first.",
            "reason": "token ghp_0123456789abcdefghijklmnopqrstuvwxyz",
        }]});
        super::redact_approvals(&mut state);
        let card = &state["approvals"][0];
        let headline = card["headline"].as_str().unwrap_or_default();
        assert!(
            headline.starts_with("Edits a") && !headline.contains('\u{202e}'),
            "{card}"
        );
        assert_eq!(card["undo"], "files");
        assert_eq!(card["why"], "Asks first.");
        assert!(!card["reason"].to_string().contains("ghp_0123"), "{card}");
    }
}

#[cfg(test)]
mod preview_tests {
    #[test]
    fn links_read_as_their_label() {
        assert_eq!(
            super::preview_of("See [the docs](https://x.invalid/a) and ![a plot](p.png)."),
            "See the docs and a plot."
        );
        assert_eq!(
            super::preview_of("See [the docs](https://x.inv"),
            "See the docs"
        );
        assert_eq!(super::preview_of("a](b) [c]"), "a](b) [c]");
    }
}

/// `[label](target)` and `![alt](target)` read as their label. A link the text breaks off inside
/// its target keeps the label too.
fn link_labels(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, link)) = rest.split_once("](") {
        let Some((head, label)) = before.rsplit_once('[') else {
            out.push_str(before);
            out.push_str("](");
            rest = link;
            continue;
        };
        out.push_str(head.strip_suffix('!').unwrap_or(head));
        out.push_str(label);
        rest = link.split_once(')').map_or("", |(_target, after)| after);
    }
    out.push_str(rest);
    out
}

/// One line of plain text: Markdown marks dropped, white space collapsed.
fn preview_of(text: &str) -> String {
    let mut out = String::new();
    let text = link_labels(text);
    let words = text
        .split_whitespace()
        .filter(|word| !word.chars().all(|c| "#>*-`|".contains(c)));
    for word in words {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(word.chars().filter(|c| !matches!(c, '*' | '`')));
        if out.chars().count() >= PREVIEW_CHARS {
            break;
        }
    }
    out.chars().take(PREVIEW_CHARS).collect()
}

/// The checked-out branch of a workspace, read from its `HEAD` without running git.
fn branch_of(workspace: &Path) -> Option<String> {
    let mut git = workspace.join(".git");
    if git.is_file() {
        // A linked worktree points at its own git directory.
        let pointer = read_capped(&git, 4096)?;
        let pointer = String::from_utf8(pointer).ok()?;
        git = workspace.join(pointer.trim().strip_prefix("gitdir:")?.trim());
    }
    let head = String::from_utf8(read_capped(&git.join("HEAD"), 4096)?).ok()?;
    head.trim()
        .strip_prefix("ref: refs/heads/")
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> Result<crate::test_dir::TestDir, String> {
        crate::test_dir::TestDir::new(&format!("snapshot-{tag}"))
    }

    #[test]
    fn valid_snapshot_is_compacted_and_invalid_is_none() -> Result<(), String> {
        let dir = scratch("body")?;
        assert_eq!(state_body(&dir), None, "missing file");
        std::fs::write(dir.join(STATE_FILE), "{ \"b\": 1,\n \"a\": [ ] }")
            .map_err(|e| e.to_string())?;
        assert_eq!(
            state_body(&dir).as_deref(),
            Some(br#"{"a":[],"b":1}"#.as_slice())
        );
        std::fs::write(dir.join(STATE_FILE), "not json").map_err(|e| e.to_string())?;
        assert_eq!(state_body(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn rows_carry_the_last_message_the_branch_and_the_model() -> Result<(), String> {
        let dir = scratch("enrich")?;
        let ws = dir.join("ws");
        std::fs::create_dir_all(ws.join(".git")).map_err(|e| e.to_string())?;
        std::fs::write(ws.join(".git/HEAD"), "ref: refs/heads/fix/a\n")
            .map_err(|e| e.to_string())?;
        let state = serde_json::json!({"sessions": [{"id": "s1", "workspace": ws}]});
        std::fs::write(dir.join(STATE_FILE), state.to_string()).map_err(|e| e.to_string())?;
        let stored = serde_json::json!({"model": "m1", "sessions": [{"id": "s1", "messages": [
            {"text": "## Done\n\nI **updated** `notes`."}, {"text": ""},
        ]}]});
        std::fs::write(
            dir.join(lumen_core::paths::SESSIONS_FILE),
            stored.to_string(),
        )
        .map_err(|e| e.to_string())?;
        let body = state_body(&dir).ok_or("no body")?;
        let value: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
        assert_eq!(value["model"], "m1");
        assert_eq!(value["sessions"][0]["preview"], "Done I updated notes.");
        assert_eq!(value["sessions"][0]["branch"], "fix/a");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn an_answered_request_leaves_the_list_and_says_how_it_ended() -> Result<(), String> {
        let dir = scratch("answered")?;
        std::fs::write(
            dir.join(STATE_FILE),
            r#"{"approvals":[{"id":7,"tool":"a","detail":"b"},{"id":8,"tool":"a","detail":"b"}]}"#,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            super::super::approvals::claim_approval(&dir, 7, true, "local"),
            None
        );
        let body = state_body(&dir).ok_or("no body")?;
        let value: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
        assert_eq!(value["approvals"].as_array().map(Vec::len), Some(1));
        assert_eq!(value["approvals"][0]["id"], 8);
        assert_eq!(value["resolved"][0]["id"], 7);
        assert_eq!(value["resolved"][0]["allowed"], true);
        assert_eq!(value["resolved"][0]["by"], "local");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn approval_diffs_carry_no_secrets() -> Result<(), String> {
        let dir = scratch("approvals")?;
        let key = format!("sk-{}", "a1B2".repeat(10));
        let state = serde_json::json!({"approvals": [
            {"id": 1, "tool": "write_file", "detail": format!("write_file a.py (9 bytes)\nk = \"{key}\""),
             "diff": format!("@@ -1 +1 @@ a.py\n-k = 1\n+k = \"{key}\"\n")},
            {"id": 2, "tool": "write_file", "detail": "write_file .env (9 bytes)\nPIN=4471",
             "diff": "@@ -0,0 +1 @@ .env\n+PIN=4471\n"},
        ]});
        std::fs::write(dir.join(STATE_FILE), state.to_string()).map_err(|e| e.to_string())?;
        let body = state_body(&dir).ok_or("no body")?;
        let body = String::from_utf8(body).map_err(|e| e.to_string())?;
        assert!(!body.contains(&key), "{body}");
        assert!(!body.contains("4471"), "{body}");
        let value: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        assert!(
            value["approvals"][0]["diff"]
                .as_str()
                .is_some_and(|d| d.contains("-k = 1"))
        );
        assert_eq!(value["approvals"][1]["blocked"], true);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn approval_cards_show_hidden_characters() -> Result<(), String> {
        let dir = scratch("hidden")?;
        let state = serde_json::json!({"approvals": [{
            "id": 1,
            "tool": "run\u{200B}command",
            "detail": "run_command cat \u{202E}txt.sh",
            "subagent": "tidy \u{2066}up",
            "diff": "@@ -1 +1 @@ a.sh\n+ls\u{200B} -l\n",
        }]});
        std::fs::write(dir.join(STATE_FILE), state.to_string()).map_err(|e| e.to_string())?;
        let body = state_body(&dir).ok_or("no body")?;
        let value: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
        let card = &value["approvals"][0];
        assert_eq!(card["tool"], "run‹U+200B›command");
        assert_eq!(card["detail"], "run_command cat ‹U+202E›txt.sh");
        assert_eq!(card["subagent"], "tidy ‹U+2066›up");
        assert_eq!(card["diff"], "@@ -1 +1 @@ a.sh\n+ls‹U+200B› -l\n");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn oversized_snapshot_is_ignored() -> Result<(), String> {
        let dir = scratch("big")?;
        let big = format!("[{}0]", "0,".repeat(MAX_STATE_BYTES as usize / 2));
        std::fs::write(dir.join(STATE_FILE), big).map_err(|e| e.to_string())?;
        assert_eq!(state_body(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
