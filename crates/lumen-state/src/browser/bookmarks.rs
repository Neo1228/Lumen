//! Browser library drawers: saved bookmarks, workspace history and the downloads list.

use std::fs;

use lumen_integrations::browser::history;

use super::model::{BrowserBookmark, BrowserOverlay};
use crate::State;
use crate::status::StatusMessage;

/// File in the data directory holding the saved bookmark list.
const BOOKMARKS_FILE: &str = "browser-bookmarks.json";
/// Most recent visits loaded into the history drawer.
const HISTORY_LIMIT: usize = 100;

impl State {
    /// Load saved bookmarks from disk. A missing file starts empty; a file that cannot be read is
    /// copied to `browser-bookmarks.json.corrupt` before the next save replaces it.
    pub fn browser_load_bookmarks(&mut self) {
        let path = self.host.data_dir.join(BOOKMARKS_FILE);
        let parsed = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<BrowserBookmark>>(&text).ok());
        if parsed.is_none() && path.exists() {
            lumen_core::fsutil::preserve_corrupt(&path);
        }
        self.preview.browser_ui.bookmarks = parsed.unwrap_or_default();
    }

    fn browser_save_bookmarks(&mut self) -> Result<(), String> {
        fs::create_dir_all(&self.host.data_dir).map_err(|err| err.to_string())?;
        let text = serde_json::to_string_pretty(&self.preview.browser_ui.bookmarks)
            .map_err(|err| err.to_string())?;
        lumen_core::fsutil::write_private(&self.host.data_dir.join(BOOKMARKS_FILE), text)
            .map_err(|err| err.to_string())
    }

    /// Save or remove a bookmark for the page in the address bar.
    pub fn browser_toggle_bookmark(&mut self) {
        let Some(url) = self.preview.browser_ui.current_url().map(str::to_owned) else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.browser"));
            return;
        };
        if let Some(index) = self
            .preview
            .browser_ui
            .bookmarks
            .iter()
            .position(|bookmark| bookmark.url == url)
        {
            self.preview.browser_ui.bookmarks.remove(index);
            let saved = self.browser_save_bookmarks();
            self.status = match saved {
                Ok(()) => StatusMessage::success(crate::i18n::tr("state.msg.bookmark_removed")),
                Err(err) => StatusMessage::error(err),
            };
            return;
        }
        let title = if self.preview.browser_ui.page.title.trim().is_empty() {
            url.clone()
        } else {
            self.preview.browser_ui.page.title.clone()
        };
        self.preview
            .browser_ui
            .bookmarks
            .push(BrowserBookmark { url, title });
        let saved = self.browser_save_bookmarks();
        self.status = match saved {
            Ok(()) => StatusMessage::success(crate::i18n::tr("state.msg.bookmark_saved")),
            Err(err) => StatusMessage::error(err),
        };
    }

    /// Remove the bookmark at `index` in the drawer.
    pub fn browser_bookmark_remove(&mut self, index: usize) {
        if index >= self.preview.browser_ui.bookmarks.len() {
            return;
        }
        self.preview.browser_ui.bookmarks.remove(index);
        let saved = self.browser_save_bookmarks();
        self.status = match saved {
            Ok(()) => StatusMessage::success(crate::i18n::tr("state.msg.bookmark_removed")),
            Err(err) => StatusMessage::error(err),
        };
    }

    /// Navigate to the bookmark at `index`.
    pub fn browser_bookmark_open(&mut self, index: usize) {
        let Some(url) = self
            .preview
            .browser_ui
            .bookmarks
            .get(index)
            .map(|bookmark| bookmark.url.clone())
        else {
            return;
        };
        self.preview.browser_ui.overlay = BrowserOverlay::None;
        self.browser_navigate_to(&url);
    }

    /// Show or hide the History drawer, reloading the saved visits when opening.
    pub fn browser_history_open(&mut self) {
        if self.preview.browser_ui.overlay == BrowserOverlay::History {
            self.preview.browser_ui.overlay = BrowserOverlay::None;
            return;
        }
        self.preview.browser_ui.overlay = BrowserOverlay::History;
        self.preview.browser_ui.history_query.clear();
        self.browser_history_reload();
    }

    /// Reload the workspace history into the drawer state.
    pub fn browser_history_reload(&mut self) {
        match history(&self.ws.cwd, &self.host.data_dir, HISTORY_LIMIT) {
            Ok(entries) => self.preview.browser_ui.history = entries,
            Err(err) => {
                self.preview.browser_ui.history.clear();
                self.status = StatusMessage::error(err.to_string());
            }
        }
    }

    /// Filter text typed into the History drawer.
    pub fn browser_history_set_query(&mut self, text: &str) {
        self.preview.browser_ui.history_query = text.to_owned();
    }

    /// Show or hide the Bookmarks drawer.
    pub fn browser_bookmarks_open(&mut self) {
        if self.preview.browser_ui.overlay == BrowserOverlay::Bookmarks {
            self.preview.browser_ui.overlay = BrowserOverlay::None;
            return;
        }
        self.preview.browser_ui.overlay = BrowserOverlay::Bookmarks;
        self.browser_load_bookmarks();
    }

    /// Show or hide the Downloads drawer.
    pub fn browser_downloads_open(&mut self) {
        self.preview.browser_ui.overlay =
            if self.preview.browser_ui.overlay == BrowserOverlay::Downloads {
                BrowserOverlay::None
            } else {
                BrowserOverlay::Downloads
            };
    }

    /// Close whichever library drawer is open.
    pub fn browser_close_overlay(&mut self) {
        self.preview.browser_ui.overlay = BrowserOverlay::None;
    }

    /// Escape in the browser panel closes the innermost layer: the menu, then a library
    /// drawer, then the panel.
    pub fn browser_escape(&mut self) {
        if self.preview.browser_ui.clear_confirm.is_some() {
            self.browser_cancel_clear();
        } else if self.preview.browser_ui.design.is_some() {
            self.browser_design_cancel();
        } else if self.browser_cancel_pick() {
        } else if self.preview.browser_ui.menu_open {
            self.browser_close_menu();
        } else if self.preview.browser_ui.overlay != BrowserOverlay::None {
            self.browser_close_overlay();
        } else {
            self.browser_close_panel();
        }
    }

    /// Open or close the toolbar overflow menu.
    pub fn browser_toggle_menu(&mut self) {
        self.preview.browser_ui.menu_open = !self.preview.browser_ui.menu_open;
    }

    /// Close the toolbar overflow menu.
    pub fn browser_close_menu(&mut self) {
        self.preview.browser_ui.menu_open = false;
    }

    /// Step the page zoom by `delta` percent (clamped to 50..=300). The live page lays out at
    /// the new zoom and the site keeps its level; `0` resets the site to the default zoom
    /// setting.
    pub fn browser_zoom_step(&mut self, delta: i32) {
        let next = self.browser_zoom_apply_step(delta);
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.zoom_arg0",
            &[("arg0", crate::i18n::Arg::I64(i64::from(next)))],
        ));
        self.preview.browser_ui.menu_open = true;
    }

    /// Open the current page URL in the system default browser.
    pub fn browser_open_external(&mut self) {
        let Some(url) = self.preview.browser_ui.current_url().map(str::to_owned) else {
            return;
        };
        let opened = crate::os::open_in_browser(&url);
        self.preview.browser_ui.menu_open = false;
        self.status = StatusMessage::info(if opened {
            crate::i18n::tr("state.msg.browser_opened_external")
        } else {
            crate::i18n::tr("state.msg.browser_open_external_failed")
        });
    }

    /// Open Settings on the Browser pane.
    pub fn browser_open_settings(&mut self) {
        self.preview.browser_ui.menu_open = false;
        self.show_settings_pane(crate::SettingsPane::Browser);
    }

    /// Show the local New Tab page in the viewport.
    pub fn browser_new_tab(&mut self) {
        self.preview.browser_ui.menu_open = false;
        self.preview.browser_ui.new_tab = true;
        self.preview.browser_ui.overlay = BrowserOverlay::None;
        self.preview.browser_ui.address.clear();
        self.preview.browser_ui.page_focused = false;
        self.preview.browser_ui.notice = None;
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.browser_new_tab"));
    }

    /// Reorder the open page list, keeping the active page selected.
    pub fn browser_reorder_tab(&mut self, from: usize, to: usize) -> bool {
        let len = self.preview.browser_ui.tabs.len();
        if from >= len || to >= len || from == to {
            return false;
        }
        let target = self.preview.browser_ui.tabs.remove(from);
        self.preview.browser_ui.tabs.insert(to, target);
        self.preview.browser_ui.tab_drag = None;
        true
    }
}
