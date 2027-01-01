//! Bulk actions on selected files, the banner of an unfinished merge or rebase, the recovery card
//! after a failed push or pull, and the confirmation of the depth actions.

use super::fit_path::text_width;
use super::source_control::git_color;
use super::source_control_icons as glyphs;
use super::source_control_widgets::{PILL_H, PillTone, pill, pill_w};
use crate::icons::{self, AppIcon};
use crate::state::{
    DepthConfirm, FailureKind, OperationKind, OperationStep, RecoveryAction, ScmKind,
};
use crate::theme_tokens::mix_alpha;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_CAPTION, FS_SMALL, ICON_MD, ICON_SM, LINE_H_SMALL,
    RADIUS_MD, RADIUS_XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, edges, fg_text,
    inspector_surface, muted, over,
};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{is_hovered, spacer};
use lumen_i18n::Arg;

/// Height of the bar above the file list while files are selected.
pub(super) const BULK_H: f32 = CONTROL_LARGE;

/// The bulk-action bar, when files are selected.
pub(super) fn bulk_bar(state: &State, width: f32) -> Option<El> {
    let n = state.scm_depth().selection_len();
    if n == 0 {
        return None;
    }
    let selected = state.scm_selected();
    let can_stage = selected.iter().any(|(a, _)| {
        matches!(
            a,
            crate::state::ScmArea::Changes
                | crate::state::ScmArea::Untracked
                | crate::state::ScmArea::Conflicts
        )
    });
    let can_unstage = selected
        .iter()
        .any(|(a, _)| *a == crate::state::ScmArea::Staged);
    let can_discard = selected.iter().any(|(a, _)| {
        matches!(
            a,
            crate::state::ScmArea::Changes | crate::state::ScmArea::Untracked
        )
    });
    let label = tr_args("git.bulk.selected", &[("n", Arg::Usize(n))]);
    let label_w = text_width(&label, FS_CAPTION, true).ceil() + 1.0;
    let mut bar = row()
        .key("scm.bulk")
        .size(Size::Fixed(width), Size::Fixed(BULK_H))
        .fill(mix_alpha(t().selected, 55.0, 255))
        .padding(edges(SPACE_LG, 0.0, SPACE_MD, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(
            El::text(label, FS_CAPTION, fg_text())
                .semibold()
                .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
        )
        .child(spacer());
    let icon_btn =
        |key: &str, glyph: &'static str, tip: String, enabled: bool, press: fn(&mut State)| -> El {
            let hovered = is_hovered(state, key) && enabled;
            let el = crate::view::widgets::press::Pressable::new(key.to_owned(), tip)
                .frame(row())
                .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                .fill(if hovered {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_MD)
                .center()
                .child(El::icon(
                    glyph,
                    ICON_MD,
                    if !enabled {
                        crate::view::theme::dim()
                    } else if hovered {
                        t().text
                    } else {
                        fg_text()
                    },
                ));
            if enabled {
                el.on_press(press)
            } else {
                el.focusable(false)
                    .access(lumen_framework::AccessInfo::default().with_disabled(true))
            }
        };
    bar = bar
        .child(icon_btn(
            "scm.bulk.stage",
            icons::svg(AppIcon::Plus),
            tr("git.bulk.stage"),
            can_stage,
            |s: &mut State| s.scm_bulk_stage(),
        ))
        .child(icon_btn(
            "scm.bulk.unstage",
            icons::svg(AppIcon::Minus),
            tr("git.bulk.unstage"),
            can_unstage,
            |s: &mut State| s.scm_bulk_unstage(),
        ))
        .child(icon_btn(
            "scm.bulk.discard",
            glyphs::UNDO,
            tr("git.bulk.discard"),
            can_discard,
            |s: &mut State| s.scm_bulk_request_discard(),
        ))
        .child(icon_btn(
            "scm.bulk.clear",
            icons::svg(AppIcon::Close),
            tr("git.bulk.clear"),
            true,
            |s: &mut State| s.scm_select_clear(),
        ));
    Some(bar)
}

/// The checkbox that replaces a file's icon while files are selected or the row is hovered.
pub(super) fn select_box(state: &State, key: &str, selected: bool, tone: Color) -> El {
    let hovered = is_hovered(state, key);
    // The visible box is 14px; the press target around it is 24px.
    let mut el = row()
        .size(Size::Fixed(14.0), Size::Fixed(14.0))
        .radius(RADIUS_XS)
        .center();
    el = if selected {
        el.fill(t().accent).border(t().accent, 1.0).child(El::icon(
            icons::svg(AppIcon::Check),
            ICON_SM,
            t().on_accent,
        ))
    } else {
        el.fill(if hovered {
            mix_alpha(tone, 20.0, 255)
        } else {
            Color::TRANSPARENT
        })
        .border(over(t().border_raised, inspector_surface()), 1.0)
    };
    crate::view::widgets::press::Pressable::new(key.to_owned(), tr("git.bulk.select"))
        .frame(row())
        .checked(selected)
        .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
        .justify(Justify::End)
        .align(Align::Center)
        .child(el)
}

fn operation_label(kind: OperationKind) -> &'static str {
    match kind {
        OperationKind::Merge => "git.op.merge",
        OperationKind::Rebase => "git.op.rebase",
        OperationKind::CherryPick => "git.op.cherry_pick",
        OperationKind::Revert => "git.op.revert",
        OperationKind::Bisect => "git.op.bisect",
    }
}

/// A card that says what state the repository is in, with what can be done about it.
fn operation_card(title: &str, lines: Vec<String>, pills: El, inner: f32) -> (El, f32) {
    let tone = git_color(ScmKind::Modified);
    let h = 3.0 * SPACE_MD + (1 + lines.len()) as f32 * LINE_H_SMALL + PILL_H;
    let mut card = col()
        .key("scm.op")
        .size(Size::Fixed(inner), Size::Fixed(h))
        .fill(mix_alpha(tone, 10.0, 255))
        .border(mix_alpha(tone, 45.0, 255), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, SPACE_MD, SPACE_MD, SPACE_MD))
        .child(
            row()
                .size(
                    Size::Fixed(inner - 2.0 * SPACE_MD),
                    Size::Fixed(LINE_H_SMALL),
                )
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(El::icon(glyphs::WARNING, ICON_SM, tone))
                .child(
                    El::text(
                        fit_text(title, FS_SMALL, inner - 44.0, true),
                        FS_SMALL,
                        fg_text(),
                    )
                    .semibold()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    for line in lines {
        card = card.child(El::text(line, FS_CAPTION, muted()).size(
            Size::Fixed(inner - 2.0 * SPACE_MD),
            Size::Fixed(LINE_H_SMALL),
        ));
    }
    card = card
        .child(row().size(Size::Fixed(1.0), Size::Fixed(SPACE_MD)))
        .child(pills);
    (card, h)
}

/// The banner of an operation nobody is known to have started: what it holds, and the one button
/// that says it is the person's own.
fn found_banner(state: &State, kind: OperationKind, contents: &[String], inner: f32) -> (El, f32) {
    let what = tr(operation_label(kind));
    let title = tr_args("git.op.found", &[("what", Arg::Str(&what))]);
    let lines = contents
        .iter()
        .map(|line| fit_text(line, FS_CAPTION, inner - 2.0 * SPACE_MD, false))
        .collect();
    let mine = tr("git.op.mine");
    let pills = row()
        .size(
            Size::Fixed(pill_w(&mine).min(inner - 2.0 * SPACE_MD)),
            Size::Fixed(PILL_H),
        )
        .child(pill(
            state,
            "scm.op.mine",
            &mine,
            PillTone::Plain,
            false,
            |s: &mut State| s.scm_operation_is_mine(),
        ));
    operation_card(&title, lines, pills, inner)
}

/// The banner of an unfinished merge, rebase, cherry-pick or revert, with its steps.
pub(super) fn operation_banner(state: &State, inner: f32) -> Option<(El, f32)> {
    let kind = state.scm_operation()?;
    if let Some(found) = state.scm_unknown_operation() {
        return Some(found_banner(state, kind, &found.contents, inner));
    }
    let conflicts = state
        .scm_snapshot()
        .map_or(0, |s| s.count(crate::state::ScmArea::Conflicts));
    let hint = if conflicts > 0 {
        tr_args(
            "a11y_i18n.plural.git.op.conflicts",
            &[("n", Arg::Usize(conflicts))],
        )
    } else {
        tr("git.op.ready")
    };
    let title = tr(operation_label(kind));
    let mut pills = row().gap(SPACE_SM).align(Align::Center);
    if kind != OperationKind::Bisect {
        pills = pills.child(pill(
            state,
            "scm.op.continue",
            &tr("git.op.continue"),
            PillTone::Primary,
            conflicts > 0,
            |s: &mut State| s.scm_operation_step(OperationStep::Continue),
        ));
    }
    let skips = !matches!(kind, OperationKind::Merge | OperationKind::Bisect);
    if skips {
        pills = pills.child(pill(
            state,
            "scm.op.skip",
            &tr("git.op.skip"),
            PillTone::Plain,
            false,
            |s: &mut State| s.scm_operation_step(OperationStep::Skip),
        ));
    }
    pills = pills.child(pill(
        state,
        "scm.op.abort",
        &tr("git.op.abort"),
        PillTone::Danger,
        false,
        |s: &mut State| s.scm_operation_step(OperationStep::Abort),
    ));
    let mut pill_widths = Vec::new();
    if kind != OperationKind::Bisect {
        pill_widths.push(pill_w(&tr("git.op.continue")));
    }
    if skips {
        pill_widths.push(pill_w(&tr("git.op.skip")));
    }
    pill_widths.push(pill_w(&tr("git.op.abort")));
    let pills_w = pill_widths.iter().sum::<f32>() + 6.0 * (pill_widths.len() - 1) as f32;
    let pills = pills.size(
        Size::Fixed(pills_w.min(inner - 2.0 * SPACE_MD)),
        Size::Fixed(PILL_H),
    );
    let hint_lines: Vec<String> = wrap_to_width(&hint, FS_CAPTION, inner - 2.0 * SPACE_MD, false)
        .into_iter()
        .take(2)
        .collect();
    Some(operation_card(&title, hint_lines, pills, inner))
}

fn failure_title(kind: FailureKind, operation: &str) -> String {
    let id = match kind {
        FailureKind::Diverged => "git.recover.diverged",
        FailureKind::NoUpstream => "git.recover.no_upstream",
        FailureKind::Auth => "git.recover.auth",
        FailureKind::Conflict => "git.recover.conflict",
        FailureKind::DirtyTree => "git.recover.dirty",
        FailureKind::Network => "git.recover.network",
        FailureKind::Other => {
            return tr_args("git.recover.other", &[("op", Arg::Str(operation))]);
        }
    };
    tr(id)
}

fn action_label(action: RecoveryAction) -> String {
    tr(match action {
        RecoveryAction::Pull => "git.recover.pull",
        RecoveryAction::Publish => "git.recover.publish",
        RecoveryAction::ForcePush => "git.recover.force",
        RecoveryAction::OpenConflicts => "git.recover.conflicts",
        RecoveryAction::Stash => "git.recover.stash",
        RecoveryAction::Retry => "git.recover.retry",
        RecoveryAction::FixWithAi => "git.recover.ai",
    })
}

/// The card after a failed push or pull: what went wrong and the actions that fix it.
pub(super) fn recovery_card(state: &State, inner: f32) -> Option<(El, f32)> {
    let recovery = state.scm_depth().recovery()?;
    let tone = t().danger;
    let title = failure_title(recovery.kind, recovery.operation);
    let title_lines: Vec<String> = wrap_to_width(&title, FS_SMALL, inner - 44.0, true)
        .into_iter()
        .take(2)
        .collect();
    // Pills flow onto lines of at most `inner - 20` wide.
    let avail = inner - 2.0 * SPACE_MD;
    let mut lines: Vec<Vec<RecoveryAction>> = vec![Vec::new()];
    let mut used = 0.0_f32;
    for action in &recovery.actions {
        let w = pill_w(&action_label(*action));
        if used > 0.0 && used + 6.0 + w > avail {
            lines.push(Vec::new());
            used = 0.0;
        }
        used += if used > 0.0 { 6.0 } else { 0.0 } + w;
        if let Some(last) = lines.last_mut() {
            last.push(*action);
        }
    }
    let title_h = title_lines.len() as f32 * LINE_H_SMALL;
    let h = 2.0 * SPACE_MD + title_h + lines.len() as f32 * (PILL_H + SPACE_XS) + SPACE_XS;
    let mut card = col()
        .key("scm.recovery")
        .size(Size::Fixed(inner), Size::Fixed(h))
        .fill(mix_alpha(tone, 8.0, 255))
        .border(mix_alpha(tone, 40.0, 255), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, SPACE_MD, SPACE_MD, 0.0));
    let mut head = row()
        .size(Size::Fixed(avail), Size::Fixed(title_h))
        .gap(SPACE_SM);
    let mut text = col().size(Size::Fixed(avail - 22.0), Size::Fixed(title_h));
    for line in title_lines {
        text = text.child(
            El::text(line, FS_SMALL, fg_text())
                .semibold()
                .size(Size::Fixed(avail - 22.0), Size::Fixed(LINE_H_SMALL)),
        );
    }
    // The 24px target hangs over the head row's top-right corner (inside the card's padding).
    head = head.child(text).child(
        crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                "scm.recovery.dismiss",
                &tr("scm.dismiss"),
                icons::svg(AppIcon::Close),
            )
            .icon_size(ICON_SM)
            .ink(muted())
            .radius(crate::view::theme::RADIUS_NONE),
            |s: &mut State| s.scm_recovery_dismiss(),
        )
        .absolute(avail - 14.0, -4.0),
    );
    card = card
        .child(head)
        .child(row().size(Size::Fixed(1.0), Size::Fixed(8.0)));
    for line in lines {
        let mut r = row()
            .size(Size::Fixed(avail), Size::Fixed(CONTROL))
            .gap(SPACE_SM)
            .align(Align::Center);
        for action in line {
            let tone = match action {
                RecoveryAction::ForcePush => PillTone::Danger,
                RecoveryAction::FixWithAi => PillTone::Primary,
                _ => PillTone::Plain,
            };
            r = r.child(pill(
                state,
                &format!("scm.recover.{action:?}"),
                &action_label(action),
                tone,
                false,
                move |s: &mut State| s.scm_recover(action),
            ));
        }
        card = card.child(r);
    }
    Some((card, h))
}

