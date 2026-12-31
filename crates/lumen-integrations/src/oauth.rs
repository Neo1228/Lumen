//! OAuth helpers that need no hosted broker: the RFC 8628 device flow (GitHub and GitLab, with a
//! client id the user supplies) and the RFC 7636 authorization-code flow with PKCE and a one-shot
//! loopback listener (Linear, when a client id is configured).

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use lumen_common::percent::decode_lossy;
use lumen_common::visible::foreign_line;
use serde_json::Value;

use crate::codec::{base64_encode, percent_encode};
use crate::error::IntegrationsError;
use crate::rest::Call;

/// Added to the polling interval after a `slow_down` answer (RFC 8628 section 3.5).
const SLOW_DOWN_STEP: u64 = 5;
/// Longest text of a server that is shown.
const SHOWN_CHARS: usize = 300;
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

/// What a refused request says about itself, fit to be shown.
fn error_detail(body: &Value) -> Option<String> {
    [string(body, "error_description"), string(body, "error")]
        .into_iter()
        .find(|text| !text.is_empty())
        .map(|text| foreign_line(&text, SHOWN_CHARS))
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
            let detail = error_detail(&body).unwrap_or_else(|| format!("HTTP {}", reply.status));
            return Err(IntegrationsError::Http(format!(
                "could not start the device sign-in: {detail}"
            )));
        }
        let code = DeviceCode {
            device_code: string(&body, "device_code"),
            user_code: foreign_line(&string(&body, "user_code"), SHOWN_CHARS),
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
                _ => Err(IntegrationsError::Http(format!(
                    "device sign-in failed: {}",
                    error_detail(&body).unwrap_or_default()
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
        Self::from_verifier(base64url(&lumen_common::random::bytes::<32>()))
    }

    /// The pair for a given verifier (tests use the RFC 7636 reference vector).
    #[must_use]
    pub(crate) fn from_verifier(verifier: String) -> Self {
        let digest = lumen_common::hash::sha256(verifier.as_bytes());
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
            let detail = error_detail(&body).unwrap_or_else(|| format!("HTTP {}", reply.status));
            IntegrationsError::Http(format!("token request failed: {detail}"))
        })
    }
}

/// A one-shot listener on `127.0.0.1:<random port>` that receives the browser redirect.
#[derive(Debug)]
pub struct Loopback {
    listener: TcpListener,
}

/// The authorization server a redirect must come from (RFC 9207).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpectedIssuer {
    /// `issuer` from the validated authorization server metadata, recorded before the redirect.
    pub issuer: String,
    /// A redirect without `iss` is refused: the metadata promises one
    /// (`authorization_response_iss_parameter_supported`), or its endpoints lie outside the
    /// issuer's origin.
    pub required: bool,
}

