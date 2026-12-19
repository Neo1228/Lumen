//! The Source Control tab of the right inspector: the
//! activity bar with its tab pills, the branch row, the commit box with its button and menu, and
//! the windowed list of changed files. Lists, popovers and the notes shelf live in the
//! `source_control_*` siblings; the diff a row opens is `diff.rs`.

use std::fmt::Write as _;

use super::fit_path::text_width;
use super::source_control_field::{field_height, field_rows, scm_text_field_rows};
use super::source_control_icons as glyphs;
use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    InspectorTab, NoticeKind, PrimaryKind, ScmArea, ScmField, ScmKind, ScmLoad, ScmMenu,
};
use crate::theme_tokens::{mix, mix_alpha};
use crate::view::field::key_rects;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::metrics::{
    ACTION_BTN_PX, BADGE_FS_PX, BADGE_H_PX, BADGE_LINE_H_PX, BADGE_MIN_W_PX, BADGE_OFFSET_X_PX,
    BADGE_OFFSET_Y_PX, BADGE_PAD_X_PX, BADGE_RADIUS_PX, TAB_HIT_H_PX, TAB_HIT_W_PX, TAB_ICON_PX,
    TAB_PILL_PX,
};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_head, fit_text, mono_width, wrap_to_width};
use crate::view::theme::{
    FS_MICRO, FS_SMALL, FS_TINY, LINE_H_MICRO, RADIUS_MD, RADIUS_SM, dim, edges, fg_text,
    inspector_surface, muted, over, sidebar_surface,
};
use crate::view::widgets::{icon_button, is_hovered, spacer};

/// Height of the branch context block: the HEAD row and the status line.
pub(super) const BRANCH_H: f32 = 52.0;

