//! OAuth helpers that need no hosted broker: the RFC 8628 device flow (GitHub and GitLab, with a
//! client id the user supplies) and the RFC 7636 authorization-code flow with PKCE and a one-shot
//! loopback listener (Linear, when a client id is configured).

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::codec::{base64_encode, percent_encode, random_bytes};
use crate::error::IntegrationsError;
use crate::rest::Call;

/// Added to the polling interval after a `slow_down` answer (RFC 8628 section 3.5).
const SLOW_DOWN_STEP: u64 = 5;
/// Shortest polling interval honoured.
const MIN_INTERVAL: u64 = 1;
/// Fallback interval when the server omits one.
const DEFAULT_INTERVAL: u64 = 5;
/// Grant type of the device flow token request.
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// Which server dialect to speak.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceHost {
    /// GitHub: `/login/device/code`, `/login/oauth/access_token`.
    GitHub,
    /// GitLab 17.2+: `/oauth/authorize_device`, `/oauth/token`.
    GitLab,
}

/// A started device authorization: what to show the user and how to poll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceCode {
    /// Secret code the app polls with. Never shown.
    pub device_code: String,
    /// Code the user types on the verification page.
    pub user_code: String,
    /// Page the user opens.
    pub verification_uri: String,
    /// Page with the code prefilled, when the server offers it.
    pub verification_uri_complete: Option<String>,
    /// Seconds until the device code expires.
    pub expires_in: u64,
    /// Minimum seconds between polls.
    pub interval: u64,
}

/// An issued token.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenSet {
    /// The access token.
    pub access_token: String,
    /// Refresh token, when issued.
    pub refresh_token: Option<String>,
    /// Space- or comma-separated scopes granted.
    pub scope: String,
    /// Seconds the access token lives, when it expires.
    pub expires_in: Option<u64>,
}

impl std::fmt::Debug for TokenSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenSet")
            .field("scope", &self.scope)
            .field("expires_in", &self.expires_in)
            .field("tokens", &"<hidden>")
            .finish()
    }
}

/// Result of one poll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Poll {
    /// The user approved.
    Token(TokenSet),
    /// Not yet; poll again after the interval.
    Pending,
    /// Poll more slowly: the new minimum interval in seconds.
    SlowDown(u64),
    /// The device code expired.
    Expired,
    /// The user refused.
    Denied,
}

/// A device flow against one host.
#[derive(Clone, Debug)]
pub struct DeviceFlow {
    /// Server dialect.
    pub host: DeviceHost,
    /// Origin such as `https://github.com` (or a loopback URL in tests).
    pub base: String,
    /// The OAuth app's client id (supplied by the user).
    pub client_id: String,
    /// Space-separated scopes to request.
    pub scope: String,
}

