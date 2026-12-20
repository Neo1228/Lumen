//! Cookie import for the built-in browser.
//!
//! The user picks a cookie file exported from another browser. Three layouts are understood:
//!
//! - Netscape `cookies.txt` (curl, wget, most "export cookies" extensions), including the
//!   `#HttpOnly_` prefix.
//! - JSON written by cookie-export extensions and automation tools: a top-level array, or an
//!   object with a `cookies` array (Playwright `storageState`, CDP `Network.getAllCookies`). Both
//!   the CDP spelling (`httpOnly`, `sameSite: "Lax"`, `expires`) and the extension-API spelling
//!   (`expirationDate`, `sameSite: "no_restriction"`, `hostOnly`) are read.
//! - A Chromium profile export, i.e. the `cookies` table of a profile's `Cookies` database dumped
//!   with `sqlite3 -json` (`host_key`, `expires_utc`, `is_secure`, `samesite`, ...). Rows whose
//!   value is stored encrypted (`encrypted_value` without a plain `value`) cannot be read without
//!   the operating system's key store and are skipped and counted.
//!
//! Parsed cookies are validated (names, values, domains, paths, sizes), merged into a mode-0600
//! store under the data directory and applied to the browser with `Network.setCookies`. Values are
//! secrets: nothing here logs them and `Debug` redacts them.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::IntegrationsError;

/// Largest cookie file read, in bytes.
pub const MAX_COOKIE_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// Most cookies one file or the store may hold.
pub const MAX_COOKIES: usize = 20_000;
const MAX_VALUE_BYTES: usize = 4096;
const MAX_NAME_BYTES: usize = 256;
const MAX_DOMAIN_BYTES: usize = 253;
const MAX_PATH_BYTES: usize = 1024;
/// Seconds between 1601-01-01 and the Unix epoch (Chromium's `expires_utc` epoch).
const WINDOWS_EPOCH_OFFSET_SECS: f64 = 11_644_473_600.0;

/// One cookie ready to be set in the browser.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedCookie {
    pub name: String,
    pub value: String,
    /// `example.com` (host-only) or `.example.com` (also subdomains).
    pub domain: String,
    pub path: String,
    /// Unix seconds; `None` for a session cookie.
    #[serde(default)]
    pub expires: Option<f64>,
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub http_only: bool,
    /// `Strict`, `Lax` or `None`; `None` (the Option) leaves the browser default.
    #[serde(default)]
    pub same_site: Option<String>,
}

impl std::fmt::Debug for ImportedCookie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportedCookie")
            .field("name", &self.name)
            .field("value", &"<redacted>")
            .field("domain", &self.domain)
            .field("path", &self.path)
            .field("secure", &self.secure)
            .finish_non_exhaustive()
    }
}

impl ImportedCookie {
    /// Parameters of one `Network.setCookies` entry.
    pub fn to_cdp(&self) -> Value {
        let mut value = json!({
            "name": self.name,
            "value": self.value,
            "domain": self.domain,
            "path": self.path,
            "secure": self.secure,
            "httpOnly": self.http_only,
        });
        if let Some(expires) = self.expires {
            value["expires"] = json!(expires);
        }
        if let Some(same_site) = &self.same_site {
            value["sameSite"] = json!(same_site);
        }
        value
    }

    /// Identity inside the store: a later import of the same cookie replaces the earlier one.
    fn key(&self) -> (String, String, String) {
        (
            self.domain.trim_start_matches('.').to_ascii_lowercase(),
            self.path.clone(),
            self.name.clone(),
        )
    }
}

/// Which layout a file was read as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CookieFormat {
    Netscape,
    Json,
    ChromiumExport,
}

