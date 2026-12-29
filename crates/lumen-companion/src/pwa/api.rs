//! JSON API handlers behind `/api/*`. Authentication and CSRF are enforced by the router.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lumen_common::secrets::Secret;
use lumen_platform::ipc::Client;
use serde::Serialize;

use super::auth::clearing_cookie;
use super::auth::token::hash_token;
use super::http::{Header, HttpError, Request, Response};
use super::inner::Inner;
use super::secret_inbox::submit_secret;
use super::store::snapshot::Sessions;
use super::store::{
    Answer, Decision, Refused, answer_from_phone, approval_answer, part, readable_content,
    seen_token, state_body, waiting_ids,
};
use super::types::{CompanionAction, PairedDevice};
use crate::cli_queue::{CliRequest, enqueue};

const MAX_SESSION_ID_CHARS: usize = 256;
const MAX_ACTION_TEXT_CHARS: usize = 16_000;
/// The transcript is a read-only view: bounded so a huge session cannot fill the socket.
const MAX_TRANSCRIPT_MESSAGES: usize = 200;
const MAX_TRANSCRIPT_BYTES: usize = 512 * 1024;

type ApiResult = Result<Response, HttpError>;

/// Fallback `GET /api/state` body: `{"sessions":[],"status":"idle","workspace":..}`.
#[derive(Serialize)]
struct DefaultState<'a> {
    sessions: [(); 0],
    status: &'static str,
    workspace: &'a str,
}

/// The request body as JSON; requires `Content-Type: application/json`.
fn json_body(req: &Request) -> Result<serde_json::Value, HttpError> {
    let content_type = req.headers.first(Header::ContentType).unwrap_or("");
    let media_type = content_type.split(';').next().unwrap_or("").trim();
    if !media_type.eq_ignore_ascii_case(super::http::JSON_MEDIA_TYPE) {
        return Err(HttpError::new(415, super::http::CONTENT_TYPE_ERROR));
    }
    serde_json::from_slice(&req.body).map_err(|_invalid| HttpError::bad_request("invalid json"))
}

fn str_field<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(serde_json::Value::as_str)
}

/// A session id: non-control characters, at most [`MAX_SESSION_ID_CHARS`].
fn check_session_id(
    id: &str,
    invalid: &'static str,
    too_long: &'static str,
) -> Result<(), HttpError> {
    if id.chars().any(char::is_control) {
        return Err(HttpError::bad_request(invalid));
    }
    if id.chars().count() > MAX_SESSION_ID_CHARS {
        return Err(HttpError::bad_request(too_long));
    }
    Ok(())
}

fn queue(inner: &Inner, request: CliRequest) -> Result<(), HttpError> {
    enqueue(&inner.config.data_dir, request)
        .map(drop)
        .map_err(HttpError::internal)
}

/// The chat text of a phone request, checked before it is queued.
fn prompt_text(value: &serde_json::Value) -> Result<&str, HttpError> {
    let text = str_field(value, "text").ok_or(HttpError::bad_request("missing text"))?;
    if text.trim().is_empty() {
        return Err(HttpError::bad_request("text required"));
    }
    if text.chars().count() > MAX_ACTION_TEXT_CHARS {
        return Err(HttpError::bad_request("text too long"));
    }
    // Slash commands (/run, /git push, ...) bypass tool approvals on the desktop, so a
    // paired phone may only send chat text.
    if lumen_core::text::is_slash_command(text.trim()) {
        return Err(HttpError::bad_request(
            "slash commands are not accepted from the companion",
        ));
    }
    Ok(text)
}