fn string(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

impl DeviceFlow {
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base.trim_end_matches('/'))
    }

    /// Ask the host for a device and user code.
    ///
    /// # Errors
    /// The host answered with an error (unknown client id, device flow disabled) or was unreachable.
    pub fn start(&self) -> Result<DeviceCode, IntegrationsError> {
        let path = match self.host {
            DeviceHost::GitHub => "/login/device/code",
            DeviceHost::GitLab => "/oauth/authorize_device",
        };
        let reply = Call::new("POST", self.url(path))
            .form(&[("client_id", &self.client_id), ("scope", &self.scope)])
            .send()?;
        let body = reply.json().unwrap_or(Value::Null);
        if !reply.ok() || body.get("error").is_some() {
            let detail = [string(&body, "error_description"), string(&body, "error")]
                .into_iter()
                .find(|text| !text.is_empty())
                .unwrap_or_else(|| format!("HTTP {}", reply.status));
            return Err(IntegrationsError::Http(format!(
                "could not start the device sign-in: {detail}"
            )));
        }
        let code = DeviceCode {
            device_code: string(&body, "device_code"),
            user_code: string(&body, "user_code"),
            verification_uri: string(&body, "verification_uri"),
            verification_uri_complete: Some(string(&body, "verification_uri_complete"))
                .filter(|uri| !uri.is_empty()),
            expires_in: body
                .get("expires_in")
                .and_then(Value::as_u64)
                .unwrap_or(900),
            interval: body
                .get("interval")
                .and_then(Value::as_u64)
                .unwrap_or(DEFAULT_INTERVAL)
                .max(MIN_INTERVAL),
        };
        if code.device_code.is_empty()
            || code.user_code.is_empty()
            || code.verification_uri.is_empty()
        {
            return Err(IntegrationsError::Protocol(
                "the device authorization answer was incomplete".into(),
            ));
        }
        Ok(code)
    }

    /// Poll once.
    ///
    /// # Errors
    /// The host answered with an error other than the protocol's pending/slow-down/expired/denied.
    pub fn poll(&self, code: &DeviceCode) -> Result<Poll, IntegrationsError> {
        let path = match self.host {
            DeviceHost::GitHub => "/login/oauth/access_token",
            DeviceHost::GitLab => "/oauth/token",
        };
        let reply = Call::new("POST", self.url(path))
            .form(&[
                ("client_id", &self.client_id),
                ("device_code", &code.device_code),
                ("grant_type", DEVICE_GRANT),
            ])
            .send()?;
        let body = reply.json().unwrap_or(Value::Null);
        if let Some(error) = body.get("error").and_then(Value::as_str) {
            return match error {
                "authorization_pending" => Ok(Poll::Pending),
                "slow_down" => Ok(Poll::SlowDown(
                    body.get("interval")
                        .and_then(Value::as_u64)
                        .unwrap_or(code.interval + SLOW_DOWN_STEP),
                )),
                "expired_token" => Ok(Poll::Expired),
                "access_denied" => Ok(Poll::Denied),
                other => Err(IntegrationsError::Http(format!(
                    "device sign-in failed: {}",
                    [string(&body, "error_description"), other.to_owned()]
                        .into_iter()
                        .find(|t| !t.is_empty())
                        .unwrap_or_default()
                ))),
            };
        }
        token_from(&body).map(Poll::Token).ok_or_else(|| {
            IntegrationsError::Http(format!("device sign-in failed: HTTP {}", reply.status))
        })
    }

    /// Poll until the user decides, the code expires or `cancel` returns true. `sleep` waits between
    /// polls (tests pass a recorder instead of sleeping).
    ///
    /// # Errors
    /// The flow failed, expired, was denied or cancelled.
    pub fn wait(
        &self,
        code: &DeviceCode,
        sleep: &mut dyn FnMut(Duration),
        cancel: &dyn Fn() -> bool,
    ) -> Result<TokenSet, IntegrationsError> {
        let mut interval = code.interval.max(MIN_INTERVAL);
        let mut waited = 0u64;
        while waited <= code.expires_in {
            if cancel() {
                return Err(IntegrationsError::Message("sign-in cancelled".into()));
            }
            sleep(Duration::from_secs(interval));
            waited += interval;
            match self.poll(code)? {
                Poll::Token(token) => return Ok(token),
                Poll::Pending => {}
                Poll::SlowDown(next) => interval = next.max(interval + SLOW_DOWN_STEP),
                Poll::Expired => break,
                Poll::Denied => {
                    return Err(IntegrationsError::Message("sign-in was denied".into()));
                }
            }
        }
        Err(IntegrationsError::Message(
            "the sign-in code expired; start again".into(),
        ))
    }
}

fn token_from(body: &Value) -> Option<TokenSet> {
    let access_token = string(body, "access_token");
    if access_token.is_empty() {
        return None;
    }
    Some(TokenSet {
        access_token,
        refresh_token: Some(string(body, "refresh_token")).filter(|t| !t.is_empty()),
        scope: string(body, "scope"),
        expires_in: body.get("expires_in").and_then(Value::as_u64),
    })
}

/// Base64url without padding (RFC 7636 appendix A).
fn base64url(bytes: &[u8]) -> String {
    base64_encode(bytes)
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}

fn hex_bytes(hex: &str) -> Vec<u8> {
    (0..hex.len() / 2)
        .filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok())
        .collect()
}

/// A PKCE verifier and its S256 challenge.
#[derive(Clone, PartialEq, Eq)]
pub struct Pkce {
    /// Secret verifier (43 characters).
    pub verifier: String,
    /// `BASE64URL(SHA256(verifier))`.
    pub challenge: String,
}

impl std::fmt::Debug for Pkce {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pkce")
            .field("verifier", &"<hidden>")
            .finish()
    }
}

