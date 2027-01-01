//! The Stashes and Branches views of the Source Control tab.

use super::fit_path::text_width;
use super::source_control::{BRANCH_H, glyph_button};
use super::source_control_field::scm_filter_field_labeled;
use super::source_control_icons as glyphs;
use super::source_control_widgets::{
    PILL_H, PillTone, divider, pill, pill_w, section_label, windowed,
};
use crate::icons::{self, AppIcon};
use crate::state::{BranchEdit, BranchInfo, HistoryLoad, ScmField, StashEntry};
use crate::theme_tokens::mix_alpha;
use crate::view::i18n::{lang, tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_head, fit_text, mono_width};
use crate::view::theme::{
    CONTROL_COMPACT, FS_CAPTION, FS_SMALL, ICON_MD, ICON_SM, LINE_H_SMALL, ROW_DETAIL_H, SPACE_2XS,
    SPACE_LG, SPACE_MD, SPACE_XL, SPACE_XS, edges, fg_text, muted,
};
use crate::view::widgets::surfaces::Banner;
use crate::view::widgets::{inline_empty, loading_pane, spacer};
use lumen_i18n::Arg;

const STASH_ROW_H: f32 = 56.0;
const BRANCH_ROW_H: f32 = ROW_DETAIL_H;
const TOOLBAR_H: f32 = ROW_DETAIL_H;

fn failed_note(width: f32, title: &str, said: &str) -> El {
    let message = format!("{title}: {said}");
    let (banner, _) = Banner::unkeyed(&message, width - 2.0 * SPACE_XL).plain();
    col()
        .size(Size::Fixed(width), Size::Auto)
        .padding(Edges::all(SPACE_XL))
        .child(banner)
}

fn age(state: &State, time: i64) -> String {
    lumen_i18n::relative_time(lang(), time, state.scm_depth().now_secs())
}

// ---- stashes ---------------------------------------------------------------------------------

pub(super) fn stashes_body(state: &State, width: f32, height: f32) -> El {
    let depth = state.scm_depth();
    let inner = (width - 24.0).max(120.0);
    let stash_label = tr("git.stash.push");
    let btn_w = pill_w(&stash_label);
    let field_w = inner - btn_w - 8.0;
    state.report_scm_field_rect(ScmField::Filter, 12.0, BRANCH_H + 8.0, field_w, 28.0);
    let toolbar = row()
        .size(Size::Fixed(width), Size::Fixed(TOOLBAR_H))
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(scm_filter_field_labeled(
            state,
            field_w,
            &tr("git.stash.placeholder"),
            &tr("git.stash.message"),
        ))
        .child(
            pill(
                state,
                "scm.stash.push",
                &stash_label,
                PillTone::Plain,
                false,
                |s: &mut State| s.scm_stash_push(),
            )
            // One control height per toolbar row: the field's.
            .height(Size::Fixed(28.0)),
        );
    let list_h = height - TOOLBAR_H - 1.0;
    let mut out = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .child(toolbar)
        .child(divider(width));
    let list = depth.stashes();
    match depth.stashes_load() {
        HistoryLoad::Failed(said) => {
            return out.child(failed_note(width, &tr("git.stash.failed"), said));
        }
        HistoryLoad::Idle | HistoryLoad::Loading if list.is_empty() => {
            return out.child(loading_pane(&tr("git.stash.loading"), width, list_h));
        }
        _ => {}
    }
    if list.is_empty() {
        return out.child(inline_empty(
            &tr("git.stash.empty"),
            &tr("git.stash.empty_detail"),
            width,
        ));
    }
    let heights = vec![STASH_ROW_H; list.len()];
    out = out.child(windowed(state, width, list_h, &heights, &|i| {
        stash_row(state, width, &list[i])
    }));
    out
}

