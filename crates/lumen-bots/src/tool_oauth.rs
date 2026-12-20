//! Tool OAuth for bot MCP servers: RFC 9728 protected-resource metadata, RFC 8414 authorization
//! server metadata, dynamic client registration (RFC 7591), PKCE authorization code, token
//! exchange and refresh. Tokens are stored per bot home in `tool-oauth.json` (owner-only, 0600).

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::connector::net::{Http, MAX_RETRY_WAIT};
use crate::connector::validate_endpoint;
use lumen_core::timeutil::now_secs;
use lumen_integrations::oauth::Pkce;

/// File holding tool OAuth records in a bot home.
pub const OAUTH_FILE: &str = "tool-oauth.json";
/// Client name sent in dynamic registration.
pub const CLIENT_NAME: &str = "Lumen bot";
/// Refresh this many seconds before expiry.
const REFRESH_MARGIN: u64 = 60;
/// Request timeout for discovery and token calls.
const TIMEOUT: Duration = Duration::from_secs(20);

/// Protected-resource metadata (RFC 9728) and the selected authorization server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discovery {
    /// Resource identifier sent as `resource` (RFC 8707).
    pub resource: String,
    /// Authorization server issuer.
    pub issuer: String,
    /// Authorization endpoint.
    pub authorization_endpoint: String,
    /// Token endpoint.
    pub token_endpoint: String,
    /// Dynamic client registration endpoint, when the server offers one.
    pub registration_endpoint: Option<String>,
    /// Scopes requested.
    pub scope: String,
    /// PKCE methods the server advertises.
    pub code_challenge_methods: Vec<String>,
}

/// A registered OAuth client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientRegistration {
    pub client_id: String,
    pub client_secret: Option<String>,
}

/// A token endpoint answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenResponse {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<u64>,
    pub token_type: String,
    pub scope: String,
}

/// One stored sign-in for a bot tool server.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolOAuthRecord {
    /// MCP server URL.
    pub server: String,
    pub resource: String,
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: String,
    pub client_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    pub scope: String,
    pub access_token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Unix seconds when the access token expires (0 = no expiry reported).
    pub expires_at: u64,
    pub token_type: String,
}

/// A sign-in started and waiting for the browser redirect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInSession {
    pub discovery: Discovery,
    pub registration: ClientRegistration,
    pub pkce: Pkce,
    pub state: String,
    pub redirect_uri: String,
    pub authorize_url: String,
}

fn http() -> Http {
    Http::new(TIMEOUT)
}

fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    (!authority.is_empty()).then(|| format!("{scheme}://{authority}"))
}

fn path_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let path = rest.split(['?', '#']).next().unwrap_or("");
    let path = path.split_once('/').map_or("", |(_, path)| path);
    let trimmed = path.trim_matches('/');
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("/{trimmed}")
    }
}

fn str_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned()
}