/// An id under which the desktop reports what became of one phone request.
fn request_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    format!("p{nanos:x}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Queue a prompt for the desktop and answer with the id its outcome is published under.
fn queue_prompt(inner: &Inner, text: &str, session: &str, workspace: String) -> ApiResult {
    let request = request_id();
    queue(
        inner,
        CliRequest::RemotePrompt {
            request: request.clone(),
            text: text.to_owned(),
            session: session.to_owned(),
            workspace,
        },
    )?;
    inner.actions.record(CompanionAction::Reply {
        session: session.to_owned(),
        text: text.to_owned(),
    });
    Ok(Response::json(
        200,
        &serde_json::json!({ "ok": true, "request": request }),
    ))
}

/// `POST /api/reply` with `{"session": .., "text": ..}`. The desktop answers in the session's
/// own workspace and does not switch to it.
pub(crate) fn reply(inner: &Inner, req: &Request) -> ApiResult {
    let value = json_body(req)?;
    let session = str_field(&value, "session").ok_or(HttpError::bad_request("missing session"))?;
    if session.trim().is_empty() {
        return Err(HttpError::bad_request("session required"));
    }
    check_session_id(session, "invalid session id", "session id too long")?;
    let text = prompt_text(&value)?;
    queue_prompt(inner, text, session, String::new())
}

/// `POST /api/task` with `{"text": .., "workspace"?: ..}`: a new session in one of the
/// desktop's workspaces.
pub(crate) fn task(inner: &Inner, req: &Request) -> ApiResult {
    let value = json_body(req)?;
    let text = prompt_text(&value)?;
    let workspace = known_workspace(inner, str_field(&value, "workspace").unwrap_or(""))?;
    queue_prompt(inner, text, "", workspace)
}

/// The workspaces the desktop offers phones, the one it has open first.
fn offered_workspaces(inner: &Inner) -> Vec<String> {
    let state = state_body(&inner.config.data_dir)
        .and_then(|body| serde_json::from_slice::<serde_json::Value>(&body).ok())
        .unwrap_or_default();
    let mut offered: Vec<String> = str_field(&state, "workspace")
        .map(str::to_owned)
        .into_iter()
        .collect();
    offered.extend(
        state
            .get("workspaces")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| str_field(entry, "path"))
            .map(str::to_owned),
    );
    offered.push(inner.config.workspace.to_string_lossy().into_owned());
    offered
}

/// `requested` if the desktop offers it (empty means the one it has open). A paired phone may
/// not point the agent or the diff view at an arbitrary folder.
fn known_workspace(inner: &Inner, requested: &str) -> Result<String, HttpError> {
    let offered = offered_workspaces(inner);
    let found = if requested.is_empty() {
        offered.first()
    } else {
        offered.iter().find(|path| *path == requested)
    };
    found
        .cloned()
        .ok_or_else(|| HttpError::new(404, "workspace not found"))
}

fn workspace_changes(
    inner: &Inner,
    query: &str,
) -> Result<(String, Option<super::changes::Changes>), HttpError> {
    let requested = query_param(query, "workspace").unwrap_or_default();
    let workspace = known_workspace(inner, &requested)?;
    let mut changes =
        super::changes::changes(std::path::Path::new(&workspace)).map_err(HttpError::internal)?;
    if let Some(changes) = &mut changes {
        changes.hide(&inner.config.data_dir.join("restore"));
    }
    Ok((workspace, changes))
}

/// `GET /api/changes?workspace=..`: the uncommitted files of a workspace.
pub(crate) fn changes(inner: &Inner, req: &Request) -> ApiResult {
    let query = req.target.split_once('?').map_or("", |(_, query)| query);
    let (workspace, changes) = workspace_changes(inner, query)?;
    let body = serde_json::json!({
        "workspace": workspace,
        "git": changes.is_some(),
        "files": changes.as_ref().map(|changes| changes.files.as_slice()).unwrap_or_default(),
        "truncated": changes.as_ref().is_some_and(|changes| changes.truncated),
    });
    Ok(Response::json(200, &body))
}

/// `GET /api/diff?workspace=..&path=..`: the diff of one file listed by `/api/changes`.
pub(crate) fn diff(inner: &Inner, req: &Request) -> ApiResult {
    let query = req.target.split_once('?').map_or("", |(_, query)| query);
    let path = query_param(query, "path").ok_or(HttpError::bad_request("missing path"))?;
    let (_, changes) = workspace_changes(inner, query)?;
    let diff = changes
        .map(|changes| super::changes::file_diff(&changes, &path))
        .transpose()
        .map_err(HttpError::internal)?
        .flatten()
        .ok_or_else(|| HttpError::new(404, "file has no changes"))?;
    Ok(Response::json(200, &diff))
}

/// The card of request `id` as phones are shown it.
fn shown_card(data_dir: &std::path::Path, id: u64) -> Option<serde_json::Value> {
    let state: serde_json::Value = serde_json::from_slice(&state_body(data_dir)?).ok()?;
    state
        .get("approvals")?
        .as_array()?
        .iter()
        .find(|card| card.get("id").and_then(serde_json::Value::as_u64) == Some(id))
        .cloned()
}

