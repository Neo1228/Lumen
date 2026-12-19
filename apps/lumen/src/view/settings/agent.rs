//! Chat & agent, Editor and Terminal panes.

use lumen_provider::HarnessMode;

use crate::state::i18n::Arg;
use crate::state::{
    ApprovalMode, DictationEngine, DictationLanguage, PickerKind, SettingsField,
    TERMINAL_SCROLLBACK_CHOICES, TerminalFontFamily,
};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button, text_field};
use crate::view::settings::general::choice_options;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
    settings_picker_row, settings_select_row, settings_switch_row, settings_toggle_row,
};
use crate::view::theme::fg_text;
use lumen_terminal::terminal::TerminalPalette;

pub(super) fn agent_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let settings = state.settings();
    let model = format!("{} · {}", state.provider_label(), state.model_label());
    // The efforts the current model accepts (all of them when no model is selected).
    let efforts: Vec<lumen_provider::Effort> = state.selected_model().map_or_else(
        || lumen_provider::Effort::ALL.to_vec(),
        |spec| {
            lumen_provider::Effort::ALL
                .into_iter()
                .filter(|effort| spec.efforts.contains(effort))
                .collect()
        },
    );
    let rows = vec![
        settings_group_marker("settings.defaults"),
        anchored(
            state,
            kp,
            "model",
            settings_picker_row(
                state,
                cols,
                "settings.model",
                "settings.agent_model_hint",
                &model,
                &format!("{kp}settings.agent.model"),
                |s| {
                    s.set_picker(PickerKind::Models);
                },
            ),
        ),
        anchored(
            state,
            kp,
            "effort",
            settings_select_row(
                state,
                cols,
                "settings.reasoning_effort",
                "settings.agent_effort_hint",
                &choice_options(
                    settings.effort,
                    &efforts
                        .iter()
                        .map(|&effort| (effort.label(), effort.as_str(), effort))
                        .collect::<Vec<_>>(),
                ),
                "effort",
                kp,
                State::select_effort,
            ),
        ),
        anchored(
            state,
            kp,
            "mode",
            settings_toggle_row(
                state,
                cols,
                "settings.mode",
                "settings.plan_reads_build_edits_with_approval_full_runs_without_a_pause",
                &choice_options(
                    settings.mode,
                    &[
                        ("settings.plan", "settings.mode.plan", HarnessMode::Plan),
                        ("settings.build", "settings.mode.build", HarnessMode::Build),
                        ("settings.full", "settings.mode.full", HarnessMode::Full),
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
                "settings.approval_policy",
                "settings.how_mutating_build_mode_tools_are_approved",
                &choice_options(
                    settings.approval_mode,
                    &[
                        (
                            "settings.auto",
                            "settings.approval.auto",
                            ApprovalMode::Auto,
                        ),
                        ("settings.ask", "settings.approval.ask", ApprovalMode::Ask),
                        (
                            "settings.deny",
                            "settings.approval.deny",
                            ApprovalMode::Deny,
                        ),
                    ],
                ),
                kp,
                State::set_approval_mode,
            ),
        ),
    ];
    rows
}

fn dictation_engine_id(engine: DictationEngine) -> &'static str {
    match engine {
        DictationEngine::Auto => "settings.dictation_engine_auto",
        DictationEngine::Local => "settings.dictation_engine_local",
        DictationEngine::Endpoint => "settings.dictation_engine_endpoint",
    }
}

fn dictation_engine_key(engine: DictationEngine) -> &'static str {
    match engine {
        DictationEngine::Auto => "settings.dictation.engine.auto",
        DictationEngine::Local => "settings.dictation.engine.local",
        DictationEngine::Endpoint => "settings.dictation.engine.endpoint",
    }
}

fn dictation_language_id(language: DictationLanguage) -> (&'static str, &'static str) {
    match language {
        DictationLanguage::Auto => (
            "settings.dictation_lang_auto",
            "settings.dictation.lang.auto",
        ),
        DictationLanguage::En => ("settings.dictation_lang_en", "settings.dictation.lang.en"),
        DictationLanguage::Ko => ("settings.dictation_lang_ko", "settings.dictation.lang.ko"),
        DictationLanguage::Ja => ("settings.dictation_lang_ja", "settings.dictation.lang.ja"),
        DictationLanguage::Zh => ("settings.dictation_lang_zh", "settings.dictation.lang.zh"),
        DictationLanguage::Es => ("settings.dictation_lang_es", "settings.dictation.lang.es"),
        DictationLanguage::Fr => ("settings.dictation_lang_fr", "settings.dictation.lang.fr"),
        DictationLanguage::De => ("settings.dictation_lang_de", "settings.dictation.lang.de"),
    }
}

