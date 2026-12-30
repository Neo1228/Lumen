//! The terminal pane.

use super::*;
use crate::view::theme::{Elevation, SPACE_MD, SPACE_SM, SPACE_XL};

pub(super) fn speed_label(x100: u16) -> String {
    if x100.is_multiple_of(100) {
        format!("{}x", x100 / 100)
    } else {
        format!("{:.2}x", f32::from(x100) / 100.0)
    }
}

/// One bordered scroll-speed card with a value pill, full-width track and thumb, and min/max labels.
#[allow(clippy::too_many_arguments)]
pub(super) fn scroll_mini_card(
    state: &State,
    kp: &str,
    id: &str,
    title: &str,
    desc: &str,
    value: u16,
    min: u16,
    max: u16,
    step: u16,
    which: u8,
    width: f32,
) -> El {
    let key = format!("{kp}settings.terminal.speed.{id}");
    let hovered = crate::view::widgets::is_hovered(state, &key);
    let inner_w = (width - 24.0).max(40.0);
    let desc_lines =
        crate::view::text::wrap_to_width(&tr(desc), 11.0, (inner_w - 62.0).max(8.0), false);
    let desc_h = desc_lines.len().max(1) as f32 * 16.0;
    let header_h = 20.0 + desc_h;
    let mut desc_col = col().size(Size::Grow(1.0), Size::Fixed(desc_h)).gap(0.0);
    for line in desc_lines {
        desc_col = desc_col.child(
            El::text(line, FS_TINY, crate::view::theme::muted())
                .size(Size::Grow(1.0), Size::Fixed(16.0)),
        );
    }
    let value_pill = row()
        .size(Size::Fixed(52.0), Size::Fixed(20.0))
        .radius(RADIUS_SM)
        .fill(crate::theme_tokens::fg_u8(ALPHA_ROW_HOVER))
        .border(t().border, 1.0)
        .center()
        .child(
            El::mono(speed_label(value), 11.0, fg_text())
                .size(Size::Fixed(44.0), Size::Fixed(16.0)),
        );
    let header = row()
        .size(Size::Grow(1.0), Size::Fixed(header_h))
        .align(Align::Start)
        .gap(SPACE_MD)
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(header_h))
                .gap(0.0)
                .child(
                    El::text(
                        crate::view::text::fit_text(
                            &tr(title),
                            12.0,
                            (inner_w - 62.0).max(8.0),
                            true,
                        ),
                        FS_SMALL,
                        fg_text(),
                    )
                    .medium()
                    .size(Size::Grow(1.0), Size::Fixed(20.0)),
                )
                .child(desc_col),
        )
        .child(value_pill);
    let track_h = 6.0_f32;
    let thumb = 16.0_f32;
    let inner_w = inner_w.round();
    let ratio = if max > min {
        f32::from(value.saturating_sub(min)) / f32::from(max - min)
    } else {
        0.0
    };
    let travel = (inner_w - thumb).max(0.0);
    let thumb_x = (ratio * travel).round().clamp(0.0, travel);
    let fill_w = (thumb_x + thumb / 2.0).max(track_h).round();
    let next = if value >= max {
        min
    } else {
        (value + step).min(max)
    };
    let track_color = if hovered {
        crate::theme_tokens::fg_u8(ALPHA_TINT)
    } else {
        crate::theme_tokens::fg_u8(ALPHA_SOFT)
    };
    let slider = row()
        .key(key)
        .role("slider")
        .label(tr(title))
        .focusable(true)
        .access(
            lumen_framework::AccessInfo::default()
                .with_value(speed_label(value))
                .with_numeric(
                    f64::from(value),
                    f64::from(min),
                    f64::from(max),
                    f64::from(step),
                ),
        )
        .size(Size::Fixed(inner_w), Size::Fixed(16.0))
        .on_press(move |s: &mut State| s.set_terminal_scroll_speed(which, next))
        .on_adjust(move |s: &mut State, dir: i32| s.step_terminal_scroll_speed(which, dir > 0))
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(track_h))
                .radius(track_h / 2.0)
                .fill(track_color)
                .absolute(0.0, (16.0 - track_h) / 2.0),
        )
        .child(
            row()
                .size(Size::Fixed(fill_w), Size::Fixed(track_h))
                .radius(track_h / 2.0)
                .fill(t().primary)
                .absolute(0.0, (16.0 - track_h) / 2.0),
        )
        .child(
            row()
                .size(Size::Fixed(thumb), Size::Fixed(thumb))
                .radius(thumb / 2.0)
                .fill(t().background)
                .border(t().primary, 1.5)
                .shadow(Elevation::Raised.shadow())
                .absolute(thumb_x, 0.0),
        );
    let min_label = speed_label(min);
    let max_label = speed_label(max);
    let range = row()
        .size(Size::Grow(1.0), Size::Fixed(14.0))
        .child(
            El::mono(min_label, 10.0, crate::view::theme::muted())
                .size(Size::Grow(1.0), Size::Fixed(14.0)),
        )
        .child(
            El::mono(max_label, 10.0, crate::view::theme::muted())
                .size(Size::Auto, Size::Fixed(14.0)),
        );
    let height = 24.0 + header_h + 12.0 + 16.0 + 4.0 + 14.0;
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(Edges::all(SPACE_XL))
        .gap(0.0)
        .radius(RADIUS_SM)
        .fill(crate::view::theme::over(
            wash(t().background, 128),
            t().card,
        ))
        .border(t().border, 1.0)
        .child(header)
        .child(row().size(Size::Grow(1.0), Size::Fixed(12.0)))
        .child(slider)
        .child(row().size(Size::Grow(1.0), Size::Fixed(4.0)))
        .child(range)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ScrollbackChoice {
    Preset(u32),
    Custom,
}

