//! The unsaved-change and on-disk conflict banners above the editor.

use super::*;
use crate::view::theme::{SPACE_2XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};

/// Height of the unsaved/conflict banner above the editor.
pub(super) const PROMPT_H: f32 = 68.0;

/// Height of the line saying what is off for a large file.
const LIMIT_NOTICE_H: f32 = 22.0;

/// The question about a program of the project, then the rest of the viewer.
pub(in crate::view) fn viewer_prompt_and_body(state: &State, width: f32, body_h: f32) -> El {
    if let Some(question) = state.tool_question() {
        let (banner_h, banner) = tool_question_banner(state, &question, width);
        let inner_h = (body_h - banner_h).max(40.0);
        return col()
            .size(Size::Grow(1.0), Size::Fixed(body_h))
            .child(banner)
            .child(limits_and_body(state, width, inner_h));
    }
    limits_and_body(state, width, body_h)
}

/// What is off for the open file (when anything is), then the editor/viewer body.
fn limits_and_body(state: &State, width: f32, body_h: f32) -> El {
    let Some(notice) = state.editor_limit_notice() else {
        return prompt_and_body(state, width, body_h);
    };
    let inner_h = (body_h - LIMIT_NOTICE_H).max(40.0);
    col()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .child(
            row()
                .key("editor.limits")
                .size(Size::Grow(1.0), Size::Fixed(LIMIT_NOTICE_H))
                .align(Align::Center)
                .padding(edges(SPACE_XL, 0.0, SPACE_XL, 0.0))
                .child(El::text(
                    fit_text(&notice, FS_SMALL, (width - 2.0 * SPACE_XL).max(80.0), false),
                    FS_SMALL,
                    muted(),
                )),
        )
        .child(prompt_and_body(state, width, inner_h))
}

/// The unsaved/conflict banner (when open) above the editor/viewer body.
fn prompt_and_body(state: &State, width: f32, body_h: f32) -> El {
    if let Some(prompt) = state.edit_prompt()
        && state.inspector().viewer.is_some()
    {
        if matches!(prompt, EditPrompt::Conflict) {
            let (banner_h, banner) = conflict_prompt_banner(state, width);
            let crumbs = viewer_breadcrumb_row(state, width);
            let crumb_h = if crumbs.is_some() { BREADCRUMB_H } else { 0.0 };
            let mut outer = col()
                .size(Size::Grow(1.0), Size::Fixed(body_h))
                .child(banner);
            if let Some(crumbs) = crumbs {
                outer = outer.child(crumbs);
            }
            return outer.child(viewer_body_inner(
                state,
                width,
                (body_h - banner_h - crumb_h).max(40.0),
            ));
        }
        let crumbs = viewer_breadcrumb_row(state, width);
        let crumb_h = if crumbs.is_some() { BREADCRUMB_H } else { 0.0 };
        let mut outer = col()
            .size(Size::Grow(1.0), Size::Fixed(body_h))
            .child(edit_prompt_banner(state, prompt, width))
            .child(hairline(divider(), 1.0));
        if let Some(crumbs) = crumbs {
            outer = outer.child(crumbs);
        }
        return outer.child(viewer_body_inner(
            state,
            width,
            (body_h - PROMPT_H - 1.0 - crumb_h).max(40.0),
        ));
    }
    viewer_body_inner(state, width, body_h)
}

/// Why a program of the project was not started, and the answers. Returns its height and the
/// element.
fn tool_question_banner(state: &State, question: &str, width: f32) -> (f32, El) {
    banner_strip(
        state,
        width,
        question,
        ("editor.tool", tr("editor_files.tool.allow")),
        vec![
            BannerAction {
                label: tr("editor_files.tool.allow"),
                key: "tool.allow",
                ghost: false,
                press: |s| s.tool_allow(),
            },
            BannerAction {
                label: tr("editor_files.tool.not_now"),
                key: "tool.not_now",
                ghost: true,
                press: |s| s.tool_not_now(),
            },
        ],
    )
}

/// One button of a [`banner_strip`].
struct BannerAction {
    label: String,
    key: &'static str,
    ghost: bool,
    press: fn(&mut State),
}

