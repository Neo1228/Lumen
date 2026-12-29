//! Browser panel actions: panel state, navigation, find, logs, emulation,
//! screenshots and live input forwarding.

use std::path::PathBuf;

use lumen_input::{Chord, KeyInput};
use lumen_integrations::browser::{
    BrowserLive, FindDirection, FindResult, LiveButton, LiveCommand,
};

use super::apply::{apply_browser_result, apply_live_snapshot};
use super::input::{chord_to_live, key_to_live, modifier_bits};
use super::layout::{BrowserChrome, BrowserLayout};
use super::model::{
    BrowserClearKind, BrowserLogTab, BrowserOp, BrowserUi, DEFAULT_SCREENSHOT_FILE,
    normalize_address,
};
use super::ops::run_browser_op;
use crate::State;
use crate::drag::{Drag, TabDrag};
use crate::status::StatusMessage;

/// `url` with a bare `localhost` host replaced by `<worktree>.localhost`, so parallel dev servers
/// of different worktrees get their own origin (and cookies). Other hosts stay as they are.
fn label_localhost(url: &str, worktree: &std::path::Path) -> String {
    let label: String = worktree
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect();
    let label = label.trim_matches('-');
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let (host_port, tail) = rest
        .find(['/', '?', '#'])
        .map_or((rest, ""), |at| rest.split_at(at));
    let (host, port) = host_port
        .split_once(':')
        .map_or((host_port, ""), |(host, port)| (host, port));
    if label.is_empty() || !host.eq_ignore_ascii_case("localhost") {
        return url.to_owned();
    }
    let port = if port.is_empty() {
        String::new()
    } else {
        format!(":{port}")
    };
    format!("{scheme}://{label}.localhost{port}{tail}")
}