/// The reference rows, and the index where the Shell group ends.
pub(super) fn terminal_reference_rows(
    state: &State,
    cols: SettingsCols,
    kp: &str,
) -> (Vec<El>, usize) {
    let mut rows = shell_rows(state, cols, kp);
    let shell_end = rows.len();
    rows.extend(rendering_rows(state, cols, kp));
    rows.extend(floating_rows(state, cols, kp));
    rows.extend(interaction_rows(state, cols, kp));
    rows.extend(session_rows(state, cols, kp));
    (rows, shell_end)
}

/// The shell new panes open.
fn shell_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let shell_custom = prefs.terminal_shell_mode == "custom";
    let shell_w = if cols.stacked {
        (cols.content_w - 8.0).max(120.0)
    } else {
        232.0
    };
    let mut rows: Vec<El> = Vec::new();
    rows.push(settings_group_marker_desc(
        "settings.terminal_shell",
        "settings.choose_what_lumen_opens_for_new_local_terminal_panes",
    ));
    rows.push(anchored(
        state,
        kp,
        "shell",
        bare_segment_row(
            state,
            cols,
            "settings.terminal_shell",
            &[
                (
                    "settings.system_shell_bin_zsh",
                    "settings.term.shell.system",
                    !shell_custom,
                    0_u8,
                ),
                (
                    "settings.custom_shell",
                    "settings.term.shell.custom",
                    shell_custom,
                    1_u8,
                ),
            ],
            kp,
            |s, index| s.set_terminal_shell_mode(index == 1),
        ),
    ));
    if shell_custom {
        rows.push(anchored(
            state,
            kp,
            "shell-custom",
            settings_action_row(
                cols,
                "settings.custom_shell",
                "settings.enter_a_name_on_path_or_an_executable_path_lumen",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::TerminalShell,
                        "settings.fish_nu_or_bin_zsh",
                        shell_w,
                    ),
                    action_button(state, kp, "terminal.shell.apply", "git.stash.apply", |s| {
                        let shell = s
                            .settings_ui()
                            .text(SettingsField::TerminalShell)
                            .to_owned();
                        s.set_terminal_shell(&shell);
                    }),
                ],
            ),
        ));
    }
    rows.push(settings_switch_row(
        state,
        cols,
        "settings_a.terminal.shell_integration",
        "settings_a.terminal.shell_integration_desc",
        state.settings_ui().prefs().terminal_shell_integration,
        &format!("{kp}settings.term.shell_integration"),
        State::set_terminal_shell_integration,
    ));
    rows
}

