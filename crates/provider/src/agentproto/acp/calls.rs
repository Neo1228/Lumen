//! Agents started outside a turn. Each leads a process group of its own and may ignore a closed
//! input, so quitting ends them here: turns have their own way.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The agents one window asks something of outside its turns.
#[derive(Clone, Debug, Default)]
pub struct AgentCalls(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<CallState>,
    left: Condvar,
}

#[derive(Debug, Default)]
struct CallState {
    stopped: bool,
    running: usize,
}

impl AgentCalls {
    fn state(&self) -> MutexGuard<'_, CallState> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Register a call before its agent starts; `None` once the window is closing.
    pub(super) fn begin(&self) -> Option<RunningCall> {
        let mut state = self.state();
        if state.stopped {
            return None;
        }
        state.running += 1;
        Some(RunningCall(self.clone()))
    }

    /// Tell every call to end its agent, and let no other start.
    pub fn stop(&self) {
        self.state().stopped = true;
    }

    /// [`Self::stop`], then wait until each agent is gone, for at most `limit`. `false` when one
    /// is still being ended.
    pub fn end(&self, limit: Duration) -> bool {
        self.stop();
        let deadline = Instant::now() + limit;
        let mut state = self.state();
        while state.running > 0 {
            let Some(rest) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            state = self
                .0
                .left
                .wait_timeout(state, rest)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }
}

/// One registered call. It is dropped after its agent has ended.
#[derive(Debug)]
pub(super) struct RunningCall(AgentCalls);

impl RunningCall {
    pub(super) fn stopped(&self) -> bool {
        self.0.state().stopped
    }
}

impl Drop for RunningCall {
    fn drop(&mut self) {
        self.0.state().running -= 1;
        self.0.0.left.notify_all();
    }
}
