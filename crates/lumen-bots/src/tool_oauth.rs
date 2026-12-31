//! Tool OAuth for bot MCP servers: RFC 9728 protected-resource metadata, RFC 8414 authorization
//! server metadata, a Client ID Metadata Document or else dynamic client registration (RFC 7591),
//! PKCE authorization code, token exchange and refresh. Tokens are stored per bot home in `tool-oauth.json` (owner-only, 0600),
//! each with the `issuer` whose client and tokens they are. A token goes only to the server it was
//! issued for, and `reach` says where the other requests may go.

use std::path::Path;

use lumen_common::percent::{decode_lossy, encode};
use serde_json::{Value, json};

use crate::connector::net::{MAX_RETRY_WAIT, Reply};
use lumen_common::visible::foreign_line;
use lumen_integrations::oauth::{ExpectedIssuer, Pkce};

mod hosts;
mod reach;
mod records;

pub use hosts::{AddressRole, PendingSignIn, SignInHosts, approve_hosts, is_approved, prepare};

pub use records::{
    OAUTH_FILE, ToolOAuthRecord, forget, load_records, refresh_record, save_record, usable_token,
};

use reach::{Place, Reach, is_redirect};

/// Client name sent in dynamic registration.
pub const CLIENT_NAME: &str = "Lumen";
/// The HTTPS address of Lumen's Client ID Metadata Document, which servers that accept one take
/// as the client id. Empty until the page is published
/// (`docs/development/mcp-client-metadata.md`); Lumen then registers dynamically.
pub const CLIENT_METADATA_URL: &str = "";
/// The newest MCP revision that still opens with `initialize`, which the sign-in probe sends.
const HANDSHAKE_VERSION: &str = "2025-11-25";
/// Why a server that offers no way to identify Lumen cannot be signed in to.
const NO_CLIENT_ID: &str = "Lumen cannot register with this authorization server: it offers no dynamic client registration and accepts no client ID document that Lumen has";
/// Ends the message about a server whose authorization server cannot be shown to do PKCE.
pub const NO_PKCE: &str =
    ": its authorization server does not list S256 in code_challenge_methods_supported";
/// Starts the refusal of metadata that describes another server.
const OTHER_RESOURCE: &str = "the server's sign-in metadata is for another address: ";
/// Why the answer of a token or registration endpoint was not used.
const REDIRECTED: &str =
    "the authorization server answered with a redirect, which Lumen does not follow with a sign-in";
/// Longest text of a server that is shown.
const SHOWN_CHARS: usize = 300;
/// Longest scope list asked for: it goes into the address the browser opens.
const MAX_SCOPE_CHARS: usize = 4_000;
const UNUSABLE: &str = "the authorization server sent an unusable ";
/// Longest address of the metadata: a person may have to read it.
const MAX_ENDPOINT_BYTES: usize = 2_000;
/// Largest client id, client secret or token.
const MAX_CREDENTIAL_BYTES: usize = 64 * 1024;

/// Protected-resource metadata (RFC 9728) and the selected authorization server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discovery {
    /// Resource identifier sent as `resource` (RFC 8707).
    pub resource: String,
    /// Authorization server issuer.
    pub issuer: String,
    /// The host's own metadata names that issuer for exactly this server, not a page that any
    /// tenant of the host could have written.
    pub host_vouches: bool,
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
    /// The server promises an `iss` parameter on its redirects (RFC 9207).
    pub iss_parameter_supported: bool,
    /// The server takes the address of a Client ID Metadata Document as the client id.
    pub client_id_metadata_supported: bool,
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

/// A sign-in started and waiting for the browser redirect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInSession {
    pub discovery: Discovery,
    pub registration: ClientRegistration,
    pub pkce: Pkce,
    pub state: String,
    pub redirect_uri: String,
    pub authorize_url: String,
    /// Where the code may be sent, as settled when the sign-in began.
    reach: Reach,
}