/// How the grid is painted.
fn rendering_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let small = SettingsCols {
        small: false,
        ..cols
    };
    let mut rows: Vec<El> = Vec::new();
    rows.push(settings_group_marker_desc(
        "settings.rendering",
        "settings.terminal_renderer_behavior_for_live_panes_and_new_panes",
    ));
    // No GPU-acceleration choice: the grid is always painted by the native renderer, so there is
    // no WebGL/DOM split to pick between.
    rows.push(settings_toggle_row(
        state,
        small,
        "settings.color_contrast",
        "settings.balances_readability_with_your_terminal_theme",
        &[
            (
                "settings.automatic",
                "settings.term.contrast.auto",
                prefs.terminal_contrast == 0,
                0_u8,
            ),
            (
                "settings.off",
                "settings.term.contrast.off",
                prefs.terminal_contrast == 1,
                1_u8,
            ),
            (
                "settings.custom",
                "settings.term.contrast.custom",
                prefs.terminal_contrast == 2,
                2_u8,
            ),
        ],
        kp,
        State::set_terminal_contrast,
    ));
    rows.push(taller(
        settings_switch_row(
            state,
            cols,
            "settings.bold_text_in_bright_colors",
            "settings.use_brighter_versions_of_the_eight_base_ansi_colors_for",
            prefs.terminal_bold_bright,
            &format!("{kp}settings.term.bold_bright"),
            State::set_terminal_bold_bright,
        ),
        15.0,
    ));
    rows.push(taller(
        settings_switch_row(
            state,
            cols,
            "settings.inline_images",
            "settings.display_sixel_iterm2_iip_and_kitty_graphics_in_terminals",
            prefs.terminal_inline_images,
            &format!("{kp}settings.term.inline_images"),
            State::set_terminal_inline_images,
        ),
        15.0,
    ));
    rows.push(taller(
        settings_switch_row(
            state,
            cols,
            "settings.image_previews_in_pane_headers",
            "settings.show_recent_local_images_you_paste_or_drop",
            prefs.terminal_image_previews,
            &format!("{kp}settings.term.image_previews"),
            State::set_terminal_image_previews,
        ),
        15.0,
    ));
    rows
}

/// The floating terminal.
fn floating_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let mut rows: Vec<El> = Vec::new();
    rows.push(settings_group_marker_desc(
        "terminal_browser.floating.group",
        "terminal_browser.floating.group_desc",
    ));
    rows.push(taller(
        settings_switch_row(
            state,
            cols,
            "terminal_browser.floating.enabled",
            "terminal_browser.floating.enabled_desc",
            prefs.floating_terminal_enabled,
            &format!("{kp}settings.term.floating_enabled"),
            State::set_floating_terminal_enabled,
        ),
        15.0,
    ));
    rows.push(taller(
        settings_switch_row(
            state,
            cols,
            "terminal_browser.floating.status_button",
            "terminal_browser.floating.status_button_desc",
            prefs.floating_terminal_status_button,
            &format!("{kp}settings.term.floating_status_button"),
            State::set_floating_terminal_status_button,
        ),
        15.0,
    ));
    rows
}

/// Scrolling, clipboard and remote typing.
fn interaction_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let small = SettingsCols {
        small: false,
        ..cols
    };
    let mut rows: Vec<El> = Vec::new();
    rows.push(settings_group_marker_desc(
        "settings.terminal_interaction",
        "settings.scrolling_mouse_and_clipboard_behavior_for_terminal_panes",
    ));
    rows.push(settings_action_row(
        cols,
        "settings.scroll_speed",
        "settings_a.terminal.scroll_speed_desc",
        vec![action_button(
            state,
            kp,
            "terminal.speed.reset",
            "history.reset",
            |s| {
                s.reset_terminal_scroll_speed();
            },
        )],
    ));
    rows.push(scroll_speed_cards(state, cols, kp));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.scroll_to_bottom_on_input",
        "settings_a.terminal.scroll_input_desc",
        prefs.terminal_scroll_on_input,
        &format!("{kp}settings.term.scroll_input"),
        State::set_terminal_scroll_on_input,
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.right_click_to_paste",
        "settings.right_click_pastes_the_clipboard_off_opens_the_context",
        prefs.terminal_right_click_paste,
        &format!("{kp}settings.term.right_click_paste"),
        State::set_terminal_right_click_paste,
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.focus_follows_mouse",
        "settings_a.terminal.focus_desc",
        prefs.terminal_focus_follows_mouse,
        &format!("{kp}settings.term.focus_follows_mouse"),
        State::set_terminal_focus_follows_mouse,
    ));
    rows.push(settings_toggle_row(
        state,
        small,
        "settings.copy_on_select",
        "settings.copy_selected_text_in_terminals_as_soon_as_you_release",
        &[
            (
                "settings.off",
                "settings.copyonselect.off",
                !state.settings_ui().prefs().terminal_copy_on_select(),
                false,
            ),
            (
                "settings.on",
                "settings.copyonselect.on",
                state.settings_ui().prefs().terminal_copy_on_select(),
                true,
            ),
        ],
        kp,
        State::set_terminal_copy_on_select,
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.trim_indentation_on_copy",
        "settings.remove_only_the_shared_leading_spaces_when_copying",
        prefs.terminal_trim_indent_copy,
        &format!("{kp}settings.term.trim_indent"),
        State::set_terminal_trim_indent_copy,
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.allow_clipboard_writes_osc_52",
        "settings_a.terminal.osc52_desc",
        prefs.terminal_allow_osc52,
        &format!("{kp}settings.term.osc52"),
        State::set_terminal_allow_osc52,
    ));
    rows.extend(predict_rows(state, cols, kp));
    rows
}

