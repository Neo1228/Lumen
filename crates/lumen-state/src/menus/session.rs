//! Open/close and keyboard of the context menu, and the focus a popup gives back when it closes.

use lumen_input::KeyInput;

use lumen_core::tabs::TabKind;

use crate::State;
use crate::input::layers::TEXT_MENU;
use crate::types::{ContextMenuState, FocusArea, PickerKind};
use lumen_keymap::menu_nav::{MenuLevels, MenuNav, MenuOutcome, NavConfig, NavItem, NavKey};

use super::MenuEntry;

/// Where keyboard focus was when a popup opened, so closing it without a choice (Escape, Tab,
/// a click outside) puts the user back where they were typing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FocusSnapshot {
    area: FocusArea,
    group: u32,
    /// The tab the centre pane showed (a picker opened over a terminal switches to the chat).
    center: TabKind,
}

/// Keyboard state of the open popups: the context menu's levels, the composer picker's
/// typeahead buffer, and the focus each of them returns.
#[derive(Default)]
pub(crate) struct MenuSession {
    pub(crate) levels: MenuLevels,
    /// In-window application menu bar state (open menu, About dialog).
    pub(crate) app_menu: crate::app_menu::AppMenuState,
    context_return: Option<FocusSnapshot>,
    /// A key a menu row asked the window to deliver after the menu closes.
    pub(crate) queued_key: Option<KeyInput>,
    pub(crate) picker_return: Option<FocusSnapshot>,
    pub(crate) picker_nav: MenuNav,
}

impl State {
    pub(crate) fn focus_snapshot(&self) -> FocusSnapshot {
        FocusSnapshot {
            area: self.focus(),
            group: self.focused_group(),
            center: self.layout.bench.center().clone(),
        }
    }

    pub(crate) fn restore_focus(&mut self, snapshot: FocusSnapshot) {
        // The popup may have switched the centre pane; bring back what it covered.
        if self.layout.bench.center() != &snapshot.center
            && self.layout.bench.contains(&snapshot.center)
        {
            self.layout.bench.show_in_primary(snapshot.center.clone());
            self.apply_active_tab();
        }
        self.set_focus(snapshot.area);
        // The group may have closed while the popup was open.
        if !self.layout.bench.focus_group(snapshot.group) {
            self.layout
                .bench
                .focus_group(lumen_core::dock::PRIMARY_GROUP);
        }
    }

    /// A secondary click on element `key` at `(x, y)`: open its menu; the first arrow key picks
    /// a row.
    pub fn handle_context(&mut self, x: f32, y: f32, key: Option<String>) {
        if self.context_request_is_taken(x, y, key.as_deref(), false) {
            return;
        }
        if self.terminal_right_click_paste(x, y, key.as_deref()) {
            return;
        }
        if key
            .as_deref()
            .is_some_and(super::entries::is_menu_free_chrome)
        {
            return;
        }
        self.show_context_menu(x, y, key);
    }

    /// The Menu key or Shift+F10 on the focused element `key` (`text_field`: it takes typed
    /// text). Never pastes. A text field without a menu of its own gets the edit menu; any
    /// other control without one gets nothing.
    pub fn handle_keyboard_context(
        &mut self,
        x: f32,
        y: f32,
        key: Option<String>,
        text_field: bool,
    ) {
        if self.context_request_is_taken(x, y, key.as_deref(), text_field)
            || key
                .as_deref()
                .is_some_and(super::entries::is_menu_free_chrome)
        {
            return;
        }
        let keyed = key
            .as_deref()
            .is_some_and(|key| self.has_keyed_menu(&self.stable_menu_key(key)));
        if keyed || (key.is_none() && !text_field) {
            self.show_context_menu(x, y, key);
        } else if text_field {
            let key = format!("{TEXT_MENU}{}", key.unwrap_or_default());
            self.show_context_menu(x, y, Some(key));
        }
    }

