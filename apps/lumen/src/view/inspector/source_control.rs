//! The Source Control tab of the right inspector: the
//! activity bar with its tab pills, the branch row, the commit box with its button and menu, and
//! the windowed list of changed files. Lists, popovers and the notes shelf live in the
//! `source_control_*` siblings; the diff a row opens is `diff.rs`.

use super::fit_path::text_width;
use super::source_control_field::{field_height, field_rows, scm_text_field_rows};
use super::source_control_icons as glyphs;
use crate::icons::{self, AppIcon};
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
use lumen_i18n::Arg;

mod branch;
mod commit;
mod list;
mod tabs;

use branch::branch_block;
use commit::{commit_block, commit_button_y, status_line};
pub(in crate::view) use list::inspector_source_control;
pub(in crate::view) use tabs::activity_tabs;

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
    use crate::view::widgets::controls::{IconButtonSpec, IconButtonTone, icon_button};
    let spec = IconButtonSpec::new(key, label, glyph)
        .size(ACTION_BTN_PX)
        .icon_size(size)
        .tone(IconButtonTone::Accent)
        .rest_ink(color);
    icon_button(state, spec, |_: &mut State| {})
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

fn glyph_button_small(state: &State, key: &str, glyph: &'static str, label: &str) -> El {
    use crate::view::widgets::controls::{IconButtonSpec, IconButtonTone, icon_button};
    let spec = IconButtonSpec::new(key, label, glyph)
        .icon_size(ICON_XS)
        .tone(IconButtonTone::Accent)
        .ink(muted())
        .radius(RADIUS_SM);
    icon_button(state, spec, |_: &mut State| {})
}
