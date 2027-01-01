//! One workspace card with its status marks.

use super::*;
use crate::theme_tokens::{SPACE_2XS, SPACE_XS};
use crate::theme_tokens::{SPACE_LG, SPACE_MD};
use crate::view::theme::{
    ALPHA_HOVER, CONTROL_COMPACT, FS_BODY, FS_CAPTION, ICON_MD, ICON_SM, LINE_H_SMALL, RADIUS_MD,
    RADIUS_SM, RADIUS_XS, SPACE_SM, fg_text, muted, red, sidebar_surface, wash, yellow,
};

/// Tone of the attention state: the "Needs you" pill and its orange status dot.
pub(super) fn attention_ink() -> Color {
    rt::ATTENTION_INK.get()
}

pub(super) fn attention_fill() -> Color {
    rt::ATTENTION_FILL.get()
}

/// The status dot of an agent mark; `None` while it sits done (the glyph stands alone).
pub(in super::super) fn mark_dot(state: AgentMarkState) -> Option<Color> {
    match state {
        AgentMarkState::Working => Some(rt::AGENT_WORKING_DOT),
        AgentMarkState::Waiting => Some(rt::AGENT_WAITING_DOT.get()),
        AgentMarkState::Failed => Some(rt::AGENT_FAILED_DOT.get()),
        AgentMarkState::Done => None,
    }
}

/// The agent glyph tone: the muted foreground, a touch dimmer than text.
pub(super) fn glyph_ink() -> Color {
    rt::AGENT_GLYPH.get()
}

/// The spinner arc while an agent works.
pub(super) fn working_ink() -> Color {
    rt::AGENT_WORKING_ARC.get()
}

/// Elapsed time label tone: muted at 70%; sleeping rows dim it further.
pub(super) fn time_ink(sleeping: bool, unread: bool) -> Color {
    if unread {
        fg_text()
    } else if sleeping {
        rt::TIME_SLEEPING.get()
    } else {
        crate::theme_tokens::mix(muted(), sidebar_surface(), 70.0)
    }
}

pub(super) fn sleeping_title_ink() -> Color {
    rt::SLEEPING_TITLE.get()
}

pub(super) fn sleeping_moon_ink() -> Color {
    rt::SLEEPING_MOON.get()
}

/// Compact elapsed time (`now`, `40m`, `2h`, `3d`) since the last activity.
pub(in super::super) fn elapsed_label(activity: Option<u64>) -> String {
    let Some(stamp) = activity else {
        return String::new();
    };
    let now = lumen_core::timeutil::now_secs();
    crate::view::text::short_time_ago(stamp, now)
}

/// The review icon tone: merged is violet, an open request takes its checks' tone (green when
/// they pass or there are none), draft and closed stay muted.
pub(super) fn pr_view_color(pr: &crate::state::WorkspacePr) -> Color {
    let dark = t().dark;
    match pr.state_label() {
        "merged" => {
            if dark {
                rt::PR_MERGED.dark
            } else {
                rt::PR_MERGED.light
            }
        }
        "draft" | "closed" => crate::theme_tokens::mix(muted(), sidebar_surface(), 80.0),
        _ => match pr.checks_tone() {
            Some("failure") => {
                if dark {
                    rt::PR_FAILURE.dark
                } else {
                    rt::PR_FAILURE.light
                }
            }
            Some("pending") => {
                if dark {
                    rt::PR_PENDING.dark
                } else {
                    rt::PR_PENDING.light
                }
            }
            Some("cancelled") => crate::theme_tokens::mix(muted(), sidebar_surface(), 80.0),
            _ => {
                if dark {
                    rt::PR_SUCCESS.dark
                } else {
                    rt::PR_SUCCESS.light
                }
            }
        },
    }
}

pub(super) fn pr_view_glyph(pr: &crate::state::WorkspacePr) -> &'static str {
    match pr.state_label() {
        "merged" => agent_glyphs::PR_MERGED,
        "closed" => agent_glyphs::PR_CLOSED,
        "draft" => agent_glyphs::PR_DRAFT,
        _ => agent_glyphs::PR_OPEN,
    }
}

