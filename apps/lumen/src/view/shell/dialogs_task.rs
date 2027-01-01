//! The grouped view of a task across several projects: one card per repository with its changes,
//! a shared commit message, and commit, push, pull request and removal for all of them.

use crate::state::{FieldBox, TaskAction, TaskGroupView, TaskMemberView};
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::view::dialog_scroll::{Fitted, fit_panel};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::dialogs::{
    ButtonVariant, DIALOG_PAD, dialog_frame, field_text, footer_button, nav_error, panel, stack,
};
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE, FS_BODY, FS_SMALL, FS_TITLE, ICON_MD,
    LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, SPACE_XS, dim, fg_body, fg_text, green, muted, over, red,
    yellow,
};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, fixed_label_semibold, hairline, spacer,
};
use lumen_i18n::Arg;

const TASK_W: f32 = 640.0;
/// A card's title, summary and action rows.
const TITLE_H: f32 = LINE_H_BODY;
const SUMMARY_H: f32 = LINE_H_SMALL;
const FILE_H: f32 = LINE_H_SMALL;
/// Line box of the caption size.
const CAPTION_LINE_H: f32 = LINE_H_SMALL;
const ACTIONS_H: f32 = CONTROL_LARGE;
const CARD_PAD: f32 = SPACE_LG;
const CARD_GAP: f32 = SPACE_XS;
const FIELD_H: f32 = CONTROL_LARGE;
const LABEL_H: f32 = LINE_H_SMALL;

/// Lines of `text` that fit `width`, at most `max`.
fn lines(text: &str, width: f32, max: usize) -> Vec<String> {
    let mut lines = wrap_to_width(text, FS_SMALL, width, false);
    if lines.len() > max {
        let rest = lines.split_off(max - 1).join(" ");
        lines.push(fit_text(&rest, FS_SMALL, width, false));
    }
    lines
}