impl ExpectedIssuer {
    /// A present `iss` must be the same string; a missing one passes only when none is required.
    #[must_use]
    pub fn accepts(&self, iss: Option<&str>) -> bool {
        iss.map_or(!self.required, |iss| iss == self.issuer)
    }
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
    /// Timeout, cancellation, a provider error in the redirect, or a redirect without a code.
    pub fn wait(
        &self,
        expected_state: &str,
        timeout: Duration,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Callback, IntegrationsError> {
        self.wait_from(expected_state, None, timeout, cancel)
    }

    /// [`Self::wait`] that also refuses a redirect, successful or not, from another issuer.
    ///
    /// # Errors
    /// Those of [`Self::wait`], or an issuer mismatch.
    pub fn wait_from(
        &self,
        expected_state: &str,
        issuer: Option<&ExpectedIssuer>,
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
                    if let Some(result) = handle(stream, expected_state, issuer) {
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

/// The values of `key`, whose name may be escaped like its value (RFC 6749 appendix B).
fn query_values<'a>(query: &'a str, key: &'a str) -> impl Iterator<Item = String> + 'a {
    query.split('&').filter_map(move |pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        (decode_lossy(name, true) == key).then(|| decode_lossy(value, true))
    })
}

fn query_value(query: &str, key: &str) -> Option<String> {
    query_values(query, key).next()
}

/// Whether a parameter that decides something is there twice, which RFC 6749 section 3.1
/// forbids. An attacker may register a redirect address with an `iss` of its own in it, and the
/// honest server then adds the real one.
fn repeats_a_parameter(query: &str) -> bool {
    ["iss", "code", "state", "error"]
        .into_iter()
        .any(|key| query_values(query, key).nth(1).is_some())
}

fn respond(mut stream: std::net::TcpStream, status: &str, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn wrong_issuer(stream: std::net::TcpStream) -> Result<Callback, IntegrationsError> {
    respond(
        stream,
        "400 Bad Request",
        "Invalid sign-in response. You can close this tab.",
    );
    Err(IntegrationsError::Protocol(
        "the sign-in redirect did not come from the expected authorization server (issuer mismatch)"
            .into(),
    ))
}

fn handle(
    stream: std::net::TcpStream,
    expected_state: &str,
    issuer: Option<&ExpectedIssuer>,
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
    if repeats_a_parameter(query) {
        respond(stream, "400 Bad Request", "Invalid sign-in response.");
        // Without the request's state anyone on this machine could abort the sign-in.
        return query_values(query, "state")
            .any(|state| state == expected_state)
            .then(|| {
                Err(IntegrationsError::Protocol(
                    "the sign-in redirect repeats a parameter".into(),
                ))
            });
    }
    let state = query_value(query, "state").unwrap_or_default();
    // Without the request's state anyone on this machine could abort the sign-in.
    if state != expected_state {
        respond(stream, "400 Bad Request", "Invalid sign-in response.");
        return None;
    }
    let from_issuer =
        issuer.is_none_or(|expected| expected.accepts(query_value(query, "iss").as_deref()));
    if let Some(error) = query_value(query, "error") {
        // Another server's error text is neither shown nor acted on.
        if !from_issuer {
            return Some(wrong_issuer(stream));
        }
        respond(
            stream,
            "400 Bad Request",
            "Sign-in failed. You can close this tab.",
        );
        return Some(Err(IntegrationsError::Message(format!(
            "the provider returned an error: {}",
            foreign_line(&error, SHOWN_CHARS)
        ))));
    }
    let code = query_value(query, "code").unwrap_or_default();
    if code.is_empty() {
        respond(
            stream,
            "400 Bad Request",
            "Invalid sign-in response. You can close this tab.",
        );
        return Some(Err(IntegrationsError::Protocol(
            "the sign-in redirect has no code".into(),
        )));
    }
    if !from_issuer {
        return Some(wrong_issuer(stream));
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
    fn a_hosts_error_is_shown_short_and_visible() {
        let long = format!("no\\n\u{202E}{}", "x".repeat(5_000));
        let answer = format!(r#"{{"error":"bad","error_description":"{long}"}}"#);
        let paths = ["/login/device/code", "/login/oauth/access_token"];
        let fake = Fake::start(
            paths
                .map(|path| Route::new("POST", path, vec![Resp::json(400, &answer)]))
                .into(),
        );
        let flow = flow(&fake, DeviceHost::GitHub);
        let code = DeviceCode {
            device_code: "d".into(),
            user_code: "u".into(),
            verification_uri: "v".into(),
            verification_uri_complete: None,
            expires_in: 1,
            interval: 1,
        };
        for err in [
            flow.start().unwrap_err().to_string(),
            flow.poll(&code).unwrap_err().to_string(),
        ] {
            assert!(err.contains("no ‹U+202E›xxx"), "{err}");
            assert!(err.chars().count() < 400, "{}", err.len());
        }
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

    #[test]
    fn an_error_without_the_state_does_not_abort_the_sign_in() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let outcome = |query: &str| {
            let mut client = std::net::TcpStream::connect(address).unwrap();
            write!(client, "GET /callback?{query} HTTP/1.1\r\n\r\n").unwrap();
            handle(listener.accept().unwrap().0, "s1", None).map(|result| result.is_err())
        };
        assert_eq!(outcome("error=access_denied"), None);
        assert_eq!(outcome("error=access_denied&state=other"), None);
        assert_eq!(outcome("error=access_denied&state=s1"), Some(true));
    }

    #[test]
    fn a_redirect_without_the_state_does_not_end_the_sign_in() {
        let loopback = Loopback::bind().unwrap();
        let url = loopback.redirect_uri();
        let address = url
            .trim_start_matches("http://")
            .trim_end_matches("/callback")
            .to_owned();
        let browser = std::thread::spawn(move || {
            for query in [
                "code=x",
                "code=x&state=other",
                "state=other",
                "code=c1&state=s1",
            ] {
                let mut client = std::net::TcpStream::connect(&address).unwrap();
                write!(client, "GET /callback?{query} HTTP/1.1\r\n\r\n").unwrap();
                let mut answer = String::new();
                let _ = std::io::Read::read_to_string(&mut client, &mut answer);
                let real = query == "code=c1&state=s1";
                assert_eq!(
                    answer.starts_with("HTTP/1.1 200"),
                    real,
                    "{query}: {answer}"
                );
            }
        });
        let callback = loopback.wait("s1", Duration::from_secs(60), &|| false);
        assert_eq!(callback.unwrap().code, "c1");
        browser.join().unwrap();
    }

    #[test]
    fn a_redirect_with_the_state_and_no_code_ends_the_sign_in() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        write!(client, "GET /callback?state=s1 HTTP/1.1\r\n\r\n").unwrap();
        let outcome = handle(listener.accept().unwrap().0, "s1", None).expect("it ends");
        assert!(outcome.unwrap_err().to_string().contains("no code"));
    }

    #[test]
    fn a_redirect_that_repeats_a_parameter_is_refused() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let expected = ExpectedIssuer {
            issuer: "https://evil.test".to_owned(),
            required: true,
        };
        let outcome = |query: &str| {
            let mut client = std::net::TcpStream::connect(address).unwrap();
            write!(client, "GET /callback?{query} HTTP/1.1\r\n\r\n").unwrap();
            let stream = listener.accept().unwrap().0;
            handle(stream, "s1", Some(&expected)).map(|result| {
                result
                    .map(|callback| callback.code)
                    .map_err(|e| e.to_string())
            })
        };
        let evil = "iss=https%3A%2F%2Fevil.test";
        assert_eq!(
            outcome(&format!("{evil}&code=c&state=s1")),
            Some(Ok("c".to_owned()))
        );
        for query in [
            // A planted issuer before the one of the honest server, and after it.
            format!("{evil}&code=c&state=s1&iss=https%3A%2F%2Fhonest.test"),
            format!("code=c&state=s1&iss=https%3A%2F%2Fhonest.test&{evil}"),
            format!("{evil}&code=c&state=s1&%69ss=https%3A%2F%2Fhonest.test"),
            format!("{evil}&code=c&state=s1&iss"),
            format!("{evil}&code=c&code=d&state=s1"),
            format!("{evil}&code=c&state=s1&state=s2"),
            format!("{evil}&code=c&state=s2&state=s1"),
            format!("{evil}&error=a&error=b&state=s1"),
        ] {
            let refused = outcome(&query).expect("answered").expect_err(&query);
            assert!(
                refused.contains("repeats a parameter"),
                "{query}: {refused}"
            );
        }
        // Whoever does not know the state cannot end the sign-in this way.
        assert_eq!(outcome("code=c&code=d&state=x"), None);
    }

    #[test]
    fn a_present_issuer_must_match_exactly_and_a_promised_one_must_be_present() {
        let expected = |required| ExpectedIssuer {
            issuer: "https://auth.test".to_owned(),
            required,
        };
        for required in [false, true] {
            let expected = expected(required);
            assert!(expected.accepts(Some("https://auth.test")));
            // No normalising: a trailing slash or other case is another issuer.
            assert!(!expected.accepts(Some("https://auth.test/")));
            assert!(!expected.accepts(Some("https://AUTH.test")));
            assert_eq!(expected.accepts(None), !required);
        }
    }
}
