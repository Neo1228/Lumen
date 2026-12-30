//! Browser panel actions: panel state, navigation, find, logs, emulation,
//! screenshots and live input forwarding.

mod capture;
mod devtools;
mod navigate;
mod pages;
mod profile;

use lumen_integrations::browser::ops::{BrowserClearKind, BrowserOp};
use std::path::PathBuf;

use lumen_input::{Chord, KeyInput};
use lumen_integrations::browser::{
    BrowserLive, FindDirection, FindResult, LiveButton, LiveCommand,
};

use super::apply::{apply_browser_result, apply_live_snapshot};
use super::layout::{BrowserChrome, BrowserLayout};
use super::model::{BrowserLogTab, BrowserUi, DEFAULT_SCREENSHOT_FILE, normalize_address};
use crate::State;
use crate::drag::{Drag, TabDrag};
use crate::status::StatusMessage;
use lumen_integrations::browser::input::{chord_to_live, key_to_live, modifier_bits};
use lumen_integrations::browser::ops::run_browser_op;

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
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.browser"));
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
        self.frame.element_focus = key.map(str::to_owned);
        self.browser_suggest_focus(key);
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
}