fn member_card(
    state: &State,
    index: usize,
    member: &TaskMemberView,
    busy: bool,
    width: f32,
) -> (El, f32) {
    let inner = width - 2.0 * (CARD_PAD + 1.0);
    let mut blocks: Vec<(El, f32)> = Vec::new();
    let label = fit_text(&member.label, FS_BODY, inner * 0.4, true);
    let label_w = text_width_px(&label, FS_BODY, true) + 1.0;
    let current = member.current.then(|| tr("task.row.current"));
    let current_w = current
        .as_ref()
        .map_or(0.0, |text| text_width_px(text, FS_SMALL, false) + 9.0);
    let branch = fit_text(
        &member.branch,
        FS_SMALL,
        (inner - label_w - current_w - 16.0).max(40.0),
        false,
    );
    let mut title = row()
        .size(Size::Grow(1.0), Size::Fixed(TITLE_H))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(fixed_label_semibold(
            &label,
            FS_BODY,
            fg_text(),
            LINE_H_SMALL,
        ))
        .child(fixed_label(&branch, FS_SMALL, muted(), LINE_H_SMALL))
        .child(spacer());
    if let Some(current) = current {
        title = title.child(fixed_label(&current, FS_SMALL, green(), CAPTION_LINE_H));
    }
    blocks.push((title, TITLE_H));
    let tone = if member.failed { yellow() } else { fg_body() };
    for line in lines(&member.summary, inner, 3) {
        blocks.push((
            row()
                .size(Size::Grow(1.0), Size::Fixed(SUMMARY_H))
                .align(Align::Center)
                .child(fixed_label(&line, FS_SMALL, tone, LINE_H_SMALL)),
            SUMMARY_H,
        ));
    }
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(FILE_H))
            .align(Align::Center)
            .child(fixed_label(
                &fit_text(&member.path, FS_SMALL, inner, false),
                FS_SMALL,
                dim(),
                CAPTION_LINE_H,
            )),
        FILE_H,
    ));
    for (code, path) in &member.files {
        blocks.push((
            row()
                .size(Size::Grow(1.0), Size::Fixed(FILE_H))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(
                    row()
                        .size(Size::Fixed(20.0), Size::Fixed(CAPTION_LINE_H))
                        .child(fixed_label(code, FS_SMALL, muted(), CAPTION_LINE_H)),
                )
                .child(fixed_label(
                    &fit_text(path, FS_SMALL, inner - 28.0, false),
                    FS_SMALL,
                    fg_body(),
                    CAPTION_LINE_H,
                )),
            FILE_H,
        ));
    }
    if member.more > 0 {
        let text = tr_args("task.row.more", &[("n", Arg::Usize(member.more))]);
        blocks.push((
            row()
                .size(Size::Grow(1.0), Size::Fixed(FILE_H))
                .padding(Edges {
                    left: 28.0,
                    ..Edges::all(0.0)
                })
                .child(fixed_label(&text, FS_SMALL, muted(), CAPTION_LINE_H)),
            FILE_H,
        ));
    }
    if let Some(note) = &member.note {
        for line in lines(&note.text, inner, 2) {
            blocks.push((
                row()
                    .size(Size::Grow(1.0), Size::Fixed(SUMMARY_H))
                    .align(Align::Center)
                    .child(fixed_label(
                        &line,
                        FS_SMALL,
                        if note.ok { green() } else { red() },
                        LINE_H_SMALL,
                    )),
                SUMMARY_H,
            ));
        }
    }
    if member.ready {
        let key = |action: &str| format!("task.member.{index}.{action}");
        let actions = row()
            .size(Size::Grow(1.0), Size::Fixed(ACTIONS_H))
            .gap(SPACE_SM)
            .align(Align::Center)
            .child(footer_button(
                state,
                &key("open"),
                &tr("task.action.open"),
                ButtonVariant::Ghost,
                !busy,
                move |s| s.task_open_member(index, false),
            ))
            .child(footer_button(
                state,
                &key("diff"),
                &tr("task.action.diff"),
                ButtonVariant::Outline,
                !busy,
                move |s| s.task_open_member(index, true),
            ))
            .child(spacer())
            .child(footer_button(
                state,
                &key("commit"),
                &tr("task.action.commit"),
                ButtonVariant::Outline,
                !busy && member.changes > 0,
                move |s| s.task_run(TaskAction::Commit, Some(index)),
            ))
            .child(footer_button(
                state,
                &key("push"),
                &tr("task.action.push"),
                ButtonVariant::Outline,
                !busy && member.commits > 0,
                move |s| s.task_run(TaskAction::Push, Some(index)),
            ))
            .child(footer_button(
                state,
                &key("pr"),
                &tr("task.action.pr"),
                ButtonVariant::Outline,
                !busy && member.commits > 0,
                move |s| s.task_run(TaskAction::PullRequest, Some(index)),
            ));
        blocks.push((actions, ACTIONS_H));
    } else {
        // Retrying creates every worktree the task misses, this one included.
        let retry = row()
            .size(Size::Grow(1.0), Size::Fixed(ACTIONS_H))
            .align(Align::Center)
            .child(spacer())
            .child(footer_button(
                state,
                &format!("task.member.{index}.retry"),
                &tr("task.action.resume"),
                ButtonVariant::Outline,
                !busy,
                |s| s.task_run(TaskAction::Resume, None),
            ));
        blocks.push((retry, ACTIONS_H));
    }
    let height = blocks.iter().map(|(_, h)| *h).sum::<f32>()
        + CARD_GAP * blocks.len().saturating_sub(1) as f32
        + 2.0 * (CARD_PAD + 1.0);
    let mut card = col()
        .key(format!("task.member.{index}"))
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(Edges::all(CARD_PAD + 1.0))
        .gap(CARD_GAP)
        .radius(RADIUS_MD)
        .border(over(t().border, t().surface_raised), 1.0);
    for (block, _) in blocks {
        card = card.child(block);
    }
    (card, height)
}