impl SignInSession {
    /// What the redirect must prove about its sender before the code goes anywhere.
    #[must_use]
    pub fn expected_issuer(&self) -> ExpectedIssuer {
        ExpectedIssuer {
            issuer: self.discovery.issuer.clone(),
            // Hosts that need more than this were approved by a person before the sign-in began.
            required: self.discovery.iss_parameter_supported,
        }
    }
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
            format!("{base}/.well-known/openid-configuration{path}"),
            format!("{issuer}/.well-known/openid-configuration"),
        ]
    }
}

/// One `name="value"` or `name=value` parameter of a `WWW-Authenticate` challenge.
fn challenge_param(header: &str, name: &str) -> Option<String> {
    let mut rest = header;
    loop {
        let (before, after) = rest.split_once('=')?;
        let key = before
            .rsplit([' ', ',', '\t'])
            .find(|part| !part.is_empty());
        let after = after.trim_start();
        let (value, next) = match after.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
            None => after.split_once(',').unwrap_or((after, "")),
        };
        if key.is_some_and(|key| key.eq_ignore_ascii_case(name)) {
            return Some(value.trim().to_owned()).filter(|value| !value.is_empty());
        }
        rest = next;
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

fn get_json(reach: &Reach, url: &str) -> Result<Value, String> {
    let reply = reach.get(url)?;
    if !(200..300).contains(&reply.status) {
        return Err(format!("HTTP {} from {url}", reply.status));
    }
    Ok(reply.json)
}

/// The answer to an MCP handshake without credentials: status and `WWW-Authenticate`.
fn handshake(reach: &Reach, server_url: &str) -> Result<(u16, Option<String>), String> {
    let handshake = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": HANDSHAKE_VERSION, "capabilities": {},
        "clientInfo": {"name": CLIENT_NAME, "version": env!("CARGO_PKG_VERSION")}}});
    let accept = "application/json, text/event-stream";
    let reply = reach.post_json(server_url, accept, &handshake)?;
    Ok((reply.status, reply.www_authenticate))
}

/// Whether `server_url` answers an MCP handshake without credentials with `401 Unauthorized`.
///
/// # Errors
/// The URL is not allowed or the server cannot be reached.
pub fn requires_sign_in(server_url: &str) -> Result<bool, String> {
    let server_url = server_url.trim();
    Ok(handshake(&Reach::of(server_url)?, server_url)?.0 == 401)
}

/// Whether a failed [`discover`] means the server must not be signed in to, not merely that it
/// offers no sign-in.
#[must_use]
pub fn is_refusal(reason: &str) -> bool {
    reason.ends_with(NO_PKCE)
        || reason.starts_with(OTHER_RESOURCE)
        || reason.starts_with(reach::TOO_NEAR)
        || reason.starts_with(UNUSABLE)
}

/// Whether a token for `resource` may go to `server_url`: they have one origin, and the
/// resource's path is the server's own or one above it.
fn covers(resource: &Place, server: &Place) -> bool {
    resource.same_origin(server)
        && server.is_below(resource)
        && (resource.query.is_none() || resource.query == server.query)
}

/// Whether metadata read at `address` may speak for the server at `server_url` (RFC 9728 section
/// 3.3): `resource` is that server, or a resource above it whose own well-known address this is.
/// The second part matters on a shared host: any page there can name the whole host in a
/// challenge, but only the host answers at its well-known address.
fn describes_server(resource: &str, address: &str, server_url: &str) -> bool {
    let (Some(named), Some(server)) = (Place::of(resource), Place::of_server(server_url)) else {
        return false;
    };
    covers(&named, &server)
        && (named.path == server.path
            || resource_metadata_urls(resource)
                .first()
                .and_then(|own| Place::of(own))
                .is_some_and(|own| Place::of(address) == Some(own)))
}

/// Whether metadata read at `address` is what the host itself says about exactly this server: it
/// is at the well-known address of the server, and `resource` is the server, query included.
fn host_vouches(resource: &str, address: &str, server_url: &str) -> bool {
    let own = resource_metadata_urls(server_url)
        .first()
        .and_then(|own| Place::of(own));
    own.is_some()
        && Place::of(address) == own
        && Place::of(resource) == Place::of_server(server_url)
}