/// The outcome of parsing one file.
#[derive(Debug, Default)]
pub struct ParsedCookies {
    pub format: Option<CookieFormat>,
    pub cookies: Vec<ImportedCookie>,
    /// Entries left out, with the reason (never the cookie value).
    pub skipped: Vec<String>,
    /// How many of the skipped entries were already expired.
    pub expired: usize,
    /// How many were encrypted Chromium values that cannot be read here.
    pub encrypted: usize,
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

/// Parse `text` in any supported layout. An empty or unrecognised file is an error.
pub fn parse_cookie_text(text: &str) -> Result<ParsedCookies, String> {
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err("the file is empty".to_owned());
    }
    let mut parsed = if trimmed.starts_with('[') || trimmed.starts_with('{') {
        parse_json(trimmed)?
    } else {
        parse_netscape(trimmed)
    };
    if parsed.cookies.len() > MAX_COOKIES {
        return Err(format!("more than {MAX_COOKIES} cookies"));
    }
    if parsed.cookies.is_empty() && parsed.skipped.is_empty() {
        return Err("no cookies found: expected cookies.txt or a JSON cookie export".to_owned());
    }
    // Same cookie twice in one file: keep the last.
    let mut seen: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    let mut unique: Vec<ImportedCookie> = Vec::with_capacity(parsed.cookies.len());
    for cookie in std::mem::take(&mut parsed.cookies) {
        match seen.get(&cookie.key()) {
            Some(&index) => unique[index] = cookie,
            None => {
                seen.insert(cookie.key(), unique.len());
                unique.push(cookie);
            }
        }
    }
    parsed.cookies = unique;
    Ok(parsed)
}

/// Read and parse a cookie file, refusing anything over [`MAX_COOKIE_FILE_BYTES`].
pub fn parse_cookie_file(path: &Path) -> Result<ParsedCookies, String> {
    let file =
        fs::File::open(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_COOKIE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    if bytes.len() as u64 > MAX_COOKIE_FILE_BYTES {
        return Err(format!(
            "{} is larger than {} MiB",
            path.display(),
            MAX_COOKIE_FILE_BYTES / (1024 * 1024)
        ));
    }
    let text = String::from_utf8(bytes).map_err(|_| "the file is not UTF-8 text".to_owned())?;
    parse_cookie_text(&text)
}

/// Netscape `cookies.txt`: tab-separated `domain, subdomains, path, secure, expires, name, value`.
fn parse_netscape(text: &str) -> ParsedCookies {
    let mut out = ParsedCookies {
        format: Some(CookieFormat::Netscape),
        ..ParsedCookies::default()
    };
    let now = now_secs();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let (line, http_only) = match line.strip_prefix("#HttpOnly_") {
            Some(rest) => (rest, true),
            None => (line, false),
        };
        if line.starts_with('#') {
            continue;
        }
        let mut fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 6 {
            // Some exporters pad with spaces.
            fields = line.splitn(7, char::is_whitespace).collect();
        }
        if fields.len() < 6 {
            out.skipped
                .push(format!("line {}: expected 7 fields", index + 1));
            continue;
        }
        let subdomains = fields[1].eq_ignore_ascii_case("TRUE");
        let secure = fields[3].eq_ignore_ascii_case("TRUE");
        let Ok(expires) = fields[4].trim().parse::<f64>() else {
            out.skipped.push(format!("line {}: bad expiry", index + 1));
            continue;
        };
        let host = fields[0].trim();
        let domain = if subdomains {
            format!(".{}", host.trim_start_matches('.'))
        } else {
            host.trim_start_matches('.').to_owned()
        };
        let candidate = RawCookie {
            name: fields[5].to_owned(),
            value: fields.get(6).copied().unwrap_or("").to_owned(),
            domain,
            path: fields[2].to_owned(),
            expires: (expires > 0.0).then_some(expires),
            secure,
            http_only,
            same_site: None,
        };
        accept(&mut out, candidate, now, &format!("line {}", index + 1));
    }
    out
}

struct RawCookie {
    name: String,
    value: String,
    domain: String,
    path: String,
    expires: Option<f64>,
    secure: bool,
    http_only: bool,
    same_site: Option<String>,
}

/// Validate `raw` and push it, or record why it was left out.
fn accept(out: &mut ParsedCookies, raw: RawCookie, now: f64, label: &str) {
    if let Some(expires) = raw.expires {
        if expires <= now {
            out.expired += 1;
            out.skipped.push(format!("{label}: expired"));
            return;
        }
    }
    match validate(raw) {
        Ok(cookie) => out.cookies.push(cookie),
        Err(reason) => out.skipped.push(format!("{label}: {reason}")),
    }
}

fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

