//! Bulk actions on selected files, the banner of an unfinished merge or rebase, the recovery card
//! after a failed push or pull, and the confirmation of the depth actions.

use super::fit_path::text_width;
use super::source_control::git_color;
use super::source_control_icons as glyphs;
use super::source_control_widgets::{PillTone, pill, pill_w};
use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    DepthConfirm, FailureKind, OperationKind, OperationStep, RecoveryAction, ScmKind,
};
use crate::theme_tokens::mix_alpha;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{
    FS_SMALL, FS_TINY, RADIUS_MD, edges, fg_text, inspector_surface, muted, over,
};
use crate::view::widgets::{is_hovered, spacer};

/// Height of the bar above the file list while files are selected.
pub(super) const BULK_H: f32 = 34.0;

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
    let label_w = text_width(&label, FS_TINY, true).ceil() + 1.0;
    let mut bar = row()
        .key("scm.bulk")
        .size(Size::Fixed(width), Size::Fixed(BULK_H))
        .fill(mix_alpha(t().accent, 55.0, 255))
        .padding(edges(12.0, 0.0, 8.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .child(
            El::text(label, FS_TINY, fg_text())
                .semibold()
                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
        )
        .child(spacer());
    let icon_btn =
        |key: &str, glyph: &'static str, tip: String, enabled: bool, press: fn(&mut State)| -> El {
            let hovered = is_hovered(state, key) && enabled;
            let el = row()
                .button(key.to_owned(), tip)
                .size(Size::Fixed(26.0), Size::Fixed(26.0))
                .fill(if hovered {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_MD)
                .center()
                .child(El::icon(
                    glyph,
                    14.0,
                    if !enabled {
                        crate::view::theme::dim()
                    } else if hovered {
                        t().accent_foreground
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
        .radius(3.0)
        .center();
    el = if selected {
        el.fill(t().primary)
            .border(t().primary, 1.0)
            .child(El::icon(
                icons::svg(AppIcon::Check),
                10.0,
                t().primary_foreground,
            ))
    } else {
        el.fill(if hovered {
            mix_alpha(tone, 20.0, 255)
        } else {
            Color::TRANSPARENT
        })
        .border(over(t().input, inspector_surface()), 1.0)
    };
    row()
        .button(key.to_owned(), tr("git.bulk.select"))
        .checked(selected)
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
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
    }
}

/// The banner of an unfinished merge, rebase, cherry-pick or revert, with its steps.
pub(super) fn operation_banner(state: &State, inner: f32) -> Option<(El, f32)> {
    let kind = state.scm_operation()?;
    let tone = git_color(ScmKind::Modified);
    let conflicts = state
        .scm_snapshot()
        .map_or(0, |s| s.count(crate::state::ScmArea::Conflicts));
    let hint = if conflicts > 0 {
        tr_args("git.op.conflicts", &[("n", Arg::Usize(conflicts))])
    } else {
        tr("git.op.ready")
    };
    let title = tr(operation_label(kind));
    let mut pills = row().gap(6.0).align(Align::Center);
    pills = pills.child(pill(
        state,
        "scm.op.continue",
        &tr("git.op.continue"),
        PillTone::Primary,
        conflicts > 0,
        |s: &mut State| s.scm_operation_step(OperationStep::Continue),
    ));
    if kind != OperationKind::Merge {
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
    let mut pill_widths = vec![pill_w(&tr("git.op.continue"))];
    if kind != OperationKind::Merge {
        pill_widths.push(pill_w(&tr("git.op.skip")));
    }
    pill_widths.push(pill_w(&tr("git.op.abort")));
    let pills_w = pill_widths.iter().sum::<f32>() + 6.0 * (pill_widths.len() - 1) as f32;
    let pills = pills.size(Size::Fixed(pills_w.min(inner - 20.0)), Size::Fixed(22.0));
    let hint_lines: Vec<String> = wrap_to_width(&hint, FS_TINY, inner - 20.0, false)
        .into_iter()
        .take(2)
        .collect();
    let h = 10.0 + 18.0 + hint_lines.len() as f32 * 15.0 + 6.0 + 22.0 + 10.0;
    let mut card = col()
        .key("scm.op")
        .size(Size::Fixed(inner), Size::Fixed(h))
        .fill(mix_alpha(tone, 10.0, 255))
        .border(mix_alpha(tone, 45.0, 255), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(10.0, 10.0, 10.0, 10.0))
        .child(
            row()
                .size(Size::Fixed(inner - 20.0), Size::Fixed(18.0))
                .gap(6.0)
                .align(Align::Center)
                .child(El::icon(glyphs::WARNING, 12.0, tone))
                .child(
                    El::text(
                        fit_text(&title, FS_SMALL, inner - 44.0, true),
                        FS_SMALL,
                        fg_text(),
                    )
                    .semibold()
                    .size(Size::Grow(1.0), Size::Fixed(16.0)),
                ),
        );
    for line in hint_lines {
        card = card.child(
            El::text(line, FS_TINY, muted()).size(Size::Fixed(inner - 20.0), Size::Fixed(15.0)),
        );
    }
    card = card
        .child(row().size(Size::Fixed(1.0), Size::Fixed(6.0)))
        .child(pills);
    Some((card, h))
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
    let tone = t().destructive;
    let title = failure_title(recovery.kind, recovery.operation);
    let title_lines: Vec<String> = wrap_to_width(&title, FS_SMALL, inner - 44.0, true)
        .into_iter()
        .take(2)
        .collect();
    // Pills flow onto lines of at most `inner - 20` wide.
    let avail = inner - 20.0;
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
    let h = 10.0 + title_lines.len() as f32 * 17.0 + 8.0 + lines.len() as f32 * 28.0 + 4.0;
    let mut card = col()
        .key("scm.recovery")
        .size(Size::Fixed(inner), Size::Fixed(h))
        .fill(mix_alpha(tone, 8.0, 255))
        .border(mix_alpha(tone, 40.0, 255), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(10.0, 10.0, 10.0, 0.0));
    let mut head = row()
        .size(
            Size::Fixed(avail),
            Size::Fixed(title_lines.len() as f32 * 17.0),
        )
        .gap(6.0);
    let mut text = col().size(
        Size::Fixed(avail - 22.0),
        Size::Fixed(title_lines.len() as f32 * 17.0),
    );
    for line in title_lines {
        text = text.child(
            El::text(line, FS_SMALL, fg_text())
                .semibold()
                .size(Size::Fixed(avail - 22.0), Size::Fixed(17.0)),
        );
    }
    // The 24px target hangs over the head row's top-right corner (inside the card's padding).
    head = head.child(text).child(
        row()
            .button("scm.recovery.dismiss", tr("scm.dismiss"))
            .size(Size::Fixed(24.0), Size::Fixed(24.0))
            .center()
            .absolute(avail - 24.0, -4.0)
            .on_press(|s: &mut State| s.scm_recovery_dismiss())
            .child(El::icon(icons::svg(AppIcon::Close), 10.0, muted())),
    );
    card = card
        .child(head)
        .child(row().size(Size::Fixed(1.0), Size::Fixed(8.0)));
    for line in lines {
        let mut r = row()
            .size(Size::Fixed(avail), Size::Fixed(28.0))
            .gap(6.0)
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

/// The confirmation of a depth action: nothing is lost before the second click.
pub(super) fn depth_confirm(state: &State, width: f32, y: f32) -> Option<El> {
    let confirm = state.scm_depth().confirm()?;
    let (title, body, verb, danger) = match confirm {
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
    };
    let w = (width - 24.0).max(160.0);
    let lines: Vec<String> = wrap_to_width(&body, FS_TINY, w - 24.0, false)
        .into_iter()
        .take(6)
        .collect();
    let title_lines: Vec<String> = wrap_to_width(&title, FS_SMALL + 1.0, w - 24.0, true)
        .into_iter()
        .take(2)
        .collect();
    let h = 12.0
        + title_lines.len() as f32 * 18.0
        + 6.0
        + lines.len() as f32 * 16.0
        + 12.0
        + 28.0
        + 12.0;
    let cancel_label = tr("scm.cancel");
    let go_fill = if danger { t().destructive } else { t().primary };
    let go_text = if danger {
        Color::rgb(255, 255, 255)
    } else {
        t().primary_foreground
    };
    let cancel_hover = is_hovered(state, "scm.dconfirm.cancel");
    let go_hover = is_hovered(state, "scm.dconfirm.go");
    let mut card = col()
        .size(Size::Fixed(w), Size::Fixed(h))
        .fill(t().popover)
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(12.0, 12.0, 12.0, 12.0));
    for line in title_lines {
        card = card.child(
            El::text(line, FS_SMALL + 1.0, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(18.0)),
        );
    }
    card = card.child(row().size(Size::Fixed(1.0), Size::Fixed(6.0)));
    for line in lines {
        card =
            card.child(El::text(line, FS_TINY, muted()).size(Size::Grow(1.0), Size::Fixed(16.0)));
    }
    card = card
        .child(row().size(Size::Fixed(1.0), Size::Fixed(12.0)))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(28.0))
                .gap(8.0)
                .justify(Justify::End)
                .align(Align::Center)
                .child(
                    row()
                        .button("scm.dconfirm.cancel", cancel_label.clone())
                        .size(
                            Size::Fixed(pill_w(&cancel_label).max(64.0)),
                            Size::Fixed(28.0),
                        )
                        .border(over(t().input, t().popover), 1.0)
                        .fill(if cancel_hover {
                            mix_alpha(t().input, 50.0, t().input.a)
                        } else {
                            Color::TRANSPARENT
                        })
                        .radius(RADIUS_MD)
                        .center()
                        .on_press(|s: &mut State| s.scm_depth_cancel_confirm())
                        .child(
                            El::text(cancel_label, FS_TINY, fg_text())
                                .medium()
                                .fit_content(),
                        ),
                )
                .child(
                    row()
                        .button("scm.dconfirm.go", verb.clone())
                        .size(
                            Size::Fixed(text_width(&verb, FS_TINY, true) + 28.0),
                            Size::Fixed(28.0),
                        )
                        .fill(if go_hover {
                            mix_alpha(go_fill, 85.0, 255)
                        } else {
                            go_fill
                        })
                        .radius(RADIUS_MD)
                        .center()
                        .on_press(|s: &mut State| s.scm_depth_confirm())
                        .child(El::text(verb, FS_TINY, go_text).medium().fit_content()),
                ),
        );
    Some(
        col()
            .size(Size::Fixed(width), Size::Fixed(y + h + 600.0))
            .absolute(0.0, 0.0)
            .layer(1)
            .child(
                row()
                    .key("scm.dconfirm.scrim")
                    .size(Size::Fixed(width), Size::Fixed(y + h + 600.0))
                    .fill(Color::rgba(0, 0, 0, 90))
                    .absolute(0.0, 0.0),
            )
            .child(card.absolute(12.0, y)),
    )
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
