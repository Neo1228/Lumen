//! The markers-aware conflict view of the Source Control tab: every conflict block of one file
//! shows its ours, optional base and theirs sides, with actions that accept either side or both.

use crate::icons::{self, AppIcon};
use crate::state::{
    CONFLICT_HEAD_H, CONFLICT_LINE_H, ConflictChoice, ConflictLoad, ConflictRow, ConflictView,
    ScmKind,
};
use crate::theme_tokens::mix_alpha;
use crate::view::chat::code::code_line_el_sized;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::text_width;
use crate::view::inspector::metrics::{
    CHIP_H_PX, CHIP_PAD_X_PX, COUNTER_PAD_X_PX, HEADER_GAP_PX, HEADER_ICON_PX, HEADER_PAD_LEFT_PX,
    HEADER_PAD_RIGHT_PX, HEADER_ROW1_H_PX, HEADER_ROW2_GAP_PX, HEADER_ROW2_H_PX,
    SUBTITLE_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX, TITLE_ROW_H_PX,
};
use crate::view::prelude::*;
use crate::view::text::{file_lang, fit_text, mono_width, wrap_to_width};
use crate::view::theme::{
    FS_3XS, ICON_SM, SPACE_2XL, SPACE_2XS, SPACE_4XL, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS,
};
use crate::view::theme::{
    FS_MICRO, FS_SMALL, FS_TINY, LINE_H_MICRO, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, dim,
    divider_strong, edges, fg_text, inspector_surface, muted, over,
};
use crate::view::widgets::{
    ScrollThumb, fixed_label, hairline, icon_button, is_hovered, scroll_thumb, spacer, thumb_len,
};
use lumen_i18n::Arg;

use super::super::source_control::git_color;

pub(in crate::view) fn inspector_conflict(state: &State, width: f32, height: f32) -> El {
    let Some(view) = state.conflict() else {
        return col().size(Size::Fixed(width), Size::Fixed(height));
    };
    let body_h = (height - CONFLICT_HEAD_H - 1.0).max(40.0);
    let mut panel = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(crate::view::theme::viewer_host_surface(state))
        .clip()
        .child(header(state, view, width))
        .child(hairline(divider_strong(), 1.0));
    panel = panel.child(body(state, view, width, body_h));
    panel
}