fn validate(raw: RawCookie) -> Result<ImportedCookie, String> {
    let name = raw.name;
    if name.is_empty() || name.len() > MAX_NAME_BYTES {
        return Err("bad name".to_owned());
    }
    if has_control(&name)
        || name
            .chars()
            .any(|ch| ch.is_whitespace() || matches!(ch, ';' | '=' | ',' | '"'))
    {
        return Err("name has forbidden characters".to_owned());
    }
    if raw.value.len() > MAX_VALUE_BYTES || has_control(&raw.value) {
        return Err("bad value".to_owned());
    }
    let domain = raw.domain.trim().to_ascii_lowercase();
    let host = domain.trim_start_matches('.');
    let host_ok = !host.is_empty()
        && domain.len() <= MAX_DOMAIN_BYTES
        && host.chars().all(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | ':' | '[' | ']')
        })
        && !host.contains("..");
    if !host_ok {
        return Err("bad domain".to_owned());
    }
    let path = if raw.path.is_empty() {
        "/".to_owned()
    } else {
        raw.path
    };
    if !path.starts_with('/')
        || path.len() > MAX_PATH_BYTES
        || has_control(&path)
        || path.contains(';')
    {
        return Err("bad path".to_owned());
    }
    if (name.starts_with("__Secure-") || name.starts_with("__Host-")) && !raw.secure {
        return Err("prefixed cookie must be secure".to_owned());
    }
    if name.starts_with("__Host-") && (path != "/" || domain.starts_with('.')) {
        return Err("__Host- cookie must be host-only on /".to_owned());
    }
    let same_site = raw.same_site.filter(|site| !site.is_empty());
    if same_site.as_deref() == Some("None") && !raw.secure {
        // Chromium rejects SameSite=None without Secure; keep the cookie, drop the attribute.
        return Ok(ImportedCookie {
            name,
            value: raw.value,
            domain,
            path,
            expires: raw.expires,
            secure: raw.secure,
            http_only: raw.http_only,
            same_site: None,
        });
    }
    Ok(ImportedCookie {
        name,
        value: raw.value,
        domain,
        path,
        expires: raw.expires,
        secure: raw.secure,
        http_only: raw.http_only,
        same_site,
    })
}

fn parse_json(text: &str) -> Result<ParsedCookies, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|err| format!("not valid JSON: {err}"))?;
    let list = match &value {
        Value::Array(list) => list.as_slice(),
        Value::Object(map) => match map.get("cookies") {
            Some(Value::Array(list)) => list.as_slice(),
            _ => return Err("JSON object has no `cookies` array".to_owned()),
        },
        _ => return Err("expected a JSON array of cookies".to_owned()),
    };
    let chromium_rows = list.iter().any(|row| row.get("host_key").is_some());
    let mut out = ParsedCookies {
        format: Some(if chromium_rows {
            CookieFormat::ChromiumExport
        } else {
            CookieFormat::Json
        }),
        ..ParsedCookies::default()
    };
    let now = now_secs();
    for (index, row) in list.iter().enumerate() {
        let label = format!("entry {}", index + 1);
        let Some(object) = row.as_object() else {
            out.skipped.push(format!("{label}: not an object"));
            continue;
        };
        let text = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| object.get(*key).and_then(Value::as_str))
                .map(str::to_owned)
        };
        let flag = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| object.get(*key))
                .is_some_and(|value| match value {
                    Value::Bool(flag) => *flag,
                    Value::Number(number) => number.as_i64().unwrap_or(0) != 0,
                    Value::String(word) => word.eq_ignore_ascii_case("true") || word == "1",
                    _ => false,
                })
        };
        let name = text(&["name"]).unwrap_or_default();
        let value = text(&["value"]).unwrap_or_default();
        let sealed = match object.get("encrypted_value") {
            Some(Value::String(blob)) => !blob.is_empty(),
            Some(Value::Array(blob)) => !blob.is_empty(),
            Some(Value::Object(_)) => true,
            _ => false,
        };
        if value.is_empty() && sealed {
            out.encrypted += 1;
            out.skipped.push(format!("{label}: value is encrypted"));
            continue;
        }
        let mut domain = text(&["domain", "host_key"]).unwrap_or_default();
        if domain.is_empty() {
            domain = text(&["url"])
                .and_then(|url| host_of(&url))
                .unwrap_or_default();
        }
        // Cookie-Editor style `hostOnly: true` means no subdomains.
        if flag(&["hostOnly"]) {
            domain = domain.trim_start_matches('.').to_owned();
        }
        let expires = expiry_of(object);
        let same_site = same_site_of(object);
        let candidate = RawCookie {
            name,
            value,
            domain,
            path: text(&["path"]).unwrap_or_else(|| "/".to_owned()),
            expires,
            secure: flag(&["secure", "is_secure"]),
            http_only: flag(&["httpOnly", "http_only", "is_httponly"]),
            same_site,
        };
        accept(&mut out, candidate, now, &label);
    }
    Ok(out)
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    let host = host.split(':').next()?;
    (!host.is_empty()).then(|| host.to_owned())
}

