//! Incremental server-sent events with `Last-Event-ID` resume.
//!
//! The state the phone shows is a JSON object with a handful of top-level keys (`workspace`,
//! `status`, `detail`, `sessions`, `approvals`). The event id lists a short digest per key
//! (`approvals=1f..,detail=9c..`). When `EventSource` reconnects it sends the last id it got, so
//! the server needs no memory of what each client saw: it digests the current state again and
//! sends only the keys whose digest differs. Nothing changed: no `state` event, a comment line
//! only. The first connection (no id) gets every key.
//!
//! The connection still closes after each answer and the browser reconnects after `retry`
//! milliseconds (the server speaks one request, one response; see `server.rs`), so a change shows
//! up within one retry interval. A held-open stream would pin one of the 32 connection slots per
//! open page.
//!
//! Spec: <https://html.spec.whatwg.org/multipage/server-sent-events.html>

use std::collections::BTreeMap;
use std::fmt::Write as _;

use lumen_core::hash::hex_encode;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// Longest `Last-Event-ID` read; a longer one is treated as absent (the full state is sent).
const MAX_ID_BYTES: usize = 1024;
/// Longest key name taken into an id.
const MAX_KEY_BYTES: usize = 32;
/// Hex characters kept of each digest (48 bits: a collision only skips one update).
const DIGEST_HEX: usize = 12;
/// Browser reconnect delay advertised by every event-stream answer, in milliseconds.
const SSE_RETRY_MS: u32 = 2000;

/// Digest of each key's value, by key. Keys that cannot travel in an id (odd characters, too
/// long) are left out, so they are simply always sent.
pub(crate) fn digests(state: &Map<String, Value>) -> BTreeMap<String, String> {
    state
        .iter()
        .filter(|(key, _)| usable_key(key))
        .map(|(key, value)| {
            let bytes = serde_json::to_vec(value).unwrap_or_default();
            let digest = Sha256::digest(&bytes);
            (key.clone(), hex_encode(&digest[..DIGEST_HEX / 2]))
        })
        .collect()
}

fn usable_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY_BYTES
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// `key=digest,key=digest` (an `id:` field value: ASCII, no spaces or line breaks).
pub(crate) fn encode_id(digests: &BTreeMap<String, String>) -> String {
    digests
        .iter()
        .map(|(key, digest)| format!("{key}={digest}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// What a client's `Last-Event-ID` says it has. Anything malformed counts as "has nothing".
pub(crate) fn parse_id(id: &str) -> BTreeMap<String, String> {
    if id.len() > MAX_ID_BYTES {
        return BTreeMap::new();
    }
    id.split(',')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(key, digest)| {
            usable_key(key)
                && digest.len() == DIGEST_HEX
                && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        .map(|(key, digest)| (key.to_owned(), digest.to_ascii_lowercase()))
        .collect()
}

/// The keys of `state` the client does not have yet, as one JSON object, or `None` when it has
/// them all.
pub(crate) fn changed_keys(
    state: &Map<String, Value>,
    seen: &BTreeMap<String, String>,
) -> Option<Map<String, Value>> {
    let current = digests(state);
    let changed: Map<String, Value> = state
        .iter()
        .filter(|(key, _)| {
            current
                .get(*key)
                .is_none_or(|now| seen.get(*key) != Some(now))
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    (!changed.is_empty()).then_some(changed)
}

/// The wire text of one answer: `retry`, then either a `state` event (data: the changed keys,
/// id: the digests of the whole state) or, when nothing changed, a comment.
pub(crate) fn render(state: &Map<String, Value>, last_event_id: Option<&str>) -> String {
    let seen = last_event_id.map(parse_id).unwrap_or_default();
    let mut text = format!("retry: {SSE_RETRY_MS}\r\n");
    match changed_keys(state, &seen) {
        Some(changed) => {
            let data = serde_json::to_string(&changed).unwrap_or_else(|_| "{}".to_owned());
            let _ = write!(
                text,
                "event: state\r\nid: {}\r\ndata: {data}\r\n\r\n",
                encode_id(&digests(state))
            );
        }
        None => text.push_str(": no change\r\n\r\n"),
    }
    text
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn state(value: &Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    fn data_of(text: &str) -> Value {
        let line = text
            .lines()
            .find_map(|line| line.strip_prefix("data: "))
            .unwrap_or("{}");
        serde_json::from_str(line).unwrap_or_default()
    }

    fn id_of(text: &str) -> Option<String> {
        text.lines()
            .find_map(|line| line.strip_prefix("id: "))
            .map(str::to_owned)
    }

    #[test]
    fn the_first_connection_gets_every_key_and_an_id() {
        let now = state(&json!({"status": "idle", "sessions": [{"id": "a"}], "detail": "Ready"}));
        let text = render(&now, None);
        assert!(
            text.starts_with("retry: 2000\r\nevent: state\r\n"),
            "{text}"
        );
        assert_eq!(data_of(&text), Value::Object(now.clone()));
        let id = id_of(&text).unwrap_or_default();
        assert_eq!(parse_id(&id), digests(&now), "the id names every key");
    }

    #[test]
    fn a_reconnect_with_the_current_id_gets_no_state_event() {
        let now = state(&json!({"status": "idle", "sessions": []}));
        let id = id_of(&render(&now, None)).unwrap_or_default();
        let text = render(&now, Some(&id));
        assert!(!text.contains("event: state"), "{text}");
        assert!(text.contains(": no change"), "{text}");
        assert!(id_of(&text).is_none(), "the client keeps the id it has");
    }

    #[test]
    fn a_reconnect_after_a_change_gets_only_the_changed_keys() {
        let before =
            state(&json!({"status": "idle", "detail": "Ready", "sessions": [{"id": "a"}]}));
        let id = id_of(&render(&before, None)).unwrap_or_default();
        let after =
            state(&json!({"status": "working", "detail": "Ready", "sessions": [{"id": "a"}]}));
        let text = render(&after, Some(&id));
        assert_eq!(data_of(&text), json!({"status": "working"}), "{text}");
        let next = id_of(&text).unwrap_or_default();
        assert_eq!(parse_id(&next), digests(&after));
        // Resuming from the new id is quiet again.
        assert!(!render(&after, Some(&next)).contains("event: state"));
    }

    #[test]
    fn a_new_key_and_an_unknown_or_damaged_id_send_what_is_missing() {
        let now = state(&json!({"status": "idle", "approvals": []}));
        let partial = encode_id(&digests(&state(&json!({"status": "idle"}))));
        assert_eq!(
            data_of(&render(&now, Some(&partial))),
            json!({"approvals": []})
        );
        for bad in [
            "",
            "garbage",
            "status=zz",
            &"a=b,".repeat(600),
            "status=ABCDEFABCDEF",
        ] {
            let text = render(&now, Some(bad));
            assert!(
                text.contains("event: state"),
                "{bad:?} must not suppress the state"
            );
        }
    }

    #[test]
    fn keys_that_cannot_travel_in_an_id_are_always_sent() {
        let now = state(&json!({"ok": 1, "bad key\r\nid: x": 2}));
        let id = encode_id(&digests(&now));
        assert!(
            !id.contains('\r') && !id.contains('\n') && !id.contains(' '),
            "{id:?}"
        );
        let text = render(&now, Some(&id));
        assert_eq!(data_of(&text), json!({"bad key\r\nid: x": 2}));
        assert!(
            !text.contains("\r\nid: x"),
            "a key cannot inject a field: {text:?}"
        );
    }
}
