//! The stored sign-ins: one token per server, given only to the server it was issued for.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::hosts::is_approved;
use super::reach::{Place, Reach};
use super::{covers, handshake, protected_resource, strings_of, token_call};

/// File holding tool OAuth records in a bot home.
pub const OAUTH_FILE: &str = "tool-oauth.json";
const UNAPPROVED: &str = "nobody approved the addresses this sign-in leads to; sign in again";
/// Refresh this many seconds before expiry.
const REFRESH_MARGIN: u64 = 60;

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
    /// Whether the host itself named the issuer for this server. Absent in records of earlier
    /// builds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_vouches: Option<bool>,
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

impl ToolOAuthRecord {
    /// Whether the token was issued for the server at `url`. Earlier builds stored whatever the
    /// server's metadata named, so a token for another server is left out as it is read.
    fn belongs_to(&self, url: &str) -> bool {
        self.server == url
            && (self.resource.is_empty()
                || Place::of(&self.resource)
                    .zip(Place::of_server(url))
                    .is_some_and(|(resource, server)| covers(&resource, &server)))
    }
}

/// Read a bot home's tool OAuth records, without any issued for another server. A missing file is
/// an empty map. A file that cannot be parsed is copied to `tool-oauth.json.corrupt` first, so
/// the next save cannot silently wipe the other servers' sign-ins.
#[must_use]
pub fn load_records(home: &Path) -> BTreeMap<String, ToolOAuthRecord> {
    let mut records = stored_records(home);
    records.retain(|server, record| record.belongs_to(server));
    records
}

fn stored_records(home: &Path) -> BTreeMap<String, ToolOAuthRecord> {
    let path = home.join(OAUTH_FILE);
    let Ok(text) = std::fs::read_to_string(&path) else {
        if path.exists() {
            lumen_core::fsutil::preserve_corrupt(&path);
        }
        return BTreeMap::new();
    };
    serde_json::from_str(&text).unwrap_or_else(|_| {
        lumen_core::fsutil::preserve_corrupt(&path);
        BTreeMap::new()
    })
}

/// Serialise read-modify-write cycles of one bot home across threads and processes.
pub(super) fn lock_records(home: &Path) -> Option<lumen_core::fsutil::FileLock> {
    let _ = std::fs::create_dir_all(home);
    lumen_core::fsutil::FileLock::acquire(&home.join(".tool-oauth.lock"), Duration::from_secs(3))
}

/// Save one record into the bot home's `tool-oauth.json` (owner-only) and return the map.
///
/// # Errors
/// The directory or file could not be written.
pub fn save_record(
    home: &Path,
    record: &ToolOAuthRecord,
) -> Result<BTreeMap<String, ToolOAuthRecord>, String> {
    let _lock = lock_records(home).ok_or("another sign-in update is in progress")?;
    let mut records = load_records(home);
    records.insert(record.server.clone(), record.clone());
    std::fs::create_dir_all(home).map_err(|err| err.to_string())?;
    let text = serde_json::to_string_pretty(&records).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(&home.join(OAUTH_FILE), text)
        .map_err(|err| err.to_string())?;
    Ok(records)
}

/// The stored record for `server` when its token may be used and is not about to expire.
#[must_use]
pub fn usable_token(home: &Path, server: &str, now: u64) -> Option<ToolOAuthRecord> {
    let record = load_records(home)
        .remove(server)
        .filter(|record| is_approved(home, record))?;
    (record.expires_at == 0 || now.saturating_add(REFRESH_MARGIN) < record.expires_at)
        .then_some(record)
}

/// Refresh a stored record when its access token is due or `force` is set, saving rotated tokens.
///
/// # Errors
/// No refresh token was stored, nobody approved the addresses of the sign-in or the token endpoint
/// refused the refresh.
pub fn refresh_record(
    home: &Path,
    server: &str,
    now: u64,
    force: bool,
) -> Result<ToolOAuthRecord, String> {
    // Two processes must not spend one rotating refresh token: the second waits here and then
    // reads what the first saved.
    std::fs::create_dir_all(home).map_err(|err| err.to_string())?;
    let _refreshing = lumen_core::fsutil::FileLock::acquire(
        &home.join("tool-oauth.refresh.lock"),
        Duration::from_secs(30),
    )
    .ok_or("another sign-in update is in progress")?;
    let mut record = load_records(home)
        .remove(server)
        .ok_or("no stored sign-in for this server")?;
    if !force && record.expires_at != 0 && now.saturating_add(REFRESH_MARGIN) < record.expires_at {
        return if is_approved(home, &record) {
            Ok(record)
        } else {
            Err(UNAPPROVED.to_owned())
        };
    }
    let reach = Reach::of(server)?;
    // A client and its tokens belong to one issuer. When the server now names others, they are
    // dropped instead of being sent anywhere. Unreadable metadata changes nothing.
    let challenge = handshake(&reach, server)
        .ok()
        .and_then(|(_, header)| header);
    if let Ok((doc, host_vouches)) = protected_resource(&reach, server, challenge.as_deref()) {
        if !strings_of(&doc, "authorization_servers").contains(&record.issuer) {
            forget(home, server)?;
            return Err(
                "the server moved to another authorization server; sign in again".to_owned(),
            );
        }
        if record.host_vouches != Some(host_vouches) {
            record.host_vouches = Some(host_vouches);
            save_record(home, &record)?;
        }
    }
    if !is_approved(home, &record) {
        return Err(UNAPPROVED.to_owned());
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
        &reach,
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
    let _lock = lock_records(home).ok_or("another sign-in update is in progress")?;
    let mut records = stored_records(home);
    if records.remove(server).is_none() {
        return Ok(());
    }
    let text = serde_json::to_string_pretty(&records).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(&home.join(OAUTH_FILE), text).map_err(|err| err.to_string())
}