fn stash_row(state: &State, width: f32, stash: &StashEntry) -> El {
    let key = format!("scm.stash.{}", stash.index);
    let hovered = crate::view::inspector::source_control_list::row_hovered(state, &key);
    let inner = width - 24.0;
    let message = if stash.message.trim().is_empty() {
        tr("git.stash.unnamed")
    } else {
        stash.message.clone()
    };
    let name = stash.name();
    let meta = tr_args(
        "git.stash.meta",
        &[
            ("name", Arg::Str(&name)),
            ("branch", Arg::Str(&stash.branch)),
            ("when", Arg::Str(&age(state, stash.time))),
        ],
    );
    let index = stash.index;
    let apply = tr("git.stash.apply");
    let pop = tr("git.stash.pop");
    let drop_label = tr("git.stash.drop");
    let buttons_w = pill_w(&apply) + pill_w(&pop) + pill_w(&drop_label) + 8.0;
    let meta_w = (inner - buttons_w - 8.0).max(40.0);
    let line2 = row()
        .size(Size::Fixed(inner), Size::Fixed(PILL_H))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(
            El::text(
                fit_text(&meta, FS_CAPTION, meta_w, false),
                FS_CAPTION,
                muted(),
            )
            .size(Size::Fixed(meta_w), Size::Fixed(LINE_H_SMALL)),
        )
        .child(spacer())
        .child(pill(
            state,
            &format!("{key}|apply"),
            &apply,
            PillTone::Plain,
            false,
            move |s: &mut State| s.scm_stash_apply(index),
        ))
        .child(pill(
            state,
            &format!("{key}|pop"),
            &pop,
            PillTone::Plain,
            false,
            move |s: &mut State| s.scm_stash_pop(index),
        ))
        .child(pill(
            state,
            &format!("{key}|drop"),
            &drop_label,
            PillTone::Danger,
            false,
            move |s: &mut State| s.scm_stash_request_drop(index),
        ));
    let mut el = col()
        .size(Size::Fixed(width), Size::Fixed(STASH_ROW_H))
        .key(key)
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_XS))
        .gap(SPACE_XS)
        .child(
            El::text(
                fit_text(&message, FS_SMALL, inner, false),
                FS_SMALL,
                fg_text(),
            )
            .size(Size::Fixed(inner), Size::Fixed(LINE_H_SMALL)),
        )
        .child(line2);
    if hovered {
        el = el.fill(mix_alpha(t().selected, 25.0, 255));
    }
    el
}

// ---- branches --------------------------------------------------------------------------------

