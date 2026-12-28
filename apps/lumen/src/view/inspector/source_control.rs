//! The Source Control tab of the right inspector: the
//! activity bar with its tab pills, the branch row, the commit box with its button and menu, and
//! the windowed list of changed files. Lists, popovers and the notes shelf live in the
//! `source_control_*` siblings; the diff a row opens is `diff.rs`.

use super::fit_path::text_width;
use super::source_control_field::{field_height, field_rows, scm_text_field_rows};
use super::source_control_icons as glyphs;
use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    InspectorTab, NoticeKind, PrimaryKind, ScmArea, ScmField, ScmKind, ScmLoad, ScmMenu, ScmView,
};
use crate::theme_tokens::{mix, mix_alpha};
use crate::view::field::key_rects;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::metrics::{
    ACTION_BTN_PX, TAB_HIT_H_PX, TAB_HIT_W_PX, TAB_ICON_PX, TAB_PILL_PX,
};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_head, fit_text, mono_width, wrap_to_width};
use crate::view::theme::{
    FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, dim, divider, edges, fg_text, inspector_surface,
    muted, over, sidebar_surface,
};
use crate::view::theme::{ICON_MD, ICON_SM, ICON_XS};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::panel_note;
use crate::view::widgets::{hairline, is_hovered, spacer};

/// Height of the branch context block: the HEAD row and the status line.
pub(super) const BRANCH_H: f32 = 52.0;
/// Height of the History/Stashes/Branches sub-view header row.
pub(super) const SUBVIEW_HEAD_H: f32 = 36.0;

/// Git status colours for a status letter and its row icon.
pub(in crate::view) fn git_color(kind: ScmKind) -> Color {
    let dark = t().dark;
    let pick = |dark_rgb: (u8, u8, u8), light_rgb: (u8, u8, u8)| {
        let (r, g, b) = if dark { dark_rgb } else { light_rgb };
        Color::rgb(r, g, b)
    };
    match kind {
        ScmKind::Modified | ScmKind::TypeChanged => pick((0xe2, 0xc0, 0x8d), (0x89, 0x55, 0x03)),
        ScmKind::Added => pick((0x81, 0xb8, 0x8b), (0x4d, 0x6c, 0x0a)),
        ScmKind::Deleted => pick((0xc7, 0x4e, 0x39), (0xad, 0x07, 0x07)),
        ScmKind::Renamed | ScmKind::Copied => pick((0x73, 0xc9, 0x91), (0x00, 0x7a, 0xcc)),
        ScmKind::Untracked => pick((0x73, 0xc9, 0x91), (0x00, 0x71, 0x00)),
        ScmKind::Conflict => t().destructive,
    }
}

/// An icon button for a glyph that is not an `AppIcon` (`icon-xs`: 24px, 12-14px glyph).
pub(super) fn glyph_button(
    state: &State,
    key: &str,
    glyph: &'static str,
    label: &str,
    size: f32,
    color: Color,
) -> El {
    let hovered = is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .size(Size::Fixed(ACTION_BTN_PX), Size::Fixed(ACTION_BTN_PX))
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .center()
        .child(El::icon(
            glyph,
            size,
            if hovered {
                t().accent_foreground
            } else {
                color
            },
        ))
}

/// Which of `count` tabs get a slot in a bar `room` wide, and whether the rest need the overflow
/// button. The active tab always keeps a slot.
fn tab_slots(count: usize, active: Option<usize>, room: f32) -> (Vec<usize>, bool) {
    let fits = (room / TAB_HIT_W_PX).floor().max(0.0) as usize;
    if count <= fits {
        return ((0..count).collect(), false);
    }
    // One slot goes to the overflow button.
    let mut shown: Vec<usize> = (0..fits.saturating_sub(1).max(1).min(count)).collect();
    if let Some(active) = active
        && !shown.contains(&active)
        && let Some(last) = shown.last_mut()
    {
        *last = active;
    }
    (shown, true)
}