/// The external-change conflict banner: one row with the warning on the left (wrapping when
/// narrow) and the outline/ghost actions on the right, on an amber-tinted strip. Returns its
/// total height (row plus its bottom border) and the element.
pub(super) fn conflict_prompt_banner(state: &State, width: f32) -> (f32, El) {
    let message = tr("inspector.viewer.conflict_message");
    let actions = vec![
        BannerAction {
            label: tr("inspector.viewer.compare"),
            key: "prompt.compare",
            ghost: false,
            press: |s| s.resolve_edit_prompt(PromptChoice::Compare),
        },
        BannerAction {
            label: tr("inspector.viewer.reload_from_disk"),
            key: "prompt.reload",
            ghost: false,
            press: |s| s.resolve_edit_prompt(PromptChoice::Reload),
        },
        BannerAction {
            label: tr("inspector.viewer.overwrite"),
            key: "prompt.overwrite",
            ghost: false,
            press: |s| s.resolve_edit_prompt(PromptChoice::Overwrite),
        },
        BannerAction {
            label: tr("inspector.viewer.keep_my_edits"),
            key: "prompt.cancel",
            ghost: true,
            press: |s| s.resolve_edit_prompt(PromptChoice::Cancel),
        },
    ];
    let name = ("editor.prompt", tr("inspector.viewer.unsaved_changes"));
    banner_strip(state, width, &message, name, actions)
}

/// A warning on an amber-tinted strip with its actions on the right; `name` is its key and what
/// it is called. Returns its total height (row plus its bottom border) and the element.
fn banner_strip(
    state: &State,
    width: f32,
    message: &str,
    (key, label): (&'static str, String),
    actions: Vec<BannerAction>,
) -> (f32, El) {
    // Small button: 12px medium label, 8px side padding, 1px border, 24px tall.
    let widths: Vec<f32> = actions
        .iter()
        .map(|BannerAction { label, .. }| (text_width_px(label, FS_SMALL, true) + 18.0).ceil())
        .collect();
    let actions_w: f32 = widths.iter().sum::<f32>() + 4.0 * actions.len().saturating_sub(1) as f32;
    let inner_w = (width - 32.0).max(80.0);
    let text_budget = (inner_w - 14.0 - 8.0 - 12.0 - actions_w).max(60.0);
    let lines = wrap_to_width(message, FS_SMALL, text_budget, true);
    let line_count = lines.len().max(1) as f32;
    let text_h = (line_count * 16.0).max(24.0);
    let row_h = (text_h + 16.0).max(40.0);
    let total_h = row_h + 1.0;
    let amber = crate::view::brand::SEARCH_AMBER;
    let bg = over(amber.alpha(26), t().surface);
    let border = over(amber.alpha(51), bg);
    let icon_color = crate::view::brand::FIND_ICON_AMBER.get();
    let (outline_fill, outline_border) = if t().dark {
        (
            crate::view::brand::FIND_OUTLINE_FILL_DARK,
            crate::view::brand::FIND_OUTLINE_BORDER_DARK,
        )
    } else {
        (t().surface, t().border_raised)
    };
    let mut text_col = col()
        .size(Size::Fixed(text_budget), Size::Fixed(text_h))
        .gap(0.0)
        .justify(Justify::Center);
    for line in lines {
        text_col = text_col.child(
            El::text(line, FS_SMALL, fg_text())
                .medium()
                .size(Size::Fixed(text_budget), Size::Fixed(16.0)),
        );
    }
    let mut actions_row = row()
        .size(Size::Fixed(actions_w), Size::Fixed(24.0))
        .gap(SPACE_XS)
        .align(Align::Center);
    for (action, w) in actions.into_iter().zip(widths) {
        let BannerAction {
            label,
            key,
            ghost,
            press,
        } = action;
        let hovered = is_hovered(state, key);
        let mut btn = crate::view::widgets::press::Pressable::new(key, &label)
            .frame(row())
            .size(Size::Fixed(w), Size::Fixed(24.0))
            .radius(RADIUS_SM)
            .center();
        if ghost {
            btn = btn.fill(if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            });
        } else {
            btn = btn
                .fill(if hovered {
                    over(t().text.alpha(12), outline_fill)
                } else {
                    outline_fill
                })
                .border(outline_border, 1.0);
        }
        actions_row = actions_row.child(
            btn.on_press(move |s: &mut State| press(s)).child(
                El::text(label, FS_SMALL, fg_text())
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(16.0)),
            ),
        );
    }
    let left = row()
        .size(
            Size::Fixed((14.0 + 8.0 + text_budget).min(inner_w)),
            Size::Fixed(row_h - 16.0),
        )
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            El::icon(icons::svg(AppIcon::TriangleAlert), ICON_MD, icon_color)
                .size(Size::Fixed(14.0), Size::Fixed(14.0)),
        )
        .child(text_col);
    let banner = col()
        .key(key)
        .role("group")
        .label(label)
        .size(Size::Grow(1.0), Size::Fixed(total_h))
        .gap(0.0)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(row_h))
                .fill(bg)
                .padding(Edges::xy(SPACE_2XL, SPACE_MD))
                .gap(SPACE_XL)
                .align(Align::Center)
                .child(left)
                .child(actions_row),
        )
        .child(hairline(border, 1.0));
    (total_h, banner)
}

