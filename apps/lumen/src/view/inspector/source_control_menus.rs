//! Popovers and the confirmation card of the Source Control tab: the commit button's menu,
//! the base ref picker and the discard confirmation.

use super::fit_path::text_width;
use crate::icons::{self, AppIcon};
use crate::state::{ScmAction, ScmArea, ScmConfirm, ScmField, ScmMenu, ScmView};
use crate::theme_tokens::SPACE_3XL;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_head, fit_text, mono_width, wrap_to_width};
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_SMALL, FS_TITLE, HAIRLINE,
    ICON_SM, LINE_H_BODY, LINE_H_SMALL, LINE_H_TITLE, RADIUS_LG, RADIUS_SM, SCRIM_ALPHA, SPACE_MD,
    SPACE_SM, SPACE_XS, dim, edges, fg_text, muted,
};
use crate::view::widgets::{dialog_surface, hairline, is_hovered, modal_overlay, spacer};
use lumen_i18n::Arg;

use super::source_control_field::scm_filter_field;

const MENU_W: f32 = 232.0;
/// A hairline between menu groups with its air.
const SEPARATOR_H: f32 = 2.0 * SPACE_XS + HAIRLINE;
fn item_h() -> f32 {
    CONTROL_COMPACT
}
/// Confirmation modal metrics: 24px padding, 18px title, 13px description, 32px buttons.
use crate::view::widgets::controls::{ButtonVariant, DIALOG_GAP, DIALOG_PAD, DialogButton};
const DIALOG_TITLE_FS: f32 = FS_TITLE;
const DIALOG_TITLE_LH: f32 = LINE_H_TITLE;
const DIALOG_DESC_LH: f32 = LINE_H_BODY;
const DIALOG_BTN_H: f32 = CONTROL_LARGE;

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
        .fill(t().surface_raised)
        .border(t().border, 1.0)
        .radius(RADIUS_LG)
        .padding(edges(SPACE_MD, SPACE_MD, SPACE_MD, SPACE_MD))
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
        _ => lumen_i18n::tr_source(fallback),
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
                .map_or(0.0, |status| text_width(status, FS_CAPTION, false) + 12.0);
            text_width(&label, FS_BODY, false) + status + 36.0
        })
        .fold(MENU_W, f32::max);
    let w = widest.ceil().min(width - 16.0);
    let separators = 2.0;
    let h = items.len() as f32 * item_h() + separators * SEPARATOR_H + 2.0 * SPACE_MD;
    let mut menu = card(w, h)
        .key("scm.menu")
        .role("menu")
        .label(tr("scm.more_actions"));
    for (index, item) in items.iter().enumerate() {
        if index == 3 || index == 8 {
            menu = menu.child(
                col()
                    .size(Size::Fixed(w - 16.0), Size::Fixed(SEPARATOR_H))
                    .padding(edges(0.0, SPACE_XS, 0.0, SPACE_XS))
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
            .control()
            .size(Size::Fixed(w - 16.0), Size::Fixed(item_h()))
            .fill(if hovered {
                t().selected
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
            .align(Align::Center)
            .child(
                El::text(label, FS_BODY, if hovered { t().text } else { color })
                    .size(Size::Fixed(label_w), Size::Fixed(LINE_H_BODY)),
            )
            .child(spacer());
        if let Some(status) = item.status.as_ref().filter(|_| {
            !item.disabled
                || item.action != ScmAction::CommitPush && item.action != ScmAction::CommitSync
        }) {
            // What the label leaves in the row, less the padding and a gap.
            let budget = (w - 16.0 - 16.0 - label_w - 8.0).clamp(16.0, w * 0.5);
            let shown = fit_text(status, FS_CAPTION, budget, false);
            line = line.child(El::text(shown.clone(), FS_CAPTION, muted()).size(
                Size::Fixed(text_width(&shown, FS_CAPTION, false) + 1.0),
                Size::Fixed(LINE_H_SMALL),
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
    let separator = SEPARATOR_H;
    let h = entries.len() as f32 * item_h() + separator + 2.0 * SPACE_MD;
    let mut menu = card(w, h)
        .key("scm.overflow.menu")
        .role("menu")
        .label(tr("scm.more_actions"));
    for (index, (suffix, label_key, tip_key, _)) in entries.iter().enumerate() {
        if *suffix == "base" {
            menu = menu.child(
                col()
                    .size(Size::Fixed(w - 16.0), Size::Fixed(separator))
                    .padding(edges(0.0, SPACE_XS, 0.0, SPACE_XS))
                    .child(hairline(t().border, 1.0)),
            );
        }
        let suffix: &'static str = suffix;
        let key = format!("scm.overflow.{suffix}");
        let label = tr(label_key);
        let _ = tip_key;
        let hovered = is_hovered(state, &key);
        let label_w = text_width(&label, FS_BODY, false) + 1.0;
        let line = crate::view::widgets::press::Pressable::new(key, label.clone())
            .rest(if hovered {
                t().selected
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .role("menuitem")
                    .control()
                    .size(Size::Fixed(w - 16.0), Size::Fixed(item_h()))
                    .radius(RADIUS_SM)
                    .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                    .align(Align::Center)
                    .child(
                        El::text(label, FS_SMALL, fg_text())
                            .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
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
    let h = 2.0 * SPACE_MD
        + CONTROL
        + SPACE_XS
        + (shown + usize::from(default_row)).max(1) as f32 * CONTROL_COMPACT;
    state.report_scm_field_rect(
        ScmField::Filter,
        12.0 + SPACE_MD,
        y + SPACE_MD,
        (w - 2.0 * SPACE_MD).max(40.0),
        28.0,
    );
    let mut menu = card(w, h).gap(0.0).child(scm_filter_field(
        state,
        w - 2.0 * SPACE_MD,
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
                t().selected
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(
                        Size::Fixed(w - 2.0 * SPACE_MD),
                        Size::Fixed(CONTROL_COMPACT),
                    )
                    .radius(RADIUS_SM)
                    .padding(edges(SPACE_3XL, 0.0, SPACE_MD, 0.0))
                    .align(Align::Center)
                    .child(
                        El::text(tr("scm.use_default_branch"), FS_SMALL, muted())
                            .size(Size::Auto, Size::Fixed(LINE_H_SMALL)),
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
            El::text(&message, FS_CAPTION, muted())
                .size(
                    Size::Fixed(w - 2.0 * SPACE_MD),
                    Size::Fixed(CONTROL_COMPACT),
                )
                .padding(edges(SPACE_3XL, SPACE_XS, 0.0, 0.0)),
        );
    }
    for name in refs.iter().take(8) {
        let key = format!("scm.base.{name}");
        let hovered = is_hovered(state, &key);
        let selected = current.as_deref() == Some(*name);
        let label = fit_mono_head(name, FS_SMALL, w - 50.0);
        let pick = (*name).to_owned();
        menu = menu.child(
            crate::view::widgets::press::Pressable::new(key, (*name).to_owned())
                .rest(if hovered {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .checked(selected)
                        .size(
                            Size::Fixed(w - 2.0 * SPACE_MD),
                            Size::Fixed(CONTROL_COMPACT),
                        )
                        .radius(RADIUS_SM)
                        .padding(edges(SPACE_SM, 0.0, SPACE_MD, 0.0))
                        .gap(SPACE_XS)
                        .align(Align::Center)
                        .child(if selected {
                            El::icon(icons::svg(AppIcon::Check), ICON_SM, fg_text())
                        } else {
                            row().size(Size::Fixed(12.0), Size::Fixed(12.0))
                        })
                        .child({
                            let label_w = mono_width(&label, FS_SMALL) + 1.0;
                            El::mono(label, FS_SMALL, fg_text())
                                .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL))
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

/// The centred full-window confirmation modal (420px wide, 24px padding, 12px corners): the
/// discard/depth confirmations replace the panel card with a modal dialog over a full-window scrim.
pub(in crate::view) fn confirm_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    // A stopped action is asked about over everything else.
    if let Some(stop) = state.secret_stop() {
        return Some(super::source_control_secrets::stop_overlay(
            state, stop, width, height,
        ));
    }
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
    let body = match state.scm_discard_note() {
        Some(note) => format!("{body}\n{note}"),
        None => body,
    };
    let dialog_w = crate::view::widgets::frame::DialogWidth::Confirm.fit(width);
    let inner_w = (dialog_w - 42.0).max(80.0);
    let title_shown = fit_text(&title, DIALOG_TITLE_FS, inner_w, true);
    let lines: Vec<String> = wrap_to_width(&body, FS_BODY, inner_w, false)
        .into_iter()
        .take(8)
        .collect();
    let title_h = DIALOG_TITLE_LH;
    let desc_h = lines.len().max(1) as f32 * DIALOG_DESC_LH;
    let dialog_h =
        2.0 + DIALOG_PAD * 2.0 + title_h + SPACE_XS + desc_h + DIALOG_GAP + 8.0 + DIALOG_BTN_H;
    let left = ((width - dialog_w) / 2.0).round().max(8.0);
    let top = ((height - dialog_h) / 2.0).round().max(16.0);
    let mut panel = dialog_surface("scm.confirm.dialog")
        .padding(Edges::all(DIALOG_PAD))
        .gap(0.0)
        .size(Size::Fixed(dialog_w), Size::Fixed(dialog_h))
        .child(
            El::text(title_shown.clone(), DIALOG_TITLE_FS, fg_text())
                .semibold()
                .key("frame.title")
                .size(Size::Grow(1.0), Size::Fixed(title_h)),
        )
        .child(row().size(Size::Fixed(1.0), Size::Fixed(SPACE_XS)));
    for line in lines {
        panel = panel.child(
            El::text(line, FS_BODY, muted()).size(Size::Grow(1.0), Size::Fixed(DIALOG_DESC_LH)),
        );
    }
    panel = panel
        .child(row().size(Size::Fixed(1.0), Size::Fixed(DIALOG_GAP + 8.0)))
        .child(
            row()
                .key("frame.footer")
                .size(Size::Grow(1.0), Size::Fixed(DIALOG_BTN_H))
                .gap(SPACE_MD)
                .justify(Justify::End)
                .align(Align::Center)
                .child(
                    DialogButton::new(cancel_key, &tr("scm.cancel"), ButtonVariant::Outline)
                        .on_press(cancel)
                        .build(state),
                )
                .children(state.scm_discard_opens().map(|_| {
                    let label = tr("git.filter.open");
                    DialogButton::new("scm.confirm.open", &label, ButtonVariant::Outline)
                        .on_press(|s: &mut State| s.scm_discard_open())
                        .build(state)
                }))
                .child(
                    DialogButton::new(
                        go_key,
                        &verb,
                        if danger {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Primary
                        },
                    )
                    .on_press(go)
                    .build(state),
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
    Some(modal_overlay(
        width,
        height,
        scrim_el,
        panel.role("dialog").label(title_shown).absolute(left, top),
    ))
}