/// The tab pills of the right inspector's activity bar (`activity-bar-buttons.tsx`: a 36x36 hit
/// area around a 28px `rounded-md` pill and a 14px icon), `room` wide at most: tabs that do not
/// fit move into an overflow menu.
pub(in crate::view) fn activity_tabs(state: &State, active: InspectorTab, room: f32) -> El {
    // `None` is the checks panel, which lies over whichever tab was showing.
    let mut tabs: Vec<(Option<InspectorTab>, &'static str, String, AppIcon)> = vec![
        (
            Some(InspectorTab::Files),
            "inspector.tab.files",
            tr("scm.tab.files"),
            AppIcon::Files,
        ),
        (
            Some(InspectorTab::Agents),
            "inspector.tab.agents",
            tr("agents.continue_session"),
            AppIcon::History,
        ),
        (
            Some(InspectorTab::SourceControl),
            "inspector.tab.source-control",
            tr("scm.tab.source_control"),
            AppIcon::GitBranch,
        ),
        (
            None,
            "inspector.tab.checks",
            tr("forge.checks.checks"),
            AppIcon::ListChecks,
        ),
        (
            Some(InspectorTab::Search),
            "inspector.tab.search",
            tr("scm.tab.search"),
            AppIcon::Search,
        ),
        (
            Some(InspectorTab::Notes),
            "inspector.tab.notes",
            tr("scm.tab.notes"),
            AppIcon::FileText,
        ),
    ];
    if !state.plugin_dock_panels().is_empty() {
        tabs.push((
            Some(InspectorTab::Plugins),
            "inspector.tab.plugins",
            tr("scm.tab.plugins"),
            AppIcon::Plug,
        ));
    }
    // Source Control and Checks have nothing to work on outside a repository.
    if !state.workspace_has_repo() {
        tabs.retain(|(tab, ..)| !matches!(tab, Some(InspectorTab::SourceControl) | None));
    }
    let active = (!state.forge_checks().open).then_some(active);
    let at = tabs.iter().position(|(tab, ..)| *tab == active);
    let (shown, overflow) = tab_slots(tabs.len(), at, room);
    let hidden: Vec<&'static str> = tabs
        .iter()
        .enumerate()
        .filter(|(index, _)| !shown.contains(index))
        .map(|(_, (tab, ..))| tab.map_or("checks", InspectorTab::key))
        .collect();
    let mut bar = row().size(
        Size::Fixed(TAB_HIT_W_PX * (shown.len() + usize::from(overflow)) as f32),
        Size::Fixed(TAB_HIT_H_PX),
    );
    for (tab, key, label, icon) in shown.iter().filter_map(|&index| tabs.get(index).cloned()) {
        let is_active = tab == active;
        let hovered = is_hovered(state, key);
        let fill = if is_active {
            mix(t().foreground, sidebar_surface(), 7.0)
        } else if hovered {
            mix(t().foreground, sidebar_surface(), 4.0)
        } else {
            Color::TRANSPARENT
        };
        let color = if is_active || hovered {
            t().tab_active_foreground
        } else {
            t().tab_inactive_foreground
        };
        let hit = crate::view::widgets::press::Pressable::new(key, &label).build(
            row()
                .checked(is_active)
                .size(Size::Fixed(TAB_HIT_W_PX), Size::Fixed(TAB_HIT_H_PX))
                .center()
                .child(
                    row()
                        .size(Size::Fixed(TAB_PILL_PX), Size::Fixed(TAB_PILL_PX))
                        .fill(fill)
                        .radius(RADIUS_MD)
                        .center()
                        .child(El::icon(icons::svg(icon), TAB_ICON_PX, color)),
                ),
            move |s: &mut State| match tab {
                Some(tab) => s.set_inspector_tab(tab),
                None => s.show_checks_tab(),
            },
        );
        bar = bar.child(hit);
    }
    if overflow {
        bar = bar.child(overflow_tab(state, hidden));
    }
    bar
}

/// The button listing the tabs that did not fit.
fn overflow_tab(state: &State, hidden: Vec<&'static str>) -> El {
    let key = "inspector.tab.more";
    let hovered = is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key, tr("overlays.more_tabs")).build(
        row()
            .size(Size::Fixed(TAB_HIT_W_PX), Size::Fixed(TAB_HIT_H_PX))
            .center()
            .child(
                row()
                    .size(Size::Fixed(TAB_PILL_PX), Size::Fixed(TAB_PILL_PX))
                    .fill(if hovered {
                        mix(t().foreground, sidebar_surface(), 4.0)
                    } else {
                        Color::TRANSPARENT
                    })
                    .radius(RADIUS_MD)
                    .center()
                    .child(El::icon(
                        glyphs::ELLIPSIS,
                        TAB_ICON_PX,
                        if hovered {
                            t().tab_active_foreground
                        } else {
                            t().tab_inactive_foreground
                        },
                    )),
            ),
        move |s: &mut State| s.open_inspector_tabs_menu(&hidden),
    )
}

