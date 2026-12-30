//! Which model does which part of a turn.
//!
//! A host that lets the user pick a cheaper model for side work sets it for the thread that sends
//! the turn ([`scope`]). Nothing is routed unless a host does so, and a routed model always uses the
//! turn's own provider, endpoint and key, so provider policy is unchanged.

use std::cell::RefCell;

/// Per-turn choices a host makes before it sends.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Routing {
    /// Model for the read-only `scout` subagent; empty keeps the turn's model. When it fails, the
    /// turn's model does the same task once.
    pub explore_model: String,
    /// Start no configured MCP servers and load no hooks: only the built-in tools run. Used by
    /// measurement runs, which must not execute anything the user set up for daily work.
    pub isolated: bool,
}

/// What a routed request was for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// An exploration subagent.
    Explore,
    /// A request without tools, such as a commit message.
    Side,
    /// A request that summarises earlier messages to shorten the history.
    Compaction,
}

impl Purpose {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Explore => "explore",
            Self::Side => "side",
            Self::Compaction => "compaction",
        }
    }

    /// Whether the call only serves the task, without doing any of its work: hosts count these
    /// apart from the turn's own spend.
    #[must_use]
    pub const fn is_auxiliary(self) -> bool {
        match self {
            Self::Explore => false,
            Self::Side | Self::Compaction => true,
        }
    }
}

thread_local! {
    static CURRENT: RefCell<Routing> = RefCell::new(Routing::default());
}

/// Restores the previous routing even when the turn unwinds.
struct Restore(Routing);

impl Drop for Restore {
    fn drop(&mut self) {
        let previous = std::mem::take(&mut self.0);
        CURRENT.with(|current| *current.borrow_mut() = previous);
    }
}

/// Run `f` with `routing` in force on this thread.
pub fn scope<T>(routing: Routing, f: impl FnOnce() -> T) -> T {
    let _restore = Restore(CURRENT.with(|current| current.replace(routing)));
    f()
}

/// The routing in force on this thread.
pub(crate) fn current() -> Routing {
    CURRENT.with(|current| current.borrow().clone())
}
