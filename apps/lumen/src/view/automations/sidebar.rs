//! The settings column of the editor dialog.

use super::*;
use crate::view::theme::ICON_SM;
use crate::view::theme::{SPACE_2XL, SPACE_MD, SPACE_XS};

pub(super) fn editor_sidebar(state: &State, width: f32, height: f32) -> El {
    let Some(draft) = state.automation_editor() else {
        return row().size(Size::Fixed(width), Size::Fixed(height));
    };
    let inner = width - 36.0;
    let mut rows: Vec<El> = Vec::new();
    rows.extend(workspace_mode_rows(state, draft.fresh_worktree, inner));
    rows.push(hairline(divider(), 1.0));
    rows.extend(preset_rows(state, draft.preset, inner));
    rows.extend(time_rows(
        state,
        draft.preset,
        (&draft.custom, &draft.time, draft.field),
        inner,
    ));
    if draft.preset == AutomationPreset::Weekly {
        rows.extend(weekday_rows(state, draft.weekday, inner));
    }
    rows.extend(timezone_rows(state, &draft.timezone, inner));
    rows.extend(catchup_rows(state, draft.catchup, inner));
    // Live schedule preview.
    let schedule_text = schedule_summary(&draft.schedule_text());
    rows.push(hairline(divider(), 1.0));
    rows.push(wrapped_text(&schedule_text, FS_TINY, dim(), inner, 16.0).0);

    col()
        .key("automations.editor.sidebar")
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(SPACE_2XL, SPACE_2XL, SPACE_2XL, SPACE_2XL))
        .gap(SPACE_MD)
        .children(rows)
}

/// Run in the existing workspace or in a fresh worktree.
fn workspace_mode_rows(state: &State, fresh: bool, inner: f32) -> Vec<El> {
    let mut rows: Vec<El> = Vec::new();
    // Workspace mode (Existing workspace vs New run / fresh worktree per run).
    let existing_w = (inner - 8.0) / 2.0;
    rows.push(fixed_label_semibold(
        &tr("automations.editor.workspace_mode"),
        FS_SMALL,
        fg_text(),
        17.0,
    ));
    rows.push(
        row()
            .key("automations.editor.workspace_mode")
            .role("group")
            .label(tr("automations.editor.workspace_mode"))
            .size(Size::Fixed(inner), Size::Fixed(32.0))
            .gap(SPACE_XS)
            .child(
                checkable_button(
                    state,
                    &tr("automations.editor.mode.existing"),
                    "automations.editor.mode.existing",
                    !fresh,
                    existing_w,
                )
                .role("radio")
                .on_press(|s: &mut State| s.automation_editor_set_fresh_worktree(false)),
            )
            .child(
                checkable_button(
                    state,
                    &tr("automations.editor.mode.new_run"),
                    "automations.editor.mode.new_run",
                    fresh,
                    existing_w,
                )
                .role("radio")
                .on_press(|s: &mut State| s.automation_editor_set_fresh_worktree(true)),
            ),
    );
    let option_w = inner - 24.0;
    let option_lines = wrap_to_width(
        &tr("automations.editor.fresh_worktree_option"),
        FS_SMALL,
        option_w,
        true,
    );
    let option_h = option_lines.len().max(1) as f32 * 17.0;
    let mut option = col()
        .size(Size::Fixed(option_w), Size::Fixed(option_h))
        .gap(0.0);
    for line in option_lines {
        option = option.child(fixed_label_medium(&line, FS_SMALL, fg_text(), 17.0));
    }
    rows.push(
        crate::view::widgets::press::Pressable::new(
            "automations.editor.fresh_worktree",
            tr("automations.editor.fresh_worktree"),
        )
        .frame(row().key("automations.editor.fresh_worktree"))
        .role("checkbox")
        .checked(fresh)
        .size(Size::Fixed(inner), Size::Fixed((option_h + 13.0).max(30.0)))
        .align(Align::Center)
        .gap(SPACE_MD)
        .on_press(|s: &mut State| s.automation_editor_toggle_fresh_worktree())
        .child(
            row()
                .size(Size::Fixed(16.0), Size::Fixed(16.0))
                .fill(if fresh {
                    t().primary
                } else {
                    Color::TRANSPARENT
                })
                .border(if fresh { Color::TRANSPARENT } else { t().input }, 1.0)
                .radius(RADIUS_XS)
                .center()
                .then_if(fresh, |el| {
                    el.child(El::icon(
                        icons::svg(AppIcon::Check),
                        ICON_SM,
                        t().primary_foreground,
                    ))
                }),
        )
        .child(option),
    );
    rows.push(
        wrapped_text(
            &tr("automations.editor.fresh_worktree_hint"),
            FS_TINY,
            muted(),
            inner,
            16.0,
        )
        .0,
    );

    rows
}

