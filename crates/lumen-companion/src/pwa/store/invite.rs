//! One-time pairing codes issued by `lumen pair new` to a server that is already running, and the
//! marker that says a server is running for a data directory.
//!
//! The CLI is another process: it cannot reach the server's memory, so the code goes through a
//! private file that the pairing handler reads. It expires and is single use like the start-up code.

use std::fs::{self, File, OpenOptions};
use std::path::Path;

use super::fsio::{read_capped, write_private_atomic};
use crate::pwa::auth::token::constant_time_eq;

const INVITE_FILE: &str = "companion-invite.json";
const RUNNING_FILE: &str = "companion-server.lock";
const URL_FILE: &str = "companion-server.url";
const MAX_BYTES: u64 = 4 * 1024;

#[derive(serde::Serialize, serde::Deserialize)]
struct Invite {
    code: String,
    issued_unix: u64,
    /// Wrong pairing guesses made while this invitation was live.
    #[serde(default)]
    misses: u32,
}

/// Mark a server as running under `data_dir` until the returned file is dropped.
pub(crate) fn mark_running(data_dir: &Path, pair_url: &str) -> Option<File> {
    fs::create_dir_all(data_dir).ok()?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data_dir.join(RUNNING_FILE))
        .ok()?;
    file.try_lock_shared().ok()?;
    write_private_atomic(&data_dir.join(URL_FILE), pair_url.as_bytes()).ok()?;
    Some(file)
}

/// The pairing URL of the running server, `None` when no server holds the marker.
pub(crate) fn running_url(data_dir: &Path) -> Option<String> {
    let file = OpenOptions::new()
        .write(true)
        .open(data_dir.join(RUNNING_FILE))
        .ok()?;
    match file.try_lock() {
        Err(fs::TryLockError::WouldBlock) => {
            let url = read_capped(&data_dir.join(URL_FILE), MAX_BYTES)?;
            String::from_utf8(url).ok()
        }
        _ => None,
    }
}

/// Store `code` as the current invitation.
pub(crate) fn issue(data_dir: &Path, code: &str, now: u64) -> Result<(), String> {
    write(
        data_dir,
        &Invite {
            code: code.to_owned(),
            issued_unix: now,
            misses: 0,
        },
    )
}

fn write(data_dir: &Path, invite: &Invite) -> Result<(), String> {
    let payload = serde_json::to_vec(invite).map_err(|err| format!("serialize: {err}"))?;
    write_private_atomic(&data_dir.join(INVITE_FILE), &payload)
}

fn load(data_dir: &Path) -> Option<Invite> {
    let bytes = read_capped(&data_dir.join(INVITE_FILE), MAX_BYTES)?;
    serde_json::from_slice(&bytes).ok()
}

/// Count a wrong guess against the invitation; the `limit`th one burns it. An invitation that
/// cannot be rewritten is burned too, so a full disk does not lift the limit.
pub(crate) fn record_miss(data_dir: &Path, limit: u32) {
    let Some(mut invite) = load(data_dir) else {
        return;
    };
    invite.misses = invite.misses.saturating_add(1);
    if invite.misses >= limit || write(data_dir, &invite).is_err() {
        consume(data_dir);
    }
}

/// Whether `code` is the unexpired invitation.
pub(crate) fn matches(data_dir: &Path, code: &str, now: u64, ttl_secs: u64) -> bool {
    load(data_dir).is_some_and(|invite| {
        // A clock that reads before the invitation was made cannot tell its age.
        invite.issued_unix <= now.saturating_add(crate::pwa::auth::pairing::CLOCK_SKEW_SECS)
            && now.saturating_sub(invite.issued_unix) <= ttl_secs
            && constant_time_eq(code.as_bytes(), invite.code.as_bytes())
    })
}

/// Drop the invitation once it paired a device.
pub(crate) fn consume(data_dir: &Path) {
    let _ = fs::remove_file(data_dir.join(INVITE_FILE));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invitation_expires_is_single_use_and_needs_a_running_server() -> Result<(), String> {
        let dir = crate::test_dir::TestDir::new("invite")?;
        issue(&dir, "123456", 100)?;
        assert!(matches(&dir, "123456", 160, 600));
        assert!(!matches(&dir, "654321", 160, 600));
        assert!(!matches(&dir, "123456", 701, 600));
        assert!(!matches(&dir, "123456", 50, 600), "clock set back");
        consume(&dir);
        assert!(!matches(&dir, "123456", 160, 600));

        assert_eq!(running_url(&dir), None);
        let marker = mark_running(&dir, "http://127.0.0.1:1/pair").ok_or("marker")?;
        assert_eq!(
            running_url(&dir).as_deref(),
            Some("http://127.0.0.1:1/pair")
        );
        drop(marker);
        assert_eq!(running_url(&dir), None);
        Ok(())
    }
}
