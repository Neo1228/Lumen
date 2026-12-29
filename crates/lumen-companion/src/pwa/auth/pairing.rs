//! Pairing: exchange the one-time code (POST body only) for a device token.

use lumen_common::secrets::constant_time_eq;
use serde::Serialize;
use std::time::{Duration, Instant, SystemTime};

use super::session_cookie;
use super::token::issue_device;
use crate::pwa::assets;
use crate::pwa::http::url::query_param;
use crate::pwa::http::{Header, Headers, HttpError, Request, Response};
use crate::pwa::inner::Inner;
use crate::pwa::store::{AddError, invite, lock, sanitize_name};

const MAX_PAIR_FAILURES: u32 = 10;
/// How long the pairing code printed at start-up works. A code is typed within a minute or two; one
/// that lives for days (a log, a screenshot, a shell history) is a standing key to the machine.
pub(crate) const PAIRING_TTL: Duration = Duration::from_secs(crate::pwa::PAIRING_TTL_MINUTES * 60);
/// Wrong guesses in total (across windows) after which a code is burned. The window limit alone lets
/// an attacker try 10 codes a minute for as long as the code lives.
pub(crate) const MAX_TOTAL_FAILURES: u32 = 30;
const PAIR_FAILURE_WINDOW: Duration = Duration::from_secs(60);
/// How far the wall clock may step back under a running code (a time service correcting it).
pub(crate) const CLOCK_SKEW_SECS: u64 = 30;

/// Whether a code made at `issued` is too old now. The monotonic clock cannot be set, but on
/// Linux and macOS it stands still while the computer sleeps; the wall clock counts sleep but
/// can be set. Either one past the lifetime ends the code, and so does a wall clock that now
/// reads before the code was made.
pub(crate) fn code_expired(issued: Instant, issued_wall: SystemTime) -> bool {
    Instant::now().saturating_duration_since(issued) > PAIRING_TTL
        || match SystemTime::now().duration_since(issued_wall) {
            Ok(age) => age > PAIRING_TTL,
            Err(back) => back.duration() > Duration::from_secs(CLOCK_SKEW_SECS),
        }
}
const DEFAULT_DEVICE_NAME: &str = "Mobile device";

/// Failed-attempt counter over a sliding window; stops code brute-forcing.
#[derive(Debug)]
pub(crate) struct PairFailures {
    count: u32,
    total: u32,
    since: Instant,
}

impl PairFailures {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            count: 0,
            total: 0,
            since: now,
        }
    }

    /// True while another attempt is allowed; an expired window starts over.
    fn allows(&mut self, now: Instant) -> bool {
        if now.saturating_duration_since(self.since) >= PAIR_FAILURE_WINDOW {
            self.reset(now);
        }
        self.count < MAX_PAIR_FAILURES
    }

    /// Count a wrong guess; true when the code has now had too many guesses and must be burned.
    fn record_failure(&mut self) -> bool {
        self.count = self.count.saturating_add(1);
        self.total = self.total.saturating_add(1);
        self.total >= MAX_TOTAL_FAILURES
    }

    fn reset(&mut self, now: Instant) {
        self.count = 0;
        self.since = now;
    }
}

/// `{"device_id":..,"ok":true,"token":..}`, fields in key order.
#[derive(Serialize)]
struct PairedBody<'a> {
    device_id: &'a str,
    ok: bool,
    /// Devices signed out to make room, by name; the field is absent when there are none.
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    removed: &'a [String],
    token: &'a str,
}

fn wants_json(headers: &Headers) -> bool {
    headers.first(Header::Accept).is_some_and(|value| {
        value
            .as_bytes()
            .windows(super::super::http::JSON_MEDIA_TYPE.len())
            .any(|window| {
                window.eq_ignore_ascii_case(super::super::http::JSON_MEDIA_TYPE.as_bytes())
            })
    })
}

pub(crate) fn handle_pair_page() -> Response {
    assets::PAIR.response()
}

