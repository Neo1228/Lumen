//! The keyboard shortcuts sheet.

use super::*;

/// The shortcut cheat sheet state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutsSheet {
    pub open: bool,
    pub query: String,
    /// 0 = every category; `n + 1` = category `n` of the shortcut groups.
    pub category: usize,
    pub scroll: usize,
}

impl State {
    // ---- keyboard shortcut sheet ---------------------------------------------------

    pub fn open_shortcuts_sheet(&mut self) {
        self.close_other_modals();
        self.app.overlay_dialogs.shortcuts.open = true;
        self.app.overlay_dialogs.shortcuts.query.clear();
        self.app.overlay_dialogs.shortcuts.category = 0;
        self.app.overlay_dialogs.shortcuts.scroll = 0;
    }

    pub fn close_shortcuts_sheet(&mut self) {
        self.app.overlay_dialogs.shortcuts.open = false;
    }

    /// The shortcut groups after the category chip and query filter, for the cheat sheet view.
    pub fn shortcuts_sheet_groups(&self) -> Vec<ShortcutGroup> {
        let sheet = &self.app.overlay_dialogs.shortcuts;
        let query = sheet.query.trim().to_lowercase();
        self.shortcut_groups()
            .into_iter()
            .enumerate()
            .filter(|(index, _)| sheet.category == 0 || sheet.category == index + 1)
            .filter_map(|(_, group)| {
                let rows: Vec<_> = group
                    .rows
                    .into_iter()
                    .filter(|row| {
                        query.is_empty()
                            || row.title.to_lowercase().contains(&query)
                            || row.chords.iter().any(|c| c.to_lowercase().contains(&query))
                    })
                    .collect();
                (!rows.is_empty()).then_some(ShortcutGroup {
                    title: group.title,
                    rows,
                })
            })
            .collect()
    }

    pub fn shortcuts_sheet_categories(&self) -> Vec<String> {
        let mut names = vec![tr("sheet.category.all")];
        names.extend(
            self.shortcut_groups()
                .into_iter()
                .map(|group| group.title.to_owned()),
        );
        names
    }

    pub fn set_shortcuts_sheet_category(&mut self, category: usize) {
        let count = self.shortcut_groups().len();
        self.app.overlay_dialogs.shortcuts.category = category.min(count);
        self.app.overlay_dialogs.shortcuts.scroll = 0;
    }

    /// Number of visible entries (category headings plus rows) in the shortcut sheet.
    pub fn shortcuts_row_count(&self) -> usize {
        self.shortcuts_sheet_groups()
            .iter()
            .map(|group| group.rows.len() + 1)
            .sum()
    }

    pub(super) fn shortcuts_sheet_key(&mut self, key: &KeyInput) -> bool {
        let count = self.shortcut_groups().len();
        match key {
            KeyInput::Escape => self.close_shortcuts_sheet(),
            KeyInput::Tab => {
                let sheet = &mut self.app.overlay_dialogs.shortcuts;
                sheet.category = (sheet.category + 1) % (count + 1);
                sheet.scroll = 0;
            }
            KeyInput::BackTab => {
                let sheet = &mut self.app.overlay_dialogs.shortcuts;
                sheet.category = (sheet.category + count) % (count + 1);
                sheet.scroll = 0;
            }
            KeyInput::Down => {
                let rows = self.shortcuts_row_count();
                let max = rows.saturating_sub(1);
                self.app.overlay_dialogs.shortcuts.scroll = self
                    .app
                    .overlay_dialogs
                    .shortcuts
                    .scroll
                    .saturating_add(1)
                    .min(max);
            }
            KeyInput::Up => {
                self.app.overlay_dialogs.shortcuts.scroll =
                    self.app.overlay_dialogs.shortcuts.scroll.saturating_sub(1);
            }
            KeyInput::PageDown => {
                let rows = self.shortcuts_row_count();
                let max = rows.saturating_sub(1);
                self.app.overlay_dialogs.shortcuts.scroll = self
                    .app
                    .overlay_dialogs
                    .shortcuts
                    .scroll
                    .saturating_add(8)
                    .min(max);
            }
            KeyInput::PageUp => {
                self.app.overlay_dialogs.shortcuts.scroll =
                    self.app.overlay_dialogs.shortcuts.scroll.saturating_sub(8);
            }
            KeyInput::Home => self.app.overlay_dialogs.shortcuts.scroll = 0,
            KeyInput::End => {
                let rows = self.shortcuts_row_count();
                self.app.overlay_dialogs.shortcuts.scroll = rows.saturating_sub(1);
            }
            KeyInput::Backspace => {
                self.app.overlay_dialogs.shortcuts.query.pop();
                self.app.overlay_dialogs.shortcuts.scroll = 0;
            }
            KeyInput::Text(text) if !text.chars().any(char::is_control) => {
                self.app.overlay_dialogs.shortcuts.query.push_str(text);
                self.app.overlay_dialogs.shortcuts.scroll = 0;
            }
            _ => {}
        }
        true
    }
}