impl Pkce {
    /// Fresh random pair.
    #[must_use]
    pub fn generate() -> Self {
        Self::from_verifier(base64url(&random_bytes::<32>()))
    }

    /// The pair for a given verifier (tests use the RFC 7636 reference vector).
    #[must_use]
    pub fn from_verifier(verifier: String) -> Self {
        let digest = hex_bytes(&lumen_common::hash::sha256_hex(verifier.as_bytes()));
        Self {
            challenge: base64url(&digest),
            verifier,
        }
    }
}

/// Authorization-code flow settings for one provider.
#[derive(Clone, Debug)]
pub struct CodeFlow {
    /// Authorization endpoint (`https://linear.app/oauth/authorize`).
    pub authorize_url: String,
    /// Token endpoint (`https://api.linear.app/oauth/token`).
    pub token_url: String,
    /// The OAuth app's client id.
    pub client_id: String,
    /// Comma- or space-separated scopes, as the provider expects.
    pub scope: String,
}

impl CodeFlow {
    /// Linear's endpoints for `client_id`.
    #[must_use]
    pub fn linear(client_id: &str) -> Self {
        Self {
            authorize_url: "https://linear.app/oauth/authorize".into(),
            token_url: "https://api.linear.app/oauth/token".into(),
            client_id: client_id.to_owned(),
            scope: "read,write".into(),
        }
    }

    /// The URL the user opens in a browser.
    #[must_use]
    pub fn authorize(&self, redirect_uri: &str, state: &str, pkce: &Pkce) -> String {
        format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
            self.authorize_url,
            percent_encode(&self.client_id),
            percent_encode(redirect_uri),
            percent_encode(&self.scope),
            percent_encode(state),
            percent_encode(&pkce.challenge),
        )
    }

    /// Exchange the authorization `code` for tokens.
    ///
    /// # Errors
    /// The provider refused the code.
    pub fn exchange(
        &self,
        code: &str,
        redirect_uri: &str,
        pkce: &Pkce,
    ) -> Result<TokenSet, IntegrationsError> {
        self.token_request(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", &self.client_id),
            ("code_verifier", &pkce.verifier),
        ])
    }

    /// Use a refresh token for a new access token (refresh tokens may rotate: store the new one).
    ///
    /// # Errors
    /// The provider refused the refresh token.
    pub fn refresh(&self, refresh_token: &str) -> Result<TokenSet, IntegrationsError> {
        self.token_request(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", &self.client_id),
        ])
    }

    fn token_request(&self, pairs: &[(&str, &str)]) -> Result<TokenSet, IntegrationsError> {
        let reply = Call::new("POST", &self.token_url).form(pairs).send()?;
        let body = reply.json().unwrap_or(Value::Null);
        token_from(&body).ok_or_else(|| {
            let detail = [string(&body, "error_description"), string(&body, "error")]
                .into_iter()
                .find(|t| !t.is_empty())
                .unwrap_or_else(|| format!("HTTP {}", reply.status));
            IntegrationsError::Http(format!("token request failed: {detail}"))
        })
    }
}

/// A one-shot listener on `127.0.0.1:<random port>` that receives the browser redirect.
#[derive(Debug)]
pub struct Loopback {
    listener: TcpListener,
}

/// What the redirect carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Callback {
    /// Authorization code.
    pub code: String,
    /// The `state` echoed back.
    pub state: String,
}