/// How typed text is shown before a remote host echoes it.
fn predict_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let small = SettingsCols {
        small: false,
        ..cols
    };
    let mut rows: Vec<El> = Vec::new();
    rows.push(settings_toggle_row(
        state,
        small,
        "settings.predict_typing_in_remote_terminals",
        "settings_a.terminal.predictive_desc",
        &[
            (
                "settings.off",
                "settings.term.predict.off",
                prefs.terminal_predict_remote == 0,
                0_u8,
            ),
            (
                "settings.auto",
                "settings.term.predict.auto",
                prefs.terminal_predict_remote == 1,
                1_u8,
            ),
            (
                "settings.always",
                "settings.term.predict.always",
                prefs.terminal_predict_remote == 2,
                2_u8,
            ),
        ],
        kp,
        State::set_terminal_predict_remote,
    ));
    rows.push(settings_toggle_row(
        state,
        small,
        "settings.predicted_text_style",
        "settings.style_typed_text_until_the_remote_host_confirms_it",
        &[
            (
                "settings.underline",
                "settings.term.predictstyle.underline",
                prefs.terminal_predicted_style == 0,
                0_u8,
            ),
            (
                "settings.dim",
                "settings.term.predictstyle.dim",
                prefs.terminal_predicted_style == 1,
                1_u8,
            ),
            (
                "overlay.details.color_none",
                "settings.term.predictstyle.none",
                prefs.terminal_predicted_style == 2,
                2_u8,
            ),
        ],
        kp,
        State::set_terminal_predicted_style,
    ));
    rows
}

/// Restarting the session, and the advanced switches.
fn session_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let small = SettingsCols {
        small: false,
        ..cols
    };
    let mut rows: Vec<El> = Vec::new();
    rows.push(settings_group_marker_desc(
        "settings.manage_sessions",
        "settings.restart_the_terminal_session_or_open_a_new_one_when_a_pane_stops_respo",
    ));
    rows.push(anchored(
        state,
        kp,
        "terminal",
        settings_action_row(
            cols,
            "settings.terminal_session",
            "settings.runs_an_interactive_shell_in_the_current_workspace",
            vec![
                action_button(state, kp, "terminal.open", "addrepo.open.button", |s| {
                    s.open_terminal()
                }),
                action_button(state, kp, "terminal.restart", "settings.restart", |s| {
                    s.terminal_restart()
                }),
            ],
        ),
    ));
    rows.push(settings_group_marker_desc(
        "settings.advanced",
        "settings_a.terminal.advanced_desc",
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.save_shell_history_by_workspace",
        "settings.applies_to_new_bash_zsh_and_fish_sessions_in_this",
        prefs.terminal_save_history,
        &format!("{kp}settings.term.save_history"),
        State::set_terminal_save_history,
    ));
    // Only Mac keyboards have an Option key that can also type characters.
    if cfg!(target_os = "macos") {
        rows.push(settings_toggle_row(
            state,
            small,
            "settings.option_as_alt",
            "settings_a.terminal.option_as_alt_desc",
            &[
                (
                    "settings.auto",
                    "settings.term.alt.auto",
                    prefs.terminal_option_as_alt == 0,
                    0_u8,
                ),
                (
                    "settings.left",
                    "settings.term.alt.left",
                    prefs.terminal_option_as_alt == 1,
                    1_u8,
                ),
                (
                    "settings.right",
                    "settings.term.alt.right",
                    prefs.terminal_option_as_alt == 2,
                    2_u8,
                ),
                (
                    "settings.off",
                    "settings.term.alt.off",
                    prefs.terminal_option_as_alt == 3,
                    3_u8,
                ),
            ],
            kp,
            State::set_terminal_option_as_alt,
        ));
    }
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.jis_yen_to_backslash",
        "settings.pressing_the_jis_yen_key_sends_a_backslash_instead",
        prefs.terminal_jis_yen,
        &format!("{kp}settings.term.jis_yen"),
        State::set_terminal_jis_yen,
    ));
    rows
}