pub(super) fn card_fill(active: bool, hovered: bool) -> Color {
    let dark = t().dark;
    if active {
        fg_u8(if dark { 23 } else { 19 })
    } else if hovered {
        fg_u8(if dark { 14 } else { 11 })
    } else {
        Color::TRANSPARENT
    }
}

/// Display name of an agent glyph id, for tooltips and the accessible label.
pub(in crate::view) fn glyph_name(glyph: &str) -> String {
    crate::view::brand_marks::display_name(glyph)
        .unwrap_or("Lumen") // i18n-ignore
        .to_owned()
}

pub(in super::super) fn mark_state_label(state: AgentMarkState) -> String {
    tr(match state {
        AgentMarkState::Working => "shell.workspaces.mark_working",
        AgentMarkState::Waiting => "shell.workspaces.mark_waiting",
        AgentMarkState::Done => "shell.workspaces.mark_done",
        AgentMarkState::Failed => "shell.workspaces.mark_failed",
    })
}

/// "Claude working" (with " x2" for two of them): the label behind one mark.
pub(in crate::view) fn mark_label(mark: &AgentMark) -> String {
    let label = tr_args(
        "shell.workspaces.mark_aria",
        &[
            ("agent", Arg::Str(&glyph_name(&mark.glyph))),
            ("state", Arg::Str(&mark_state_label(mark.state))),
        ],
    );
    if mark.count > 1 {
        format!("{label} x{}", mark.count) // i18n-ignore
    } else {
        label
    }
}

/// One agent on the card's second line: its glyph in a 14px box and the status dot in the
/// box's bottom-right corner, 2px past the edge.
pub(super) fn agent_mark(mark: &AgentMark, index: usize, row_index: usize) -> El {
    let mut glyph = row()
        .key(format!("ws.mark.{row_index}.{index}"))
        .size(Size::Fixed(14.0), Size::Fixed(14.0))
        .center()
        .child(
            crate::view::brand_marks::mark_el(&mark.glyph, ICON_SM, glyph_ink()).unwrap_or_else(
                || El::icon(agent_glyphs::glyph_svg(&mark.glyph), ICON_SM, glyph_ink()),
            ),
        );
    if let Some(color) = mark_dot(mark.state) {
        let dot = row()
            .size(Size::Fixed(6.0), Size::Fixed(6.0))
            .radius(RADIUS_XS)
            .fill(color)
            .absolute(10.0, 10.0);
        // A working agent's dot breathes between full and half opacity, six steps a second.
        glyph = glyph.child(if mark.state == AgentMarkState::Working {
            dot.pulse_stepped(0.0)
        } else {
            dot
        });
    }
    glyph
}

/// The elapsed time, right-aligned in its 25px box.
pub(super) fn time_label(text: &str, color: Color, medium: bool) -> El {
    // The text box is a pixel narrower than the text so the last glyph ends at the box edge.
    let label = El::text(text.to_owned(), FS_CAPTION, color).size(
        Size::Fixed(text_width_px(text, FS_CAPTION, false) - 1.0),
        Size::Fixed(TIME_H),
    );
    row()
        .size(Size::Fixed(TIME_W), Size::Fixed(TIME_H))
        .justify(Justify::End)
        .align(Align::Center)
        .child(if medium { label.medium() } else { label })
}

/// Width of the "Needs you" pill: its text at 10px semibold and 6px either side.
pub(super) fn pill_width() -> f32 {
    text_width_px(&tr("shell.workspaces.needs_you"), FS_CAPTION, true) + 18.0
}

/// The "Needs you" pill: orange at 15% with the orange-300 / orange-700 text.
pub(super) fn needs_you_pill() -> El {
    let pill = tr("shell.workspaces.needs_you");
    let text_w = pill_width() - 17.0;
    row()
        .size(Size::Fixed(pill_width()), Size::Fixed(LINE_H_SMALL))
        .radius(RADIUS_SM)
        .fill(attention_fill())
        .center()
        .child(
            El::text(pill, FS_CAPTION, attention_ink())
                .semibold()
                .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
        )
}