fn confirm_blocks(state: &State, view: &TaskGroupView, inner: f32) -> Vec<(El, f32)> {
    let mut blocks = Vec::new();
    let Some(confirm) = &view.confirm else {
        return blocks;
    };
    let title = fit_text(&tr("task.confirm.title"), FS_BODY, inner, true);
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
            .child(fixed_label_semibold(
                &title,
                FS_BODY,
                fg_text(),
                LINE_H_SMALL,
            )),
        LINE_H_BODY,
    ));
    let mut said: Vec<(String, Color)> = Vec::new();
    if confirm.destructive {
        said.push((tr("task.confirm.unsaved"), red()));
        said.extend(confirm.lines.iter().map(|line| (line.clone(), red())));
    }
    said.push((tr("task.confirm.clean"), muted()));
    for (text, color) in said {
        for line in lines(&text, inner, 3) {
            blocks.push((
                row()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
                    .child(fixed_label(&line, FS_SMALL, color, LINE_H_SMALL)),
                16.0,
            ));
        }
    }
    let (label, variant) = if confirm.destructive {
        (tr("task.confirm.delete"), ButtonVariant::Danger)
    } else {
        (tr("task.confirm.remove"), ButtonVariant::Primary)
    };
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(ACTIONS_H))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(spacer())
            .child(footer_button(
                state,
                "task.confirm.keep",
                &tr("task.confirm.keep"),
                ButtonVariant::Outline,
                true,
                State::task_cancel_remove,
            ))
            .child(footer_button(
                state,
                "task.confirm.remove",
                &label,
                variant,
                view.busy.is_none(),
                State::task_confirm_remove,
            )),
        ACTIONS_H,
    ));
    blocks
}

