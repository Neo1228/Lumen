//! Chat & agent, Editor and Terminal panes.

use lumen_provider::HarnessMode;

use crate::state::{ApprovalMode, PickerKind, SettingsField, TERMINAL_SCROLLBACK_CHOICES};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button, text_field};
use crate::view::settings::general::choice_options;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_switch_row,
    settings_toggle_row,
};
use crate::view::text::fit_text;
use crate::view::theme::{FS_LABEL, fg_text};
use lumen_terminal::terminal::TerminalPalette;

pub(super) fn agent_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let settings = state.settings();
    let model = format!("{} · {}", state.provider_label(), state.model_label());
    vec![
        settings_group_marker("Defaults"),
        anchored(
            state,
            kp,
            "model",
            settings_action_row(
                cols,
                "Model",
                &fit_text(&model, FS_LABEL, (cols.content_w - 160.0).max(80.0), false),
                vec![action_button(state, kp, "agent.model", "Change", |s| {
                    s.set_picker(PickerKind::Models);
                })],
            ),
        ),
        anchored(
            state,
            kp,
            "effort",
            settings_action_row(
                cols,
                "Reasoning effort",
                settings.effort.label(),
                vec![action_button(state, kp, "agent.effort", "Change", |s| {
                    s.set_picker(PickerKind::Efforts);
                })],
            ),
        ),
        anchored(
            state,
            kp,
            "mode",
            settings_toggle_row(
                state,
                cols,
                "Mode",
                "Plan reads, Build edits with approval, Full runs without a pause.",
                &choice_options(
                    settings.mode,
                    &[
                        ("Plan", "settings.mode.plan", HarnessMode::Plan),
                        ("Build", "settings.mode.build", HarnessMode::Build),
                        ("Full", "settings.mode.full", HarnessMode::Full),
                    ],
                ),
                kp,
                State::select_mode,
            ),
        ),
        anchored(
            state,
            kp,
            "approval",
            settings_toggle_row(
                state,
                cols,
                "Approval policy",
                "How mutating Build-mode tools are approved.",
                &choice_options(
                    settings.approval_mode,
                    &[
                        ("Auto", "settings.approval.auto", ApprovalMode::Auto),
                        ("Ask", "settings.approval.ask", ApprovalMode::Ask),
                        ("Deny", "settings.approval.deny", ApprovalMode::Deny),
                    ],
                ),
                kp,
                State::set_approval_mode,
            ),
        ),
    ]
}

pub(super) fn editor_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let settings = state.settings();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let font = state.settings_ui().prefs().editor_font_size();
    let font_controls = font_stepper_controls(
        state,
        kp,
        "editor.font",
        format!("{} px", format_px(font)),
        |s| s.step_editor_font_size(-1.0),
        |s| s.step_editor_font_size(1.0),
    );
    vec![
        settings_group_marker("Typography"),
        anchored(
            state,
            kp,
            "font-size",
            settings_action_row(
                cols,
                "Editor font size",
                "Text size of the file viewer and editor.",
                font_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "word-wrap",
            settings_switch_row(
                state,
                cols,
                "Word wrap",
                "Wrap long lines. Off scrolls wide lines sideways.",
                state.settings_ui().prefs().word_wrap(),
                &format!("{kp}settings.wordwrap"),
                State::set_word_wrap,
            ),
        ),
        settings_group_marker("Editing"),
        anchored(
            state,
            kp,
            "vim",
            settings_toggle_row(
                state,
                cols,
                "Editor keybindings",
                "Use Vim motions and commands in editable files and diffs.",
                &choice_options(
                    settings.vim_mode,
                    &[
                        ("Default", "settings.vim.off", false),
                        ("Vim", "settings.vim.on", true),
                    ],
                ),
                kp,
                State::set_vim_mode,
            ),
        ),
        anchored(
            state,
            kp,
            "format-on-save",
            settings_switch_row(
                state,
                cols,
                "Format on save",
                "Run the project formatter on manual and automatic saves. Off by default.",
                settings.format_on_save,
                &format!("{kp}settings.format"),
                State::set_format_on_save,
            ),
        ),
        anchored(
            state,
            kp,
            "indent",
            settings_toggle_row(
                state,
                small,
                "Default indentation",
                "Width for files that show none. Files keep the indentation they already use.",
                &choice_options(
                    state.settings_ui().prefs().indent_width,
                    &[
                        ("By language", "settings.indent.auto", 0_u8),
                        ("2", "settings.indent.2", 2),
                        ("4", "settings.indent.4", 4),
                        ("8", "settings.indent.8", 8),
                    ],
                ),
                kp,
                State::set_indent_width,
            ),
        ),
    ]
}