/// The server's protected-resource metadata that names an authorization server, with whether the
/// host vouches for it: the address the `WWW-Authenticate` challenge gives, else the well-known
/// ones.
fn protected_resource(
    reach: &Reach,
    server_url: &str,
    challenge: Option<&str>,
) -> Result<(Value, bool), String> {
    let mut refused = None;
    let addresses = challenge
        .and_then(|header| challenge_param(header, "resource_metadata"))
        .into_iter()
        .chain(resource_metadata_urls(server_url));
    for address in addresses {
        let doc = match get_json(reach, &address) {
            Ok(doc) => doc,
            Err(reason) => {
                if reason.starts_with(reach::TOO_NEAR) {
                    refused = Some(reason);
                }
                continue;
            }
        };
        let resource = str_of(&doc, "resource");
        if resource.is_empty() || strings_of(&doc, "authorization_servers").is_empty() {
            continue;
        }
        if describes_server(&resource, &address, server_url) {
            let vouched = host_vouches(&resource, &address, server_url);
            return Ok((doc, vouched));
        }
        let shown = foreign_line(&resource, SHOWN_CHARS);
        refused = Some(format!("{OTHER_RESOURCE}{shown}"));
    }
    Err(refused.unwrap_or_else(|| {
        "the server has no protected-resource metadata with an authorization server".to_owned()
    }))
}

/// The scopes of a space-separated list that can be sent (RFC 6749 appendix A.4), up to the limit.
fn sendable_scope(list: &str) -> String {
    let mut scope = String::new();
    for one in list.split_whitespace() {
        let sendable = one
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\');
        if sendable && scope.len() + one.len() < MAX_SCOPE_CHARS {
            if !scope.is_empty() {
                scope.push(' ');
            }
            scope.push_str(one);
        }
    }
    scope
}

/// The metadata of `issuer` that names it (RFC 8414 section 3.3).
fn authorization_server(reach: &Reach, issuer: &str) -> Result<Value, String> {
    reach.check(issuer)?;
    well_known_auth(issuer)
        .iter()
        .filter_map(|url| get_json(reach, url).ok())
        // Identical, not merely equivalent (RFC 8414 section 3.3).
        .find(|doc| str_of(doc, "issuer") == issuer)
        .ok_or_else(|| {
            "the authorization server publishes no metadata naming its issuer".to_owned()
        })
}

/// Discover the authorization server for an MCP server URL (RFC 9728 then RFC 8414 / OIDC).
///
/// # Errors
/// The URL is not allowed, metadata is missing, malformed or not the server's own, an address in
/// it may not be used, or it does not list PKCE S256.
pub fn discover(server_url: &str) -> Result<Discovery, String> {
    let server_url = server_url.trim();
    discover_within(&Reach::of(server_url)?, server_url)
}