/// `GET /api/approval/content?id=..&from=..`: one part of a diff too large for the snapshot.
/// The last part carries `seen`, which an approval of this request must send back.
pub(crate) fn approval_content(inner: &Inner, req: &Request) -> ApiResult {
    let query = req.target.split_once('?').map_or("", |(_, query)| query);
    let number = |key: &str| query_param(query, key).and_then(|raw| raw.parse::<u64>().ok());
    let id = number("id").ok_or(HttpError::bad_request("missing id"))?;
    let from = usize::try_from(number("from").unwrap_or(0))
        .map_err(|_too_big| HttpError::bad_request("bad from"))?;
    let data_dir = &inner.config.data_dir;
    let gone = || HttpError::new(404, "the full change is not available");
    let offered = shown_card(data_dir, id)
        .is_some_and(|card| card.get("content") == Some(&serde_json::Value::Bool(true)));
    if !offered {
        return Err(gone());
    }
    let text = readable_content(data_dir, id).ok_or_else(gone)?;
    let (piece, next) = part(&text, from).ok_or(HttpError::bad_request("bad from"))?;
    Ok(Response::json(
        200,
        &serde_json::json!({
            "diff": piece,
            "next": next,
            "seen": next.is_none().then(|| seen_token(&text)),
        }),
    ))
}

/// Why this phone may not approve request `id`: it was not given all of it. Denying is always
/// open.
fn unread_on_phone(
    data_dir: &std::path::Path,
    id: u64,
    seen: Option<&str>,
    without_viewing: bool,
) -> Option<&'static str> {
    let card = shown_card(data_dir, id)?;
    let flag = |key: &str| card.get(key) == Some(&serde_json::Value::Bool(true));
    if flag("hidden") {
        return Some("approve this request on the computer: it cannot be shown here");
    }
    let unseen = card
        .get("unseen")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|files| !files.is_empty());
    if unseen && !without_viewing {
        return Some("part of this change cannot be shown: use Approve without viewing, or deny");
    }
    if flag("content") {
        let token = readable_content(data_dir, id).map(|text| seen_token(&text));
        if token.is_none() || token.as_deref() != seen {
            return Some("read the whole change before approving it");
        }
    }
    None
}

pub(crate) fn approval(inner: &Inner, req: &Request) -> ApiResult {
    let mut value = json_body(req)?;
    let id = value
        .get("id")
        .and_then(serde_json::Value::as_u64)
        .ok_or(HttpError::bad_request("missing id"))?;
    // Moved, not copied, out of the parsed body, so the one copy kept is wiped with it.
    let typed = match value.get_mut("secret").map(serde_json::Value::take) {
        Some(serde_json::Value::String(typed)) => Some(Secret::new(typed)),
        _ => None,
    };
    if let Some(how) = approval_answer(&inner.config.data_dir, id) {
        return Ok(already_answered(&how));
    }
    // A card from before a restart or a timeout: "ok" would look as if it had been applied.
    if waiting_ids(&inner.config.data_dir).is_some_and(|ids| !ids.contains(&id)) {
        return Ok(Response::json(
            410,
            &serde_json::json!({
                "ok": false,
                "error": "this request is no longer waiting on the computer",
            }),
        ));
    }
    if let Some(secret) = typed {
        return provide_secret(inner, id, secret);
    }
    let raw = str_field(&value, "decision").ok_or(HttpError::bad_request("missing decision"))?;
    let decision = Decision::from_request(raw)
        .ok_or(HttpError::bad_request("decision must be approve or deny"))?;
    let without_viewing = value.get("without_viewing") == Some(&serde_json::Value::Bool(true));
    if decision.as_str() == "approve"
        && let Some(why) = unread_on_phone(
            &inner.config.data_dir,
            id,
            str_field(&value, "seen"),
            without_viewing,
        )
    {
        return Err(HttpError::new(403, why));
    }
    match answer_from_phone(&inner.config.data_dir, id, decision) {
        Ok(()) => {}
        Err(Refused::Answered(how)) => return Ok(already_answered(&how)),
        Err(Refused::Io(err)) => return Err(HttpError::internal(err)),
    }
    inner.actions.record(CompanionAction::Approval {
        id,
        decision: decision.as_str().to_owned(),
    });
    Ok(Response::json_ok())
}

/// 409 Conflict (RFC 9110 15.5.10) for an answer to a request that was answered before: a late
/// tap, one sent again after a reconnect, or the slower of two phones. The body says how it
/// was answered, so the page can show that instead of a success.
fn already_answered(how: &Answer) -> Response {
    Response::json(
        409,
        &serde_json::json!({ "ok": false, "error": "already answered", "resolved": how }),
    )
}

/// A secret typed on the phone. It is accepted only where nothing on the way can read it, and
/// only by the process that asked: it is never queued in a file.
fn provide_secret(inner: &Inner, id: u64, secret: Secret) -> ApiResult {
    if !inner.private_channel() {
        return Err(HttpError::new(
            403,
            "a secret can only be sent over HTTPS or from this computer",
        ));
    }
    if !submit_secret(&inner.config.data_dir, id, secret) {
        return Err(HttpError::new(409, "enter this secret on the computer"));
    }
    Ok(Response::json_ok())
}

