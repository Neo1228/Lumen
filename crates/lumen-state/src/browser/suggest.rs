//! Browser toolbar extras: the reload menu (right-click on reload) and address suggestions.

use lumen_integrations::browser::LiveCommand;

use crate::State;
use lumen_integrations::browser::ops::BrowserClearKind;

/// Most suggestions listed under the address field.
pub const MAX_SUGGESTIONS: usize = 6;

/// One row of the address dropdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressSuggestion {
    pub title: String,
    pub url: String,
    pub bookmark: bool,
}

#[derive(Debug, Default)]
pub(crate) struct BrowserExt {
    pub(crate) reload_menu: bool,
}

/// Bookmarks first, then history, matching `query` in title or address, without repeats.
#[must_use]
pub fn suggest(
    query: &str,
    current: &str,
    bookmarks: &[(String, String)],
    history: &[(String, String)],
) -> Vec<AddressSuggestion> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() || query.trim() == current.trim() {
        return Vec::new();
    }
    let mut out: Vec<AddressSuggestion> = Vec::new();
    let sources = bookmarks
        .iter()
        .map(|entry| (entry, true))
        .chain(history.iter().map(|entry| (entry, false)));
    for ((title, url), bookmark) in sources {
        if out.len() >= MAX_SUGGESTIONS {
            break;
        }
        let hit = url.to_lowercase().contains(&needle) || title.to_lowercase().contains(&needle);
        if hit && !out.iter().any(|entry| &entry.url == url) {
            out.push(AddressSuggestion {
                title: title.clone(),
                url: url.clone(),
                bookmark,
            });
        }
    }
    out
}

impl State {
    /// The reload menu is open.
    #[must_use]
    pub fn browser_reload_menu_open(&self) -> bool {
        self.parts.terminal_browser.browser.reload_menu
    }

    pub fn browser_reload_menu_close(&mut self) {
        self.parts.terminal_browser.browser.reload_menu = false;
    }

    /// Reload keeping the cache (the toolbar button).
    pub fn browser_reload_soft(&mut self) {
        self.browser_reload_menu_close();
        self.preview.browser_ui.page.loading = true;
        self.preview.browser_ui.load_progress = 0.05;
        if self.browser_send(LiveCommand::Reload {
            ignore_cache: false,
        }) {
            self.preview.browser_ui.notice = Some(lumen_i18n::tr("state.msg.reloading"));
        } else {
            self.browser_reload();
        }
    }

    /// Reload bypassing the cache.
    pub fn browser_reload_hard(&mut self) {
        self.browser_reload_menu_close();
        self.browser_reload();
    }

    /// Empty the cache, then reload bypassing it.
    pub fn browser_reload_clear_cache(&mut self) {
        self.browser_reload_menu_close();
        self.browser_clear_data(BrowserClearKind::Cache);
        self.browser_reload();
    }

    /// Right-click on the reload button opens the menu; true when the click was consumed.
    pub(crate) fn browser_reload_context(&mut self) -> bool {
        if self.input().hovered != Some("browser.reload_stop") {
            return false;
        }
        self.parts.terminal_browser.browser.reload_menu = true;
        true
    }

    /// The address field gained focus: refresh the lists the dropdown searches.
    pub(crate) fn browser_suggest_focus(&mut self, key: Option<&str>) {
        if key == Some("browser.address") {
            // Only load the saved lists on first focus: a reload here would overwrite entries
            // a page visit or a scene put in memory before they were written to disk.
            if self.preview.browser_ui.history.is_empty() {
                self.browser_history_reload();
            }
            if self.preview.browser_ui.bookmarks.is_empty() {
                self.browser_load_bookmarks();
            }
        }
    }

    /// Dropdown rows for what is typed in the focused address field.
    #[must_use]
    pub fn browser_address_suggestions(&self) -> Vec<AddressSuggestion> {
        // The list stays while Tab walks from the field across the toolbar to its rows.
        let on_the_way = self.composer.fields.kb_focus.as_deref().is_some_and(|key| {
            key.starts_with("browser.suggest.")
                || matches!(
                    key,
                    "browser.bookmark"
                        | "browser.menu.open"
                        | "browser.design"
                        | "browser.devtools.toggle"
                        | "browser.header.status"
                )
        });
        if !self.tb_focused("browser.address") && !on_the_way {
            return Vec::new();
        }
        let ui = &self.preview.browser_ui;
        let bookmarks: Vec<(String, String)> = ui
            .bookmarks
            .iter()
            .map(|b| (b.title.clone(), b.url.clone()))
            .collect();
        let history: Vec<(String, String)> = ui
            .history
            .iter()
            .map(|h| (h.title.clone(), h.url.clone()))
            .collect();
        suggest(&ui.address, &ui.page.url, &bookmarks, &history)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(title: &str, url: &str) -> (String, String) {
        (title.to_owned(), url.to_owned())
    }

    #[test]
    fn suggestions_search_title_and_address_without_repeats() {
        let marks = vec![pair("Docs", "https://docs.test/")];
        let visits = vec![
            pair("Docs home", "https://docs.test/"),
            pair("Local app", "http://localhost:3000/"),
            pair("Other", "https://other.test/docs"),
        ];
        let got = suggest("docs", "", &marks, &visits);
        let urls: Vec<&str> = got.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(urls, ["https://docs.test/", "https://other.test/docs"]);
        assert!(got[0].bookmark && !got[1].bookmark);
        assert!(suggest("  ", "", &marks, &visits).is_empty());
        assert!(suggest("docs", "docs", &marks, &visits).is_empty());
        let many: Vec<_> = (0..20)
            .map(|n| pair("x", &format!("https://x.test/{n}")))
            .collect();
        assert_eq!(suggest("x.test", "", &[], &many).len(), MAX_SUGGESTIONS);
    }
}
