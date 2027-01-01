//! Automations page: list of scheduled automations with enable/run/edit/delete actions, a Runs
//! tab with run history and open-run actions, the editor dialog with schedule builder (preset,
//! time, IANA time zone, catch-up policy, fresh worktree per run) and the delete confirmation.

use crate::view::theme::LINE_H_BODY;
use crate::icons::{self, AppIcon};
use crate::state::{AutomationField, AutomationPreset, AutomationTab, State};
use crate::view::dialog_scroll::scroll_body;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{ALPHA_HOVER, FS_TITLE};
use crate::view::theme::{ALPHA_SOFT, ICON_MD, ICON_XL, RADIUS_XS};
use crate::view::theme::{FS_BODY, FS_SMALL, FS_CAPTION, RADIUS_MD, RADIUS_SM, dim, divider, edges, fg_text, green, muted, red, yellow};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::controls::{
    ButtonVariant, DIALOG_GAP, DIALOG_PAD, DIALOG_TITLE_LINE, DIALOG_TITLE_PX, OVERFLOW_W,
    footer_button, row_overflow,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, hairline, icon_button,
    is_hovered, modal_overlay, scrim, spacer,
};
use lumen_i18n::Arg;

const HEADER_H: f32 = 48.0;
const ROW_H: f32 = 56.0;
const GROUP_H: f32 = CONTROL_LARGE;
const RUN_ROW_H: f32 = 56.0;
const EMPTY_H: f32 = 176.0;
const GAP: f32 = SPACE_LG;
/// Line height of the delete confirmation's wrapped sentence.
const DETAIL_LINE_H: f32 = LINE_H_BODY;
/// Height of a dialog's footer buttons.
const FOOTER_H: f32 = CONTROL_LARGE;

fn tab_label(tab: AutomationTab) -> String {
    match tab {
        AutomationTab::Automations => tr("automations.tab.automations"),
        AutomationTab::Runs => tr("automations.tab.runs"),
    }
}

/// Width of the run-status column ("Skipped · precheck" and its translations).
const RUN_STATUS_W: f32 = 150.0;

fn preset_label(preset: AutomationPreset) -> String {
    match preset {
        AutomationPreset::Hourly => tr("automations.preset.hourly"),
        AutomationPreset::Daily => tr("automations.preset.daily"),
        AutomationPreset::Weekdays => tr("automations.preset.weekdays"),
        AutomationPreset::Weekly => tr("automations.preset.weekly"),
        AutomationPreset::Custom => tr("automations.preset.custom"),
    }
}

fn weekday_label(index: u8) -> String {
    match index.min(6) {
        0 => tr("automations.weekday.sunday"),
        1 => tr("automations.weekday.monday"),
        2 => tr("automations.weekday.tuesday"),
        3 => tr("automations.weekday.wednesday"),
        4 => tr("automations.weekday.thursday"),
        5 => tr("automations.weekday.friday"),
        _ => tr("automations.weekday.saturday"),
    }
}

fn primary_button(state: &State, label: &str, key: &str, icon: Option<AppIcon>, width: f32) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let mut spec = ButtonSpec::new(key, label)
        .variant(ButtonVariant::Primary)
        .height(CONTROL)
        .width(width)
        .font(FS_SMALL);
    if let Some(icon) = icon {
        spec = spec.icon(icon).icon_size(ICON_MD);
    }
    Button::new(spec).build(state)
}

fn outline_button(state: &State, label: &str, key: &str, width: f32) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let spec = ButtonSpec::new(key, label)
        .variant(ButtonVariant::Ghost)
        .ink(fg_text())
        .border(divider())
        .height(CONTROL)
        .width(width)
        .font(FS_SMALL);
    Button::new(spec).build(state)
}

fn checkable_button(state: &State, label: &str, key: &str, active: bool, width: f32) -> El {
    use crate::view::widgets::controls::{Button, ButtonSemantics, ButtonSpec, ButtonVariant};
    // One shape for both states; only the fill and the ink change.
    let mut spec = ButtonSpec::new(key, label)
        .variant(ButtonVariant::Ghost)
        .semantics(ButtonSemantics::Checked, active)
        .border(divider())
        .height(CONTROL_COMPACT)
        .width(width)
        .font(FS_SMALL)
        .radius(RADIUS_SM);
    if active {
        spec = spec.fill(t().selected).ink(fg_text());
    }
    Button::new(spec).build(state)
}

mod editor_dialog;
mod list;
mod sidebar;
pub(in crate::view) use editor_dialog::automations_overlay;
pub(super) use list::automations_body;
use list::schedule_summary;
use sidebar::editor_sidebar;
use crate::view::theme::SPACE_LG;
use crate::view::theme::{CONTROL, CONTROL_COMPACT, CONTROL_LARGE};

/// Explanatory text on as many lines as `width` needs, so no language loses its ending.
fn wrapped_text(text: &str, size: f32, color: Color, width: f32, line_h: f32) -> (El, f32) {
    let lines = wrap_to_width(text, size, width, false);
    let height = lines.len().max(1) as f32 * line_h;
    let mut column = col().size(Size::Fixed(width), Size::Fixed(height)).gap(0.0);
    for line in lines {
        column = column.child(fixed_label(
            &fit_text(&line, size, width, false),
            size,
            color,
            line_h,
        ));
    }
    (column, height)
}

/// The width a button label asks for, never under `min` and never past `max`.
fn button_width(label: &str, min: f32, max: f32) -> f32 {
    (text_width_px(label, FS_SMALL, true) + 28.0)
        .max(min)
        .min(max)
}

#[cfg(test)]
mod schedule_tests {
    use super::*;

    #[test]
    fn schedules_read_as_clock_times_and_day_names() {
        crate::view::i18n::set_lang(lumen_i18n::Language::En);
        assert!(schedule_summary("0 9 * * 1-5").ends_with("09:00"));
        let weekly = schedule_summary("0 16 * * 5");
        assert!(
            weekly.starts_with("Fridays") && weekly.ends_with("16:00"),
            "{weekly}"
        );
    }
}