/// How often: one chip per preset, wrapped.
fn preset_rows(state: &State, chosen: AutomationPreset, inner: f32) -> Vec<El> {
    let mut rows: Vec<El> = Vec::new();
    // Schedule preset.
    rows.push(fixed_label_semibold(
        &tr("automations.editor.schedule"),
        FS_SMALL,
        fg_text(),
        17.0,
    ));
    // Chips take their label's width and wrap, then each line shares what is left over, so
    // the group keeps both edges and no label is cut.
    let mut lines: Vec<Vec<(AutomationPreset, String, f32)>> = Vec::new();
    let mut used = 0.0_f32;
    for preset in [
        AutomationPreset::Hourly,
        AutomationPreset::Daily,
        AutomationPreset::Weekdays,
        AutomationPreset::Weekly,
        AutomationPreset::Custom,
    ] {
        let label = preset_label(preset);
        let chip_w = button_width(&label, 72.0, inner);
        match lines.last_mut() {
            Some(line) if used + 4.0 + chip_w <= inner => {
                used += 4.0 + chip_w;
                line.push((preset, label, chip_w));
            }
            _ => {
                used = chip_w;
                lines.push(vec![(preset, label, chip_w)]);
            }
        }
    }
    let preset_h = lines.len() as f32 * 30.0 - 4.0;
    let mut preset_col = col()
        .size(Size::Fixed(inner), Size::Fixed(preset_h))
        .gap(SPACE_XS);
    for line in lines {
        let count = line.len() as f32;
        let natural: f32 = line.iter().map(|(_, _, w)| w).sum();
        let extra = ((inner - natural - 4.0 * (count - 1.0)) / count)
            .max(0.0)
            .floor();
        let mut line_row = row()
            .size(Size::Fixed(inner), Size::Fixed(26.0))
            .gap(SPACE_XS);
        for (preset, label, chip_w) in line {
            let key = format!("automations.editor.preset.{}", preset.key());
            line_row = line_row.child(
                checkable_button(state, &label, &key, chosen == preset, chip_w + extra)
                    .role("radio")
                    .on_press(move |s: &mut State| s.automation_editor_set_preset(preset)),
            );
        }
        preset_col = preset_col.child(line_row);
    }
    rows.push(preset_col);

    rows
}

/// The cron text, or the time with its steppers.
fn time_rows(
    state: &State,
    preset: AutomationPreset,
    (custom, time, focused): (
        &lumen_core::textfield::TextField,
        &lumen_core::textfield::TextField,
        AutomationField,
    ),
    inner: f32,
) -> Vec<El> {
    let mut rows: Vec<El> = Vec::new();
    // Time field with stepper.
    if preset == AutomationPreset::Custom {
        rows.push(fixed_label_semibold(
            &tr("automations.editor.cron"),
            FS_SMALL,
            fg_text(),
            17.0,
        ));
        rows.push(field_row(
            state,
            "automation.field.custom",
            &tr("automations.editor.cron_placeholder"),
            custom,
            focused == AutomationField::Custom,
            inner,
        ));
    } else {
        rows.push(fixed_label_semibold(
            &tr(if preset == AutomationPreset::Hourly {
                "automations.editor.minute"
            } else {
                "automations.editor.time"
            }),
            FS_SMALL,
            fg_text(),
            17.0,
        ));
        let hourly = preset == AutomationPreset::Hourly;
        let step_minutes = if hourly { 5 } else { 60 };
        // Hourly edits only the minute, so its field never shows a clock time.
        let placeholder = if hourly {
            "00".to_owned() // i18n-ignore
        } else {
            tr("automations.editor.time_placeholder")
        };
        let step = 24.0;
        let field_w = (inner - step * 2.0 - 8.0).max(60.0);
        rows.push(
            row()
                .key("automations.editor.time_row")
                .size(Size::Fixed(inner), Size::Fixed(32.0))
                .gap(SPACE_XS)
                .align(Align::Center)
                .child(
                    icon_button(
                        state,
                        AppIcon::Minus,
                        "automations.editor.time.minus",
                        &tr("automations.editor.time.minus"),
                        ICON_SM,
                        muted(),
                    )
                    .on_press(move |s: &mut State| s.automation_editor_step_time(-step_minutes)),
                )
                .child(field_row(
                    state,
                    "automation.field.time",
                    &placeholder,
                    time,
                    focused == AutomationField::Time,
                    field_w,
                ))
                .child(
                    icon_button(
                        state,
                        AppIcon::Plus,
                        "automations.editor.time.plus",
                        &tr("automations.editor.time.plus"),
                        ICON_SM,
                        muted(),
                    )
                    .on_press(move |s: &mut State| s.automation_editor_step_time(step_minutes)),
                ),
        );
    }
    rows
}

