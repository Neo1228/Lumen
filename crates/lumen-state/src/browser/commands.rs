//! `/browser` slash command parsing and design-annotation commands.

use std::path::PathBuf;

use lumen_integrations::browser::{
    BrowserProfile, BrowserStatus, DEVICE_PRESETS, annotations, find_device_preset,
    format_annotations_for_chat, history, remove_annotation,
};

use super::model::{
    ANNOTATIONS_SHOWN, BROWSER_USAGE, BrowserClearKind, BrowserLogTab, BrowserOp,
    DEFAULT_SCREENSHOT_FILE, HISTORY_SHOWN, parse_design_args,
};
use super::ops::capture_design;
use crate::State;
use crate::common;
use crate::status::StatusMessage;

impl State {
    pub(crate) fn handle_browser_command(&mut self, rest: &str) {
        let trimmed = rest.trim();
        if trimmed.is_empty() {
            self.push_system(BROWSER_USAGE);
            return;
        }
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            self.browser_navigate_to(trimmed);
            return;
        }
        let (sub, args) = trimmed
            .split_once(char::is_whitespace)
            .map(|(a, b)| (a, b.trim()))
            .unwrap_or((trimmed, ""));
        match sub {
            "panel" | "show" => {
                self.browser_show_panel();
                self.browser_refresh();
            }
            "open" => {
                if args.is_empty() {
                    self.status = StatusMessage::info("Usage: /browser open <url>");
                } else {
                    self.browser_navigate_to(args);
                }
            }
            "state" | "status" => self.browser_refresh_announced(),
            "tabs" | "pages" => self.browser_tabs_refresh(),
            "back" => {
                if self.browser_ui.open && self.browser_ui.live.is_some() {
                    self.browser_back();
                    self.push_system("Went back");
                } else {
                    if self.browser_ui.page.can_back {
                        self.browser_ui.page.loading = true;
                    }
                    self.browser_run(BrowserOp::Back, true, None);
                }
            }
            "forward" => {
                if self.browser_ui.open && self.browser_ui.live.is_some() {
                    self.browser_forward();
                    self.push_system("Went forward");
                } else {
                    if self.browser_ui.page.can_forward {
                        self.browser_ui.page.loading = true;
                    }
                    self.browser_run(BrowserOp::Forward, true, None);
                }
            }
            "reload" => {
                if self.browser_ui.open && self.browser_ui.live.is_some() {
                    self.browser_reload();
                    self.push_system("Reloaded");
                } else {
                    self.browser_ui.page.loading = true;
                    self.browser_run(BrowserOp::Reload(true), true, None);
                }
            }
            "stop" => {
                if self.browser_ui.open && self.browser_ui.live.is_some() {
                    self.browser_stop();
                    self.push_system("Stopped loading");
                } else {
                    self.browser_run(BrowserOp::Stop, true, None);
                }
            }
            "find" => {
                if args.is_empty() {
                    self.browser_find_open();
                    self.status = StatusMessage::info("Find in page: type a query and press Enter");
                } else {
                    self.browser_find_submit(args);
                }
            }
            "next" => self.browser_find_next(),
            "prev" => self.browser_find_prev(),
            "find-close" | "unfind" => self.browser_find_close(),
            "console" => self.browser_show_logs(BrowserLogTab::Console),
            "network" => self.browser_show_logs(BrowserLogTab::Network),
            "logs" if args == "clear" => {
                self.browser_clear_logs();
                self.status = StatusMessage::info("Console and network logs cleared");
            }
            "logs" => self.browser_show_logs(BrowserLogTab::Console),
            "emulate" => self.browser_emulate_command(args),
            "clear" => self.browser_clear_command(args),
            "shot" | "screenshot" => self.browser_shot_command(args),
            "history" => self.browser_history(),
            "design" => self.browser_design(args),
            "annotations" if args.split_whitespace().next() == Some("remove") => {
                self.browser_remove_annotation(args);
            }
            "annotations" => self.browser_annotations(),
            "close" | "detach" => {
                self.browser_close_panel();
                self.browser_profile = None;
                self.browser_ui.active_tab = None;
                self.browser_ui.tabs.clear();
                self.browser_ui.status = BrowserStatus::Disconnected {
                    port: None,
                    reason: "detached by user".to_owned(),
                };
                self.status = StatusMessage::info("Browser bridge detached");
            }
            other => {
                if other.starts_with("http://") || other.starts_with("https://") {
                    self.browser_navigate_to(other);
                } else {
                    self.status = StatusMessage::info(format!(
                        "Unknown /browser subcommand '{other}'. Use panel|open|state|tabs|back|forward|reload|stop|find|console|network|emulate|clear|shot|history|design|annotations|close"
                    ));
                }
            }
        }
    }

    fn browser_emulate_command(&mut self, args: &str) {
        if args.is_empty() {
            let names: Vec<&str> = DEVICE_PRESETS.iter().map(|preset| preset.id).collect();
            self.push_system(format!("Device presets: {}", names.join(", ")));
            return;
        }
        if matches!(args, "off" | "none" | "clear") {
            self.browser_emulate(None);
            return;
        }
        match find_device_preset(args) {
            Some(preset) => self.browser_emulate(Some(preset.id)),
            None => {
                let names: Vec<&str> = DEVICE_PRESETS.iter().map(|preset| preset.id).collect();
                self.status = StatusMessage::info(format!(
                    "Unknown device preset '{args}'. Use {} or off",
                    names.join(", ")
                ));
            }
        }
    }

    fn browser_clear_command(&mut self, args: &str) {
        let kind = match args.trim() {
            "" | "all" => BrowserClearKind::All,
            "cookies" => BrowserClearKind::Cookies,
            "storage" => BrowserClearKind::Storage,
            "cache" => BrowserClearKind::Cache,
            other => {
                self.status = StatusMessage::info(format!(
                    "Usage: /browser clear [all|cookies|storage|cache] (got '{other}')"
                ));
                return;
            }
        };
        self.browser_clear_data(kind);
    }

    fn browser_shot_command(&mut self, args: &str) {
        let mut clipboard = false;
        let mut path: Option<PathBuf> = None;
        for token in args.split_whitespace() {
            match token {
                "--clip" | "--clipboard" => clipboard = true,
                _ if path.is_none() && !token.starts_with('-') => {
                    path = Some(common::absolute_in(&self.cwd, token));
                }
                other => {
                    self.status = StatusMessage::info(format!("Unknown shot option: {other}"));
                    return;
                }
            }
        }
        if path.is_none() && !clipboard {
            path = Some(self.cwd.join(DEFAULT_SCREENSHOT_FILE));
        }
        self.browser_screenshot_to(path, clipboard);
    }

    fn browser_history(&mut self) {
        match history(&self.cwd, &self.data_dir, HISTORY_SHOWN) {
            Ok(entries) if entries.is_empty() => {
                self.push_system("No browser history for this workspace");
            }
            Ok(entries) => {
                let lines: Vec<String> = entries
                    .iter()
                    .map(|entry| format!("{} · {}", entry.title, entry.url))
                    .collect();
                self.push_system(lines.join("\n"));
            }
            Err(err) => self.status = StatusMessage::info(format!("Browser history error: {err}")),
        }
    }

    /// `/browser design <selector> [--] note`: capture the element on a worker thread.
    fn browser_design(&mut self, args: &str) {
        let (selector, note) = parse_design_args(args);
        if selector.is_empty() {
            self.status = StatusMessage::info(BROWSER_USAGE);
            return;
        }
        let (cwd, data_dir) = (self.cwd.clone(), self.data_dir.clone());
        let target_id = self.browser_ui.active_tab.clone();
        let (selector, note) = (selector, note);
        self.spawn_task(
            "browser design",
            move || capture_design(&cwd, &data_dir, target_id.as_deref(), &selector, &note),
            |s, result| match result {
                Ok((profile, text, id)) => {
                    let attached = s.attach_browser_profile(profile);
                    s.push_system(&text);
                    s.status = StatusMessage::info(format!("Captured design annotation {id}"));
                    s.browser_ui.notice = Some(format!("Captured annotation {id}"));
                    s.note_detached(attached);
                }
                Err(status) => s.status = StatusMessage::info(status),
            },
        );
    }

    fn browser_remove_annotation(&mut self, args: &str) {
        let id = args.split_whitespace().nth(1).unwrap_or("");
        if id.is_empty() {
            self.status = StatusMessage::info("Usage: /browser annotations remove <id>");
            return;
        }
        match remove_annotation(&self.cwd, &self.data_dir, id) {
            Ok(true) => self.status = StatusMessage::info(format!("Removed annotation {id}")),
            Ok(false) => {
                self.status = StatusMessage::info(format!("No annotation {id} in this workspace"))
            }
            Err(err) => self.status = StatusMessage::info(format!("Annotation error: {err}")),
        }
    }

    fn browser_annotations(&mut self) {
        match annotations(&self.cwd, &self.data_dir) {
            Ok(items) if items.is_empty() => {
                self.push_system("No design annotations for this workspace");
            }
            Ok(items) => {
                let shown = items.len().min(ANNOTATIONS_SHOWN);
                let mut text = format_annotations_for_chat(&items[..shown]);
                if items.len() > shown {
                    text.push_str(&common::more_not_shown(items.len() - shown));
                }
                self.push_system(&text);
            }
            Err(err) => self.status = StatusMessage::info(format!("Annotation error: {err}")),
        }
    }

    /// Adopt the browser bridge a finished task launched, unless the workspace it belongs to is
    /// no longer the open one. Returns whether it was attached.
    fn attach_browser_profile(&mut self, profile: BrowserProfile) -> bool {
        let current = self.task_workspace_is_current();
        if current {
            self.browser_ui.status = BrowserStatus::Connected { port: profile.port };
            self.browser_profile = Some(profile);
        }
        current
    }

    fn note_detached(&mut self, attached: bool) {
        if !attached {
            self.status = StatusMessage::info(format!(
                "{} · workspace changed, bridge not attached",
                self.status
            ));
        }
    }
}