impl Loopback {
    /// Bind a free loopback port.
    ///
    /// # Errors
    /// No port could be bound.
    pub fn bind() -> Result<Self, IntegrationsError> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| {
            IntegrationsError::Io(format!("could not open a loopback port: {err}"))
        })?;
        listener
            .set_nonblocking(true)
            .map_err(|err| IntegrationsError::Io(err.to_string()))?;
        Ok(Self { listener })
    }

    /// The redirect URI to register and send (`http://127.0.0.1:<port>/callback`).
    #[must_use]
    pub fn redirect_uri(&self) -> String {
        let port = self.listener.local_addr().map(|a| a.port()).unwrap_or(0);
        format!("http://127.0.0.1:{port}/callback")
    }

    /// Wait up to `timeout` for the redirect carrying `expected_state`; other requests get a 404.
    ///
    /// # Errors
    /// Timeout, cancellation, a provider error in the redirect, or a state mismatch.
    pub fn wait(
        &self,
        expected_state: &str,
        timeout: Duration,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Callback, IntegrationsError> {
        let deadline = Instant::now() + timeout;
        loop {
            if cancel() {
                return Err(IntegrationsError::Message("sign-in cancelled".into()));
            }
            if Instant::now() >= deadline {
                return Err(IntegrationsError::Message("sign-in timed out".into()));
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Some(result) = handle(stream, expected_state) {
                        return result;
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(err) => return Err(IntegrationsError::Io(err.to_string())),
            }
        }
    }
}

fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then(|| percent_decode(v))
    })
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                if let Ok(byte) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                    out.push(byte);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn respond(mut stream: std::net::TcpStream, status: &str, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn handle(
    stream: std::net::TcpStream,
    expected_state: &str,
) -> Option<Result<Callback, IntegrationsError>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).ok()?;
    let target = line.split_whitespace().nth(1)?.to_owned();
    let Some(query) = target.strip_prefix("/callback?") else {
        respond(stream, "404 Not Found", "Not found");
        return None;
    };
    if let Some(error) = query_value(query, "error") {
        respond(
            stream,
            "400 Bad Request",
            "Sign-in failed. You can close this tab.",
        );
        return Some(Err(IntegrationsError::Message(format!(
            "the provider returned an error: {error}"
        ))));
    }
    let state = query_value(query, "state").unwrap_or_default();
    let code = query_value(query, "code").unwrap_or_default();
    if state != expected_state || code.is_empty() {
        respond(
            stream,
            "400 Bad Request",
            "Invalid sign-in response. You can close this tab.",
        );
        return Some(Err(IntegrationsError::Protocol(
            "the sign-in redirect did not match the request (state mismatch)".into(),
        )));
    }
    respond(
        stream,
        "200 OK",
        "Signed in. You can close this tab and return to Lumen.",
    );
    Some(Ok(Callback { code, state }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{Fake, Resp, Route};

    fn flow(fake: &Fake, host: DeviceHost) -> DeviceFlow {
        DeviceFlow {
            host,
            base: fake.base.clone(),
            client_id: "Iv1.testclient".into(),
            scope: "repo read:org".into(),
        }
    }

    /// Reference response from the GitHub device flow documentation.
    const START: &str = r#"{"device_code":"3584d83530557fdd1f46af8289938c8ef79f9dc5","user_code":"WDJB-MJHT",
      "verification_uri":"https://github.com/login/device","expires_in":900,"interval":5}"#;

    #[test]
    fn start_posts_client_id_and_scope_and_parses_the_codes() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "/login/device/code",
            vec![Resp::json(200, START)],
        )]);
        let code = flow(&fake, DeviceHost::GitHub).start().unwrap();
        assert_eq!(code.user_code, "WDJB-MJHT");
        assert_eq!(code.interval, 5);
        assert_eq!(code.verification_uri_complete, None);
        let seen = &fake.seen()[0];
        assert_eq!(seen.header("accept"), Some("application/json"));
        assert!(
            seen.body.contains("client_id=Iv1.testclient")
                && seen.body.contains("scope=repo%20read%3Aorg"),
            "{}",
            seen.body
        );
    }

    #[test]
    fn start_surfaces_the_hosts_error() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "/login/device/code",
            vec![Resp::json(
                200,
                r#"{"error":"unauthorized_client","error_description":"The client is not authorized to use device flow."}"#,
            )],
        )]);
        let err = flow(&fake, DeviceHost::GitHub).start().unwrap_err();
        assert!(
            err.to_string()
                .contains("not authorized to use device flow"),
            "{err}"
        );
    }

    #[test]
    fn polling_honours_pending_slow_down_and_then_returns_the_token() {
        let fake = Fake::start(vec![
            Route::new("POST", "/login/device/code", vec![Resp::json(200, START)]),
            Route::new(
                "POST",
                "/login/oauth/access_token",
                vec![
                    Resp::json(200, r#"{"error":"authorization_pending"}"#),
                    Resp::json(200, r#"{"error":"slow_down","interval":10}"#),
                    Resp::json(200, r#"{"error":"authorization_pending"}"#),
                    Resp::json(
                        200,
                        r#"{"access_token":"gho_16C7e42F292c6912E7710c838347Ae178B4a","token_type":"bearer","scope":"repo,read:org"}"#,
                    ),
                ],
            ),
        ]);
        let flow = flow(&fake, DeviceHost::GitHub);
        let code = flow.start().unwrap();
        let mut sleeps = Vec::new();
        let token = flow
            .wait(&code, &mut |d| sleeps.push(d.as_secs()), &|| false)
            .unwrap();
        assert_eq!(
            token.access_token,
            "gho_16C7e42F292c6912E7710c838347Ae178B4a"
        );
        assert_eq!(token.scope, "repo,read:org");
        assert_eq!(
            sleeps,
            [5, 5, 10, 10],
            "slow_down raises the interval for later polls"
        );
        let poll = fake
            .seen()
            .into_iter()
            .find(|s| s.target.contains("access_token"))
            .unwrap();
        assert!(
            poll.body
                .contains("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code"),
            "{}",
            poll.body
        );
        assert!(poll.body.contains("device_code=3584d835"));
        assert!(!format!("{token:?}").contains("gho_"));
    }

    #[test]
    fn expiry_denial_and_cancellation_end_the_wait() {
        let code = DeviceCode {
            device_code: "d".into(),
            user_code: "u".into(),
            verification_uri: "v".into(),
            verification_uri_complete: None,
            expires_in: 900,
            interval: 5,
        };
        let expired = Fake::start(vec![Route::new(
            "POST",
            "access_token",
            vec![Resp::json(200, r#"{"error":"expired_token"}"#)],
        )]);
        let err = flow(&expired, DeviceHost::GitHub)
            .wait(&code, &mut |_| {}, &|| false)
            .unwrap_err();
        assert!(err.to_string().contains("expired"));
        let denied = Fake::start(vec![Route::new(
            "POST",
            "access_token",
            vec![Resp::json(200, r#"{"error":"access_denied"}"#)],
        )]);
        let err = flow(&denied, DeviceHost::GitHub)
            .wait(&code, &mut |_| {}, &|| false)
            .unwrap_err();
        assert!(err.to_string().contains("denied"));
        let err = flow(&denied, DeviceHost::GitHub)
            .wait(&code, &mut |_| {}, &|| true)
            .unwrap_err();
        assert!(err.to_string().contains("cancelled"));
    }

    #[test]
    fn a_code_that_never_gets_approved_times_out_by_its_lifetime() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "access_token",
            vec![Resp::json(200, r#"{"error":"authorization_pending"}"#)],
        )]);
        let code = DeviceCode {
            device_code: "d".into(),
            user_code: "u".into(),
            verification_uri: "v".into(),
            verification_uri_complete: None,
            expires_in: 12,
            interval: 5,
        };
        let mut sleeps = 0;
        let err = flow(&fake, DeviceHost::GitHub)
            .wait(&code, &mut |_| sleeps += 1, &|| false)
            .unwrap_err();
        assert!(err.to_string().contains("expired"));
        assert_eq!(sleeps, 3);
    }

    #[test]
    fn gitlab_uses_its_own_endpoints() {
        let fake = Fake::start(vec![
            Route::new(
                "POST",
                "/oauth/authorize_device",
                vec![Resp::json(
                    200,
                    r#"{"device_code":"d","user_code":"u","verification_uri":"https://gitlab.test/oauth/device","verification_uri_complete":"https://gitlab.test/oauth/device?user_code=u","expires_in":300,"interval":2}"#,
                )],
            ),
            Route::new(
                "POST",
                "/oauth/token",
                vec![Resp::json(
                    200,
                    r#"{"access_token":"glpat-x","refresh_token":"r","expires_in":7200,"scope":"api"}"#,
                )],
            ),
        ]);
        let flow = flow(&fake, DeviceHost::GitLab);
        let code = flow.start().unwrap();
        assert_eq!(
            code.verification_uri_complete.as_deref(),
            Some("https://gitlab.test/oauth/device?user_code=u")
        );
        let token = flow.wait(&code, &mut |_| {}, &|| false).unwrap();
        assert_eq!(token.refresh_token.as_deref(), Some("r"));
        assert_eq!(token.expires_in, Some(7200));
    }

    #[test]
    fn pkce_matches_the_rfc_7636_appendix_b_vector() {
        let pkce = Pkce::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into());
        assert_eq!(
            pkce.challenge,
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let random = Pkce::generate();
        assert_eq!(random.verifier.len(), 43);
        assert_ne!(random.verifier, Pkce::generate().verifier);
    }

    #[test]
    fn authorize_url_carries_pkce_and_state() {
        let pkce = Pkce::from_verifier("v".repeat(43));
        let url =
            CodeFlow::linear("cid").authorize("http://127.0.0.1:5000/callback", "st4te", &pkce);
        assert!(
            url.starts_with("https://linear.app/oauth/authorize?response_type=code&client_id=cid")
        );
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A5000%2Fcallback"));
        assert!(url.contains("state=st4te") && url.contains("code_challenge_method=S256"));
        assert!(!url.contains(&pkce.verifier));
    }

    #[test]
    fn code_exchange_and_refresh_post_the_verifier_and_rotating_refresh_token() {
        let fake = Fake::start(vec![Route::new(
            "POST",
            "/oauth/token",
            vec![
                Resp::json(
                    200,
                    r#"{"access_token":"lin_oauth_a","token_type":"Bearer","expires_in":86399,"refresh_token":"r1","scope":"read write"}"#,
                ),
                Resp::json(
                    200,
                    r#"{"access_token":"lin_oauth_b","refresh_token":"r2","expires_in":86399}"#,
                ),
                Resp::json(
                    400,
                    r#"{"error":"invalid_grant","error_description":"refresh token revoked"}"#,
                ),
            ],
        )]);
        let flow = CodeFlow {
            token_url: format!("{}/oauth/token", fake.base),
            ..CodeFlow::linear("cid")
        };
        let pkce = Pkce::from_verifier("v".repeat(43));
        let first = flow
            .exchange("the-code", "http://127.0.0.1:1/callback", &pkce)
            .unwrap();
        assert_eq!(first.refresh_token.as_deref(), Some("r1"));
        let second = flow.refresh("r1").unwrap();
        assert_eq!(second.refresh_token.as_deref(), Some("r2"));
        let err = flow.refresh("r2").unwrap_err();
        assert!(err.to_string().contains("refresh token revoked"));
        let seen = fake.seen();
        assert!(
            seen[0].body.contains("code_verifier=vvvv") && seen[0].body.contains("code=the-code")
        );
        assert!(
            seen[1]
                .body
                .contains("grant_type=refresh_token&refresh_token=r1")
        );
    }

    fn browser_hit(redirect: &str, query: &str) {
        let target = redirect.trim_start_matches("http://");
        let (host, _) = target.split_once('/').unwrap();
        let mut stream = std::net::TcpStream::connect(host).unwrap();
        write!(
            stream,
            "GET /callback?{query} HTTP/1.1\r\nHost: {host}\r\n\r\n"
        )
        .unwrap();
        let mut sink = String::new();
        let _ = std::io::Read::read_to_string(&mut stream, &mut sink);
    }

    #[test]
    fn the_loopback_listener_accepts_only_the_matching_state() {
        let listener = Loopback::bind().unwrap();
        let redirect = listener.redirect_uri();
        let r2 = redirect.clone();
        let handle = std::thread::spawn(move || {
            browser_hit(&r2, "code=abc&state=wrong");
        });
        let err = listener
            .wait("right", Duration::from_secs(5), &|| false)
            .unwrap_err();
        assert!(err.to_string().contains("state mismatch"));
        handle.join().unwrap();

        let listener = Loopback::bind().unwrap();
        let redirect = listener.redirect_uri();
        let handle = std::thread::spawn(move || browser_hit(&redirect, "code=a%20b&state=right"));
        let callback = listener
            .wait("right", Duration::from_secs(5), &|| false)
            .unwrap();
        assert_eq!(
            callback,
            Callback {
                code: "a b".into(),
                state: "right".into()
            }
        );
        handle.join().unwrap();
    }

    #[test]
    fn the_loopback_listener_times_out_and_cancels() {
        let listener = Loopback::bind().unwrap();
        assert!(
            listener
                .wait("s", Duration::from_millis(50), &|| false)
                .unwrap_err()
                .to_string()
                .contains("timed out")
        );
        assert!(
            listener
                .wait("s", Duration::from_secs(5), &|| true)
                .unwrap_err()
                .to_string()
                .contains("cancelled")
        );
    }
}
