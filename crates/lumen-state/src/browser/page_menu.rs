//! The context menu of the live page: a right click asks the page what sits under the pointer
//! (link, image, selection, text field) and this menu offers what applies, since a screencast
//! cannot show the browser's own menu.

use lumen_integrations::browser::PageProbe;

use crate::State;
use crate::menus::{MenuAction, MenuEntry};
use lumen_integrations::browser::input::primary_shortcut;

/// Context key of the page menu.
pub(crate) const PAGE_MENU_KEY: &str = "browser.page";

/// A row of the page context menu. Targets travel in the row, so a page that navigates while the
/// menu is open cannot change what a row does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserMenuAction {
    Back,
    Forward,
    Reload,
    Cut,
    Paste,
    SelectAll,
    CopySelection(String),
    OpenLink(String),
    OpenLinkExternal(String),
    CopyLink(String),
    OpenImage(String),
    CopyImageAddress(String),
    CopyPageUrl,
}

fn row(label: &str, action: BrowserMenuAction, enabled: bool, separator: bool) -> MenuEntry {
    MenuEntry {
        label: label.to_owned(),
        action: MenuAction::Browser(action),
        separator_before: separator,
        destructive: false,
        enabled,
        checked: false,
        submenu: Vec::new(),
    }
}

impl State {
    /// Show the page menu at window point `(x, y)` for what the page reported there.
    pub(crate) fn browser_open_page_menu(&mut self, x: f32, y: f32, probe: PageProbe) {
        // The page answers late: a dialog may cover it by now.
        if self.dialog_open() {
            return;
        }
        self.preview.browser_ui.page_menu = Some(probe);
        self.open_context_menu_at(x, y, PAGE_MENU_KEY);
    }

    /// Rows of the page menu for the point that was probed.
    pub(crate) fn page_menu_entries(&self) -> Vec<MenuEntry> {
        let probe = self
            .preview
            .browser_ui
            .page_menu
            .clone()
            .unwrap_or_default();
        let page = &self.preview.browser_ui.page;
        let mut rows = Vec::new();
        if let Some(link) = &probe.link {
            rows.push(row(
                "Open Link in Lumen",
                BrowserMenuAction::OpenLink(link.clone()),
                true,
                false,
            ));
            rows.push(row(
                "Open Link in Default Browser",
                BrowserMenuAction::OpenLinkExternal(link.clone()),
                true,
                false,
            ));
            rows.push(row(
                "Copy Link Address",
                BrowserMenuAction::CopyLink(link.clone()),
                true,
                false,
            ));
        }
        if let Some(image) = &probe.image {
            let first = rows.is_empty();
            rows.push(row(
                "Open Image",
                BrowserMenuAction::OpenImage(image.clone()),
                true,
                !first,
            ));
            rows.push(row(
                "Copy Image Address",
                BrowserMenuAction::CopyImageAddress(image.clone()),
                true,
                false,
            ));
        }
        let selected = !probe.selection.is_empty();
        let edit_start = rows.len();
        if probe.editable {
            rows.push(row("Cut", BrowserMenuAction::Cut, selected, false));
        }
        rows.push(row(
            "Copy",
            BrowserMenuAction::CopySelection(probe.selection.clone()),
            selected,
            false,
        ));
        if probe.editable {
            rows.push(row("Paste", BrowserMenuAction::Paste, true, false));
        }
        rows.push(row("Select All", BrowserMenuAction::SelectAll, true, false));
        if edit_start > 0 {
            rows[edit_start].separator_before = true;
        }
        let nav_start = rows.len();
        rows.push(row("Back", BrowserMenuAction::Back, page.can_back, false));
        rows.push(row(
            "Forward",
            BrowserMenuAction::Forward,
            page.can_forward,
            false,
        ));
        rows.push(row("Reload", BrowserMenuAction::Reload, true, false));
        rows[nav_start].separator_before = true;
        rows.push(row(
            "Copy Page URL",
            BrowserMenuAction::CopyPageUrl,
            page.url.starts_with("http"),
            false,
        ));
        rows
    }

    pub(crate) fn run_browser_menu_action(&mut self, action: BrowserMenuAction) {
        self.preview.browser_ui.page_menu = None;
        match action {
            BrowserMenuAction::Back => self.browser_back(),
            BrowserMenuAction::Forward => self.browser_forward(),
            BrowserMenuAction::Reload => self.browser_reload(),
            BrowserMenuAction::Cut => {
                self.browser_send(primary_shortcut('x'));
            }
            BrowserMenuAction::Paste => {
                self.browser_send(primary_shortcut('v'));
            }
            BrowserMenuAction::SelectAll => {
                self.browser_send(primary_shortcut('a'));
            }
            BrowserMenuAction::CopySelection(text) => self.copy_text(&text, "selection"),
            BrowserMenuAction::OpenLink(url) | BrowserMenuAction::OpenImage(url) => {
                self.browser_navigate_to(&url);
            }
            BrowserMenuAction::OpenLinkExternal(url) => {
                let opened = crate::os::open_in_browser(&url);
                self.status = crate::status::StatusMessage::info(if opened {
                    lumen_i18n::tr("state.msg.browser_opened_external")
                } else {
                    lumen_i18n::tr("state.msg.browser_open_external_failed")
                });
            }
            BrowserMenuAction::CopyLink(url) => self.copy_text(&url, "link"),
            BrowserMenuAction::CopyImageAddress(url) => self.copy_text(&url, "image address"),
            BrowserMenuAction::CopyPageUrl => {
                let url = self.preview.browser_ui.page.url.clone();
                self.copy_text(&url, "URL");
            }
        }
        self.preview.browser_ui.page_focused = true;
    }
}