/// The pending action named in the unsaved-changes banner, in the interface language.
pub(super) fn pending_action_label(action: &PendingAction) -> String {
    if crate::view::i18n::lang() == lumen_i18n::Language::En {
        return action.label();
    }
    match action {
        PendingAction::Open(path) => tr_args(
            "inspector.viewer.action.open_path",
            &[("path", Arg::Str(path))],
        ),
        PendingAction::CloseViewer => tr("inspector.viewer.action.back"),
        PendingAction::LeaveEdit => tr("inspector.viewer.action.leave"),
        PendingAction::CloseTab(_) => tr("inspector.viewer.action.close"),
    }
}

/// Banner with explicit choices when unsaved edits block an action or the file changed on disk.
pub(super) fn edit_prompt_banner(state: &State, prompt: &EditPrompt, width: f32) -> El {
    let file = state
        .inspector()
        .editor
        .map(|editor| {
            let name = editor.path.rsplit('/').next().unwrap_or(&editor.path);
            shorten(name, 28)
        })
        .unwrap_or_default();
    let (message, buttons): (String, Vec<(String, &str, PromptChoice)>) = match prompt {
        EditPrompt::Unsaved(action) => (
            tr_args(
                "inspector.viewer.unsaved_changes_in",
                &[
                    ("file", Arg::Str(&file)),
                    ("action", Arg::Str(&pending_action_label(action))),
                ],
            ),
            vec![
                (
                    tr("inspector.viewer.save"),
                    "prompt.save",
                    PromptChoice::Save,
                ),
                (
                    tr("inspector.viewer.discard"),
                    "prompt.discard",
                    PromptChoice::Discard,
                ),
                (
                    tr("inspector.viewer.cancel"),
                    "prompt.cancel",
                    PromptChoice::Cancel,
                ),
            ],
        ),
        EditPrompt::NoSafetyCopy => (
            tr("inspector.viewer.no_safety_copy_message"),
            vec![
                (
                    tr("inspector.viewer.overwrite"),
                    "prompt.overwrite",
                    PromptChoice::Overwrite,
                ),
                (
                    tr("inspector.viewer.keep_my_edits"),
                    "prompt.cancel",
                    PromptChoice::Cancel,
                ),
            ],
        ),
        EditPrompt::ReadOnly => (
            tr("inspector.viewer.read_only_message"),
            vec![
                (
                    tr("inspector.viewer.overwrite"),
                    "prompt.overwrite",
                    PromptChoice::Overwrite,
                ),
                (
                    tr("inspector.viewer.keep_my_edits"),
                    "prompt.cancel",
                    PromptChoice::Cancel,
                ),
            ],
        ),
        EditPrompt::Conflict => (
            tr("inspector.viewer.conflict_message"),
            vec![
                (
                    tr("inspector.viewer.compare"),
                    "prompt.compare",
                    PromptChoice::Compare,
                ),
                (
                    tr("inspector.viewer.reload_from_disk"),
                    "prompt.reload",
                    PromptChoice::Reload,
                ),
                (
                    tr("inspector.viewer.overwrite"),
                    "prompt.overwrite",
                    PromptChoice::Overwrite,
                ),
                (
                    tr("inspector.viewer.keep_my_edits"),
                    "prompt.cancel",
                    PromptChoice::Cancel,
                ),
            ],
        ),
    };
    let mut buttons_row = row()
        .size(Size::Grow(1.0), Size::Fixed(26.0))
        .gap(SPACE_SM)
        .align(Align::Center);
    for (label, key, choice) in buttons {
        let w = (text_width_px(&label, FS_SMALL, false) + 24.0).max(54.0);
        buttons_row = buttons_row.child(
            small_button(state, &label, key, w)
                .border(fg_u8(ALPHA_GHOST), 1.0)
                .on_press(move |s: &mut State| s.resolve_edit_prompt(choice)),
        );
    }
    col()
        .key("editor.prompt")
        .role("group")
        .label(tr("inspector.viewer.unsaved_changes"))
        .size(Size::Grow(1.0), Size::Fixed(PROMPT_H))
        .fill(crate::theme_tokens::mix_alpha(
            if matches!(
                prompt,
                EditPrompt::Conflict | EditPrompt::ReadOnly | EditPrompt::NoSafetyCopy
            ) {
                t().warning
            } else {
                t().info
            },
            12.0,
            255,
        ))
        .padding(Edges::xy(SPACE_LG, SPACE_MD))
        .gap(SPACE_SM)
        .child(
            El::text(
                fit_text(&message, FS_SMALL, (width - 20.0).max(80.0), false),
                FS_SMALL,
                fg_text(),
            )
            .size(Size::Grow(1.0), Size::Fixed(16.0)),
        )
        .child(buttons_row)
}