fn strings_of(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn trim_slash(url: &str) -> &str {
    url.trim_end_matches('/')
}

fn well_known_auth(issuer: &str) -> Vec<String> {
    let issuer = trim_slash(issuer);
    let path = path_of(issuer);
    let base = origin(issuer).unwrap_or_else(|| issuer.to_owned());
    if path.is_empty() {
        vec![
            format!("{base}/.well-known/oauth-authorization-server"),
            format!("{base}/.well-known/openid-configuration"),
        ]
    } else {
        vec![
            format!("{base}/.well-known/oauth-authorization-server{path}"),
            format!("{issuer}/.well-known/openid-configuration"),
        ]
    }
}

fn resource_metadata_urls(server: &str) -> Vec<String> {
    let base = origin(server).unwrap_or_else(|| server.to_owned());
    let path = path_of(server);
    if path.is_empty() {
        vec![format!("{base}/.well-known/oauth-protected-resource")]
    } else {
        vec![
            format!("{base}/.well-known/oauth-protected-resource{path}"),
            format!("{base}/.well-known/oauth-protected-resource"),
        ]
    }
}

fn get_json(url: &str) -> Result<Value, String> {
    let reply = http()
        .get(url, &[("Accept", "application/json".to_owned())], &[])
        .map_err(|err| err.message)?;
    if !(200..300).contains(&reply.status) {
        return Err(format!("HTTP {} from {url}", reply.status));
    }
    Ok(reply.json)
}

/// Discover the authorization server for an MCP server URL (RFC 9728 then RFC 8414 / OIDC).
///
/// # Errors
/// The URL is not allowed, metadata is missing or malformed, or no PKCE S256 server is found.
pub fn discover(server_url: &str) -> Result<Discovery, String> {
    validate_endpoint(server_url)?;
    let server_url = server_url.trim();
    let mut resource_doc = None;
    for url in resource_metadata_urls(server_url) {
        if let Ok(doc) = get_json(&url) {
            if let (Some(resource), Some(servers)) = (
                doc.get("resource").and_then(Value::as_str),
                doc.get("authorization_servers").and_then(Value::as_array),
            ) && !servers.is_empty()
                && !resource.is_empty()
            {
                resource_doc = Some((url, resource.to_owned(), doc));
                break;
            }
        }
    }
    let (_, resource, doc) = resource_doc.ok_or_else(|| {
        "the server has no protected-resource metadata with an authorization server".to_owned()
    })?;
    let issuer = doc
        .get("authorization_servers")
        .and_then(Value::as_array)
        .and_then(|servers| servers.first())
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|issuer| !issuer.is_empty())
        .ok_or_else(|| "protected-resource metadata names no authorization server".to_owned())?;
    validate_endpoint(issuer)?;
    let mut auth_doc = None;
    for url in well_known_auth(issuer) {
        if let Ok(doc) = get_json(&url) {
            let named = str_of(&doc, "issuer");
            if !named.is_empty() && trim_slash(&named) == trim_slash(issuer) {
                auth_doc = Some(doc);
                break;
            }
        }
    }
    let auth = auth_doc.ok_or_else(|| {
        "the authorization server publishes no metadata naming its issuer".to_owned()
    })?;
    let authorization_endpoint = str_of(&auth, "authorization_endpoint");
    let token_endpoint = str_of(&auth, "token_endpoint");
    if authorization_endpoint.is_empty() || token_endpoint.is_empty() {
        return Err("authorization server metadata lacks its endpoints".to_owned());
    }
    validate_endpoint(&authorization_endpoint)?;
    validate_endpoint(&token_endpoint)?;
    let code_challenge_methods = strings_of(&auth, "code_challenge_methods_supported");
    if !code_challenge_methods.is_empty()
        && !code_challenge_methods.iter().any(|method| method == "S256")
    {
        return Err("the authorization server does not support PKCE S256".to_owned());
    }
    let registration_endpoint =
        Some(str_of(&auth, "registration_endpoint")).filter(|url| !url.is_empty());
    if let Some(endpoint) = &registration_endpoint {
        validate_endpoint(endpoint)?;
    }
    let scope = match str_of(&doc, "scope") {
        trimmed if !trimmed.is_empty() => trimmed,
        _ => strings_of(&doc, "scopes_supported").join(" "),
    };
    Ok(Discovery {
        resource,
        issuer: issuer.to_owned(),
        authorization_endpoint,
        token_endpoint,
        registration_endpoint,
        scope,
        code_challenge_methods,
    })
}

