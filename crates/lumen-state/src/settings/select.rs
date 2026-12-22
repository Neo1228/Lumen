//! Keyboard model of the compact Settings dropdown. The view draws the open list and registers
//! its choices each frame; this module moves the highlight and applies the chosen one.
//!
//! Keys while a dropdown is open: Up/Down move the highlight (wrapping), Home/End jump to the
//! ends, Enter or Space apply the highlighted choice and close, Tab closes, and printable keys
//! jump to the next choice whose label starts with what was typed.

use std::sync::Arc;

use lumen_input::KeyInput;

use crate::State;

/// What applying a choice does.
pub(crate) type ChoiceAction = Arc<dyn Fn(&mut State) + Send + Sync>;

/// One choice of the open dropdown as the view drew it.
#[derive(Clone)]
pub(crate) struct Choice {
    pub label: String,
    pub selected: bool,
    pub action: ChoiceAction,
}

impl std::fmt::Debug for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Choice")
            .field("label", &self.label)
            .field("selected", &self.selected)
            .finish()
    }
}

impl super::SettingsUi {
    /// Record the choices the open dropdown drew (called by the view every frame it is open).
    pub fn register_select_choices(&self, choices: Vec<(String, bool, ChoiceAction)>) {
        *self.select_choices.borrow_mut() = choices
            .into_iter()
            .map(|(label, selected, action)| Choice {
                label,
                selected,
                action,
            })
            .collect();
    }

    /// Index of the highlighted choice: the keyboard cursor, else the selected choice.
    pub fn select_cursor(&self) -> Option<usize> {
        if let Some(cursor) = self.select_cursor {
            return Some(cursor);
        }
        self.select_choices
            .borrow()
            .iter()
            .position(|choice| choice.selected)
    }

    /// Move the highlight to choice `index` (hover keeps the keyboard cursor in step).
    pub fn set_select_cursor(&mut self, index: usize) {
        self.select_cursor = Some(index);
    }
}

impl super::SettingsUi {
    /// The Shortcuts pane's filter chip: 0 all, 1 modified, 2 unassigned.
    pub const fn shortcut_filter(&self) -> usize {
        self.shortcut_filter
    }
}

impl super::SettingsUi {
    /// The Shortcuts pane's category filter: 0 all, else 1 + the category's index.
    pub const fn shortcut_category(&self) -> usize {
        self.shortcut_category
    }

    /// The Shortcuts pane's scope filter: 0 all, else 1 + the scope's index.
    pub const fn shortcut_scope(&self) -> usize {
        self.shortcut_scope
    }
}

impl State {
    /// Pick the category the Shortcuts pane lists (0 = all).
    pub fn set_shortcut_category(&mut self, category: usize) {
        self.settings_ui.shortcut_category = category.min(crate::keymap::Category::ALL.len());
    }

    /// Pick the scope the Shortcuts pane lists (0 = all).
    pub fn set_shortcut_scope(&mut self, scope: usize) {
        self.settings_ui.shortcut_scope = scope.min(crate::keymap::Scope::ALL.len());
    }

    /// Pick a filter chip of the Shortcuts pane (see [`super::SettingsUi::shortcut_filter`]).
    pub fn set_shortcut_filter(&mut self, filter: usize) {
        self.settings_ui.shortcut_filter = filter.min(3);
    }

    /// Keyboard handling of the open Settings dropdown. `true` = the key was consumed.
    pub(crate) fn settings_select_key(&mut self, key: &KeyInput) -> bool {
        if self.settings_ui.open_select().is_none() || !self.settings_fullscreen() {
            return false;
        }
        let count = self.settings_ui.select_choices.borrow().len();
        let current = self.settings_ui.select_cursor();
        match key {
            KeyInput::Down | KeyInput::Up if count > 0 => {
                let next = match (key, current) {
                    (KeyInput::Down, Some(at)) => (at + 1) % count,
                    (KeyInput::Up, Some(at)) => (at + count - 1) % count,
                    (KeyInput::Down, None) => 0,
                    _ => count - 1,
                };
                self.settings_ui.select_cursor = Some(next);
            }
            KeyInput::Home | KeyInput::PageUp if count > 0 => {
                self.settings_ui.select_cursor = Some(0);
            }
            KeyInput::End | KeyInput::PageDown if count > 0 => {
                self.settings_ui.select_cursor = Some(count - 1);
            }
            KeyInput::Enter => self.apply_select_choice(current),
            KeyInput::Text(text) if text == " " => self.apply_select_choice(current),
            KeyInput::Tab | KeyInput::BackTab | KeyInput::Escape => self.settings_close_select(),
            KeyInput::Text(text) => {
                let typed = text.to_lowercase();
                let at = {
                    let choices = self.settings_ui.select_choices.borrow();
                    let start = current.map_or(0, |at| at + 1);
                    (0..choices.len())
                        .map(|offset| (start + offset) % choices.len())
                        .find(|&index| choices[index].label.to_lowercase().starts_with(&typed))
                };
                if let Some(at) = at {
                    self.settings_ui.select_cursor = Some(at);
                }
            }
            _ => return false,
        }
        true
    }

    fn apply_select_choice(&mut self, index: Option<usize>) {
        let action = index.and_then(|index| {
            self.settings_ui
                .select_choices
                .borrow()
                .get(index)
                .map(|choice| Arc::clone(&choice.action))
        });
        self.settings_close_select();
        if let Some(action) = action {
            action(self);
        }
    }
}