fn dictation_status_summary(state: &State) -> String {
    let backends = state.dictation_backends();
    if !backends.probed {
        return tr("settings.dictation_not_checked").to_string();
    }
    let names = backends.recorder_names().join(", ");
    let recorders = if names.is_empty() {
        tr("settings.dictation_recorders_none").to_string()
    } else {
        tr_args(
            "settings.dictation_recorders_arg0",
            &[("names", Arg::Str(&names))],
        )
    };
    let local = match (&backends.whisper, &backends.whisper_model) {
        (None, _) => tr("settings.dictation_local_none").to_string(),
        (Some(bin), None) => tr_args(
            "settings.dictation_local_no_model",
            &[("bin", Arg::Str(&file_name(bin)))],
        ),
        (Some(bin), Some(model)) if backends.whisper_model_exists => tr_args(
            "settings.dictation_local_ready",
            &[
                ("bin", Arg::Str(&file_name(bin))),
                ("model", Arg::Str(&file_name(model))),
            ],
        ),
        (Some(bin), Some(model)) => tr_args(
            "settings.dictation_local_model_missing",
            &[
                ("bin", Arg::Str(&file_name(bin))),
                ("path", Arg::Str(&model.to_string_lossy())),
            ],
        ),
    };
    let endpoint = if let Some(problem) = &backends.endpoint_problem {
        tr_args(
            "settings.dictation_endpoint_problem",
            &[("problem", Arg::Str(problem))],
        )
    } else if let Some(endpoint) = &backends.endpoint {
        if backends.endpoint_keys > 0 {
            tr_args(
                "settings.dictation_endpoint_ready",
                &[("endpoint", Arg::Str(endpoint))],
            )
        } else {
            tr_args(
                "settings.dictation_endpoint_no_key",
                &[("endpoint", Arg::Str(endpoint))],
            )
        }
    } else {
        tr("settings.dictation_not_checked").to_string()
    };
    format!("{recorders}\n{local}\n{endpoint}")
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

pub(super) fn dictation_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.settings_ui().prefs();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 66.0).max(80.0)
    } else {
        214.0 - 54.0
    };
    let summary = dictation_status_summary(state);
    let engine_choices: Vec<(&str, &str, DictationEngine)> = DictationEngine::ALL
        .iter()
        .map(|engine| {
            (
                dictation_engine_id(*engine),
                dictation_engine_key(*engine),
                *engine,
            )
        })
        .collect();
    let language_choices: Vec<(&str, &str, DictationLanguage)> = DictationLanguage::ALL
        .iter()
        .map(|language| {
            let (label, key) = dictation_language_id(*language);
            (label, key, *language)
        })
        .collect();
    let save_field = |field: SettingsField, label: &'static str, action: fn(&mut State, &str)| {
        action_button(
            state,
            kp,
            &format!("dictation.{label}"),
            "settings.apply",
            move |s| {
                let value = s.settings_ui().text(field).to_owned();
                action(s, &value);
            },
        )
    };
    vec![
        settings_group_marker("settings.voice_input"),
        anchored(
            state,
            kp,
            "dictation-status",
            settings_action_row(
                cols,
                "settings.dictation_backends",
                &summary,
                vec![action_button(
                    state,
                    kp,
                    "dictation.detect",
                    "settings.detect_again",
                    |s| s.refresh_dictation_backends(),
                )],
            ),
        ),
        anchored(
            state,
            kp,
            "dictation-engine",
            settings_toggle_row(
                state,
                cols,
                "settings.dictation_engine",
                "settings.dictation_engine_desc",
                &choice_options(prefs.dictation_engine, &engine_choices),
                kp,
                State::set_dictation_engine,
            ),
        ),
        anchored(
            state,
            kp,
            "dictation-language",
            settings_toggle_row(
                state,
                small,
                "settings.dictation_language",
                "settings.dictation_language_desc",
                &choice_options(prefs.dictation_language, &language_choices),
                kp,
                State::set_dictation_language,
            ),
        ),
        anchored(
            state,
            kp,
            "dictation-endpoint",
            settings_action_row(
                cols,
                "settings.dictation_endpoint",
                "settings.dictation_endpoint_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::DictationEndpoint,
                        "settings.dictation_endpoint_placeholder",
                        field_w,
                    ),
                    save_field(SettingsField::DictationEndpoint, "endpoint", |s, value| {
                        s.set_dictation_endpoint(value)
                    }),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "dictation-model",
            settings_action_row(
                cols,
                "settings.dictation_model",
                "settings.dictation_model_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::DictationModel,
                        "settings.dictation_model_placeholder",
                        field_w,
                    ),
                    save_field(SettingsField::DictationModel, "model", |s, value| {
                        s.set_dictation_model(value)
                    }),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "dictation-whisper-model",
            settings_action_row(
                cols,
                "settings.dictation_whisper_model",
                "settings.dictation_whisper_model_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::DictationWhisperModel,
                        "settings.dictation_whisper_model_placeholder",
                        field_w,
                    ),
                    save_field(
                        SettingsField::DictationWhisperModel,
                        "whisper",
                        |s, value| s.set_dictation_whisper_model(value),
                    ),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "dictation-privacy",
            settings_info_row(
                "settings.dictation_privacy_title",
                format!(
                    "{}\n{}",
                    tr("settings.dictation_privacy_note"),
                    tr("settings.dictation_permission_note")
                ),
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
        tr_args(
            "settings.value_px",
            &[("value", Arg::Str(&format_px(font)))],
        ),
        |s| s.step_editor_font_size(-1.0),
        |s| s.step_editor_font_size(1.0),
    );
    vec![
        settings_group_marker("settings.typography"),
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
            "word-wrap",
            settings_switch_row(
                state,
                cols,
                "settings.word_wrap",
                "settings.wrap_long_lines_off_scrolls_wide_lines_sideways",
                state.settings_ui().prefs().word_wrap(),
                &format!("{kp}settings.wordwrap"),
                State::set_word_wrap,
            ),
        ),
        settings_group_marker("settings.editing"),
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
            "indent",
            settings_toggle_row(
                state,
                small,
                "settings.default_indentation",
                "settings.width_for_files_that_show_none_files_keep_the_indentation_they_a",
                &choice_options(
                    state.settings_ui().prefs().indent_width,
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
        tr_args(
            "settings.value_px",
            &[("value", Arg::Str(&format_px(font)))],
        ),
        |s| s.step_terminal_font_size(-1.0),
        |s| s.step_terminal_font_size(1.0),
    );
    let line_px = state.settings_ui().prefs().terminal_row_height();
    let line_controls = value_stepper_controls(
        state,
        kp,
        "terminal.lineheight",
        tr_args(
            "settings.value_px",
            &[("value", Arg::Str(&format_px(line_px)))],
        ),
        |s| s.step_terminal_line_height(-1.0),
        |s| s.step_terminal_line_height(1.0),
        "settings.decrease_line_height",
        "settings.increase_line_height",
    );
    let family = state.settings_ui().prefs().terminal_font_family;
    let family_keys: Vec<String> = TerminalFontFamily::ALL
        .iter()
        .map(|family| format!("settings.fontfamily.{}", family.id()))
        .collect();
    let family_options: Vec<(&str, &str, bool, TerminalFontFamily)> = TerminalFontFamily::ALL
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            (
                choice.label(),
                family_keys[index].as_str(),
                family == *choice,
                *choice,
            )
        })
        .collect();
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
        settings_group_marker("settings.shell"),
        anchored(
            state,
            kp,
            "shell",
            settings_action_row(
                cols,
                "settings.shell",
                "settings.program_the_terminal_starts_empty_uses_your_account_s_shell",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::TerminalShell,
                        "settings.account_default",
                        field_w,
                    ),
                    action_button(state, kp, "terminal.shell.apply", "settings.apply", |s| {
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
                "settings.terminal_session",
                "settings.runs_an_interactive_shell_in_the_current_workspace",
                vec![
                    action_button(state, kp, "terminal.open", "settings.open", |s| {
                        s.open_terminal()
                    }),
                    action_button(state, kp, "terminal.restart", "settings.restart", |s| {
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
                "settings.terminal_font_size",
                "settings.text_size_of_the_terminal_grid",
                font_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "terminal-line-height",
            settings_action_row(
                cols,
                "settings.terminal_line_height",
                "settings.row_height_of_the_terminal_grid_in_pixels",
                line_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "terminal-font-family",
            settings_select_row(
                state,
                small,
                "settings.terminal_font_family",
                "settings.monospace_family_for_the_terminal_grid_missing_fonts_fall_back_t",
                &family_options,
                "terminal_font_family",
                kp,
                State::set_terminal_font_family,
            ),
        ),
        anchored(
            state,
            kp,
            "terminal-bell",
            settings_switch_row(
                state,
                cols,
                "settings.terminal_bell_notifications",
                "settings.notify_and_flash_the_pane_when_a_bell_rings_in_an_unfocused_term",
                state.settings_ui().prefs().notify_terminal_bell,
                &format!("{kp}settings.notify.bell"),
                State::set_notify_terminal_bell,
            ),
        ),
        anchored(
            state,
            kp,
            "terminal-palette",
            settings_select_row(
                state,
                small,
                "settings.terminal_palette",
                "settings.named_terminal_palette_for_background_text_and_the_sixteen_ansi",
                &palette_options,
                "terminal_palette",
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
                "settings.scrollback",
                "settings.rows_of_history_kept_for_each_terminal",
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
                "settings.copy_on_select",
                "settings.copy_selected_terminal_text_as_soon_as_the_mouse_is_released",
                &choice_options(
                    state.settings_ui().prefs().terminal_copy_on_select(),
                    &[
                        ("settings.off", "settings.copyonselect.off", false),
                        ("settings.on", "settings.copyonselect.on", true),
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
                "settings.import_colour_scheme",
                "settings.path_to_an_iterm2_itermcolors_alacritty_toml_yaml_ghostty_kitty",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::ColorSchemePath,
                        "settings.colour_scheme_file_path",
                        import_w,
                    ),
                    action_button(state, kp, "terminal.import", "settings.import", |s| {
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
fn value_stepper_controls(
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
    vec![
        named_button(state, kp, &format!("{id}.down"), "−", dec_label.into(), dec),
        row()
            .size(Size::Fixed(56.0), Size::Fixed(24.0))
            .center()
            .child(
                El::text(value, 13.0, tone)
                    .medium()
                    .size(Size::Fixed(54.0), Size::Fixed(20.0)),
            ),
        named_button(state, kp, &format!("{id}.up"), "+", inc_label.into(), inc),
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
