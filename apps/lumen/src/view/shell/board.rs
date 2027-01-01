//! The workspace board: a wide modal board listing every workspace of every repository with its
//! agent state, branch, pull request and CI status, last activity and quick actions.

use crate::state::{BoardRowView, FieldBox};
use crate::theme_tokens::HAIRLINE;
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::dialog_scroll::{Fitted, fit_panel};
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::ALPHA_TINT;
use crate::view::theme::{ALPHA_HOVER, FS_BODY, FS_SMALL, FS_CAPTION, RADIUS_MD, SCRIM_ALPHA, cyan, dim, fg_body, fg_text, field_edge, green, muted, over, red, yellow};
use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant, OVERFLOW_W, row_overflow};
use crate::view::widgets::inline_empty;
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_semibold, is_hovered, modal_overlay, scrim,
};
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_BODY, LINE_H_SMALL, SPACE_2XL};
use crate::view::theme::{CONTROL_COMPACT, CONTROL_LARGE, ROW_DETAIL_H};
use crate::view::theme::FS_TITLE;
use crate::view::theme::LINE_H_TITLE;

const BOARD_W: f32 = 920.0;
const BOARD_PAD: f32 = SPACE_2XL;
const BOARD_GAP: f32 = SPACE_MD;
const BOARD_ROW_H: f32 = ROW_DETAIL_H;
const BOARD_TITLE_H: f32 = 48.0;
const BOARD_PROMPT_H: f32 = CONTROL_LARGE;
const BOARD_ERROR_H: f32 = CONTROL_COMPACT;
const COL_AGENT_W: f32 = 104.0;
const COL_PR_W: f32 = 110.0;
const COL_ACTIVITY_W: f32 = 74.0;

/// The tone of the forge's own check summary, so the colour does not depend on the translation.
fn checks_color(tone: Option<&str>) -> Color {
    match tone {
        Some("success") => green(),
        Some("failure") => red(),
        Some("pending") => yellow(),
        _ => muted(),
    }
}

