//! The workspace board: a wide modal board listing every workspace of every repository with its
//! agent state, branch, pull request and CI status, last activity and quick actions.

use crate::state::i18n::Arg;
use crate::state::{BoardRowView, FieldBox};
use crate::theme_tokens::fg_u8;
use crate::view::dialog_scroll::{Fitted, fit_panel};
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::ALPHA_TINT;
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, RADIUS_MD, SCRIM_ALPHA, cyan, dim,
    fg_body, fg_text, green, muted, over, red, yellow,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_semibold, is_hovered, modal_overlay, scrim,
    small_button,
};

const BOARD_W: f32 = 920.0;
const BOARD_PAD: f32 = 20.0;
const BOARD_GAP: f32 = 10.0;
const BOARD_ROW_H: f32 = 46.0;
const BOARD_TITLE_H: f32 = 48.0;
const BOARD_PROMPT_H: f32 = 36.0;
const BOARD_ERROR_H: f32 = 24.0;
const ACTION_OPEN_W: f32 = 52.0;
const ACTION_PROMPT_W: f32 = 60.0;
const ACTION_SLEEP_W: f32 = 58.0;
const COL_AGENT_W: f32 = 104.0;
const COL_PR_W: f32 = 110.0;
const COL_ACTIVITY_W: f32 = 74.0;
const PROMPT_LABEL_W: f32 = 64.0;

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
    let actions_w = ACTION_OPEN_W + ACTION_PROMPT_W + ACTION_SLEEP_W + 8.0;
    let compact = inner < 640.0;
    // A narrow board keeps the pull request and CI; the agent state joins the second line.
    let extra_cols_w = if compact {
        COL_PR_W
    } else {
        COL_AGENT_W + COL_PR_W + COL_ACTIVITY_W
    };
    let fixed_w = actions_w + extra_cols_w + if compact { 2.0 } else { 4.0 } * 8.0;
    let name_w = (inner - fixed_w - 16.0).max(60.0);
    let name = fit_text(&card.name, 13.0, name_w, true);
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
    let subtitle = fit_text(&subtitle, FS_CAPTION, name_w, false);
    let agent_color = if card.agent_busy { cyan() } else { muted() };
    // The comment an agent or the user left sits after the name.
    let name_px = text_width_px(&name, 13.0, true);
    let comment_w = name_w - name_px - 8.0;
    let mut title = row()
        .size(Size::Fixed(name_w), Size::Fixed(18.0))
        .gap(8.0)
        .align(Align::Center)
        .child(fixed_label_semibold(&name, 13.0, fg_text(), 18.0));
    if !card.comment.is_empty() && comment_w > 40.0 {
        let comment = card.comment.replace('\n', " ");
        title = title.child(fixed_label(
            &fit_text(&comment, FS_CAPTION, comment_w, false),
            FS_CAPTION,
            fg_body(),
            16.0,
        ));
    }
    let mut agent_col = col()
        .size(Size::Fixed(COL_AGENT_W), Size::Fixed(32.0))
        .justify(Justify::Center)
        .child(fixed_label(
            &fit_text(&card.agent_state, FS_CAPTION, COL_AGENT_W, false),
            FS_CAPTION,
            agent_color,
            16.0,
        ));
    if !card.status.is_empty() {
        agent_col = agent_col.child(fixed_label(
            &fit_text(&card.status, FS_TINY, COL_AGENT_W, false),
            FS_TINY,
            muted(),
            15.0,
        ));
    }
    let path = card.path.clone();
    let path2 = card.path.clone();
    let path3 = card.path.clone();
    let close_path = card.path.clone();
    let (sleep_label, sleep_key) = if card.archived {
        (tr("board.restore"), format!("board.restore.{index}"))
    } else if card.sleeping {
        (tr("board.wake"), format!("board.wake.{index}"))
    } else {
        (tr("board.sleep"), format!("board.sleep.{index}"))
    };
    let open = small_button(
        state,
        &tr("board.open"),
        &format!("board.open.{index}"),
        ACTION_OPEN_W,
    )
    .on_press(move |s: &mut State| {
        s.board_select_path(&path);
        s.board_open_path(&path);
    });
    let prompt = small_button(
        state,
        &tr("board.prompt"),
        &format!("board.prompt.{index}"),
        ACTION_PROMPT_W,
    )
    .on_press(move |s: &mut State| {
        s.board_select_path(&path2);
        s.board_run_prompt_path(&path2);
    });
    let sleep = small_button(state, &sleep_label, &sleep_key, ACTION_SLEEP_W).on_press(
        move |s: &mut State| {
            s.board_select_path(&path3);
            s.board_sleep_path(&path3);
        },
    );
    let mut pr_col = col()
        .size(Size::Fixed(COL_PR_W), Size::Fixed(32.0))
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
                    FS_TINY,
                    COL_PR_W,
                    false,
                ),
                FS_TINY,
                pr_color,
                16.0,
            ))
            .child(fixed_label(
                &fit_text(&card.ci, FS_TINY, COL_PR_W, false),
                FS_TINY,
                if card.ci.is_empty() {
                    muted()
                } else {
                    checks_color(pr.checks_tone())
                },
                16.0,
            ));
    } else {
        pr_col = pr_col.justify(Justify::Center).child(fixed_label(
            &tr("board.no_pr"),
            FS_TINY,
            dim(),
            16.0,
        ));
    }
    let list_label = format!(
        "{}, {}, {}, {}, {}, {}, {}, {}",
        card.name,
        card.comment,
        card.branch,
        card.repo,
        card.agent_state,
        card.activity_label,
        sleep_label,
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
            crate::view::widgets::press::Pressable::new(row_key, list_label)
                .focusable(false)
                .build(
                    row()
                        .role("listitem")
                        .checked(card.active)
                        .size(Size::Grow(1.0), Size::Grow(1.0))
                        .padding(Edges::xy(8.0, 0.0))
                        .gap(8.0)
                        .align(Align::Center)
                        .child(
                            col()
                                .size(Size::Fixed(name_w), Size::Fixed(32.0))
                                .gap(1.0)
                                .child(title)
                                .child(fixed_label(&subtitle, FS_CAPTION, muted(), 15.0)),
                        )
                        .then_if(!compact, |el| el.child(agent_col))
                        .child(pr_col)
                        .then_if(!compact, |el| {
                            el.child(
                                row()
                                    .size(Size::Fixed(COL_ACTIVITY_W), Size::Fixed(24.0))
                                    .align(Align::Center)
                                    .child(fixed_label(
                                        &fit_text(
                                            &card.activity_label,
                                            FS_CAPTION,
                                            COL_ACTIVITY_W,
                                            false,
                                        ),
                                        FS_CAPTION,
                                        muted(),
                                        16.0,
                                    )),
                            )
                        })
                        .child(
                            row()
                                .size(Size::Fixed(actions_w), Size::Fixed(32.0))
                                .gap(4.0)
                                .align(Align::Center)
                                .child(open)
                                .child(prompt)
                                .child(sleep),
                        ),
                    move |s: &mut State| {
                        s.board_select_path(&close_path);
                    },
                ),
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
            .gap(4.0)
            .child(fixed_label_semibold(
                &tr("board.title"),
                18.0,
                fg_text(),
                24.0,
            ))
            .child(fixed_label(&description, FS_BODY, muted(), 18.0)),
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
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .child(fixed_label(
                    &tr("board.no_workspaces"),
                    FS_BODY,
                    muted(),
                    18.0,
                )),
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
                .child(fixed_label(&text, FS_SMALL, red(), 16.0)),
            BOARD_ERROR_H,
        );
    }
    let prompt_compact = inner < 640.0;
    let prompt_h = if prompt_compact { 80.0 } else { BOARD_PROMPT_H };
    // label + field + run + close buttons and their three 8px gaps must fit `inner`.
    let field_w = if prompt_compact {
        (inner - PROMPT_LABEL_W - 8.0 - 22.0).max(120.0)
    } else {
        (inner - PROMPT_LABEL_W - 88.0 - 56.0 - 8.0 * 3.0 - 22.0).max(120.0)
    };
    let prompt_focus = !view.rows_focus;
    let field = state.field_by_key("board.prompt");
    let body = field.map_or_else(
        || row().size(Size::Fixed(field_w), Size::Fixed(18.0)),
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
                    height: 18.0,
                },
                None,
            )
        },
    );
    let prompt_label = row()
        .size(Size::Fixed(PROMPT_LABEL_W), Size::Fixed(16.0))
        .align(Align::Center)
        .child(fixed_label_semibold(
            &tr("board.prompt"),
            FS_SMALL,
            fg_body(),
            16.0,
        ));
    let prompt_field =
        crate::view::widgets::press::Pressable::new("board.prompt", tr("board.prompt_aria"))
            .rest(t().background)
            .build(
                row()
                    .role("text")
                    .size(Size::Fixed(field_w + 22.0), Size::Fixed(32.0))
                    .radius(RADIUS_MD)
                    .border(
                        over(
                            if prompt_focus { t().ring } else { t().input },
                            t().background,
                        ),
                        1.0,
                    )
                    .padding(Edges::xy(10.0, 0.0))
                    .align(Align::Center)
                    .child(body),
                |s: &mut State| s.board_focus_rows(false),
            );
    let prompt_row = if prompt_compact {
        col()
            .size(Size::Grow(1.0), Size::Fixed(prompt_h))
            .gap(8.0)
            .child(
                row()
                    .size(Size::Fixed(inner), Size::Fixed(32.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .child(prompt_label)
                    .child(prompt_field),
            )
            .child(
                row()
                    .size(Size::Fixed(inner), Size::Fixed(36.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .justify(Justify::End)
                    .child(
                        small_button(state, &tr("board.run_prompt"), "board.run", 88.0)
                            .on_press(|s: &mut State| s.board_run_selected_prompt()),
                    )
                    .child(
                        small_button(state, &tr("board.close"), "board.close", 56.0)
                            .on_press(|s: &mut State| s.close_nav_overlay()),
                    ),
            )
    } else {
        row()
            .size(Size::Grow(1.0), Size::Fixed(prompt_h))
            .gap(8.0)
            .align(Align::Center)
            .child(prompt_label)
            .child(prompt_field)
            .child(
                small_button(state, &tr("board.run_prompt"), "board.run", 88.0)
                    .on_press(|s: &mut State| s.board_run_selected_prompt()),
            )
            .child(
                small_button(state, &tr("board.close"), "board.close", 56.0)
                    .on_press(|s: &mut State| s.close_nav_overlay()),
            )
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
            x: left + BOARD_PAD + 1.0 + PROMPT_LABEL_W + 8.0 + 1.0 + 10.0,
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
