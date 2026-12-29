//! The picker title and search row.

use super::*;
use crate::theme_tokens::{SPACE_MD, SPACE_SM};

pub(super) fn picker_title(kind: PickerKind) -> String {
    match kind {
        PickerKind::Models => tr("picker.title.models"),
        PickerKind::Modes => tr("picker.title.modes"),
        PickerKind::Efforts => tr("picker.title.efforts"),
        PickerKind::Commands => tr("picker.title.commands"),
        PickerKind::Context => tr("picker.title.context"),
        PickerKind::Quick => tr("picker.title.quick"),
        PickerKind::Jump => tr("picker.title.jump"),
        PickerKind::None => String::new(),
    }
}

/// Header measurements shared by the query row and its hint.
pub(super) struct PickerHeader {
    pub(super) show_title: bool,
    pub(super) title_w: f32,
    pub(super) title_space: f32,
    pub(super) gaps: f32,
    pub(super) hint: String,
    pub(super) hint_w: f32,
}

pub(super) fn picker_header_layout(
    state: &State,
    title: &str,
    inner_w: f32,
    total_items: usize,
    max_rows: usize,
    query_filterable: bool,
) -> PickerHeader {
    let compact = inner_w < 360.0;
    let show_title = !(compact && query_filterable);
    // command-list-variants.ts:11 menu group heading: `text-2xs font-semibold`, sentence case.
    let title_w = text_width_px(title, FS_TINY, true) + 1.0;
    let position = state.picker().index + 1;
    let position = position.min(total_items.max(1));
    let show_position = total_items > 0 && (query_filterable || total_items > max_rows);
    // Header gaps: 8px between every child in the picker query row.
    let gaps = if query_filterable {
        if show_title { 40.0 } else { 32.0 }
    } else if show_title {
        16.0
    } else {
        8.0
    };
    let title_space = if show_title { title_w } else { 0.0 };
    // Keep room for the query/placeholder before spending width on the keyboard hint.
    let reserve_query = if query_filterable {
        (inner_w * 0.46).clamp(58.0, 220.0)
    } else {
        0.0
    };
    let hint_avail = (inner_w
        - title_space
        - if query_filterable {
            13.0 + 1.5 + reserve_query
        } else {
            0.0
        }
        - gaps
        - 2.0)
        .max(40.0);
    // Selection pickers (model, effort, harness) choose a value; file pickers open one.
    let verb = match state.picker().kind {
        PickerKind::Models | PickerKind::Efforts | PickerKind::Modes => tr("picker.verb.choose"),
        PickerKind::Commands => tr("picker.verb.run"),
        _ => tr("picker.verb.open"),
    };
    let pos = Arg::Usize(position);
    let total = Arg::Usize(total_items);
    let verb_arg = Arg::Str(verb.as_str());
    let mut candidates: Vec<String> = Vec::new();
    if state.picker().kind == PickerKind::Context {
        // A read-only table: only closing it does anything.
        candidates.push(tr("ui_polish.esc_close"));
    } else if total_items == 0 {
        candidates.push(tr("picker.hint.no_matches_close"));
        candidates.push(tr("picker.hint.no_matches"));
    } else if show_position {
        candidates.push(tr_args(
            "picker.hint.position_full",
            &[("position", pos), ("total", total), ("verb", verb_arg)],
        ));
        candidates.push(tr_args(
            "picker.hint.position_mid",
            &[("position", pos), ("total", total), ("verb", verb_arg)],
        ));
        candidates.push(tr_args(
            "picker.hint.position_min",
            &[("position", pos), ("total", total), ("verb", verb_arg)],
        ));
    } else {
        candidates.push(tr_args("picker.hint.full", &[("verb", verb_arg)]));
        candidates.push(tr_args("picker.hint.mid", &[("verb", verb_arg)]));
        candidates.push(tr_args("picker.hint.min", &[("verb", verb_arg)]));
    }
    let hint = candidates
        .iter()
        .find(|candidate| text_width_px(candidate, FS_TINY, false) <= hint_avail)
        .cloned()
        .unwrap_or_else(|| fit_text(&candidates[0], FS_TINY, hint_avail, false));
    let hint_w = text_width_px(&hint, FS_TINY, false) + 1.0;
    PickerHeader {
        show_title,
        title_w,
        title_space,
        gaps,
        hint,
        hint_w,
    }
}

/// Value and caret of the picker query, which the app paints itself.
pub(super) fn query_access(state: &State) -> AccessInfo {
    let picker = state.picker();
    if picker.preedit.is_empty() {
        AccessInfo::default()
            .with_value(picker.query)
            .with_selection(picker.query.len(), picker.query.len())
    } else {
        let mut value = String::with_capacity(picker.query.len() + picker.preedit.len());
        value.push_str(picker.query);
        value.push_str(picker.preedit);
        AccessInfo::default()
            .with_value(value.clone())
            .with_selection(value.len(), value.len())
    }
}

