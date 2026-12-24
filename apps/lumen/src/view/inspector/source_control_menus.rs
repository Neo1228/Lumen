//! Popovers and the confirmation card of the Source Control tab: the commit button's menu,
//! the base ref picker and the discard confirmation.

use super::fit_path::text_width;
use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{ScmAction, ScmArea, ScmConfirm, ScmField, ScmMenu, ScmView};
use crate::theme_tokens::mix_alpha;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_head, fit_text, mono_width, wrap_to_width};
use crate::view::theme::ICON_SM;
use crate::view::theme::RADIUS_CARD;
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, SCRIM_ALPHA, dim, edges, fg_text, muted,
};
use crate::view::widgets::{
    dialog_surface, drop_shadow, hairline, is_hovered, modal_overlay, spacer,
};

use super::source_control_field::scm_filter_field;

const MENU_W: f32 = 232.0;
fn item_h() -> f32 {
    crate::theme_tokens::dense(26.0, 24.0)
}
/// Confirmation modal metrics: `p-5`, `text-[15px]` title, 13px description, 32px buttons.
const DIALOG_PAD: f32 = 20.0;
const DIALOG_TITLE_FS: f32 = 15.0;
const DIALOG_TITLE_LH: f32 = 22.0;
const DIALOG_DESC_LH: f32 = 20.0;
const DIALOG_GAP: f32 = 12.0;
const DIALOG_BTN_H: f32 = 32.0;

/// A click-away layer under a popover.
fn scrim(width: f32, height: f32) -> El {
    row()
        .key("scm.menu.scrim")
        .role("presentation")
        .label(tr("shell.popovers.close_menu"))
        .size(Size::Fixed(width), Size::Fixed(height))
        .on_press(|s: &mut State| s.scm_close_menu())
        .absolute(0.0, 0.0)
}

fn card(width: f32, height: f32) -> El {
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().popover)
        .border(t().border, 1.0)
        .radius(RADIUS_CARD)
        .padding(edges(8.0, 8.0, 8.0, 8.0))
}

/// The label of a menu row; the rows added by the depth views come from the catalog.
fn menu_label(action: ScmAction, fallback: &'static str) -> String {
    match action {
        ScmAction::Stash => tr("git.menu.stash"),
        ScmAction::UndoCommit => tr("git.menu.undo"),
        ScmAction::RebaseBase => tr("git.menu.rebase"),
        ScmAction::CreatePr => tr("git.menu.pr"),
        ScmAction::ForkSync => tr("git.menu.fork_sync"),
        ScmAction::UpdateSubmodules => tr("git.menu.submodules"),
        _ => crate::state::i18n::tr_source(fallback),
    }
}