/// `GET /api/push/key`: the key the browser subscribes with.
pub(crate) fn push_key(inner: &Inner) -> ApiResult {
    let key = super::push::public_key(&inner.config.data_dir).map_err(HttpError::internal)?;
    Ok(Response::json(200, &serde_json::json!({ "key": key })))
}

/// `POST /api/push/subscribe` with the browser's `PushSubscription.toJSON()`.
pub(crate) fn push_subscribe(inner: &Inner, req: &Request, device: &str) -> ApiResult {
    let value = json_body(req)?;
    let keys = value
        .get("keys")
        .ok_or(HttpError::bad_request("missing keys"))?;
    let field = |from: &serde_json::Value, key: &str| {
        str_field(from, key)
            .map(str::to_owned)
            .ok_or(HttpError::bad_request("incomplete subscription"))
    };
    let subscription = super::push::Subscription {
        device: device.to_owned(),
        endpoint: field(&value, "endpoint")?,
        p256dh: field(keys, "p256dh")?,
        auth: field(keys, "auth")?,
    };
    super::push::subscribe(&inner.config.data_dir, subscription)
        .map_err(|_invalid| HttpError::bad_request("subscription refused"))?;
    Ok(Response::json_ok())
}

pub(crate) fn push_unsubscribe(inner: &Inner, device: &str) -> ApiResult {
    super::push::unsubscribe(&inner.config.data_dir, device).map_err(HttpError::internal)?;
    Ok(Response::json_ok())
}

/// `POST /api/stop` with `{"session": ..}`: the phone's Escape for a running reply.
pub(crate) fn stop(inner: &Inner, req: &Request) -> ApiResult {
    let value = json_body(req)?;
    let session = str_field(&value, "session").ok_or(HttpError::bad_request("missing session"))?;
    if session.trim().is_empty() {
        return Err(HttpError::bad_request("session required"));
    }
    check_session_id(session, "invalid session id", "session id too long")?;
    let session = session.to_owned();
    queue(
        inner,
        CliRequest::StopTurn {
            session: session.clone(),
        },
    )?;
    inner.actions.record(CompanionAction::Stop { session });
    Ok(Response::json_ok())
}

pub(crate) fn open_session(inner: &Inner, req: &Request) -> ApiResult {
    let value = json_body(req)?;
    let id = str_field(&value, "id").ok_or(HttpError::bad_request("missing id"))?;
    if id.trim().is_empty() {
        return Err(HttpError::bad_request("id required"));
    }
    check_session_id(id, "invalid id", "id too long")?;
    let id = id.to_owned();
    queue(inner, CliRequest::OpenSession { id: id.clone() })?;
    inner.actions.record(CompanionAction::OpenSession { id });
    Ok(Response::json_ok())
}

/// `GET /api/state`: the desktop's snapshot, or an idle default when there is none.
pub(crate) fn state(inner: &Inner, req: &Request) -> ApiResult {
    let body = state_body(&inner.config.data_dir).unwrap_or_else(|| {
        let workspace = inner.config.workspace.to_string_lossy();
        serde_json::to_vec(&DefaultState {
            sessions: [],
            status: "idle",
            workspace: &workspace,
        })
        .unwrap_or_default()
    });
    Ok(with_etag(req, body))
}

/// `GET /api/devices`: id, name and timestamps only. The token hash is a credential equivalent
/// (it can be replayed), so it never leaves the server.
pub(crate) fn devices(inner: &Inner, caller: &str) -> ApiResult {
    let devices: Vec<serde_json::Value> = inner
        .devices
        .live(lumen_core::timeutil::now_secs())
        .iter()
        .map(|device: &PairedDevice| {
            serde_json::json!({
                "id": device.id,
                "name": device.name,
                // Only this one can be unpaired from here; see `revoke`.
                "current": device.id == caller,
                "created_unix": device.created_unix,
                "last_seen_unix": device.last_seen_unix,
            })
        })
        .collect();
    Ok(Response::json(
        200,
        &serde_json::json!({ "devices": devices }),
    ))
}

