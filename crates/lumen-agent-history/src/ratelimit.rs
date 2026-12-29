//! Provider rate-limit readers using the CLI's own login credentials, read-only.
//!
//! - Claude: `GET https://api.anthropic.com/api/oauth/usage` with the OAuth token from
//!   `~/.claude/.credentials.json`.
//! - Codex: `GET https://chatgpt.com/backend-api/wham/usage` with the token from
//!   `~/.codex/auth.json`, plus `x-codex-*` response headers.
//!
//! Tokens never appear in errors, logs or returned values. Production requests go through
//! `lumen_common::web_policy` validation; tests inject an `HttpGet` implementation backed by a
//! local fake server.

use std::fmt;
use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::util::parse_iso_secs;

pub const CLAUDE_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
pub const CODEX_USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const BODY_CAP: u64 = 512 * 1024;
/// Poll interval recommended to callers.
pub const POLL_INTERVAL_SECS: u64 = 15 * 60;
/// Focus staleness threshold recommended to callers.
pub const FOCUS_STALE_SECS: u64 = 5 * 60;

/// One rate-limit window (used percentage of a rolling period).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RateWindow {
    /// Stable id such as `five_hour`, `seven_day`, `primary`, `secondary`.
    pub id: String,
    /// Display label such as `5h` or `7d`.
    pub name: String,
    /// Percentage consumed, 0–100.
    pub used_percent: f64,
    /// Window length in minutes when known.
    pub window_minutes: Option<u32>,
    /// Unix seconds when the window resets, when known.
    pub resets_at: Option<u64>,
}

impl RateWindow {
    pub fn remaining_percent(&self) -> f64 {
        (100.0 - self.used_percent).clamp(0.0, 100.0)
    }
}

/// Parsed provider rate-limit reading for the popover and status bar chip.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProviderLimits {
    pub provider: String,
    pub plan: Option<String>,
    pub windows: Vec<RateWindow>,
    /// Unix seconds of the fetch.
    pub updated_at: u64,
    /// `"ok"` or `"error"`.
    pub status: String,
    pub error: Option<String>,
    /// Failure classification (`missing-credentials`, `stale-token`, `rate-limited`, ...).
    pub failure_kind: Option<String>,
    /// Unix seconds before which polling should not retry (from `Retry-After`).
    pub retry_at: Option<u64>,
    /// `"oauth"` or `"web"` or `"headers"`.
    pub source: String,
    /// Credit balance text for providers that report one.
    pub credits: Option<String>,
}

impl ProviderLimits {
    /// A reading that says why there are no figures.
    #[must_use]
    pub fn unavailable(provider: &str, kind: &str, message: &str, now: u64) -> Self {
        Self::error(provider, kind, message, "local", now)
    }

    fn error(provider: &str, kind: &str, message: &str, source: &str, now: u64) -> Self {
        Self {
            provider: provider.to_owned(),
            windows: Vec::new(),
            updated_at: now,
            status: "error".to_owned(),
            error: Some(message.to_owned()),
            failure_kind: Some(kind.to_owned()),
            retry_at: None,
            source: source.to_owned(),
            ..Self::default()
        }
    }

    /// Compact status-bar label data: worst window, soonest reset and warning threshold.
    pub fn chip(&self) -> RateChip {
        let worst = self
            .windows
            .iter()
            .max_by(|a, b| a.used_percent.total_cmp(&b.used_percent));
        let soonest_reset = self
            .windows
            .iter()
            .filter_map(|window| window.resets_at)
            .min();
        let used = worst.map(|window| window.used_percent);
        RateChip {
            provider: self.provider.clone(),
            plan: self.plan.clone(),
            used_percent: used,
            remaining_percent: used.map(|used| (100.0 - used).clamp(0.0, 100.0)),
            soonest_reset,
            warning: used.is_some_and(|used| used >= 80.0),
            status: self.status.clone(),
            text: used
                .map(|used| format!("{}%", used.round() as i64))
                .unwrap_or_default(),
        }
    }
}

/// Status-bar chip data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RateChip {
    pub provider: String,
    pub plan: Option<String>,
    pub used_percent: Option<f64>,
    pub remaining_percent: Option<f64>,
    pub soonest_reset: Option<u64>,
    /// True at or above the 80% warning threshold.
    pub warning: bool,
    pub status: String,
    pub text: String,
}

/// Credentials read from a CLI login file. Debug never prints the token.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct OAuthCredentials {
    token: String,
    account_id: Option<String>,
    pub plan_type: Option<String>,
    pub expires_at: Option<u64>,
}

