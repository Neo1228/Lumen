//! Bot webhook ingress: `POST /api/bots/webhooks/<bot>/<hook>` accepts GitHub and Linear
//! deliveries, verifies the HMAC-SHA256 signature against the bot's stored webhook secret, and
//! appends accepted events to `bots/webhook-inbox.jsonl` for the desktop app to run.

use serde_json::{Value, json};

use super::http::{Header, HttpError, Request, Response};
use super::inner::Inner;
use super::store::fsio::open_private_append;

/// Service name bot secrets are stored under (matches `lumen-bots`).
const SECRET_SERVICE: &str = "lumen.bots";
/// Inbox file under the bots directory.
const INBOX_FILE: &str = "webhook-inbox.jsonl";
/// Lock shared with the app's intake (matches `lumen-bots`).
const INBOX_LOCK: &str = "webhook-inbox.jsonl.lock";
const INBOX_WAIT: std::time::Duration = std::time::Duration::from_secs(2);
/// Most payload bytes accepted or stored per delivery.
const PAYLOAD_CAP: usize = 24_000;
/// Most webhook entries read from one bot record.
const HOOKS_CAP: usize = 32;

/// What a verified delivery carries.
#[derive(Debug)]
struct Delivery {
    provider: String,
    event: String,
    delivery: String,
}