/// `GET /api/transcript?session=<id>[&limit=N]`: a read-only slice of one session.
///
/// The state snapshot holds only session metadata, so the full transcript is read from the private
/// `sessions.json` store at request time. There is no write path here.
pub(crate) fn transcript(inner: &Inner, req: &Request) -> ApiResult {
    let query = req.target.split_once('?').map_or("", |(_, query)| query);
    let Some(session) = query_param(query, "session").filter(|id| !id.is_empty()) else {
        return Err(HttpError::bad_request("missing session"));
    };
    check_session_id(&session, "invalid session id", "session id too long")?;
    let limit = query_param(query, "limit")
        .and_then(|raw| raw.parse::<usize>().ok())
        .unwrap_or(MAX_TRANSCRIPT_MESSAGES)
        .clamp(1, MAX_TRANSCRIPT_MESSAGES);
    let sessions = read_sessions(&inner.config.data_dir)?;
    let value = sessions
        .value
        .get("sessions")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .find(|entry| entry.get("id").and_then(serde_json::Value::as_str) == Some(session.as_ref()))
        .ok_or_else(|| HttpError::new(404, "session not found"))?;
    let messages = value
        .get("messages")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let start = messages.len().saturating_sub(limit);
    let mut body = Vec::new();
    let mut kept_bytes = 0usize;
    let mut cut = false;
    // Newest first, so the budget drops the oldest messages and never the latest reply.
    for message in messages[start..].iter().rev() {
        let mut text = message
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if kept_bytes.saturating_add(text.len()) > MAX_TRANSCRIPT_BYTES {
            cut = true;
            if !body.is_empty() {
                break;
            }
            text = &text[..text.floor_char_boundary(MAX_TRANSCRIPT_BYTES)];
        }
        kept_bytes += text.len();
        let tools = tool_rows(message, &mut kept_bytes);
        let number = |key: &str| message.get(key).and_then(serde_json::Value::as_u64);
        // What the model said before its first call reads above the calls.
        let (intro, text) = number("lead")
            .and_then(|lead| usize::try_from(lead).ok())
            .filter(|_| !tools.is_empty())
            .and_then(|lead| text.split_at_checked(lead))
            .unwrap_or(("", text));
        body.push(serde_json::json!({
            "role": message.get("role").cloned().unwrap_or(serde_json::Value::Null),
            "intro": intro,
            "text": text,
            "error": message.get("error").and_then(serde_json::Value::as_bool).unwrap_or(false),
            "tools": tools,
            "timestamp": number("timestamp").unwrap_or(0),
            "worked_secs": number("worked_secs").unwrap_or(0),
        }));
    }
    body.reverse();
    let body = serde_json::to_vec(&serde_json::json!({
        "session": session,
        "title": value.get("title").cloned().unwrap_or(serde_json::Value::Null),
        "messages": body,
        "total": messages.len(),
        "truncated": cut || start > 0,
    }))
    .map_err(|err| HttpError::internal(format!("encode transcript: {err}")))?;
    Ok(with_etag(req, body))
}

/// Most tool calls shown per message, and most bytes of one call's target and output.
const MAX_TOOL_ROWS: usize = 60;
const MAX_TOOL_DETAIL_BYTES: usize = 300;
const MAX_TOOL_RESULT_BYTES: usize = 2000;

/// Stands for the output of a call on a credential file; the phone shows it in its own language.
const HIDDEN_RESULT: &str = "[hidden]";

/// Whether a tool call's one-line description names a file the viewer and the agent tools block.
pub(crate) fn names_secret_file(detail: &str) -> bool {
    detail
        .split(|c: char| c.is_whitespace() || "\"'`=<>|;&()".contains(c))
        .any(|word| lumen_common::secret_paths::is_secret_path(std::path::Path::new(word)))
}

/// The tool calls of a reply, each bounded; they share the transcript's total byte budget.
fn tool_rows(message: &serde_json::Value, kept_bytes: &mut usize) -> Vec<serde_json::Value> {
    let calls = message
        .get("tools")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    calls
        .iter()
        .take(MAX_TOOL_ROWS)
        .map(|call| {
            let raw = |key: &str| {
                call.get(key)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
            };
            // A call that names a credential file shows none of what it returned.
            let hidden = names_secret_file(raw("detail"));
            let text = |key: &str, max: usize| {
                let full = match key {
                    "result" if hidden && !raw(key).is_empty() => HIDDEN_RESULT.to_owned(),
                    // Before truncation: a cut credential would no longer be recognised.
                    "detail" | "result" => lumen_share::redact_text(raw(key), None).0,
                    _ => raw(key).to_owned(),
                };
                // Hidden and direction-changing characters are shown, as on the desktop.
                let full = lumen_common::visible::reveal(&full);
                let mut end = full.len().min(max);
                while !full.is_char_boundary(end) {
                    end -= 1;
                }
                full[..end].to_owned()
            };
            let detail = text("detail", MAX_TOOL_DETAIL_BYTES);
            let mut result = text("result", MAX_TOOL_RESULT_BYTES);
            if kept_bytes.saturating_add(result.len()) > MAX_TRANSCRIPT_BYTES {
                result.clear();
            }
            *kept_bytes += result.len();
            serde_json::json!({
                "name": text("name", 80),
                "detail": detail,
                "status": text("status", 24),
                "result": result,
            })
        })
        .collect()
}