fn discover_within(reach: &Reach, server_url: &str) -> Result<Discovery, String> {
    let challenge = handshake(reach, server_url)
        .ok()
        .and_then(|(_, header)| header);
    let (doc, host_vouches) = protected_resource(reach, server_url, challenge.as_deref())?;
    let issuer = strings_of(&doc, "authorization_servers")
        .into_iter()
        .next()
        .filter(|issuer| !issuer.is_empty())
        .ok_or_else(|| "protected-resource metadata names no authorization server".to_owned())?;
    let auth = authorization_server(reach, &issuer)?;
    let authorization_endpoint = str_of(&auth, "authorization_endpoint");
    let token_endpoint = str_of(&auth, "token_endpoint");
    if authorization_endpoint.is_empty() || token_endpoint.is_empty() {
        return Err("authorization server metadata lacks its endpoints".to_owned());
    }
    let registration_endpoint =
        Some(str_of(&auth, "registration_endpoint")).filter(|url| !url.is_empty());
    for (key, address) in [
        ("issuer", &issuer),
        ("authorization_endpoint", &authorization_endpoint),
        ("token_endpoint", &token_endpoint),
    ]
    .into_iter()
    .chain(
        registration_endpoint
            .iter()
            .map(|url| ("registration_endpoint", url)),
    ) {
        reach.check(address)?;
        if !is_usable_endpoint(address) {
            return Err(unusable(key));
        }
    }
    let code_challenge_methods = strings_of(&auth, "code_challenge_methods_supported");
    // An absent list means no PKCE: the client must not go on.
    if !code_challenge_methods.iter().any(|method| method == "S256") {
        return Err(format!("cannot sign in to {server_url}{NO_PKCE}"));
    }
    // The challenge's scopes are authoritative; the metadata's are the fallback.
    let scope = challenge
        .as_deref()
        .and_then(|header| challenge_param(header, "scope"))
        .unwrap_or_else(|| match str_of(&doc, "scope") {
            trimmed if !trimmed.is_empty() => trimmed,
            _ => strings_of(&doc, "scopes_supported").join(" "),
        });
    let flag = |key: &str| auth.get(key).and_then(Value::as_bool).unwrap_or(false);
    Ok(Discovery {
        resource: str_of(&doc, "resource"),
        issuer,
        host_vouches,
        authorization_endpoint,
        token_endpoint,
        registration_endpoint,
        scope: sendable_scope(&scope),
        code_challenge_methods,
        iss_parameter_supported: flag("authorization_response_iss_parameter_supported"),
        client_id_metadata_supported: flag("client_id_metadata_document_supported"),
    })
}

/// What a refused request says about itself, fit to be shown.
fn error_detail(reply: &Value) -> Option<String> {
    [str_of(reply, "error_description"), str_of(reply, "error")]
        .into_iter()
        .find(|text| !text.is_empty())
        .map(|text| foreign_line(&text, SHOWN_CHARS))
}

/// A token or client id of a server's answer; `None` when it is absent.
fn credential(reply: &Value, key: &str) -> Result<Option<String>, String> {
    let text = str_of(reply, key);
    if text.is_empty() {
        return Ok(None);
    }
    // RFC 6749 appendix A: printable ASCII, so it cannot end a header or a line.
    let sendable = text.bytes().all(|b| (0x20..0x7f).contains(&b));
    if sendable && text.len() <= MAX_CREDENTIAL_BYTES {
        Ok(Some(text))
    } else {
        Err(unusable(key))
    }
}

fn unusable(key: &str) -> String {
    format!("{UNUSABLE}{key}")
}

/// Whether an address of the metadata can be used as it is shown. A person reads it whole, so it
/// is bounded and its path is the one the host sees: no `..`, also not as `..;` (some servers drop
/// what follows a `;`), and no escaped `/`, `\` or `%`. A parameter of an authorization request
/// must not be in its query already. Lumen sends some of them itself, and a server may take the
/// first of two (RFC 6749 section 3.1 forbids both). The others widen the token or skip the page
/// that asks the person.
fn is_usable_endpoint(url: &str) -> bool {
    const RESERVED: [&str; 13] = [
        "audience",
        "authorization_details",
        "claims",
        "client_id",
        "prompt",
        "redirect_uri",
        "request",
        "request_uri",
        "resource",
        "response_mode",
        "response_type",
        "scope",
        "state",
    ];
    let Some(place) = Place::of(url).filter(|_| url.len() <= MAX_ENDPOINT_BYTES) else {
        return false;
    };
    let raw = place.path.to_ascii_lowercase();
    let path = decode_lossy(&place.path, false);
    let hidden = ["%25", "%2f", "%5c"].iter().any(|code| raw.contains(code))
        || path.split(['/', '\\']).any(|part| {
            let name = part.split(';').next().unwrap_or_default();
            name == "." || name == ".."
        });
    let query = place.query.unwrap_or_default();
    let planted = query.split(['&', ';']).any(|pair| {
        let name = decode_lossy(pair.split('=').next().unwrap_or_default(), true);
        // `state[]` and `state` are one parameter to some servers.
        let name = name.split('[').next().unwrap_or_default();
        let name = name.trim().to_ascii_lowercase();
        RESERVED.contains(&name.as_str()) || name.starts_with("code_challenge")
    });
    !hidden && !planted
}

