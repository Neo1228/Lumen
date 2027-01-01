//! The Files tab of the pull/merge request page and the review threads shared with the
//! Conversation tab. File diffs are the diff viewer's rows (`inspector::diff::embedded_rows`),
//! built only for the part of the page in view. Sizes: 36px file header, 12px chevron, 14px
//! viewed checkbox, 28px thread header, 18px comment meta line.

use crate::view::theme::red;
use crate::view::theme::{ICON_LG, ICON_MD, ICON_SM, SPACE_LG};
use crate::view::theme::{RADIUS_XS};
use crate::view::widgets::controls::IconButtonSpec;
use std::collections::BTreeSet;

use lumen_integrations::forge::{ReviewThread, ThreadComment};

use super::forge_pages::{LINE_H, error_box, line, short_stamp};
use crate::icons::{self, AppIcon};
use crate::state::{DiffLayout, PrDraftTarget, PrFileView, PrLoad, ReactSpot, ScmKind};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::{fit_middle, text_width};
use crate::view::inspector::source_control::git_color;
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{FS_BODY, FS_CAPTION, FS_SMALL, RADIUS_MD, RADIUS_SM, canvas, divider, edges, fg_text, green, muted, over, yellow};
use crate::view::widgets::{ElExt, fixed_label, hairline, inline_empty, is_hovered, spacer};
use lumen_i18n::Arg;

mod draft;
mod header;
mod threads;
mod tree;

use draft::draft_box;
use header::{TOOLBAR_H, file_header, files_toolbar, pr_file_icon, status_kind, status_letter};
pub(super) use threads::{reaction_word, thread_card, threads_section};
use tree::pr_tree_sidebar;
use crate::view::theme::{SPACE_MD};
use crate::view::theme::{CONTROL, CONTROL_LARGE, LINE_H_SMALL};

const FILE_HEAD_H: f32 = CONTROL_LARGE;
const THREAD_HEAD_H: f32 = CONTROL;
const META_H: f32 = LINE_H_SMALL;
const BLOCK_GAP: f32 = SPACE_MD;
const DRAFT_H: f32 = 64.0;
const ACTION_H: f32 = CONTROL;

fn small_button(
    state: &State,
    key: String,
    label: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    small_button_sized(state, key, label, small_button_w(label), on_press)
}

fn small_button_w(label: &str) -> f32 {
    text_width(label, FS_CAPTION, true).ceil() + 17.0
}

fn small_button_sized(
    state: &State,
    key: String,
    label: &str,
    w: f32,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let spec = ButtonSpec::new(&key, label)
        .variant(ButtonVariant::Outline)
        .height(ACTION_H - 4.0)
        .width(w)
        .font(FS_CAPTION)
        .radius(RADIUS_SM);
    Button::new(spec).on_press(on_press).build(state)
}

/// The Files tab. `view_top` is the page offset where the tab's first child starts; the diff
/// rows of every expanded file are built for the part of the page in `[scroll, scroll + view_h)`.
pub(super) fn files_tab(
    state: &State,
    mut page: El,
    width: f32,
    key_prefix: &str,
    view_top: f32,
    view_h: f32,
) -> El {
    let pr = state.forge_pr();
    let files = &pr.files;
    match &files.load {
        PrLoad::Idle | PrLoad::Loading => {
            return page.child(line(tr("forge.pr.files.loading"), FS_SMALL, muted(), 20.0));
        }
        PrLoad::Failed(said) => {
            let (el, _) = error_box(
                &[format!("{} — {said}", tr("forge.pr.files.failed"))],
                width,
            );
            return page.child(el);
        }
        PrLoad::Ready => {}
    }
    if files.files.is_empty() {
        return page.child(inline_empty(&tr("forge.pr.files.none"), "", width));
    }
    let total_h = view_h.max(240.0);
    page = page.child(files_toolbar(state, width, key_prefix));
    let narrow = width < 620.0;
    let show_tree = !files.tree_collapsed && !narrow;
    let show_tree_inline = !files.tree_collapsed && narrow;
    let tree_w = if show_tree {
        248.0_f32.min(width * 0.4)
    } else {
        0.0
    };
    let right_w = (width - if show_tree { tree_w + 1.0 } else { 0.0 }).max(160.0);
    let mut right = col().size(Size::Fixed(right_w), Size::Auto);
    let scroll = pr.scroll_offset();
    let mut y = view_top + TOOLBAR_H;
    for (index, view) in files.files.iter().enumerate() {
        let mut block_h = FILE_HEAD_H + 1.0;
        let mut block = col()
            .gap(0.0)
            .child(file_header(state, index, view, right_w, key_prefix));
        if view.expanded {
            let draft_here = pr
                .draft
                .as_ref()
                .is_some_and(|d| d.target == PrDraftTarget::File(view.file.path.clone()));
            if draft_here {
                block = block.child(
                    row()
                        .size(Size::Fixed(right_w), Size::Fixed(DRAFT_H))
                        .child(draft_box(
                            state,
                            right_w,
                            &format!("{key_prefix}pr.filecomment.{index}"),
                            &tr("forge.pr.draft.file_hint"),
                        )),
                );
                block_h += DRAFT_H;
            }
            for thread in pr.threads.iter().filter(|t| t.path == view.file.path) {
                let (card, h) = thread_card(state, thread, right_w, false, key_prefix);
                block = block
                    .child(row().size(Size::Fixed(right_w), Size::Fixed(6.0)))
                    .child(card.size(Size::Fixed(right_w), Size::Fixed(h)));
                block_h += h + 6.0;
            }
            match view.diff.as_ref().map(|d| &d.0) {
                Some(diff) if diff.content_h() > 0.0 => {
                    let top = scroll - (y + block_h);
                    block = block.child(crate::view::inspector::diff::embedded_rows(
                        state,
                        diff,
                        right_w,
                        &format!("{key_prefix}pr.diff.{index}."),
                        top,
                        view_h,
                    ));
                    block_h += diff.content_h();
                }
                _ => {
                    block = block.child(
                        row()
                            .size(Size::Fixed(right_w), Size::Fixed(CONTROL_LARGE))
                            .padding(Edges::xy(SPACE_LG, 0.0))
                            .align(Align::Center)
                            .child(line(tr("forge.pr.files.no_patch"), FS_SMALL, muted(), 16.0)),
                    );
                    block_h += 32.0;
                }
            }
        }
        y += block_h;
        right = right.child(
            block
                .key(format!("{key_prefix}pr.fileblock.{index}"))
                .size(Size::Fixed(right_w), Size::Fixed(block_h)),
        );
    }
    page = if show_tree {
        page.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(total_h))
                .align(Align::Start)
                .child(pr_tree_sidebar(state, tree_w, total_h, key_prefix))
                .child(
                    row()
                        .size(Size::Fixed(1.0), Size::Fixed(total_h))
                        .fill(divider()),
                )
                .child(right),
        )
    } else if show_tree_inline {
        page.child(pr_tree_sidebar(state, width, 240.0, key_prefix))
            .child(
                row()
                    .size(Size::Fixed(width), Size::Fixed(1.0))
                    .fill(divider()),
            )
            .child(right)
    } else {
        page.child(right)
    };
    page
}