fn header(state: &State, view: &ConflictView, width: f32) -> El {
    let (dir, name) = view
        .path
        .rsplit_once('/')
        .map_or(("", view.path.as_str()), |(d, n)| (d, n));
    let chip = tr("inspector.conflict.chip");
    let chip_w = text_width(&chip, FS_MICRO, false) + CHIP_PAD_X_PX;
    let name_budget = (width - 8.0 - 24.0 - 6.0 - chip_w - 12.0 - 8.0).max(40.0);
    let shown = fit_text(name, TITLE_FS_PX, name_budget, true);
    let name_w = text_width(&shown, TITLE_FS_PX, true) + 1.0;
    let mut title = row()
        .gap(HEADER_GAP_PX)
        .align(Align::Center)
        .size(Size::Grow(1.0), Size::Fixed(TITLE_ROW_H_PX));
    let dir_budget = name_budget - name_w - HEADER_GAP_PX;
    if !dir.is_empty() && dir_budget > 30.0 {
        let prefix = super::fit_path_tail(&format!("{dir}/"), FS_TINY, dir_budget);
        title = title.child(fixed_label(&prefix, FS_TINY, muted(), SUBTITLE_LINE_H_PX));
    }
    title = title.child(
        El::text(shown, TITLE_FS_PX, fg_text())
            .medium()
            .size(Size::Fixed(name_w), Size::Fixed(TITLE_LINE_H_PX)),
    );
    let row1 = row()
        .size(Size::Fixed(width), Size::Fixed(HEADER_ROW1_H_PX))
        .padding(edges(HEADER_PAD_LEFT_PX, 0.0, HEADER_PAD_RIGHT_PX, 0.0))
        .gap(HEADER_GAP_PX)
        .align(Align::Center)
        .child(
            icon_button(
                state,
                AppIcon::ChevronLeft,
                "scm.conflict.back",
                &tr("inspector.conflict.back"),
                HEADER_ICON_PX,
                muted(),
            )
            .on_press(|s: &mut State| s.close_conflict()),
        )
        .child(title)
        .child(
            row()
                .size(Size::Fixed(chip_w), Size::Fixed(CHIP_H_PX))
                .border(t().destructive, 1.0)
                .radius(RADIUS_SM)
                .center()
                .child(El::text(chip.clone(), FS_MICRO, t().destructive).size(
                    Size::Fixed(text_width(&chip, FS_MICRO, false) + 1.0),
                    Size::Fixed(LINE_H_MICRO),
                )),
        );
    let count = view.blocks.len();
    let counter = match (view.load.clone(), count) {
        (ConflictLoad::Resolved, _) => tr("inspector.conflict.resolved"),
        (_, 0) => tr("inspector.conflict.no_markers"),
        (_, n) => tr_args("inspector.conflict.count", &[("n", Arg::Usize(n))]),
    };
    let can_stage = view.blocks.is_empty() && view.load == ConflictLoad::Ready;
    let mut row2 = row()
        .size(Size::Fixed(width), Size::Fixed(HEADER_ROW2_H_PX))
        .padding(edges(HEADER_PAD_LEFT_PX, 0.0, HEADER_PAD_RIGHT_PX, 0.0))
        .gap(HEADER_ROW2_GAP_PX)
        .align(Align::Center)
        .child(
            El::text(counter.clone(), FS_TINY, muted())
                .size(
                    Size::Fixed(text_width(&counter, FS_TINY, false) + COUNTER_PAD_X_PX),
                    Size::Fixed(LINE_H_SMALL),
                )
                .padding(edges(SPACE_MD, 0.0, 0.0, 0.0)),
        )
        .child(spacer());
    let conflict_files = state.conflict_paths();
    if conflict_files.len() > 1 {
        let index = conflict_files
            .iter()
            .position(|path| *path == view.path)
            .unwrap_or(0);
        let position = tr_args(
            "git.conflict.position",
            &[
                ("i", Arg::Usize(index + 1)),
                ("n", Arg::Usize(conflict_files.len())),
            ],
        );
        row2 = row2
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronLeft,
                    "scm.conflict.prev",
                    &tr("git.conflict.previous"),
                    HEADER_ICON_PX,
                    muted(),
                )
                .on_press(|s: &mut State| s.conflict_step(false)),
            )
            .child(El::text(position.clone(), FS_TINY, muted()).size(
                Size::Fixed(text_width(&position, FS_TINY, false) + 1.0),
                Size::Fixed(16.0),
            ))
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronRight,
                    "scm.conflict.next",
                    &tr("git.conflict.next"),
                    HEADER_ICON_PX,
                    muted(),
                )
                .on_press(|s: &mut State| s.conflict_step(true)),
            )
            .child(spacer());
    }
    if !conflict_files.is_empty() {
        row2 = row2.child(
            header_action(
                state,
                "scm.conflict.ask-agent",
                &tr("review_loop.conflicts.ask"),
            )
            .on_press(|s: &mut State| s.ask_agent_about_conflicts()),
        );
    }
    if state.scm_conflict_is_deletion(&view.path) {
        if state.scm_conflict_file_exists(&view.path) {
            row2 = row2.child(
                header_action(
                    state,
                    "scm.conflict.keep-file",
                    &tr("git.conflict.keep_file"),
                )
                .on_press(|s: &mut State| {
                    if let Some(path) = s.conflict().map(|v| v.path.clone()) {
                        s.scm_conflict_keep_file(&path);
                    }
                }),
            );
        }
        row2 = row2.child(
            header_action(
                state,
                "scm.conflict.keep-deletion",
                &tr("git.conflict.keep_deletion"),
            )
            .on_press(|s: &mut State| {
                if let Some(path) = s.conflict().map(|v| v.path.clone()) {
                    s.scm_conflict_keep_deletion(&path);
                }
            }),
        );
    } else if can_stage {
        row2 = row2.child(
            header_action(
                state,
                "scm.conflict.stage",
                &tr("inspector.conflict.stage_file"),
            )
            .on_press(|s: &mut State| s.conflict_stage_file()),
        );
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(CONFLICT_HEAD_H))
        .child(row1)
        .child(row2)
}