/// `POST /api/pair` with `{"code":"123456","name":"Phone"}`, or `{"secret":..}` from a scanned QR
/// code. Neither is ever in a request URL, so they cannot leak into access logs, `Referer` headers
/// or the service-worker cache.
pub(crate) fn handle_pair(inner: &Inner, req: &Request) -> Result<Response, HttpError> {
    let wants_json = wants_json(&req.headers);
    let media_type = req
        .headers
        .first(Header::ContentType)
        .and_then(|content_type| content_type.split(';').next())
        .map(str::trim)
        .unwrap_or("");
    let mut scanned = false;
    let (code, name) = if media_type.eq_ignore_ascii_case(super::super::http::JSON_MEDIA_TYPE) {
        let value: serde_json::Value = serde_json::from_slice(&req.body)
            .map_err(|_invalid| HttpError::bad_request("invalid json"))?;
        scanned = value.get("secret").is_some();
        let code = value
            .get(if scanned { "secret" } else { "code" })
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| HttpError::new(403, "invalid pairing code"))?
            .to_owned();
        let name = value
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(sanitize_name)
            .unwrap_or_default();
        (code, name)
    } else if media_type.eq_ignore_ascii_case("application/x-www-form-urlencoded") {
        let body = std::str::from_utf8(&req.body)
            .map_err(|_invalid| HttpError::bad_request("invalid form encoding"))?;
        let code = query_param(body, "code")
            .ok_or_else(|| HttpError::new(403, "invalid pairing code"))?
            .into_owned();
        let name = query_param(body, "name")
            .map(|raw| sanitize_name(&raw))
            .unwrap_or_default();
        (code, name)
    } else {
        return Err(HttpError::new(415, super::super::http::CONTENT_TYPE_ERROR));
    };
    let name = if name.is_empty() {
        DEFAULT_DEVICE_NAME.to_owned()
    } else {
        name
    };

    // Held across check, compare and count, so parallel guesses cannot slip past the limit.
    let mut pairing = lock(&inner.pairing);
    if !lock(&inner.pair_failures).allows(Instant::now()) {
        return Err(HttpError::new(429, "too many pairing attempts"));
    }
    // A code issued by `lumen pair new` works beside the start-up code.
    let invited = !scanned
        && invite::matches(
            &inner.config.data_dir,
            &code,
            lumen_core::timeutil::now_secs(),
            PAIRING_TTL.as_secs(),
        );
    if !invited {
        let expired = pairing.is_some()
            && code_expired(
                *lock(&inner.pairing_issued),
                *lock(&inner.pairing_issued_wall),
            );
        if expired {
            *pairing = None;
        }
        let matched = pairing.as_deref().is_some_and(|expected| {
            let expected = if scanned {
                inner.pairing_secret.as_str()
            } else {
                expected
            };
            constant_time_eq(code.as_bytes(), expected.as_bytes())
        });
        if !matched {
            let message = if expired {
                "pairing code expired; restart `lumen companion` for a new one"
            } else if pairing.is_none() {
                "pairing code already used"
            } else {
                "invalid pairing code"
            };
            // A wrong guess counts against every live code, whichever kind it was aimed at.
            if lock(&inner.pair_failures).record_failure() {
                *pairing = None;
            }
            invite::record_miss(&inner.config.data_dir, MAX_TOTAL_FAILURES);
            return Err(HttpError::new(403, message));
        }
    }

    let (token, device) = issue_device(&name);
    let device_id = device.id.clone();
    let removed = inner
        .devices
        .add(device)
        .map_err(|AddError::Persist(message)| HttpError::internal(message))?;
    // The code is single-use: only a stored device consumes it.
    if invited {
        invite::consume(&inner.config.data_dir);
    } else {
        *pairing = None;
    }
    drop(pairing);
    lock(&inner.pair_failures).reset(Instant::now());

    let cookie = session_cookie(&token, inner.cookies_secure(&req.headers));
    Ok(if wants_json {
        Response::json(
            200,
            &PairedBody {
                device_id: &device_id,
                ok: true,
                removed: &removed,
                token: &token,
            },
        )
        .with_header("Set-Cookie", cookie)
    } else {
        Response {
            status: 302,
            content_type: "text/plain; charset=utf-8",
            headers: vec![
                ("Location", "/".into()),
                ("Set-Cookie", cookie.into()),
                ("Cache-Control", "no-store".into()),
            ],
            body: Vec::new().into(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, secs: u64) -> Instant {
        base + Duration::from_secs(secs)
    }

    #[test]
    fn blocks_after_the_failure_cap_until_the_window_expires() {
        let base = Instant::now();
        let mut failures = PairFailures::new(base);
        for _ in 0..MAX_PAIR_FAILURES {
            assert!(failures.allows(at(base, 1)));
            let _ = failures.record_failure();
        }
        assert!(!failures.allows(at(base, 2)), "cap reached");
        assert!(!failures.allows(at(base, 59)));
        assert!(failures.allows(at(base, 60)), "window expired");
    }

    fn inner(tag: &str) -> (Inner, crate::test_dir::TestDir) {
        let dir = crate::test_dir::TestDir::new(&format!("pairing-{tag}"))
            .unwrap_or_else(|e| panic!("{e}"));
        let config = crate::pwa::CompanionConfig {
            bind: "127.0.0.1:0".into(),
            data_dir: dir.to_path_buf(),
            workspace: dir.to_path_buf(),
            insecure_http: false,
            tls_proxy: false,
        };
        (
            Inner::new(config, "123456".into()).unwrap_or_else(|err| panic!("{err}")),
            dir,
        )
    }

    fn pair(inner: &Inner, code: &str) -> Result<Response, HttpError> {
        let req = Request {
            method: crate::pwa::http::Method::Post,
            target: "/api/pair".into(),
            headers: Headers::default()
                .with(Header::Accept, crate::pwa::http::JSON_MEDIA_TYPE)
                .with(Header::ContentType, crate::pwa::http::JSON_MEDIA_TYPE),
            body: serde_json::to_vec(&serde_json::json!({"code": code, "name": "Test phone"}))
                .unwrap_or_default(),
        };
        handle_pair(inner, &req)
    }

    fn scan(inner: &Inner, secret: &str) -> Result<Response, HttpError> {
        let mut req = Request {
            method: crate::pwa::http::Method::Post,
            target: "/api/pair".into(),
            headers: Headers::default()
                .with(Header::Accept, crate::pwa::http::JSON_MEDIA_TYPE)
                .with(Header::ContentType, crate::pwa::http::JSON_MEDIA_TYPE),
            body: Vec::new(),
        };
        req.body = serde_json::to_vec(&serde_json::json!({"secret": secret})).unwrap_or_default();
        handle_pair(inner, &req)
    }

    /// Guess wrong `count` times, opening a new rate-limit window whenever this one is full, as a
    /// patient attacker would. Returns how many answers were 429.
    fn guess(inner: &Inner, count: u32, avoid: &str) -> u32 {
        let mut limited = 0;
        let mut guessed = 0;
        for value in 0.. {
            let code = format!("{value:06}");
            if code == avoid {
                continue;
            }
            match pair(inner, &code).err().map(|e| e.status) {
                Some(429) => {
                    limited += 1;
                    if let Some(past) = Instant::now().checked_sub(PAIR_FAILURE_WINDOW) {
                        lock(&inner.pair_failures).since = past;
                    }
                }
                status => assert_eq!(status, Some(403), "{code}"),
            }
            guessed += 1;
            if guessed == count {
                break;
            }
        }
        limited
    }

    #[test]
    fn guessing_an_invitation_after_the_start_up_code_is_used_is_limited_and_burns_it() {
        let (inner, dir) = inner("brute-invite");
        assert!(pair(&inner, "123456").is_ok());
        invite::issue(&dir, "777777", lumen_core::timeutil::now_secs())
            .unwrap_or_else(|err| panic!("{err}"));
        assert!(guess(&inner, 300, "777777") > 0, "never rate limited");
        lock(&inner.pair_failures).count = 0;
        assert_eq!(
            pair(&inner, "777777").err().map(|e| e.status),
            Some(403),
            "the invitation survived 300 guesses"
        );
    }

    #[test]
    fn scanned_secret_guesses_count_and_the_right_code_waits_out_the_limit() {
        let (inner, _dir) = inner("brute-secret");
        for _ in 0..MAX_PAIR_FAILURES {
            assert_eq!(scan(&inner, "0").err().map(|e| e.status), Some(403));
        }
        assert_eq!(pair(&inner, "123456").err().map(|e| e.status), Some(429));
    }

    #[test]
    fn a_scanned_secret_pairs_once_and_uses_up_the_code_too() {
        let (inner, _dir) = inner("scan");
        let secret = inner.pairing_secret.clone();
        assert_eq!(secret.len(), 32);
        assert!(scan(&inner, &secret).is_ok());
        assert_eq!(
            scan(&inner, &secret).err().map(|e| e.status),
            Some(403),
            "reused"
        );
        assert_eq!(pair(&inner, "123456").err().map(|e| e.status), Some(403));
    }

    #[test]
    fn a_wrong_or_expired_secret_is_refused() {
        let (inner, _dir) = inner("scan-bad");
        let secret = inner.pairing_secret.clone();
        for wrong in ["", "123456", &"0".repeat(32)] {
            assert_eq!(
                scan(&inner, wrong).err().map(|e| e.status),
                Some(403),
                "{wrong}"
            );
        }
        // The typed code is not a secret, and the secret is not a typed code.
        assert_eq!(pair(&inner, &secret).err().map(|e| e.status), Some(403));
        let Some(issued) = Instant::now().checked_sub(PAIRING_TTL + Duration::from_secs(1)) else {
            return;
        };
        *lock(&inner.pairing_issued) = issued;
        assert_eq!(
            scan(&inner, &secret).err().map(|e| e.status),
            Some(403),
            "expired"
        );
        assert!(inner.devices.snapshot().is_empty());
    }

    #[test]
    fn a_pairing_code_expires_even_when_correct() {
        let (inner, _dir) = inner("expiry");
        let issued = Instant::now().checked_sub(PAIRING_TTL + Duration::from_secs(1));
        let Some(issued) = issued else {
            return; // a clock too young to subtract from: nothing to test on this host
        };
        *lock(&inner.pairing_issued) = issued;
        let err = pair(&inner, "123456").err().map(|e| (e.status, e.message));
        assert!(
            matches!(&err, Some((403, message)) if message.contains("expired")),
            "{err:?}"
        );
        // The expired code stays dead; a fresh server start issues a new one.
        let again = pair(&inner, "123456").err().map(|e| e.status);
        assert_eq!(again, Some(403));
        assert!(lock(&inner.pairing).is_none());
    }

    #[test]
    fn a_code_expires_by_the_wall_clock_too_and_when_it_is_set_back() {
        // Asleep for two days: the monotonic clock barely moved, the wall clock did.
        for issued in [
            SystemTime::now() - PAIRING_TTL - Duration::from_secs(1),
            // Set back since the code was made: its age cannot be known.
            SystemTime::now() + Duration::from_secs(3600),
        ] {
            let (inner, _dir) = inner("wall-clock");
            *lock(&inner.pairing_issued_wall) = issued;
            let err = pair(&inner, "123456").err().map(|e| (e.status, e.message));
            assert!(
                matches!(&err, Some((403, message)) if message.contains("expired")),
                "{err:?}"
            );
        }
    }

    #[test]
    fn pairing_a_seventeenth_device_says_which_one_was_signed_out() {
        let (inner, _dir) = inner("evict");
        for number in 0..crate::pwa::store::MAX_DEVICES {
            let (_, mut device) = issue_device(&format!("Phone {number}"));
            device.last_seen_unix += number as u64;
            assert!(inner.devices.add(device).is_ok());
        }
        let body = pair(&inner, "123456").map(|response| response.body);
        let body: serde_json::Value = body
            .ok()
            .and_then(|body| serde_json::from_slice(&body).ok())
            .unwrap_or_default();
        assert_eq!(body["removed"], serde_json::json!(["Phone 0"]), "{body}");
    }

    #[test]
    fn a_fresh_correct_code_pairs_once() {
        let (inner, _dir) = inner("once");
        assert!(pair(&inner, "123456").is_ok());
        assert_eq!(
            pair(&inner, "123456").err().map(|e| e.status),
            Some(403),
            "single use"
        );
    }

    #[test]
    fn thirty_wrong_guesses_burn_the_code_even_across_rate_limit_windows() {
        let (inner, _dir) = inner("burn");
        for attempt in 0..MAX_TOTAL_FAILURES {
            // Slide the rate-limit window so only the total counter can stop the guesser.
            lock(&inner.pair_failures).reset(Instant::now());
            let _ = pair(&inner, &format!("{attempt:06}"));
        }
        lock(&inner.pair_failures).reset(Instant::now());
        // Even the right code no longer works: it was burned by the guessing.
        let err = pair(&inner, "123456").err().map(|e| e.message);
        assert!(
            err.as_deref().is_some_and(|m| m.contains("already used")),
            "{err:?}"
        );
    }
}