/// One worktree card. Title row: name (bold while unread, dim while sleeping), then the "Needs
/// you" pill, a spinner while an agent works, a moon while it sleeps, and the elapsed time.
/// Second row (agents only): a glyph with a status dot per agent and the pull-request icon.
/// "Also changed in docs-pass: 2 files", saying so when the commits already conflict.
pub(in super::super) fn overlap_text(found: &crate::state::RowOverlap) -> String {
    let key = if found.conflicts {
        "review_loop.overlap.conflicts"
    } else {
        "review_loop.overlap.files"
    };
    tr_args(
        key,
        &[
            ("names", Arg::Str(&found.with.join(", "))),
            ("files", Arg::Str(&found.files.join(", "))),
        ],
    )
}

pub(super) fn workspace_card(
    state: &State,
    index: usize,
    row_view: &WorkspaceRowView,
    inner: f32,
    dragging: bool,
    drop_target: bool,
) -> El {
    let open_key = format!("ws.open.{index}");
    // A child worktree sits one step in under its parent.
    let indent = row_view.depth as f32 * 12.0;
    let full_inner = inner;
    let inner = (inner - indent).max(60.0);
    let hovered = is_hovered(state, &open_key);
    let two_line = crate::state::row_two_line(row_view);
    let card_h = crate::state::card_height(row_view);
    let dim_row = row_view.sleeping || row_view.archived;
    let (cluster, cluster_w) = title_cluster(row_view, inner, dim_row);
    let title_budget = (inner - 20.0 - cluster_w - 8.0).max(0.0);
    let bold = row_view.unread;
    let title = fit_text(&row_view.name, FS_BODY, title_budget, bold);
    let title_color = if dim_row {
        sleeping_title_ink()
    } else {
        fg_text()
    };
    let row1 = row()
        .size(Size::Grow(1.0), Size::Fixed(TITLE_ROW_H))
        .padding(edges(0.0, 0.0, CLUSTER_PAD, 0.0))
        .align(Align::Center)
        .gap(SPACE_XS)
        .child(sized_label(
            title,
            FS_BODY,
            title_color,
            TITLE_ROW_H - 1.0,
            if bold {
                FontWeight::SemiBold
            } else {
                FontWeight::Regular
            },
        ))
        .child(spacer())
        .children(cluster);
    let row2_h = if row_view.pr.is_some() { 24.0 } else { 16.0 };
    let body_h = if two_line {
        TITLE_ROW_H + SPACE_XS + row2_h
    } else {
        TITLE_ROW_H
    };
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .gap(SPACE_XS)
        .child(row1);
    if two_line {
        body = body.child(status_row(row_view, index, row2_h));
    }
    let path = row_view.path.clone();
    let label = card_label(row_view);
    let pad_y = if two_line { SPACE_MD } else { SPACE_SM };
    let main = crate::view::widgets::press::Pressable::new(open_key, label)
        .rest(if dragging {
            fg_u8(ALPHA_HOVER)
        } else {
            card_fill(
                row_view.active || state.workspace_selected(&row_view.path),
                hovered,
            )
        })
        .build(
            row()
                .role("listitem")
                .selected(row_view.active || state.workspace_selected(&row_view.path))
                .size(Size::Grow(1.0), Size::Fixed(card_h))
                .radius(RADIUS_MD)
                .padding(edges(SPACE_LG, pad_y, SPACE_MD, pad_y))
                .align(Align::Center)
                .child(body),
            move |s: &mut State| s.press_workspace_row(&path),
        );
    let mut card = row()
        .key(format!("ws.card.{index}"))
        .size(Size::Grow(1.0), Size::Fixed(card_h + WORKSPACE_CARD_GAP))
        .padding(edges(indent, 0.0, 0.0, WORKSPACE_CARD_GAP))
        .child(main);
    if let Some(serial) = state.workspace_reveal_serial(&row_view.path) {
        card = card.child(workspace_reveal_glow(
            format!("ws.reveal.{serial}"),
            inner,
            card_h,
            RADIUS_MD,
            lumen_framework::Flash::workspace_reveal(),
        ));
    }
    if row_view.runnable {
        let path = row_view.path.clone();
        let (icon, text, tint) = if row_view.running {
            (AppIcon::Stop, tr("review_loop.run.stop"), red())
        } else {
            (AppIcon::Play, tr("review_loop.run.start"), muted())
        };
        card = card.child(
            crate::view::widgets::press::Pressable::new(format!("ws.run.{index}"), text)
                .build(
                    row()
                        .size(Size::Fixed(RUN_BUTTON_W), Size::Fixed(RUN_BUTTON_W))
                        .radius(RADIUS_SM)
                        .center()
                        .child(El::icon(icons::svg(icon), ICON_SM, tint)),
                    move |s: &mut State| s.toggle_worktree_run(&path),
                )
                .absolute(inner - 9.0 - CLUSTER_PAD - RUN_BUTTON_W, pad_y),
        );
    }
    card = drop_targets(
        state,
        card,
        (index, card_h),
        (inner, full_inner),
        (dragging, drop_target),
    );
    card
}

