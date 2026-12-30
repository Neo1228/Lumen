//! A small in-memory ring of what the app was doing, attached to crash reports. Entries are
//! short, redacted labels ("opened settings", "update check: failed"), never prompts or file
//! contents.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

const CAP: usize = 64;
const TEXT_MAX: usize = 160;

/// One breadcrumb.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crumb {
    pub time: u64,
    pub category: String,
    pub message: String,
}

static RING: Mutex<VecDeque<Crumb>> = Mutex::new(VecDeque::new());
/// Persistent breadcrumb file, set by [`install_store`] when a data directory is known.
static DURABLE: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

fn clip(text: &str, max: usize) -> String {
    let mut out = lumen_common::text::prefix_chars(text, max).to_owned();
    out.retain(|ch| !ch.is_control());
    out
}

/// Attach a durable breadcrumb file under `data_dir/crashes/` and load what survived the
/// previous process, so a crash or signal carries the events leading up to it.
pub(crate) fn install_store(data_dir: &std::path::Path) {
    let dir = data_dir.join("crashes");
    let path = dir.join("breadcrumbs.json");
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(saved) = serde_json::from_str::<Vec<Crumb>>(&text)
    {
        let mut ring = RING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        ring.clear();
        for entry in saved
            .into_iter()
            .rev()
            .take(CAP)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            ring.push_back(entry);
        }
    }
    let cell = DURABLE.get_or_init(|| Mutex::new(None));
    if let Ok(mut slot) = cell.lock() {
        *slot = Some(path);
    }
}

/// Add a breadcrumb; the oldest is dropped beyond 64 entries. When a durable store is attached
/// the ring is written atomically (bounded) so it survives process death.
pub fn crumb(category: &str, message: &str) {
    let entry = Crumb {
        time: lumen_core::timeutil::now_secs(),
        category: clip(category, 24),
        message: clip(&super::redact::redact(message), TEXT_MAX),
    };
    let snapshot: Vec<Crumb> = {
        let mut ring = RING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if ring.len() == CAP {
            ring.pop_front();
        }
        ring.push_back(entry);
        ring.iter().cloned().collect()
    };
    if let Some(cell) = DURABLE.get()
        && let Ok(slot) = cell.lock()
        && let Some(path) = slot.as_ref()
    {
        if let Some(parent) = path.parent()
            && lumen_core::fsutil::ensure_private_dir(parent).is_err()
        {
            return;
        }
        if let Ok(bytes) = serde_json::to_vec(&snapshot) {
            let _ = lumen_core::fsutil::write_private(path, bytes);
        }
    }
}

/// The ring, oldest first. Safe to call from a panic hook (a poisoned lock still yields data).
#[must_use]
pub fn recent() -> Vec<Crumb> {
    RING.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_is_bounded_clipped_and_redacted() {
        for index in 0..(CAP + 10) {
            crumb("test-ring", &format!("step {index}\nwith newline"));
        }
        crumb(
            "test-ring",
            &format!("token=supersecretvalue {}", "x".repeat(400)),
        );
        let ring: Vec<_> = recent()
            .into_iter()
            .filter(|c| c.category == "test-ring")
            .collect();
        assert!(ring.len() <= CAP);
        let last = ring.last().expect("last");
        assert!(last.message.len() <= TEXT_MAX);
        assert!(!last.message.contains("supersecretvalue"));
        assert!(ring.iter().all(|c| !c.message.contains('\n')));
    }
}