pub(super) fn terminal_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 66.0).max(80.0)
    } else {
        214.0 - 54.0
    };
    let font = state.settings_ui().prefs().terminal_font_size();
    let font_controls = font_stepper_controls(
        state,
        kp,
        "terminal.font",
        format!("{} px", format_px(font)),
        |s| s.step_terminal_font_size(-1.0),
        |s| s.step_terminal_font_size(1.0),
    );
    let import_w = if cols.stacked {
        (cols.content_w - 8.0 - 76.0).max(80.0)
    } else {
        (cols.content_w - 16.0 - 76.0).clamp(120.0, 300.0)
    };
    let scrollback = state.settings_ui().prefs().terminal_scrollback();
    let scrollback_choices: Vec<(String, String, u32)> = TERMINAL_SCROLLBACK_CHOICES
        .iter()
        .map(|&rows| {
            (
                format_rows(rows),
                format!("settings.scrollback.{rows}"),
                rows,
            )
        })
        .collect();
    let scrollback_options: Vec<(&str, &str, bool, u32)> = scrollback_choices
        .iter()
        .map(|(label, key, rows)| (label.as_str(), key.as_str(), scrollback == *rows, *rows))
        .collect();
    let palette = state.settings_ui().prefs().terminal_palette();
    let palette_keys: Vec<String> = TerminalPalette::ALL
        .iter()
        .map(|p| format!("settings.palette.{}", p.id()))
        .collect();
    let palette_options: Vec<(&str, &str, bool, TerminalPalette)> = TerminalPalette::ALL
        .iter()
        .enumerate()
        .map(|(index, palette_choice)| {
            (
                palette_choice.label(),
                palette_keys[index].as_str(),
                palette == *palette_choice,
                *palette_choice,
            )
        })
        .collect();
    vec![
        settings_group_marker("Shell"),
        anchored(
            state,
            kp,
            "shell",
            settings_action_row(
                cols,
                "Shell",
                "Program the terminal starts. Empty uses your account's shell.",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::TerminalShell,
                        "Account default",
                        field_w,
                    ),
                    action_button(state, kp, "terminal.shell.apply", "Apply", |s| {
                        let shell = s
                            .settings_ui()
                            .text(SettingsField::TerminalShell)
                            .to_owned();
                        s.set_terminal_shell(&shell);
                    }),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "terminal",
            settings_action_row(
                cols,
                "Terminal session",
                "Runs an interactive shell in the current workspace.",
                vec![
                    action_button(state, kp, "terminal.open", "Open", |s| s.open_terminal()),
                    action_button(state, kp, "terminal.restart", "Restart", |s| {
                        s.terminal_restart();
                    }),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "terminal-font",
            settings_action_row(
                cols,
                "Terminal font size",
                "Text size of the terminal grid.",
                font_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "terminal-palette",
            settings_toggle_row(
                state,
                small,
                "Terminal palette",
                "Named terminal palette for background, text and the sixteen ANSI colours.",
                &palette_options,
                kp,
                State::set_terminal_palette,
            ),
        ),
        anchored(
            state,
            kp,
            "scrollback",
            settings_toggle_row(
                state,
                small,
                "Scrollback",
                "Rows of history kept for each terminal.",
                &scrollback_options,
                kp,
                State::set_terminal_scrollback,
            ),
        ),
        anchored(
            state,
            kp,
            "copy-on-select",
            settings_toggle_row(
                state,
                small,
                "Copy on select",
                "Copy selected terminal text as soon as the mouse is released.",
                &choice_options(
                    state.settings_ui().prefs().terminal_copy_on_select(),
                    &[
                        ("Off", "settings.copyonselect.off", false),
                        ("On", "settings.copyonselect.on", true),
                    ],
                ),
                kp,
                State::set_terminal_copy_on_select,
            ),
        ),
        anchored(
            state,
            kp,
            "terminal-import",
            settings_action_row(
                cols,
                "Import colour scheme",
                "Path to an iTerm2 .itermcolors, Alacritty TOML/YAML, Ghostty, Kitty or Lumen JSON file.",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::ColorSchemePath,
                        "Colour-scheme file path",
                        import_w,
                    ),
                    action_button(state, kp, "terminal.import", "Import", |s| {
                        let path = s
                            .settings_ui()
                            .text(SettingsField::ColorSchemePath)
                            .to_owned();
                        s.import_color_scheme(&path);
                    }),
                ],
            ),
        ),
    ]
}

fn format_px(size: f32) -> String {
    if (size - size.round()).abs() < 0.01 {
        format!("{}", size.round() as i32)
    } else {
        format!("{size:.1}")
    }
}

fn format_rows(rows: u32) -> String {
    let digits = rows.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn font_stepper_controls(
    state: &State,
    kp: &str,
    id: &str,
    value: String,
    dec: fn(&mut State),
    inc: fn(&mut State),
) -> Vec<El> {
    let tone = fg_text();
    vec![
        named_button(
            state,
            kp,
            &format!("{id}.down"),
            "−",
            "Decrease font size".into(),
            dec,
        ),
        row()
            .size(Size::Fixed(56.0), Size::Fixed(24.0))
            .center()
            .child(
                El::text(value, 13.0, tone)
                    .medium()
                    .size(Size::Fixed(54.0), Size::Fixed(20.0)),
            ),
        named_button(
            state,
            kp,
            &format!("{id}.up"),
            "+",
            "Increase font size".into(),
            inc,
        ),
    ]
}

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
