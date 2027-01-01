//! The editor pane and the value steppers.

use super::*;
use crate::view::theme::{LINE_H_BODY};
use crate::view::theme::{CONTROL_COMPACT};

pub(in crate::view) fn editor_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = editor_import_rows(state, cols, kp);
    rows.extend(file_rows(state, cols, kp));
    rows.extend(type_rows(state, cols, kp));
    rows.extend(diff_and_markdown_rows(state, cols, kp));
    rows
}

/// Opening and saving files.
fn file_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = opening_rows(state, cols, kp);
    rows.extend(saving_rows(state, cols, kp));
    rows
}

/// What opening a file shows.
fn opening_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let settings = state.settings();
    let prefs = state.settings_ui().prefs();
    vec![
        settings_group_marker("settings.opening_files"),
        anchored(
            state,
            kp,
            "open-files-side-panel",
            settings_switch_row(
                state,
                cols,
                "settings.open_files_in_side_panel",
                "settings.open_files_in_side_panel_desc",
                prefs.open_files_in_side_panel,
                &format!("{kp}settings.open_files_side_panel"),
                State::set_open_files_in_side_panel,
            ),
        ),
        anchored(
            state,
            kp,
            "turn-diffs",
            settings_switch_row(
                state,
                cols,
                "settings.show_turn_diffs",
                "settings_a.editor.turn_diffs_desc",
                state.turn_diffs_shown(),
                &format!("{kp}settings.turn_diffs"),
                State::set_turn_diffs_shown,
            ),
        ),
        anchored(
            state,
            kp,
            "remote-schemas",
            settings_switch_row(
                state,
                cols,
                "settings.remote_schemas",
                "settings.remote_schemas_desc",
                settings.remote_schemas,
                &format!("{kp}settings.remote_schemas"),
                State::set_remote_schemas,
            ),
        ),
    ]
}

/// What a save does to a file.
fn saving_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let settings = state.settings();
    let prefs = state.settings_ui().prefs();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let ms = prefs.auto_save_delay_ms();
    let delay_controls = value_stepper_controls(
        state,
        kp,
        "editor.auto-save-delay",
        tr_args("settings.value_ms", &[("value", Arg::Str(&ms.to_string()))]),
        |s| {
            s.step_auto_save_delay_ms(-(crate::state::AUTO_SAVE_DELAY_STEP as i32));
        },
        |s| {
            s.step_auto_save_delay_ms(crate::state::AUTO_SAVE_DELAY_STEP as i32);
        },
        "settings.decrease_auto_save_delay",
        "settings.increase_auto_save_delay",
    );
    let eol_choices = [
        (
            "settings.auto",
            "settings.eol.auto",
            crate::state::EditorEndOfLine::Auto,
        ),
        ("LF", "settings.eol.lf", crate::state::EditorEndOfLine::Lf),
        (
            "settings.crlf",
            "settings.eol.crlf",
            crate::state::EditorEndOfLine::Crlf,
        ),
    ];
    vec![
        settings_group_marker("settings.saving"),
        anchored(
            state,
            kp,
            "format-on-save",
            settings_switch_row(
                state,
                cols,
                "settings.format_on_save",
                "settings.run_the_project_formatter_on_manual_and_automatic_saves_off_by_d",
                settings.format_on_save,
                &format!("{kp}settings.format"),
                State::set_format_on_save,
            ),
        ),
        anchored(
            state,
            kp,
            "save-before-turn",
            settings_switch_row(
                state,
                cols,
                "editor_files.turn_save.setting",
                "editor_files.turn_save.setting_desc",
                state.pane_prefs().save_before_turn,
                &format!("{kp}settings.save_before_turn"),
                State::set_save_before_turn,
            ),
        ),
        anchored(
            state,
            kp,
            "final-newline",
            settings_switch_row(
                state,
                cols,
                "settings.insert_final_newline",
                "settings.end_non_empty_files_with_a_line_break_when_you_save_off",
                state.pane_prefs().final_newline,
                &format!("{kp}settings.final_newline"),
                State::set_final_newline,
            ),
        ),
        anchored(
            state,
            kp,
            "trim-trailing",
            settings_switch_row(
                state,
                cols,
                "settings.trim_trailing_whitespace",
                "settings.remove_spaces_and_tabs_at_the_end_of_each_line_when_you",
                state.pane_prefs().trim_trailing_whitespace,
                &format!("{kp}settings.trim_trailing"),
                State::set_trim_trailing_whitespace,
            ),
        ),
        anchored(
            state,
            kp,
            "line-endings",
            settings_toggle_row(
                state,
                small,
                "settings.line_endings",
                "settings.auto_keeps_existing_line_endings_lf_or_crlf_rewrites_them_on_save",
                &choice_options(prefs.editor_end_of_line, &eol_choices),
                kp,
                State::set_editor_end_of_line,
            ),
        ),
        anchored(
            state,
            kp,
            "auto-save",
            settings_switch_row(
                state,
                cols,
                "settings.general.auto_save",
                "settings.general.auto_save_desc",
                prefs.auto_save,
                &format!("{kp}settings.auto_save"),
                State::set_auto_save,
            ),
        ),
        anchored(
            state,
            kp,
            "auto-save-delay",
            settings_action_row(
                cols,
                "settings.auto_save_delay",
                "settings.how_long_the_editor_waits_after_your_last_edit_before_saving_automatic",
                delay_controls,
            ),
        ),
        // Untitled: the pane already says Editor.
    ]
}

