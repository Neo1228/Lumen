//! The Source Control panel: everything under the activity bar.

use super::*;
use crate::view::theme::{
    CONTROL_COMPACT, FS_SMALL, ICON_MD, LINE_H_SMALL, RADIUS_SM, SPACE_2XS, SPACE_MD, SPACE_SM,
    SPACE_XS, divider, edges, fg_text, inspector_surface,
};

/// Everything under the activity bar while the Source Control tab shows.
pub(in crate::view) fn inspector_source_control(state: &State, width: f32, height: f32) -> El {
    // With diffs in the centre the panel keeps listing the changes.
    if !state.editor_in_centre() {
        if state.conflict().is_some() {
            return super::super::diff::inspector_conflict(state, width, height);
        }
        if state.diff().is_some() {
            return super::super::diff::inspector_diff(state, width, height);
        }
    }
    let scm = state.scm();
    let mut panel = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(inspector_surface())
        .clip();
    let mut used = 0.0_f32;
    match (scm.load(), state.scm_snapshot()) {
        (ScmLoad::NotRepo, _) => {
            return panel.child(panel_note(
                width,
                height,
                &tr("scm.not_repo"),
                &tr("scm.not_repo_detail"),
                None,
            ));
        }
        (ScmLoad::Failed(said), None) => {
            let retry = tr("scm.retry");
            return panel.child(panel_note(
                width,
                height,
                &tr("scm.could_not_read"),
                said,
                Some(("scm.retry", &retry, |s: &mut State| s.scm_refresh_now())),
            ));
        }
        (_, None) => {
            return panel.child(panel_note(width, height, &tr("scm.reading_repo"), "", None));
        }
        _ => {}
    }
    if let Some(dialog) = super::super::source_control_pr::pr_dialog(state, width, height) {
        return dialog;
    }
    let branch = branch_block(state, width);
    used += BRANCH_H;
    panel = panel.child(branch);
    let view = state.scm_depth().view();
    let mut commit_h = 0.0;
    if view == ScmView::Changes {
        let (commit, h) = commit_block(state, width);
        commit_h = h;
        used += commit_h;
        panel = panel.child(commit);
        let shelf_h = super::super::source_control_list::notes_shelf_height(state);
        let bulk = super::super::source_control_bulk::bulk_bar(state, width);
        let bulk_h = bulk
            .as_ref()
            .map_or(0.0, |_| super::super::source_control_bulk::BULK_H);
        panel = panel.child(super::super::source_control_scope::scope_bar(state, width));
        used += super::super::source_control_scope::SCOPE_H;
        let list_h = (height - used - shelf_h - bulk_h).max(60.0);
        if let Some(bulk) = bulk {
            panel = panel.child(bulk);
        }
        panel = panel.child(super::super::source_control_list::file_list(
            state, width, list_h,
        ));
        if shelf_h > 0.0 {
            panel = panel.child(super::super::source_control_list::notes_shelf(
                state, width, shelf_h,
            ));
        }
    } else {
        // A commit's own header already has the back arrow: one back row, not two.
        let commit_open = view == ScmView::History && state.scm_depth().selected_commit().is_some();
        let head_h = if commit_open { 0.0 } else { SUBVIEW_HEAD_H };
        if !commit_open {
            panel = panel.child(subview_header(state, width));
        }
        let body_h = (height - BRANCH_H - head_h).max(60.0);
        panel = panel.child(match view {
            ScmView::History => {
                super::super::source_control_history::history_body(state, width, body_h)
            }
            ScmView::Stashes => {
                super::super::source_control_refs::stashes_body(state, width, body_h)
            }
            _ => super::super::source_control_refs::branches_body(state, width, body_h),
        });
    }
    if let Some(menu) = scm.menu() {
        panel = match menu {
            ScmMenu::Commit => panel.child(super::super::source_control_menus::commit_menu(
                state,
                width,
                BRANCH_H + commit_button_y(state, width) + 24.0 + 4.0,
            )),
            ScmMenu::Scope => panel.child(super::super::source_control_scope::scope_menu(
                state,
                width,
                BRANCH_H + commit_h + super::super::source_control_scope::SCOPE_H - 4.0,
                height,
            )),
            ScmMenu::BaseRef => panel.child(super::super::source_control_menus::base_menu(
                state,
                width,
                BRANCH_H - 4.0,
                height,
            )),
            ScmMenu::Overflow => {
                let menu_y = if view == ScmView::Changes {
                    BRANCH_H + commit_h + super::super::source_control_scope::SCOPE_H - 4.0
                } else {
                    BRANCH_H + SUBVIEW_HEAD_H - 4.0
                };
                panel.child(super::super::source_control_menus::overflow_menu(
                    state, width, menu_y, height,
                ))
            }
        };
    }
    let fields = [ScmField::Message, ScmField::Filter];
    let keys = [fields[0].key(), fields[1].key()];
    for (field, rect) in fields.into_iter().zip(key_rects(&panel, &keys)) {
        if let Some((x, y, w, h)) = rect {
            state.report_scm_field_rect(field, x, y, w, h);
        }
    }
    panel
}

/// Header of the History, Stashes and Branches sub-views: back to Changes and the overflow menu.
pub(super) fn subview_header(state: &State, width: f32) -> El {
    let back_key = "scm.view.back";
    let back_hover = is_hovered(state, back_key);
    let back = tr("git.view.changes");
    let back_w = text_width(&back, FS_SMALL, true).ceil() + 1.0;
    let overflow_open = state.scm().menu() == Some(ScmMenu::Overflow);
    let overflow_hover = is_hovered(state, "scm.overflow") || overflow_open;
    col()
        .size(Size::Fixed(width), Size::Fixed(SUBVIEW_HEAD_H))
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(SUBVIEW_HEAD_H - 1.0))
                .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                .gap(SPACE_2XS)
                .align(Align::Center)
                .child(
                    crate::view::widgets::press::Pressable::new(back_key, back.clone())
                        .rest(if back_hover {
                            t().selected
                        } else {
                            Color::TRANSPARENT
                        })
                        .build(
                            row()
                                .size(Size::Fixed(back_w + 30.0), Size::Fixed(CONTROL_COMPACT))
                                .radius(RADIUS_SM)
                                .padding(edges(SPACE_XS, 0.0, SPACE_SM, 0.0))
                                .gap(SPACE_XS)
                                .align(Align::Center)
                                .child(El::icon(icons::svg(AppIcon::ChevronLeft), ICON_MD, muted()))
                                .child(
                                    El::text(back, FS_SMALL, fg_text())
                                        .medium()
                                        .size(Size::Fixed(back_w), Size::Fixed(LINE_H_SMALL)),
                                ),
                            |s: &mut State| s.scm_set_view(ScmView::Changes),
                        ),
                )
                .child(spacer())
                .child(
                    crate::view::widgets::controls::icon_button(
                        state,
                        IconButtonSpec::new(
                            "scm.overflow",
                            &tr("scm.more_actions"),
                            icons::svg(AppIcon::Ellipsis),
                        )
                        .icon_size(ICON_MD)
                        .ink(muted())
                        .fill(if overflow_hover {
                            t().selected
                        } else {
                            Color::TRANSPARENT
                        })
                        .radius(RADIUS_SM),
                        |s: &mut State| s.scm_toggle_menu(ScmMenu::Overflow),
                    )
                    .checked(overflow_open),
                ),
        )
        .child(hairline(divider(), 1.0))
}
