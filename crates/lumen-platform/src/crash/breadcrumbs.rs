//! A small in-memory ring of what the app was doing, attached to crash reports. Entries are
//! short, redacted labels ("opened settings", "update check: failed"), never prompts or file
//! contents.

use std::collections::VecDeque;
use std::sync::Mutex;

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

fn clip(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    out.retain(|ch| !ch.is_control());
    out
}

/// Add a breadcrumb; the oldest is dropped beyond 64 entries.
pub fn crumb(category: &str, message: &str) {
    let entry = Crumb {
        time: lumen_core::timeutil::now_secs(),
        category: clip(category, 24),
        message: clip(&super::redact::redact(message), TEXT_MAX),
    };
    let mut ring = RING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if ring.len() == CAP {
        ring.pop_front();
    }
    ring.push_back(entry);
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