/// Register a public PKCE client at `discovery.registration_endpoint` (RFC 7591).
///
/// # Errors
/// No registration endpoint, a failed request or a response without a client id.
fn register_client(
    reach: &Reach,
    discovery: &Discovery,
    redirect_uri: &str,
    scope: &str,
) -> Result<ClientRegistration, String> {
    let endpoint = discovery
        .registration_endpoint
        .as_deref()
        .ok_or(NO_CLIENT_ID)?;
    let mut body = json!({
        "client_name": CLIENT_NAME,
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        // A loopback redirect: OpenID servers assume "web" without this and refuse it.
        "application_type": "native",
    });
    if !scope.is_empty() {
        body["scope"] = Value::String(scope.to_owned());
    }
    let reply = reach.post_json(endpoint, "application/json", &body)?;
    if is_redirect(reply.status) {
        return Err(REDIRECTED.to_owned());
    }
    if !(200..300).contains(&reply.status) {
        return Err(format!(
            "client registration failed: HTTP {} ({})",
            reply.status,
            error_detail(&reply.json).unwrap_or_default()
        ));
    }
    Ok(ClientRegistration {
        client_id: credential(&reply.json, "client_id")?
            .ok_or("client registration returned no client_id")?,
        client_secret: credential(&reply.json, "client_secret")?,
    })
}

/// A Client ID Metadata Document address as the client id must be: HTTPS with a path.
fn is_client_id_url(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(host, path)| !host.is_empty() && !path.is_empty())
}

/// The client to sign in as: the metadata document at `document_url` when the server takes one,
/// else a fresh dynamic registration.
fn client_for(
    reach: &Reach,
    discovery: &Discovery,
    document_url: &str,
    redirect_uri: &str,
) -> Result<ClientRegistration, String> {
    if discovery.client_id_metadata_supported && is_client_id_url(document_url) {
        return Ok(ClientRegistration {
            client_id: document_url.to_owned(),
            client_secret: None,
        });
    }
    register_client(reach, discovery, redirect_uri, &discovery.scope)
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
    // The endpoint may have a query of its own, which stays (RFC 6749 section 3.1).
    let joint = match discovery.authorization_endpoint.split_once('?') {
        None => "?",
        Some((_, query)) if query.is_empty() || query.ends_with('&') => "",
        Some(_) => "&",
    };
    let mut url = format!(
        "{}{joint}response_type=code&client_id={}&redirect_uri={}&state={}&code_challenge={}&code_challenge_method=S256",
        discovery.authorization_endpoint,
        encode(&registration.client_id, b""),
        encode(redirect_uri, b""),
        encode(state, b""),
        encode(&pkce.challenge, b""),
    );
    if !discovery.scope.is_empty() {
        url.push_str(&format!("&scope={}", encode(&discovery.scope, b"")));
    }
    if !discovery.resource.is_empty() {
        url.push_str(&format!("&resource={}", encode(&discovery.resource, b"")));
    }
    url
}

fn parse_tokens(reply: &Reply) -> Result<TokenResponse, String> {
    if is_redirect(reply.status) {
        return Err(REDIRECTED.to_owned());
    }
    let value = &reply.json;
    let access_token = if (200..300).contains(&reply.status) {
        credential(value, "access_token")?
    } else {
        None
    };
    let Some(access_token) = access_token else {
        let detail = error_detail(value).unwrap_or_else(|| "no access_token".to_owned());
        return Err(format!("token request failed: {detail}"));
    };
    Ok(TokenResponse {
        access_token,
        refresh_token: credential(value, "refresh_token")?,
        expires_in: value.get("expires_in").and_then(Value::as_u64),
        token_type: str_of(value, "token_type"),
        scope: sendable_scope(&str_of(value, "scope")),
    })
}

fn token_call(
    reach: &Reach,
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
    let mut reply = reach.post_form(token_endpoint, &borrowed)?;
    if let Some(wait) = reply.retry_after.filter(|wait| *wait <= MAX_RETRY_WAIT) {
        std::thread::sleep(wait);
        reply = reach.post_form(token_endpoint, &borrowed)?;
    }
    parse_tokens(&reply)
}

