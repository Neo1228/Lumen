//! The keyboard model every menu and list popup shares (context menus and command lists
//! follow the same contract in one place):
//!
//! - Up/Down move the active row, skipping disabled rows; menus wrap, command lists clamp.
//! - Home/PageUp and End/PageDown jump to the first/last enabled row (Radix roving focus).
//! - Enter/Space run the active row; Right (or Enter/Space) on a row with a submenu opens it and
//!   Left closes it.
//! - Escape closes every level; Tab closes a menu and steps a list.
//! - Printable keys type ahead: the buffer matches row labels by prefix, repeating one letter
//!   cycles the rows starting with it, and the buffer resets after [`TYPEAHEAD_RESET`] (Radix
//!   `useTypeaheadSearch`, `getNextMatch`).
//!
//! The model owns no rows: callers pass them as a slice of [`NavItem`]s, so session menus, tab
//! menus and the composer pickers all run through the same code. Time comes from the caller
//! (the injectable [`crate::clock::Clock`]) so the typeahead timeout is testable without sleeping.

use std::time::{Duration, Instant};

use lumen_input::KeyInput;

/// Radix clears the typeahead buffer one second after the last character.
pub(crate) const TYPEAHEAD_RESET: Duration = Duration::from_millis(1000);

/// One row as the navigation model sees it.
pub(crate) trait NavItem: Sized {
    fn label(&self) -> &str;
    /// Disabled rows are skipped by every motion and never run.
    fn enabled(&self) -> bool {
        true
    }
    /// Rows of the submenu this row opens (empty for a plain row).
    fn submenu(&self) -> &[Self] {
        &[]
    }
}

/// A key as menus read it: the subset of `KeyInput` that navigates, with Space split out of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NavKey {
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Left,
    Right,
    Enter,
    Space,
    Escape,
    Tab,
    BackTab,
    Char(char),
}

impl NavKey {
    /// The navigation keys a `KeyInput` stands for. Text of several characters (a paste) yields
    /// one key per character.
    pub(crate) fn from_input(key: &KeyInput) -> Vec<NavKey> {
        match key {
            KeyInput::Up => vec![NavKey::Up],
            KeyInput::Down => vec![NavKey::Down],
            KeyInput::Home => vec![NavKey::Home],
            KeyInput::End => vec![NavKey::End],
            KeyInput::PageUp => vec![NavKey::PageUp],
            KeyInput::PageDown => vec![NavKey::PageDown],
            KeyInput::Left => vec![NavKey::Left],
            KeyInput::Right => vec![NavKey::Right],
            KeyInput::Enter => vec![NavKey::Enter],
            KeyInput::Escape => vec![NavKey::Escape],
            KeyInput::Tab => vec![NavKey::Tab],
            KeyInput::BackTab => vec![NavKey::BackTab],
            KeyInput::Text(text) => text
                .chars()
                .filter(|ch| !ch.is_control())
                .map(|ch| {
                    if ch == ' ' {
                        NavKey::Space
                    } else {
                        NavKey::Char(ch)
                    }
                })
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// How one popup reads the keys.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NavConfig {
    /// Up on the first row goes to the last and the reverse (Radix menus loop).
    pub(crate) wrap: bool,
    /// Tab/Shift+Tab step the list instead of closing the popup.
    pub(crate) tab_steps: bool,
    /// Printable keys select rows by label prefix.
    pub(crate) typeahead: bool,
}

impl NavConfig {
    /// A context or dropdown menu.
    pub(crate) const MENU: Self = Self {
        wrap: true,
        tab_steps: false,
        typeahead: true,
    };
    /// A short list of choices (harness mode, reasoning effort): menu keys, one popup level.
    pub(crate) const CHOICES: Self = Self::MENU;
    /// A filter list (command palette, quick open): typing goes to the query, so no typeahead.
    pub(crate) const LIST: Self = Self {
        wrap: false,
        tab_steps: true,
        typeahead: false,
    };
}

/// What a key did to one menu level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NavOutcome {
    /// The active row changed.
    Moved,
    /// Nothing changed (edge of a clamped list, disabled row, no match).
    Unchanged,
    /// Run row `index`.
    Activate(usize),
    /// Open the submenu of row `index`.
    OpenSub(usize),
    /// Close the innermost submenu.
    CloseSub,
    /// Close the whole popup.
    Close,
}

/// Active row and typeahead buffer of one menu level.
#[derive(Clone, Debug, Default)]
pub(crate) struct MenuNav {
    active: Option<usize>,
    typed: String,
    typed_at: Option<Instant>,
}

impl MenuNav {
    pub(crate) fn new(active: Option<usize>) -> Self {
        Self {
            active,
            ..Self::default()
        }
    }

    pub(crate) fn active(&self) -> Option<usize> {
        self.active
    }