/// Typography, keys and what the editor draws beside the text.
fn type_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = font_rows(state, cols, kp);
    rows.extend(typing_rows(state, cols, kp));
    rows
}

/// Family, size, weight, line height and ligatures.
fn font_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.settings_ui().prefs();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let font = prefs.editor_font_size();
    let font_controls = font_stepper_controls(
        state,
        kp,
        "editor.font",
        tr_args(
            "settings.value_px",
            &[("value", Arg::Str(&format_px(font)))],
        ),
        |s| s.step_editor_font_size(-1.0),
        |s| s.step_editor_font_size(1.0),
    );
    let weight = prefs.editor_font_weight();
    let weight_controls = value_stepper_controls(
        state,
        kp,
        "editor.weight",
        weight.to_string(),
        |s| s.step_editor_font_weight(-1),
        |s| s.step_editor_font_weight(1),
        "settings.decrease_font_weight",
        "settings.increase_font_weight",
    );
    let line_value = prefs.editor_line_height;
    let line_text = if line_value <= 0.0 {
        tr("settings.auto")
    } else if line_value >= 8.0 {
        tr_args(
            "settings.value_px",
            &[("value", Arg::Str(&format_px(line_value)))],
        )
    } else {
        tr_args(
            "settings.value_multiplier",
            &[("value", Arg::Str(&format!("{line_value:.1}")))],
        )
    };
    let line_controls = value_stepper_controls(
        state,
        kp,
        "editor.line-height",
        line_text,
        |s| s.step_editor_line_height(-1.0),
        |s| s.step_editor_line_height(1.0),
        "settings.decrease_line_height",
        "settings.increase_line_height",
    );
    let ligature_choices = [
        (
            "settings.off",
            "settings.ligatures.off",
            crate::state::EditorLigatures::Off,
        ),
        (
            "settings.auto",
            "settings.ligatures.auto",
            crate::state::EditorLigatures::Auto,
        ),
        (
            "settings.on",
            "settings.ligatures.on",
            crate::state::EditorLigatures::On,
        ),
    ];
    vec![
        settings_group_marker(""),
        family_row(state, small, kp),
        anchored(
            state,
            kp,
            "font-size",
            settings_action_row(
                cols,
                "settings.editor_font_size",
                "settings.text_size_of_the_file_viewer_and_editor",
                font_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "editor-font-weight",
            settings_action_row(
                cols,
                "settings.editor_font_weight",
                "settings.100_to_900_400_is_regular",
                weight_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "editor-line-height",
            settings_action_row(
                cols,
                "settings.editor_line_height",
                "settings.a_font_size_multiplier_pixels_from_8_up_or_auto",
                line_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "editor-ligatures",
            settings_toggle_row(
                state,
                small,
                "settings.editor_font_ligatures",
                "settings.shape_ligatures_such_as_and_in_editors_and_diffs",
                &choice_options(prefs.editor_ligatures, &ligature_choices),
                kp,
                State::set_editor_ligatures,
            ),
        ),
    ]
}

fn family_row(state: &State, small: SettingsCols, kp: &str) -> El {
    let prefs = state.settings_ui().prefs();
    let family_labels: Vec<String> = TerminalFontFamily::ALL
        .iter()
        .map(|family| {
            if *family == TerminalFontFamily::Default {
                tr("settings.same_as_terminal_font")
            } else {
                (*family).label().to_owned()
            }
        })
        .collect();
    let family_keys: Vec<String> = TerminalFontFamily::ALL
        .iter()
        .map(|family| format!("settings.editor-family.{}", family.id()))
        .collect();
    let family_options: Vec<(&str, &str, bool, TerminalFontFamily)> = TerminalFontFamily::ALL
        .iter()
        .enumerate()
        .map(|(index, family)| {
            (
                family_labels[index].as_str(),
                family_keys[index].as_str(),
                prefs.editor_font_family == *family,
                *family,
            )
        })
        .collect();
    anchored(
        state,
        kp,
        "editor-font-family",
        settings_select_row(
            state,
            small,
            "settings.editor_font_family",
            "settings.applies_to_editors_and_diffs_empty_follows_the_terminal_font",
            &family_options,
            "editor_font_family",
            kp,
            State::set_editor_font_family,
        ),
    )
}

/// Keys, wrapping, indentation and the gutter extras.
fn typing_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let settings = state.settings();
    let prefs = state.settings_ui().prefs();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    vec![
        anchored(
            state,
            kp,
            "vim",
            settings_toggle_row(
                state,
                cols,
                "settings.editor_keybindings",
                "settings.use_vim_motions_and_commands_in_editable_files_and_diffs",
                &choice_options(
                    settings.vim_mode,
                    &[
                        ("settings.default", "settings.vim.off", false),
                        ("settings.vim", "settings.vim.on", true),
                    ],
                ),
                kp,
                State::set_vim_mode,
            ),
        ),
        anchored(
            state,
            kp,
            "word-wrap",
            settings_switch_row(
                state,
                cols,
                "settings.wrap_lines_in_the_editor",
                "settings.wrap_long_lines_in_file_editors_instead_of_requiring_horizontal_scroll",
                prefs.word_wrap(),
                &format!("{kp}settings.wordwrap"),
                State::set_word_wrap,
            ),
        ),
        anchored(
            state,
            kp,
            "indent",
            settings_toggle_row(
                state,
                small,
                "settings.default_indentation",
                "settings.width_for_files_that_show_none_files_keep_the_indentation_they_a",
                &choice_options(
                    prefs.indent_width,
                    &[
                        ("settings.by_language", "settings.indent.auto", 0_u8),
                        ("2", "settings.indent.2", 2),
                        ("4", "settings.indent.4", 4),
                        ("8", "settings.indent.8", 8),
                    ],
                ),
                kp,
                State::set_indent_width,
            ),
        ),
        anchored(
            state,
            kp,
            "editor-minimap",
            settings_switch_row(
                state,
                cols,
                "settings.editor_minimap",
                "settings_a.editor.minimap_desc",
                prefs.editor_minimap,
                &format!("{kp}settings.editor_minimap"),
                State::set_editor_minimap,
            ),
        ),
        anchored(
            state,
            kp,
            "editor-inline-blame",
            settings_switch_row(
                state,
                cols,
                "settings.editor_inline_blame",
                "settings_a.editor.blame_desc",
                prefs.editor_inline_blame,
                &format!("{kp}settings.editor_inline_blame"),
                State::set_editor_inline_blame,
            ),
        ),
    ]
}

/// How diffs and Markdown files open.
fn diff_and_markdown_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.settings_ui().prefs();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let diff_choices = [
        (
            "chat.approval.inline",
            "settings.diff-view.inline",
            crate::state::DiffDefaultView::Inline,
        ),
        (
            "settings.side_by_side",
            "settings.diff-view.side-by-side",
            crate::state::DiffDefaultView::SideBySide,
        ),
    ];
    let markdown_choices = [
        (
            "inspector.viewer.source",
            "settings.markdown-view.source",
            crate::state::MarkdownDefaultView::Source,
        ),
        (
            "inspector.viewer.preview",
            "settings.markdown-view.preview",
            crate::state::MarkdownDefaultView::Preview,
        ),
        (
            "chat.approval.split",
            "settings.markdown-view.split",
            crate::state::MarkdownDefaultView::Split,
        ),
    ];
    vec![
        settings_group_marker("settings.diffs"),
        anchored(
            state,
            kp,
            "diff-default-view",
            settings_toggle_row(
                state,
                small,
                "settings.default_diff_view",
                "settings.layout_new_diffs_open_in_the_diff_header_toggle_still_switches_the_ope",
                &choice_options(prefs.diff_default_view, &diff_choices),
                kp,
                State::set_diff_default_view,
            ),
        ),
        anchored(
            state,
            kp,
            "diff-wrap",
            settings_toggle_row(
                state,
                small,
                "settings.wrap_lines_in_diffs",
                "settings.wrap_long_lines_in_new_diffs_instead_of_scrolling_sideways",
                &choice_options(
                    prefs.diff_wrap_lines,
                    &[
                        ("settings.off", "settings.diff-wrap.off", false),
                        ("settings.on", "settings.diff-wrap.on", true),
                    ],
                ),
                kp,
                State::set_diff_wrap_lines,
            ),
        ),
        anchored(
            state,
            kp,
            "diff-collapse",
            settings_toggle_row(
                state,
                small,
                "settings.collapse_unchanged_lines",
                "settings.show_the_whole_file_with_unchanged_regions_folded_in_new_diffs",
                &choice_options(
                    prefs.diff_collapse_unchanged,
                    &[
                        ("settings.off", "settings.diff-collapse.off", false),
                        ("settings.on", "settings.diff-collapse.on", true),
                    ],
                ),
                kp,
                State::set_diff_collapse_unchanged,
            ),
        ),
        anchored(
            state,
            kp,
            "diff-authorship",
            settings_toggle_row(
                state,
                small,
                "git.authorship.setting",
                "git.authorship.setting_hint",
                &choice_options(
                    prefs.diff_authorship,
                    &[
                        ("settings.off", "settings.diff-authorship.off", false),
                        ("settings.on", "settings.diff-authorship.on", true),
                    ],
                ),
                kp,
                State::set_diff_authorship,
            ),
        ),
        settings_group_marker("settings.markdown"),
        anchored(
            state,
            kp,
            "markdown-default-view",
            settings_toggle_row(
                state,
                small,
                "settings.default_markdown_view",
                "settings.how_markdown_files_open_in_the_viewer_the_header_toggle_still_switches",
                &choice_options(prefs.markdown_default_view, &markdown_choices),
                kp,
                State::set_markdown_default_view,
            ),
        ),
    ]
}