/// Exchange an authorization code (with the PKCE verifier) for tokens.
///
/// # Errors
/// The token endpoint refused the code.
fn exchange_code(
    reach: &Reach,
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
        reach,
        &discovery.token_endpoint,
        pairs,
        registration.client_secret.as_deref(),
    )
}

/// Start a prepared sign-in: the client id, PKCE and the browser URL.
///
/// # Errors
/// The registration failed, or the sign-in leads to hosts nobody approved in `home`
/// ([`PendingSignIn::question`]): without a person present that is the end of it.
pub fn begin(
    pending: PendingSignIn,
    home: &Path,
    redirect_uri: &str,
    state: &str,
) -> Result<SignInSession, String> {
    begin_as(CLIENT_METADATA_URL, pending, home, redirect_uri, state)
}

fn begin_as(
    document_url: &str,
    pending: PendingSignIn,
    home: &Path,
    redirect_uri: &str,
    state: &str,
) -> Result<SignInSession, String> {
    if let Some(refusal) = pending.refusal(home) {
        return Err(refusal);
    }
    let (discovery, reach) = (pending.discovery, pending.reach);
    let registration = client_for(&reach, &discovery, document_url, redirect_uri)?;
    let pkce = Pkce::generate();
    let authorize_url = authorize_url(&discovery, &registration, redirect_uri, state, &pkce);
    Ok(SignInSession {
        discovery,
        registration,
        pkce,
        state: state.to_owned(),
        redirect_uri: redirect_uri.to_owned(),
        authorize_url,
        reach,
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
        &session.reach,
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
        host_vouches: Some(session.discovery.host_vouches),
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

#[cfg(test)]
mod hostile_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeHttp, HttpResponse};
    use lumen_common::testutil::TestDir;

    #[test]
    fn discovery_registration_pkce_and_code_exchange_work_against_a_stub() {
        // Discovery validates that the metadata issuer matches the requested issuer, so the stub
        // echoes its own origin.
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
        let home = TestDir::new("tool-oauth");
        let pending = prepare(&server).expect("prepare");
        let session =
            begin(pending, &home, "http://127.0.0.1:9/callback", "state-1").expect("begin");
        assert!(session.authorize_url.contains("code_challenge_method=S256"));
        assert!(session.authorize_url.contains("resource="));
        assert_eq!(session.state, "state-1");
        let record = finish(&session, &server, "code-1", 100).expect("finish");
        assert_eq!(record.access_token, "access-1");
        assert_eq!(record.refresh_token.as_deref(), Some("refresh-1"));
        assert_eq!(record.expires_at, 3700);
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
        assert_eq!(mode, 0o600, "tool tokens are owner-only");
        assert!(usable_token(&home, &server, 200).is_some());
        assert!(
            usable_token(&home, &server, 3690).is_none(),
            "due for refresh"
        );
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
            server: format!("{}/mcp", fake.url()),
            issuer: fake.url(),
            client_id: "client-1".into(),
            token_endpoint: format!("{}/token", fake.url()),
            access_token: "access-1".into(),
            refresh_token: Some("refresh-1".into()),
            expires_at: 1,
            resource: format!("{}/mcp", fake.url()),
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

    #[test]
    fn the_challenge_names_the_metadata_and_scope_and_a_path_issuer_is_found() {
        let fake = FakeHttp::start(|request| {
            let origin = format!("http://{}", request.header("host").unwrap_or("127.0.0.1"));
            match request.path.as_str() {
                "/mcp" => HttpResponse::status_json(401, &json!({})).with_header(
                    "WWW-Authenticate",
                    &format!(
                        "Bearer error=\"invalid_token\", resource_metadata=\"{origin}/meta\", scope=\"files:read a,b\""
                    ),
                ),
                "/meta" => HttpResponse::json(&json!({
                    "resource": format!("{origin}/mcp"),
                    "authorization_servers": [format!("{origin}/tenant")],
                    "scopes_supported": ["everything"]
                })),
                // OpenID discovery with the path inserted, the second place the spec lists.
                "/.well-known/openid-configuration/tenant" => HttpResponse::json(&json!({
                    "issuer": format!("{origin}/tenant"),
                    "authorization_endpoint": format!("{origin}/authorize"),
                    "token_endpoint": format!("{origin}/token"),
                    "code_challenge_methods_supported": ["S256"],
                    "authorization_response_iss_parameter_supported": true
                })),
                _ => HttpResponse::status_json(404, &json!({})),
            }
        });
        let discovery = discover(&format!("{}/mcp", fake.url())).expect("discovery");
        assert_eq!(discovery.scope, "files:read a,b");
        assert_eq!(discovery.issuer, format!("{}/tenant", fake.url()));
        assert!(discovery.iss_parameter_supported);
    }

    #[test]
    fn an_issuer_that_only_looks_alike_is_refused() {
        let fake = FakeHttp::start(|request| {
            let origin = format!("http://{}", request.header("host").unwrap_or("127.0.0.1"));
            match request.path.as_str() {
                "/.well-known/oauth-protected-resource" => HttpResponse::json(&json!({
                    "resource": origin,
                    "authorization_servers": [origin]
                })),
                "/.well-known/oauth-authorization-server" => HttpResponse::json(&json!({
                    "issuer": format!("{origin}/"),
                    "authorization_endpoint": format!("{origin}/authorize"),
                    "token_endpoint": format!("{origin}/token"),
                    "code_challenge_methods_supported": ["S256"]
                })),
                _ => HttpResponse::status_json(404, &json!({})),
            }
        });
        let refused = discover(&fake.url()).expect_err("refused");
        assert_eq!(
            refused,
            "the authorization server publishes no metadata naming its issuer"
        );
    }

    #[test]
    fn tokens_are_not_refreshed_once_the_server_names_another_issuer() {
        let fake = FakeHttp::start(|request| {
            let origin = format!("http://{}", request.header("host").unwrap_or("127.0.0.1"));
            match request.path.as_str() {
                "/.well-known/oauth-protected-resource/mcp" => HttpResponse::json(&json!({
                    "resource": format!("{origin}/mcp"),
                    "authorization_servers": [format!("{origin}/new")]
                })),
                _ => HttpResponse::status_json(404, &json!({})),
            }
        });
        let home = TestDir::new("tool-oauth-moved");
        let record = ToolOAuthRecord {
            server: format!("{}/mcp", fake.url()),
            issuer: format!("{}/old", fake.url()),
            client_id: "client-1".into(),
            token_endpoint: format!("{}/token", fake.url()),
            refresh_token: Some("refresh-1".into()),
            expires_at: 1,
            ..ToolOAuthRecord::default()
        };
        save_record(&home, &record).expect("save");
        assert!(refresh_record(&home, &record.server, 100, false).is_err());
        assert!(
            load_records(&home).is_empty(),
            "the old credentials are gone"
        );
        assert!(
            fake.requests()
                .iter()
                .all(|request| request.path != "/token")
        );
    }

    #[test]
    fn a_corrupt_file_is_kept_aside_before_the_next_save() {
        let home = TestDir::new("tool-oauth-corrupt");
        let path = home.join(OAUTH_FILE);
        std::fs::write(&path, "{\"https://a.test\": {broken").expect("write");
        assert!(load_records(&home).is_empty());
        let record = ToolOAuthRecord {
            server: "https://b.test/mcp".into(),
            ..ToolOAuthRecord::default()
        };
        save_record(&home, &record).expect("save");
        let kept = std::fs::read_to_string(lumen_core::fsutil::corrupt_copy_path(&path))
            .expect("corrupt copy");
        assert!(kept.contains("broken"));
        assert!(load_records(&home).contains_key("https://b.test/mcp"));
    }

    /// A server that wants sign-in, takes metadata documents when `documents`, and registers
    /// clients when `dynamic`.
    fn registering_server(documents: bool, dynamic: bool) -> FakeHttp {
        FakeHttp::start(move |request| {
            let origin = format!("http://{}", request.header("host").unwrap_or("127.0.0.1"));
            match request.path.as_str() {
                "/.well-known/oauth-protected-resource/mcp" => HttpResponse::json(&json!({
                    "resource": format!("{origin}/mcp"), "authorization_servers": [origin]
                })),
                "/.well-known/oauth-authorization-server" => {
                    let mut doc = json!({
                        "issuer": origin,
                        "authorization_endpoint": format!("{origin}/authorize"),
                        "token_endpoint": format!("{origin}/token"),
                        "code_challenge_methods_supported": ["S256"],
                        "client_id_metadata_document_supported": documents
                    });
                    if dynamic {
                        doc["registration_endpoint"] = json!(format!("{origin}/register"));
                    }
                    HttpResponse::json(&doc)
                }
                "/register" => HttpResponse::json(&json!({"client_id": "registered-1"})),
                _ => HttpResponse::status_json(404, &json!({})),
            }
        })
    }

    #[test]
    fn the_sign_in_probe_asks_for_a_protocol_version_that_exists() {
        let fake = FakeHttp::start(|_| HttpResponse::status_json(401, &json!({})));
        assert!(requires_sign_in(&format!("{}/mcp", fake.url())).expect("probe"));
        let body: Value = serde_json::from_str(&fake.requests()[0].body).expect("json");
        assert_eq!(body["params"]["protocolVersion"], "2025-11-25");
    }

    #[test]
    fn the_client_id_document_is_preferred_and_registration_is_the_fallback() {
        const DOCUMENT: &str = "https://lumen.test/oauth/client.json";
        let redirect = "http://127.0.0.1:9/callback";
        let home = TestDir::new("tool-oauth-client");
        let client = |documents, dynamic, document: &str| {
            let fake = registering_server(documents, dynamic);
            let server = format!("{}/mcp", fake.url());
            let pending = prepare(&server).expect("prepare");
            begin_as(document, pending, &home, redirect, "s").map(|session| {
                let registered = fake.requests().iter().any(|r| r.path == "/register");
                (session.registration.client_id, registered)
            })
        };
        let by_document = Ok((DOCUMENT.to_owned(), false));
        assert_eq!(client(true, true, DOCUMENT), by_document);
        assert_eq!(client(true, false, DOCUMENT), by_document);
        let registered = Ok(("registered-1".to_owned(), true));
        assert_eq!(client(false, true, DOCUMENT), registered);
        // No published page yet, or an address that cannot be a client id.
        assert_eq!(client(true, true, ""), registered);
        assert_eq!(client(true, true, "https://lumen.test"), registered);
        for (documents, document) in [(false, DOCUMENT), (true, "")] {
            let refused = Err(NO_CLIENT_ID.to_owned());
            assert_eq!(client(documents, false, document), refused);
        }
    }

    #[test]
    fn a_server_that_does_not_list_pkce_s256_is_refused_by_name() {
        for methods in [Value::Null, json!([]), json!(["plain"])] {
            let fake = FakeHttp::start(move |request| {
                let origin = format!("http://{}", request.header("host").unwrap_or("127.0.0.1"));
                match request.path.as_str() {
                    "/.well-known/oauth-protected-resource/mcp" => HttpResponse::json(&json!({
                        "resource": format!("{origin}/mcp"), "authorization_servers": [origin]
                    })),
                    "/.well-known/oauth-authorization-server" => {
                        let mut doc = json!({
                            "issuer": origin,
                            "authorization_endpoint": format!("{origin}/authorize"),
                            "token_endpoint": format!("{origin}/token"),
                            "registration_endpoint": format!("{origin}/register")
                        });
                        if !methods.is_null() {
                            doc["code_challenge_methods_supported"] = methods.clone();
                        }
                        HttpResponse::json(&doc)
                    }
                    _ => HttpResponse::status_json(404, &json!({})),
                }
            });
            let server = format!("{}/mcp", fake.url());
            let refused = Err(format!("cannot sign in to {server}{NO_PKCE}"));
            assert_eq!(discover(&server), refused);
            assert!(fake.requests().iter().all(|r| r.path != "/register"));
        }
    }
}
