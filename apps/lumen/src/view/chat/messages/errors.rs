//! Failed-turn recovery actions, error items and tool decision rows.

use super::*;
use crate::theme_tokens::SPACE_3XL;
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_INNER, FS_BODY, FS_SMALL, ICON_SM, LINE_H_BODY, LINE_H_SMALL,
};
use crate::view::widgets::line_label;

/// A text-only button in the Retry button's style, with its width.
pub(super) fn recovery_button(
    state: &State,
    key: &'static str,
    label: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let width = 16.0 + text_width_px(label, FS_SMALL, true).ceil() + 1.0;
    let spec = ButtonSpec::new(key, label)
        .variant(ButtonVariant::Outline)
        .height(CONTROL_COMPACT)
        .width(width)
        .font(FS_SMALL);
    (Button::new(spec).on_press(on_press).build(state), width)
}

/// Outline button: 24px high, 8px sides, 4px gap, 12px label.
pub(super) fn retry_button(state: &State, on: FailedOn) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let label = tr("chat.retry");
    let name = tr("chat.retry_failed");
    let width = 16.0 + 12.0 + 4.0 + text_width_px(&label, FS_SMALL, true).ceil() + 1.0;
    let spec = ButtonSpec::new("msg.retry", &label)
        .name(&name)
        .variant(ButtonVariant::Outline)
        .icon(AppIcon::Refresh)
        .icon_size(ICON_SM)
        .height(CONTROL_COMPACT)
        .width(width)
        .font(FS_SMALL);
    Button::new(spec)
        .on_press(move |s: &mut State| {
            s.run_error_recovery(&on, ErrorAction::Retry);
        })
        .build(state)
}

/// Height of one "You allowed …" line under a reply.
pub(in crate::view) const DECISION_H: f32 = CONTROL_INNER;

/// The "Worked for" line with its failed calls after the label, in the destructive colour so a
/// failure is not as faint as the rest; assistive technology hears both.
pub(super) fn with_failures(mut toggle: El, label: &str, failed: &str) -> El {
    let text = ["·", failed].join(" ");
    let width = text_width_px(&text, FS_SMALL, false).ceil() + 1.0;
    // After the icon and the label, before the disclosure chevron.
    let at = toggle.children.len().min(2);
    toggle.children.insert(
        at,
        El::text(text, FS_SMALL, red()).size(Size::Fixed(width), Size::Fixed(LINE_H_SMALL)),
    );
    toggle.label([label, failed].join(" · "))
}

/// One line of the approval record under a reply.
pub(super) fn decision_row(text: &str, chat_w: f32) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(DECISION_H))
        .align(Align::Center)
        .child(line_label(
            &fit_text(text, FS_SMALL, chat_w - 8.0, false),
            FS_SMALL,
            muted(),
        ))
}

/// What went wrong in one plain sentence, the provider's own words folded behind "Details".
/// The buttons that get past it are in the action row below.
pub(super) fn error_items(
    items: &mut Column,
    state: &State,
    lead: &str,
    detail: &str,
    detail_key: String,
    chat_w: f32,
) {
    let (sentence, height) = error_box(&[lead.to_owned()], chat_w);
    items.push(height, |_| sentence);
    let open = state.is_detail_expanded(&detail_key);
    let toggle_key = format!("msg.error.details.{detail_key}");
    let raw = if open {
        wrapped_plain(detail, FS_BODY, chat_w - 22.0)
    } else {
        Default::default()
    };
    items.push(META_TOGGLE_H, |_| {
        meta_toggle(
            AppIcon::Info,
            &tr("ui_polish.error.details"),
            &toggle_key,
            detail_key,
            open,
            is_hovered(state, &toggle_key),
            true,
        )
    });
    for line in raw.iter() {
        items.push(20.0, |_| {
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER))
                .padding(edges(SPACE_3XL, 0.0, 0.0, 0.0))
                .child(fixed_label(line, FS_BODY, dim(), LINE_H_BODY))
        });
    }
}

/// "tool target" for the decision record; a detail that already starts with the tool's name
/// (the approval text does) is not prefixed again.
pub(super) fn decision_call(tool: &str, detail: &str) -> String {
    let rest = detail
        .strip_prefix(tool)
        .filter(|rest| rest.is_empty() || rest.starts_with([' ', ':', '\n']));
    let target = rest.map_or(detail, |rest| rest.trim_start_matches([' ', ':', '\n']));
    let call = [tool, target.lines().next().unwrap_or_default()].join(" ");
    lumen_core::visible::reveal(call.trim()).into_owned()
}