    /// Requests that end before a menu is chosen: refused by a dialog, asked from inside the
    /// open menu, or answered by the live web page.
    fn context_request_is_taken(
        &mut self,
        x: f32,
        y: f32,
        key: Option<&str>,
        text_field: bool,
    ) -> bool {
        // Asking again from inside the open menu (Menu key on one of its rows) keeps it.
        if self.frame.context_menu.is_some() && key.is_some_and(|key| key.starts_with("context.")) {
            return true;
        }
        self.menu_refused_by_dialog(key, text_field) || self.browser_context(x, y)
    }

    fn show_context_menu(&mut self, x: f32, y: f32, key: Option<String>) {
        self.frame.menu.levels = MenuLevels::default();
        self.layout.extents.reset_menu();
        self.frame.menu.context_return = Some(self.focus_snapshot());
        self.load_agent_sessions();
        self.terminal_context_opened(x, y, key.as_deref());
        let key = key.map(|key| self.stable_menu_key(&key));
        self.frame.context_menu = Some(ContextMenuState { x, y, key });
    }

    /// Open the menu of element `key` at `(x, y)` without any of the click routing of
    /// [`Self::handle_context`].
    pub(crate) fn open_context_menu_at(&mut self, x: f32, y: f32, key: &str) {
        self.frame.menu.levels = MenuLevels::default();
        self.layout.extents.reset_menu();
        self.frame.menu.context_return = Some(self.focus_snapshot());
        self.load_agent_sessions();
        let key = self.stable_menu_key(key);
        self.frame.context_menu = Some(ContextMenuState {
            x,
            y,
            key: Some(key),
        });
    }

    /// The Projects header's "+": add a project or create a workspace, under the pointer.
    pub fn open_projects_add_menu(&mut self) {
        let (px, py) = self.frame.pointer;
        self.open_context_menu_at(px, py + 12.0, "section.workspaces.toggle");
    }

    /// Open the menu of the inspector tabs that did not fit (`hidden`: stored tab names, with
    /// `checks` for the checks panel), under the inspector's activity bar.
    pub fn open_inspector_tabs_menu(&mut self, hidden: &[&str]) {
        let left = self.layout.viewport.0 - self.layout_widths().inspector;
        // The menu hangs from its button by the right edge: `x` is that edge, and the view
        // subtracts the menu width. A key press has no pointer in the bar, so the edge is the
        // window's (the view clamps it).
        let (px, py) = self.frame.pointer;
        let (x, y) = if px >= left && py > 0.0 && py < 72.0 {
            (px + 14.0, py + 18.0)
        } else {
            (f32::MAX, 64.0)
        };
        let key = format!(
            "{}{}",
            super::entries::INSPECTOR_TABS_MENU,
            hidden.join(",")
        );
        self.open_context_menu_at(x, y, &key);
    }

    /// Close the menu and give focus back to where it was before it opened.
    pub fn close_context_menu(&mut self) {
        self.frame.context_menu = None;
        self.frame.menu.levels = MenuLevels::default();
        if let Some(snapshot) = self.frame.menu.context_return.take() {
            self.restore_focus(snapshot);
        }
    }

    /// Keys with a menu open. `true` consumes the key; `false` closes the menu and lets a
    /// command key (new session, command palette, ...) continue to the usual routing.
    pub(crate) fn context_menu_key(&mut self, key: &KeyInput) -> bool {
        let Some(menu_key) = self
            .frame
            .context_menu
            .as_ref()
            .map(|menu| menu.key.clone().unwrap_or_default())
        else {
            return false;
        };
        let nav_keys = NavKey::from_input(key);
        if nav_keys.is_empty() {
            // Not a menu key: the menu closes; editing keys must not reach the draft behind it.
            self.close_context_menu();
            return swallowed_by_a_menu(key);
        }
        let rows = self.context_menu_entries(&menu_key);
        let now = self.store.clock.now();
        for nav_key in nav_keys {
            match self
                .frame
                .menu
                .levels
                .press(nav_key, &rows, NavConfig::MENU, now)
            {
                MenuOutcome::Close => {
                    self.close_context_menu();
                    break;
                }
                MenuOutcome::Activate(path) => {
                    if let Some(row) = row_at(&rows, &path)
                        && row.enabled
                    {
                        self.run_menu_action(row.action.clone());
                    }
                    break;
                }
                MenuOutcome::Moved | MenuOutcome::Unchanged => {}
            }
        }
        true
    }

