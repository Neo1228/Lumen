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
use crate::view::theme::{
    FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, dim, edges, fg_text, muted, over,
};
use crate::view::widgets::{hairline, is_hovered, spacer};

use super::source_control_field::scm_filter_field;

const MENU_W: f32 = 232.0;
const ITEM_H: f32 = 28.0;

/// A click-away layer under a popover.
fn scrim(width: f32, height: f32) -> El {
    row()
        .key("scm.menu.scrim")
        .role("presentation")
        .size(Size::Fixed(width), Size::Fixed(height))
        .on_press(|s: &mut State| s.scm_close_menu())
        .absolute(0.0, 0.0)
}

fn card(width: f32, height: f32) -> El {
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().popover)
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(4.0, 4.0, 4.0, 4.0))
}

/// The label of a menu row; the rows added by the depth views come from the catalog.
fn menu_label(action: ScmAction, fallback: &'static str) -> String {
    match action {
        ScmAction::Stash => tr("git.menu.stash"),
        ScmAction::UndoCommit => tr("git.menu.undo"),
        ScmAction::RebaseBase => tr("git.menu.rebase"),
        ScmAction::CreatePr => tr("git.menu.pr"),
        _ => fallback.to_owned(),
    }
}

/// The commit button's menu, `y` below the top of the panel.
pub(super) fn commit_menu(state: &State, width: f32, y: f32) -> El {
    let items = state.scm_menu_items();
    let w = MENU_W.min(width - 16.0);
    let separators = 2.0;
    let h = items.len() as f32 * ITEM_H + separators * 9.0 + 8.0 + 2.0;
    let mut menu = card(w, h)
        .key("scm.menu")
        .role("menu")
        .label(tr("scm.more_actions"));
    for (index, item) in items.iter().enumerate() {
        if index == 3 || index == 8 {
            menu = menu.child(
                col()
                    .size(Size::Fixed(w - 10.0), Size::Fixed(9.0))
                    .padding(edges(0.0, 4.0, 0.0, 4.0))
                    .child(hairline(t().border, 1.0)),
            );
        }
        let key = format!("scm.menu.{:?}", item.action);
        let hovered = is_hovered(state, &key) && !item.disabled;
        let action: ScmAction = item.action;
        let color = if item.disabled { dim() } else { fg_text() };
        let label = menu_label(item.action, item.label);
        let label_w = text_width(&label, FS_SMALL, false) + 1.0;
        let mut line = row()
            .button(key, label.clone())
            .role("menuitem")
            .size(Size::Fixed(w - 10.0), Size::Fixed(ITEM_H))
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
                    FS_SMALL,
                    if hovered {
                        t().accent_foreground
                    } else {
                        color
                    },
                )
                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
            )
            .child(spacer());
        if let Some(status) = item.status.as_ref().filter(|_| {
            !item.disabled
                || item.action != ScmAction::CommitPush && item.action != ScmAction::CommitSync
        }) {
            // What the label leaves in the row, less the padding and a gap.
            let budget = (w - 10.0 - 16.0 - label_w - 8.0).clamp(16.0, w * 0.5);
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
    let entries: [(&'static str, &'static str, &'static str, u8); 5] = [
        ("history", "git.view.history", "scm.overflow.history", 0),
        ("stashes", "git.view.stashes", "scm.overflow.stashes", 0),
        ("branches", "git.view.branches", "scm.overflow.branches", 0),
        ("base", "scm.change_base", "scm.overflow.base", 1),
        ("refresh", "scm.refresh", "scm.overflow.refresh", 0),
    ];
    let separator = 9.0;
    let h = entries.len() as f32 * ITEM_H + separator + 8.0 + 2.0;
    let mut menu = card(w, h)
        .key("scm.overflow.menu")
        .role("menu")
        .label(tr("scm.more_actions"));
    for (index, (suffix, label_key, tip_key, _)) in entries.iter().enumerate() {
        if *suffix == "base" {
            menu = menu.child(
                col()
                    .size(Size::Fixed(w - 10.0), Size::Fixed(separator))
                    .padding(edges(0.0, 4.0, 0.0, 4.0))
                    .child(hairline(t().border, 1.0)),
            );
        }
        let suffix: &'static str = *suffix;
        let key = format!("scm.overflow.{suffix}");
        let label = tr(label_key);
        let _ = tip_key;
        let hovered = is_hovered(state, &key);
        let label_w = text_width(&label, FS_SMALL, false) + 1.0;
        let line = row()
            .button(key.clone(), label.clone())
            .role("menuitem")
            .size(Size::Fixed(w - 10.0), Size::Fixed(ITEM_H))
            .fill(if hovered {
                t().accent
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .padding(edges(8.0, 0.0, 8.0, 0.0))
            .align(Align::Center)
            .on_press(move |s: &mut State| match suffix {
                "history" => s.scm_set_view(ScmView::History),
                "stashes" => s.scm_set_view(ScmView::Stashes),
                "branches" => s.scm_set_view(ScmView::Branches),
                "base" => s.scm_toggle_menu(ScmMenu::BaseRef),
                _ => {
                    s.scm_close_menu();
                    s.scm_refresh_now();
                }
            })
            .child(
                El::text(label, FS_SMALL, fg_text()).size(Size::Fixed(label_w), Size::Fixed(16.0)),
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
            row()
                .button("scm.base.default", tr("scm.use_default_branch"))
                .size(Size::Fixed(w - 10.0), Size::Fixed(26.0))
                .fill(if hovered {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM)
                .padding(edges(22.0, 0.0, 8.0, 0.0))
                .align(Align::Center)
                .on_press(|s: &mut State| s.scm_pick_base(None))
                .child(
                    El::text(tr("scm.use_default_branch"), FS_SMALL, muted())
                        .size(Size::Auto, Size::Fixed(16.0)),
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
            row()
                .button(key, (*name).to_owned())
                .checked(selected)
                .size(Size::Fixed(w - 10.0), Size::Fixed(26.0))
                .fill(if hovered {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM)
                .padding(edges(6.0, 0.0, 8.0, 0.0))
                .gap(4.0)
                .align(Align::Center)
                .on_press(move |s: &mut State| s.scm_pick_base(Some(pick.clone())))
                .child(if selected {
                    El::icon(icons::svg(AppIcon::Check), 12.0, fg_text())
                } else {
                    row().size(Size::Fixed(12.0), Size::Fixed(12.0))
                })
                .child({
                    let label_w = mono_width(&label, FS_TINY + 0.5) + 1.0;
                    El::mono(label, FS_TINY + 0.5, fg_text())
                        .size(Size::Fixed(label_w), Size::Fixed(16.0))
                }),
        );
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(panel_h))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(scrim(width, panel_h).absolute(0.0, 0.0))
        .child(menu.absolute(12.0, y))
}

/// The discard confirmation: nothing is thrown away before the second click.
pub(super) fn confirm_card(state: &State, width: f32, y: f32) -> El {
    let Some(confirm) = state.scm().confirm() else {
        return row().size(Size::Fixed(0.0), Size::Fixed(0.0));
    };
    let (title, body, verb) = match confirm {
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
    };
    let w = (width - 24.0).max(160.0);
    let lines: Vec<String> = wrap_to_width(&body, FS_TINY, w - 24.0, false)
        .into_iter()
        .take(6)
        .collect();
    let h = 12.0 + 18.0 + 6.0 + lines.len() as f32 * 16.0 + 12.0 + 28.0 + 12.0;
    let cancel_hover = is_hovered(state, "scm.confirm.cancel");
    let go_hover = is_hovered(state, "scm.confirm.go");
    let destructive = t().destructive;
    let mut card_el = col()
        .size(Size::Fixed(w), Size::Fixed(h))
        .fill(t().popover)
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(12.0, 12.0, 12.0, 12.0))
        .gap(0.0)
        .child(
            El::text(&title, FS_SMALL + 1.0, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(18.0)),
        )
        .child(row().size(Size::Fixed(1.0), Size::Fixed(6.0)));
    for line in lines {
        card_el = card_el
            .child(El::text(line, FS_TINY, muted()).size(Size::Grow(1.0), Size::Fixed(16.0)));
    }
    card_el = card_el
        .child(row().size(Size::Fixed(1.0), Size::Fixed(12.0)))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(28.0))
                .gap(8.0)
                .justify(Justify::End)
                .align(Align::Center)
                .child(
                    row()
                        .button("scm.confirm.cancel", tr("scm.cancel"))
                        .size(Size::Fixed(64.0), Size::Fixed(28.0))
                        .border(over(t().input, t().popover), 1.0)
                        .fill(if cancel_hover {
                            mix_alpha(t().input, 50.0, t().input.a)
                        } else {
                            Color::TRANSPARENT
                        })
                        .radius(RADIUS_MD)
                        .center()
                        .on_press(|s: &mut State| s.scm_cancel_confirm())
                        .child(
                            El::text(tr("scm.cancel"), FS_TINY, fg_text())
                                .medium()
                                .fit_content(),
                        ),
                )
                .child(
                    row()
                        .button("scm.confirm.go", &verb)
                        .size(
                            Size::Fixed(text_width(&verb, FS_TINY, true) + 28.0),
                            Size::Fixed(28.0),
                        )
                        .fill(if go_hover {
                            mix_alpha(destructive, 85.0, 255)
                        } else {
                            destructive
                        })
                        .radius(RADIUS_MD)
                        .center()
                        .on_press(|s: &mut State| s.scm_confirm())
                        .child(
                            El::text(&verb, FS_TINY, Color::rgb(255, 255, 255))
                                .medium()
                                .fit_content(),
                        ),
                ),
        );
    col()
        .size(Size::Fixed(width), Size::Fixed(y + h + 600.0))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(
            row()
                .key("scm.confirm.scrim")
                .size(Size::Fixed(width), Size::Fixed(y + h + 600.0))
                .fill(Color::rgba(0, 0, 0, 90))
                .absolute(0.0, 0.0),
        )
        .child(card_el.absolute(12.0, y))
}
