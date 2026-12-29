//! Remote-host shells and the phone viewport.

use super::*;

impl State {
    /// A mobile client's lease on the active terminal's grid. `restore_at` is set when the last
    /// subscriber leaves and the user chose a finite auto-restore delay; `None` means the grid
    /// stays at the phone size until desktop explicitly reclaims it.
    pub(crate) fn terminal_mobile_viewport(&mut self, cols: u16, rows: u16) -> (u16, u16) {
        self.sync_terminal_pane();
        let cols = cols.clamp(30, 240);
        let rows = rows.clamp(6, 80);
        if self.terms.term.mobile_viewport.is_none() {
            self.terms.term.mobile_previous_grid = Some(self.terminal_grid_size());
        }
        self.terms.term.mobile_viewport = Some(MobileViewport {
            cols,
            rows,
            restore_at: None,
        });
        self.terms.term.dirty = true;
        (rows, cols)
    }

    /// The last mobile subscriber left: hold the phone grid now and restore after the configured
    /// delay, or indefinitely when the setting is `indefinite`.
    pub(crate) fn terminal_release_mobile_viewport(&mut self, now: Instant) -> bool {
        let Some(fit) = self.terms.term.mobile_viewport.as_mut() else {
            return false;
        };
        let delay = match self.app.settings_ui.workflow.mobile_auto_restore.as_str() {
            "60s" => Some(Duration::from_secs(60)),
            "5m" => Some(Duration::from_secs(300)),
            "30m" => Some(Duration::from_secs(1800)),
            _ => None,
        };
        fit.restore_at = delay.map(|delay| now + delay);
        true
    }

    /// Explicit desktop restore: drop any mobile lease and return the terminal to the pane grid
    /// on the next poll.
    pub(crate) fn terminal_restore_for_desktop(&mut self) -> bool {
        let held = self.terms.term.mobile_viewport.is_some();
        if held {
            self.restore_mobile_viewport();
        }
        held
    }

    /// Drop the phone grid and put the PTY back on the desktop grid captured when the lease began.
    pub(super) fn restore_mobile_viewport(&mut self) {
        self.terms.term.mobile_viewport = None;
        if let Some((rows, cols)) = self.terms.term.mobile_previous_grid.take() {
            self.terms.term.grid = (rows, cols);
            if let Some(session) = self.terms.term.session.as_mut() {
                session.resize(rows, cols);
            }
            self.terms.term.dirty = true;
        }
    }

    /// `(cols, rows, holds_after_leave, restoring_at)` for the IPC viewport query.
    pub(crate) fn terminal_mobile_viewport_info(&self) -> (u16, u16, bool, Option<Instant>) {
        let (rows, cols) = self.terminal_grid_size();
        match self.terms.term.mobile_viewport {
            Some(fit) => (fit.cols, fit.rows, fit.restore_at.is_none(), fit.restore_at),
            None => (cols, rows, false, None),
        }
    }
}

impl State {
    /// The host behind the active terminal tab. A tab rejoined from the daemon is looked up by
    /// its session key.
    pub(crate) fn terminal_remote(&self) -> Option<RemoteTerminal> {
        self.terms.term.remote.clone().or_else(|| {
            let key = self.terms.term.session.as_ref()?.persistent_key()?;
            self.terms
                .term
                .store_cache
                .as_ref()?
                .remote_sessions
                .get(key)
                .cloned()
        })
    }

    /// Before text meant for this computer is typed: leave a remote tab for a new local one.
    pub(crate) fn terminal_leave_remote(&mut self) {
        self.sync_terminal_pane();
        if self.terminal_remote().is_some() {
            self.terminal_new_tab();
        }
    }
}
