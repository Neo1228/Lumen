//! Developer tools and the log tabs.

use super::*;

impl State {
    /// Show or hide device presets and the console/network log.
    pub fn browser_toggle_devtools(&mut self) {
        self.edit_pane_prefs(|prefs| prefs.browser_devtools = !prefs.browser_devtools);
    }

    pub fn browser_show_logs(&mut self, tab: BrowserLogTab) {
        self.preview.browser_ui.log_tab = tab;
        if self.preview.browser_ui.live.is_some() {
            return;
        }
        self.browser_run(BrowserOp::Logs, false, None);
    }

    pub fn browser_clear_logs(&mut self) {
        self.preview.browser_ui.console.clear();
        self.preview.browser_ui.network.clear();
        self.browser_send(LiveCommand::ClearLogs);
        self.preview.browser_ui.notice =
            Some(lumen_i18n::tr("state.msg.cleared_console_and_network_logs"));
    }
}