/// `GET /api/events`: the keys of the current state the client does not have yet, as one SSE
/// `state` event with an `id`, then close (see `events.rs`). The PWA reconnects after `retry`
/// and `EventSource` sends the last id back in `Last-Event-ID`, so an unchanged state costs a
/// comment line instead of the whole snapshot.
pub(crate) fn events(inner: &Inner, req: &Request) -> ApiResult {
    let body = state_body(&inner.config.data_dir).unwrap_or_else(|| b"{\"sessions\":[]}".to_vec());
    let state = match serde_json::from_slice::<serde_json::Value>(&body) {
        Ok(serde_json::Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    };
    let text = super::events::render(&state, req.headers.first(Header::LastEventId));
    Ok(Response::event_stream(text))
}

fn ipc_call(
    inner: &Inner,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, HttpError> {
    let mut client = Client::connect(&inner.config.data_dir).map_err(|err| HttpError {
        status: 503,
        message: std::borrow::Cow::Borrowed("Lumen is not running"),
        detail: Some(err.to_string()),
    })?;
    let error = match client.exchange(method, params) {
        Ok(Ok(result)) => return Ok(result),
        Ok(Err(error)) => error,
        Err(err) => return Err(HttpError::internal(err.to_string())),
    };
    let text = format!("{}: {}", error.code, error.message);
    let (status, message) = match error.code.as_str() {
        "not_found" => (404, "not found"),
        "invalid_params" => (400, "invalid request"),
        _ => return Err(HttpError::internal(text)),
    };
    Err(HttpError {
        status,
        message: std::borrow::Cow::Borrowed(message),
        detail: Some(text),
    })
}

/// `GET /api/terminal`: the active terminal screen and its viewport lease.
pub(crate) fn terminal(inner: &Inner) -> ApiResult {
    let viewport = ipc_call(inner, "terminal.viewport", serde_json::json!({}))?;
    let list = ipc_call(inner, "terminal.list", serde_json::json!({}))?;
    let read = ipc_call(inner, "terminal.read", serde_json::json!({ "limit": 200 }))?;
    Ok(Response::json(
        200,
        &serde_json::json!({
            "viewport": viewport,
            "tabs": list.get("tabs").cloned().unwrap_or_default(),
            "lines": read.get("lines").cloned().unwrap_or_default(),
            "exited": read.get("exited").and_then(serde_json::Value::as_bool).unwrap_or(false),
        }),
    ))
}

/// `POST /api/terminal/input` with `{"text": "..", "enter"?: true}`.
pub(crate) fn terminal_input(inner: &Inner, req: &Request) -> ApiResult {
    let value = json_body(req)?;
    let text = str_field(&value, "text").ok_or(HttpError::bad_request("missing text"))?;
    if text.chars().count() > MAX_ACTION_TEXT_CHARS {
        return Err(HttpError::bad_request("text too long"));
    }
    let enter = value
        .get("enter")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    ipc_call(
        inner,
        "terminal.send",
        serde_json::json!({ "text": text, "enter": enter }),
    )?;
    Ok(Response::json_ok())
}

/// `POST /api/terminal/viewport` with `{"cols": N, "rows": N}`.
pub(crate) fn terminal_viewport(inner: &Inner, req: &Request) -> ApiResult {
    let value = json_body(req)?;
    let cols = value
        .get("cols")
        .and_then(serde_json::Value::as_u64)
        .ok_or(HttpError::bad_request("missing cols"))?;
    let rows = value
        .get("rows")
        .and_then(serde_json::Value::as_u64)
        .ok_or(HttpError::bad_request("missing rows"))?;
    let reply = ipc_call(
        inner,
        "terminal.resize",
        serde_json::json!({ "cols": cols, "rows": rows }),
    )?;
    Ok(Response::json(200, &reply))
}

/// `POST /api/terminal/release`: the phone left; desktop restores per the auto-restore setting.
pub(crate) fn terminal_release(inner: &Inner) -> ApiResult {
    let reply = ipc_call(inner, "terminal.releaseViewport", serde_json::json!({}))?;
    Ok(Response::json(200, &reply))
}

/// `POST /api/terminal/restore`: drop the phone lease and restore desktop size now.
pub(crate) fn terminal_restore(inner: &Inner) -> ApiResult {
    let reply = ipc_call(inner, "terminal.restoreViewport", serde_json::json!({}))?;
    Ok(Response::json(200, &reply))
}

/// `POST /api/terminal/select` with `{"index": N}`.
pub(crate) fn terminal_select(inner: &Inner, req: &Request) -> ApiResult {
    let value = json_body(req)?;
    let index = value
        .get("index")
        .and_then(serde_json::Value::as_u64)
        .ok_or(HttpError::bad_request("missing index"))?;
    let reply = ipc_call(
        inner,
        "terminal.selectTab",
        serde_json::json!({ "index": index }),
    )?;
    Ok(Response::json(200, &reply))
}

/// `POST /api/terminal/create`: open a new terminal tab.
pub(crate) fn terminal_create(inner: &Inner) -> ApiResult {
    let reply = ipc_call(inner, "terminal.create", serde_json::json!({}))?;
    Ok(Response::json(200, &reply))
}

/// `POST /api/terminal/close`: close the active terminal tab.
pub(crate) fn terminal_close(inner: &Inner) -> ApiResult {
    let reply = ipc_call(inner, "terminal.close", serde_json::json!({}))?;
    Ok(Response::json(200, &reply))
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<std::borrow::Cow<'a, str>> {
    super::http::url::query_param(query, key)
}

fn read_sessions(data_dir: &std::path::Path) -> Result<Arc<Sessions>, HttpError> {
    super::store::snapshot::stored(data_dir).ok_or_else(|| HttpError::new(404, "no sessions yet"))
}

fn etag_of(body: &[u8]) -> String {
    hash_token(&String::from_utf8_lossy(body))
}

fn with_etag(req: &Request, body: Vec<u8>) -> Response {
    let etag = etag_of(&body);
    if req
        .headers
        .first(Header::IfNoneMatch)
        .is_some_and(|value| value.trim().trim_matches('"') == etag)
    {
        return Response::not_modified(&etag);
    }
    let mut response = Response::json_ok().with_etag(&etag);
    response.body = body.into();
    response
}

/// `POST /api/devices/revoke` with `{"id": ..}`.
pub(crate) fn revoke_from_body(inner: &Inner, req: &Request, caller: &str) -> ApiResult {
    let value = json_body(req)?;
    match str_field(&value, "id") {
        Some(id) if !id.trim().is_empty() => revoke(inner, id, caller),
        _ => Err(HttpError::bad_request("missing id")),
    }
}

/// Unpair device `id` (`DELETE /api/devices/<id>`). A paired phone may unpair **itself** only: one stolen
/// or curious device must not be able to lock the owner's other devices out. (Unpairing a lost phone is
/// done from the desktop, which owns `companion.json`.)
pub(crate) fn revoke(inner: &Inner, id: &str, caller: &str) -> ApiResult {
    let exists = inner.devices.contains(id);
    if exists && id != caller {
        return Err(HttpError::new(403, "a device can only unpair itself"));
    }
    if inner.devices.remove(id).map_err(HttpError::internal)? {
        Ok(Response::json_ok())
    } else {
        Err(HttpError::new(404, "device not found"))
    }
}

/// Public TLS description; scripts use it to verify the pairing fingerprint.
#[derive(Serialize)]
struct TlsInfoBody<'a> {
    ca_fingerprint: Option<&'a str>,
    ca_url: Option<&'static str>,
    fingerprint: Option<&'a str>,
    mode: &'a str,
    not_after: Option<u64>,
    ok: bool,
}

pub(crate) fn tls_info(inner: &Inner) -> ApiResult {
    let tls = &inner.tls;
    Ok(Response::json(
        200,
        &TlsInfoBody {
            ca_fingerprint: tls.ca_fingerprint.as_deref(),
            ca_url: tls.ca_pem.as_ref().map(|_| "/tls/ca.pem"),
            fingerprint: tls.fingerprint(),
            mode: tls.mode.as_str(),
            not_after: tls.not_after(),
            ok: true,
        },
    ))
}

pub(crate) fn ca_cert(inner: &Inner) -> ApiResult {
    inner
        .tls
        .ca_pem
        .clone()
        .map(Response::certificate_pem)
        .ok_or_else(|| HttpError::new(404, "not found"))
}

/// Unpair the calling device and clear its cookie.
pub(crate) fn logout(inner: &Inner, req: &Request, device_id: &str) -> ApiResult {
    inner
        .devices
        .remove(device_id)
        .map_err(HttpError::internal)?;
    let cookie = clearing_cookie(inner.cookies_secure(&req.headers));
    Ok(Response::json_ok().with_header("Set-Cookie", cookie))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_error_codes_become_http_statuses() -> Result<(), Box<dyn std::error::Error>> {
        use std::sync::atomic::{AtomicBool, Ordering};

        use lumen_platform::ipc::protocol::RpcError;
        use lumen_platform::ipc::server::Server;

        let dir = crate::test_dir::TestDir::new("ipc-errors")?;
        let config = crate::pwa::CompanionConfig {
            bind: "127.0.0.1:0".into(),
            data_dir: dir.to_path_buf(),
            workspace: dir.to_path_buf(),
            insecure_http: false,
            tls_proxy: false,
        };
        let inner = Inner::new(config, "123456".into())?;
        let app = Server::start(&dir, "test")?;
        // The server refuses unknown methods itself, so each code rides on a real one.
        let cases = [
            ("terminal.viewport", "not_found", 404),
            ("terminal.list", "invalid_params", 400),
            ("terminal.read", "io", 500),
        ];
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    for call in app.poll(8) {
                        let code = cases
                            .iter()
                            .find(|case| case.0 == call.method)
                            .map_or("unexpected", |case| case.1);
                        call.reply(Err(RpcError::new(code, "why")));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            });
            let got = cases.map(|(method, ..)| {
                ipc_call(&inner, method, serde_json::json!({}))
                    .map_err(|err| (err.status, err.detail))
            });
            done.store(true, Ordering::Relaxed);
            let want = cases.map(|(_, code, status)| Err((status, Some(format!("{code}: why")))));
            assert_eq!(got, want);
        });
        Ok(())
    }

    #[test]
    fn tool_rows_carry_no_secrets() {
        let key = format!("sk-{}", "a1".repeat(16));
        let message = serde_json::json!({"tools": [
            {"name": "read_file", "detail": "read_file app/.env", "result": "PASSWORD=hunter2hunter2"},
            {"name": "run_command", "detail": format!("run_command curl -H 'Authorization: Bearer {key}'"),
             "result": format!("token {key}")},
            {"name": "read_file", "detail": "read_file src/environment.rs", "result": "fn main() {}"},
        ]});
        let rows = serde_json::to_string(&tool_rows(&message, &mut 0)).unwrap_or_default();
        assert!(!rows.contains("hunter2") && !rows.contains(&key), "{rows}");
        assert!(
            rows.contains(HIDDEN_RESULT) && rows.contains("fn main() {}"),
            "{rows}"
        );
    }

    #[test]
    fn tool_rows_show_hidden_characters() {
        let message = serde_json::json!({"tools": [
            {"name": "run_command", "detail": "run_command cat \u{202E}txt.sh",
             "result": "ok\u{200B}"},
        ]});
        let rows = tool_rows(&message, &mut 0);
        assert_eq!(rows[0]["detail"], "run_command cat ‹U+202E›txt.sh");
        assert_eq!(rows[0]["result"], "ok‹U+200B›");
    }

    #[test]
    fn transcript_total_text_is_bounded_not_just_each_message() -> Result<(), String> {
        let dir = crate::test_dir::TestDir::new("transcript-cap")?;
        let messages: Vec<serde_json::Value> = (0..8)
            .map(|at| serde_json::json!({"role": "assistant", "text": format!("m{at}{}", "x".repeat(MAX_TRANSCRIPT_BYTES / 4))}))
            .collect();
        let sessions =
            serde_json::json!({"sessions": [{"id": "s", "title": "t", "messages": messages}]});
        std::fs::write(
            dir.join("sessions.json"),
            serde_json::to_vec(&sessions).map_err(|err| err.to_string())?,
        )
        .map_err(|err| err.to_string())?;
        let inner = Inner::new(
            super::super::CompanionConfig {
                bind: "127.0.0.1:0".into(),
                data_dir: dir.to_path_buf(),
                workspace: dir.to_path_buf(),
                insecure_http: false,
                tls_proxy: false,
            },
            "123456".into(),
        )?;
        let response = transcript(
            &inner,
            &Request {
                method: super::super::http::Method::Get,
                target: "/api/transcript?session=s&limit=200".into(),
                headers: super::super::http::Headers::default(),
                body: Vec::new(),
            },
        )
        .map_err(|err| err.message.into_owned())?;
        let body: serde_json::Value =
            serde_json::from_slice(&response.body).map_err(|err| err.to_string())?;
        let kept: usize = body
            .get("messages")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("text").and_then(serde_json::Value::as_str))
                    .map(str::len)
                    .sum()
            })
            .unwrap_or(0);
        assert!(kept <= MAX_TRANSCRIPT_BYTES, "kept {kept} bytes");
        assert!(kept > 0);
        // What the budget drops is the oldest; the latest reply is always there, in order.
        let firsts: Vec<&str> = body["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| item["text"].as_str()?.get(..2))
            .collect();
        assert_eq!(firsts, ["m5", "m6", "m7"]);
        assert_eq!(body["truncated"], true);
        Ok(())
    }
}