fn board_row(state: &State, index: usize, card: &BoardRowView, inner: f32) -> El {
    let row_key = format!("board.row.{index}");
    let hovered = is_hovered(state, &row_key);
    let actions_w = OVERFLOW_W + 4.0;
    let compact = inner < 640.0;
    // A narrow board keeps the pull request and CI; the agent state joins the second line.
    let extra_cols_w = if compact {
        COL_PR_W
    } else {
        COL_AGENT_W + COL_PR_W + COL_ACTIVITY_W
    };
    let fixed_w = actions_w + extra_cols_w + if compact { 2.0 } else { 4.0 } * 8.0;
    let name_w = (inner - fixed_w - 16.0).max(60.0);
    let name = fit_text(&card.name, FS_BODY, name_w, true);
    let mut tags = Vec::new();
    if compact {
        if card.agent_busy {
            tags.push(card.agent_state.clone());
        }
        tags.push(card.activity_label.clone());
    }
    if card.active {
        tags.push(tr("board.current"));
    }
    if card.main {
        tags.push(tr("board.main"));
    }
    if card.archived {
        tags.push(tr("board.archived"));
    } else if card.sleeping {
        tags.push(tr("board.sleeping"));
    }
    if card.dirty > 0 {
        tags.push(format!("●{}", card.dirty));
    }
    if card.ahead > 0 {
        tags.push(format!("↑{}", card.ahead));
    }
    if card.behind > 0 {
        tags.push(format!("↓{}", card.behind));
    }
    let branch = if card.branch.is_empty() {
        tr("board.detached")
    } else {
        card.branch.clone()
    };
    let subtitle = if tags.is_empty() {
        format!("{branch} · {}", card.repo)
    } else {
        format!("{branch} · {} · {}", card.repo, tags.join(" "))
    };
    let subtitle = fit_text(&subtitle, FS_SMALL, name_w, false);
    let agent_color = if card.agent_busy { cyan() } else { muted() };
    // The comment an agent or the user left sits after the name.
    let name_px = text_width_px(&name, FS_BODY, true);
    let comment_w = name_w - name_px - 8.0;
    let mut title = row()
        .size(Size::Fixed(name_w), Size::Fixed(LINE_H_BODY))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(fixed_label_semibold(&name, FS_BODY, fg_text(), LINE_H_SMALL));
    if !card.comment.is_empty() && comment_w > 40.0 {
        let comment = card.comment.replace('\n', " ");
        title = title.child(fixed_label(
            &fit_text(&comment, FS_SMALL, comment_w, false),
            FS_SMALL,
            fg_body(),
            LINE_H_SMALL,
        ));
    }
    let mut agent_col = col()
        .size(Size::Fixed(COL_AGENT_W), Size::Fixed(CONTROL_LARGE))
        .justify(Justify::Center)
        .child(fixed_label(
            &fit_text(&card.agent_state, FS_SMALL, COL_AGENT_W, false),
            FS_SMALL,
            agent_color,
            LINE_H_SMALL,
        ));
    if !card.status.is_empty() {
        agent_col = agent_col.child(fixed_label(
            &fit_text(&card.status, FS_CAPTION, COL_AGENT_W, false),
            FS_CAPTION,
            muted(),
            LINE_H_SMALL,
        ));
    }
    let open_path = card.path.clone();
    let mut pr_col = col()
        .size(Size::Fixed(COL_PR_W), Size::Fixed(CONTROL_LARGE))
        .gap(0.0);
    if let Some(pr) = &card.pr {
        let pr_color = match pr.state.as_str() {
            "draft" => muted(),
            "merged" => cyan(),
            "closed" => dim(),
            _ => green(),
        };
        pr_col = pr_col
            .child(fixed_label(
                &fit_text(
                    &format!("{} {}", pr.label(), pr.state_text()),
                    FS_CAPTION,
                    COL_PR_W,
                    false,
                ),
                FS_CAPTION,
                pr_color,
                LINE_H_SMALL,
            ))
            .child(fixed_label(
                &fit_text(&card.ci, FS_CAPTION, COL_PR_W, false),
                FS_CAPTION,
                if card.ci.is_empty() {
                    muted()
                } else {
                    checks_color(pr.checks_tone())
                },
                LINE_H_SMALL,
            ));
    } else {
        pr_col = pr_col.justify(Justify::Center).child(fixed_label(
            &tr("board.no_pr"),
            FS_CAPTION,
            dim(),
            LINE_H_SMALL,
        ));
    }
    let sleep_state = if card.archived {
        tr("board.archived")
    } else if card.sleeping {
        tr("board.sleeping")
    } else {
        String::new()
    };
    let list_label = format!(
        "{}, {}, {}, {}, {}, {}, {}, {}",
        card.name,
        card.comment,
        card.branch,
        card.repo,
        card.agent_state,
        card.activity_label,
        sleep_state,
        card.path
    );
    row()
        .key(format!("board.card.{index}"))
        .size(Size::Grow(1.0), Size::Fixed(BOARD_ROW_H))
        .radius(RADIUS_MD)
        .fill(if card.cursor {
            fg_u8(ALPHA_TINT)
        } else if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .align(Align::Center)
        .child(
            crate::view::widgets::press::Pressable::new(row_key, list_label).build(
                row()
                    .role("listitem")
                    .checked(card.active)
                    .size(Size::Grow(1.0), Size::Grow(1.0))
                    .padding(Edges::xy(SPACE_MD, 0.0))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .child(
                        col()
                            .size(Size::Fixed(name_w), Size::Fixed(CONTROL_LARGE))
                            .gap(HAIRLINE)
                            .child(title)
                            .child(fixed_label(&subtitle, FS_SMALL, muted(), LINE_H_SMALL)),
                    )
                    .then_if(!compact, |el| el.child(agent_col))
                    .child(pr_col)
                    .then_if(!compact, |el| {
                        el.child(
                            row()
                                .size(Size::Fixed(COL_ACTIVITY_W), Size::Fixed(CONTROL_COMPACT))
                                .align(Align::Center)
                                .child(fixed_label(
                                    &fit_text(
                                        &card.activity_label,
                                        FS_SMALL,
                                        COL_ACTIVITY_W,
                                        false,
                                    ),
                                    FS_SMALL,
                                    muted(),
                                    LINE_H_SMALL,
                                )),
                        )
                    }),
                move |s: &mut State| {
                    s.board_select_path(&open_path);
                    s.board_open_path(&open_path);
                },
            ),
        )
        .child(
            row()
                .size(Size::Fixed(actions_w), Size::Fixed(CONTROL_LARGE))
                .align(Align::Center)
                .child(row_overflow(
                    state,
                    &format!("board.more.{index}"),
                    &card.name,
                )),
        )
}

pub(in crate::view) fn board_dialog(state: &State, width: f32, height: f32) -> Option<El> {
    let view = state.board_view()?;
    let panel_w = BOARD_W.min(width - 48.0);
    let inner = panel_w - 2.0 * BOARD_PAD - 2.0;
    let mut blocks: Vec<(El, f32)> = Vec::new();
    let mut heights: Vec<f32> = Vec::new();
    let push = |blocks: &mut Vec<(El, f32)>, heights: &mut Vec<f32>, el: El, h: f32| {
        blocks.push((el, h));
        heights.push(h);
    };
    let description = if view.scanning {
        tr("board.scanning")
    } else if view.total == 0 {
        tr("board.none_yet")
    } else {
        tr_args(
            "a11y_i18n.plural.board.description",
            &[("n", Arg::Usize(view.total))],
        )
    };
    let description = fit_text(&description, FS_BODY, inner, false);
    push(
        &mut blocks,
        &mut heights,
        col()
            .size(Size::Grow(1.0), Size::Fixed(BOARD_TITLE_H))
            .gap(SPACE_XS)
            .child(fixed_label_semibold(
                &tr("board.title"),
                FS_TITLE,
                fg_text(),
                LINE_H_TITLE,
            ))
            .child(fixed_label(&description, FS_BODY, muted(), LINE_H_BODY)),
        BOARD_TITLE_H,
    );
    let shown = view.rows.len().max(1);
    let rows_h = BOARD_ROW_H * shown as f32;
    let mut list = col()
        .key("board.list")
        .role("list")
        .label(tr("board.title"))
        .size(Size::Grow(1.0), Size::Fixed(rows_h))
        .gap(0.0);
    if view.rows.is_empty() {
        list = list.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(BOARD_ROW_H))
                .align(Align::Center)
                .child(inline_empty(&tr("board.no_workspaces"), "", inner)),
        );
    }
    for (index, row) in view.rows.iter().enumerate() {
        list = list.child(board_row(state, view.offset + index, row, inner));
    }
    push(&mut blocks, &mut heights, list, rows_h);
    if let Some(error) = view.error.as_deref() {
        let text = fit_text(error, FS_SMALL, inner, false);
        push(
            &mut blocks,
            &mut heights,
            row()
                .size(Size::Grow(1.0), Size::Fixed(BOARD_ERROR_H))
                .align(Align::Center)
                .child(fixed_label(&text, FS_SMALL, red(), LINE_H_SMALL)),
            BOARD_ERROR_H,
        );
    }
    let prompt_compact = inner < 640.0;
    let prompt_h = if prompt_compact { 80.0 } else { BOARD_PROMPT_H };
    // The label names the workspace the prompt goes to: the row the cursor is on.
    let target = view
        .cursor
        .checked_sub(view.offset)
        .and_then(|at| view.rows.get(at))
        .map(|row| {
            tr_args(
                "ui_polish.board.prompt_target",
                &[("name", Arg::Str(&row.name))],
            )
        })
        .unwrap_or_else(|| tr("board.prompt"));
    let label_w = (text_width_px(&target, FS_SMALL, true) + 4.0)
        .ceil()
        .min((inner * 0.45).floor());
    let target = fit_text(&target, FS_SMALL, label_w, true);
    // Buttons take their label's width: longer languages must not be cut.
    let button_w = |label: &str, least: f32| {
        (text_width_px(label, FS_SMALL, true) + 24.0)
            .ceil()
            .max(least)
    };
    let run_w = button_w(&tr("board.run_prompt"), 88.0);
    let close_w = button_w(&tr("board.close"), 56.0);
    // label + field + run + close buttons and their three 8px gaps must fit `inner`.
    let field_w = if prompt_compact {
        (inner - label_w - 8.0 - 22.0).max(120.0)
    } else {
        (inner - label_w - run_w - close_w - 8.0 * 3.0 - 22.0).max(120.0)
    };
    let prompt_focus = !view.rows_focus;
    let field = state.field_by_key("board.prompt");
    let body = field.map_or_else(
        || row().size(Size::Fixed(field_w), Size::Fixed(LINE_H_SMALL)),
        |field| {
            single_line_body(
                state,
                "board.prompt",
                field,
                prompt_focus,
                &tr("board.prompt_placeholder"),
                field_w,
                FieldLook {
                    font: FS_BODY,
                    color: if field.is_empty() { dim() } else { fg_text() },
                    placeholder_color: dim(),
                    height: LINE_H_BODY,
                },
                None,
            )
        },
    );
    let prompt_label = row()
        .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL))
        .align(Align::Center)
        .child(fixed_label_semibold(&target, FS_SMALL, fg_body(), LINE_H_SMALL));
    let prompt_field =
        crate::view::widgets::press::Pressable::new("board.prompt", tr("board.prompt_aria"))
            .rest(t().surface)
            .build(
                row()
                    .role("text")
                    .size(Size::Fixed(field_w + 22.0), Size::Fixed(CONTROL_LARGE))
                    .radius(RADIUS_MD)
                    .border(over(field_edge(prompt_focus), t().surface), 1.0)
                    .padding(Edges::xy(SPACE_MD, 0.0))
                    .align(Align::Center)
                    .child(body),
                |s: &mut State| s.board_focus_rows(false),
            );
    let has_prompt = !(view.prompt.before.trim().is_empty() && view.prompt.after.trim().is_empty());
    let run_button = Button::new(
        ButtonSpec::new("board.run", &tr("board.run_prompt"))
            .variant(ButtonVariant::Primary)
            .width(run_w)
            .font(FS_SMALL)
            .enabled(has_prompt),
    )
    .on_press(|s: &mut State| s.board_run_selected_prompt())
    .build(state);
    let close_button = Button::new(
        ButtonSpec::new("board.close", &tr("board.close"))
            .variant(ButtonVariant::Outline)
            .width(close_w)
            .font(FS_SMALL),
    )
    .on_press(|s: &mut State| s.close_nav_overlay())
    .build(state);
    let prompt_row = if prompt_compact {
        col()
            .size(Size::Grow(1.0), Size::Fixed(prompt_h))
            .gap(SPACE_MD)
            .child(
                row()
                    .size(Size::Fixed(inner), Size::Fixed(CONTROL_LARGE))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .child(prompt_label)
                    .child(prompt_field),
            )
            .child(
                row()
                    .size(Size::Fixed(inner), Size::Fixed(CONTROL_LARGE))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .justify(Justify::End)
                    .child(run_button)
                    .child(close_button),
            )
    } else {
        row()
            .size(Size::Grow(1.0), Size::Fixed(prompt_h))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(prompt_label)
            .child(prompt_field)
            .child(run_button)
            .child(close_button)
    };
    push(&mut blocks, &mut heights, prompt_row, prompt_h);
    let panel = dialog_surface("board.panel")
        .enter(crate::view::widgets::enter::kanban_sheet("board.panel"))
        .padding(Edges::all(BOARD_PAD))
        .gap(BOARD_GAP);
    let (content, count) = (heights.iter().sum::<f32>(), blocks.len());
    let mut panel = panel;
    for (block, _) in blocks {
        panel = panel.child(block);
    }
    let panel_h = 2.0 * BOARD_PAD + content + BOARD_GAP * count.saturating_sub(1) as f32 + 2.0;
    let Fitted { panel, panel_h, .. } =
        fit_panel(state, "board", panel, panel_w, panel_h, height, (1, 1));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let prompt_y = top + panel_h - BOARD_PAD - 1.0 - prompt_h;
    state.report_field_box(
        "board.prompt",
        FieldBox {
            x: left + BOARD_PAD + 1.0 + label_w + 8.0 + 1.0 + 10.0,
            y: prompt_y
                + if prompt_compact {
                    (32.0 - 18.0) / 2.0
                } else {
                    (BOARD_PROMPT_H - 18.0) / 2.0
                },
            w: field_w,
            h: 18.0,
            font: FS_BODY,
        },
    );
    let scrim_el = scrim(
        "board.scrim",
        &tr("board.close_board"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.close_nav_overlay(),
    );
    let panel_el = panel
        .role("dialog")
        .label(tr("board.title"))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top);
    Some(modal_overlay(width, height, scrim_el, panel_el))
}
