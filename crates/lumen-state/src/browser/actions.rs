//! Browser panel actions: panel state, navigation, find, logs, emulation and screenshots.

use std::path::PathBuf;

use lumen_integrations::browser::{FindDirection, FindResult, PageTarget};

use super::apply::{apply_browser_result, valid_active_tab};
use super::model::{
    BrowserClearKind, BrowserLogTab, BrowserOp, BrowserUi, DEFAULT_SCREENSHOT_FILE,
    normalize_address,
};
use super::ops::run_browser_op;
use crate::State;
use crate::status::StatusMessage;

impl State {
    /// Browser panel state for the view.
    pub fn browser(&self) -> &BrowserUi {
        &self.browser_ui
    }

    /// Show the browser panel without launching anything.
    pub fn browser_show_panel(&mut self) {
        self.browser_ui.open = true;
        self.status = StatusMessage::info("Browser");
    }

    /// Hide the browser panel; the external browser keeps running.
    pub fn browser_close_panel(&mut self) {
        self.browser_ui.open = false;
    }

    /// Address bar input changed.
    pub fn browser_set_address(&mut self, text: &str) {
        self.browser_ui.address = text.to_owned();
    }

    /// Address bar submitted.
    pub fn browser_submit_address(&mut self, text: &str) {
        match normalize_address(text) {
            Ok(url) => {
                self.browser_ui.address = url.clone();
                self.browser_navigate_to(&url);
            }
            Err(err) => {
                self.browser_ui.notice = Some(err.clone());
                self.status = StatusMessage::info(format!("Browser: {err}"));
            }
        }
    }

    pub(super) fn browser_run(
        &mut self,
        op: BrowserOp,
        announce: bool,
        fallback_url: Option<String>,
    ) {
        let previous_port = self.browser_profile.as_ref().map(|profile| profile.port);
        let target_id = self.browser_ui.active_tab.clone();
        let cwd = self.cwd.clone();
        let data_dir = self.data_dir.clone();
        let label = op.label();
        self.spawn_task(
            label,
            move || run_browser_op(&cwd, &data_dir, previous_port, target_id.as_deref(), &op),
            move |state, result| {
                apply_browser_result(state, result, announce, fallback_url);
            },
        );
    }

    pub fn browser_refresh(&mut self) {
        self.browser_run(BrowserOp::Refresh, false, None);
    }

    pub fn browser_refresh_announced(&mut self) {
        self.browser_run(BrowserOp::Refresh, true, None);
    }

    pub fn browser_navigate_to(&mut self, url: &str) {
        match normalize_address(url) {
            Ok(url) => {
                self.browser_ui.address = url.clone();
                self.browser_ui.open = true;
                self.browser_ui.notice = Some(format!("Loading {url}"));
                self.browser_ui.page.loading = true;
                self.browser_run(BrowserOp::Navigate(url.clone()), false, Some(url));
            }
            Err(err) => {
                self.browser_ui.notice = Some(err.clone());
                self.status =
                    StatusMessage::info(format!("Usage: /browser open <http(s)://url> · {err}"));
            }
        }
    }

    pub fn browser_back(&mut self) {
        if self.browser_ui.page.can_back {
            self.browser_ui.page.loading = true;
        }
        self.browser_run(BrowserOp::Back, false, None);
    }

    pub fn browser_forward(&mut self) {
        if self.browser_ui.page.can_forward {
            self.browser_ui.page.loading = true;
        }
        self.browser_run(BrowserOp::Forward, false, None);
    }

    pub fn browser_reload(&mut self) {
        self.browser_ui.page.loading = true;
        self.browser_run(BrowserOp::Reload(true), false, None);
    }

    pub fn browser_stop(&mut self) {
        self.browser_run(BrowserOp::Stop, false, None);
    }

    /// The address-bar reload/stop button.
    pub fn browser_toggle_load(&mut self) {
        if self.browser_ui.page.loading {
            self.browser_stop();
        } else {
            self.browser_reload();
        }
    }