impl fmt::Debug for OAuthCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthCredentials")
            .field("token", &"<redacted>")
            .field("account_id", &self.account_id.is_some())
            .field("plan_type", &self.plan_type)
            .finish()
    }
}

impl OAuthCredentials {
    /// Whether a token is present (never returns the token itself).
    pub fn has_token(&self) -> bool {
        !self.token.is_empty()
    }
}

/// Minimal HTTP GET abstraction: production uses `ureq`; tests use a local server.
pub trait HttpGet {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, String>;
}

/// Response returned by [`HttpGet`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Production HTTP client with SSRF policy validation and bounded responses.
pub struct ProductionHttp {
    agent: ureq::Agent,
}

impl ProductionHttp {
    pub fn new() -> Self {
        let agent = ureq::Agent::new_with_config(
            lumen_common::net_proxy::apply(ureq::Agent::config_builder())
                .tls_config(
                    ureq::tls::TlsConfig::builder()
                        .provider(ureq::tls::TlsProvider::NativeTls)
                        .build(),
                )
                .http_status_as_error(false)
                .timeout_global(Some(HTTP_TIMEOUT))
                .timeout_connect(Some(Duration::from_secs(5)))
                .build(),
        );
        Self { agent }
    }
}

impl Default for ProductionHttp {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpGet for ProductionHttp {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, String> {
        let validated = lumen_common::web_policy::validate_url(url)?;
        let mut request = self.agent.get(&validated.normalized);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let mut response = request
            .call()
            .map_err(|err| format!("rate-limit request failed: {err}"))?;
        let status = response.status().as_u16();
        let headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .filter_map(|(name, value)| {
                value
                    .to_str()
                    .ok()
                    .map(|value| (name.as_str().to_owned(), value.to_owned()))
            })
            .collect();
        let body = response
            .body_mut()
            .with_config()
            .limit(BODY_CAP)
            .read_to_string()
            .map_err(|err| format!("failed to read rate-limit response: {err}"))?;
        Ok(HttpResponse {
            status,
            headers,
            body,
        })
    }
}

/// Read `~/.claude/.credentials.json` without modifying it.
pub fn read_claude_credentials(home: &Path) -> Result<OAuthCredentials, String> {
    read_claude_login(home, None, &|_| None)
}

/// The Keychain service Claude Code stores its login under: the default one, or one per
/// `CLAUDE_CONFIG_DIR` (suffixed with the start of the folder's SHA-256).
#[must_use]
pub fn claude_keychain_service(config_dir: Option<&Path>) -> String {
    const SERVICE: &str = "Claude Code-credentials";
    match config_dir {
        None => SERVICE.to_owned(),
        Some(dir) => {
            let hash = lumen_common::hash::sha256_hex(dir.to_string_lossy().as_bytes());
            format!("{SERVICE}-{}", hash.get(..8).unwrap_or(&hash))
        }
    }
}

/// The login of the account in `config_dir` (the system default when `None`). `keychain` looks a
/// service up ([`keychain_password`]); it comes first because on macOS Claude Code keeps the
/// login there and any file is a leftover.
pub fn read_claude_login(
    home: &Path,
    config_dir: Option<&Path>,
    keychain: &dyn Fn(&str) -> Option<String>,
) -> Result<OAuthCredentials, String> {
    if let Some(text) = keychain(&claude_keychain_service(config_dir))
        && let Ok(credentials) = parse_claude_credentials(&text)
    {
        return Ok(credentials);
    }
    let folder = config_dir.map_or_else(|| home.join(".claude"), Path::to_path_buf);
    let text = fs::read_to_string(folder.join(".credentials.json"))
        .map_err(|_| "no Claude credentials file".to_owned())?;
    parse_claude_credentials(&text)
}

/// A generic password from the macOS Keychain; `None` elsewhere, when absent or when the user
/// declines the system prompt. The value is never logged or stored by Lumen.
#[must_use]
pub fn keychain_password(service: &str) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let user = lumen_common::proc::login_env::var("USER")
        .ok()
        .filter(|user| {
            !user.is_empty()
                && user
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || "._-".contains(ch))
        })
        .unwrap_or_else(|| "claude-code-user".to_owned());
    let mut command = lumen_common::proc::command(lumen_common::host::program("/usr/bin/security"));
    command
        .args(["find-generic-password", "-s", service, "-a", &user, "-w"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = lumen_common::proc::spawn_group(&mut command).ok()?;
    let captured = lumen_common::proc::capture(
        &mut child,
        lumen_common::proc::CaptureLimits {
            timeout: Duration::from_secs(20),
            max_bytes: 64 * 1024,
            grace: Duration::from_millis(200),
            timeout_grace: Duration::from_millis(200),
        },
    );
    matches!(
        captured.outcome,
        lumen_common::proc::WaitOutcome::Exited(status) if status.success()
    )
    .then(|| String::from_utf8_lossy(&captured.stdout).trim().to_owned())
}

fn parse_claude_credentials(text: &str) -> Result<OAuthCredentials, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|_| "Claude credentials file is unreadable".to_owned())?;
    let oauth = value.get("claudeAiOauth").unwrap_or(&value);
    let token = oauth
        .get("accessToken")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if token.is_empty() {
        return Err("Claude credentials have no access token".to_owned());
    }
    let expires_at = oauth
        .get("expiresAt")
        .and_then(Value::as_u64)
        .map(|ms| if ms > 100_000_000_000 { ms / 1000 } else { ms });
    let plan_type = oauth
        .get("subscriptionType")
        .or_else(|| oauth.get("planType"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(OAuthCredentials {
        token,
        account_id: None,
        plan_type,
        expires_at,
    })
}

/// Read `~/.codex/auth.json` without modifying it.
pub fn read_codex_credentials(home: &Path) -> Result<OAuthCredentials, String> {
    read_codex_login(&home.join(".codex"))
}

/// Read `auth.json` of the Codex home `folder` (`CODEX_HOME`).
pub fn read_codex_login(folder: &Path) -> Result<OAuthCredentials, String> {
    let path = folder.join("auth.json");
    let text = fs::read_to_string(&path).map_err(|_| "no Codex credentials file".to_owned())?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| "Codex credentials file is unreadable".to_owned())?;
    let tokens = value.get("tokens").unwrap_or(&value);
    let token = tokens
        .get("access_token")
        .or_else(|| tokens.get("accessToken"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if token.is_empty() {
        return Err("Codex credentials have no access token".to_owned());
    }
    let account_id = tokens
        .get("account_id")
        .or_else(|| tokens.get("accountId"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(OAuthCredentials {
        token,
        account_id,
        plan_type: None,
        expires_at: None,
    })
}

/// Fetch Claude plan usage with the stored OAuth token, or a classified error reading.
pub fn fetch_claude_limits(
    http: &dyn HttpGet,
    credentials: &OAuthCredentials,
    now: u64,
) -> ProviderLimits {
    if !credentials.has_token() {
        return ProviderLimits::error(
            "claude",
            "missing-credentials",
            "Sign in to Claude Code to read usage.",
            "oauth",
            now,
        );
    }
    let headers = [
        ("Authorization", format!("Bearer {}", credentials.token)),
        ("anthropic-beta", "oauth-2025-04-20".to_owned()),
        ("User-Agent", "claude-code/2.1.0".to_owned()),
        ("Accept", "application/json".to_owned()),
    ];
    let header_refs: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let response = match http.get(CLAUDE_USAGE_URL, &header_refs) {
        Ok(response) => response,
        Err(_) => {
            return ProviderLimits::error(
                "claude",
                "network",
                "Claude usage is unavailable right now.",
                "oauth",
                now,
            );
        }
    };
    match response.status {
        200..=299 => match parse_claude_usage(&response.body, credentials.plan_type.clone(), now) {
            Ok(mut limits) => {
                limits.source = "oauth".to_owned();
                limits
            }
            Err(_) => ProviderLimits::error(
                "claude",
                "parse",
                "Claude usage response could not be read.",
                "oauth",
                now,
            ),
        },
        401 | 403 => ProviderLimits::error(
            "claude",
            "stale-token",
            "Claude sign-in expired. Run `claude` to sign in again.",
            "oauth",
            now,
        ),
        429 => {
            let mut limits = ProviderLimits::error(
                "claude",
                "rate-limited",
                "Claude usage is temporarily rate limited.",
                "oauth",
                now,
            );
            limits.retry_at = parse_retry_after(response.header("retry-after"), now);
            limits
        }
        _ => ProviderLimits::error(
            "claude",
            "server",
            "Claude usage is unavailable right now.",
            "oauth",
            now,
        ),
    }
}

/// Fetch Codex plan usage with the stored ChatGPT login token.
pub fn fetch_codex_limits(
    http: &dyn HttpGet,
    credentials: &OAuthCredentials,
    now: u64,
) -> ProviderLimits {
    if !credentials.has_token() {
        return ProviderLimits::error(
            "codex",
            "missing-credentials",
            "Sign in to Codex to read usage.",
            "web",
            now,
        );
    }
    let mut headers = vec![
        (
            "Authorization".to_owned(),
            format!("Bearer {}", credentials.token),
        ),
        ("User-Agent".to_owned(), "codex_cli_rs/0.1.0".to_owned()),
        ("Accept".to_owned(), "application/json".to_owned()),
    ];
    if let Some(account) = &credentials.account_id {
        headers.push(("ChatGPT-Account-Id".to_owned(), account.clone()));
    }
    let header_refs: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let response = match http.get(CODEX_USAGE_URL, &header_refs) {
        Ok(response) => response,
        Err(_) => {
            return ProviderLimits::error(
                "codex",
                "network",
                "Codex usage is unavailable right now.",
                "web",
                now,
            );
        }
    };
    match response.status {
        200..=299 => {
            if let Ok(mut limits) = parse_codex_usage(&response.body, now) {
                limits.source = "web".to_owned();
                return limits;
            }
            if let Some(mut limits) = parse_codex_headers(&response.headers, now) {
                limits.source = "headers".to_owned();
                return limits;
            }
            ProviderLimits::error(
                "codex",
                "parse",
                "Codex usage response could not be read.",
                "web",
                now,
            )
        }
        401 | 403 => ProviderLimits::error(
            "codex",
            "stale-token",
            "Codex sign-in expired. Run `codex login` again.",
            "web",
            now,
        ),
        429 => {
            let mut limits = ProviderLimits::error(
                "codex",
                "rate-limited",
                "Codex usage is temporarily rate limited.",
                "web",
                now,
            );
            limits.retry_at = parse_retry_after(response.header("retry-after"), now);
            limits
        }
        _ => ProviderLimits::error(
            "codex",
            "server",
            "Codex usage is unavailable right now.",
            "web",
            now,
        ),
    }
}

/// Parse the Claude OAuth usage response body.
pub fn parse_claude_usage(
    body: &str,
    plan_type: Option<String>,
    now: u64,
) -> Result<ProviderLimits, String> {
    let value: Value = serde_json::from_str(body).map_err(|err| err.to_string())?;
    let mut windows = Vec::new();
    if let Some(window) = claude_window(&value, &["five_hour"], "five_hour", "5h", Some(300)) {
        windows.push(window);
    }
    if let Some(window) = claude_window(&value, &["seven_day"], "seven_day", "7d", Some(10_080)) {
        windows.push(window);
    }
    if windows.is_empty() {
        return Err("no usage windows in response".to_owned());
    }
    Ok(ProviderLimits {
        provider: "claude".to_owned(),
        plan: plan_type,
        windows,
        updated_at: now,
        status: "ok".to_owned(),
        error: None,
        failure_kind: None,
        retry_at: None,
        source: "oauth".to_owned(),
        credits: None,
    })
}

fn claude_window(
    value: &Value,
    keys: &[&str],
    id: &str,
    name: &str,
    window_minutes: Option<u32>,
) -> Option<RateWindow> {
    let raw = keys.iter().find_map(|key| value.get(*key))?;
    if !raw.is_object() {
        return None;
    }
    let used = raw
        .get("utilization")
        .or_else(|| raw.get("used_percentage"))
        .or_else(|| raw.get("percent"))
        .and_then(Value::as_f64)?;
    let resets_at = raw.get("resets_at").and_then(parse_reset_time);
    Some(RateWindow {
        id: id.to_owned(),
        name: name.to_owned(),
        used_percent: used.clamp(0.0, 100.0),
        window_minutes,
        resets_at,
    })
}

/// Parse the Codex backend usage response body.
pub fn parse_codex_usage(body: &str, now: u64) -> Result<ProviderLimits, String> {
    let value: Value = serde_json::from_str(body).map_err(|err| err.to_string())?;
    let mut windows = Vec::new();
    let rate_limit = value.get("rate_limit");
    if let Some(primary) = rate_limit.and_then(|limit| limit.get("primary_window"))
        && let Some(window) = codex_window(primary, "primary", 300)
    {
        windows.push(window);
    }
    if let Some(secondary) = rate_limit.and_then(|limit| limit.get("secondary_window"))
        && let Some(window) = codex_window(secondary, "secondary", 10_080)
    {
        windows.push(window);
    }
    let credits = value
        .get("credits")
        .filter(|credits| credits.is_object())
        .and_then(|credits| {
            let unlimited = credits
                .get("unlimited")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if unlimited {
                return Some("Unlimited".to_owned());
            }
            let has = credits
                .get("has_credits")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !has {
                return None;
            }
            credits.get("balance").map(|balance| match balance {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            })
        });
    if windows.is_empty() {
        return Err("no rate-limit windows in response".to_owned());
    }
    Ok(ProviderLimits {
        provider: "codex".to_owned(),
        plan: value
            .get("plan_type")
            .and_then(Value::as_str)
            .map(str::to_owned),
        windows,
        updated_at: now,
        status: "ok".to_owned(),
        error: None,
        failure_kind: None,
        retry_at: None,
        source: "web".to_owned(),
        credits,
    })
}

fn codex_window(raw: &Value, id: &str, default_minutes: u32) -> Option<RateWindow> {
    let used = raw.get("used_percent").and_then(Value::as_f64)?;
    let seconds = raw
        .get("limit_window_seconds")
        .and_then(Value::as_u64)
        .filter(|seconds| *seconds > 0);
    let minutes = seconds
        .map(|seconds| u32::try_from(seconds.div_ceil(60)).unwrap_or(default_minutes))
        .unwrap_or(default_minutes);
    let resets_at = raw.get("reset_at").and_then(parse_reset_time);
    Some(RateWindow {
        id: id.to_owned(),
        name: window_label(minutes),
        used_percent: used.clamp(0.0, 100.0),
        window_minutes: Some(minutes),
        resets_at,
    })
}

/// Parse `x-codex-*` rate-limit headers from any backend response.
pub fn parse_codex_headers(headers: &[(String, String)], now: u64) -> Option<ProviderLimits> {
    let response = HttpResponse {
        status: 200,
        headers: headers.to_vec(),
        body: String::new(),
    };
    let mut windows = Vec::new();
    for (prefix, id, default_minutes) in [
        ("x-codex-primary", "primary", 300_u32),
        ("x-codex-secondary", "secondary", 10_080),
    ] {
        let used = response
            .header(&format!("{prefix}-used-percent"))
            .and_then(|value| value.trim().parse::<f64>().ok())?;
        let minutes = response
            .header(&format!("{prefix}-window-minutes"))
            .and_then(|value| value.trim().parse::<u32>().ok())
            .filter(|minutes| *minutes > 0)
            .unwrap_or(default_minutes);
        let resets_at = response
            .header(&format!("{prefix}-reset-at"))
            .and_then(|value| value.trim().parse::<u64>().ok())
            .map(normalize_epoch);
        windows.push(RateWindow {
            id: id.to_owned(),
            name: window_label(minutes),
            used_percent: used.clamp(0.0, 100.0),
            window_minutes: Some(minutes),
            resets_at,
        });
    }
    if windows.is_empty() {
        return None;
    }
    Some(ProviderLimits {
        provider: "codex".to_owned(),
        plan: response.header("x-codex-plan-type").map(str::to_owned),
        windows,
        updated_at: now,
        status: "ok".to_owned(),
        error: None,
        failure_kind: None,
        retry_at: None,
        source: "headers".to_owned(),
        credits: None,
    })
}

fn window_label(minutes: u32) -> String {
    if minutes >= 10_080 {
        "7d".to_owned()
    } else if minutes >= 1_440 {
        format!("{}d", minutes / 1_440)
    } else if minutes >= 60 {
        format!("{}h", minutes / 60)
    } else {
        format!("{minutes}m")
    }
}

fn parse_reset_time(value: &Value) -> Option<u64> {
    if let Some(number) = value.as_u64() {
        return Some(normalize_epoch(number));
    }
    if let Some(number) = value.as_f64() {
        return (number >= 0.0).then_some(normalize_epoch(number as u64));
    }
    value.as_str().and_then(parse_iso_secs)
}

fn normalize_epoch(value: u64) -> u64 {
    if value > 100_000_000_000 {
        value / 1_000
    } else {
        value
    }
}

fn parse_retry_after(value: Option<&str>, now: u64) -> Option<u64> {
    let value = value?.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(now + seconds.min(86_400));
    }
    parse_iso_secs(value)
}

/// Read `Retry-After` or a recorded retry timestamp to decide the next poll time.
pub fn next_poll_at(limits: &ProviderLimits, last_success: Option<u64>) -> u64 {
    if let Some(retry_at) = limits.retry_at {
        return retry_at;
    }
    let base = last_success.unwrap_or(limits.updated_at);
    base.saturating_add(POLL_INTERVAL_SECS)
}

/// Whether a cached reading should be refreshed given focus state.
pub fn is_stale(limits: &ProviderLimits, now: u64, focused: bool) -> bool {
    let age = now.saturating_sub(limits.updated_at);
    if limits.retry_at.is_some_and(|retry| now < retry) {
        return false;
    }
    if limits.status != "ok" {
        return age >= FOCUS_STALE_SECS;
    }
    if focused {
        age >= FOCUS_STALE_SECS
    } else {
        age >= POLL_INTERVAL_SECS
    }
}