/// The right cluster of the title row, measured for the title's budget.
fn title_cluster(row_view: &WorkspaceRowView, inner: f32, dim_row: bool) -> (Vec<El>, f32) {
    let two_line = crate::state::row_two_line(row_view);
    let working = row_view
        .marks
        .iter()
        .any(|mark| mark.state == AgentMarkState::Working)
        || row_view.busy;
    let waiting = row_view.needs_you
        || row_view
            .marks
            .iter()
            .any(|mark| mark.state == AgentMarkState::Waiting);
    let time = elapsed_label(row_view.activity);
    // The right cluster of the title row, measured for the title's budget.
    let mut cluster_w = CLUSTER_PAD;
    let mut cluster: Vec<El> = Vec::new();
    if waiting {
        cluster_w += pill_width() + 4.0;
        cluster.push(needs_you_pill());
    }
    if working && !waiting {
        cluster_w += 12.0;
        cluster.push(crate::view::widgets::working_spinner(
            ICON_SM,
            working_ink(),
        ));
    } else {
        if dim_row {
            cluster_w += 14.0 + 4.0;
            cluster.push(
                row()
                    .size(Size::Fixed(14.0), Size::Fixed(14.0))
                    .center()
                    .child(El::icon(nav_icons::MOON, ICON_SM, sleeping_moon_ink())),
            );
        }
        if row_view.muted {
            cluster_w += 14.0 + 4.0;
            cluster.push(
                row()
                    .size(Size::Fixed(14.0), Size::Fixed(14.0))
                    .center()
                    .child(El::icon(nav_icons::BELL_OFF, ICON_SM, muted())),
            );
        }
        if !two_line && let Some(pr) = &row_view.pr {
            cluster_w += 14.0 + 4.0;
            cluster.push(El::icon(pr_view_glyph(pr), ICON_MD, pr_view_color(pr)));
        }
        if !time.is_empty() && inner >= 170.0 {
            cluster_w += TIME_W;
            cluster.push(time_label(
                &time,
                time_ink(dim_row, row_view.unread),
                row_view.unread,
            ));
        }
    }
    if let Some(found) = &row_view.overlap {
        cluster_w += 14.0 + 4.0;
        cluster.push(El::icon(
            icons::svg(AppIcon::TriangleAlert),
            ICON_SM,
            if found.conflicts { red() } else { yellow() },
        ));
    }
    // The button itself sits above the card; this keeps the title clear of it.
    if row_view.runnable {
        cluster_w += RUN_BUTTON_W + 4.0;
        cluster.push(row().size(Size::Fixed(RUN_BUTTON_W), Size::Fixed(RUN_BUTTON_W)));
    }
    (cluster, cluster_w)
}

/// The second line: agent marks and the pull request.
fn status_row(row_view: &WorkspaceRowView, index: usize, row2_h: f32) -> El {
    let mut row2 = row()
        .size(Size::Grow(1.0), Size::Fixed(row2_h))
        .padding(edges(0.0, 0.0, CLUSTER_PAD, 0.0))
        .align(Align::Center)
        .gap(SPACE_2XS);
    let shown: Vec<&AgentMark> = row_view.marks.iter().take(4).collect();
    for (mark_index, mark) in shown.iter().enumerate() {
        row2 = row2.child(agent_mark(mark, mark_index, index));
    }
    if row_view.marks.len() > shown.len() {
        row2 = row2.child(
            row()
                .size(Size::Fixed(14.0), Size::Fixed(14.0))
                .center()
                .child(El::icon(nav_icons::ELLIPSIS, ICON_SM, muted())),
        );
    }
    row2 = row2.child(spacer());
    if let Some(pr) = &row_view.pr {
        row2 = row2.child(
            row()
                .key(format!("ws.pr.{index}"))
                .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                .center()
                .child(El::icon(pr_view_glyph(pr), ICON_MD, pr_view_color(pr))),
        );
    }
    row2
}

