//! `net.fetch` and `shell.openExternal`: https only, to hosts the user granted, never to private
//! or local addresses (the shared web policy resolves and vets every hop), redirects followed here
//! so each hop is checked against the grant again.

use super::caps::CapabilityKind;
use super::host::{
    HostContext, HostError, HostResult, NetRequest, code, obj, opt_str_param, str_param,
};
use lumen_common::web_policy::{self, ValidatedUrl};
use serde_json::{Value, json};
use std::time::Duration;

const MAX_BODY: usize = 1024 * 1024;
const MAX_RESPONSE: u64 = 2 * 1024 * 1024;
const MAX_HEADERS: usize = 32;
const DEFAULT_TIMEOUT_MS: u64 = 15_000;
const MAX_TIMEOUT_MS: u64 = 60_000;
const METHODS: [&str; 6] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"];
const FORBIDDEN_HEADERS: [&str; 8] = [
    "host",
    "content-length",
    "connection",
    "transfer-encoding",
    "upgrade",
    "te",
    "expect",
    "cookie",
];

fn denied(message: String, host: &str) -> HostError {
    HostError::new(code::DENIED, message)
        .with_data(json!({"capability": "net:fetch", "host": host}))
}

/// Parse `url`, require https, check the grant and the SSRF policy. The returned address list is
/// what the client must connect to.
fn vet(ctx: &HostContext, url: &str) -> Result<ValidatedUrl, HostError> {
    let (scheme, host, _, _) = web_policy::split_url(url).map_err(HostError::invalid)?;
    if scheme != "https" {
        return Err(HostError::invalid("only https:// addresses are allowed"));
    }
    if !ctx.scope_allows(CapabilityKind::NetFetch, &host) {
        return Err(denied(
            format!("the user has not granted network access to \"{host}\""),
            &host,
        ));
    }
    web_policy::validate_url_with(url, &|host, port| ctx.net.resolve(host, port))
        .map_err(|err| denied(err, &host))
}

pub(super) fn fetch(ctx: &HostContext, params: &Value) -> HostResult {
    let object = obj(params)?;
    let mut url = str_param(params, "url", 2048)?;
    let mut method = opt_str_param(params, "method", 8)?
        .unwrap_or_else(|| "GET".into())
        .to_ascii_uppercase();
    if !METHODS.contains(&method.as_str()) {
        return Err(HostError::invalid(
            "method: GET, HEAD, POST, PUT, PATCH or DELETE",
        ));
    }
    let headers = headers(object.get("headers"))?;
    let mut body = match object.get("body") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text.len() <= MAX_BODY => Some(text.clone().into_bytes()),
        Some(_) => return Err(HostError::invalid("body: a string of at most 1 MiB")),
    };
    let timeout = Duration::from_millis(
        object
            .get("timeoutMs")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_TIMEOUT_MS)
            .clamp(100, MAX_TIMEOUT_MS),
    );
    for hop in 0..=web_policy::MAX_REDIRECTS {
        let validated = vet(ctx, &url)?;
        let request = NetRequest {
            url: validated.normalized.clone(),
            host: validated.host.clone(),
            addrs: validated.addrs.clone(),
            method: method.clone(),
            headers: if hop == 0 {
                headers.clone()
            } else {
                headers
                    .iter()
                    .filter(|(name, _)| !name.eq_ignore_ascii_case("authorization"))
                    .cloned()
                    .collect()
            },
            body: body.clone(),
            timeout,
            max_bytes: MAX_RESPONSE,
        };
        let response = ctx.net.fetch_once(&request).map_err(HostError::failed)?;
        if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            let location = response
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value.clone());
            if let Some(location) = location {
                url = web_policy::resolve_redirect(&url, &location).map_err(HostError::failed)?;
                if matches!(response.status, 301..=303) && method != "HEAD" {
                    method = "GET".into();
                    body = None;
                }
                continue;
            }
        }
        let text = String::from_utf8_lossy(&response.body).into_owned();
        return Ok(json!({
            "status": response.status,
            "headers": response.headers.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
            "body": text,
            "truncated": response.truncated,
            "url": url,
        }));
    }
    Err(HostError::failed("too many redirects"))
}

fn headers(value: Option<&Value>) -> Result<Vec<(String, String)>, HostError> {
    let Some(Value::Object(map)) = value.filter(|v| !v.is_null()) else {
        return match value {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(_) => Err(HostError::invalid("headers: an object of strings")),
        };
    };
    if map.len() > MAX_HEADERS {
        return Err(HostError::invalid("headers: at most 32"));
    }
    let mut out = Vec::new();
    for (name, value) in map {
        let valid = !name.is_empty()
            && name.len() <= 64
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if !valid
            || FORBIDDEN_HEADERS.contains(&name.to_ascii_lowercase().as_str())
            || name.to_ascii_lowercase().starts_with("proxy-")
        {
            return Err(HostError::invalid(format!(
                "headers: \"{name}\" is not allowed"
            )));
        }
        let text = value
            .as_str()
            .filter(|v| v.len() <= 4096 && !v.chars().any(char::is_control))
            .ok_or_else(|| HostError::invalid(format!("headers.{name}: a plain string")))?;
        out.push((name.clone(), text.to_owned()));
    }
    Ok(out)
}

/// Open an https address in the user's browser, only for hosts the plugin holds `net:fetch` for.
pub(super) fn open_external(ctx: &HostContext, params: &Value) -> HostResult {
    let url = str_param(params, "url", 2048)?;
    let (scheme, host, _, _) = web_policy::split_url(&url).map_err(HostError::invalid)?;
    if scheme != "https" {
        return Err(HostError::invalid("only https:// addresses can be opened"));
    }
    if !ctx.scope_allows(CapabilityKind::NetFetch, &host) {
        return Err(denied(
            format!("the user has not granted \"{host}\" to this plugin"),
            &host,
        ));
    }
    ctx.bridge
        .call(&ctx.plugin_id, "shell.openExternal", &json!({"url": url}))
}