pub(super) fn branches_body(state: &State, width: f32, height: f32) -> El {
    let depth = state.scm_depth();
    let inner = (width - 24.0).max(120.0);
    let editing = depth.branch_edit();
    let (action_label, placeholder, label) = match editing {
        Some(BranchEdit::Create) => (
            tr("git.branch.create"),
            tr("git.branch.placeholder_create"),
            tr("git.branch.placeholder_create"),
        ),
        Some(BranchEdit::Rename(_)) => (
            tr("git.branch.rename_do"),
            tr("git.branch.placeholder_rename"),
            tr("git.branch.placeholder_rename"),
        ),
        None => (
            tr("git.branch.new"),
            tr("git.branch.filter"),
            tr("git.branch.filter"),
        ),
    };
    let btn_w = pill_w(&action_label);
    let cancel_w = if editing.is_some() { 26.0 + 4.0 } else { 0.0 };
    let field_w = inner - btn_w - 8.0 - cancel_w;
    state.report_scm_field_rect(ScmField::Filter, 12.0, BRANCH_H + 8.0, field_w, 28.0);
    let mut toolbar = row()
        .size(Size::Fixed(width), Size::Fixed(TOOLBAR_H))
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(scm_filter_field_labeled(
            state,
            field_w,
            &placeholder,
            &label,
        ))
        .child(
            if editing.is_some() {
                pill(
                    state,
                    "scm.branch.commit",
                    &action_label,
                    PillTone::Primary,
                    false,
                    |s: &mut State| s.scm_branch_commit_edit(),
                )
            } else {
                pill(
                    state,
                    "scm.branch.new",
                    &action_label,
                    PillTone::Plain,
                    false,
                    |s: &mut State| s.scm_branch_begin_create(),
                )
            }
            .height(Size::Fixed(28.0)),
        );
    if editing.is_some() {
        toolbar = toolbar.child(
            glyph_button(
                state,
                "scm.branch.cancel",
                icons::svg(AppIcon::Close),
                &tr("git.branch.cancel"),
                ICON_SM,
                muted(),
            )
            .on_press(|s: &mut State| s.scm_branch_cancel_edit()),
        );
    }
    let out = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .child(toolbar)
        .child(divider(width));
    let list_h = height - TOOLBAR_H - 1.0;
    match depth.branches_load() {
        HistoryLoad::Failed(said) => {
            return out.child(failed_note(width, &tr("git.branch.failed"), said));
        }
        HistoryLoad::Idle | HistoryLoad::Loading if depth.branches().is_empty() => {
            return out.child(loading_pane(&tr("git.branch.loading"), width, list_h));
        }
        _ => {}
    }
    // Rows: a label before each group, filtered by the field while it is not naming a branch.
    let filter = if editing.is_some() {
        String::new()
    } else {
        state
            .scm_field(ScmField::Filter)
            .text()
            .trim()
            .to_lowercase()
    };
    #[derive(Clone)]
    enum Item<'a> {
        Label(String),
        Branch(&'a BranchInfo),
    }
    let mut items: Vec<Item<'_>> = Vec::new();
    let matching: Vec<&BranchInfo> = depth
        .branches()
        .iter()
        .filter(|b| filter.is_empty() || b.name.to_lowercase().contains(&filter))
        .collect();
    let locals: Vec<&&BranchInfo> = matching.iter().filter(|b| !b.remote).collect();
    let remotes: Vec<&&BranchInfo> = matching.iter().filter(|b| b.remote).collect();
    if !locals.is_empty() {
        items.push(Item::Label(tr("git.branch.local")));
        items.extend(locals.into_iter().map(|b| Item::Branch(b)));
    }
    if !remotes.is_empty() {
        items.push(Item::Label(tr("git.branch.remote")));
        items.extend(remotes.into_iter().map(|b| Item::Branch(b)));
    }
    if items.is_empty() {
        return out.child(inline_empty(&tr("git.branch.empty"), "", width));
    }
    let heights: Vec<f32> = items
        .iter()
        .map(|i| match i {
            Item::Label(_) => 28.0,
            Item::Branch(_) => BRANCH_ROW_H,
        })
        .collect();
    out.child(windowed(
        state,
        width,
        list_h,
        &heights,
        &|i| match &items[i] {
            Item::Label(text) => section_label(width, text),
            Item::Branch(branch) => branch_row(state, width, branch),
        },
    ))
}