/// `expires`, `expirationDate` (seconds), `expires_utc` (microseconds since 1601), `session`.
fn expiry_of(object: &serde_json::Map<String, Value>) -> Option<f64> {
    if object
        .get("session")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return None;
    }
    let number = |key: &str| {
        object.get(key).and_then(|value| {
            value.as_f64().or_else(|| {
                value
                    .as_str()
                    .and_then(|text| text.trim().parse::<f64>().ok())
            })
        })
    };
    if let Some(utc) = number("expires_utc") {
        if utc <= 0.0 {
            return None;
        }
        return Some(utc / 1_000_000.0 - WINDOWS_EPOCH_OFFSET_SECS);
    }
    let value = number("expires").or_else(|| number("expirationDate"))?;
    if value <= 0.0 {
        return None;
    }
    Some(if value > 1.0e15 {
        value / 1_000_000.0 - WINDOWS_EPOCH_OFFSET_SECS
    } else if value > 1.0e11 {
        value / 1000.0
    } else {
        value
    })
}

/// `sameSite` as CDP/Playwright strings, extension-API strings or Chromium's integers.
fn same_site_of(object: &serde_json::Map<String, Value>) -> Option<String> {
    let raw = object.get("sameSite").or_else(|| object.get("samesite"))?;
    let word = match raw {
        Value::String(word) => word.to_ascii_lowercase(),
        Value::Number(number) => match number.as_i64()? {
            0 => "none".to_owned(),
            1 => "lax".to_owned(),
            2 => "strict".to_owned(),
            _ => return None,
        },
        _ => return None,
    };
    match word.as_str() {
        "strict" => Some("Strict".to_owned()),
        "lax" => Some("Lax".to_owned()),
        "none" | "no_restriction" => Some("None".to_owned()),
        _ => None,
    }
}

/// `<data>/browser/imported-cookies.json`.
pub fn store_path(data_dir: &Path) -> PathBuf {
    data_dir.join("browser").join("imported-cookies.json")
}

/// Cookies kept from earlier imports (expired ones dropped). A missing or unreadable store is empty.
pub fn load_store(data_dir: &Path) -> Vec<ImportedCookie> {
    let Ok(file) = fs::File::open(store_path(data_dir)) else {
        return Vec::new();
    };
    let mut text = String::new();
    if file
        .take(MAX_COOKIE_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .is_err()
    {
        return Vec::new();
    }
    let now = now_secs();
    serde_json::from_str::<Vec<ImportedCookie>>(&text)
        .unwrap_or_default()
        .into_iter()
        .filter(|cookie| cookie.expires.is_none_or(|expires| expires > now))
        .take(MAX_COOKIES)
        .collect()
}

/// Merge `incoming` into the store (same name+domain+path replaces) and write it with mode 0600.
/// Returns the number of cookies now stored.
pub fn merge_into_store(
    data_dir: &Path,
    incoming: &[ImportedCookie],
) -> Result<usize, IntegrationsError> {
    let mut merged: BTreeMap<(String, String, String), ImportedCookie> = load_store(data_dir)
        .into_iter()
        .map(|cookie| (cookie.key(), cookie))
        .collect();
    for cookie in incoming {
        merged.insert(cookie.key(), cookie.clone());
    }
    if merged.len() > MAX_COOKIES {
        return Err(format!("the store would hold more than {MAX_COOKIES} cookies").into());
    }
    let list: Vec<&ImportedCookie> = merged.values().collect();
    let text = serde_json::to_string(&list).map_err(|err| err.to_string())?;
    let path = store_path(data_dir);
    write_private(&path, text.as_bytes()).map_err(|err| {
        IntegrationsError::from(format!("cannot write {}: {err}", path.display()))
    })?;
    Ok(list.len())
}

/// Remove every stored cookie. Returns whether a store existed.
pub fn clear_store(data_dir: &Path) -> bool {
    fs::remove_file(store_path(data_dir)).is_ok()
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&tmp, path)
}

