//! Steps every connector repeats around its own protocol: signing in with backoff and dropping
//! redelivered events.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

use super::net::{ConnectorError, ErrorKind};
use super::{ConnectorStatus, StatusCell, backoff, set_status, sleep_unless_stopped};

/// How many event ids are remembered to drop a service's redeliveries.
const RECENT_CAP: usize = 256;

/// Repeat `call` with growing delays until it answers. `None` when the connector was stopped, or
/// the service rejected the credential: the status then reads `Failed(rejected(..))` and only
/// the owner can fix it.
pub(super) fn connect<T>(
    status: &StatusCell,
    stop: &AtomicBool,
    rejected: impl FnOnce(&ConnectorError) -> String,
    mut call: impl FnMut() -> Result<T, ConnectorError>,
) -> Option<T> {
    let mut attempt = 0u32;
    while !stop.load(Ordering::SeqCst) {
        match call() {
            Ok(value) => return Some(value),
            Err(err) if err.kind == ErrorKind::Auth => {
                set_status(status, ConnectorStatus::Failed(rejected(&err)));
                return None;
            }
            Err(err) => {
                set_status(status, ConnectorStatus::Retrying(err.message));
                if !sleep_unless_stopped(backoff(attempt), stop) {
                    return None;
                }
                attempt += 1;
            }
        }
    }
    None
}

/// The newest [`RECENT_CAP`] ids already handled, oldest dropped first.
#[derive(Debug, Default)]
pub(super) struct RecentIds(VecDeque<String>);

impl RecentIds {
    pub(super) fn contains(&self, id: &str) -> bool {
        self.0.iter().any(|known| known == id)
    }

    pub(super) fn remember(&mut self, id: String) {
        self.0.push_back(id);
        if self.0.len() > RECENT_CAP {
            self.0.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    fn cell() -> StatusCell {
        Arc::new(Mutex::new(ConnectorStatus::Connecting))
    }

    #[test]
    fn a_transient_failure_is_retried_and_a_rejected_token_is_not() {
        let (status, stop) = (cell(), AtomicBool::new(false));
        let mut calls = 0;
        let answer = connect(
            &status,
            &stop,
            |_| "no".to_owned(),
            || {
                calls += 1;
                if calls == 1 {
                    Err(ConnectorError::transient("later"))
                } else {
                    Ok(calls)
                }
            },
        );
        assert_eq!(answer, Some(2));
        assert_eq!(
            *status.lock().unwrap(),
            ConnectorStatus::Retrying("later".to_owned())
        );

        let answer: Option<()> = connect(
            &status,
            &stop,
            |_| "rejected".to_owned(),
            || Err(ConnectorError::new(ErrorKind::Auth, "bad token")),
        );
        assert_eq!(answer, None);
        assert_eq!(
            *status.lock().unwrap(),
            ConnectorStatus::Failed("rejected".to_owned())
        );
    }

    #[test]
    fn a_stopped_connector_never_calls() {
        let answer: Option<()> = connect(
            &cell(),
            &AtomicBool::new(true),
            |_| String::new(),
            || panic!("called after stop"),
        );
        assert_eq!(answer, None);
    }

    #[test]
    fn only_the_newest_ids_are_remembered() {
        let mut seen = RecentIds::default();
        for n in 0..=RECENT_CAP {
            seen.remember(n.to_string());
        }
        assert!(!seen.contains("0"));
        assert!(seen.contains("1"));
        assert!(seen.contains(&RECENT_CAP.to_string()));
    }
}