fn branch_row(state: &State, width: f32, branch: &BranchInfo) -> El {
    let key = format!("scm.branch.{}", branch.name);
    let hovered = crate::view::inspector::source_control_list::row_hovered(state, &key);
    let color = if branch.current { fg_text() } else { muted() };
    let icon = if branch.current {
        icons::svg(AppIcon::Check)
    } else {
        icons::svg(AppIcon::GitBranch)
    };
    // Right side: hover actions, otherwise the ahead/behind counts.
    let mut right = row().gap(SPACE_2XS).align(Align::Center);
    let mut right_w = 0.0_f32;
    let name = branch.name.clone();
    if branch.current || hovered {
        let n = name.clone();
        right = right.child(
            glyph_button(
                state,
                &format!("{key}|copy"),
                icons::svg(AppIcon::Copy),
                &tr("git.branch.copy"),
                ICON_MD,
                muted(),
            )
            .on_press(move |s: &mut State| s.scm_branch_copy(&n)),
        );
        right_w += 26.0;
    }
    if hovered {
        if !branch.current {
            let n = name.clone();
            right = right.child(
                glyph_button(
                    state,
                    &format!("{key}|switch"),
                    icons::svg(AppIcon::ArrowRight),
                    &tr("git.branch.switch"),
                    ICON_MD,
                    muted(),
                )
                .on_press(move |s: &mut State| s.scm_branch_checkout(&n)),
            );
            right_w += 26.0;
        }
        if !branch.remote {
            let n = name.clone();
            right = right.child(
                glyph_button(
                    state,
                    &format!("{key}|rename"),
                    glyphs::PENCIL,
                    &tr("git.branch.rename"),
                    ICON_MD,
                    muted(),
                )
                .on_press(move |s: &mut State| s.scm_branch_begin_rename(&n)),
            );
            right_w += 26.0;
            if !branch.current {
                let n = name;
                right = right.child(
                    glyph_button(
                        state,
                        &format!("{key}|delete"),
                        glyphs::TRASH,
                        &tr("git.branch.delete"),
                        ICON_MD,
                        muted(),
                    )
                    .on_press(move |s: &mut State| s.scm_branch_request_delete(&n)),
                );
                right_w += 26.0;
            }
        }
    } else {
        let mut text = String::new();
        if branch.ahead > 0 {
            text.push_str(&format!("↑{}", branch.ahead));
        }
        if branch.behind > 0 {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&format!("↓{}", branch.behind));
        }
        if !text.is_empty() {
            let w = text_width(&text, FS_CAPTION, false).ceil() + 1.0;
            right = right.child(
                El::text(text, FS_CAPTION, muted()).size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)),
            );
            right_w += w;
        }
    }
    let name_w = (width - 24.0 - 13.0 - 3.0 * 8.0 - right_w).max(40.0);
    let shown = fit_mono_head(&branch.name, FS_SMALL, name_w);
    let sub = if branch.subject.is_empty() {
        String::new()
    } else {
        format!("{} · {}", branch.subject, age(state, branch.time))
    };
    let mut text_col = col()
        .size(Size::Fixed(name_w), Size::Fixed(2.0 * LINE_H_SMALL))
        .gap(0.0)
        .justify(Justify::Center)
        .child({
            let e = El::mono(shown.clone(), FS_SMALL, color).size(
                Size::Fixed(mono_width(&shown, FS_SMALL).ceil() + 1.0),
                Size::Fixed(LINE_H_SMALL),
            );
            if branch.current { e.medium() } else { e }
        });
    if !sub.is_empty() {
        text_col = text_col.child(
            El::text(
                fit_text(&sub, FS_CAPTION, name_w, false),
                FS_CAPTION,
                muted(),
            )
            .size(Size::Fixed(name_w), Size::Fixed(LINE_H_SMALL)),
        );
    }
    let press_name = branch.name.clone();
    let current = branch.current;
    let mut el = crate::view::widgets::press::Pressable::new(key, branch.name.clone()).build(
        row()
            .checked(current)
            .size(Size::Fixed(width), Size::Fixed(BRANCH_ROW_H))
            .padding(edges(SPACE_LG, 0.0, SPACE_LG, 0.0))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(El::icon(icon, ICON_MD, color))
            .child(text_col),
        move |s: &mut State| {
            if !current {
                s.scm_branch_checkout(&press_name);
            }
        },
    );
    if hovered {
        el = el.fill(mix_alpha(t().selected, 40.0, 255));
    }
    el.child(spacer())
        .child(right.size(Size::Fixed(right_w.max(1.0)), Size::Fixed(CONTROL_COMPACT)))
}

/// Tooltips of the stash and branch controls.
pub(super) fn tooltip(state: &State, key: &str) -> Option<String> {
    if let Some(rest) = key.strip_prefix("scm.branch.") {
        if let Some((_, action)) = rest.rsplit_once('|') {
            return Some(match action {
                "copy" => tr("git.branch.copy"),
                "switch" => tr("git.branch.switch"),
                "rename" => tr("git.branch.rename"),
                "delete" => tr("git.branch.delete"),
                _ => return None,
            });
        }
        return match rest {
            "cancel" => Some(tr("git.branch.cancel")),
            "new" | "commit" => None,
            name => Some(name.to_owned()),
        };
    }
    let _ = state;
    None
}
