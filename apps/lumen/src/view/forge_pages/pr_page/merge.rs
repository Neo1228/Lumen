//! The tracker status bar and the merge bar of the pull request page.

use super::*;
use crate::view::theme::{
    CONTROL, FS_BODY, FS_SMALL, HAIRLINE, ICON_MD, LINE_H_BODY, LINE_H_SMALL, RADIUS_XS,
    ROW_DETAIL_H, SPACE_MD, green, muted, readable_ink, red, yellow,
};

/// The statuses a tracker issue can move to.
pub(super) fn pr_move_bar(state: &State, main_w: f32, gutter: f32, key_prefix: &str) -> El {
    let pr = state.forge_pr();
    let inner = (main_w - gutter * 2.0).max(120.0);
    let mut bar = row()
        .key(format!("{key_prefix}pr.moves"))
        .size(Size::Fixed(main_w), Size::Fixed(ROW_DETAIL_H))
        .fill(if t().dark {
            crate::view::brand::black(77)
        } else {
            crate::view::brand::black(8)
        })
        .padding(Edges::xy(gutter, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD);
    let lead = tr("git.forge.pr.move_to");
    let lead_w = text_width(&lead, FS_BODY, false).ceil() + 1.0;
    bar = bar.child(
        El::text(lead, FS_BODY, muted()).size(Size::Fixed(lead_w), Size::Fixed(LINE_H_BODY)),
    );
    let mut room = inner - lead_w - 8.0;
    for (index, target) in pr.moves.iter().enumerate() {
        let w = text_width(&target.name, FS_SMALL, true).ceil() + 1.0 + 16.0 + 2.0 + 8.0;
        if w > room {
            break;
        }
        room -= w;
        let mut button = header_button(
            state,
            &target.name,
            &format!("{key_prefix}pr.move.{index}"),
            None,
            !pr.is_busy(),
        );
        button = crate::view::widgets::press::gate(button, !pr.is_busy(), move |s: &mut State| {
            s.forge_tracker_move(index)
        });
        bar = bar.child(button);
    }
    bar
}

/// The darker band: status dot and text, lifecycle offers, auto merge and the merge button.
pub(super) fn pr_merge_bar(
    state: &State,
    detail: &PrDetail,
    main_w: f32,
    gutter: f32,
    key_prefix: &str,
) -> El {
    let pr = state.forge_pr();
    let decision = crate::state::merge_decision(detail);
    let dot_color = match decision.tone {
        MergeTone::Green => green(),
        MergeTone::Yellow => yellow(),
        MergeTone::Red => red(),
        MergeTone::Gray => muted(),
        MergeTone::Purple => t().important,
    };
    let status_text = tr(&format!("forge.pr.merge.status.{}", decision.status));
    let mut bar = row()
        .key(format!("{key_prefix}pr.actions"))
        .size(Size::Fixed(main_w), Size::Fixed(ROW_DETAIL_H))
        .fill(if t().dark {
            crate::view::brand::black(77)
        } else {
            crate::view::brand::black(8)
        })
        .padding(Edges::xy(gutter, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(
            row()
                .size(Size::Fixed(8.0), Size::Fixed(8.0))
                .fill(dot_color)
                .radius(RADIUS_XS),
        )
        .child(El::text(status_text.clone(), FS_BODY, fg_text()).size(
            Size::Fixed(text_width(&status_text, FS_BODY, false).ceil() + 1.0),
            Size::Fixed(LINE_H_BODY),
        ));
    if !pr.is_busy() {
        let room =
            main_w - gutter * 2.0 - 8.0 - text_width(&status_text, FS_BODY, false).ceil() - 320.0;
        bar = pr_lifecycle_offers(state, bar, detail, &decision, room, key_prefix);
    }
    bar = bar.child(spacer());
    bar = pr_auto_merge(state, bar, &decision, key_prefix);
    if pr.confirm_merge {
        bar = bar.child(
            header_button(
                state,
                &tr("common.cancel"),
                &format!("{key_prefix}pr.cancel"),
                None,
                true,
            )
            .on_press(|s: &mut State| s.cancel_forge_merge()),
        );
    }
    bar.child(pr_merge_split(state, detail, &decision, key_prefix))
}

/// Left of the spacer: ready, update branch, close/reopen while the bar has room.
pub(super) fn pr_lifecycle_offers(
    state: &State,
    mut bar: El,
    detail: &PrDetail,
    decision: &MergeDecision,
    mut room: f32,
    key_prefix: &str,
) -> El {
    let status = &detail.pr;
    let lowered = status.state.to_ascii_lowercase();
    let mut offers: Vec<(PrLifecycle, String)> = Vec::new();
    if !lowered.contains("merge") && !lowered.contains("clos") {
        if detail.draft {
            offers.push((PrLifecycle::Ready, tr("git.forge.pr.ready")));
        }
        if decision.status == "behind" {
            offers.push((PrLifecycle::UpdateBranch, tr("git.forge.pr.update_branch")));
        }
        offers.push((PrLifecycle::Close, tr("git.forge.pr.close")));
    } else if lowered.contains("clos") {
        offers.push((PrLifecycle::Reopen, tr("git.forge.pr.reopen")));
    }
    offers.retain(|(op, _)| state.forge_pr_lifecycle_supported(*op));
    for (op, label) in offers {
        let w = text_width(&label, FS_SMALL, true).ceil() + 1.0 + 16.0 + 2.0 + 8.0;
        if w > room {
            break;
        }
        room -= w;
        bar = bar.child(
            header_button(
                state,
                &label,
                &format!("{key_prefix}pr.life.{op:?}"),
                None,
                true,
            )
            .on_press(move |s: &mut State| s.forge_pr_lifecycle(op)),
        );
    }
    bar
}

pub(super) fn pr_auto_merge(
    state: &State,
    mut bar: El,
    decision: &MergeDecision,
    key_prefix: &str,
) -> El {
    match decision.auto {
        AutoMerge::Hidden => {}
        AutoMerge::Available | AutoMerge::Armed(_) | AutoMerge::Disabled(_) => {
            let (label, enabled) = match decision.auto {
                AutoMerge::Armed(method) => (
                    tr_args("forge.pr.auto_merge.armed", &[("method", Arg::Str(method))]),
                    true,
                ),
                AutoMerge::Available => (tr("forge.pr.auto_merge.enable"), true),
                _ => (tr("forge.pr.auto_merge.enable"), false),
            };
            let key = format!("{key_prefix}pr.auto");
            let mut button = header_button(state, &label, &key, None, enabled);
            button = crate::view::widgets::press::gate(button, enabled, |s: &mut State| {
                s.pr_toggle_auto_merge()
            });
            bar = bar.child(button);
        }
    }
    bar
}

/// Merge and merge method: one split button.
pub(super) fn pr_merge_split(
    state: &State,
    detail: &PrDetail,
    decision: &MergeDecision,
    key_prefix: &str,
) -> El {
    let pr = state.forge_pr();
    let status = &detail.pr;
    let merge_enabled = !matches!(decision.merge, MergeButton::Disabled(_));
    let confirm = pr.confirm_merge;
    let merge_label = if confirm {
        tr_args(
            "forge.pr.confirm_merge",
            &[("n", Arg::Usize(status.number as usize))],
        )
    } else {
        match pr.merge_method {
            MergeMethod::Merge => tr("forge.pr.merge"),
            MergeMethod::Squash => tr("forge.pr.merge_squash"),
            MergeMethod::Rebase => tr("forge.pr.merge_rebase"),
        }
    };
    let merge_w = text_width(&merge_label, FS_SMALL, true).ceil() + 1.0 + 16.0;
    let mhover = is_hovered(state, &format!("{key_prefix}pr.merge"));
    let chover = is_hovered(state, &format!("{key_prefix}pr.method"));
    // Success fill (theme token, so it follows dark/light/high contrast); hover pulls
    // 15% toward the foreground. The ink is chosen per fill to stay AA.
    let merge_fill = |hover: bool| {
        if !merge_enabled {
            mix_alpha(t().text_muted, 35.0, 255)
        } else if hover {
            crate::theme_tokens::mix(t().text, green(), 15.0)
        } else {
            green()
        }
    };
    let merge_ink = |hover: bool| {
        readable_ink(
            merge_fill(hover),
            &[crate::view::brand::WHITE, crate::view::brand::BLACK],
        )
    };
    // One split button: the halves 1px apart, as the Commit button draws it.
    row()
        .size(Size::Fixed(merge_w + 1.0 + 28.0), Size::Fixed(CONTROL))
        .gap(HAIRLINE)
        .child(
            crate::view::widgets::press::Pressable::new(
                format!("{key_prefix}pr.merge"),
                merge_label.clone(),
            )
            .rest(merge_fill(mhover))
            .build(
                row()
                    .size(Size::Fixed(merge_w), Size::Fixed(CONTROL))
                    .radius_corners([8.0, 0.0, 0.0, 8.0])
                    .center()
                    .child(
                        El::text(merge_label, FS_SMALL, merge_ink(mhover))
                            .medium()
                            .size(Size::Fixed(merge_w - 16.0), Size::Fixed(LINE_H_SMALL)),
                    ),
                move |s: &mut State| {
                    if merge_enabled {
                        s.confirm_forge_merge();
                    }
                },
            ),
        )
        .child(
            crate::view::widgets::controls::icon_button(
                state,
                IconButtonSpec::new(
                    &format!("{key_prefix}pr.method"),
                    &tr_args(
                        "forge.pr.method",
                        &[("flag", Arg::Str(pr.merge_method.flag()))],
                    ),
                    icons::svg(AppIcon::ChevronDown),
                )
                .size(28.0)
                .icon_size(ICON_MD)
                .ink(merge_ink(chover))
                .fill(merge_fill(chover))
                .radius(crate::view::theme::RADIUS_NONE),
                move |s: &mut State| {
                    if merge_enabled {
                        s.cycle_forge_merge_method();
                    }
                },
            )
            .radius_corners([0.0, 8.0, 8.0, 0.0]),
        )
}
