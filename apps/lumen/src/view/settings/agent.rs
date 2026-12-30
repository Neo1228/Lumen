//! Chat & agent, Editor and Terminal panes.

use crate::icons::{self, AppIcon};
use crate::view::theme::ALPHA_TINT;
use crate::view::theme::{
    ALPHA_ROW_HOVER, ALPHA_SOFT, FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_SM,
};
use lumen_provider::HarnessMode;

use crate::keepawake::KeepAwakeMode;
use crate::state::{
    ApprovalMode, CommandSandboxLevel as Level, Confirm, DictationEngine, DictationLanguage,
    PickerKind, SettingsField, TERMINAL_SCROLLBACK_CHOICES, TerminalFontFamily,
};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, destructive_action, muted_line, text_field};
use crate::view::settings::general::{choice_options, preview_lines};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row, settings_picker_row, settings_select_row, settings_switch_row,
    settings_toggle_row, settings_toggle_row_locked, taller,
};
use crate::view::theme::{fg_text, wash};
use crate::view::widgets::bare_segments::bare_segment_row;
use lumen_i18n::Arg;
use lumen_terminal::terminal::TerminalPalette;

mod chat_defaults;
mod dictation;
mod editor;
mod terminal;
pub(super) use chat_defaults::chat_defaults_rows;
pub(in crate::view) use dictation::dictation_rows;
pub(in crate::view) use editor::editor_rows;
use editor::{font_stepper_controls, format_px, format_rows, value_stepper_controls};
pub(in crate::view) use terminal::terminal_rows;

#[cfg(test)]
mod tests {
    use super::format_rows;

    #[test]
    fn scrollback_row_counts_use_thousands_separators() {
        assert_eq!(format_rows(1000), "1,000");
        assert_eq!(format_rows(10_000), "10,000");
        assert_eq!(format_rows(1_234_567), "1,234,567");
        assert_eq!(format_rows(500), "500");
    }
}
