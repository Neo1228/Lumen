//! The setting that lets the built-in agent use a provider's web search
//! ([`lumen_common::web_search`]).

use crate::State;

impl State {
    /// Whether web search is on: chosen, and not forbidden.
    #[must_use]
    pub fn web_search_on(&self) -> bool {
        !self.web_search_locked() && lumen_common::web_search::load(&self.host.data_dir)
    }

    /// True when the administrator forbids web search.
    #[must_use]
    pub fn web_search_locked(&self) -> bool {
        lumen_common::admin_policy::current()
            .check_web_search()
            .is_err()
    }

    /// Turn web search on or off, from the next turn on.
    pub fn set_web_search(&mut self, on: bool) {
        if let Err(err) = lumen_common::web_search::save(&self.host.data_dir, on) {
            self.status = crate::StatusMessage::error(err.to_string());
        }
    }
}
