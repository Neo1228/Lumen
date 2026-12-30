//! Font, palette, theme import and bell rows of the terminal pane.

use super::*;

/// Font, line height, family, scrollback, palette and theme import.
pub(super) fn look_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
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
        settings_group_marker_desc("settings.appearance", "settings_a.terminal.look_desc"),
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
            "terminal-palette",
            settings_select_row(
                state,
                small,
                "settings.terminal_palette",
                "settings_a.terminal.palette_desc",
                &palette_options,
                "terminal_palette",
                kp,
                State::set_terminal_palette,
            ),
        ),
        import_scheme_row(state, cols, kp),
        settings_group_marker(""),
        anchored(
            state,
            kp,
            "terminal-themes",
            super::super::super::terminal_themes::terminal_theme_library_row(state, cols, kp),
        ),
    ]
}

/// A colour scheme file of another terminal, typed or picked.
pub(super) fn import_scheme_row(state: &State, cols: SettingsCols, kp: &str) -> El {
    let import_w = if cols.stacked {
        (cols.content_w - 16.0 - 152.0).max(80.0)
    } else {
        (cols.content_w - 24.0 - 152.0).clamp(120.0, 220.0)
    };
    anchored(
        state,
        kp,
        "terminal-import",
        settings_action_row(
            cols,
            "settings_a.terminal.import_color_scheme",
            "settings.path_to_an_iterm2_itermcolors_alacritty_toml_yaml_ghostty_kitty",
            vec![
                text_field(
                    state,
                    kp,
                    SettingsField::ColorSchemePath,
                    "settings_a.terminal.color_scheme_path",
                    import_w,
                ),
                action_button(
                    state,
                    kp,
                    "terminal.browse",
                    "a11y_i18n.settings.browse",
                    |s| {
                        s.pick_settings_file(SettingsField::ColorSchemePath);
                    },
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
    )
}

/// Notifications for the terminal bell.
pub(super) fn bell_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let scrollback_custom = state.terminal_scrollback_is_custom();
    let scrollback = state.settings_ui().prefs().terminal_scrollback();
    let mut scrollback_choices: Vec<(String, String, ScrollbackChoice)> =
        TERMINAL_SCROLLBACK_CHOICES
            .iter()
            .map(|&rows| {
                (
                    format_rows(rows),
                    format!("settings.scrollback.{rows}"),
                    ScrollbackChoice::Preset(rows),
                )
            })
            .collect();
    scrollback_choices.push((
        tr("settings_a.terminal.scrollback_custom"),
        "settings.scrollback.custom".to_owned(),
        ScrollbackChoice::Custom,
    ));
    let scrollback_options: Vec<(&str, &str, bool, ScrollbackChoice)> = scrollback_choices
        .iter()
        .map(|(label, key, choice)| {
            let selected = match choice {
                ScrollbackChoice::Custom => scrollback_custom,
                ScrollbackChoice::Preset(rows) => !scrollback_custom && scrollback == *rows,
            };
            (label.as_str(), key.as_str(), selected, *choice)
        })
        .collect();
    vec![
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
            "scrollback",
            scrollback_row(state, cols, kp, &scrollback_options, scrollback_custom),
        ),
    ]
}