/// The commit button's menu, `y` below the top of the panel.
pub(super) fn commit_menu(state: &State, width: f32, y: f32) -> El {
    let items = state.scm_menu_items();
    // As wide as the longest label with its status, so no language is cut at the edge.
    let widest = items
        .iter()
        .map(|item| {
            let label = menu_label(item.action, item.label);
            let status = item
                .status
                .as_ref()
                .map_or(0.0, |status| text_width(status, FS_TINY, false) + 12.0);
            text_width(&label, FS_BODY, false) + status + 36.0
        })
        .fold(MENU_W, f32::max);
    let w = widest.ceil().min(width - 16.0);
    let separators = 2.0;
    let h = items.len() as f32 * item_h() + separators * 13.0 + 16.0 + 2.0;
    let mut menu = card(w, h)
        .key("scm.menu")
        .role("menu")
        .label(tr("scm.more_actions"));
    for (index, item) in items.iter().enumerate() {
        if index == 3 || index == 8 {
            menu = menu.child(
                col()
                    .size(Size::Fixed(w - 16.0), Size::Fixed(13.0))
                    .padding(edges(0.0, 6.0, 0.0, 6.0))
                    .child(hairline(t().border, 1.0)),
            );
        }
        let key = format!("scm.menu.{:?}", item.action);
        let hovered = is_hovered(state, &key) && !item.disabled;
        let action: ScmAction = item.action;
        let color = if item.disabled { dim() } else { fg_text() };
        let label = menu_label(item.action, item.label);
        let label_w = text_width(&label, FS_BODY, false) + 1.0;
        let mut line = crate::view::widgets::press::Pressable::new(key, label.clone())
            .frame(row())
            .role("menuitem")
            .size(Size::Fixed(w - 16.0), Size::Fixed(item_h()))
            .fill(if hovered {
                t().accent
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .padding(edges(8.0, 0.0, 8.0, 0.0))
            .align(Align::Center)
            .child(
                El::text(
                    label,
                    FS_BODY,
                    if hovered {
                        t().accent_foreground
                    } else {
                        color
                    },
                )
                .size(Size::Fixed(label_w), Size::Fixed(18.0)),
            )
            .child(spacer());
        if let Some(status) = item.status.as_ref().filter(|_| {
            !item.disabled
                || item.action != ScmAction::CommitPush && item.action != ScmAction::CommitSync
        }) {
            // What the label leaves in the row, less the padding and a gap.
            let budget = (w - 16.0 - 16.0 - label_w - 8.0).clamp(16.0, w * 0.5);
            let shown = fit_text(status, FS_TINY, budget, false);
            line = line.child(El::text(shown.clone(), FS_TINY, muted()).size(
                Size::Fixed(text_width(&shown, FS_TINY, false) + 1.0),
                Size::Fixed(15.0),
            ));
        }
        if item.disabled {
            line = line
                .focusable(false)
                .access(lumen_framework::AccessInfo::default().with_disabled(true));
        } else {
            line = line.on_press(move |s: &mut State| s.scm_do(action));
        }
        menu = menu.child(line);
    }
    // The panel height is only needed to size the click-away layer.
    let x = (width - 12.0 - w).max(8.0);
    col()
        .size(Size::Fixed(width), Size::Fixed(y + h + 600.0))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(scrim(width, y + h + 600.0).absolute(0.0, 0.0))
        .child(menu.absolute(x, y))
}

/// The scope row's overflow menu: History, Stashes, Branches, the base ref picker and refresh.
pub(super) fn overflow_menu(state: &State, width: f32, y: f32, panel_h: f32) -> El {
    let w = MENU_W.min(width - 16.0);
    let entries: [(&'static str, &'static str, &'static str, u8); 6] = [
        (
            "all",
            "editor_files.diff.show_all_files",
            "scm.overflow.all",
            0,
        ),
        ("history", "git.view.history", "scm.overflow.history", 0),
        ("stashes", "git.view.stashes", "scm.overflow.stashes", 0),
        ("branches", "git.view.branches", "scm.overflow.branches", 0),
        ("base", "scm.change_base", "scm.overflow.base", 1),
        ("refresh", "scm.refresh", "scm.overflow.refresh", 0),
    ];
    let separator = 13.0;
    let h = entries.len() as f32 * item_h() + separator + 16.0 + 2.0;
    let mut menu = card(w, h)
        .key("scm.overflow.menu")
        .role("menu")
        .label(tr("scm.more_actions"));
    for (index, (suffix, label_key, tip_key, _)) in entries.iter().enumerate() {
        if *suffix == "base" {
            menu = menu.child(
                col()
                    .size(Size::Fixed(w - 16.0), Size::Fixed(separator))
                    .padding(edges(0.0, 4.0, 0.0, 4.0))
                    .child(hairline(t().border, 1.0)),
            );
        }
        let suffix: &'static str = suffix;
        let key = format!("scm.overflow.{suffix}");
        let label = tr(label_key);
        let _ = tip_key;
        let hovered = is_hovered(state, &key);
        let label_w = text_width(&label, FS_BODY, false) + 1.0;
        let line = crate::view::widgets::press::Pressable::new(key.clone(), label.clone())
            .rest(if hovered {
                t().accent
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .role("menuitem")
                    .size(Size::Fixed(w - 16.0), Size::Fixed(item_h()))
                    .radius(RADIUS_SM)
                    .padding(edges(8.0, 0.0, 8.0, 0.0))
                    .align(Align::Center)
                    .child(
                        El::text(label, FS_SMALL, fg_text())
                            .size(Size::Fixed(label_w), Size::Fixed(16.0)),
                    ),
                move |s: &mut State| match suffix {
                    "all" => {
                        s.scm_close_menu();
                        s.diff_show_all();
                    }
                    "history" => s.scm_set_view(ScmView::History),
                    "stashes" => s.scm_set_view(ScmView::Stashes),
                    "branches" => s.scm_set_view(ScmView::Branches),
                    "base" => s.scm_toggle_menu(ScmMenu::BaseRef),
                    _ => {
                        s.scm_close_menu();
                        s.scm_refresh_now();
                    }
                },
            );
        let _ = index;
        menu = menu.child(line);
    }
    let x = (width - 12.0 - w).max(8.0);
    col()
        .size(Size::Fixed(width), Size::Fixed(panel_h))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(scrim(width, panel_h).absolute(0.0, 0.0))
        .child(menu.absolute(x, y))
}

/// The base ref picker, under the status line.
pub(super) fn base_menu(state: &State, width: f32, y: f32, panel_h: f32) -> El {
    let refs = state.scm_refs();
    let current = state.scm_base().map(str::to_owned);
    let w = (width - 24.0).max(160.0);
    let shown = refs.len().min(8);
    let picked = state.scm().base_picked();
    let default_row = picked;
    let h = 4.0 + 28.0 + 4.0 + (shown + usize::from(default_row)).max(1) as f32 * 26.0 + 4.0 + 2.0;
    state.report_scm_field_rect(ScmField::Filter, 16.0, y + 4.0, (w - 10.0).max(40.0), 28.0);
    let mut menu = card(w, h).gap(0.0).child(scm_filter_field(
        state,
        w - 10.0,
        &tr("scm.compare_against"),
    ));
    menu = menu.child(row().size(Size::Fixed(1.0), Size::Fixed(4.0)));
    if default_row {
        let hovered = is_hovered(state, "scm.base.default");
        menu = menu.child(
            crate::view::widgets::press::Pressable::new(
                "scm.base.default",
                tr("scm.use_default_branch"),
            )
            .rest(if hovered {
                t().accent
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(w - 10.0), Size::Fixed(26.0))
                    .radius(RADIUS_SM)
                    .padding(edges(22.0, 0.0, 8.0, 0.0))
                    .align(Align::Center)
                    .child(
                        El::text(tr("scm.use_default_branch"), FS_SMALL, muted())
                            .size(Size::Auto, Size::Fixed(16.0)),
                    ),
                |s: &mut State| s.scm_pick_base(None),
            ),
        );
    }
    if refs.is_empty() {
        let message = if state.scm().refs_loading() {
            tr("scm.reading_branches")
        } else {
            tr("scm.no_matching_branch")
        };
        menu = menu.child(
            El::text(&message, FS_TINY, muted())
                .size(Size::Fixed(w - 10.0), Size::Fixed(26.0))
                .padding(edges(22.0, 4.0, 0.0, 0.0)),
        );
    }
    for name in refs.iter().take(8) {
        let key = format!("scm.base.{name}");
        let hovered = is_hovered(state, &key);
        let selected = current.as_deref() == Some(*name);
        let label = fit_mono_head(name, FS_TINY + 0.5, w - 50.0);
        let pick = (*name).to_owned();
        menu = menu.child(
            crate::view::widgets::press::Pressable::new(key, (*name).to_owned())
                .rest(if hovered {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .checked(selected)
                        .size(Size::Fixed(w - 10.0), Size::Fixed(26.0))
                        .radius(RADIUS_SM)
                        .padding(edges(6.0, 0.0, 8.0, 0.0))
                        .gap(4.0)
                        .align(Align::Center)
                        .child(if selected {
                            El::icon(icons::svg(AppIcon::Check), ICON_SM, fg_text())
                        } else {
                            row().size(Size::Fixed(12.0), Size::Fixed(12.0))
                        })
                        .child({
                            let label_w = mono_width(&label, FS_TINY + 0.5) + 1.0;
                            El::mono(label, FS_TINY + 0.5, fg_text())
                                .size(Size::Fixed(label_w), Size::Fixed(16.0))
                        }),
                    move |s: &mut State| s.scm_pick_base(Some(pick.clone())),
                ),
        );
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(panel_h))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(scrim(width, panel_h).absolute(0.0, 0.0))
        .child(menu.absolute(12.0, y))
}

type ConfirmOverlay = (
    String,
    String,
    String,
    bool,
    &'static str,
    &'static str,
    fn(&mut State),
    fn(&mut State),
);

/// Copy of the pending Scm confirmation: title, body and the action verb.
fn scm_confirm_copy(confirm: &ScmConfirm) -> (String, String, String) {
    match confirm {
        ScmConfirm::Discard { area, paths } => {
            let n = paths.len();
            let files = tr_args("scm.file_count", &[("n", Arg::Usize(n))]);
            let mut names: Vec<&str> = paths
                .iter()
                .take(3)
                .map(|p| p.rsplit('/').next().unwrap_or(p))
                .collect();
            if n > 3 {
                names.push("…");
            }
            if *area == ScmArea::Untracked {
                (
                    tr("scm.delete_untracked_confirm"),
                    tr_args(
                        "scm.delete_untracked_body",
                        &[
                            ("files", Arg::Str(&files)),
                            ("names", Arg::Str(&names.join(", "))),
                        ],
                    ),
                    tr("scm.delete"),
                )
            } else {
                (
                    tr("scm.discard_confirm"),
                    tr_args(
                        "scm.discard_body",
                        &[
                            ("files", Arg::Str(&files)),
                            ("names", Arg::Str(&names.join(", "))),
                        ],
                    ),
                    tr("scm.discard"),
                )
            }
        }
        ScmConfirm::DiscardHunk { .. } => (
            tr("scm.discard_hunk_confirm"),
            tr("scm.discard_hunk_body"),
            tr("scm.discard"),
        ),
    }
}

/// The centred full-window confirmation modal (420px wide, `p-5`, `rounded-[10px]`):
/// the discard/depth confirmations replace the panel card with a modal dialog over a
/// full-window scrim, like the reference `DaemonActionDialog` (`size="confirm"`).
pub(in crate::view) fn confirm_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let (title, body, verb, danger, cancel_key, go_key, cancel, go): ConfirmOverlay =
        if let Some(confirm) = state.scm().confirm() {
            let (title, body, verb) = scm_confirm_copy(confirm);
            (
                title,
                body,
                verb,
                true,
                "scm.confirm.cancel",
                "scm.confirm.go",
                |s: &mut State| s.scm_cancel_confirm(),
                |s: &mut State| s.scm_confirm(),
            )
        } else if let Some((title, body, verb, danger)) =
            super::source_control_bulk::depth_confirm_copy(state)
        {
            (
                title,
                body,
                verb,
                danger,
                "scm.dconfirm.cancel",
                "scm.dconfirm.go",
                |s: &mut State| s.scm_depth_cancel_confirm(),
                |s: &mut State| s.scm_depth_confirm(),
            )
        } else {
            return None;
        };
    let dialog_w = 420.0_f32.min((width - 32.0).max(160.0));
    let inner_w = (dialog_w - 42.0).max(80.0);
    let title_shown = fit_text(&title, DIALOG_TITLE_FS, inner_w, true);
    let lines: Vec<String> = wrap_to_width(&body, FS_BODY, inner_w, false)
        .into_iter()
        .take(8)
        .collect();
    let title_h = DIALOG_TITLE_LH;
    let desc_h = lines.len().max(1) as f32 * DIALOG_DESC_LH;
    let dialog_h =
        2.0 + DIALOG_PAD * 2.0 + title_h + 2.0 + desc_h + DIALOG_GAP + 8.0 + DIALOG_BTN_H;
    let left = ((width - dialog_w) / 2.0).round().max(8.0);
    let top = ((height - dialog_h) / 2.0).round().max(16.0);
    let cancel_label = tr("scm.cancel");
    let cancel_hover = is_hovered(state, cancel_key);
    let go_hover = is_hovered(state, go_key);
    let cancel_w = text_width(&cancel_label, FS_BODY, true).ceil() + 24.0 + 2.0;
    let go_w = text_width(&verb, FS_BODY, true).ceil() + 24.0 + 2.0;
    let cancel_fill = if cancel_hover {
        if t().dark {
            mix_alpha(t().input, 50.0, t().input.a)
        } else {
            t().accent
        }
    } else if t().dark {
        mix_alpha(t().input, 30.0, t().input.a)
    } else {
        t().background
    };
    let cancel_border = if t().dark { t().input } else { t().border };
    let go_fill = if danger {
        if t().dark {
            mix_alpha(t().destructive, 60.0, 255)
        } else {
            t().destructive
        }
    } else {
        t().primary
    };
    let go_text = if danger {
        crate::view::brand::WHITE
    } else {
        t().primary_foreground
    };
    let mut panel = dialog_surface("scm.confirm.dialog")
        .padding(Edges::all(DIALOG_PAD))
        .gap(0.0)
        .size(Size::Fixed(dialog_w), Size::Fixed(dialog_h))
        .child(
            El::text(title_shown.clone(), DIALOG_TITLE_FS, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(title_h)),
        )
        .child(row().size(Size::Fixed(1.0), Size::Fixed(2.0)));
    for line in lines {
        panel = panel.child(
            El::text(line, FS_BODY, muted()).size(Size::Grow(1.0), Size::Fixed(DIALOG_DESC_LH)),
        );
    }
    panel = panel
        .child(row().size(Size::Fixed(1.0), Size::Fixed(DIALOG_GAP + 8.0)))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(DIALOG_BTN_H))
                .gap(8.0)
                .justify(Justify::End)
                .align(Align::Center)
                .child(
                    crate::view::widgets::press::Pressable::new(cancel_key, cancel_label.clone())
                        .rest(cancel_fill)
                        .build(
                            row()
                                .role("button")
                                .size(Size::Fixed(cancel_w), Size::Fixed(DIALOG_BTN_H))
                                .border(cancel_border, 1.0)
                                .radius(RADIUS_MD)
                                .center()
                                .child(
                                    El::text(cancel_label, FS_BODY, fg_text())
                                        .medium()
                                        .fit_content(),
                                ),
                            cancel,
                        ),
                )
                .child(
                    crate::view::widgets::press::Pressable::new(go_key, verb.clone())
                        .rest(if go_hover {
                            if danger && t().dark {
                                mix_alpha(t().destructive, 45.0, 255)
                            } else {
                                mix_alpha(go_fill, 90.0, go_fill.a)
                            }
                        } else {
                            go_fill
                        })
                        .build(
                            row()
                                .role("button")
                                .size(Size::Fixed(go_w), Size::Fixed(DIALOG_BTN_H))
                                .radius(RADIUS_MD)
                                .center()
                                .child(El::text(verb, FS_BODY, go_text).medium().fit_content()),
                            go,
                        ),
                ),
        );
    let scrim_el = row()
        .key(if cancel_key == "scm.confirm.cancel" {
            "scm.confirm.scrim"
        } else {
            "scm.dconfirm.scrim"
        })
        .role("presentation")
        .label(title_shown.clone())
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .fill(crate::view::brand::black(SCRIM_ALPHA))
        .enter(crate::view::widgets::enter::scrim("scm.confirm.scrim"))
        .on_press(|_s: &mut State| {});
    let mut overlay = modal_overlay(
        width,
        height,
        scrim_el,
        panel
            .role("dialog")
            .label(title_shown.clone())
            .absolute(left, top),
    );
    let shadow = drop_shadow(
        left,
        top,
        dialog_w,
        dialog_h,
        10.0,
        12.0,
        32.0,
        (0.55, 0.20),
    );
    let at = overlay.children.len().saturating_sub(1);
    for (offset, layer) in shadow.into_iter().enumerate() {
        overlay.children.insert(at + offset, layer);
    }
    Some(overlay)
}
