//! Page tabs, popups, downloads and input forwarded to the page.

use super::*;

impl State {
    /// A page opened a window: ask for the tab list until the new tab shows, then switch to it
    /// when the page opened it from a user gesture. Gives up after three seconds.
    pub(super) fn browser_follow_popup(&mut self) -> bool {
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
            self.preview.browser_ui.notice = Some(lumen_i18n::tr_args(
                if wait.follow {
                    "terminal_browser.popup.opened"
                } else {
                    "terminal_browser.popup.background"
                },
                &[("host", lumen_i18n::Arg::Str(&host))],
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
                lumen_common::host::home_dir()
                    .map(|home| home.join("Downloads").join(&download.filename))
            })
            .filter(|path| path.is_file());
        self.status = match found {
            Some(path) if crate::menus::file_ops::reveal_in_file_manager(&path) => {
                StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.revealed_rel",
                    &[(
                        "rel",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path.display())),
                    )],
                ))
            }
            Some(_) => {
                StatusMessage::error(lumen_i18n::tr("state.msg.could_not_open_the_file_manager"))
            }
            None => StatusMessage::info(lumen_i18n::tr("fixup.browser.download_gone")),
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

    pub fn browser_select_tab(&mut self, id: &str) {
        if id.starts_with(crate::browser::routing::FROZEN_PREFIX) {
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
                Some(lumen_i18n::tr("state.msg.page_is_no_longer_open"));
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

    /// Fold or unfold the open-pages list.
    pub fn browser_toggle_pages(&mut self) {
        self.edit_pane_prefs(|prefs| prefs.browser_pages_hidden = !prefs.browser_pages_hidden);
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
    pub(super) fn browser_tab_drop_index(&self, y: f32) -> usize {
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
}