/// Tooltips of the tab's controls.
pub(in crate::view) fn tooltip(state: &State, key: &str) -> Option<String> {
    let mod_key = if cfg!(target_os = "macos") {
        "⌘⇧"
    } else {
        "Ctrl+Shift+"
    };
    Some(match key {
        "inspector.tab.files" => tr_args(
            "sidebar_home.tab.explorer_key",
            &[("key", Arg::Str(mod_key))],
        ),
        "inspector.tab.agents" => tr("agents.continue_session"),
        "inspector.tab.checks" => tr("forge.checks.checks"),
        "inspector.tab.source-control" => {
            tr_args("scm.tab.source_control_key", &[("key", Arg::Str(mod_key))])
        }
        "inspector.tab.search" => {
            tr_args("sidebar_home.tab.search_key", &[("key", Arg::Str(mod_key))])
        }
        "inspector.tab.notes" => tr("scm.tab.notes"),
        "inspector.tab.plugins" => tr("scm.tab.plugins"),
        "inspector.tab.more" => tr("overlays.more_tabs"),
        "scm.refresh" => tr("scm.refresh"),
        "scm.base" => tr("scm.change_base"),
        "scm.scope" => tr("scm.scope.pick"),
        "scm.overflow" => tr("scm.more_actions"),
        "scm.history.open" => tr("git.view.history"),
        "scm.overflow.history" => tr("git.view.history"),
        "scm.overflow.stashes" => tr("git.view.stashes"),
        "scm.overflow.branches" => tr("git.view.branches"),
        "scm.overflow.base" => tr("scm.change_base"),
        "scm.overflow.refresh" => tr("scm.refresh"),
        "scm.filter.toggle" => tr("scm.filter_files"),
        "scm.filter.clear" => tr("scm.scope.clear"),
        "scm.compare.retry" => tr("scm.retry"),
        "scm.scope.clear" => tr("scm.scope.clear"),
        "scm.chevron" => tr("scm.more_actions"),
        "scm.primary" => state.scm_primary().title,
        "scm.notice.dismiss" => tr("scm.dismiss"),
        "scm.confirm.cancel" => tr("scm.cancel"),
        "scm.notes.copy" => tr("scm.copy_notes"),
        "scm.notes.clear-sent" => tr("git.scm.clear_sent_notes"),
        "scm.notes.send" => tr("scm.send_notes"),
        "scm.notes.toggle" => tr("scm.review_notes"),
        "scm.tree" => {
            if state.scm().tree_mode() {
                tr("scm.show_flat")
            } else {
                tr("scm.show_tree")
            }
        }
        "scm.create-pr" => {
            if !state.scm().compare().is_some_and(|c| c.ahead > 0) {
                tr("git.scm.create_pr_blocked_sync")
            } else if state.scm_snapshot().is_some_and(|snap| {
                snap.count(ScmArea::Changes)
                    + snap.count(ScmArea::Staged)
                    + snap.count(ScmArea::Untracked)
                    + snap.count(ScmArea::Conflicts)
                    > 0
            }) {
                tr("git.scm.create_pr_blocked_dirty")
            } else {
                tr("scm.create_pr")
            }
        }
        "scm.ai-commit" => {
            if state.scm().ai_commit_pending() {
                tr("scm.drafting")
            } else {
                tr("scm.generate_commit")
            }
        }
        "scm.diff.wrap" => tr("scm.wrap_lines"),
        "scm.diff.full-file" => tr("scm.whole_file"),
        "scm.conflict.back" => tr("scm.back_to_scm"),
        "scm.conflict.stage" => tr("scm.stage_resolved"),
        _ if key.starts_with("scm.commit.") || key.starts_with("scm.history.") => {
            return super::source_control_history::tooltip(state, key);
        }
        _ if key.starts_with("scm.bulk.") || key == "scm.recovery.dismiss" => {
            return super::source_control_bulk::tooltip(key);
        }
        _ if key.starts_with("scm.branch.") => {
            return super::source_control_refs::tooltip(state, key);
        }
        _ if key.starts_with("scm.pr.") => return super::source_control_pr::tooltip(key),
        _ => {
            // A file or folder row: the full path, since the row cuts long names.
            if let Some(tail) = key
                .strip_prefix("scm.row.")
                .or_else(|| key.strip_prefix("scm.dir."))
                && !key.contains('|')
            {
                return tail.split_once('.').map(|(_, path)| path.to_owned());
            }
            return row_tooltip(key);
        }
    })
}

