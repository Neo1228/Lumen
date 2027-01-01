//! Keys while a picker is open. Two shapes share the menu model (`lumen_keymap::menu_nav`):
//! filter lists (command palette, quick open, jump, models) type into a query and step a clamped
//! list; choice lists (harness mode, reasoning effort) behave like menus (wrap, typeahead).

use lumen_input::KeyInput;
use lumen_provider::Effort;

use crate::State;
use crate::types::PickerKind;
use lumen_keymap::menu_nav::{NavConfig, NavItem, NavKey, NavOutcome};

/// A row that only counts: filter lists have no typeahead, so labels are not needed.
struct Plain;

impl NavItem for Plain {
    fn label(&self) -> &str {
        ""
    }
}

/// A row of a choice list, matched by its label.
struct Choice(String);

impl NavItem for Choice {
    fn label(&self) -> &str {
        &self.0
    }
}

impl State {
    pub(super) fn picker_key(&mut self, key: KeyInput) {
        // The model popover carries the effort slider: Left/Right move it without closing.
        if matches!(
            self.palette.picker,
            PickerKind::Models | PickerKind::Efforts
        ) && matches!(key, KeyInput::Left | KeyInput::Right)
        {
            self.step_effort_stop(matches!(key, KeyInput::Right));
            return;
        }
        // The standalone effort picker drives the slider with its full key set.
        if self.palette.picker == PickerKind::Efforts
            && matches!(
                key,
                KeyInput::Up
                    | KeyInput::Down
                    | KeyInput::PageUp
                    | KeyInput::PageDown
                    | KeyInput::Home
                    | KeyInput::End
            )
        {
            let stops = self.effort_stops();
            if stops.is_empty() {
                return;
            }
            let at = stops
                .iter()
                .position(|effort| *effort == self.settings().effort)
                .unwrap_or(0);
            let last = stops.len() - 1;
            let next = match key {
                KeyInput::Up | KeyInput::Left => at.saturating_sub(1),
                KeyInput::Down | KeyInput::Right => (at + 1).min(last),
                KeyInput::PageUp => at.saturating_sub(2),
                KeyInput::PageDown => (at + 2).min(last),
                KeyInput::Home => 0,
                KeyInput::End => last,
                _ => at,
            };
            if let Some(effort) = stops.get(next).copied() {
                self.set_effort_stop(effort);
            }
            return;
        }
        if matches!(
            self.palette.picker,
            PickerKind::Quick | PickerKind::Jump | PickerKind::Models | PickerKind::Commands
        ) {
            self.filter_picker_key(key);
        } else if self.palette.picker == PickerKind::Context {
            if matches!(key, KeyInput::Escape | KeyInput::Enter) {
                self.dismiss_picker();
            }
        } else {
            self.choice_picker_key(&key);
        }
    }

    fn filter_picker_key(&mut self, key: KeyInput) {
        match key {
            KeyInput::Preedit(text) => {
                if text.is_empty() {
                    self.composer.fields.picker.set_preedit("");
                } else {
                    let filtered: String = text.chars().filter(|c| !c.is_control()).collect();
                    let capped = lumen_core::textutil::head(&filtered, 120);
                    self.composer.fields.picker.set_preedit(capped);
                }
            }
            KeyInput::Enter => self.picker_confirm(),
            KeyInput::Text(text) => {
                let filtered: String = text.chars().filter(|c| !c.is_control()).collect();
                let filtered = lumen_core::textutil::head(&filtered, 80).to_owned();
                if !filtered.is_empty() {
                    self.edit_picker_query(|field| field.insert(&filtered));
                    self.picker_query_changed();
                }
            }
            KeyInput::Backspace if !self.palette.picker_query.is_empty() => {
                self.edit_picker_query(|field| field.backspace());
                self.picker_query_changed();
            }
            KeyInput::Undo | KeyInput::Redo => {
                let redo = matches!(key, KeyInput::Redo);
                let changed =
                    self.edit_picker_query(|field| if redo { field.redo() } else { field.undo() });
                if changed {
                    self.picker_query_changed();
                }
            }
            // Escape closes an open Filter menu before it closes the palette.
            KeyInput::Escape
                if self.palette.picker == PickerKind::Jump && self.palette.jump_filter_open =>
            {
                self.palette.jump_filter_open = false;
            }
            KeyInput::Escape => self.dismiss_picker(),
            KeyInput::Tab | KeyInput::BackTab if self.palette.picker == PickerKind::Jump => {
                self.cycle_jump_filter(!matches!(key, KeyInput::BackTab));
            }
            KeyInput::Up
            | KeyInput::Down
            | KeyInput::Home
            | KeyInput::End
            | KeyInput::PageUp
            | KeyInput::PageDown
            | KeyInput::Tab
            | KeyInput::BackTab => {
                let rows: Vec<Plain> = (0..self.picker_count()).map(|_| Plain).collect();
                self.step_picker(&key, &rows, NavConfig::LIST);
            }
            _ => {}
        }
    }

    fn choice_picker_key(&mut self, key: &KeyInput) {
        let rows: Vec<Choice> = self
            .picker_choice_labels()
            .into_iter()
            .map(Choice)
            .collect();
        self.step_picker(key, &rows, NavConfig::CHOICES);
    }

    /// Run `key` through the shared model against `rows`, keeping `picker_index` in step.
    fn step_picker<I: NavItem>(&mut self, key: &KeyInput, rows: &[I], config: NavConfig) {
        let now = self.store.clock.now();
        for nav_key in NavKey::from_input(key) {
            self.frame
                .menu
                .picker_nav
                .follow(Some(self.palette.picker_index));
            match self.frame.menu.picker_nav.press(nav_key, rows, config, now) {
                NavOutcome::Moved => {
                    if let Some(index) = self.frame.menu.picker_nav.active() {
                        self.palette.picker_index = index;
                    }
                }
                NavOutcome::Activate(index) => {
                    self.palette.picker_index = index;
                    self.picker_confirm();
                    return;
                }
                NavOutcome::Close => {
                    self.dismiss_picker();
                    return;
                }
                NavOutcome::Unchanged | NavOutcome::OpenSub(_) | NavOutcome::CloseSub => {}
            }
        }
    }

    /// Labels of the rows of a choice picker, in row order.
    fn picker_choice_labels(&self) -> Vec<String> {
        match self.palette.picker {
            PickerKind::Modes => self
                .permission_choices()
                .iter()
                .map(|value| lumen_i18n::tr(value.label_id()))
                .collect(),
            PickerKind::Efforts => self
                .selected_model()
                .map(|model| model.efforts.clone())
                .unwrap_or_else(|| Effort::ALL.to_vec())
                .iter()
                .map(|effort| effort.label().to_owned())
                .collect(),
            _ => Vec::new(),
        }
    }
}
