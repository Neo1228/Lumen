//! "Install the lumen command": link the app's command into a folder of the user's that is on
//! `PATH`, after asking. No administrator rights are used.

use std::path::Path;

use lumen_common::cli_tool;
use lumen_i18n::{Arg, tr, tr_args};

use crate::State;
use crate::status::StatusMessage;

impl State {
    /// Where the link would go, while the question is open.
    #[must_use]
    pub fn cli_link_pending(&self) -> Option<&Path> {
        self.app.settings_ui.cli_link.as_deref()
    }

    /// Find a place for the link and ask before writing it.
    pub fn cli_install_ask(&mut self) {
        if cli_tool::on_login_path() {
            self.status = StatusMessage::info(tr("cli.install.found"));
            return;
        }
        let path = lumen_common::proc::login_env::var_os("PATH").unwrap_or_default();
        let place =
            lumen_common::host::home_dir().and_then(|home| cli_tool::link_place(&path, &home));
        if cli_tool::binary().is_none() || place.is_none() {
            self.status = StatusMessage::error(tr("cli.install.no_folder"));
        }
        self.app.settings_ui.cli_link = place.filter(|_| cli_tool::binary().is_some());
        self.mark_dirty();
    }

    pub fn cli_install_cancel(&mut self) {
        self.app.settings_ui.cli_link = None;
        self.mark_dirty();
    }

    /// Write the link the user was asked about.
    pub fn cli_install_confirm(&mut self) {
        let (Some(link), Some(binary)) = (self.app.settings_ui.cli_link.take(), cli_tool::binary())
        else {
            return;
        };
        let shown = link.display().to_string();
        self.status = match cli_tool::link(&binary, &link) {
            Ok(()) => {
                StatusMessage::success(tr_args("cli.install.done", &[("path", Arg::Str(&shown))]))
            }
            Err(error) => StatusMessage::error(tr_args(
                "cli.install.failed",
                &[
                    ("path", Arg::Str(&shown)),
                    ("error", Arg::Str(&error.to_string())),
                ],
            )),
        };
        self.mark_dirty();
    }
}