fn row_tooltip(key: &str) -> Option<String> {
    let (_, action) = key.rsplit_once('|')?;
    Some(match action {
        "select" => tr("git.bulk.select"),
        "stage" => tr("scm.action.stage"),
        "unstage" => tr("scm.action.unstage"),
        "discard" => tr("scm.action.discard"),
        "delete" => tr("scm.action.delete"),
        "stage-all" => tr("scm.action.stage_all"),
        "unstage-all" => tr("scm.action.unstage_all"),
        "discard-all" => tr("scm.action.discard_all"),
        "delete-all" => tr("scm.action.delete_all"),
        "note-delete" => tr("scm.action.note_delete"),
        "note-edit" => tr("inspector.diff.edit_note"),
        "stage-folder" => tr("scm.action.stage_folder"),
        "unstage-folder" => tr("scm.action.unstage_folder"),
        "discard-folder" => tr("scm.action.discard_folder"),
        "stage-hunk" => tr("scm.action.stage_hunk"),
        "unstage-hunk" => tr("scm.action.unstage_hunk"),
        "discard-hunk" => tr("scm.action.discard_hunk"),
        "add-note" => tr("scm.action.add_note"),
        "ours" => tr("scm.action.ours"),
        "theirs" => tr("scm.action.theirs"),
        "both" => tr("scm.action.both"),
        _ => return None,
    })
}

/// The diff or conflict view in the centre pane.
pub(in crate::view) fn centre_diff(state: &State, width: f32, height: f32) -> El {
    if state.conflict().is_some() {
        return super::diff::inspector_conflict(state, width, height);
    }
    if state.diff().is_some() {
        return super::diff::inspector_diff(state, width, height);
    }
    col().size(Size::Fixed(width), Size::Fixed(height))
}

