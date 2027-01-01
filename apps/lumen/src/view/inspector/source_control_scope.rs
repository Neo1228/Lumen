//! The change scope row above the Changes list and its menu: all changes, uncommitted work, the
//! last commit, one commit or a range of commits. A 32px row with 12px side padding, the scope word
//! in 12px medium, the file count in 11px muted; the menu lists two-line items (title, 11px detail)
//! and the commits of the branch.

use super::fit_path::text_width;
use crate::icons::{self, AppIcon};
use crate::state::{ChangeScope, CommitRow, HistoryLoad, ScmMenu};
use crate::view::i18n::{lang, tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE, FS_CAPTION, FS_SMALL, ICON_MD, ICON_SM,
    LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, ROW_DETAIL_H, SPACE_2XS, SPACE_LG, SPACE_MD,
    SPACE_SM, SPACE_XS, edges, fg_text, muted,
};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{hairline, hit_target, is_hovered, spacer};
use lumen_i18n::Arg;

/// Height of the scope row.
pub(super) const SCOPE_H: f32 = CONTROL_LARGE;
/// Height of one two-line menu item.
const ITEM_H: f32 = ROW_DETAIL_H;
/// Commits the menu shows before it scrolls.
const MENU_COMMITS: usize = 8;
/// Height of the footer button that opens the History view.
const OLDER_H: f32 = CONTROL;

fn count_text(n: usize) -> String {
    let key = if n == 1 {
        "scm.scope.file"
    } else {
        "a11y_i18n.plural.scm.scope.files"
    };
    tr_args(key, &[("n", Arg::Usize(n))])
}

fn commits_text(n: usize) -> String {
    let key = if n == 1 {
        "scm.scope.commit"
    } else {
        "a11y_i18n.plural.scm.scope.commits"
    };
    tr_args(key, &[("n", Arg::Usize(n))])
}