/// Offered only when an editor with settings is installed here.
pub(super) fn editor_import_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let editors = state.importable_editors();
    let preview = state.editor_preview();
    if editors.is_empty() && preview.is_none() {
        return Vec::new();
    }
    let mut rows = vec![settings_group_marker("platform_cli.editor_import.title")];
    for (index, source) in editors.iter().enumerate() {
        rows.push(settings_action_row(
            cols,
            &tr_args(
                "platform_cli.editor_import.from",
                &[("editor", Arg::Str(source.name))],
            ),
            "platform_cli.editor_import.desc",
            vec![action_button(
                state,
                kp,
                &format!("editor_import.{index}"),
                "platform_cli.transfer.preview",
                move |s| s.preview_editor_import(index),
            )],
        ));
    }
    let Some(preview) = preview else {
        return rows;
    };
    let mut lines: Vec<String> = preview
        .changes
        .iter()
        .map(|line| format!("{}: {}", line.name, line.value))
        .collect();
    if lines.is_empty() {
        lines.push(tr("platform_cli.editor_import.nothing"));
    }
    rows.extend(preview_lines(&lines, cols));
    if !preview.unmapped.is_empty() {
        let text = tr_args(
            "platform_cli.editor_import.unmapped",
            &[("list", Arg::Str(&preview.unmapped.join(", ")))],
        );
        rows.push(muted_line(text, cols.content_w - 32.0));
    }
    rows.push(settings_action_row(
        cols,
        "platform_cli.editor_import.confirm",
        "platform_cli.editor_import.confirm_desc",
        vec![
            action_button(
                state,
                kp,
                "editor_import.cancel",
                "platform_cli.transfer.cancel",
                State::cancel_editor_import,
            ),
            action_button(
                state,
                kp,
                "editor_import.apply",
                "platform_cli.transfer.apply",
                State::apply_editor_import,
            ),
        ],
    ));
    rows
}