    pub(crate) fn set_active(&mut self, active: Option<usize>) {
        self.active = active;
        self.typed.clear();
        self.typed_at = None;
    }

    /// Follow an index owned elsewhere (a picker's `picker_index`) without losing the typeahead
    /// buffer.
    pub(crate) fn follow(&mut self, active: Option<usize>) {
        self.active = active;
    }

    /// Text typed so far for the typeahead (empty once the buffer timed out).
    #[cfg(test)]
    pub(crate) fn typed(&self) -> &str {
        &self.typed
    }

    pub(crate) fn press<I: NavItem>(
        &mut self,
        key: NavKey,
        items: &[I],
        config: NavConfig,
        now: Instant,
    ) -> NavOutcome {
        // Space continues a word being typed; otherwise it runs the row.
        let key = match key {
            NavKey::Space if config.typeahead && self.typing(now) => NavKey::Char(' '),
            other => other,
        };
        if !matches!(key, NavKey::Char(_)) {
            self.typed.clear();
            self.typed_at = None;
        }
        match key {
            NavKey::Down => self.go(step(items, self.active, true, config.wrap)),
            NavKey::Up => self.go(step(items, self.active, false, config.wrap)),
            NavKey::Tab if config.tab_steps => self.go(step(items, self.active, true, config.wrap)),
            NavKey::BackTab if config.tab_steps => {
                self.go(step(items, self.active, false, config.wrap))
            }
            NavKey::Home | NavKey::PageUp => self.go(first_enabled(items)),
            NavKey::End | NavKey::PageDown => self.go(last_enabled(items)),
            NavKey::Escape | NavKey::Tab | NavKey::BackTab => NavOutcome::Close,
            NavKey::Enter | NavKey::Space => match self.active_enabled(items) {
                Some(index) if !items[index].submenu().is_empty() => NavOutcome::OpenSub(index),
                Some(index) => NavOutcome::Activate(index),
                None => NavOutcome::Unchanged,
            },
            NavKey::Right => match self.active_enabled(items) {
                Some(index) if !items[index].submenu().is_empty() => NavOutcome::OpenSub(index),
                _ => NavOutcome::Unchanged,
            },
            NavKey::Left => NavOutcome::CloseSub,
            NavKey::Char(ch) if config.typeahead => self.type_char(ch, items, now),
            NavKey::Char(_) => NavOutcome::Unchanged,
        }
    }

    fn typing(&self, now: Instant) -> bool {
        !self.typed.is_empty()
            && self
                .typed_at
                .is_some_and(|at| now.saturating_duration_since(at) <= TYPEAHEAD_RESET)
    }

    fn active_enabled<I: NavItem>(&self, items: &[I]) -> Option<usize> {
        self.active
            .filter(|&index| items.get(index).is_some_and(NavItem::enabled))
    }

    fn go(&mut self, target: Option<usize>) -> NavOutcome {
        match target {
            Some(index) if self.active != Some(index) => {
                self.active = Some(index);
                NavOutcome::Moved
            }
            _ => NavOutcome::Unchanged,
        }
    }

    /// Radix `getNextMatch` over the enabled rows.
    fn type_char<I: NavItem>(&mut self, ch: char, items: &[I], now: Instant) -> NavOutcome {
        if !self.typing(now) {
            self.typed.clear();
        }
        self.typed.extend(ch.to_lowercase());
        self.typed_at = Some(now);
        let enabled: Vec<usize> = (0..items.len()).filter(|&i| items[i].enabled()).collect();
        if enabled.is_empty() {
            return NavOutcome::Unchanged;
        }
        let first = self.typed.chars().next().unwrap_or(ch);
        let repeated = self.typed.chars().count() > 1 && self.typed.chars().all(|c| c == first);
        let needle: String = if repeated {
            first.to_string()
        } else {
            self.typed.clone()
        };
        let current = self
            .active
            .and_then(|active| enabled.iter().position(|&i| i == active));
        let mut order: Vec<usize> = enabled.clone();
        order.rotate_left(current.unwrap_or(0));
        if needle.chars().count() == 1
            && let Some(active) = self.active.filter(|_| current.is_some())
        {
            order.retain(|&i| i != active);
        }
        let found = order
            .into_iter()
            .find(|&i| items[i].label().to_lowercase().starts_with(&needle));
        match found {
            Some(index) if Some(index) != self.active => {
                self.active = Some(index);
                NavOutcome::Moved
            }
            _ => NavOutcome::Unchanged,
        }
    }
}

fn first_enabled<I: NavItem>(items: &[I]) -> Option<usize> {
    items.iter().position(NavItem::enabled)
}

fn last_enabled<I: NavItem>(items: &[I]) -> Option<usize> {
    items.iter().rposition(NavItem::enabled)
}

/// Next enabled row from `from` in one direction; `None` when a clamped list is at its edge.
fn step<I: NavItem>(items: &[I], from: Option<usize>, forward: bool, wrap: bool) -> Option<usize> {
    let count = items.len();
    let Some(from) = from.filter(|&index| index < count) else {
        return if forward {
            first_enabled(items)
        } else {
            last_enabled(items)
        };
    };
    if wrap {
        (1..=count)
            .map(|offset| {
                if forward {
                    (from + offset) % count
                } else {
                    (from + count - offset % count) % count
                }
            })
            .find(|&index| items[index].enabled())
    } else if forward {
        (from + 1..count).find(|&index| items[index].enabled())
    } else {
        (0..from).rev().find(|&index| items[index].enabled())
    }
}

/// The open levels of a menu: the root plus one level per open submenu.
#[derive(Clone, Debug)]
pub(crate) struct MenuLevels {
    levels: Vec<MenuNav>,
}

impl Default for MenuLevels {
    fn default() -> Self {
        Self {
            levels: vec![MenuNav::default()],
        }
    }
}

/// Read-only view of the open levels for the view (`InputView::context_menu_cursor`).
#[derive(Clone, Copy, Debug)]
pub struct MenuCursor<'a>(&'a MenuLevels);