/// Everything under the activity bar while the Source Control tab shows.
pub(in crate::view) fn inspector_source_control(state: &State, width: f32, height: f32) -> El {
    // With diffs in the centre the panel keeps listing the changes.
    if !state.editor_in_centre() {
        if state.conflict().is_some() {
            return super::diff::inspector_conflict(state, width, height);
        }
        if state.diff().is_some() {
            return super::diff::inspector_diff(state, width, height);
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
    if let Some(dialog) = super::source_control_pr::pr_dialog(state, width, height) {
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
        let shelf_h = super::source_control_list::notes_shelf_height(state);
        let bulk = super::source_control_bulk::bulk_bar(state, width);
        let bulk_h = bulk
            .as_ref()
            .map_or(0.0, |_| super::source_control_bulk::BULK_H);
        panel = panel.child(super::source_control_scope::scope_bar(state, width));
        used += super::source_control_scope::SCOPE_H;
        let list_h = (height - used - shelf_h - bulk_h).max(60.0);
        if let Some(bulk) = bulk {
            panel = panel.child(bulk);
        }
        panel = panel.child(super::source_control_list::file_list(state, width, list_h));
        if shelf_h > 0.0 {
            panel = panel.child(super::source_control_list::notes_shelf(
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
            ScmView::History => super::source_control_history::history_body(state, width, body_h),
            ScmView::Stashes => super::source_control_refs::stashes_body(state, width, body_h),
            _ => super::source_control_refs::branches_body(state, width, body_h),
        });
    }
    if let Some(menu) = scm.menu() {
        panel = match menu {
            ScmMenu::Commit => panel.child(super::source_control_menus::commit_menu(
                state,
                width,
                BRANCH_H + commit_button_y(state, width) + 24.0 + 4.0,
            )),
            ScmMenu::Scope => panel.child(super::source_control_scope::scope_menu(
                state,
                width,
                BRANCH_H + commit_h + super::source_control_scope::SCOPE_H - 4.0,
                height,
            )),
            ScmMenu::BaseRef => panel.child(super::source_control_menus::base_menu(
                state,
                width,
                BRANCH_H - 4.0,
                height,
            )),
            ScmMenu::Overflow => {
                let menu_y = if view == ScmView::Changes {
                    BRANCH_H + commit_h + super::source_control_scope::SCOPE_H - 4.0
                } else {
                    BRANCH_H + SUBVIEW_HEAD_H - 4.0
                };
                panel.child(super::source_control_menus::overflow_menu(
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

/// `branch-context-row.tsx`: the HEAD row (branch or detached badge, ahead/behind, refresh) and a
/// quiet status line with the comparison base.
fn branch_block(state: &State, width: f32) -> El {
    let snapshot = state.scm_snapshot();
    let inner = (width - 24.0).max(80.0);
    // Row A (28px): branch button on the left, "Create PR" on the right. Row B (20px): compare
    // stats against the base on the left, the line totals of the working tree on the right.
    let compare_ahead = state.scm().compare().map_or(0, |c| c.ahead);
    let has_branch = snapshot.is_some_and(|s| !s.detached && s.branch.is_some());
    let dirty = snapshot.is_some_and(|s| {
        s.count(ScmArea::Changes)
            + s.count(ScmArea::Staged)
            + s.count(ScmArea::Untracked)
            + s.count(ScmArea::Conflicts)
            > 0
    });
    let can_create_pr =
        has_branch && snapshot.is_some_and(|s| s.has_commits) && compare_ahead > 0 && !dirty;
    let pr_label = tr("scm.create_pr");
    let pr_w = if has_branch {
        (text_width(&pr_label, FS_TINY, true) + 17.0).ceil()
    } else {
        0.0
    };
    let branch_budget = (inner - if has_branch { pr_w + 8.0 } else { 0.0 } - 4.0).max(40.0);
    let mut head = row()
        .size(Size::Fixed(inner), Size::Fixed(28.0))
        .align(Align::Center)
        .gap(2.0);
    match snapshot {
        Some(s) if s.detached => {
            let color = git_color(ScmKind::Modified);
            let label = if s.head.is_empty() {
                tr("scm.detached")
            } else {
                tr_args("scm.detached_with_head", &[("head", Arg::Str(&s.head))])
            };
            let shown = fit_text(&label, FS_TINY, branch_budget - 16.0, false);
            let shown_w = text_width(&shown, FS_TINY, true).ceil() + 1.0;
            head = head
                .child(El::icon(icons::svg(AppIcon::GitCommit), ICON_SM, color))
                .child(
                    El::text(shown, FS_TINY, color)
                        .medium()
                        .size(Size::Fixed(shown_w), Size::Fixed(16.0)),
                );
        }
        Some(s) => {
            let name = s.branch.clone().unwrap_or_else(|| tr("scm.no_branch"));
            let shown = fit_mono_head(&name, FS_SMALL, branch_budget - 30.0);
            let shown_w = mono_width(&shown, FS_SMALL).ceil() + 1.0;
            let hovered = is_hovered(state, "scm.branch");
            head = head.child(
                crate::view::widgets::press::Pressable::new("scm.branch", tr("git.view.branches"))
                    .rest(if hovered {
                        t().accent
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .size(Size::Fixed(shown_w + 30.0), Size::Fixed(24.0))
                            .radius(RADIUS_MD)
                            .padding(edges(0.0, 0.0, 0.0, 0.0))
                            .align(Align::Center)
                            .gap(2.0)
                            .child(El::icon(icons::svg(AppIcon::GitBranch), ICON_SM, muted()))
                            .child(
                                El::mono(shown, FS_SMALL, fg_text())
                                    .size(Size::Fixed(shown_w), Size::Fixed(16.0)),
                            )
                            .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_SM, muted())),
                        |s: &mut State| s.scm_set_view(ScmView::Branches),
                    ),
            );
        }
        None => {}
    }
    head = head.child(spacer());
    if has_branch {
        let hovered = is_hovered(state, "scm.create-pr");
        // Unavailable reads as an empty outline with dim words, not as a grey button.
        let fill = if !can_create_pr {
            Color::TRANSPARENT
        } else if hovered {
            mix_alpha(t().primary, 90.0, 255)
        } else {
            t().primary
        };
        let mut button =
            crate::view::widgets::press::Pressable::new("scm.create-pr", pr_label.clone())
                .frame(row())
                .size(Size::Fixed(pr_w), Size::Fixed(24.0))
                .fill(fill)
                .radius(RADIUS_MD)
                .center();
        if !can_create_pr {
            button = button.border(divider(), 1.0);
        }
        button = crate::view::widgets::press::gate(button, can_create_pr, |s: &mut State| {
            s.scm_pr_open()
        });
        head = head.child(
            button.child(
                El::text(
                    &pr_label,
                    FS_TINY,
                    if can_create_pr {
                        t().primary_foreground
                    } else {
                        dim()
                    },
                )
                .medium()
                .size(
                    Size::Fixed(text_width(&pr_label, FS_TINY, true) + 1.0),
                    Size::Fixed(16.0),
                ),
            ),
        );
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(BRANCH_H))
        .padding(edges(12.0, 4.0, 12.0, 0.0))
        .child(head)
        .child(status_line(state, inner))
}

/// Header of the History, Stashes and Branches sub-views: back to Changes and the overflow menu.
fn subview_header(state: &State, width: f32) -> El {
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
                .padding(edges(8.0, 0.0, 8.0, 0.0))
                .gap(2.0)
                .align(Align::Center)
                .child(
                    crate::view::widgets::press::Pressable::new(back_key, back.clone())
                        .rest(if back_hover {
                            t().accent
                        } else {
                            Color::TRANSPARENT
                        })
                        .build(
                            row()
                                .size(Size::Fixed(back_w + 30.0), Size::Fixed(24.0))
                                .radius(RADIUS_SM)
                                .padding(edges(4.0, 0.0, 6.0, 0.0))
                                .gap(4.0)
                                .align(Align::Center)
                                .child(El::icon(icons::svg(AppIcon::ChevronLeft), ICON_MD, muted()))
                                .child(
                                    El::text(back, FS_SMALL, fg_text())
                                        .medium()
                                        .size(Size::Fixed(back_w), Size::Fixed(16.0)),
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
                            t().accent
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

fn status_line(state: &State, inner: f32) -> El {
    let snapshot = state.scm_snapshot();
    let mut line = row()
        .size(Size::Fixed(inner), Size::Fixed(20.0))
        .align(Align::Center)
        .gap(6.0);
    if let Some(operation) = snapshot.and_then(|s| s.operation) {
        return line
            .child(El::icon(
                glyphs::WARNING,
                ICON_SM,
                git_color(ScmKind::Modified),
            ))
            .child(
                El::text(
                    crate::state::i18n::tr_source(operation),
                    FS_TINY,
                    git_color(ScmKind::Modified),
                )
                .medium()
                .size(Size::Grow(1.0), Size::Fixed(16.0)),
            );
    }
    let compare = state.scm().compare();
    match compare {
        Some(c) if c.error.is_some() => {
            let shown = fit_text(&tr("scm.compare_unavailable"), FS_TINY, inner - 28.0, false);
            let shown_w = text_width(&shown, FS_TINY, false) + 1.0;
            line = line.child(
                El::text(shown, FS_TINY, muted()).size(Size::Fixed(shown_w), Size::Fixed(16.0)),
            );
            let hovered = is_hovered(state, "scm.compare.retry");
            line = line
                .child(spacer())
                .child(crate::view::widgets::controls::icon_button(
                    state,
                    IconButtonSpec::new(
                        "scm.compare.retry",
                        &tr("scm.retry"),
                        icons::svg(AppIcon::Refresh),
                    )
                    .chip(20.0)
                    .icon_size(ICON_SM)
                    .ink(muted())
                    .fill(if hovered {
                        t().accent
                    } else {
                        Color::TRANSPARENT
                    })
                    .radius(RADIUS_SM),
                    |s: &mut State| s.scm_refresh_now(),
                ));
            return line;
        }
        Some(c) if c.ahead == 0 && c.behind == 0 => {}
        Some(c) => {
            let mut stats: Vec<String> = Vec::with_capacity(2);
            if c.ahead > 0 {
                stats.push(["\u{2191}", c.ahead.to_string().as_str()].concat());
            }
            if c.behind > 0 {
                stats.push(["\u{2193}", c.behind.to_string().as_str()].concat());
            }
            for stat in &stats {
                let w = text_width(stat, FS_TINY, false).ceil() + 2.0;
                line = line.child(
                    El::text(stat.clone(), FS_TINY, muted())
                        .size(Size::Fixed(w), Size::Fixed(16.0)),
                );
            }
        }
        None if snapshot.is_some_and(|s| !s.has_commits) => {
            let text = tr("scm.no_commits");
            let w = text_width(&text, FS_TINY, false) + 1.0;
            line = line
                .child(El::text(text, FS_TINY, muted()).size(Size::Fixed(w), Size::Fixed(16.0)));
        }
        None => {}
    }
    // Right edge: line totals of the working tree (`+added −removed`), as in the reference.
    let (added, removed) = snapshot.map_or((0u32, 0u32), |s| {
        s.entries
            .iter()
            .filter_map(|e| e.counts)
            .fold((0, 0), |(a, r), (x, y)| (a + x, r + y))
    });
    if added > 0 || removed > 0 {
        let plus = format!("+{added}");
        let minus = ["\u{2212}", removed.to_string().as_str()].concat();
        let plus_w = text_width(&plus, FS_TINY, false) + 1.0;
        let minus_w = text_width(&minus, FS_TINY, false) + 1.0;
        line = line
            .child(spacer())
            .child(
                El::text(plus, FS_TINY, git_color(ScmKind::Added))
                    .size(Size::Fixed(plus_w), Size::Fixed(16.0)),
            )
            .child(
                El::text(minus, FS_TINY, git_color(ScmKind::Deleted))
                    .size(Size::Fixed(minus_w), Size::Fixed(16.0)),
            );
    }
    line
}

/// y of the commit button row inside the commit block.
fn commit_button_y(state: &State, width: f32) -> f32 {
    6.0 + field_height(field_rows(state, ScmField::Message, width - 24.0, 8), 56.0) + 11.0
}

/// The commit box, its button row and the notices under it. Returns the element and its height.
fn commit_block(state: &State, width: f32) -> (El, f32) {
    let inner = (width - 24.0).max(80.0);
    let (field, rows) = scm_text_field_rows(
        state,
        ScmField::Message,
        inner,
        56.0,
        8,
        &if state.scm().amending_flag() {
            tr("scm.amend_message")
        } else {
            tr("scm.message")
        },
        &tr("scm.commit_message"),
    );
    let field_h = field_height(rows, 56.0);
    state.report_scm_field_rect(ScmField::Message, 12.0, BRANCH_H + 2.0, inner, field_h);
    let pending_ai = state.scm().ai_commit_pending();
    let ai_label = if pending_ai {
        tr("scm.drafting_short")
    } else {
        tr("scm.ai_commit")
    };
    let ai_hover = is_hovered(state, "scm.ai-commit") && !pending_ai;
    // The reference puts the draft-with-AI action inside the message box, top right (20x20).
    let ai_button = crate::view::widgets::hit_target(
        crate::view::widgets::press::Pressable::new(
            "scm.ai-commit",
            if pending_ai {
                ai_label.clone()
            } else {
                tr("scm.generate_commit_short")
            },
        )
        .build(row().absolute(inner - 28.0, 4.0), |s: &mut State| {
            s.scm_ai_commit()
        }),
        row()
            .size(Size::Fixed(20.0), Size::Fixed(20.0))
            .fill(if ai_hover {
                mix_alpha(t().input, 60.0, t().input.a)
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .center()
            .child(El::icon(
                icons::svg(AppIcon::Sparkles),
                ICON_MD,
                if pending_ai { dim() } else { muted() },
            )),
    );
    let field = col()
        .size(Size::Fixed(inner), Size::Fixed(field_h))
        .child(field)
        .children(
            state
                .settings_ui()
                .workflow()
                .source_control_ai_enabled
                .then_some(ai_button),
        );
    let primary = state.scm_primary();
    let blocked = primary.disabled;
    // Ready to commit (a message and staged files): the panel's one primary action is filled.
    let strong = !blocked && matches!(primary.kind, PrimaryKind::Commit | PrimaryKind::Amend);
    let label_color = if blocked {
        dim()
    } else if strong {
        t().primary_foreground
    } else {
        fg_text()
    };
    let hovered = is_hovered(state, "scm.primary");
    let chevron_hovered = is_hovered(state, "scm.chevron");
    let chevron_w = 28.0;
    let primary_w = inner - chevron_w - 1.0;

    let glyph = match primary.kind {
        PrimaryKind::Commit | PrimaryKind::Amend => Some(icons::svg(AppIcon::Check)),
        PrimaryKind::Stage => Some(icons::svg(AppIcon::Plus)),
        PrimaryKind::Push => Some(icons::svg(AppIcon::ArrowUp)),
        PrimaryKind::Sync => Some(glyphs::SYNC),
        PrimaryKind::Publish => Some(glyphs::PUBLISH),
        PrimaryKind::Pull => None,
    };
    let label = fit_text(&primary.label, FS_TINY, (primary_w - 36.0).max(30.0), true);
    let label_w = text_width(&label, FS_TINY, true) + 1.0;
    let has_glyph = glyph.is_some() && !primary.spinning;
    let mut label_row = row().gap(4.0).align(Align::Center).size(
        Size::Fixed(label_w + if has_glyph { 18.0 } else { 0.0 }),
        Size::Fixed(16.0),
    );
    if let Some(glyph) = glyph.filter(|_| !primary.spinning) {
        label_row = label_row.child(El::icon(glyph, ICON_MD, label_color));
    }
    label_row = label_row.child(
        El::text(label, FS_TINY, label_color)
            .medium()
            .size(Size::Fixed(label_w), Size::Fixed(16.0)),
    );
    let button_fill = super::source_control_field::field_fill();
    let button_border = if t().dark {
        over(t().input, button_fill)
    } else {
        t().border
    };
    let hover_fill = if strong {
        mix_alpha(t().primary_foreground, 10.0, 255)
    } else {
        mix_alpha(t().input, 50.0, t().input.a)
    };
    let chrome_fill = if strong {
        t().primary
    } else if t().dark {
        button_fill
    } else {
        t().background
    };
    let buttons = row()
        .size(Size::Fixed(inner), Size::Fixed(24.0))
        .fill(chrome_fill)
        .radius(RADIUS_MD)
        .clip_rounded()
        .child(
            crate::view::widgets::press::Pressable::new("scm.primary", primary.label)
                .rest(if hovered && !blocked {
                    hover_fill
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(primary_w), Size::Fixed(24.0))
                        .center()
                        .child(label_row),
                    |s: &mut State| s.scm_primary_press(),
                ),
        )
        .child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(24.0))
                .fill(button_border),
        )
        .child(
            crate::view::widgets::press::Pressable::new("scm.chevron", tr("scm.more_actions"))
                .rest(if chevron_hovered {
                    hover_fill
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(chevron_w), Size::Fixed(24.0))
                        .center()
                        .child(El::icon(
                            icons::svg(AppIcon::ChevronDown),
                            ICON_MD,
                            label_color,
                        )),
                    |s: &mut State| s.scm_toggle_menu(ScmMenu::Commit),
                ),
        )
        // The outline sits above the segments so their 24px hit areas keep the full height.
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(24.0))
                .border(button_border, 1.0)
                .radius(RADIUS_MD)
                .absolute(0.0, 0.0),
        );
    let mut block = col()
        .size(Size::Fixed(width), Size::Auto)
        .padding(edges(12.0, 6.0, 12.0, 8.0))
        .gap(0.0)
        .child(field)
        .child(row().size(Size::Fixed(inner), Size::Fixed(11.0)))
        .child(buttons);
    let mut height = 6.0 + field_h + 11.0 + 24.0 + 8.0;
    if let Some(notice) = state.scm().notice() {
        let color = match notice.kind {
            NoticeKind::Error => t().destructive,
            NoticeKind::Info => muted(),
        };
        // The dismiss button stands 6px in, in one column with the recovery card's.
        let text_w = inner - 28.0;
        let lines: Vec<String> = wrap_to_width(&notice.text, FS_TINY, text_w, false)
            .into_iter()
            .take(6)
            .collect();
        let notice_h = lines.len() as f32 * 15.0;
        let mut text = col().size(Size::Fixed(text_w), Size::Fixed(notice_h));
        for line in lines {
            text =
                text.child(El::text(line, FS_TINY, color).size(Size::Grow(1.0), Size::Fixed(15.0)));
        }
        // The dismiss target is 24px tall, so a one-line notice keeps that much room.
        let row_h = notice_h.max(24.0);
        block = block.child(row().size(Size::Fixed(inner), Size::Fixed(4.0)));
        block = block.child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(row_h))
                .gap(4.0)
                .child(text)
                .child(
                    glyph_button_small(
                        state,
                        "scm.notice.dismiss",
                        icons::svg(AppIcon::Close),
                        &tr("scm.dismiss"),
                    )
                    .on_press(|s: &mut State| s.scm_dismiss_notice()),
                ),
        );
        height += row_h + 4.0;
    }
    if let Some((card, h)) = super::source_control_bulk::recovery_card(state, inner) {
        block = block
            .child(row().size(Size::Fixed(inner), Size::Fixed(4.0)))
            .child(card);
        height += h + 4.0;
    }
    if let Some((card, h)) = super::source_control_bulk::operation_banner(state, inner) {
        block = block
            .child(row().size(Size::Fixed(inner), Size::Fixed(4.0)))
            .child(card);
        height += h + 4.0;
    }
    (block.size(Size::Fixed(width), Size::Fixed(height)), height)
}

fn glyph_button_small(state: &State, key: &str, glyph: &'static str, label: &str) -> El {
    let hovered = is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_SM)
        .center()
        .child(El::icon(glyph, ICON_XS, muted()))
}