/// A small bordered action button of the conflict header's second row.
fn header_action(state: &State, key: &str, label: &str) -> El {
    let hovered = is_hovered(state, key);
    let w = text_width(label, FS_TINY, true) + 20.0;
    crate::view::widgets::press::Pressable::new(key.to_owned(), label.to_owned())
        .frame(row())
        .size(Size::Fixed(w), Size::Fixed(24.0))
        .border(over(t().input, inspector_surface()), 1.0)
        .fill(if hovered {
            mix_alpha(t().input, 50.0, t().input.a)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .center()
        .child(
            El::text(label.to_owned(), FS_TINY, fg_text())
                .medium()
                .size(
                    Size::Fixed(text_width(label, FS_TINY, false) + 1.0),
                    Size::Fixed(16.0),
                ),
        )
}

fn message(width: f32, height: f32, text: &str, detail: &str) -> El {
    let mut body = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(SPACE_2XL, SPACE_4XL, SPACE_2XL, 0.0))
        .gap(SPACE_XS)
        .child(
            El::text(text, FS_SMALL, fg_text())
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
    body
}

fn body(state: &State, view: &ConflictView, width: f32, height: f32) -> El {
    view.report_view_h(height);
    let deleted = state.scm_conflict_is_deletion(&view.path);
    if deleted
        && matches!(view.load, ConflictLoad::Failed(_) | ConflictLoad::Ready)
        && view.blocks.is_empty()
    {
        let title = state.scm_conflict_label(&view.path).unwrap_or_default();
        return message(width, height, title, &tr("git.conflict.delete_detail"));
    }
    match &view.load {
        ConflictLoad::Loading => {
            return message(width, height, &tr("inspector.conflict.loading"), "");
        }
        ConflictLoad::Failed(said) => {
            return message(
                width,
                height,
                &tr("inspector.conflict.could_not_read"),
                said,
            );
        }
        ConflictLoad::Resolved => {
            return message(
                width,
                height,
                &tr("inspector.conflict.resolved_title"),
                &tr("inspector.conflict.resolved_detail"),
            );
        }
        ConflictLoad::Ready if view.blocks.is_empty() => {
            return message(
                width,
                height,
                &tr("inspector.conflict.no_markers"),
                &tr("inspector.conflict.no_markers_detail"),
            );
        }
        ConflictLoad::Ready => {}
    }
    let mut canvas = col().size(Size::Fixed(width), Size::Fixed(height)).clip();
    let scroll = view.scroll.clamp(0.0, (view.content_h() - height).max(0.0));
    let ctx = Ctx {
        state,
        view,
        width,
        lang: file_lang(&view.path),
        char_w: mono_width("0", 12.0).max(1.0),
    };
    for index in view.window(scroll, height) {
        let y = view.row_top(index) - scroll;
        let el = match view.rows[index] {
            ConflictRow::Line(i) => ctx.context_line(index, i),
            ConflictRow::Block(b) => ctx.block_card(b),
        };
        canvas = canvas.child(el.absolute(0.0, y));
    }
    let total = view.content_h();
    if total > height {
        let track = (height - 16.0).max(1.0);
        let thumb = thumb_len(track, height, total);
        canvas = canvas.child(scroll_thumb(
            ScrollThumb::Radix,
            width - 12.0,
            8.0,
            track,
            thumb,
            (track - thumb) * (scroll / (total - height).max(1.0)),
        ));
    }
    canvas
}

struct Ctx<'a> {
    state: &'a State,
    view: &'a ConflictView,
    width: f32,
    lang: &'a str,
    char_w: f32,
}

impl Ctx<'_> {
    fn truncate(&self, text: &str, budget: f32) -> String {
        let max = (budget / self.char_w).floor().max(1.0) as usize;
        if text.chars().count() <= max {
            return text.to_owned();
        }
        let mut cut: String = text.chars().take(max.saturating_sub(1)).collect();
        cut.push('…');
        cut
    }

    fn context_line(&self, index: usize, line: usize) -> El {
        let text = self.view.lines.get(line).map(String::as_str).unwrap_or("");
        let gutter_w = 40.0;
        let budget = (self.width - 8.0 - 12.0 - gutter_w - 6.0).max(20.0);
        let shown = self.truncate(text, budget);
        let number = format!("{:>5}", line + 1);
        row()
            .size(Size::Fixed(self.width), Size::Fixed(CONFLICT_LINE_H))
            .padding(edges(SPACE_MD, 0.0, SPACE_XL, 0.0))
            .gap(SPACE_SM)
            .align(Align::Center)
            .key(format!("scm.conflict.line.{index}"))
            .child(El::mono(number, FS_MICRO, dim()).size(Size::Fixed(gutter_w), Size::Fixed(16.0)))
            .child(
                code_line_el_sized(&shown, self.lang, 12.0, CONFLICT_LINE_H)
                    .size(Size::Fixed(budget), Size::Fixed(CONFLICT_LINE_H)),
            )
    }

    fn side(&self, label: &str, lines: &[String], color: Color, content_w: f32) -> Vec<El> {
        let mut out = Vec::with_capacity(lines.len() + 2);
        let head = label.to_uppercase();
        out.push(
            row()
                .size(Size::Fixed(content_w), Size::Fixed(16.0))
                .align(Align::Center)
                .child(El::text(head.clone(), FS_3XS, color).semibold().size(
                    Size::Fixed(text_width(&head, 10.0, true) + 2.0),
                    Size::Fixed(LINE_H_MICRO),
                )),
        );
        for line in lines {
            let shown = self.truncate(line, content_w - 4.0);
            out.push(
                row()
                    .size(Size::Fixed(content_w), Size::Fixed(CONFLICT_LINE_H))
                    .clip()
                    .child(
                        code_line_el_sized(&shown, self.lang, 12.0, CONFLICT_LINE_H)
                            .size(Size::Fixed(content_w), Size::Fixed(CONFLICT_LINE_H)),
                    ),
            );
        }
        out.push(row().size(Size::Fixed(content_w), Size::Fixed(4.0)));
        out
    }

    fn block_card(&self, block_index: usize) -> El {
        let Some(block) = self.view.blocks.get(block_index) else {
            return row().size(Size::Fixed(self.width), Size::Fixed(CONFLICT_LINE_H));
        };
        let height = block.height();
        let card_w = (self.width - 16.0).max(60.0);
        let content_w = (card_w - 16.0).max(40.0);
        let mut card = col()
            .size(Size::Fixed(card_w), Size::Fixed(height - 4.0))
            .fill(mix_alpha(t().muted_foreground, 8.0, 255))
            .border(over(t().border, inspector_surface()), 1.0)
            .radius(RADIUS_MD)
            .padding(edges(SPACE_MD, SPACE_MD, SPACE_MD, SPACE_MD))
            .gap(0.0)
            .clip();
        let title = tr_args(
            "inspector.conflict.title",
            &[
                ("ours", Arg::Str(&block.ours_label)),
                ("theirs", Arg::Str(&block.theirs_label)),
            ],
        );
        card = card.child(
            row()
                .size(Size::Fixed(content_w), Size::Fixed(18.0))
                .gap(SPACE_XS)
                .align(Align::Center)
                .child(El::icon(
                    icons::svg(AppIcon::ShieldQuestion),
                    ICON_SM,
                    t().destructive,
                ))
                .child(
                    El::text(
                        fit_text(&title, FS_MICRO, content_w - 18.0, false),
                        FS_MICRO,
                        muted(),
                    )
                    .medium()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_MICRO)),
                ),
        );
        card = card.child(row().size(Size::Fixed(content_w), Size::Fixed(4.0)));
        for el in self.side(
            &tr_args(
                "inspector.conflict.ours",
                &[("label", Arg::Str(&block.ours_label))],
            ),
            &block.ours,
            git_color(ScmKind::Added),
            content_w,
        ) {
            card = card.child(el);
        }
        if let (Some(label), Some(base)) = (block.base_label.as_deref(), block.base.as_ref()) {
            for el in self.side(
                &tr_args("inspector.conflict.base", &[("label", Arg::Str(label))]),
                base,
                muted(),
                content_w,
            ) {
                card = card.child(el);
            }
        }
        for el in self.side(
            &tr_args(
                "inspector.conflict.theirs",
                &[("label", Arg::Str(&block.theirs_label))],
            ),
            &block.theirs,
            git_color(ScmKind::Renamed),
            content_w,
        ) {
            card = card.child(el);
        }
        let resolving = self.view.resolving;
        let mut actions = row()
            .size(Size::Fixed(content_w), Size::Fixed(26.0))
            .gap(SPACE_SM)
            .align(Align::Center)
            .justify(Justify::End);
        for (choice, suffix) in [
            (ConflictChoice::Ours, "ours"),
            (ConflictChoice::Theirs, "theirs"),
            (ConflictChoice::Both, "both"),
        ] {
            let label = lumen_i18n::tr_source(choice.label());
            let label = label.as_str();
            let key = format!("scm.conflict.{block_index}|{suffix}");
            let hovered = is_hovered(self.state, &key) && !resolving;
            let w = text_width(label, FS_TINY, true) + 18.0;
            let el = crate::view::widgets::press::Pressable::new(key, label)
                .rest(if hovered {
                    mix_alpha(t().input, 50.0, t().input.a)
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(w), Size::Fixed(24.0))
                        .border(over(t().input, inspector_surface()), 1.0)
                        .radius(RADIUS_SM)
                        .center()
                        .child(
                            El::text(label, FS_TINY, if resolving { dim() } else { fg_text() })
                                .medium()
                                .size(
                                    Size::Fixed(text_width(label, FS_TINY, false) + 1.0),
                                    Size::Fixed(16.0),
                                ),
                        ),
                    move |s: &mut State| s.conflict_accept(block_index, choice),
                );
            actions = actions.child(el);
        }
        card = card.child(actions);
        row()
            .size(Size::Fixed(self.width), Size::Fixed(height))
            .padding(edges(SPACE_MD, SPACE_2XS, SPACE_MD, SPACE_2XS))
            .child(card)
    }
}