fn weekday_rows(state: &State, day: u8, inner: f32) -> Vec<El> {
    let mut rows: Vec<El> = Vec::new();

    rows.push(fixed_label_semibold(
        &tr("automations.editor.weekday"),
        FS_SMALL,
        fg_text(),
        17.0,
    ));
    let label = weekday_label(day);
    rows.push(
        row()
            .key("automations.editor.weekday")
            .size(Size::Fixed(inner), Size::Fixed(30.0))
            .gap(SPACE_XS)
            .align(Align::Center)
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronLeft,
                    "automations.editor.weekday.prev",
                    &tr("automations.editor.weekday.prev"),
                    ICON_SM,
                    muted(),
                )
                .on_press(|s: &mut State| {
                    let next = s
                        .automation_editor()
                        .map_or(1, |d| if d.weekday == 0 { 6 } else { d.weekday - 1 });
                    s.automation_editor_set_weekday(next);
                }),
            )
            .child(
                row()
                    .size(Size::Fixed(inner - 56.0), Size::Fixed(28.0))
                    .fill(t().background)
                    .border(t().input, 1.0)
                    .radius(RADIUS_MD)
                    .center()
                    .child(fixed_label_medium(&label, FS_SMALL, fg_text(), 17.0)),
            )
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronRight,
                    "automations.editor.weekday.next",
                    &tr("automations.editor.weekday.next"),
                    ICON_SM,
                    muted(),
                )
                .on_press(|s: &mut State| {
                    let next = s
                        .automation_editor()
                        .map_or(1, |d| if d.weekday >= 6 { 0 } else { d.weekday + 1 });
                    s.automation_editor_set_weekday(next);
                }),
            ),
    );
    rows
}

fn timezone_rows(state: &State, zone: &str, inner: f32) -> Vec<El> {
    let mut rows: Vec<El> = Vec::new();
    // Time zone (IANA).
    rows.push(fixed_label_semibold(
        &tr("automations.editor.timezone"),
        FS_SMALL,
        fg_text(),
        17.0,
    ));
    let zone = zone.to_owned();
    rows.push(
        row()
            .key("automations.editor.timezone")
            .size(Size::Fixed(inner), Size::Fixed(30.0))
            .align(Align::Center)
            .child(crate::view::settings::select::menu_button(
                state,
                "automations.editor.timezone.value",
                &tr_args(
                    "automations.editor.timezone_aria",
                    &[("zone", Arg::Str(&zone))],
                ),
                &zone,
                inner,
            )),
    );
    rows
}

/// What to do about runs missed while Lumen was closed.
fn catchup_rows(state: &State, chosen: crate::state::CatchUp, inner: f32) -> Vec<El> {
    let mut rows: Vec<El> = Vec::new();
    // Catch-up policy.
    rows.push(fixed_label_semibold(
        &tr("automations.editor.catchup"),
        FS_SMALL,
        fg_text(),
        17.0,
    ));
    let policy_w = (inner - 8.0) / 3.0;
    rows.push(
        row()
            .key("automations.editor.catchup")
            .role("group")
            .label(tr("automations.editor.catchup"))
            .size(Size::Fixed(inner), Size::Fixed(30.0))
            .gap(SPACE_XS)
            .child(
                checkable_button(
                    state,
                    &tr("automations.editor.catchup.skip"),
                    "automations.editor.catchup.skip",
                    chosen == crate::state::CatchUp::Skip,
                    policy_w,
                )
                .role("radio")
                .on_press(|s: &mut State| {
                    s.automation_editor_set_catchup(crate::state::CatchUp::Skip)
                }),
            )
            .child(
                checkable_button(
                    state,
                    &tr("automations.editor.catchup.once"),
                    "automations.editor.catchup.once",
                    chosen == crate::state::CatchUp::Once,
                    policy_w,
                )
                .role("radio")
                .on_press(|s: &mut State| {
                    s.automation_editor_set_catchup(crate::state::CatchUp::Once)
                }),
            )
            .child(
                checkable_button(
                    state,
                    &tr("automations.editor.catchup.all"),
                    "automations.editor.catchup.all",
                    chosen == crate::state::CatchUp::All,
                    policy_w,
                )
                .role("radio")
                .on_press(|s: &mut State| {
                    s.automation_editor_set_catchup(crate::state::CatchUp::All)
                }),
            ),
    );
    let catchup_hint = match chosen {
        crate::state::CatchUp::Skip => tr("automations.editor.catchup.skip_hint"),
        crate::state::CatchUp::Once => tr("automations.editor.catchup.once_hint"),
        crate::state::CatchUp::All => tr("automations.editor.catchup.all_hint"),
    };
    rows.push(wrapped_text(&catchup_hint, FS_TINY, muted(), inner, 16.0).0);

    rows
}

pub(super) fn field_row(
    state: &State,
    field_key: &str,
    placeholder: &str,
    field: &lumen_core::textfield::TextField,
    focused: bool,
    width: f32,
) -> El {
    let Some(value) = state.field_by_key(field_key) else {
        return row().size(Size::Fixed(width), Size::Fixed(30.0));
    };
    let body = single_line_body(
        state,
        field_key,
        value,
        focused,
        placeholder,
        width - 16.0,
        FieldLook {
            font: FS_SMALL,
            color: if value.is_empty() { dim() } else { fg_text() },
            placeholder_color: dim(),
            height: 16.0,
        },
        None,
    );
    let _ = field;
    crate::view::widgets::press::Pressable::new(field_key, placeholder.to_owned())
        .rest(t().background)
        .build(
            row()
                .role("text")
                .size(Size::Fixed(width), Size::Fixed(30.0))
                .border(if focused { t().ring } else { t().input }, 1.0)
                .radius(RADIUS_MD)
                .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                .align(Align::Center)
                .child(body),
            |_s: &mut State| {},
        )
}