pub(super) fn format_px(size: f32) -> String {
    if (size - size.round()).abs() < 0.01 {
        format!("{}", size.round() as i32)
    } else {
        format!("{size:.1}")
    }
}

pub(super) fn format_rows(rows: u32) -> String {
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

pub(super) fn font_stepper_controls(
    state: &State,
    kp: &str,
    id: &str,
    value: String,
    dec: fn(&mut State),
    inc: fn(&mut State),
) -> Vec<El> {
    value_stepper_controls(
        state,
        kp,
        id,
        value,
        dec,
        inc,
        "settings.decrease_font_size",
        "settings.increase_font_size",
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "one shared stepper builder for plain and font-size rows"
)]
pub(super) fn value_stepper_controls(
    state: &State,
    kp: &str,
    id: &str,
    value: String,
    dec: fn(&mut State),
    inc: fn(&mut State),
    dec_label: &str,
    inc_label: &str,
) -> Vec<El> {
    let tone = fg_text();
    let step = |suffix: &str, name: &str, icon: AppIcon, press: fn(&mut State)| {
        crate::view::settings::general::zoom_button(
            state,
            &format!("{kp}settings.{id}.{suffix}"),
            tr(name),
            icons::svg(icon),
            None,
            true,
            press,
        )
    };
    vec![
        step("down", dec_label, AppIcon::Minus, dec),
        row()
            .size(Size::Fixed(56.0), Size::Fixed(CONTROL_COMPACT))
            .center()
            .child(
                El::text(value, FS_BODY, tone)
                    .medium()
                    .size(Size::Fixed(54.0), Size::Fixed(LINE_H_BODY)),
            ),
        step("up", inc_label, AppIcon::Plus, inc),
    ]
}
