//! Importing cookies from a user-selected file into the built-in browser.
//!
//! The file is parsed and validated by `lumen_integrations::browser`; the cookies are merged into
//! the mode-0600 store under the data directory and set in the running browser. The store is
//! applied again whenever the browser starts, so imported logins survive restarts.

use std::path::Path;

use lumen_integrations::browser::{
    ImportedCookie, LiveCommand, clear_store, load_store, merge_into_store, parse_cookie_file,
};

use crate::State;
use crate::i18n::{Arg, tr, tr_args};

impl State {
    /// Number of imported cookies kept for the browser.
    pub fn browser_imported_cookie_count(&self) -> usize {
        load_store(&self.host.data_dir).len()
    }

    /// Import the cookie file at `path` (`~` is expanded) and report the outcome in the settings
    /// note: how many cookies were stored, how many entries were skipped and how many values
    /// were encrypted and could not be read.
    pub fn browser_import_cookies(&mut self, path: &str) {
        let path = path.trim();
        if path.is_empty() {
            let reason = tr("state.msg.cookies_need_path");
            let failure = self.cookie_failure(&reason);
            self.edit_pane_prefs(|p| p.browser_dialog_error = failure.clone());
            self.settings_note(failure);
            return;
        }
        let file = crate::util::expand_tilde(path);
        match self.import_cookie_file(&file) {
            Ok(note) => {
                self.edit_pane_prefs(|p| p.browser_dialog_error.clear());
                self.settings_note(note);
            }
            Err(reason) => {
                let failure = self.cookie_failure(&reason);
                self.edit_pane_prefs(|p| p.browser_dialog_error = failure.clone());
                self.settings_note(failure);
            }
        }
    }

    fn cookie_failure(&self, reason: &str) -> String {
        tr_args("state.msg.cookies_failed", &[("reason", Arg::Str(reason))])
    }

    fn import_cookie_file(&mut self, file: &Path) -> Result<String, String> {
        let parsed = parse_cookie_file(file)?;
        let imported = parsed.cookies.len();
        if imported > 0 {
            merge_into_store(&self.host.data_dir, &parsed.cookies)
                .map_err(|err| err.to_string())?;
            let cookies: Vec<ImportedCookie> = parsed.cookies;
            self.browser_send(LiveCommand::ImportCookies(cookies));
        }
        let mut note = if imported > 0 {
            tr_args("state.msg.cookies_imported", &[("n", Arg::Usize(imported))])
        } else {
            tr("state.msg.cookies_none")
        };
        let skipped = parsed.skipped.len();
        if skipped > 0 {
            note.push_str(". ");
            note.push_str(&tr_args(
                "state.msg.cookies_skipped",
                &[("n", Arg::Usize(skipped))],
            ));
        }
        if parsed.encrypted > 0 {
            note.push_str(". ");
            note.push_str(&tr_args(
                "state.msg.cookies_encrypted",
                &[("n", Arg::Usize(parsed.encrypted))],
            ));
        }
        Ok(note)
    }

    /// Delete the stored imported cookies and, when the browser is open, clear its cookies. A
    /// closed browser is never started just to do this: it keeps the cookies it already holds
    /// until it is opened and cleared from the browser panel.
    pub fn browser_forget_imported_cookies(&mut self) {
        clear_store(&self.host.data_dir);
        self.browser_send(LiveCommand::ClearData(
            lumen_integrations::browser::ClearKind::Cookies,
        ));
        self.settings_note(tr("state.msg.cookies_forgotten"));
    }

    /// Set the stored cookies in a browser that just started.
    pub(super) fn browser_apply_stored_cookies(&mut self) {
        let cookies = load_store(&self.host.data_dir);
        if !cookies.is_empty() {
            self.browser_send(LiveCommand::SeedCookies(cookies));
        }
    }
}