#[derive(Debug)]
struct HookConfig {
    provider: String,
    enabled: bool,
    events: Vec<String>,
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn bots_dir(inner: &Inner) -> std::path::PathBuf {
    inner.config.data_dir.join("bots")
}

/// Find the enabled webhook config `hook_id` of `bot_id` in `bots.json`.
fn find_hook(inner: &Inner, bot_id: &str, hook_id: &str) -> Option<HookConfig> {
    let text = std::fs::read_to_string(bots_dir(inner).join("bots.json")).ok()?;
    let bots: Value = serde_json::from_str(&text).ok()?;
    let bot = bots
        .as_array()?
        .iter()
        .find(|bot| bot.get("id").and_then(Value::as_str) == Some(bot_id))?;
    let hooks = bot.get("webhooks")?.as_array()?;
    if hooks.len() > HOOKS_CAP {
        return None;
    }
    let hook = hooks
        .iter()
        .find(|hook| hook.get("id").and_then(Value::as_str) == Some(hook_id))?;
    Some(HookConfig {
        provider: hook
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        enabled: hook.get("enabled").and_then(Value::as_bool).unwrap_or(true),
        events: hook
            .get("events")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// The signing secret of `hook_id` of `bot_id` from `bots/secrets.json`.
fn find_secret(inner: &Inner, bot_id: &str, hook_id: &str) -> Option<String> {
    let text = std::fs::read_to_string(bots_dir(inner).join("secrets.json")).ok()?;
    let map: std::collections::BTreeMap<String, String> = serde_json::from_str(&text).ok()?;
    let key = format!("{SECRET_SERVICE}\u{1f}{bot_id}:webhook:{hook_id}");
    map.get(&key)
        .map(|secret| secret.trim().to_owned())
        .filter(|secret| !secret.is_empty())
}

/// Constant-time comparison of two byte strings.
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
}

fn json_type(body: &[u8]) -> Option<Value> {
    serde_json::from_slice(body).ok()
}

fn clean_header(value: Option<&str>) -> String {
    value
        .unwrap_or_default()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(200)
        .collect()
}

/// Verify the delivery and return what to record.
fn verify(
    provider: &str,
    headers: &super::http::Headers,
    body: &[u8],
    secret: &str,
) -> Result<Delivery, HttpError> {
    match provider {
        // `git_hub`: how earlier builds stored a GitHub hook.
        "github" | "git_hub" => {
            let header = headers
                .first(Header::XHubSignature256)
                .ok_or(HttpError::new(401, "missing signature"))?;
            let provided = header
                .strip_prefix("sha256=")
                .ok_or(HttpError::new(401, "invalid signature"))?;
            let expected = lumen_share::sigv4::hmac_sha256_hex(secret.as_bytes(), body);
            if !constant_time_eq(provided.trim().as_bytes(), expected.as_bytes()) {
                return Err(HttpError::new(401, "invalid signature"));
            }
            Ok(Delivery {
                provider: "github".to_owned(),
                event: {
                    let name = clean_header(headers.first(Header::XGithubEvent));
                    if name.is_empty() {
                        "push".to_owned()
                    } else {
                        name
                    }
                },
                delivery: clean_header(headers.first(Header::XGithubDelivery)),
            })
        }
        "linear" => {
            let header = headers
                .first(Header::LinearSignature)
                .or_else(|| headers.first(Header::XLinearSignature))
                .ok_or(HttpError::new(401, "missing signature"))?;
            let expected = lumen_share::sigv4::hmac_sha256_hex(secret.as_bytes(), body);
            if !constant_time_eq(header.trim().as_bytes(), expected.as_bytes()) {
                return Err(HttpError::new(401, "invalid signature"));
            }
            let parsed = json_type(body);
            let event = parsed
                .as_ref()
                .and_then(|value| value.get("type"))
                .and_then(Value::as_str)
                .map(|name| {
                    name.chars()
                        .filter(|ch| !ch.is_control())
                        .take(80)
                        .collect::<String>()
                })
                .unwrap_or_else(|| "unknown".to_owned());
            let delivery = {
                let header = clean_header(headers.first(Header::XLinearDelivery));
                if !header.is_empty() {
                    header
                } else {
                    clean_header(headers.first(Header::XGithubDelivery))
                }
            };
            Ok(Delivery {
                provider: "linear".to_owned(),
                event,
                delivery,
            })
        }
        "generic" => {
            let bearer = headers
                .first(Header::Authorization)
                .and_then(|value| value.strip_prefix("Bearer "));
            let signature = headers
                .first(Header::XHubSignature256)
                .and_then(|value| value.strip_prefix("sha256="));
            let proven = match (bearer, signature) {
                (Some(token), _) => constant_time_eq(token.trim().as_bytes(), secret.as_bytes()),
                (None, Some(provided)) => {
                    let expected = lumen_share::sigv4::hmac_sha256_hex(secret.as_bytes(), body);
                    constant_time_eq(provided.trim().as_bytes(), expected.as_bytes())
                }
                (None, None) => return Err(HttpError::new(401, "missing signature")),
            };
            if !proven {
                return Err(HttpError::new(401, "invalid signature"));
            }
            let parsed = json_type(body);
            let event = ["event", "type"]
                .iter()
                .find_map(|key| parsed.as_ref()?.get(*key)?.as_str())
                .map(|name| clean_header(Some(name)))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "webhook".to_owned());
            Ok(Delivery {
                provider: "generic".to_owned(),
                event,
                delivery: String::new(),
            })
        }
        _ => Err(HttpError::new(404, "not found")),
    }
}

/// Handle one webhook delivery.
///
/// # Errors
/// 404 for an unknown bot or hook, 401 for a missing or wrong signature.
pub(crate) fn handle(
    inner: &Inner,
    bot_id: &str,
    hook_id: &str,
    req: &Request,
) -> Result<Response, HttpError> {
    if bot_id.is_empty()
        || hook_id.is_empty()
        || bot_id.len() > 96
        || hook_id.len() > 96
        || !bot_id
            .bytes()
            .chain(hook_id.bytes())
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(HttpError::new(404, "not found"));
    }
    let hook = find_hook(inner, bot_id, hook_id).ok_or(HttpError::new(404, "not found"))?;
    if !hook.enabled {
        return Err(HttpError::new(404, "not found"));
    }
    let secret = find_secret(inner, bot_id, hook_id).ok_or(HttpError::new(404, "not found"))?;
    let delivery = verify(&hook.provider, &req.headers, &req.body, &secret)?;
    if !hook.events.is_empty()
        && !hook
            .events
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&delivery.event))
    {
        return Ok(Response::json(202, &json!({"ok": true, "ignored": true})));
    }
    let payload = match json_type(&req.body) {
        Some(Value::String(text)) if text.len() > PAYLOAD_CAP => {
            Value::String(text.chars().take(PAYLOAD_CAP).collect())
        }
        Some(Value::Object(map)) => {
            let joined = Value::Object(map.clone()).to_string();
            if joined.len() > PAYLOAD_CAP {
                Value::String(joined.chars().take(PAYLOAD_CAP).collect())
            } else {
                Value::Object(map)
            }
        }
        Some(other) => other,
        None => Value::String(
            String::from_utf8_lossy(&req.body)
                .chars()
                .take(PAYLOAD_CAP)
                .collect(),
        ),
    };
    let record = json!({
        "at": unix_now(),
        "bot_id": bot_id,
        "hook_id": hook_id,
        "provider": delivery.provider,
        "event": delivery.event,
        "delivery": delivery.delivery,
        "payload": payload,
    });
    let dir = bots_dir(inner);
    std::fs::create_dir_all(&dir)
        .map_err(|err| HttpError::internal(format!("webhook dir: {err}")))?;
    // The app takes this lock to move the inbox away: no line lands in a file already read.
    let _lock = lumen_common::fslock::lock_file(&dir.join(INBOX_LOCK), INBOX_WAIT)
        .map_err(|err| HttpError::internal(format!("webhook inbox lock: {err}")))?;
    let path = dir.join(INBOX_FILE);
    let mut file = open_private_append(&path)
        .map_err(|err| HttpError::internal(format!("webhook inbox: {err}")))?;
    use std::io::Write;
    // One `write` per record: connection threads append to the same file at once.
    let line = format!("{record}\n");
    file.write_all(line.as_bytes())
        .map_err(|err| HttpError::internal(format!("webhook inbox: {err}")))?;
    Ok(Response::json(202, &json!({"ok": true})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pwa::http::{Headers, Method};

    fn setup(tag: &str) -> Result<(crate::test_dir::TestDir, Inner), String> {
        let dir = crate::test_dir::TestDir::new(tag)?;
        let bots = dir.join("bots");
        std::fs::create_dir_all(&bots).map_err(|e| e.to_string())?;
        std::fs::write(
            bots.join("bots.json"),
            r#"[{"id":"bot_1","name":"Ada","folder":"ada","webhooks":[{"id":"hook_1","provider":"github","enabled":true,"events":[]},{"id":"hook_2","provider":"linear","enabled":true,"events":["Issue"]},{"id":"hook_off","provider":"github","enabled":false,"events":[]},{"id":"hook_any","provider":"generic","enabled":true,"events":[]}]}]"#,
        )
        .map_err(|e| e.to_string())?;
        std::fs::write(
            bots.join("secrets.json"),
            "{\"lumen.bots\\u001fbot_1:webhook:hook_any\":\"any-secret\",\"lumen.bots\\u001fbot_1:webhook:hook_1\":\"gh-secret\",\"lumen.bots\\u001fbot_1:webhook:hook_2\":\"lin-secret\",\"lumen.bots\\u001fbot_1:webhook:hook_off\":\"gh-secret\"}",
        )
        .map_err(|e| e.to_string())?;
        let inner = Inner::new(
            super::super::CompanionConfig {
                bind: "127.0.0.1:7341".into(),
                data_dir: dir.to_path_buf(),
                workspace: dir.to_path_buf(),
                insecure_http: false,
                tls_proxy: false,
            },
            "123456".into(),
        )?;
        Ok((dir, inner))
    }

    fn post(body: &str, headers: Headers) -> Request {
        Request {
            method: Method::Post,
            target: "/api/bots/webhooks/bot_1/hook_1".into(),
            headers,
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn a_signed_github_delivery_is_accepted_and_written_once() -> Result<(), String> {
        let (dir, inner) = setup("webhook-github")?;
        let body = r#"{"action":"opened","number":7}"#;
        let sig = lumen_share::sigv4::hmac_sha256_hex(b"gh-secret", body.as_bytes());
        let req = post(
            body,
            Headers::default()
                .with(Header::XHubSignature256, &format!("sha256={sig}"))
                .with(Header::XGithubEvent, "pull_request")
                .with(Header::XGithubDelivery, "d-1"),
        );
        let response = handle(&inner, "bot_1", "hook_1", &req).expect("accepted");
        assert_eq!(response.status, 202);
        let lines = std::fs::read_to_string(dir.join("bots/webhook-inbox.jsonl"))
            .map_err(|e| e.to_string())?;
        let value: Value = serde_json::from_str(lines.trim()).map_err(|e| e.to_string())?;
        assert_eq!(value["bot_id"], "bot_1");
        assert_eq!(value["provider"], "github");
        assert_eq!(value["event"], "pull_request");
        assert_eq!(value["payload"]["number"], 7);
        // Rejected signatures never reach the inbox.
        let bad = post(
            body,
            Headers::default().with(Header::XHubSignature256, "sha256=00"),
        );
        let err = handle(&inner, "bot_1", "hook_1", &bad).expect_err("rejected");
        assert_eq!(err.status, 401);
        let missing = post(body, Headers::default());
        assert_eq!(
            handle(&inner, "bot_1", "hook_1", &missing)
                .expect_err("missing")
                .status,
            401
        );
        let count = std::fs::read_to_string(dir.join("bots/webhook-inbox.jsonl"))
            .map_err(|e| e.to_string())?
            .lines()
            .count();
        assert_eq!(count, 1);
        Ok(())
    }

    #[test]
    fn an_append_racing_the_intake_read_is_neither_lost_nor_torn() -> Result<(), String> {
        const POSTS: usize = 200;
        let (dir, inner) = setup("webhook-intake-race")?;
        let body = r#"{"action":"opened"}"#;
        let sig = lumen_share::sigv4::hmac_sha256_hex(b"gh-secret", body.as_bytes());
        let req = post(
            body,
            Headers::default().with(Header::XHubSignature256, &format!("sha256={sig}")),
        );
        let bots = dir.join("bots");
        let inbox = bots.join(INBOX_FILE);
        let lock = || {
            lumen_common::fslock::lock_file(&bots.join(INBOX_LOCK), INBOX_WAIT)
                .map_err(|e| e.to_string())
        };
        std::thread::scope(|scope| {
            // While intake holds the lock nothing is appended.
            let held = lock()?;
            let first = scope.spawn(|| handle(&inner, "bot_1", "hook_1", &req).is_ok());
            std::thread::sleep(std::time::Duration::from_millis(200));
            assert!(!inbox.exists(), "the append waits for intake");
            drop(held);
            assert_eq!(first.join().ok(), Some(true));

            let writer =
                scope.spawn(|| (1..POSTS).all(|_| handle(&inner, "bot_1", "hook_1", &req).is_ok()));
            let mut read = 0;
            loop {
                let done = writer.is_finished();
                {
                    let _held = lock()?;
                    let batch = bots.join("batch");
                    if std::fs::rename(&inbox, &batch).is_ok() {
                        let text = std::fs::read_to_string(&batch).map_err(|e| e.to_string())?;
                        for line in text.lines() {
                            serde_json::from_str::<Value>(line).map_err(|e| e.to_string())?;
                            read += 1;
                        }
                    }
                }
                if done {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert_eq!(writer.join().ok(), Some(true));
            assert_eq!(read, POSTS);
            Ok(())
        })
    }

    #[test]
    fn linear_signature_and_event_filter_are_enforced() -> Result<(), String> {
        let (dir, inner) = setup("webhook-linear")?;
        let body = r#"{"action":"create","type":"Issue"}"#;
        let sig = lumen_share::sigv4::hmac_sha256_hex(b"lin-secret", body.as_bytes());
        let req = Request {
            method: Method::Post,
            target: "/api/bots/webhooks/bot_1/hook_2".into(),
            headers: Headers::default()
                .with(Header::LinearSignature, &sig)
                .with(Header::XLinearDelivery, "l-1"),
            body: body.as_bytes().to_vec(),
        };
        assert_eq!(
            handle(&inner, "bot_1", "hook_2", &req).expect("ok").status,
            202
        );
        let ignored_body = r#"{"action":"create","type":"Comment"}"#;
        let sig2 = lumen_share::sigv4::hmac_sha256_hex(b"lin-secret", ignored_body.as_bytes());
        let ignored = Request {
            method: Method::Post,
            target: "/api/bots/webhooks/bot_1/hook_2".into(),
            headers: Headers::default().with(Header::LinearSignature, &sig2),
            body: ignored_body.as_bytes().to_vec(),
        };
        let response = handle(&inner, "bot_1", "hook_2", &ignored).expect("ignored");
        assert!(String::from_utf8_lossy(&response.body).contains("ignored"));
        let lines = std::fs::read_to_string(dir.join("bots/webhook-inbox.jsonl"))
            .map_err(|e| e.to_string())?
            .lines()
            .count();
        assert_eq!(lines, 1);
        Ok(())
    }

    #[test]
    fn a_generic_hook_takes_the_secret_as_bearer_token_or_signature() -> Result<(), String> {
        let (dir, inner) = setup("webhook-generic")?;
        let body = r#"{"event":"deploy"}"#;
        let status = |headers: Headers| {
            handle(&inner, "bot_1", "hook_any", &post(body, headers))
                .map_or_else(|err| err.status, |response| response.status)
        };
        let sig = lumen_share::sigv4::hmac_sha256_hex(b"any-secret", body.as_bytes());
        assert_eq!(
            status(Headers::default().with(Header::Authorization, "Bearer any-secret")),
            202
        );
        assert_eq!(
            status(Headers::default().with(Header::XHubSignature256, &format!("sha256={sig}"))),
            202
        );
        assert_eq!(
            status(Headers::default().with(Header::Authorization, "Bearer wrong")),
            401
        );
        assert_eq!(status(Headers::default()), 401);
        let lines = std::fs::read_to_string(dir.join("bots/webhook-inbox.jsonl"))
            .map_err(|e| e.to_string())?;
        let first: Value = serde_json::from_str(lines.lines().next().unwrap_or_default())
            .map_err(|e| e.to_string())?;
        assert_eq!(first["event"], "deploy");
        assert_eq!(first["provider"], "generic");
        assert_eq!(lines.lines().count(), 2);
        Ok(())
    }

    #[test]
    fn unknown_disabled_or_bad_path_deliveries_are_404() -> Result<(), String> {
        let (_dir, inner) = setup("webhook-404")?;
        let req = post("{}", Headers::default());
        assert_eq!(
            handle(&inner, "bot_1", "hook_off", &req)
                .expect_err("disabled")
                .status,
            404
        );
        assert_eq!(
            handle(&inner, "bot_1", "nope", &req)
                .expect_err("unknown")
                .status,
            404
        );
        assert_eq!(
            handle(&inner, "nope", "hook_1", &req)
                .expect_err("bot")
                .status,
            404
        );
        assert_eq!(
            handle(&inner, "bot_1", "../x", &req)
                .expect_err("path")
                .status,
            404
        );
        Ok(())
    }

    #[test]
    fn concurrent_deliveries_each_keep_their_own_line() -> Result<(), String> {
        let (dir, inner) = setup("webhook-concurrent")?;
        let body = format!(r#"{{"event":"deploy","note":"{}"}}"#, "n".repeat(512));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..25 {
                        let request = post(
                            &body,
                            Headers::default().with(Header::Authorization, "Bearer any-secret"),
                        );
                        assert!(handle(&inner, "bot_1", "hook_any", &request).is_ok());
                    }
                });
            }
        });
        let lines = std::fs::read_to_string(dir.join("bots/webhook-inbox.jsonl"))
            .map_err(|e| e.to_string())?;
        assert_eq!(lines.lines().count(), 200);
        for line in lines.lines() {
            serde_json::from_str::<Value>(line).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