/// What assistive technology hears for the card.
fn card_label(row_view: &WorkspaceRowView) -> String {
    let pr_label = row_view.pr.as_ref().map(crate::state::WorkspacePr::label);
    let overlap = row_view.overlap.as_ref().map(overlap_text);
    let pr_aria = row_view
        .pr
        .as_ref()
        .map(|pr| {
            let checks = pr.ci_label();
            let checks = if checks.is_empty() {
                String::new()
            } else {
                tr_args(
                    "shell.workspaces.pr_checks",
                    &[("checks", Arg::Str(&checks))],
                )
            };
            tr_args(
                "shell.workspaces.pr_aria",
                &[
                    ("label", Arg::Str(pr_label.as_deref().unwrap_or_default())),
                    ("state", Arg::Str(&pr.state_text())),
                    ("checks", Arg::Str(&checks)),
                ],
            )
        })
        .unwrap_or_default();
    let branch_label = if row_view.branch.is_empty() {
        tr("shell.workspaces.detached")
    } else {
        row_view.branch.clone()
    };
    let current = if row_view.active {
        tr("shell.workspaces.current")
    } else {
        String::new()
    };
    let mut label = tr_args(
        "shell.workspaces.card_aria",
        &[
            ("name", Arg::Str(&row_view.name)),
            ("branch", Arg::Str(&branch_label)),
            ("current", Arg::Str(&current)),
            ("pr", Arg::Str(&pr_aria)),
        ],
    );
    for mark in &row_view.marks {
        label.push_str(&format!(" · {}", mark_label(mark)));
    }
    if row_view.needs_you {
        label.push_str(&format!(" · {}", tr("shell.workspaces.needs_you")));
    }
    if let Some(text) = &overlap {
        label.push_str(&format!(" · {text}")); // i18n-ignore
    }
    label
}

/// While a card is carried, the three hit zones over this one and where it would land.
fn drop_targets(
    state: &State,
    mut card: El,
    (index, card_h): (usize, f32),
    (inner, full_inner): (f32, f32),
    (dragging, drop_target): (bool, bool),
) -> El {
    // While a card is carried, three hit zones cover this one: the gutters above and below
    // reorder, the body nests. They are real buttons so they win the hover over the card.
    if state.workspace_drag_paths().0.is_some() && !dragging {
        let gutter = (card_h * 0.2).min(8.0);
        let zone = |name: &str, y: f32, h: f32| {
            crate::view::widgets::press::Pressable::new(
                format!("ws.zone.{name}.{index}"),
                String::new(),
            )
            .frame(row())
            .size(Size::Fixed(inner), Size::Fixed(h))
            .absolute(0.0, y)
        };
        card = card
            .child(zone("before", 0.0, gutter))
            .child(zone("nest", gutter, (card_h - gutter * 2.0).max(1.0)))
            .child(zone("after", card_h - gutter, gutter + WORKSPACE_CARD_GAP));
    }
    if drop_target {
        use crate::state::WorkspaceDropZone;
        let primary = t().accent;
        card = match state.workspace_drag_zone() {
            WorkspaceDropZone::Nest => card.child(
                row()
                    .key(format!("ws.nest.{index}"))
                    .role("presentation")
                    .size(Size::Fixed(inner), Size::Fixed(card_h))
                    .absolute(0.0, 0.0)
                    .radius(RADIUS_MD)
                    .fill(wash(primary, 32))
                    .border(primary, 1.0),
            ),
            zone => card.child(
                crate::view::widgets::drag::DropIndicator::line(
                    &format!("ws.drop.{index}"),
                    crate::view::widgets::drag::ResizeOrientation::Horizontal,
                    full_inner,
                    2.0,
                )
                .position(
                    0.0,
                    if zone == WorkspaceDropZone::After {
                        card_h + WORKSPACE_CARD_GAP - 2.0
                    } else {
                        0.0
                    },
                )
                .color(primary)
                .build(),
            ),
        };
    }
    card
}