/// Title, query field (filterable pickers) and the keyboard hint.
pub(super) fn picker_query_row(
    state: &State,
    title: &str,
    inner_w: f32,
    query_filterable: bool,
    layout: &PickerHeader,
) -> El {
    let mut header = row()
        .key("picker.query")
        .size(Size::Grow(1.0), Size::Fixed(22.0))
        .align(Align::Center)
        .gap(SPACE_MD);
    if layout.show_title {
        header = header.child(
            El::text(title, FS_TINY, muted())
                .semibold()
                .size(Size::Fixed(layout.title_w), Size::Fixed(16.0)),
        );
    }
    if query_filterable {
        let placeholder = match state.picker().kind {
            PickerKind::Quick => tr("picker.placeholder.quick"),
            PickerKind::Jump => tr("picker.placeholder.jump"),
            PickerKind::Models => tr("picker.placeholder.models"),
            _ => tr("picker.placeholder.commands"),
        };
        let raw_query = state.picker().query;
        let preedit = state.picker().preedit;
        let fixed = layout.title_space + 13.0 + 1.5 + layout.gaps + layout.hint_w + 2.0;
        let query_budget = (inner_w - fixed).max(40.0);
        let (query, query_color, preedit_shown) = if preedit.is_empty() {
            let query_text = if raw_query.is_empty() {
                placeholder.as_str()
            } else {
                raw_query
            };
            let query_color = if raw_query.is_empty() {
                dim()
            } else {
                fg_text()
            };
            (
                fit_text(query_text, FS_LABEL, query_budget, false),
                query_color,
                String::new(),
            )
        } else {
            // Keep the composition visible: reserve its width first and ellipsise the
            // committed query in the remainder.
            let pre = fit_text(preedit, FS_LABEL, (query_budget - 2.0).max(1.0), false);
            let pre_w = text_width_px(&pre, FS_LABEL, false) + 1.0;
            let room = (query_budget - pre_w - 1.0).max(0.0);
            let q = if room > 4.0 && !raw_query.is_empty() {
                fit_text(raw_query, FS_LABEL, room - 1.0, false)
            } else {
                String::new()
            };
            (q, fg_text(), pre)
        };
        let caret_color = if raw_query.is_empty() && preedit.is_empty() {
            dim()
        } else {
            fg_text()
        };
        header = header
            .role("text")
            .focusable(true)
            .label(placeholder)
            .access(query_access(state))
            .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()));
        if !query.is_empty() {
            header = header.child(fixed_label(&query, FS_LABEL, query_color, 17.0));
        }
        if !preedit_shown.is_empty() {
            let pre_w = (text_width_px(&preedit_shown, FS_LABEL, false) + 1.0).ceil();
            header = header.child(
                El::text(preedit_shown, FS_LABEL, t().primary)
                    .size(Size::Fixed(pre_w), Size::Fixed(17.0)),
            );
        }
        header = header.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(14.0))
                .fill(caret_color)
                .radius(RADIUS_XXS),
        );
    }
    header = header.child(spacer());
    if state.picker().kind == PickerKind::Models {
        let name = state.account_active_name();
        let count = state.accounts_profile_count();
        let label = if count > 1 {
            let shown = fit_text(&name, FS_TINY, 90.0, false);
            tr_args(
                "picker.account.label_count",
                &[("name", Arg::Str(&shown)), ("count", Arg::Usize(count))],
            )
        } else {
            let shown = fit_text(&name, FS_TINY, 100.0, false);
            tr_args("picker.account.label", &[("name", Arg::Str(&shown))])
        };
        let key = "picker.account";
        let hovered = is_hovered(state, key);
        header = header.child(
            crate::view::widgets::press::Pressable::new(
                key,
                tr_args("picker.account.switch_aria", &[("name", Arg::Str(&name))]),
            )
            .rest(if hovered {
                fg_u8(ALPHA_TINT)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(150.0), Size::Fixed(24.0))
                    .radius(RADIUS_SM)
                    .padding(Edges::xy(SPACE_SM, 0.0))
                    .align(Align::Center)
                    .child(fixed_label_medium(
                        &label,
                        FS_TINY,
                        if hovered { fg_text() } else { muted() },
                        15.0,
                    )),
                |s: &mut State| s.accounts_cycle_profile(),
            ),
        );
    }
    header.child(
        El::text(layout.hint.clone(), FS_TINY, muted())
            .size(Size::Fixed(layout.hint_w), Size::Fixed(15.0)),
    )
}