impl MenuCursor<'_> {
    /// Open levels: 1 for a plain menu, 2 with a submenu open.
    pub fn depth(&self) -> usize {
        self.0.depth()
    }

    /// Keyboard-active row of `level` (0 = the menu itself).
    pub fn active(&self, level: usize) -> Option<usize> {
        self.0.levels.get(level).and_then(MenuNav::active)
    }
}

/// What a key did to an open menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MenuOutcome {
    Moved,
    Unchanged,
    /// Run the row reached by this path (one index per level, outermost first).
    Activate(Vec<usize>),
    Close,
}

impl MenuLevels {
    /// Active row of every open level, outermost first (`None` before the first key).
    pub(crate) fn active_path(&self) -> Vec<Option<usize>> {
        self.levels.iter().map(MenuNav::active).collect()
    }

    pub(crate) fn cursor(&self) -> MenuCursor<'_> {
        MenuCursor(self)
    }

    pub(crate) fn root_active(&self) -> Option<usize> {
        self.levels.first().and_then(MenuNav::active)
    }

    pub(crate) fn depth(&self) -> usize {
        self.levels.len()
    }

    /// Pointer hover: make `index` the active row of `level`, closing deeper submenus.
    pub(crate) fn set_active_at(&mut self, level: usize, index: usize) {
        if level < self.levels.len() {
            self.levels.truncate(level + 1);
            self.levels[level].set_active(Some(index));
        }
    }

    #[cfg(test)]
    pub(crate) fn set_root_active(&mut self, active: Option<usize>) {
        self.levels.truncate(1);
        if let Some(root) = self.levels.first_mut() {
            root.set_active(active);
        }
    }

    pub(crate) fn press<I: NavItem>(
        &mut self,
        key: NavKey,
        root: &[I],
        config: NavConfig,
        now: Instant,
    ) -> MenuOutcome {
        // Rows of the innermost level; a stale path (rows changed under it) drops its levels.
        let mut rows = root;
        let mut valid = 1;
        for level in &self.levels[..self.levels.len().saturating_sub(1)] {
            match level
                .active()
                .and_then(|index| rows.get(index))
                .map(NavItem::submenu)
                .filter(|sub| !sub.is_empty())
            {
                Some(sub) => {
                    rows = sub;
                    valid += 1;
                }
                None => break,
            }
        }
        self.levels.truncate(valid);
        let Some(level) = self.levels.last_mut() else {
            return MenuOutcome::Unchanged;
        };
        match level.press(key, rows, config, now) {
            NavOutcome::Moved => MenuOutcome::Moved,
            NavOutcome::Unchanged => MenuOutcome::Unchanged,
            NavOutcome::Close => MenuOutcome::Close,
            NavOutcome::CloseSub => {
                if self.levels.len() > 1 {
                    self.levels.pop();
                    MenuOutcome::Moved
                } else {
                    MenuOutcome::Unchanged
                }
            }
            NavOutcome::OpenSub(index) => {
                let first = rows
                    .get(index)
                    .and_then(|row| row.submenu().iter().position(NavItem::enabled));
                self.levels.push(MenuNav::new(first));
                MenuOutcome::Moved
            }
            NavOutcome::Activate(index) => {
                let mut path: Vec<usize> = self.levels[..self.levels.len() - 1]
                    .iter()
                    .filter_map(MenuNav::active)
                    .collect();
                path.push(index);
                MenuOutcome::Activate(path)
            }
        }
    }
}

#[cfg(test)]
mod tests;