fn short(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

fn subject_of(state: &State, id: &str) -> String {
    state
        .scm_depth()
        .commits()
        .iter()
        .find(|commit| commit.id == id)
        .map_or_else(|| short(id).to_owned(), |commit| commit.subject.clone())
}

/// The word on the scope button.
pub(super) fn scope_title(state: &State) -> String {
    match state.scm_scope() {
        ChangeScope::All => tr("scm.scope.title.all"),
        ChangeScope::Uncommitted => tr("scm.scope.title.uncommitted"),
        ChangeScope::LastTurn => tr("git.scope.last_turn"),
        ChangeScope::LastCommit => tr("scm.scope.title.last"),
        ChangeScope::Commit(id) => subject_of(state, id),
        ChangeScope::Range { from, to } => format!("{}..{}", short(from), short(to)),
    }
}

/// A 20x20 icon button of the scope row.
fn scope_tool(
    state: &State,
    key: &str,
    icon: AppIcon,
    label: String,
    active: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    hit_target(
        crate::view::widgets::press::Pressable::new(key, label)
            .build(row().checked(active), on_press),
        row()
            .size(Size::Fixed(CONTROL_INNER), Size::Fixed(CONTROL_INNER))
            .fill(if hovered || active {
                t().selected
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .center()
            .child(El::icon(
                icons::svg(icon),
                ICON_MD,
                if active { fg_text() } else { muted() },
            )),
    )
}

/// The scope row: scope button, clear button (when narrowed) and the file count, or the file
/// filter input while it is open; file filter, view mode and overflow tools at the right.
pub(super) fn scope_bar(state: &State, width: f32) -> El {
    let inner = width - 24.0;
    if state.scm_filter_open() {
        let field_w = (inner - 24.0).max(80.0);
        let clear_hover = is_hovered(state, "scm.filter.clear");
        return row()
            .size(Size::Fixed(width), Size::Fixed(SCOPE_H))
            .padding(edges(SPACE_LG, 0.0, SPACE_LG, 0.0))
            .gap(SPACE_XS)
            .align(Align::Center)
            .child(super::source_control_field::scm_filter_field(
                state,
                field_w,
                &tr("scm.filter_files"),
            ))
            .child(crate::view::widgets::controls::icon_button(
                state,
                IconButtonSpec::new(
                    "scm.filter.clear",
                    &tr("scm.scope.clear"),
                    icons::svg(AppIcon::Close),
                )
                .chip(20.0)
                .icon_size(ICON_SM)
                .ink(muted())
                .fill(if clear_hover {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM),
                |s: &mut State| s.scm_close_filter(),
            ));
    }
    let title = scope_title(state);
    let narrowed = *state.scm_scope() != ChangeScope::All;
    let count = state
        .scm_scope_summary()
        .map(|(files, _)| files.to_string())
        .unwrap_or_default();
    let count_w = text_width(&count, FS_CAPTION, false).ceil() + 1.0;
    let clear_w = if narrowed { 20.0 } else { 0.0 };
    let tools_w = 80.0;
    let label_budget = (inner - clear_w - count_w - 8.0 - tools_w - 8.0).max(40.0);
    let shown = fit_text(&title, FS_SMALL, label_budget, true);
    let shown_w = text_width(&shown, FS_SMALL, true).ceil() + 1.0;
    let open = state.scm().menu() == Some(ScmMenu::Scope);
    let hovered = is_hovered(state, "scm.scope") || open;
    let trigger = crate::view::widgets::press::Pressable::new("scm.scope", tr("scm.scope.pick"))
        .rest(if hovered {
            t().selected
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .checked(open)
                .size(
                    Size::Fixed(shown_w + 2.0 * SPACE_XS + ICON_SM + SPACE_2XS),
                    Size::Fixed(CONTROL_COMPACT),
                )
                .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
                .radius(RADIUS_MD)
                .align(Align::Center)
                .child(
                    El::text(shown, FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Fixed(shown_w), Size::Fixed(LINE_H_SMALL)),
                )
                .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_SM, muted())),
            |s: &mut State| s.scm_toggle_scope_menu(),
        );
    let mut bar = row()
        .size(Size::Fixed(width), Size::Fixed(SCOPE_H))
        // Right 10: the last tool's 24px target holds a 20px chip that sits 12px from the edge.
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .gap(0.0)
        .align(Align::Center)
        .child(trigger);
    if narrowed {
        let clear_hover = is_hovered(state, "scm.scope.clear");
        bar = bar.child(hit_target(
            crate::view::widgets::press::Pressable::new("scm.scope.clear", tr("scm.scope.clear"))
                .build(row(), |s: &mut State| s.scm_set_scope(ChangeScope::All)),
            row()
                .size(Size::Fixed(CONTROL_INNER), Size::Fixed(CONTROL_INNER))
                .fill(if clear_hover {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM)
                .center()
                .child(El::icon(icons::svg(AppIcon::Close), ICON_MD, muted())),
        ));
    }
    if !count.is_empty() {
        bar = bar.child(
            El::text(count, FS_CAPTION, muted())
                .size(Size::Fixed(count_w), Size::Fixed(LINE_H_SMALL)),
        );
    }
    let query_active = !state
        .scm_field(crate::state::ScmField::Filter)
        .text()
        .trim()
        .is_empty();
    let tree_mode = state.scm().tree_mode();
    let overflow_open = state.scm().menu() == Some(ScmMenu::Overflow);
    bar = bar
        .child(spacer())
        .child(scope_tool(
            state,
            "scm.filter.toggle",
            AppIcon::Search,
            tr("scm.filter_files"),
            query_active,
            |s: &mut State| s.scm_toggle_filter(),
        ))
        .child(scope_tool(
            state,
            "scm.tree",
            AppIcon::Files,
            if tree_mode {
                tr("scm.show_flat")
            } else {
                tr("scm.show_tree")
            },
            tree_mode,
            |s: &mut State| s.scm_toggle_tree(),
        ))
        .child(scope_tool(
            state,
            "scm.history.open",
            AppIcon::GitCommit,
            tr("git.view.history"),
            false,
            |s: &mut State| s.scm_set_view(crate::state::ScmView::History),
        ))
        .child(scope_tool(
            state,
            "scm.overflow",
            AppIcon::Ellipsis,
            tr("scm.more_actions"),
            overflow_open,
            |s: &mut State| s.scm_toggle_menu(ScmMenu::Overflow),
        ));
    bar
}

/// An 11px line of text vertically centred in a row of `height`.
fn micro_row(width: f32, height: f32, text: El) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .align(Align::Center)
        .child(text.size(Size::Fixed(width - 16.0), Size::Fixed(LINE_H_SMALL)))
}

fn item(
    state: &State,
    key: String,
    w: f32,
    title: &str,
    detail: &str,
    selected: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &key);
    let text_w = w - 8.0 - 22.0 - 8.0;
    let mut text = col()
        .gap(0.0)
        .size(Size::Fixed(text_w), Size::Fixed(2.0 * LINE_H_SMALL));
    text = text.child(
        El::text(
            fit_text(title, FS_SMALL, text_w, false),
            FS_SMALL,
            fg_text(),
        )
        .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
    );
    text = text.child(
        El::text(
            fit_text(detail, FS_CAPTION, text_w, false),
            FS_CAPTION,
            muted(),
        )
        .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
    );
    crate::view::widgets::press::Pressable::new(key, title.to_owned())
        .rest(if hovered {
            t().selected
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .role("menuitemradio")
                .checked(selected)
                .size(Size::Fixed(w - 8.0), Size::Fixed(ITEM_H))
                .radius(RADIUS_SM)
                .padding(edges(SPACE_SM, SPACE_SM, SPACE_MD, SPACE_SM))
                .gap(SPACE_XS)
                .align(Align::Start)
                .child(if selected {
                    El::icon(icons::svg(AppIcon::Check), ICON_SM, fg_text())
                } else {
                    row().size(Size::Fixed(12.0), Size::Fixed(12.0))
                })
                .child(text),
            on_press,
        )
}

fn commit_detail(state: &State, commit: &CommitRow) -> String {
    let when = lumen_i18n::relative_time(lang(), commit.time, state.scm_depth().now_secs());
    format!("{} · {} · {}", short(&commit.id), commit.author, when)
}

/// Menu height for the rows it lists (used to place it).
fn menu_height(commits: usize, note: bool) -> f32 {
    let list = commits.min(MENU_COMMITS) as f32 * ITEM_H;
    let base = SPACE_XS + 4.0 * ITEM_H + 2.0 * SPACE_XS + 1.0 + CONTROL_COMPACT;
    let note_h = if note { CONTROL_COMPACT } else { 0.0 };
    base + list.max(note_h) + SPACE_XS + 1.0 + OLDER_H + LINE_H_BODY + SPACE_XS
}

/// The scope menu, `y` below the top of the panel.
pub(super) fn scope_menu(state: &State, width: f32, y: f32, panel_h: f32) -> El {
    let w = (width - 16.0).clamp(160.0, 340.0);
    let scope = state.scm_scope().clone();
    let depth = state.scm_depth();
    let commits = depth.commits();
    let all_detail = {
        let files = state.scm_scope_summary_for(&ChangeScope::All);
        let ahead = state
            .scm()
            .compare()
            .filter(|c| c.error.is_none())
            .map_or(0, |c| c.ahead as usize);
        if ahead > 0 {
            format!("{} · {}", count_text(files), commits_text(ahead))
        } else {
            count_text(files)
        }
    };
    let uncommitted_files = state.scm_scope_summary_for(&ChangeScope::Uncommitted);
    let uncommitted_detail = if uncommitted_files == 0 {
        tr("scm.scope.none")
    } else {
        count_text(uncommitted_files)
    };
    let last_detail = commits
        .first()
        .map(|commit| commit.subject.clone())
        .unwrap_or_default();
    let turn_detail = state.last_changed_turn().map_or_else(
        || tr("git.scope.no_turn"),
        |turn| count_text(turn.files.len()),
    );
    let note = match depth.history_load() {
        HistoryLoad::Failed(_) => Some(tr("git.history.failed")),
        _ if commits.is_empty() => Some(if matches!(depth.history_load(), HistoryLoad::Ready) {
            tr("scm.scope.empty")
        } else {
            tr("scm.scope.loading")
        }),
        _ => None,
    };
    let h = menu_height(commits.len(), note.is_some());
    let mut menu = col()
        .key("scm.scope.menu")
        .role("menu")
        .label(tr("scm.scope.menu"))
        .size(Size::Fixed(w), Size::Fixed(h))
        .fill(t().surface_raised)
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_XS, SPACE_XS, SPACE_XS, SPACE_XS))
        .gap(0.0);
    for (key, title, detail, target) in [
        (
            "scm.scope.all",
            tr("scm.scope.title.all"),
            all_detail,
            ChangeScope::All,
        ),
        (
            "scm.scope.uncommitted",
            tr("scm.scope.title.uncommitted"),
            uncommitted_detail,
            ChangeScope::Uncommitted,
        ),
        (
            "scm.scope.turn",
            tr("git.scope.last_turn"),
            turn_detail,
            ChangeScope::LastTurn,
        ),
        (
            "scm.scope.last",
            tr("scm.scope.title.last"),
            last_detail,
            ChangeScope::LastCommit,
        ),
    ] {
        let selected = scope == target;
        menu = menu.child(item(
            state,
            key.to_owned(),
            w,
            &title,
            &detail,
            selected,
            move |s: &mut State| s.scm_set_scope(target.clone()),
        ));
    }
    menu = menu
        .child(row().size(Size::Fixed(1.0), Size::Fixed(SPACE_XS)))
        .child(hairline(t().border, 1.0))
        .child(row().size(Size::Fixed(1.0), Size::Fixed(SPACE_XS)));
    let heading = if state.scm().compare().is_some() {
        tr("scm.scope.commits_branch")
    } else {
        tr("scm.scope.commits_recent")
    };
    menu = menu.child(micro_row(
        w - 8.0,
        CONTROL_COMPACT,
        El::text(heading, FS_CAPTION, muted()).medium(),
    ));
    if let Some(note) = note {
        menu = menu.child(micro_row(
            w - 8.0,
            CONTROL_COMPACT,
            El::text(note, FS_CAPTION, muted()),
        ));
    }
    let shown = commits.len().min(MENU_COMMITS);
    if shown > 0 {
        for commit in commits.iter().take(shown) {
            {
                let key = format!("scm.scope.commit.{}", commit.id);
                let selected = match &scope {
                    ChangeScope::Commit(id) => *id == commit.id,
                    ChangeScope::Range { from, to } => *from == commit.id || *to == commit.id,
                    _ => false,
                };
                let id = commit.id.clone();
                menu = menu.child(item(
                    state,
                    key,
                    w,
                    &commit.subject,
                    &commit_detail(state, commit),
                    selected,
                    move |s: &mut State| s.scm_scope_press_commit(&id),
                ));
            }
        }
    }
    let older_hover = is_hovered(state, "scm.scope.older");
    menu = menu
        .child(row().size(Size::Fixed(1.0), Size::Fixed(SPACE_XS)))
        .child(hairline(t().border, 1.0))
        .child(
            crate::view::widgets::press::Pressable::new("scm.scope.older", tr("scm.scope.older"))
                .rest(if older_hover {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .role("menuitem")
                        .size(Size::Fixed(w - 8.0), Size::Fixed(OLDER_H))
                        .radius(RADIUS_SM)
                        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                        .align(Align::Center)
                        .child(
                            El::text(tr("scm.scope.older"), FS_SMALL, fg_text())
                                .size(Size::Auto, Size::Fixed(LINE_H_SMALL)),
                        ),
                    |s: &mut State| {
                        s.scm_close_menu();
                        s.scm_set_view(crate::state::ScmView::History);
                    },
                ),
        )
        .child(micro_row(
            w - 8.0,
            LINE_H_BODY,
            El::text(
                fit_text(&tr("scm.scope.hint"), FS_CAPTION, w - 24.0, false),
                FS_CAPTION,
                muted(),
            ),
        ));
    col()
        .size(Size::Fixed(width), Size::Fixed(panel_h))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(
            row()
                .key("scm.menu.scrim")
                .role("presentation")
                .label(tr("shell.popovers.close_menu"))
                .size(Size::Fixed(width), Size::Fixed(panel_h))
                .on_press(|s: &mut State| s.scm_close_menu())
                .absolute(0.0, 0.0),
        )
        .child(menu.absolute(8.0, y))
}