/// Register a public PKCE client at `discovery.registration_endpoint` (RFC 7591).
///
/// # Errors
/// No registration endpoint, a failed request or a response without a client id.
pub fn register_client(
    discovery: &Discovery,
    redirect_uri: &str,
    scope: &str,
) -> Result<ClientRegistration, String> {
    let endpoint = discovery
        .registration_endpoint
        .as_deref()
        .ok_or("the authorization server does not support dynamic client registration")?;
    let mut body = json!({
        "client_name": CLIENT_NAME,
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    if !scope.is_empty() {
        body["scope"] = Value::String(scope.to_owned());
    }
    let reply = http()
        .post_json(
            endpoint,
            &[("Accept", "application/json".to_owned())],
            &body,
            &[],
        )
        .map_err(|err| err.message)?;
    if !(200..300).contains(&reply.status) {
        return Err(format!(
            "client registration failed: HTTP {} ({})",
            reply.status,
            str_of(&reply.json, "error_description")
        ));
    }
    let client_id = str_of(&reply.json, "client_id");
    if client_id.is_empty() {
        return Err("client registration returned no client_id".to_owned());
    }
    let client_secret = Some(str_of(&reply.json, "client_secret")).filter(|s| !s.is_empty());
    Ok(ClientRegistration {
        client_id,
        client_secret,
    })
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Authorization URL for the browser (`response_type=code`, PKCE S256, `state`, `resource`).
#[must_use]
pub fn authorize_url(
    discovery: &Discovery,
    registration: &ClientRegistration,
    redirect_uri: &str,
    state: &str,
    pkce: &Pkce,
) -> String {
    let mut url = format!(
        "{}?response_type=code&client_id={}&redirect_uri={}&state={}&code_challenge={}&code_challenge_method=S256",
        discovery.authorization_endpoint,
        encode(&registration.client_id),
        encode(redirect_uri),
        encode(state),
        encode(&pkce.challenge),
    );
    if !discovery.scope.is_empty() {
        url.push_str(&format!("&scope={}", encode(&discovery.scope)));
    }
    if !discovery.resource.is_empty() {
        url.push_str(&format!("&resource={}", encode(&discovery.resource)));
    }
    url
}

fn parse_tokens(value: &Value) -> Result<TokenResponse, String> {
    let access_token = str_of(value, "access_token");
    if access_token.is_empty() {
        let detail = [str_of(value, "error_description"), str_of(value, "error")]
            .into_iter()
            .find(|text| !text.is_empty())
            .unwrap_or_else(|| "no access_token".to_owned());
        return Err(format!("token request failed: {detail}"));
    }
    Ok(TokenResponse {
        access_token,
        refresh_token: Some(str_of(value, "refresh_token")).filter(|s| !s.is_empty()),
        expires_in: value.get("expires_in").and_then(Value::as_u64),
        token_type: str_of(value, "token_type"),
        scope: str_of(value, "scope"),
    })
}

fn token_call(
    token_endpoint: &str,
    mut pairs: Vec<(&str, String)>,
    client_secret: Option<&str>,
) -> Result<TokenResponse, String> {
    if let Some(secret) = client_secret.filter(|s| !s.is_empty()) {
        pairs.push(("client_secret", secret.to_owned()));
    }
    let borrowed: Vec<(&str, &str)> = pairs
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    let reply = http()
        .post_form(
            token_endpoint,
            &[("Accept", "application/json".to_owned())],
            &borrowed,
            &[],
        )
        .map_err(|err| err.message)?;
    if let Some(wait) = reply.retry_after.filter(|wait| *wait <= MAX_RETRY_WAIT) {
        std::thread::sleep(wait);
        let reply = http()
            .post_form(
                token_endpoint,
                &[("Accept", "application/json".to_owned())],
                &borrowed,
                &[],
            )
            .map_err(|err| err.message)?;
        if !(200..300).contains(&reply.status) {
            return parse_tokens(&reply.json);
        }
        return parse_tokens(&reply.json);
    }
    parse_tokens(&reply.json)
}

/// Exchange an authorization code (with the PKCE verifier) for tokens.
///
/// # Errors
/// The token endpoint refused the code.
pub fn exchange_code(
    discovery: &Discovery,
    registration: &ClientRegistration,
    code: &str,
    redirect_uri: &str,
    pkce: &Pkce,
) -> Result<TokenResponse, String> {
    let mut pairs = vec![
        ("grant_type", "authorization_code".to_owned()),
        ("code", code.to_owned()),
        ("redirect_uri", redirect_uri.to_owned()),
        ("client_id", registration.client_id.clone()),
        ("code_verifier", pkce.verifier.clone()),
    ];
    if !discovery.resource.is_empty() {
        pairs.push(("resource", discovery.resource.clone()));
    }
    token_call(
        &discovery.token_endpoint,
        pairs,
        registration.client_secret.as_deref(),
    )
}

/// Start a sign-in: discovery, dynamic registration, PKCE and the browser URL.
///
/// # Errors
/// Discovery or registration failed.
pub fn begin(server_url: &str, redirect_uri: &str, state: &str) -> Result<SignInSession, String> {
    let discovery = discover(server_url)?;
    let registration = register_client(&discovery, redirect_uri, &discovery.scope)?;
    let pkce = Pkce::generate();
    let authorize_url = authorize_url(&discovery, &registration, redirect_uri, state, &pkce);
    Ok(SignInSession {
        discovery,
        registration,
        pkce,
        state: state.to_owned(),
        redirect_uri: redirect_uri.to_owned(),
        authorize_url,
    })
}

/// Finish a sign-in with the code from the redirect and build the stored record for `server_url`.
///
/// # Errors
/// The token exchange was refused.
pub fn finish(
    session: &SignInSession,
    server_url: &str,
    code: &str,
    now: u64,
) -> Result<ToolOAuthRecord, String> {
    let tokens = exchange_code(
        &session.discovery,
        &session.registration,
        code,
        &session.redirect_uri,
        &session.pkce,
    )?;
    Ok(ToolOAuthRecord {
        server: server_url.to_owned(),
        resource: session.discovery.resource.clone(),
        issuer: session.discovery.issuer.clone(),
        authorization_endpoint: session.discovery.authorization_endpoint.clone(),
        token_endpoint: session.discovery.token_endpoint.clone(),
        registration_endpoint: session
            .discovery
            .registration_endpoint
            .clone()
            .unwrap_or_default(),
        client_id: session.registration.client_id.clone(),
        client_secret: session.registration.client_secret.clone(),
        scope: if tokens.scope.is_empty() {
            session.discovery.scope.clone()
        } else {
            tokens.scope.clone()
        },
        access_token: tokens.access_token,
        refresh_token: tokens.refresh_token,
        expires_at: tokens
            .expires_in
            .map_or(0, |seconds| now.saturating_add(seconds)),
        token_type: tokens.token_type,
    })
}

/// Read a bot home's tool OAuth records; a missing or corrupt file is an empty map.
#[must_use]
pub fn load_records(home: &Path) -> BTreeMap<String, ToolOAuthRecord> {
    std::fs::read_to_string(home.join(OAUTH_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Save one record into the bot home's `tool-oauth.json` (owner-only) and return the map.
///
/// # Errors
/// The directory or file could not be written.
pub fn save_record(
    home: &Path,
    record: &ToolOAuthRecord,
) -> Result<BTreeMap<String, ToolOAuthRecord>, String> {
    let mut records = load_records(home);
    records.insert(record.server.clone(), record.clone());
    std::fs::create_dir_all(home).map_err(|err| err.to_string())?;
    let text = serde_json::to_string_pretty(&records).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(&home.join(OAUTH_FILE), text)
        .map_err(|err| err.to_string())?;
    Ok(records)
}

/// The stored record for `server` when its token is not about to expire.
#[must_use]
pub fn usable_token(home: &Path, server: &str, now: u64) -> Option<ToolOAuthRecord> {
    let record = load_records(home).remove(server)?;
    (record.expires_at == 0 || now.saturating_add(REFRESH_MARGIN) < record.expires_at)
        .then_some(record)
}

/// Refresh a stored record when its access token is due or `force` is set, saving rotated tokens.
///
/// # Errors
/// No refresh token was stored or the token endpoint refused the refresh.
pub fn refresh_record(
    home: &Path,
    server: &str,
    now: u64,
    force: bool,
) -> Result<ToolOAuthRecord, String> {
    let record = load_records(home)
        .remove(server)
        .ok_or("no stored sign-in for this server")?;
    if !force && record.expires_at != 0 && now.saturating_add(REFRESH_MARGIN) < record.expires_at {
        return Ok(record);
    }
    let refresh = record
        .refresh_token
        .as_deref()
        .filter(|token| !token.is_empty())
        .ok_or("the sign-in has no refresh token")?;
    let mut pairs = vec![
        ("grant_type", "refresh_token".to_owned()),
        ("refresh_token", refresh.to_owned()),
        ("client_id", record.client_id.clone()),
    ];
    if !record.resource.is_empty() {
        pairs.push(("resource", record.resource.clone()));
    }
    let tokens = token_call(
        &record.token_endpoint,
        pairs,
        record.client_secret.as_deref(),
    )?;
    let mut updated = record;
    updated.access_token = tokens.access_token;
    if let Some(rotated) = tokens.refresh_token {
        updated.refresh_token = Some(rotated);
    }
    updated.expires_at = tokens
        .expires_in
        .map_or(0, |seconds| now.saturating_add(seconds));
    if !tokens.token_type.is_empty() {
        updated.token_type = tokens.token_type;
    }
    if !tokens.scope.is_empty() {
        updated.scope = tokens.scope;
    }
    save_record(home, &updated)?;
    Ok(updated)
}

/// Remove one sign-in from the bot home.
///
/// # Errors
/// The file could not be written.
pub fn forget(home: &Path, server: &str) -> Result<(), String> {
    let mut records = load_records(home);
    if records.remove(server).is_none() {
        return Ok(());
    }
    let text = serde_json::to_string_pretty(&records).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(&home.join(OAUTH_FILE), text).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeHttp, HttpResponse};
    use lumen_core::testutil::TestDir;

    fn discovery_stub() -> FakeHttp {
        FakeHttp::start(|request| {
            let base = "http://127.0.0.1";
            let _ = base;
            match request.path.as_str() {
                "/.well-known/oauth-protected-resource/mcp" => HttpResponse::json(&json!({
                    "resource": "https://mcp.test/mcp",
                    "authorization_servers": ["http://127.0.0.1:1"],
                    "scopes_supported": ["read", "write"]
                })),
                "/.well-known/oauth-authorization-server" => HttpResponse::json(&json!({
                    "issuer": "http://127.0.0.1:1",
                    "authorization_endpoint": "http://127.0.0.1:1/authorize",
                    "token_endpoint": "http://127.0.0.1:1/token",
                    "registration_endpoint": "http://127.0.0.1:1/register",
                    "code_challenge_methods_supported": ["S256"]
                })),
                "/register" => HttpResponse::json(&json!({
                    "client_id": "client-1",
                    "client_secret": "secret-1"
                })),
                "/token" => {
                    let body = request.body.clone();
                    if body.contains("grant_type=refresh_token") {
                        assert!(body.contains("refresh_token=refresh-1"));
                        assert!(body.contains("client_secret=secret-1"));
                        HttpResponse::json(&json!({
                            "access_token": "access-2",
                            "refresh_token": "refresh-2",
                            "expires_in": 3600,
                            "token_type": "Bearer",
                            "scope": "read"
                        }))
                    } else {
                        assert!(body.contains("grant_type=authorization_code"));
                        assert!(body.contains("code=code-1"));
                        assert!(body.contains("code_verifier="));
                        assert!(body.contains("resource=https%3A%2F%2Fmcp.test%2Fmcp"));
                        HttpResponse::json(&json!({
                            "access_token": "access-1",
                            "refresh_token": "refresh-1",
                            "expires_in": 3600,
                            "token_type": "Bearer"
                        }))
                    }
                }
                _ => HttpResponse::status_json(404, &json!({"error": "not_found"})),
            }
        })
    }

    #[test]
    fn discovery_registration_pkce_and_code_exchange_work_against_a_stub() {
        let fake = discovery_stub();
        // Point the protected-resource metadata issuer at the stub's own origin by editing the
        // answer through a second stub that echoes its URL.
        let server = format!("{}/mcp", fake.url());
        let issuer_doc = fake.requests();
        let _ = issuer_doc;
        // The first stub names a fixed issuer; discovery rejects it only if metadata is absent, so
        // drive discovery through a stub whose issuer matches its own origin.
        let inner = FakeHttp::start(|request| match request.path.as_str() {
            "/.well-known/oauth-protected-resource/mcp" => {
                let origin = request.header("host").unwrap_or("127.0.0.1");
                HttpResponse::json(&json!({
                    "resource": format!("http://{origin}/mcp"),
                    "authorization_servers": [format!("http://{origin}")],
                    "scopes_supported": ["read"]
                }))
            }
            "/.well-known/oauth-authorization-server" => {
                let origin = request.header("host").unwrap_or("127.0.0.1");
                HttpResponse::json(&json!({
                    "issuer": format!("http://{origin}"),
                    "authorization_endpoint": format!("http://{origin}/authorize"),
                    "token_endpoint": format!("http://{origin}/token"),
                    "registration_endpoint": format!("http://{origin}/register"),
                    "code_challenge_methods_supported": ["S256"]
                }))
            }
            "/register" => HttpResponse::json(&json!({"client_id": "client-1"})),
            "/token" => HttpResponse::json(&json!({
                "access_token": "access-1", "refresh_token": "refresh-1", "expires_in": 3600
            })),
            _ => HttpResponse::status_json(404, &json!({"error": "not_found"})),
        });
        let server = format!("{}/mcp", inner.url());
        let discovery = discover(&server).expect("discovery");
        assert_eq!(discovery.resource, server);
        assert_eq!(discovery.issuer, inner.url());
        assert_eq!(discovery.scope, "read");
        let session = begin(&server, "http://127.0.0.1:9/callback", "state-1").expect("begin");
        assert!(session.authorize_url.contains("code_challenge_method=S256"));
        assert!(session.authorize_url.contains("resource="));
        assert_eq!(session.state, "state-1");
        let record = finish(&session, &server, "code-1", 100).expect("finish");
        assert_eq!(record.access_token, "access-1");
        assert_eq!(record.refresh_token.as_deref(), Some("refresh-1"));
        assert_eq!(record.expires_at, 3700);
        let home = TestDir::new("tool-oauth");
        save_record(&home, &record).expect("save");
        let mode = std::fs::metadata(home.join(OAUTH_FILE))
            .ok()
            .map(|meta| {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    meta.permissions().mode() & 0o777
                }
                #[cfg(not(unix))]
                {
                    let _ = meta;
                    0o600
                }
            })
            .unwrap_or(0);
        #[cfg(unix)]
        assert_eq!(mode, 0o600, "tool tokens are owner-only");
        assert!(usable_token(&home, &server, 200).is_some());
        assert!(
            usable_token(&home, &server, 3690).is_none(),
            "due for refresh"
        );
        let _ = fake;
    }

    #[test]
    fn refresh_rotates_tokens_and_forget_removes_the_record() {
        let fake = FakeHttp::start(|request| {
            assert_eq!(request.path, "/token");
            assert!(request.body.contains("grant_type=refresh_token"));
            assert!(request.body.contains("refresh_token=refresh-1"));
            HttpResponse::json(&json!({
                "access_token": "access-2",
                "refresh_token": "refresh-2",
                "expires_in": 3600,
                "token_type": "Bearer"
            }))
        });
        let home = TestDir::new("tool-oauth-refresh");
        let record = ToolOAuthRecord {
            server: "https://mcp.test/mcp".into(),
            client_id: "client-1".into(),
            token_endpoint: format!("{}/token", fake.url()),
            access_token: "access-1".into(),
            refresh_token: Some("refresh-1".into()),
            expires_at: 1,
            resource: "https://mcp.test/mcp".into(),
            ..ToolOAuthRecord::default()
        };
        save_record(&home, &record).expect("save");
        let refreshed = refresh_record(&home, &record.server, 100, false).expect("refresh");
        assert_eq!(refreshed.access_token, "access-2");
        assert_eq!(refreshed.refresh_token.as_deref(), Some("refresh-2"));
        let reloaded = load_records(&home);
        assert_eq!(reloaded[&record.server].access_token, "access-2");
        forget(&home, &record.server).expect("forget");
        assert!(load_records(&home).is_empty());
        // Nothing to refresh.
        assert!(refresh_record(&home, &record.server, 100, true).is_err());
    }
}