    /// Replace the known page list and active page, e.g. from an external
    /// snapshot or when restoring a panel view.
    pub fn browser_set_pages(&mut self, tabs: Vec<PageTarget>, active: Option<String>) {
        self.browser_ui.tabs = tabs;
        self.browser_ui.active_tab = active;
        self.browser_ui.active_tab = valid_active_tab(&self.browser_ui);
    }

    pub fn browser_select_tab(&mut self, id: &str) {
        if !self.browser_ui.tabs.iter().any(|target| target.id == id) {
            self.browser_ui.notice = Some("Page is no longer open".to_owned());
            return;
        }
        self.browser_ui.active_tab = Some(id.to_owned());
        self.browser_run(BrowserOp::Refresh, false, None);
    }

    pub fn browser_tabs_refresh(&mut self) {
        self.browser_run(BrowserOp::Refresh, true, None);
    }

    /// Find bar typing.
    pub fn browser_find_input(&mut self, text: &str) {
        self.browser_ui.find_query = text.to_owned();
    }

    /// Find bar submitted or the Find button pressed.
    pub fn browser_find_submit(&mut self, text: &str) {
        self.browser_ui.find_query = text.to_owned();
        self.browser_find_open();
        self.browser_find_search(FindDirection::Initial);
    }

    pub fn browser_find_open(&mut self) {
        self.browser_ui.find_open = true;
    }

    pub(super) fn browser_find_search(&mut self, direction: FindDirection) {
        let query = self.browser_ui.find_query.clone();
        if query.is_empty() {
            self.browser_ui.notice = Some("Type something to find".to_owned());
            return;
        }
        let case_sensitive = self.browser_ui.find_case_sensitive;
        self.browser_run(
            BrowserOp::Find {
                query,
                direction,
                case_sensitive,
            },
            false,
            None,
        );
    }

    pub fn browser_find_next(&mut self) {
        self.browser_find_search(FindDirection::Next);
    }

    pub fn browser_find_prev(&mut self) {
        self.browser_find_search(FindDirection::Prev);
    }

    pub fn browser_find_toggle_case(&mut self) {
        self.browser_ui.find_case_sensitive = !self.browser_ui.find_case_sensitive;
        if !self.browser_ui.find_query.is_empty() {
            self.browser_find_search(FindDirection::Initial);
        }
    }

    pub fn browser_find_close(&mut self) {
        self.browser_ui.find_open = false;
        self.browser_ui.find_result = FindResult {
            matches: 0,
            index: None,
        };
        if self.browser_profile.is_some() {
            self.browser_run(BrowserOp::ClearFind, false, None);
        }
    }

    pub fn browser_show_logs(&mut self, tab: BrowserLogTab) {
        self.browser_ui.log_tab = tab;
        self.browser_run(BrowserOp::Logs, false, None);
    }

    pub fn browser_clear_logs(&mut self) {
        self.browser_ui.console.clear();
        self.browser_ui.network.clear();
        self.browser_ui.notice = Some("Cleared console and network logs".to_owned());
    }

    pub fn browser_emulate(&mut self, preset: Option<&str>) {
        self.browser_run(BrowserOp::Emulate(preset.map(str::to_owned)), false, None);
    }

    pub fn browser_clear_data(&mut self, kind: BrowserClearKind) {
        self.browser_run(BrowserOp::ClearData(kind), false, None);
    }

    pub fn browser_screenshot_to(&mut self, path: Option<PathBuf>, clipboard: bool) {
        self.browser_run(BrowserOp::Screenshot { path, clipboard }, false, None);
    }

    /// Save a screenshot under the workspace directory (default path).
    pub fn browser_screenshot(&mut self) {
        let path = self.cwd.join(DEFAULT_SCREENSHOT_FILE);
        self.browser_screenshot_to(Some(path), false);
    }

    /// Capture a screenshot and put it on the clipboard.
    pub fn browser_screenshot_clipboard(&mut self) {
        self.browser_screenshot_to(None, true);
    }
}