pub(super) fn task_group_dialog(
    state: &State,
    view: &TaskGroupView,
    width: f32,
    height: f32,
) -> El {
    let panel_w = TASK_W.min(width - 32.0);
    let inner = panel_w - 2.0 * DIALOG_PAD - 2.0;
    let busy = view.busy.is_some();
    let title = tr_args("task.view.title", &[("name", Arg::Str(&view.name))]);
    let title = fit_text(&title, FS_TITLE, inner - 36.0, true);
    let mut blocks: Vec<(El, f32)> = Vec::new();
    let desc = tr_args("task.view.desc", &[("n", Arg::Usize(view.members.len()))]);
    let desc_lines = lines(&desc, inner, 2);
    let head_h = CONTROL_COMPACT + SPACE_XS + LINE_H_SMALL * desc_lines.len() as f32;
    let mut head = col()
        .size(Size::Grow(1.0), Size::Fixed(head_h))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                .align(Align::Center)
                .child(
                    El::text(title.clone(), FS_TITLE, fg_text())
                        .semibold()
                        .size(
                            Size::Fixed(text_width_px(&title, FS_TITLE, true) + 1.0),
                            Size::Fixed(CONTROL_COMPACT),
                        ),
                )
                .child(spacer())
                .child(crate::view::widgets::controls::dialog_close(
                    state,
                    "task.close",
                    &tr("task.action.close"),
                    |s: &mut State| s.close_nav_overlay(),
                )),
        )
        .child(row().size(Size::Grow(1.0), Size::Fixed(4.0)));
    for line in &desc_lines {
        head = head.child(fixed_label(line, FS_SMALL, muted(), LINE_H_SMALL));
    }
    blocks.push((head, head_h));
    for (index, member) in view.members.iter().enumerate() {
        blocks.push(member_card(state, index, member, busy, inner));
    }

    // The commit message all repositories share.
    let field_index = blocks.len();
    let field =
        crate::view::widgets::press::Pressable::new("task.message", tr("task.message.label"))
            .frame(row())
            .size(Size::Grow(1.0), Size::Fixed(FIELD_H))
            .radius(RADIUS_MD)
            .fill(t().surface)
            .border(over(t().border_strong, t().surface), 1.0)
            .padding(Edges::xy(SPACE_LG, 0.0))
            .align(Align::Center)
            .on_press(|_: &mut State| {})
            .child(field_text(
                state,
                "task.message",
                &tr("task.message.placeholder"),
                !view.message.is_empty(),
                inner - 26.0,
            ));
    blocks.push((
        col()
            .size(Size::Grow(1.0), Size::Fixed(LABEL_H + SPACE_XS + FIELD_H))
            .gap(SPACE_XS)
            .child(fixed_label_medium(
                &tr("task.message.label"),
                FS_SMALL,
                fg_body(),
                LABEL_H,
            ))
            .child(field),
        LABEL_H + SPACE_XS + FIELD_H,
    ));
    if let Some(label) = &view.busy {
        blocks.push((
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(crate::view::widgets::loading_spinner(ICON_MD, muted()))
                .child(fixed_label(label, FS_SMALL, fg_body(), LINE_H_SMALL)),
            20.0,
        ));
    }
    if let Some(error) = &view.error {
        blocks.push(nav_error(error, inner));
    }
    if view.confirm.is_some() {
        let confirm = confirm_blocks(state, view, inner);
        blocks.push((hairline(over(t().border, t().surface_raised), 1.0), 1.0));
        blocks.extend(confirm);
    } else {
        let any_changes = view.members.iter().any(|member| member.changes > 0);
        let any_commits = view.members.iter().any(|member| member.commits > 0);
        blocks.push((
            row()
                .size(Size::Grow(1.0), Size::Fixed(ACTIONS_H))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(spacer())
                .child(footer_button(
                    state,
                    "task.commit_all",
                    &tr("task.action.commit_all"),
                    ButtonVariant::Primary,
                    !busy && any_changes,
                    |s| s.task_run(TaskAction::Commit, None),
                ))
                .child(footer_button(
                    state,
                    "task.push_all",
                    &tr("task.action.push_all"),
                    ButtonVariant::Outline,
                    !busy && any_commits,
                    |s| s.task_run(TaskAction::Push, None),
                ))
                .child(footer_button(
                    state,
                    "task.pr_all",
                    &tr("task.action.pr_all"),
                    ButtonVariant::Outline,
                    !busy && any_commits,
                    |s| s.task_run(TaskAction::PullRequest, None),
                )),
            ACTIONS_H,
        ));
        let last = row()
            .size(Size::Grow(1.0), Size::Fixed(ACTIONS_H))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(footer_button(
                state,
                "task.remove",
                &tr("task.action.remove"),
                ButtonVariant::Ghost,
                !busy,
                State::task_remove,
            ))
            .child(spacer())
            .child(footer_button(
                state,
                "task.refresh",
                &tr("task.action.refresh"),
                ButtonVariant::Ghost,
                !busy,
                |s| s.task_run(TaskAction::Refresh, None),
            ));
        blocks.push((last, ACTIONS_H));
    }
    // Where the message text starts, for the caret and input methods.
    let above: f32 = blocks.iter().take(field_index).map(|(_, h)| *h).sum();
    let footer = if view.confirm.is_some() { 0 } else { 2 };
    let gap = crate::view::shell::dialogs::DIALOG_GAP;
    let field_top = DIALOG_PAD + above + gap * field_index as f32 + LABEL_H + SPACE_XS;
    let (body, panel_h) = stack(panel("task.panel"), blocks);
    let Fitted {
        panel: body,
        panel_h,
        offset,
    } = fit_panel(state, "task", body, panel_w, panel_h, height, (1, footer));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    state.report_field_box(
        "task.message",
        FieldBox {
            x: left + DIALOG_PAD + SPACE_LG,
            y: top + field_top - offset + (FIELD_H - LINE_H_BODY) / 2.0,
            w: inner - 26.0,
            h: LINE_H_BODY,
            font: FS_BODY,
        },
    );
    dialog_frame(
        "task.scrim",
        &tr_args("task.view.title", &[("name", Arg::Str(&view.name))]),
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}