/// Copy of the pending depth confirmation: title, body, action verb and whether it is destructive.
pub(super) fn depth_confirm_copy(state: &State) -> Option<(String, String, String, bool)> {
    let confirm = state.scm_depth().confirm()?;
    Some(match confirm {
        DepthConfirm::DropStash(index) => (
            tr("git.stash.drop_title"),
            tr_args(
                "a11y_i18n.josa.stash_drop_body",
                &[("name", Arg::Str(&format!("stash@{{{index}}}")))],
            ),
            tr("git.stash.drop"),
            true,
        ),
        DepthConfirm::DeleteBranch { name, force: false } => (
            tr_args("git.branch.delete_title", &[("name", Arg::Str(name))]),
            tr("git.branch.delete_body"),
            tr("git.branch.delete_btn"),
            true,
        ),
        DepthConfirm::DeleteBranch { name, force: true } => (
            tr_args("git.branch.force_title", &[("name", Arg::Str(name))]),
            tr("git.branch.force_body"),
            tr("git.branch.force_btn"),
            true,
        ),
        DepthConfirm::UndoCommit => (
            tr("git.undo.title"),
            tr("git.undo.body"),
            tr("git.undo.btn"),
            false,
        ),
        DepthConfirm::DiscardSelection => (
            tr("git.bulk.discard_title"),
            tr("git.bulk.discard_body"),
            tr("scm.discard"),
            true,
        ),
        DepthConfirm::AbortOperation => (
            tr("git.op.abort_title"),
            tr("git.op.abort_body"),
            tr("git.op.abort"),
            true,
        ),
        DepthConfirm::SkipCommit => (
            tr("git.op.skip_title"),
            tr("git.op.skip_body"),
            tr("git.op.skip"),
            true,
        ),
    })
}

/// Tooltips of the bulk bar and the recovery card.
pub(super) fn tooltip(key: &str) -> Option<String> {
    Some(match key {
        "scm.bulk.stage" => tr("git.bulk.stage"),
        "scm.bulk.unstage" => tr("git.bulk.unstage"),
        "scm.bulk.discard" => tr("git.bulk.discard"),
        "scm.bulk.clear" => tr("git.bulk.clear"),
        "scm.recovery.dismiss" => tr("scm.dismiss"),
        _ => return None,
    })
}