/// Git status colours for a status letter and its row icon.
pub(in crate::view) fn git_color(kind: ScmKind) -> Color {
    let dark = t().dark;
    let pick = |dark_rgb: (u8, u8, u8), light_rgb: (u8, u8, u8)| {
        let (r, g, b) = if dark { dark_rgb } else { light_rgb };
        Color::rgb(r, g, b)
    };
    match kind {
        ScmKind::Modified | ScmKind::TypeChanged => pick((0xe2, 0xc0, 0x8d), (0x89, 0x55, 0x03)),
        ScmKind::Added => pick((0x81, 0xb8, 0x8b), (0x58, 0x7c, 0x0c)),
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
    row()
        .button(key, label.to_owned())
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

/// The tab pills of the right inspector's activity bar (`activity-bar-buttons.tsx`: a 36x36 hit
/// area around a 28px `rounded-md` pill and a 14px icon, count badge on inactive tabs).
pub(in crate::view) fn activity_tabs(state: &State, active: InspectorTab) -> El {
    let tabs: [(InspectorTab, &'static str, String, AppIcon); 4] = [
        (
            InspectorTab::Files,
            "inspector.tab.files",
            tr("scm.tab.files"),
            AppIcon::Files,
        ),
        (
            InspectorTab::SourceControl,
            "inspector.tab.source-control",
            tr("scm.tab.source_control"),
            AppIcon::GitBranch,
        ),
        (
            InspectorTab::Search,
            "inspector.tab.search",
            tr("scm.tab.search"),
            AppIcon::Search,
        ),
        (
            InspectorTab::Notes,
            "inspector.tab.notes",
            tr("scm.tab.notes"),
            AppIcon::FileText,
        ),
    ];
    let changes = state.scm_snapshot().map_or(0, |s| {
        s.count(ScmArea::Staged)
            + s.count(ScmArea::Changes)
            + s.count(ScmArea::Untracked)
            + s.count(ScmArea::Conflicts)
    });
    let mut bar = row().size(
        Size::Fixed(TAB_HIT_W_PX * tabs.len() as f32),
        Size::Fixed(TAB_HIT_H_PX),
    );
    for (tab, key, label, icon) in tabs {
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
        let mut hit = row()
            .button(key, &label)
            .checked(is_active)
            .size(Size::Fixed(TAB_HIT_W_PX), Size::Fixed(TAB_HIT_H_PX))
            .center()
            .on_press(move |s: &mut State| s.set_inspector_tab(tab))
            .child(
                row()
                    .size(Size::Fixed(TAB_PILL_PX), Size::Fixed(TAB_PILL_PX))
                    .fill(fill)
                    .radius(RADIUS_MD)
                    .center()
                    .child(El::icon(icons::svg(icon), TAB_ICON_PX, color)),
            );
        if tab == InspectorTab::SourceControl && changes > 0 && !is_active {
            hit = hit.child(count_badge(changes).absolute(BADGE_OFFSET_X_PX, BADGE_OFFSET_Y_PX));
        }
        bar = bar.child(hit);
    }
    bar
}

/// `absolute flex h-3.5 min-w-3.5 rounded-full border border-border bg-background px-0.5 text-3xs`.
fn count_badge(count: usize) -> El {
    let text = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    let text_w = text_width(&text, BADGE_FS_PX, false);
    let w = (text_w + BADGE_PAD_X_PX).max(BADGE_MIN_W_PX);
    row()
        .size(Size::Fixed(w), Size::Fixed(BADGE_H_PX))
        .fill(t().background)
        .border(t().border, 1.0)
        .radius(BADGE_RADIUS_PX)
        .center()
        .child(
            El::text(text, BADGE_FS_PX, fg_text())
                .size(Size::Fixed(text_w + 1.0), Size::Fixed(BADGE_LINE_H_PX)),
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
        "inspector.tab.files" => tr("scm.tab.files"),
        "inspector.tab.source-control" => {
            tr_args("scm.tab.source_control_key", &[("key", Arg::Str(mod_key))])
        }
        "inspector.tab.search" => tr("scm.tab.search"),
        "inspector.tab.notes" => tr("scm.tab.notes"),
        "scm.refresh" => tr("scm.refresh"),
        "scm.base" => tr("scm.change_base"),
        "scm.chevron" => tr("scm.more_actions"),
        "scm.primary" => state.scm_primary().title,
        "scm.notice.dismiss" => tr("scm.dismiss"),
        "scm.confirm.cancel" => tr("scm.cancel"),
        "scm.notes.copy" => tr("scm.copy_notes"),
        "scm.notes.send" => tr("scm.send_notes"),
        "scm.notes.toggle" => tr("scm.review_notes"),
        "scm.tree" => {
            if state.scm().tree_mode() {
                tr("scm.show_flat")
            } else {
                tr("scm.show_tree")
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

/// Everything under the activity bar while the Source Control tab shows.
pub(in crate::view) fn inspector_source_control(state: &State, width: f32, height: f32) -> El {
    if state.conflict().is_some() {
        return super::diff::inspector_conflict(state, width, height);
    }
    if state.diff().is_some() {
        return super::diff::inspector_diff(state, width, height);
    }
    let scm = state.scm();
    let mut panel = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(inspector_surface())
        .clip();
    let mut used = 0.0_f32;
    match (scm.load(), state.scm_snapshot()) {
        (ScmLoad::NotRepo, _) => {
            return panel.child(empty_state(
                width,
                height,
                &tr("scm.not_repo"),
                &tr("scm.not_repo_detail"),
                None,
            ));
        }
        (ScmLoad::Failed(said), None) => {
            let retry = tr("scm.retry");
            return panel.child(empty_state(
                width,
                height,
                &tr("scm.could_not_read"),
                said,
                Some(&retry),
            ));
        }
        (_, None) => {
            return panel.child(empty_state(
                width,
                height,
                &tr("scm.reading_repo"),
                "",
                None,
            ));
        }
        _ => {}
    }
    let branch = branch_block(state, width);
    used += BRANCH_H;
    panel = panel.child(branch);
    let (commit, commit_h) = commit_block(state, width);
    used += commit_h;
    panel = panel.child(commit);
    let shelf_h = super::source_control_list::notes_shelf_height(state);
    let list_h = (height - used - shelf_h).max(60.0);
    panel = panel.child(super::source_control_list::file_list(state, width, list_h));
    if shelf_h > 0.0 {
        panel = panel.child(super::source_control_list::notes_shelf(
            state, width, shelf_h,
        ));
    }
    if let Some(menu) = scm.menu() {
        panel = match menu {
            ScmMenu::Commit => panel.child(super::source_control_menus::commit_menu(
                state,
                width,
                BRANCH_H + commit_button_y(state, width) + 28.0,
            )),
            ScmMenu::BaseRef => panel.child(super::source_control_menus::base_menu(
                state,
                width,
                BRANCH_H - 4.0,
                height,
            )),
        };
    }
    if scm.confirm().is_some() {
        panel = panel.child(super::source_control_menus::confirm_card(
            state,
            width,
            BRANCH_H + commit_h + 8.0,
        ));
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

fn empty_state(width: f32, height: f32, title: &str, detail: &str, action: Option<&str>) -> El {
    let mut body = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(16.0, 24.0, 16.0, 0.0))
        .gap(6.0)
        .child(
            El::text(title, FS_SMALL, fg_text())
                .medium()
                .size(Size::Grow(1.0), Size::Fixed(18.0)),
        );
    for line in wrap_to_width(detail, FS_TINY, (width - 32.0).max(80.0), false)
        .into_iter()
        .take(8)
    {
        body =
            body.child(El::text(line, FS_TINY, muted()).size(Size::Grow(1.0), Size::Fixed(16.0)));
    }
    if let Some(label) = action {
        body = body.child(
            row()
                .button("scm.retry", label)
                .size(Size::Fixed(64.0), Size::Fixed(24.0))
                .border(t().border, 1.0)
                .radius(RADIUS_MD)
                .center()
                .on_press(|s: &mut State| s.scm_refresh_now())
                .child(El::text(label, FS_TINY, fg_text()).medium().fit_content()),
        );
    }
    body
}

/// `branch-context-row.tsx`: the HEAD row (branch or detached badge, ahead/behind, refresh) and a
/// quiet status line with the comparison base.
fn branch_block(state: &State, width: f32) -> El {
    let snapshot = state.scm_snapshot();
    let inner = (width - 24.0).max(80.0);
    let mut head = row()
        .size(Size::Fixed(inner), Size::Fixed(24.0))
        .align(Align::Center)
        .gap(4.0);
    let mut used = 24.0 + 5.0;
    let mut tail = String::new();
    if let Some(s) = snapshot {
        if s.upstream.is_some() && (s.ahead > 0 || s.behind > 0) {
            if s.ahead > 0 {
                let _ = write!(tail, "↑{}", s.ahead);
            }
            if s.behind > 0 {
                if !tail.is_empty() {
                    tail.push(' ');
                }
                let _ = write!(tail, "↓{}", s.behind);
            }
        } else if s.upstream.is_none() && s.has_commits && s.branch.is_some() {
            tail = tr("scm.not_published");
        }
    }
    let tail_w = if tail.is_empty() {
        0.0
    } else {
        text_width(&tail, FS_MICRO, false) + 6.0
    };
    used += tail_w;
    match snapshot {
        Some(s) if s.detached => {
            let color = git_color(ScmKind::Modified);
            let label = if s.head.is_empty() {
                tr("scm.detached")
            } else {
                tr_args("scm.detached_with_head", &[("head", Arg::Str(&s.head))])
            };
            head = head
                .child(El::icon(icons::svg(AppIcon::GitCommit), 11.0, color))
                .child(
                    El::text(
                        fit_text(&label, FS_MICRO, inner - used - 11.0, false),
                        FS_MICRO,
                        color,
                    )
                    .medium()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_MICRO)),
                );
        }
        Some(s) => {
            let name = s.branch.clone().unwrap_or_else(|| tr("scm.no_branch"));
            let shown = fit_mono_head(&name, FS_MICRO, inner - used - 12.0);
            head = head
                .child(El::icon(icons::svg(AppIcon::GitBranch), 12.0, muted()))
                .child(
                    El::mono(shown, FS_MICRO, mix_alpha(fg_text(), 90.0, 255))
                        .medium()
                        .size(Size::Grow(1.0), Size::Fixed(LINE_H_MICRO)),
                );
        }
        None => head = head.child(spacer()),
    }
    if !tail.is_empty() {
        let tail_text_w = text_width(&tail, FS_MICRO, false) + 1.0;
        head = head.child(
            El::text(tail, FS_MICRO, muted())
                .size(Size::Fixed(tail_text_w), Size::Fixed(LINE_H_MICRO)),
        );
    }
    head = head
        .child(
            icon_button(
                state,
                AppIcon::Files,
                "scm.tree",
                &if state.scm().tree_mode() {
                    tr("scm.show_flat")
                } else {
                    tr("scm.show_tree")
                },
                12.0,
                if state.scm().tree_mode() {
                    fg_text()
                } else {
                    muted()
                },
            )
            .on_press(|s: &mut State| s.scm_toggle_tree()),
        )
        .child(
            icon_button(
                state,
                AppIcon::Refresh,
                "scm.refresh",
                &tr("scm.refresh_panel"),
                12.0,
                muted(),
            )
            .on_press(|s: &mut State| s.scm_refresh_now()),
        );
    col()
        .size(Size::Fixed(width), Size::Fixed(BRANCH_H))
        .padding(edges(12.0, 4.0, 12.0, 0.0))
        .child(head)
        .child(status_line(state, inner))
}

fn status_line(state: &State, inner: f32) -> El {
    let snapshot = state.scm_snapshot();
    let mut line = row()
        .size(Size::Fixed(inner), Size::Fixed(22.0))
        .align(Align::Center)
        .gap(4.0);
    if let Some(operation) = snapshot.and_then(|s| s.operation) {
        return line
            .child(El::icon(
                glyphs::WARNING,
                12.0,
                git_color(ScmKind::Modified),
            ))
            .child(
                El::text(operation, FS_TINY, git_color(ScmKind::Modified))
                    .medium()
                    .size(Size::Grow(1.0), Size::Fixed(16.0)),
            );
    }
    let compare = state.scm().compare();
    let base = state.scm_base().map(str::to_owned);
    let summary = match compare {
        Some(c) if c.error.is_some() => tr("scm.compare_unavailable"),
        Some(c) if c.ahead == 0 && c.behind == 0 => tr("scm.up_to_date"),
        Some(c) => {
            let mut text = tr_args("scm.ahead", &[("n", Arg::Usize(c.ahead as usize))]);
            if c.behind > 0 {
                text.push_str(&tr_args(
                    "scm.behind",
                    &[("n", Arg::Usize(c.behind as usize))],
                ));
            }
            text
        }
        None if snapshot.is_some_and(|s| !s.has_commits) => tr("scm.no_commits"),
        None => tr("scm.compare_with"),
    };
    let summary_w = text_width(&summary, FS_TINY, false) + 1.0;
    line = line
        .child(El::text(summary, FS_TINY, muted()).size(Size::Fixed(summary_w), Size::Fixed(16.0)));
    if snapshot.is_some_and(|s| s.has_commits) {
        let label = base.unwrap_or_else(|| tr("scm.choose_base"));
        let budget = (inner - summary_w - 4.0 - 18.0).max(40.0);
        let shown = fit_mono_head(&label, FS_TINY, budget);
        let shown_w = mono_width(&shown, FS_TINY).ceil();
        let hovered = is_hovered(state, "scm.base");
        line = line.child(
            row()
                .button("scm.base", tr("scm.change_base"))
                .size(
                    Size::Fixed((shown_w + 20.0).min(inner - summary_w)),
                    Size::Fixed(20.0),
                )
                .fill(if hovered {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM)
                .padding(edges(4.0, 0.0, 2.0, 0.0))
                .align(Align::Center)
                .gap(2.0)
                .on_press(|s: &mut State| s.scm_toggle_menu(ScmMenu::BaseRef))
                .child(
                    El::mono(shown, FS_TINY, fg_text())
                        .size(Size::Fixed(shown_w + 1.0), Size::Fixed(15.0)),
                )
                .child(El::icon(icons::svg(AppIcon::ChevronDown), 10.0, muted())),
        );
    }
    line
}

/// y of the commit button row inside the commit block.
fn commit_button_y(state: &State, width: f32) -> f32 {
    2.0 + 22.0
        + 4.0
        + field_height(field_rows(state, ScmField::Message, width - 24.0, 8), 56.0)
        + 4.0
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
    state.report_scm_field_rect(
        ScmField::Message,
        12.0,
        BRANCH_H + 2.0 + 22.0 + 4.0,
        inner,
        field_h,
    );
    let border = over(t().input, inspector_surface());
    let pending_ai = state.scm().ai_commit_pending();
    let ai_label = if pending_ai {
        tr("scm.drafting_short")
    } else {
        tr("scm.ai_commit")
    };
    let ai_hover = is_hovered(state, "scm.ai-commit") && !pending_ai;
    let ai_w = text_width(&ai_label, FS_TINY, true) + 30.0;
    let ai_row = row()
        .size(Size::Fixed(inner), Size::Fixed(22.0))
        .align(Align::Center)
        .justify(Justify::End)
        .child(
            row()
                .button("scm.ai-commit", tr("scm.generate_commit_short"))
                .size(Size::Fixed(ai_w), Size::Fixed(22.0))
                .border(border, 1.0)
                .fill(if ai_hover {
                    mix_alpha(t().input, 50.0, t().input.a)
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_MD)
                .gap(4.0)
                .center()
                .on_press(|s: &mut State| s.scm_ai_commit())
                .child(El::icon(
                    icons::svg(AppIcon::Pencil),
                    11.0,
                    if pending_ai { dim() } else { muted() },
                ))
                .child(
                    El::text(
                        &ai_label,
                        FS_TINY,
                        if pending_ai { dim() } else { fg_text() },
                    )
                    .medium()
                    .size(
                        Size::Fixed(text_width(&ai_label, FS_TINY, false) + 1.0),
                        Size::Fixed(16.0),
                    ),
                ),
        );
    let primary = state.scm_primary();
    let blocked = primary.disabled;
    let label_color = if blocked { dim() } else { fg_text() };
    let hovered = is_hovered(state, "scm.primary");
    let chevron_hovered = is_hovered(state, "scm.chevron");
    let chevron_w = 28.0;
    let primary_w = inner - chevron_w - 1.0;
    let hover_fill = mix_alpha(t().input, 50.0, t().input.a);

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
        Size::Fixed(24.0),
    );
    if let Some(glyph) = glyph.filter(|_| !primary.spinning) {
        label_row = label_row.child(El::icon(glyph, 13.0, label_color));
    }
    label_row = label_row.child(
        El::text(label, FS_TINY, label_color)
            .medium()
            .size(Size::Fixed(label_w), Size::Fixed(16.0)),
    );
    let buttons = row()
        .size(Size::Fixed(inner), Size::Fixed(26.0))
        .border(border, 1.0)
        .radius(RADIUS_MD)
        .clip_rounded()
        .child(
            row()
                .button("scm.primary", primary.label)
                .size(Size::Fixed(primary_w), Size::Fixed(24.0))
                .fill(if hovered && !blocked {
                    hover_fill
                } else {
                    Color::TRANSPARENT
                })
                .center()
                .on_press(|s: &mut State| s.scm_primary_press())
                .child(label_row),
        )
        .child(row().size(Size::Fixed(1.0), Size::Fixed(24.0)).fill(border))
        .child(
            row()
                .button("scm.chevron", tr("scm.more_actions"))
                .size(Size::Fixed(chevron_w - 1.0), Size::Fixed(24.0))
                .fill(if chevron_hovered {
                    hover_fill
                } else {
                    Color::TRANSPARENT
                })
                .center()
                .on_press(|s: &mut State| s.scm_toggle_menu(ScmMenu::Commit))
                .child(El::icon(
                    icons::svg(AppIcon::ChevronDown),
                    13.0,
                    if blocked { dim() } else { fg_text() },
                )),
        );
    let mut block = col()
        .size(Size::Fixed(width), Size::Auto)
        .padding(edges(12.0, 2.0, 12.0, 8.0))
        .gap(4.0)
        .child(ai_row)
        .child(field)
        .child(buttons);
    let mut height = 2.0 + 22.0 + 4.0 + field_h + 4.0 + 26.0 + 8.0;
    if let Some(notice) = state.scm().notice() {
        let color = match notice.kind {
            NoticeKind::Error => t().destructive,
            NoticeKind::Info => muted(),
        };
        let lines: Vec<String> = wrap_to_width(&notice.text, FS_TINY, inner - 22.0, false)
            .into_iter()
            .take(6)
            .collect();
        let notice_h = lines.len() as f32 * 15.0;
        let mut text = col().size(Size::Fixed(inner - 22.0), Size::Fixed(notice_h));
        for line in lines {
            text =
                text.child(El::text(line, FS_TINY, color).size(Size::Grow(1.0), Size::Fixed(15.0)));
        }
        block = block.child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(notice_h))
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
        height += notice_h + 4.0;
    }
    (block.size(Size::Fixed(width), Size::Fixed(height)), height)
}

fn glyph_button_small(state: &State, key: &str, glyph: &'static str, label: &str) -> El {
    let hovered = is_hovered(state, key);
    row()
        .button(key, label.to_owned())
        .size(Size::Fixed(18.0), Size::Fixed(18.0))
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_SM)
        .center()
        .child(El::icon(glyph, 10.0, muted()))
}