/// The two wheel multipliers side by side.
fn scroll_speed_cards(state: &State, cols: SettingsCols, kp: &str) -> El {
    let prefs = state.pane_prefs();
    let gap = 12.0;
    let card_w = ((cols.content_w - gap) / 2.0).floor().max(120.0);
    let card_heights = [
        scroll_mini_card(
            state,
            kp,
            "normal",
            "settings.normal",
            "settings.scrollback_wheel_multiplier",
            prefs.terminal_scroll_normal_x100,
            50,
            300,
            5,
            0,
            card_w,
        ),
        scroll_mini_card(
            state,
            kp,
            "tui",
            "settings.tui",
            "settings.discrete_wheel_reports_for_full_screen_terminal_apps",
            prefs.terminal_scroll_tui_x100,
            100,
            1000,
            100,
            2,
            card_w,
        ),
    ];
    let card_h = card_heights
        .iter()
        .filter_map(|card| match card.style.height {
            Size::Fixed(h) => Some(h),
            _ => None,
        })
        .fold(0.0_f32, f32::max);
    row()
        .size(Size::Grow(1.0), Size::Fixed(card_h))
        .align(Align::Start)
        .justify(Justify::Start)
        .gap(gap)
        // The pair stays level: the shorter card takes the taller one's height.
        .children(card_heights.map(|mut card| {
            card.style.height = Size::Fixed(card_h);
            card
        }))
}

pub(in crate::view) fn terminal_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let (mut rows, shell_end) = terminal_reference_rows(state, cols, kp);
    let (look, advanced) = terminal_rows_existing(state, cols, kp);
    // Reference order: Terminal shell, Rendering/Appearance (typography, palette, theme library),
    // Interaction, Sessions, Advanced.
    let tail = rows.split_off(shell_end);
    rows.extend(look);
    rows.extend(tail);
    rows.extend(advanced);
    rows
}

pub(super) fn terminal_rows_existing(
    state: &State,
    cols: SettingsCols,
    kp: &str,
) -> (Vec<El>, Vec<El>) {
    (look_rows(state, cols, kp), bell_rows(state, cols, kp))
}

/// Font, line height, family, scrollback, palette and theme import.
fn look_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
            super::super::terminal_themes::terminal_theme_library_row(state, cols, kp),
        ),
    ]
}

/// A colour scheme file of another terminal, typed or picked.
fn import_scheme_row(state: &State, cols: SettingsCols, kp: &str) -> El {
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
fn bell_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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

pub(super) fn scrollback_row(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    options: &[(&str, &str, bool, ScrollbackChoice)],
    custom: bool,
) -> El {
    let title = tr("settings_a.terminal.scrollback_title");
    let max_w = (cols.content_w - 8.0).max(140.0);
    let group_w = crate::view::widgets::segment_group_natural_width(options, true).min(max_w);
    let group_h = crate::view::widgets::segment_group_height(options, group_w, true);
    let mut control = crate::view::widgets::segment_group(
        state,
        title.as_str(),
        options,
        group_w,
        &format!("{kp}settings.scrollback"),
        true,
        |s: &mut State, choice: ScrollbackChoice| match choice {
            ScrollbackChoice::Custom => s.set_terminal_scrollback_custom(true),
            ScrollbackChoice::Preset(rows) => {
                if s.pane_prefs().terminal_scrollback_custom {
                    s.set_terminal_scrollback_custom(false);
                }
                s.set_terminal_scrollback(rows);
            }
        },
    );
    if custom {
        let field_w = if cols.stacked {
            (cols.content_w - 8.0).min(180.0)
        } else {
            140.0
        };
        control = col()
            .size(
                Size::Fixed(group_w.max(field_w)),
                Size::Fixed(group_h + 6.0 + 36.0),
            )
            .gap(SPACE_SM)
            .child(control)
            .child(text_field(
                state,
                kp,
                SettingsField::TerminalScrollback,
                "5000",
                field_w,
            ));
    }
    settings_action_row(
        cols,
        "settings_a.terminal.scrollback_title",
        "settings_a.terminal.scrollback_desc",
        vec![control],
    )
}