    /// The pointer moved onto a row of the open menu: it becomes the active row, as in Radix
    /// (the highlight follows the pointer and the keyboard continues from there).
    pub(crate) fn menu_pointer_over(&mut self, hovered: Option<&str>) {
        let Some(menu_key) = self
            .frame
            .context_menu
            .as_ref()
            .map(|menu| menu.key.clone().unwrap_or_default())
        else {
            return;
        };
        let Some((level, index)) = hovered.and_then(menu_row_from_key) else {
            return;
        };
        let rows = self.context_menu_entries(&menu_key);
        let mut level_rows: &[MenuEntry] = &rows;
        let active = self.frame.menu.levels.active_path();
        for parent in 0..level {
            match active
                .get(parent)
                .copied()
                .flatten()
                .and_then(|row| level_rows.get(row))
            {
                Some(row) => level_rows = row.submenu(),
                None => return,
            }
        }
        if level_rows
            .get(index)
            .is_some_and(|row| row.enabled && NavItem::enabled(row))
        {
            self.frame.menu.levels.set_active_at(level, index);
            // Hovering a submenu trigger opens its submenu, as menus do with a pointer.
            if level_rows
                .get(index)
                .is_some_and(|row| !row.submenu.is_empty())
            {
                let now = self.store.clock.now();
                let _ = self
                    .frame
                    .menu
                    .levels
                    .press(NavKey::Right, &rows, NavConfig::MENU, now);
            }
        }
    }

    /// Remember where focus is before a picker takes it.
    pub(crate) fn remember_picker_invoker(&mut self) {
        if self.palette.picker == PickerKind::None {
            self.frame.menu.picker_return = Some(self.focus_snapshot());
        }
    }

    /// Close the picker without a choice and return focus to where it opened from.
    pub(crate) fn dismiss_picker(&mut self) {
        self.palette.picker = PickerKind::None;
        self.composer.fields.picker.set_preedit("");
        self.palette.picker_query.clear();
        if let Some(snapshot) = self.frame.menu.picker_return.take() {
            self.restore_focus(snapshot);
        }
    }
}

/// `context.item.<i>` -> (0, i); `context.sub.<level>.item.<i>` -> (level, i).
pub(crate) fn menu_row_from_key(key: &str) -> Option<(usize, usize)> {
    if let Some(index) = key.strip_prefix("context.item.") {
        return index.parse().ok().map(|index| (0, index));
    }
    let rest = key.strip_prefix("context.sub.")?;
    let (level, index) = rest.split_once(".item.")?;
    Some((level.parse().ok()?, index.parse().ok()?))
}

fn row_at<'a>(rows: &'a [MenuEntry], path: &[usize]) -> Option<&'a MenuEntry> {
    let (first, rest) = path.split_first()?;
    let mut row = rows.get(*first)?;
    for index in rest {
        row = row.submenu().get(*index)?;
    }
    Some(row)
}

/// Keys that must not fall through to the draft or the terminal when a menu closes on them.
fn swallowed_by_a_menu(key: &KeyInput) -> bool {
    matches!(
        key,
        KeyInput::Backspace
            | KeyInput::Delete
            | KeyInput::Newline
            | KeyInput::Preedit(_)
            | KeyInput::Copy
            | KeyInput::Cut
            | KeyInput::Undo
            | KeyInput::Redo
            | KeyInput::SelectAll
            | KeyInput::Paste
    )
}