#[cfg(test)]
thread_local! {
    /// Set by tests that drive tab and toolbar state without a browser behind it.
    pub(super) static SUPPRESS_BROWSER_OPS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl State {
    /// Browser panel state for the view.
    pub fn browser(&self) -> &BrowserUi {
        &self.preview.browser_ui
    }

    /// Show the browser panel without launching anything.
    pub fn browser_show_panel(&mut self) {
        self.browser_reveal_tab();
        self.setup_note_browser_used();
        self.browser_load_bookmarks();
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.browser"));
    }

    /// Put the browser tab on screen, leaving any page that covers the workbench.
    pub(super) fn browser_reveal_tab(&mut self) {
        let from = self.page().map(crate::session_nav::Place::Page);
        self.preview.browser_ui.open = true;
        self.drop_page();
        let kind = lumen_core::tabs::TabKind::Browser;
        if self.layout.bench.contains(&kind) {
            self.layout.bench.reveal(kind);
        } else {
            self.layout.bench.show_in_primary_after(kind, None);
        }
        if let Some(from) = from {
            self.note_navigation(from);
        }
    }

    /// Hide the browser panel and stop the live stream; the external browser
    /// keeps running.
    pub fn browser_close_panel(&mut self) {
        self.browser_hide_panel();
        let closed = self.layout.bench.close(&lumen_core::tabs::TabKind::Browser);
        if closed.primary_changed && !closed.primary_emptied {
            self.apply_active_tab();
        }
        self.save();
    }

    /// Stop showing the page (and its live stream) while the browser tab stays in the strip.
    pub(crate) fn browser_hide_panel(&mut self) {
        self.preview.browser_ui.open = false;
        self.preview.browser_ui.page_focused = false;
        self.preview.browser_ui.mouse_down = false;
        self.preview.browser_ui.preedit.clear();
        if let Some(live) = self.preview.browser_ui.live.take() {
            drop(live);
        }
        self.preview.browser_ui.live_viewport = (0.0, 0.0);
        self.preview.browser_ui.live_revision = 0;
        self.preview.browser_ui.visible_frame_seq = 0;
    }

    /// Panel rectangle `(x, y, width, height)` for the current window size.
    pub fn browser_panel_rect(&self, width: f32, height: f32) -> (f32, f32, f32, f32) {
        let layout = self.browser_layout_for(width, height);
        (
            layout.panel_x,
            layout.panel_y,
            layout.panel_w,
            layout.panel_h,
        )
    }

    /// Page viewport rectangle `(x, y, width, height)` for the current window size.
    pub fn browser_viewport_rect(&self, width: f32, height: f32) -> (f32, f32, f32, f32) {
        let layout = self.browser_layout_for(width, height);
        (
            layout.viewport_x,
            layout.viewport_y,
            layout.viewport_w,
            layout.viewport_h,
        )
    }

    fn browser_layout(&self) -> BrowserLayout {
        self.browser_layout_for(self.layout.viewport.0, self.layout.viewport.1)
    }

    /// The centre pane the browser fills for a `width` x `height` window: right of the rail and
    /// sidebar, below the menu bar, the tab strip and its hairline, above the status bar.
    fn browser_layout_for(&self, width: f32, height: f32) -> BrowserLayout {
        let widths = self.layout_widths();
        let x = widths.rail + widths.sidebar;
        let y = self.menu_bar_height() + lumen_core::layout::APP_HEADER_H + 1.0;
        let right_gap = if widths.inspector > 0.0 { 0.0 } else { 6.0 };
        let w = (widths.main - right_gap).max(0.0).min((width - x).max(0.0));
        let h = (height - y - self.status_bar_h()).max(0.0);
        // The page list, viewport and toolbar need about 760px; a narrower centre pane lets the
        // browser take everything right of the rail instead of clipping its controls.
        let (x, y, w, h) = if self.dock().is_split() {
            self.browser_split_rect(width, height)
        } else if w < 760.0 {
            let rail = widths.rail;
            (rail, y, (width - rail - 6.0).max(0.0), h)
        } else {
            (x, y, w, h)
        };
        let prefs = self.pane_prefs();
        let chrome = BrowserChrome::new(w, prefs.browser_pages_hidden, prefs.browser_devtools);
        BrowserLayout::for_pane(x, y, w, h, self.preview.browser_ui.find_open, chrome)
    }

    /// The body of the split pane that holds the browser, placed as the view lays the panes
    /// out. A pane that is not on screen (another one is expanded) puts it outside the window.
    fn browser_split_rect(&self, width: f32, height: f32) -> (f32, f32, f32, f32) {
        let widths = self.layout_widths();
        let menu = self.menu_bar_height();
        let right_gap = if widths.inspector > 0.0 { 0.0 } else { 6.0 };
        let card_w = (widths.main - right_gap).max(320.0);
        let content_h = (height - self.status_bar_h() - menu).max(200.0);
        let body_h = (content_h - lumen_core::layout::APP_HEADER_H).max(220.0);
        let shown = self
            .group_showing(&lumen_core::tabs::TabKind::Browser)
            .and_then(|group| {
                let rect = self.dock_geometry_local(card_w, body_h).group(group)?;
                Some((group, rect))
            });
        let Some((group, rect)) = shown else {
            return (-4.0 * width.max(1.0), 0.0, 320.0, 260.0);
        };
        // The primary pane's strip is the window header (with its hairline); a split pane
        // draws its own.
        let strip = if group == lumen_core::dock::PRIMARY_GROUP {
            1.0
        } else {
            lumen_core::layout::TAB_STRIP_H
        };
        (
            widths.rail + widths.sidebar + rect.x,
            menu + lumen_core::layout::APP_HEADER_H + rect.y + strip,
            rect.w,
            (rect.h - strip).max(0.0),
        )
    }

    /// Whether the page has somewhere to draw: open, and its pane is not hidden behind an
    /// expanded one or being dragged over.
    pub fn browser_on_screen(&self) -> bool {
        self.preview.browser_ui.open
            && self.fleet.worker_sheet.is_none()
            && !matches!(self.layout.drag, Drag::Tab(TabDrag::Moving { .. }))
            && (!self.dock().is_split()
                || self
                    .group_showing(&lumen_core::tabs::TabKind::Browser)
                    .is_some_and(|group| {
                        self.expanded_group()
                            .is_none_or(|expanded| expanded == group)
                    }))
    }

    /// The pane's optional parts and their sizes for a `width` x `height` window.
    pub fn browser_chrome(&self, width: f32, height: f32) -> BrowserChrome {
        let layout = self.browser_layout_for(width, height);
        BrowserChrome {
            tabs_w: layout.tabs_w,
            logs_h: layout.logs_h,
            footer_h: BrowserChrome::new(layout.panel_w, false, layout.logs_h > 0.0).footer_h,
        }
    }

    /// Start the persistent live CDP bridge if the panel is open and none runs.
    pub(super) fn browser_ensure_live(&mut self) {
        if !self.preview.browser_ui.open || self.preview.browser_ui.live.is_some() {
            return;
        }
        // A test that sets the flag never gets a real browser process.
        #[cfg(test)]
        if SUPPRESS_BROWSER_OPS.with(std::cell::Cell::get) {
            return;
        }
        let layout = self.browser_layout();
        let width = layout.viewport_w;
        let height = layout.viewport_h;
        let previous_port = self
            .preview
            .browser_profile
            .as_ref()
            .map(|profile| profile.port);
        let target_id = self.preview.browser_ui.active_tab.clone();
        let url = if self.preview.browser_ui.address.starts_with("http") {
            self.preview.browser_ui.address.clone()
        } else if self.preview.browser_ui.page.url.starts_with("http") {
            self.preview.browser_ui.page.url.clone()
        } else {
            String::new()
        };
        let home = self.browser_home().to_owned();
        let url = if url.is_empty() { home } else { url };
        let hint = (!url.is_empty()).then_some(url.as_str());
        let live = BrowserLive::start_launch(
            &self.ws.cwd,
            &self.host.data_dir,
            previous_port,
            target_id.as_deref(),
            hint,
            width,
            height,
        );
        self.preview.browser_ui.live = Some(live);
        self.browser_apply_stored_cookies();
        self.browser_push_settings();
        self.preview.browser_ui.live_revision = 0;
        self.preview.browser_ui.live_notice = None;
        self.preview.browser_ui.live_viewport = (width, height);
        self.preview.browser_ui.visible_frame_seq = 0;
    }

    /// Whether the address field has keyboard focus.
    pub fn browser_address_focused(&self) -> bool {
        self.composer.fields.kb_focus.as_deref() == Some("browser.address")
    }

    /// Whether the live page currently owns keyboard input.
    pub fn browser_page_focused(&self) -> bool {
        self.preview.browser_ui.open && self.preview.browser_ui.page_focused
    }

    /// Escape closes an open find bar even when its field has focus.
    pub(crate) fn browser_wants_raw_escape(&self) -> bool {
        self.browser_page_focused()
            || (self.preview.browser_ui.open && self.preview.browser_ui.find_open)
    }

    /// Track runtime focus moves into/out of the page viewport.
    pub(crate) fn browser_focus_changed(&mut self, key: Option<&str>) {
        self.tb_focus_changed(key);
        if !self.preview.browser_ui.open {
            self.preview.browser_ui.page_focused = false;
            return;
        }
        self.preview.browser_ui.page_focused = key == Some("browser.viewport");
    }

    /// Poll the live bridge once per frame: apply new snapshots and resize the
    /// page with the pane. Returns true when the panel state changed.
    pub(crate) fn browser_poll(&mut self) -> bool {
        let Some(live) = self.preview.browser_ui.live.clone() else {
            return false;
        };
        let mut changed = false;
        if self.preview.browser_ui.open {
            let layout = self.browser_layout();
            let target = (layout.viewport_w, layout.viewport_h);
            let previous = self.preview.browser_ui.live_viewport;
            if (target.0 - previous.0).abs() >= 0.5 || (target.1 - previous.1).abs() >= 0.5 {
                live.send(LiveCommand::Resize {
                    width: target.0,
                    height: target.1,
                });
                self.preview.browser_ui.live_viewport = target;
            }
        }
        if let Some(seq) = live.shared().frame_seq()
            && seq != self.preview.browser_ui.visible_frame_seq
        {
            self.preview.browser_ui.visible_frame_seq = seq;
            changed = true;
        }
        if live.shared().revision() != self.preview.browser_ui.live_revision {
            let snapshot = live.shared().snapshot();
            if apply_live_snapshot(self, snapshot) {
                changed = true;
            }
        }
        changed |= self.browser_follow_popup();
        changed |= self.browser_follow_new_tab();
        changed |= self.browser_sync_zoom();
        changed |= self.browser_memory_saver_tick();
        changed
    }

    /// A page opened a window: ask for the tab list until the new tab shows, then switch to it
    /// when the page opened it from a user gesture. Gives up after three seconds.
    fn browser_follow_popup(&mut self) -> bool {
        let Some(wait) = self.preview.browser_ui.popup_wait.clone() else {
            return false;
        };
        let new_tab = self
            .preview
            .browser_ui
            .tabs
            .iter()
            .find(|tab| !wait.known.contains(&tab.id))
            .map(|tab| tab.id.clone());
        if let Some(id) = new_tab {
            self.preview.browser_ui.popup_wait = None;
            let host = wait.url.split("://").nth(1).unwrap_or(&wait.url);
            let host = host
                .split(['/', '?', '#'])
                .next()
                .unwrap_or(host)
                .to_owned();
            self.preview.browser_ui.notice = Some(crate::i18n::tr_args(
                if wait.follow {
                    "terminal_browser.popup.opened"
                } else {
                    "terminal_browser.popup.background"
                },
                &[("host", crate::i18n::Arg::Str(&host))],
            ));
            if wait.follow {
                self.browser_select_tab(&id);
            }
            return true;
        }
        if wait.started.elapsed() > std::time::Duration::from_secs(3) {
            self.preview.browser_ui.popup_wait = None;
            return true;
        }
        self.browser_send(LiveCommand::RefreshTabs);
        false
    }

    /// Tick slot predicate: keep frames scheduled while the live panel is
    /// open and attached (a retrying bridge falls back to the idle poll).
    pub(crate) fn browser_live_pending(&self) -> bool {
        self.preview.browser_ui.open
            && self
                .preview
                .browser_ui
                .live
                .as_ref()
                .is_some_and(|live| live.shared().status_connected())
    }

    pub(crate) fn browser_send(&self, command: LiveCommand) -> bool {
        self.preview
            .browser_ui
            .live
            .as_ref()
            .is_some_and(|live| live.send(command))
    }

    /// Replace the live bridge for a newly selected page target.
    pub(super) fn browser_restart_live(&mut self, target_id: String) {
        if let Some(live) = self.preview.browser_ui.live.take() {
            drop(live);
        }
        self.preview.browser_ui.active_tab = Some(target_id);
        self.preview.browser_ui.live_revision = 0;
        self.preview.browser_ui.live_notice = None;
        self.preview.browser_ui.live_viewport = (0.0, 0.0);
        self.browser_ensure_live();
    }

    /// Dismiss the download banner and stored notices.
    /// Show a finished download in the file manager: where the browser said it saved it, else
    /// under its name in the Downloads folder.
    pub fn browser_reveal_download(&mut self, guid: &str) {
        let Some(download) = self
            .preview
            .browser_ui
            .downloads
            .iter()
            .find(|download| download.guid == guid)
        else {
            return;
        };
        let found = download
            .path
            .clone()
            .or_else(|| {
                crate::util::home_dir().map(|home| home.join("Downloads").join(&download.filename))
            })
            .filter(|path| path.is_file());
        self.status = match found {
            Some(path) if crate::menus::file_ops::reveal_in_file_manager(&path) => {
                StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.revealed_rel",
                    &[(
                        "rel",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&path.display())),
                    )],
                ))
            }
            Some(_) => {
                StatusMessage::error(crate::i18n::tr("state.msg.could_not_open_the_file_manager"))
            }
            None => StatusMessage::info(crate::i18n::tr("fixup.browser.download_gone")),
        };
    }

    pub fn browser_dismiss_downloads(&mut self) {
        self.preview.browser_ui.downloads.clear();
        if self
            .preview
            .browser_ui
            .notice
            .as_deref()
            .is_some_and(|notice| notice.starts_with("Download"))
        {
            self.preview.browser_ui.notice = None;
        }
        self.browser_send(LiveCommand::DismissDownloads);
    }

    /// Address bar input changed.
    pub fn browser_set_address(&mut self, text: &str) {
        self.preview.browser_ui.address = text.to_owned();
    }

    /// Address bar submitted.
    pub fn browser_submit_address(&mut self, text: &str) {
        match normalize_address(text) {
            Ok(url) => {
                self.preview.browser_ui.address = url.clone();
                self.browser_navigate_to(&url);
            }
            Err(_) if self.browser_search_url(text).is_some() => {
                if let Some(url) = self.browser_search_url(text) {
                    self.browser_navigate_to(&url);
                }
            }
            Err(err) => {
                self.preview.browser_ui.notice = Some(crate::error_text::localize(&err));
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.browser_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
        }
    }

    pub(super) fn browser_run(
        &mut self,
        op: BrowserOp,
        announce: bool,
        fallback_url: Option<String>,
    ) {
        // Unit tests that only exercise UI state must not start a real browser.
        #[cfg(test)]
        if SUPPRESS_BROWSER_OPS.with(std::cell::Cell::get) {
            return;
        }
        let previous_port = self
            .preview
            .browser_profile
            .as_ref()
            .map(|profile| profile.port);
        let target_id = self.preview.browser_ui.active_tab.clone();
        let cwd = self.ws.cwd.clone();
        let data_dir = self.host.data_dir.clone();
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
        if self.preview.browser_ui.open {
            self.browser_ensure_live();
        }
        if self.preview.browser_ui.live.is_some() {
            let sent = self.browser_send(LiveCommand::RefreshTabs);
            if sent {
                self.preview.browser_ui.notice =
                    Some(crate::i18n::tr("state.msg.refreshing_live_page"));
            }
            return;
        }
        self.browser_run(BrowserOp::Refresh, false, None);
    }

    pub fn browser_refresh_announced(&mut self) {
        if self.preview.browser_ui.open {
            self.browser_ensure_live();
        }
        if self.preview.browser_ui.live.is_some() {
            self.browser_refresh();
            let ui = &self.preview.browser_ui;
            let mut lines = vec![super::status_text(&ui.status)];
            let page = &ui.page;
            if !page.url.is_empty() || !page.title.is_empty() {
                lines.push(crate::i18n::tr_with(
                    "korean.msg.page_tab_s_back_forward",
                    &[
                        (
                            "a1",
                            &(if page.title.is_empty() {
                                "(untitled)"
                            } else {
                                &page.title
                            }),
                        ),
                        (
                            "a2",
                            &(if page.url.is_empty() {
                                String::new()
                            } else {
                                format!(" · {}", page.url)
                            }),
                        ),
                        ("a3", &ui.tabs.len()),
                        ("a4", &page.can_back),
                        ("a5", &page.can_forward),
                        ("a6", &(if page.loading { "loading" } else { "idle" })),
                    ],
                ));
            }
            if let Some(notice) = &ui.notice {
                lines.push(notice.clone());
            }
            self.push_system(lines.join("\n"));
            return;
        }
        self.browser_run(BrowserOp::Refresh, true, None);
    }

    /// Open a web link clicked in a terminal or chat as the Browser setting "link routing"
    /// says: `0` loads it in the Lumen browser, anything else goes through `system_opener`.
    pub(crate) fn open_web_link(
        &mut self,
        url: &str,
        system_opener: fn(&str) -> bool,
        shift_held: bool,
    ) -> bool {
        let prefs = self.pane_prefs();
        // With "Hold Shift to open in the other browser" on, Cmd+Shift+click flips the routing.
        let flip = shift_held && prefs.browser_modifier_shift;
        match (prefs.browser_link_routing, flip) {
            // "Ask each time": the dialog answers, then `browser_link_ask_choose` opens it.
            (2, false) => {
                self.browser_ask_link(url, system_opener);
                true
            }
            (0, false) | (1, true) | (2, true) => self.open_web_link_as(url, system_opener, true),
            _ => self.open_web_link_as(url, system_opener, false),
        }
    }

    /// Open `url` in Lumen (placed as the link settings say) or with `system_opener`, after the
    /// localhost label and remote-host routing settings.
    pub(super) fn open_web_link_as(
        &mut self,
        url: &str,
        system_opener: fn(&str) -> bool,
        in_lumen: bool,
    ) -> bool {
        let url = if self.pane_prefs().browser_localhost_labels {
            label_localhost(url, &self.ws.cwd)
        } else {
            url.to_owned()
        };
        let url = self.remote_link_url(&url);
        if in_lumen {
            self.browser_open_link(&url);
            return true;
        }
        system_opener(&url)
    }

    pub fn browser_navigate_to(&mut self, url: &str) {
        match normalize_address(url) {
            Ok(url) => {
                self.note_feature("browser");
                self.preview.browser_ui.address = url.clone();
                self.browser_reveal_tab();
                self.preview.browser_ui.new_tab = false;
                self.preview.browser_ui.overlay = super::model::BrowserOverlay::None;
                self.preview.browser_ui.notice = Some(crate::i18n::tr_args(
                    "state.msg.loading_url",
                    &[(
                        "url",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&url)),
                    )],
                ));
                self.preview.browser_ui.page.loading = true;
                self.preview.browser_ui.load_progress = 0.05;
                self.browser_ensure_live();
                if self.browser_send(LiveCommand::Navigate(url.clone())) {
                    return;
                }
                self.browser_run(BrowserOp::Navigate(url.clone()), false, Some(url));
            }
            Err(err) => {
                self.preview.browser_ui.notice = Some(crate::error_text::localize(&err));
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.usage_browser_open_http_s_url_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
        }
    }

    pub fn browser_back(&mut self) {
        if self.preview.browser_ui.page.can_back {
            self.preview.browser_ui.page.loading = true;
            self.preview.browser_ui.load_progress = 0.05;
        }
        if self.browser_send(LiveCommand::Back) {
            return;
        }
        self.browser_run(BrowserOp::Back, false, None);
    }

    pub fn browser_forward(&mut self) {
        if self.preview.browser_ui.page.can_forward {
            self.preview.browser_ui.page.loading = true;
            self.preview.browser_ui.load_progress = 0.05;
        }
        if self.browser_send(LiveCommand::Forward) {
            return;
        }
        self.browser_run(BrowserOp::Forward, false, None);
    }

    pub fn browser_reload(&mut self) {
        self.preview.browser_ui.page.loading = true;
        self.preview.browser_ui.load_progress = 0.05;
        if self.browser_send(LiveCommand::Reload { ignore_cache: true }) {
            self.preview.browser_ui.notice = Some(crate::i18n::tr("state.msg.reloading"));
            return;
        }
        self.browser_run(BrowserOp::Reload(true), false, None);
    }

    pub fn browser_stop(&mut self) {
        if self.browser_send(LiveCommand::Stop) {
            self.preview.browser_ui.page.loading = false;
            self.preview.browser_ui.notice = Some(crate::i18n::tr("state.msg.stopped_loading"));
            return;
        }
        self.browser_run(BrowserOp::Stop, false, None);
    }

    /// The address-bar reload/stop button.
    pub fn browser_toggle_load(&mut self) {
        if self.preview.browser_ui.page.loading {
            self.browser_stop();
        } else {
            self.browser_reload_soft();
        }
    }

    pub fn browser_select_tab(&mut self, id: &str) {
        if id.starts_with(super::routing::FROZEN_PREFIX) {
            self.browser_thaw_tab(id);
            return;
        }
        if !self
            .preview
            .browser_ui
            .tabs
            .iter()
            .any(|target| target.id == id)
        {
            self.preview.browser_ui.notice =
                Some(crate::i18n::tr("state.msg.page_is_no_longer_open"));
            return;
        }
        self.preview.browser_ui.active_tab = Some(id.to_owned());
        self.preview.browser_ui.new_tab = false;
        self.preview.browser_ui.page_focused = false;
        if self.preview.browser_ui.open
            && (self.preview.browser_ui.live.is_some()
                || self.preview.browser_ui.status.is_connected())
        {
            self.browser_restart_live(id.to_owned());
            return;
        }
        self.browser_run(BrowserOp::Refresh, false, None);
    }

    pub fn browser_tabs_refresh(&mut self) {
        self.browser_refresh_announced();
    }

    /// Find bar typing.
    pub fn browser_find_input(&mut self, text: &str) {
        self.preview.browser_ui.find_query = text.to_owned();
    }

    /// Find bar submitted or the Find button pressed.
    pub fn browser_find_submit(&mut self, text: &str) {
        self.preview.browser_ui.find_query = text.to_owned();
        self.browser_find_open();
        self.browser_find_search(FindDirection::Initial);
    }

    /// Arm the element picker: the next press on the page grabs or annotates that element.
    pub fn browser_start_pick(&mut self, mode: super::PickMode) {
        if !self.preview.browser_ui.open {
            self.browser_show_panel();
        }
        self.preview.browser_ui.pick = Some(mode);
        self.preview.browser_ui.notice = Some(crate::i18n::tr(
            "state.msg.click_an_element_on_the_page_esc_cancels",
        ));
    }

    /// Disarm the element picker. True when it was armed.
    pub(crate) fn browser_cancel_pick(&mut self) -> bool {
        let armed = self.preview.browser_ui.pick.take().is_some();
        if armed {
            self.preview.browser_ui.notice = None;
        }
        armed
    }

    /// The press the armed picker took: find the element under it on a worker.
    fn browser_pick_at(&mut self, mode: super::PickMode, x: f32, y: f32) {
        self.preview.browser_ui.notice = None;
        let (cwd, data_dir) = (self.ws.cwd.clone(), self.host.data_dir.clone());
        let target_id = self.preview.browser_ui.active_tab.clone();
        match mode {
            super::PickMode::Grab => self.spawn_task(
                "browser grab",
                move || super::ops::grab_element(&cwd, &data_dir, target_id.as_deref(), x, y),
                |s, result| match result {
                    Ok((profile, text)) => {
                        let attached = s.attach_browser_profile(profile);
                        s.copy_text(&text, &crate::i18n::tr("state.msg.page_element"));
                        s.note_detached(attached);
                    }
                    Err(status) => s.status = StatusMessage::info(status),
                },
            ),
            super::PickMode::Annotate => self.spawn_task(
                "browser annotate",
                move || {
                    let target = target_id.as_deref();
                    let (_, selector) =
                        super::ops::pick_selector_at(&cwd, &data_dir, target, x, y)?;
                    super::ops::capture_design(&cwd, &data_dir, target, &selector)
                },
                |s, result| match result {
                    Ok((profile, pick)) => {
                        let attached = s.attach_browser_profile(profile);
                        s.browser_design_show(pick);
                        s.note_detached(attached);
                    }
                    Err(status) => s.status = StatusMessage::info(status),
                },
            ),
        }
    }

    pub fn browser_find_open(&mut self) {
        self.preview.browser_ui.find_open = true;
    }

    pub(super) fn browser_find_search(&mut self, direction: FindDirection) {
        let query = self.preview.browser_ui.find_query.clone();
        if query.is_empty() {
            self.preview.browser_ui.notice =
                Some(crate::i18n::tr("state.msg.type_something_to_find"));
            return;
        }
        let case_sensitive = self.preview.browser_ui.find_case_sensitive;
        if self.browser_send(LiveCommand::Find {
            query: query.clone(),
            direction,
            case_sensitive,
        }) {
            self.preview.browser_ui.notice = Some(crate::i18n::tr_args(
                "state.msg.find_query",
                &[(
                    "query",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&query)),
                )],
            ));
            return;
        }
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

    pub fn browser_find_close(&mut self) {
        self.preview.browser_ui.find_open = false;
        self.preview.browser_ui.find_result = FindResult {
            matches: 0,
            index: None,
        };
        if self.preview.browser_ui.live.is_some() {
            self.browser_send(LiveCommand::ClearFind);
        } else if self.preview.browser_profile.is_some() {
            self.browser_run(BrowserOp::ClearFind, false, None);
        }
    }

    /// Show or hide device presets and the console/network log.
    pub fn browser_toggle_devtools(&mut self) {
        self.edit_pane_prefs(|prefs| prefs.browser_devtools = !prefs.browser_devtools);
    }

    /// Fold or unfold the open-pages list.
    pub fn browser_toggle_pages(&mut self) {
        self.edit_pane_prefs(|prefs| prefs.browser_pages_hidden = !prefs.browser_pages_hidden);
    }

    /// Ask before deleting cookies, storage or cache.
    pub fn browser_ask_clear(&mut self, kind: BrowserClearKind) {
        self.preview.browser_ui.menu_open = false;
        self.preview.browser_ui.clear_confirm = Some(kind);
    }

    pub fn browser_cancel_clear(&mut self) {
        self.preview.browser_ui.clear_confirm = None;
    }

    pub fn browser_confirm_clear(&mut self) {
        if let Some(kind) = self.preview.browser_ui.clear_confirm.take() {
            self.browser_clear_data(kind);
        }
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
        self.preview.browser_ui.notice = Some(crate::i18n::tr(
            "state.msg.cleared_console_and_network_logs",
        ));
    }

    pub fn browser_emulate(&mut self, preset: Option<&str>) {
        if self.browser_send(LiveCommand::Emulate(preset.map(str::to_owned))) {
            self.preview.browser_ui.notice = Some(match preset {
                None | Some("") | Some("off") | Some("none") => {
                    crate::i18n::tr("state.msg.device_emulation_cleared")
                }
                Some(id) => match lumen_integrations::browser::find_device_preset(id) {
                    Some(found) => crate::i18n::tr_args(
                        "state.msg.emulating_name",
                        &[(
                            "name",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&(found.name))),
                        )],
                    ),
                    None => crate::i18n::tr_args(
                        "state.msg.unknown_device_preset_id_2",
                        &[("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id)))],
                    ),
                },
            });
            return;
        }
        self.browser_run(BrowserOp::Emulate(preset.map(str::to_owned)), false, None);
    }

    pub fn browser_clear_data(&mut self, kind: BrowserClearKind) {
        if self.browser_send(LiveCommand::ClearData(kind.into())) {
            self.preview.browser_ui.notice = Some(crate::i18n::tr_args(
                "state.msg.cleared_what",
                &[(
                    "what",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                        &(lumen_integrations::browser::clear_data_summary(kind.into())),
                    )),
                )],
            ));
            return;
        }
        self.browser_run(BrowserOp::ClearData(kind), false, None);
    }

    pub fn browser_screenshot_to(&mut self, path: Option<PathBuf>, clipboard: bool) {
        self.browser_run(BrowserOp::Screenshot { path, clipboard }, false, None);
    }

    /// Save a screenshot under the workspace directory (default path).
    pub fn browser_screenshot(&mut self) {
        let path = self.ws.cwd.join(DEFAULT_SCREENSHOT_FILE);
        self.browser_screenshot_to(Some(path), false);
    }

    /// Capture a screenshot and put it on the clipboard.
    pub fn browser_screenshot_clipboard(&mut self) {
        self.browser_screenshot_to(None, true);
    }
    /// Route a key to the live page while the viewport owns keyboard focus.
    /// App-global shortcuts (palette, quick open, settings, tab commands) still
    /// fall through to the app.
    pub(crate) fn browser_key(&mut self, key: &KeyInput) -> bool {
        if self.preview.browser_ui.open && self.preview.browser_ui.prompt.is_some() {
            return self.browser_prompt_key(key);
        }
        if matches!(key, KeyInput::Escape) && self.browser_cancel_pick() {
            return true;
        }
        if let KeyInput::Escape = key
            && self.preview.browser_ui.open
            && self.preview.browser_ui.find_open
        {
            self.browser_find_close();
            return true;
        }
        if !self.browser_page_focused() {
            return false;
        }
        if matches!(key, KeyInput::Escape) && !self.preview.browser_ui.preedit.is_empty() {
            self.preview.browser_ui.preedit.clear();
            self.browser_send(LiveCommand::ImeComposition(String::new()));
            return true;
        }
        let command = match key_to_live(key) {
            Some(command) => command,
            None => return false,
        };
        match key {
            KeyInput::Preedit(text) => self.preview.browser_ui.preedit.clone_from(text),
            KeyInput::Text(_) => self.preview.browser_ui.preedit.clear(),
            KeyInput::Escape => self.preview.browser_ui.preedit.clear(),
            _ => {}
        }
        self.browser_send(command);
        true
    }

    /// Route a modifier chord to the live page while the viewport owns focus.
    pub(crate) fn browser_chord(&mut self, chord: Chord) -> bool {
        if !self.browser_page_focused() {
            return false;
        }
        self.browser_send(chord_to_live(chord));
        true
    }

    /// Forward pointer movement over the page. `None` when the pointer is
    /// elsewhere, `Some(changed)` when the page consumed the move (the live
    /// cursor update itself rebuilds via poll).
    pub(crate) fn browser_pointer_move(&mut self, x: f32, y: f32) -> Option<bool> {
        // A drag that started elsewhere (a tab, a pane seam) keeps its moves over the page.
        let dragging =
            !matches!(self.layout.drag, Drag::None) && !self.preview.browser_ui.mouse_down;
        if !self.preview.browser_ui.open || (dragging && self.preview.browser_ui.tab_drag.is_none())
        {
            return None;
        }
        if self.preview.browser_ui.prompt.is_some() {
            return None;
        }
        if self.preview.browser_ui.tab_drag.is_some() {
            let target = self.browser_tab_drop_index(y);
            let changed = self
                .preview
                .browser_ui
                .tab_drag
                .as_mut()
                .is_some_and(|drag| {
                    let before = drag.2;
                    drag.2 = target;
                    before != target
                });
            self.frame.pointer = (x, y);
            return Some(changed);
        }
        let layout = self.browser_layout();
        let inside = layout.contains_page(x, y);
        if !inside && !self.preview.browser_ui.mouse_down {
            return None;
        }
        let (px, py) = match layout.page_point(x, y) {
            Some(point) => point,
            None => layout.clamped_page_point(x, y),
        };
        self.browser_send(LiveCommand::MouseMove { x: px, y: py });
        self.frame.pointer = (x, y);
        Some(false)
    }

    /// Forward a primary press inside the page viewport; consume it so the
    /// workspace behind the overlay never sees the click.
    pub(crate) fn browser_pointer_down(&mut self, down: &lumen_input::PointerDown) -> bool {
        if !self.preview.browser_ui.open {
            return false;
        }
        if down
            .key
            .as_deref()
            .is_some_and(|key| key.starts_with("browser.error."))
        {
            // The load-failure page has its own buttons; they are not page content.
            return false;
        }
        if self.preview.browser_ui.prompt.is_some() {
            // The page is parked behind the prompt: only the prompt card takes presses.
            let on_card = down
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("browser.prompt."));
            return !on_card && self.browser_layout().page_point(down.x, down.y).is_some();
        }
        if let Some(index) = down
            .key
            .as_deref()
            .and_then(|key| key.strip_prefix("browser.tab."))
            .and_then(|rest| rest.parse::<usize>().ok())
            && let Some(target) = self.preview.browser_ui.tabs.get(index)
        {
            let id = target.id.clone();
            self.preview.browser_ui.tab_drag = Some((id, index, index));
            self.frame.pointer = (down.x, down.y);
            return false;
        }
        let layout = self.browser_layout();
        let Some((px, py)) = layout.page_point(down.x, down.y) else {
            return false;
        };
        self.frame.pointer = (down.x, down.y);
        if self.dock().is_split()
            && let Some(group) = self.group_showing(&lumen_core::tabs::TabKind::Browser)
        {
            self.focus_pane(group);
        }
        if let Some(mode) = self.preview.browser_ui.pick.take() {
            self.browser_pick_at(mode, px as f32, py as f32);
            return true;
        }
        self.preview.browser_ui.page_focused = true;
        self.preview.browser_ui.mouse_down = true;
        let modifiers = modifier_bits(down.mods.shift, down.mods.alt, down.mods.cmd);
        self.browser_send(LiveCommand::MouseMove { x: px, y: py });
        self.browser_send(LiveCommand::MouseButton {
            x: px,
            y: py,
            button: LiveButton::Left,
            down: true,
            click_count: u32::from(down.clicks.clamp(1, 3)),
            modifiers,
        });
        true
    }

    /// Forward the primary release (clamped to the page) and clear the drag.
    pub(crate) fn browser_pointer_up(&mut self, x: f32, y: f32) -> bool {
        let dragging =
            !matches!(self.layout.drag, Drag::None) && !self.preview.browser_ui.mouse_down;
        if !self.preview.browser_ui.open || (dragging && self.preview.browser_ui.tab_drag.is_none())
        {
            return false;
        }
        if let Some((id, from, _)) = self.preview.browser_ui.tab_drag.take() {
            let to = self.browser_tab_drop_index(y);
            if to != from
                && let Some(index) = self
                    .preview
                    .browser_ui
                    .tabs
                    .iter()
                    .position(|target| target.id == id)
            {
                self.browser_reorder_tab(index, to.min(self.preview.browser_ui.tabs.len() - 1));
            }
            return false;
        }
        let layout = self.browser_layout();
        let inside = layout.contains_page(x, y);
        if !self.preview.browser_ui.mouse_down {
            return inside;
        }
        let (px, py) = layout.clamped_page_point(x, y);
        self.browser_send(LiveCommand::MouseButton {
            x: px,
            y: py,
            button: LiveButton::Left,
            down: false,
            click_count: 1,
            modifiers: 0,
        });
        self.preview.browser_ui.mouse_down = false;
        true
    }

    /// Tab row under a window y coordinate (the visible tail of the tab list).
    fn browser_tab_drop_index(&self, y: f32) -> usize {
        const TAB_HEADER_H: f32 = 32.0;
        const TAB_ROW_H: f32 = 44.0;
        let layout = self.browser_layout();
        let count = self.preview.browser_ui.tabs.len();
        if count == 0 {
            return 0;
        }
        let max_rows = (((layout.body_h - TAB_HEADER_H - 8.0) / TAB_ROW_H).floor() as usize).max(1);
        let start = count.saturating_sub(max_rows);
        let top = layout.viewport_y + TAB_HEADER_H;
        let row = ((y - top).max(0.0) / TAB_ROW_H).floor() as usize;
        (start + row).min(count - 1)
    }

    /// Forward a secondary click inside the page viewport.
    pub(crate) fn browser_context(&mut self, x: f32, y: f32) -> bool {
        if self.preview.browser_ui.open && self.browser_reload_context() {
            return true;
        }
        if !self.preview.browser_ui.open || self.preview.browser_ui.prompt.is_some() {
            return false;
        }
        let layout = self.browser_layout();
        let Some((px, py)) = layout.page_point(x, y) else {
            return false;
        };
        self.preview.browser_ui.page_focused = true;
        if self.browser_send(LiveCommand::Probe { x: px, y: py }) {
            self.preview.browser_ui.probe_wait = Some((x, y));
        } else {
            self.browser_open_page_menu(x, y, lumen_integrations::browser::PageProbe::default());
        }
        true
    }

    /// Forward a wheel gesture over the page viewport.
    pub(crate) fn browser_wheel(&mut self, x: f32, y: f32, delta: f32) -> bool {
        if !self.preview.browser_ui.open
            || !delta.is_finite()
            || self.preview.browser_ui.prompt.is_some()
        {
            return false;
        }
        let layout = self.browser_layout();
        let Some((px, py)) = layout.page_point(x, y) else {
            return false;
        };
        self.browser_send(LiveCommand::MouseWheel {
            x: px,
            y: py,
            delta_x: 0.0,
            delta_y: f64::from(delta),
            modifiers: 0,
        });
        true
    }

    /// Deterministic browser panel scene with a live-looking page, logs and
    /// notices (no browser process is launched).
    pub(crate) fn scene_browser_live(&mut self) {
        use lumen_integrations::browser::{
            BrowserStatus, ConsoleEntry, DownloadNotice, DownloadState, NetworkEntry, PageTarget,
        };
        self.preview.browser_ui.open = true;
        self.layout
            .bench
            .show_in_primary_after(lumen_core::tabs::TabKind::Browser, None);
        self.preview.browser_ui.find_open = false;
        self.preview.browser_ui.console.clear();
        self.preview.browser_ui.network.clear();
        self.preview.browser_ui.downloads.clear();
        self.preview.browser_ui.notice = None;
        self.preview.browser_ui.device = None;
        self.preview.browser_ui.screenshot_png = None;
        let tabs = vec![
            PageTarget {
                id: "T1".into(),
                url: "https://docs.lumen.test/guide/browser".into(),
                title: "Browser guide · Lumen Docs".into(),
                ws_url: "ws://127.0.0.1:9222/devtools/page/T1".into(),
            },
            PageTarget {
                id: "T2".into(),
                url: "http://localhost:3000/".into(),
                title: "Local app".into(),
                ws_url: "ws://127.0.0.1:9222/devtools/page/T2".into(),
            },
        ];
        self.preview.browser_ui.active_tab = Some("T1".into());
        let snapshot = lumen_integrations::browser::LiveSnapshot {
            revision: 1,
            status: BrowserStatus::Connected { port: 9222 },
            url: "https://docs.lumen.test/guide/browser".into(),
            title: "Browser guide · Lumen Docs".into(),
            loading: true,
            progress: 0.62,
            can_back: true,
            can_forward: false,
            console: vec![ConsoleEntry {
                kind: "console".into(),
                level: "log".into(),
                text: "live frame received".into(),
                url: "https://docs.lumen.test/app.js".into(),
                line: Some(12),
            }],
            network: vec![NetworkEntry {
                request_id: "r1".into(),
                method: "GET".into(),
                url: "https://docs.lumen.test/guide/browser".into(),
                status: Some(200),
                mime: "text/html".into(),
                resource_type: "Document".into(),
                failed: None,
            }],
            downloads: vec![DownloadNotice {
                guid: "d1".into(),
                filename: "browser-guide.pdf".into(),
                state: DownloadState::InProgress,
                received_bytes: 42,
                total_bytes: Some(100),
                path: None,
            }],
            cursor: lumen_integrations::browser::PageCursor::Text,
            preedit: "ㅎ".into(),
            tabs,
            active_tab: Some("T1".into()),
            ..lumen_integrations::browser::LiveSnapshot::default()
        };
        self.preview.browser_ui.live_revision = 0;
        self.preview.browser_ui.live_notice = None;
        apply_live_snapshot(self, snapshot);
        self.preview.browser_ui.address = "https://docs.lumen.test/guide/browser".into();
        self.preview.browser_ui.notice = Some(super::text::notice_text(
            "Loading https://docs.lumen.test/guide/browser",
        ));
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.browser"));
    }

    /// Browser panel with the History drawer open over the page.
    pub(crate) fn scene_browser_history(&mut self) {
        use lumen_integrations::browser::{BrowserHistoryEntry, DownloadState};
        self.scene_browser_live();
        self.preview.browser_ui.preedit.clear();
        self.preview.browser_ui.notice = None;
        self.preview.browser_ui.downloads[0].state = DownloadState::Completed;
        self.preview.browser_ui.downloads[0].received_bytes = 100;
        self.preview.browser_ui.bookmarks = vec![
            super::model::BrowserBookmark {
                url: "https://docs.lumen.test/guide/browser".into(),
                title: "Browser guide · Lumen Docs".into(),
            },
            super::model::BrowserBookmark {
                url: "https://lumen.test/reference".into(),
                title: "Reference".into(),
            },
        ];
        self.preview.browser_ui.history = vec![
            BrowserHistoryEntry {
                url: "https://docs.lumen.test/guide/browser".into(),
                title: "Browser guide · Lumen Docs".into(),
                visited_unix: 1_760_000_000,
            },
            BrowserHistoryEntry {
                url: "http://localhost:3000/".into(),
                title: "Local app".into(),
                visited_unix: 1_759_999_000,
            },
            BrowserHistoryEntry {
                url: "https://lumen.test/reference".into(),
                title: "Reference".into(),
                visited_unix: 1_759_998_000,
            },
        ];
        self.preview.browser_ui.history_query.clear();
        self.preview.browser_ui.overlay = super::model::BrowserOverlay::History;
    }

    /// Browser panel showing the local New Tab page with saved and recent pages.
    pub(crate) fn scene_browser_new_tab(&mut self) {
        use lumen_integrations::browser::BrowserHistoryEntry;
        self.scene_browser_live();
        self.preview.browser_ui.preedit.clear();
        self.preview.browser_ui.notice = None;
        self.preview.browser_ui.bookmarks = vec![
            super::model::BrowserBookmark {
                url: "https://docs.lumen.test/guide/browser".into(),
                title: "Browser guide · Lumen Docs".into(),
            },
            super::model::BrowserBookmark {
                url: "https://lumen.test/reference".into(),
                title: "Reference".into(),
            },
            super::model::BrowserBookmark {
                url: "https://lumen.test/shortcuts".into(),
                title: "Shortcuts".into(),
            },
        ];
        self.preview.browser_ui.history = vec![BrowserHistoryEntry {
            url: "http://localhost:3000/".into(),
            title: "Local app".into(),
            visited_unix: 1_759_999_000,
        }];
        self.browser_new_tab();
    }
}