/// The `Network.setCookies` request body for `cookies`.
pub fn set_cookies_params(cookies: &[ImportedCookie]) -> Value {
    json!({"cookies": cookies.iter().map(ImportedCookie::to_cdp).collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "test assertions")]

    use super::*;

    const FUTURE: &str = "4102444800"; // 2100-01-01

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-cookies-{tag}-{}-{}",
            std::process::id(),
            now_secs() as u64
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn netscape_file_with_http_only_session_and_expired_rows() {
        let text = format!(
            "# Netscape HTTP Cookie File\n\
             .example.com\tTRUE\t/\tTRUE\t{FUTURE}\tsid\tabc123\n\
             #HttpOnly_.example.com\tTRUE\t/app\tFALSE\t0\ttoken\txyz\n\
             www.example.com\tFALSE\t/\tFALSE\t{FUTURE}\thostonly\tv\n\
             .old.example\tTRUE\t/\tFALSE\t1000\tgone\t1\n\
             broken line\n"
        );
        let parsed = parse_cookie_text(&text).expect("parse");
        assert_eq!(parsed.format, Some(CookieFormat::Netscape));
        assert_eq!(parsed.cookies.len(), 3);
        assert_eq!(parsed.expired, 1);
        assert_eq!(parsed.skipped.len(), 2);
        let sid = &parsed.cookies[0];
        assert_eq!(
            (sid.domain.as_str(), sid.secure, sid.http_only),
            (".example.com", true, false)
        );
        let token = &parsed.cookies[1];
        assert!(token.http_only);
        assert_eq!(token.expires, None);
        assert_eq!(token.path, "/app");
        assert_eq!(parsed.cookies[2].domain, "www.example.com");
    }

    #[test]
    fn json_exports_in_cdp_and_extension_spellings() {
        let text = format!(
            r#"{{"cookies":[
              {{"name":"a","value":"1","domain":".site.test","path":"/","expires":{FUTURE},"httpOnly":true,"secure":true,"sameSite":"Lax"}},
              {{"name":"b","value":"2","domain":".site.test","path":"/","expirationDate":{FUTURE}.5,"sameSite":"no_restriction","secure":true,"hostOnly":true}},
              {{"name":"c","value":"3","url":"https://app.site.test/x","session":true}},
              {{"name":"d","value":"4","domain":"x.test","expires":{FUTURE}000}}
            ]}}"#
        );
        let parsed = parse_cookie_text(&text).expect("parse");
        assert_eq!(parsed.format, Some(CookieFormat::Json));
        assert_eq!(parsed.cookies.len(), 4);
        assert_eq!(parsed.cookies[0].same_site.as_deref(), Some("Lax"));
        assert_eq!(parsed.cookies[1].domain, "site.test");
        assert_eq!(parsed.cookies[1].same_site.as_deref(), Some("None"));
        assert_eq!(parsed.cookies[2].domain, "app.site.test");
        assert_eq!(parsed.cookies[2].expires, None);
        // Milliseconds are normalised to seconds.
        assert_eq!(parsed.cookies[3].expires, Some(4_102_444_800.0));
    }

    #[test]
    fn chromium_profile_export_reads_plain_rows_and_counts_encrypted_ones() {
        // `sqlite3 -json Cookies "select * from cookies"`: expires_utc is microseconds since 1601.
        let expires_utc = (4_102_444_800.0_f64 + WINDOWS_EPOCH_OFFSET_SECS) * 1_000_000.0;
        let text = format!(
            r#"[
              {{"host_key":".chromium.test","name":"plain","value":"v","path":"/","expires_utc":{expires_utc},"is_secure":1,"is_httponly":1,"samesite":2,"encrypted_value":""}},
              {{"host_key":".chromium.test","name":"sealed","value":"","path":"/","expires_utc":{expires_utc},"is_secure":1,"is_httponly":0,"samesite":-1,"encrypted_value":"7631308b"}}
            ]"#
        );
        let parsed = parse_cookie_text(&text).expect("parse");
        assert_eq!(parsed.format, Some(CookieFormat::ChromiumExport));
        assert_eq!(parsed.cookies.len(), 1);
        assert_eq!(parsed.encrypted, 1);
        let plain = &parsed.cookies[0];
        assert_eq!(plain.same_site.as_deref(), Some("Strict"));
        assert!(plain.secure && plain.http_only);
        let expires = plain.expires.expect("expiry");
        assert!((expires - 4_102_444_800.0).abs() < 1.0, "{expires}");
    }

    #[test]
    fn hostile_entries_are_rejected_without_failing_the_import() {
        let text = format!(
            r#"[
              {{"name":"ok","value":"1","domain":"a.test","expires":{FUTURE}}},
              {{"name":"bad name","value":"1","domain":"a.test"}},
              {{"name":"crlf","value":"x\r\nSet-Cookie: evil=1","domain":"a.test"}},
              {{"name":"dom","value":"1","domain":"a.test/evil"}},
              {{"name":"p","value":"1","domain":"a.test","path":"relative"}},
              {{"name":"__Host-x","value":"1","domain":".a.test","path":"/","secure":true}},
              {{"name":"__Secure-y","value":"1","domain":"a.test","secure":false}},
              {{"name":"big","value":"{}","domain":"a.test"}},
              "not an object"
            ]"#,
            "x".repeat(MAX_VALUE_BYTES + 1)
        );
        let parsed = parse_cookie_text(&text).expect("parse");
        assert_eq!(parsed.cookies.len(), 1, "{:?}", parsed.skipped);
        assert_eq!(parsed.skipped.len(), 8);
        assert!(
            parsed
                .skipped
                .iter()
                .all(|reason| !reason.contains("evil=1"))
        );
    }

    #[test]
    fn empty_and_unknown_files_are_errors_and_duplicates_keep_the_last() {
        assert!(parse_cookie_text("   \n").is_err());
        assert!(parse_cookie_text("{\"no\":\"cookies\"}").is_err());
        assert!(parse_cookie_text("[1,2").is_err());
        let text = format!(
            "a.test\tFALSE\t/\tFALSE\t{FUTURE}\tn\tfirst\na.test\tFALSE\t/\tFALSE\t{FUTURE}\tn\tsecond\n"
        );
        let parsed = parse_cookie_text(&text).expect("parse");
        assert_eq!(parsed.cookies.len(), 1);
        assert_eq!(parsed.cookies[0].value, "second");
    }

    #[test]
    fn file_size_limit_and_utf8_are_enforced() {
        let dir = temp("limits");
        let big = dir.join("big.txt");
        fs::write(&big, vec![b'a'; (MAX_COOKIE_FILE_BYTES + 1) as usize]).expect("write");
        assert!(
            parse_cookie_file(&big)
                .expect_err("too big")
                .contains("larger")
        );
        let bad = dir.join("bad.txt");
        fs::write(&bad, [0xff, 0xfe, 0x00]).expect("write");
        assert!(parse_cookie_file(&bad).is_err());
        assert!(parse_cookie_file(&dir.join("missing.txt")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_merges_replaces_and_is_private() {
        let dir = temp("store");
        let make = |value: &str| ImportedCookie {
            name: "sid".to_owned(),
            value: value.to_owned(),
            domain: ".keep.test".to_owned(),
            path: "/".to_owned(),
            expires: Some(4_102_444_800.0),
            secure: true,
            http_only: false,
            same_site: None,
        };
        assert_eq!(merge_into_store(&dir, &[make("one")]).expect("merge"), 1);
        let mut other = make("two");
        other.name = "other".to_owned();
        assert_eq!(
            merge_into_store(&dir, &[make("three"), other]).expect("merge"),
            2
        );
        let stored = load_store(&dir);
        assert_eq!(stored.len(), 2);
        assert!(
            stored
                .iter()
                .any(|cookie| cookie.name == "sid" && cookie.value == "three")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(store_path(&dir))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(clear_store(&dir));
        assert!(load_store(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn debug_output_hides_values_and_cdp_params_carry_every_attribute() {
        let cookie = ImportedCookie {
            name: "sid".to_owned(),
            value: "topsecret".to_owned(),
            domain: "a.test".to_owned(),
            path: "/".to_owned(),
            expires: Some(4_102_444_800.0),
            secure: true,
            http_only: true,
            same_site: Some("Lax".to_owned()),
        };
        assert!(!format!("{cookie:?}").contains("topsecret"));
        let params = set_cookies_params(&[cookie]);
        let first = &params["cookies"][0];
        assert_eq!(first["httpOnly"], true);
        assert_eq!(first["sameSite"], "Lax");
        assert_eq!(first["expires"], 4_102_444_800.0);
        assert_eq!(first["domain"], "a.test");
    }
}
