//! The History view of the Source Control tab: the commit graph with refs, and the detail page of
//! a commit with its message and changed files. The graph is drawn with rectangles only:
//! vertical runs for lanes and horizontal elbows for branch and merge links.

use super::fit_path::{fit_middle, text_width};
use super::source_control::git_color;
use super::source_control_widgets::{PillTone, divider, pill, section_label, windowed};
use crate::icons::AppIcon;
use crate::state::i18n::Arg;
use crate::state::{CommitRow, GraphRow, HistoryLoad, LANE_COLORS, RefKind, ScmKind};
use crate::theme_tokens::mix_alpha;
use crate::view::i18n::{lang, tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, mono_width, wrap_to_width};
use crate::view::theme::FS_3XS;
use crate::view::theme::{
    FS_MICRO, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, edges, fg_text, inspector_surface, muted,
};
use crate::view::widgets::{fixed_label, icon_button, is_hovered, spacer};

/// Height of one commit row (the reference graph's `SWIMLANE_HEIGHT`).
pub(super) const COMMIT_ROW_H: f32 = 24.0;
/// Width of one graph lane (`SWIMLANE_WIDTH`).
const LANE_W: f32 = 11.0;
/// Line thickness (a 1px stroke in the reference).
const LINE: f32 = 1.0;
/// Commit node diameter (`CIRCLE_RADIUS` 3.5).
const NODE: f32 = 7.0;
/// Merge commit node: a ring of radius `CIRCLE_RADIUS + 1` with a hole of `CIRCLE_RADIUS - 1.5`.
const MERGE_NODE: f32 = 9.0;
const MERGE_HOLE: f32 = 4.0;
/// `HEAD` node: radius `CIRCLE_RADIUS + 3` with a 1.5px background ring and a dot of radius 1.5.
const HEAD_NODE: f32 = 13.0;
const HEAD_DOT: f32 = 3.0;
const FILE_ROW_H: f32 = 26.0;
/// Space between a commit's author line and its actions.
const PILL_GAP: f32 = 8.0;

/// Colour of lane colour index `i`.
pub(super) fn lane_color(i: usize) -> Color {
    const DARK: [(u8, u8, u8); LANE_COLORS] = [
        (0x4f, 0x9c, 0xf5),
        (0x5a, 0xc8, 0x7a),
        (0xe5, 0xa5, 0x4b),
        (0xc0, 0x7b, 0xe8),
        (0xe8, 0x6f, 0x9a),
        (0x4f, 0xcf, 0xcf),
    ];
    const LIGHT: [(u8, u8, u8); LANE_COLORS] = [
        (0x1f, 0x6f, 0xd1),
        (0x1c, 0x8c, 0x4a),
        (0xb0, 0x6a, 0x0c),
        (0x8a, 0x3f, 0xc2),
        (0xc2, 0x3d, 0x74),
        (0x0f, 0x86, 0x86),
    ];
    let (r, g, b) = if t().dark { DARK } else { LIGHT }[i % LANE_COLORS];
    Color::rgb(r, g, b)
}

fn lane_x(lane: usize) -> f32 {
    6.0 + lane as f32 * LANE_W + LANE_W / 2.0
}

/// The graph cell of one row: lane runs, elbows and the commit node.
pub(super) fn graph_cell(graph: &GraphRow, columns: usize, head: bool, surface: Color) -> El {
    let cols = columns.max(1);
    let w = cols as f32 * LANE_W + 12.0;
    let h = COMMIT_ROW_H;
    let mid = h / 2.0;
    let mut cell = col().size(Size::Fixed(w), Size::Fixed(h)).clip();
    let vline = |lane: usize, y0: f32, y1: f32, color: Color| {
        row()
            .size(Size::Fixed(LINE), Size::Fixed((y1 - y0).max(0.0)))
            .fill(color)
            .absolute(lane_x(lane) - LINE / 2.0, y0)
    };
    let hline = |from: usize, to: usize, y: f32, color: Color| {
        let (a, b) = (lane_x(from.min(to)), lane_x(from.max(to)));
        row()
            .size(Size::Fixed(b - a + LINE), Size::Fixed(LINE))
            .fill(color)
            .absolute(a - LINE / 2.0, y - LINE / 2.0)
    };
    for piece in &graph.top {
        let color = lane_color(piece.color);
        cell = cell.child(vline(piece.lane, 0.0, mid, color));
        if piece.to_node && piece.lane != graph.lane {
            cell = cell.child(hline(piece.lane, graph.lane, mid, color));
        }
    }
    for piece in &graph.bottom {
        let color = lane_color(piece.color);
        if piece.from == piece.to {
            cell = cell.child(vline(piece.to, mid, h, color));
        } else {
            cell = cell
                .child(hline(piece.from, piece.to, mid, color))
                .child(vline(piece.to, mid, h, color));
        }
    }
    {
        let color = lane_color(graph.color);
        let cx = lane_x(graph.lane);
        let disc = |d: f32, fill: Color| {
            row()
                .size(Size::Fixed(d), Size::Fixed(d))
                .fill(fill)
                .radius(d / 2.0)
                .absolute(cx - d / 2.0, mid - d / 2.0)
        };
        if head {
            // Lane-coloured disc, a surface-coloured rim and a surface-coloured dot.
            cell = cell
                .child(disc(HEAD_NODE + 3.0, surface))
                .child(disc(HEAD_NODE, color))
                .child(disc(HEAD_DOT, surface));
        } else if graph.merge {
            cell = cell
                .child(disc(MERGE_NODE, color))
                .child(disc(MERGE_HOLE, surface));
        } else {
            cell = cell.child(disc(NODE, color));
        }
    }
    cell
}

fn ref_colors(kind: RefKind) -> (Color, Color) {
    // (text, fill)
    let dark = t().dark;
    let pick = |d: (u8, u8, u8), l: (u8, u8, u8)| {
        let (r, g, b) = if dark { d } else { l };
        Color::rgb(r, g, b)
    };
    let base = match kind {
        RefKind::Head => pick((0x4f, 0x9c, 0xf5), (0x1f, 0x6f, 0xd1)),
        RefKind::Branch => pick((0x5a, 0xc8, 0x7a), (0x1c, 0x8c, 0x4a)),
        RefKind::Remote => pick((0xa0, 0xa6, 0xb2), (0x5b, 0x62, 0x70)),
        RefKind::Tag => pick((0xe5, 0xa5, 0x4b), (0xb0, 0x6a, 0x0c)),
    };
    (base, mix_alpha(base, 22.0, 255))
}

/// A ref chip (`text-3xs` pill) and its width.
fn ref_chip(name: &str, kind: RefKind, max_w: f32) -> (El, f32) {
    let (text_color, fill) = ref_colors(kind);
    let shown = fit_text(name, FS_MICRO, (max_w - 10.0).max(16.0), false);
    let tw = text_width(&shown, FS_MICRO, false).ceil() + 1.0;
    let w = tw + 10.0;
    (
        row()
            .size(Size::Fixed(w), Size::Fixed(16.0))
            .fill(fill)
            .radius(RADIUS_SM)
            .center()
            .child(El::text(shown, FS_MICRO, text_color).size(Size::Fixed(tw), Size::Fixed(14.0))),
        w,
    )
}

/// `3d`-style age of a commit.
fn age(state: &State, time: i64) -> String {
    crate::state::i18n::relative_time(lang(), time, state.scm_depth().now_secs())
}

fn age_width(state: &State, commit: &CommitRow) -> f32 {
    text_width(&age(state, commit.time), FS_MICRO, false).ceil() + 1.0
}

fn commit_row(state: &State, width: f32, columns: usize, when_w: f32, commit: &CommitRow) -> El {
    let key = format!("scm.commit.{}", commit.id);
    let hovered = is_hovered(state, &key);
    let head = commit.refs.iter().any(|r| r.kind == RefKind::Head);
    let surface = if hovered {
        mix_alpha(t().accent, 40.0, 255)
    } else {
        inspector_surface()
    };
    let graph = graph_cell(&commit.graph, columns, head, surface);
    let graph_w = columns.max(1) as f32 * LANE_W + 12.0;
    let hash = commit.short().to_owned();
    let hash_w = mono_width(&hash, FS_MICRO).ceil() + 1.0;
    let when = age(state, commit.time);
    let right_w = hash_w + 8.0 + when_w;
    let inner = (width - graph_w - 12.0 - right_w - 8.0).max(60.0);
    // Chips first (at most two), then the subject takes the rest.
    let mut chips = row().gap(4.0).align(Align::Center);
    let mut chips_w = 0.0_f32;
    let mut shown = 0;
    for r in commit.refs.iter().take(2) {
        let (chip, w) = ref_chip(&r.name, r.kind, (inner * 0.55).max(48.0));
        if chips_w + w + 4.0 > inner * 0.65 {
            break;
        }
        chips = chips.child(chip);
        chips_w += w + 4.0;
        shown += 1;
    }
    if commit.refs.len() > shown && shown > 0 {
        let extra = format!("+{}", commit.refs.len() - shown);
        let (chip, w) = ref_chip(&extra, RefKind::Remote, 48.0);
        chips = chips.child(chip);
        chips_w += w + 4.0;
    }
    let chips = chips.size(Size::Fixed((chips_w - 4.0).max(0.0)), Size::Fixed(16.0));
    let subject_w = (inner - chips_w).max(40.0);
    let subject = fit_text(&commit.subject, FS_SMALL, subject_w, false);
    let selected = state.scm_depth().selected_commit() == Some(commit.id.as_str());
    let mut el = crate::view::widgets::press::Pressable::new(
        key,
        format!("{} {}", commit.short(), commit.subject),
    )
    .build(
        row()
            .checked(selected)
            .size(Size::Fixed(width), Size::Fixed(COMMIT_ROW_H))
            .padding(edges(4.0, 0.0, 12.0, 0.0))
            .gap(4.0)
            .align(Align::Center)
            .child(graph),
        {
            let id = commit.id.clone();
            move |s: &mut State| s.scm_select_commit(&id)
        },
    );
    if hovered {
        el = el.fill(mix_alpha(t().accent, 40.0, 255));
    }
    el.child(
        row()
            .size(Size::Fixed(inner), Size::Fixed(18.0))
            .gap(6.0)
            .align(Align::Center)
            .clip()
            .child(chips)
            .child(El::text(subject.clone(), FS_SMALL, fg_text()).size(
                Size::Fixed(text_width(&subject, FS_SMALL, false) + 1.0),
                Size::Fixed(16.0),
            )),
    )
    .child(spacer())
    .child(El::mono(hash, FS_MICRO, muted()).size(Size::Fixed(hash_w), Size::Fixed(14.0)))
    .child(El::text(when, FS_MICRO, muted()).size(Size::Fixed(when_w), Size::Fixed(14.0)))
}

fn centered_note(width: f32, height: f32, title: &str, detail: &str) -> El {
    let mut c = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(16.0, 28.0, 16.0, 0.0))
        .gap(4.0);
    c = c.child(
        El::text(
            fit_text(title, FS_SMALL, width - 32.0, true),
            FS_SMALL,
            fg_text(),
        )
        .semibold()
        .size(Size::Fixed(width - 32.0), Size::Fixed(18.0)),
    );
    for line in wrap_to_width(detail, FS_TINY, width - 32.0, false)
        .into_iter()
        .take(6)
    {
        c = c.child(
            El::text(line, FS_TINY, muted()).size(Size::Fixed(width - 32.0), Size::Fixed(16.0)),
        );
    }
    c
}

/// The four-way switcher under the branch row: Changes, History, Stashes, Branches.
/// The History body: the graph list, or the detail page of the open commit.
pub(super) fn history_body(state: &State, width: f32, height: f32) -> El {
    let depth = state.scm_depth();
    if depth.selected_commit().is_some() {
        return commit_detail(state, width, height);
    }
    let toolbar_h = 30.0;
    let mut body = col().size(Size::Fixed(width), Size::Fixed(height));
    let title = if depth.history_current_only() {
        tr("git.history.current")
    } else {
        tr("git.history.all")
    };
    let refresh_tip = tr("git.history.refresh");
    let scope_w = (text_width(&title, FS_SMALL, false).ceil() + 36.0).min(width - 60.0);
    let scope_hover = is_hovered(state, "scm.history.scope");
    body = body.child(
        row()
            .size(Size::Fixed(width), Size::Fixed(toolbar_h))
            .padding(edges(12.0, 0.0, 8.0, 0.0))
            .align(Align::Center)
            .gap(4.0)
            .child(
                crate::view::widgets::press::Pressable::new(
                    "scm.history.scope",
                    tr("git.history.scope"),
                )
                .rest(if scope_hover {
                    mix_alpha(t().input, 50.0, t().input.a)
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(scope_w), Size::Fixed(24.0))
                        .border(
                            crate::view::theme::over(t().input, inspector_surface()),
                            1.0,
                        )
                        .radius(RADIUS_MD)
                        .padding(edges(8.0, 0.0, 6.0, 0.0))
                        .gap(4.0)
                        .align(Align::Center)
                        .child(
                            El::text(
                                fit_text(&title, FS_SMALL, scope_w - 30.0, false),
                                FS_SMALL,
                                fg_text(),
                            )
                            .size(Size::Fixed(scope_w - 30.0), Size::Fixed(16.0)),
                        )
                        .child(El::icon(
                            crate::icons::svg(AppIcon::ChevronDown),
                            crate::view::theme::ICON_SM,
                            muted(),
                        )),
                    |s: &mut State| s.scm_history_toggle_scope(),
                ),
            )
            .child(spacer())
            .child(
                icon_button(
                    state,
                    AppIcon::Refresh,
                    "scm.history.refresh",
                    &refresh_tip,
                    12.0,
                    muted(),
                )
                .on_press(|s: &mut State| s.scm_history_refresh()),
            ),
    );
    let list_h = height - toolbar_h;
    match depth.history_load() {
        HistoryLoad::Failed(said) => {
            let note = centered_note(width, list_h, &tr("git.history.failed"), said).child(
                row()
                    .size(Size::Fixed(width - 32.0), Size::Fixed(32.0))
                    .child(pill(
                        state,
                        "scm.history.retry",
                        &tr("scm.retry"),
                        PillTone::Plain,
                        false,
                        |s: &mut State| s.scm_history_refresh(),
                    )),
            );
            return body.child(note);
        }
        HistoryLoad::Idle | HistoryLoad::Loading if depth.commits().is_empty() => {
            return body.child(centered_note(width, list_h, &tr("git.history.loading"), ""));
        }
        _ => {}
    }
    if depth.commits().is_empty() {
        return body.child(centered_note(
            width,
            list_h,
            &tr("git.history.empty"),
            &tr("git.history.empty_detail"),
        ));
    }
    let columns = depth.graph_columns();
    let more = depth.history_more();
    let mut heights: Vec<f32> = vec![COMMIT_ROW_H; depth.commits().len()];
    if more {
        heights.push(40.0);
    }
    let commits = depth.commits();
    // One width for the age column, so the hashes before it line up.
    let when_w = commits
        .iter()
        .map(|commit| age_width(state, commit))
        .fold(0.0_f32, f32::max);
    body.child(windowed(
        state,
        width,
        list_h,
        &heights,
        &|index| match commits.get(index) {
            Some(commit) => commit_row(state, width, columns, when_w, commit),
            None => row()
                .size(Size::Fixed(width), Size::Fixed(40.0))
                .center()
                .child(pill(
                    state,
                    "scm.history.more",
                    &tr("git.history.more"),
                    PillTone::Plain,
                    false,
                    |s: &mut State| s.scm_history_more(),
                )),
        },
    ))
}

fn commit_detail(state: &State, width: f32, height: f32) -> El {
    let depth = state.scm_depth();
    let id = depth.selected_commit().unwrap_or_default().to_owned();
    let summary = depth.commits().iter().find(|c| c.id == id);
    let inner = width - 24.0;
    let shown_id = fit_middle(&id, FS_SMALL, (inner - 88.0).max(60.0), false);
    let header = row()
        .size(Size::Fixed(width), Size::Fixed(34.0))
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .align(Align::Center)
        .gap(4.0)
        .child(
            icon_button(
                state,
                AppIcon::ChevronLeft,
                "scm.commit.back",
                &tr("git.history.back"),
                14.0,
                muted(),
            )
            .on_press({
                let id = id.clone();
                move |s: &mut State| s.scm_select_commit(&id)
            }),
        )
        .child(El::mono(shown_id.clone(), FS_SMALL, fg_text()).size(
            Size::Fixed(mono_width(&shown_id, FS_SMALL).ceil() + 1.0),
            Size::Fixed(18.0),
        ))
        .child(spacer())
        .child(
            icon_button(
                state,
                AppIcon::Copy,
                "scm.commit.copy",
                &tr("git.commit.copy"),
                13.0,
                muted(),
            )
            .on_press({
                let id = id.clone();
                move |s: &mut State| s.scm_copy_commit_id(&id)
            }),
        );
    let mut out = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .child(header)
        .child(divider(width));
    let body_h = height - 35.0;
    let Some(detail) = depth.detail() else {
        let fallback = summary.map_or(String::new(), |c| c.subject.clone());
        return out.child(centered_note(
            width,
            body_h,
            &fallback,
            &tr("git.history.loading"),
        ));
    };
    if let HistoryLoad::Failed(said) = &detail.load {
        let note = centered_note(width, body_h, &tr("git.history.failed"), said).child(
            row()
                .size(Size::Fixed(width - 32.0), Size::Fixed(32.0))
                .child(pill(
                    state,
                    "scm.commit.retry",
                    &tr("scm.retry"),
                    PillTone::Plain,
                    false,
                    |s: &mut State| s.scm_retry_commit_detail(),
                )),
        );
        return out.child(note);
    }
    // Message block.
    let mut lines = detail.message.lines();
    let subject = lines.next().unwrap_or("").to_owned();
    let body_text: String = lines.collect::<Vec<_>>().join("\n").trim().to_owned();
    let subject_lines = wrap_to_width(&subject, FS_SMALL + 1.0, inner, true);
    let subject_lines: Vec<String> = subject_lines.into_iter().take(3).collect();
    let body_lines: Vec<String> = if body_text.is_empty() {
        Vec::new()
    } else {
        wrap_to_width(&body_text, FS_TINY, inner, false)
            .into_iter()
            .take(14)
            .collect()
    };
    let author = if detail.email.is_empty() {
        detail.author.clone()
    } else {
        format!("{} <{}>", detail.author, detail.email)
    };
    let by = tr_args(
        "git.commit.by",
        &[
            ("author", Arg::Str(&author)),
            (
                "when",
                Arg::Str(&crate::state::i18n::format_datetime(lang(), detail.time)),
            ),
        ],
    );
    let parents: Vec<String> = summary.map(|c| c.parents.clone()).unwrap_or_default();
    let mut heights = vec![heights_first(&subject_lines) + 26.0];
    if !body_lines.is_empty() {
        heights.push(body_lines.len() as f32 * 16.0 + 8.0);
    }
    if !parents.is_empty() {
        heights.push(24.0);
    }
    let fixed = heights.len();
    heights.push(28.0); // files label
    if detail.files.is_empty() {
        heights.push(26.0);
    }
    heights.extend(std::iter::repeat_n(FILE_ROW_H, detail.files.len()));
    let files_label = tr_args("git.commit.files", &[("n", Arg::Usize(detail.files.len()))]);
    let build = |index: usize| -> El {
        if index == 0 {
            let mut c = col()
                .size(
                    Size::Fixed(width),
                    Size::Fixed(heights_first(&subject_lines) + 26.0),
                )
                .padding(edges(12.0, 8.0, 12.0, 0.0))
                .gap(0.0);
            for line in &subject_lines {
                c = c.child(
                    El::text(line.clone(), FS_SMALL + 1.0, fg_text())
                        .semibold()
                        .size(Size::Fixed(inner), Size::Fixed(19.0)),
                );
            }
            let commit_id = detail.id.clone();
            let checkout_id = commit_id.clone();
            let pick_id = commit_id.clone();
            let revert_id = commit_id;
            return c
                .child(row().size(Size::Fixed(1.0), Size::Fixed(4.0)))
                .child(
                    El::text(fit_text(&by, FS_TINY, inner, false), FS_TINY, muted())
                        .size(Size::Fixed(inner), Size::Fixed(16.0)),
                )
                .child(row().size(Size::Fixed(1.0), Size::Fixed(PILL_GAP)))
                .child(
                    row()
                        .size(Size::Fixed(inner), Size::Fixed(26.0))
                        .align(Align::Center)
                        .gap(4.0)
                        .child(pill(
                            state,
                            "scm.commit.checkout",
                            &tr("git.history.checkout"),
                            PillTone::Plain,
                            false,
                            move |s: &mut State| s.scm_commit_checkout(&checkout_id),
                        ))
                        .child(pill(
                            state,
                            "scm.commit.cherry",
                            &tr("git.history.cherry_pick"),
                            PillTone::Plain,
                            false,
                            move |s: &mut State| s.scm_commit_cherry_pick(&pick_id),
                        ))
                        .child(pill(
                            state,
                            "scm.commit.revert",
                            &tr("git.history.revert"),
                            PillTone::Plain,
                            false,
                            move |s: &mut State| s.scm_commit_revert(&revert_id),
                        )),
                );
        }
        let mut next = 1;
        if !body_lines.is_empty() {
            if index == next {
                let mut c = col()
                    .size(
                        Size::Fixed(width),
                        Size::Fixed(body_lines.len() as f32 * 16.0 + 8.0),
                    )
                    .padding(edges(12.0, 0.0, 12.0, 0.0));
                for line in &body_lines {
                    c = c.child(
                        El::text(line.clone(), FS_TINY, fg_text())
                            .size(Size::Fixed(inner), Size::Fixed(16.0)),
                    );
                }
                return c;
            }
            next += 1;
        }
        if !parents.is_empty() {
            if index == next {
                let mut row_el = row()
                    .size(Size::Fixed(width), Size::Fixed(24.0))
                    .padding(edges(12.0, 0.0, 12.0, 0.0))
                    .align(Align::Center)
                    .gap(4.0)
                    .child(El::text(tr("git.commit.parents"), FS_TINY, muted()).size(
                        Size::Fixed(text_width(&tr("git.commit.parents"), FS_TINY, false) + 1.0),
                        Size::Fixed(16.0),
                    ));
                for (parent_index, parent) in parents.iter().take(4).enumerate() {
                    let short = parent.get(..7).unwrap_or(parent).to_owned();
                    let target = parent.clone();
                    let key = format!("scm.commit.parent.{parent_index}");
                    let hovered = is_hovered(state, &key);
                    let shown = short.clone();
                    row_el = row_el.child(
                        crate::view::widgets::press::Pressable::new(
                            key,
                            tr_args("korean.git.parent", &[("short", Arg::Str(&short))]),
                        )
                        .rest(if hovered {
                            mix_alpha(t().accent, 60.0, 255)
                        } else {
                            Color::TRANSPARENT
                        })
                        .build(
                            row()
                                .size(
                                    Size::Fixed(mono_width(&short, FS_TINY).ceil() + 9.0),
                                    Size::Fixed(24.0),
                                )
                                .radius(RADIUS_SM)
                                .center()
                                .child(
                                    El::mono(shown, FS_TINY, git_color(ScmKind::Modified))
                                        .fit_content(),
                                ),
                            move |s: &mut State| s.scm_select_commit(&target),
                        ),
                    );
                }
                return row_el;
            }
            next += 1;
        }
        debug_assert_eq!(next, fixed);
        if index == fixed {
            return section_label(width, &files_label);
        }
        if detail.files.is_empty() {
            return row()
                .size(Size::Fixed(width), Size::Fixed(26.0))
                .padding(edges(12.0, 0.0, 12.0, 0.0))
                .align(Align::Center)
                .child(
                    El::text(tr("git.commit.no_files"), FS_TINY, muted())
                        .size(Size::Fixed(inner), Size::Fixed(16.0)),
                );
        }
        file_row(
            state,
            width,
            index - fixed - 1,
            &detail.files[index - fixed - 1],
        )
    };
    out = out.child(windowed(state, width, body_h, &heights, &build));
    out
}

fn heights_first(subject_lines: &[String]) -> f32 {
    8.0 + subject_lines.len() as f32 * 19.0 + 4.0 + 16.0 + PILL_GAP + 8.0
}

fn file_row(state: &State, width: f32, index: usize, entry: &crate::state::ScmEntry) -> El {
    let key = format!("scm.commit.file.{index}");
    let hovered = is_hovered(state, &key);
    let color = git_color(entry.kind);
    let counts = entry
        .counts
        .filter(|(a, r)| a + r > 0)
        .map(|(a, r)| {
            let mut s = String::new();
            if a > 0 {
                s.push_str(&format!("+{a}"));
            }
            if r > 0 {
                if !s.is_empty() {
                    s.push(' ');
                }
                s.push('\u{2212}');
                s.push_str(&r.to_string());
            }
            s
        })
        .unwrap_or_default();
    let counts_w = if counts.is_empty() {
        0.0
    } else {
        text_width(&counts, 10.0, false).ceil() + 1.0
    };
    let letter = entry.kind.letter().to_string();
    let budget = (width - 12.0 - 16.0 - 4.0 - counts_w - 12.0 - 8.0).max(40.0);
    let (dir, name) = entry
        .path
        .rsplit_once('/')
        .map_or(("", entry.path.as_str()), |(d, n)| (d, n));
    let shown = fit_middle(name, FS_SMALL, budget, false);
    let shown_w = text_width(&shown, FS_SMALL, false).ceil() + 1.0;
    let dir_budget = (budget - shown_w - 6.0).max(0.0);
    let mut label = row()
        .gap(6.0)
        .align(Align::Center)
        .size(Size::Grow(1.0), Size::Fixed(16.0))
        .clip();
    label = label.child(fixed_label(&shown, FS_SMALL, fg_text(), 16.0));
    if !dir.is_empty() && dir_budget > 24.0 {
        label = label.child(fixed_label(
            &fit_middle(dir, FS_TINY, dir_budget, false),
            FS_TINY,
            muted(),
            15.0,
        ));
    }
    let mut el = crate::view::widgets::press::Pressable::new(
        key,
        format!("{} {}", entry.kind.letter(), entry.path),
    )
    .build(
        row()
            .size(Size::Fixed(width), Size::Fixed(FILE_ROW_H))
            .padding(edges(12.0, 0.0, 12.0, 0.0))
            .gap(4.0)
            .align(Align::Center)
            .child(label),
        move |s: &mut State| s.scm_open_commit_file(index),
    );
    if hovered {
        el = el.fill(mix_alpha(t().accent, 40.0, 255));
    }
    if let Some((added, removed)) = entry.counts.filter(|(a, r)| a + r > 0) {
        for (count, sign, kind) in [
            (added, "+", ScmKind::Added),
            (removed, "\u{2212}", ScmKind::Deleted),
        ] {
            if count == 0 {
                continue;
            }
            let text = format!("{sign}{count}");
            let w = text_width(&text, 10.0, false).ceil() + 1.0;
            el = el.child(
                El::text(text, FS_3XS, git_color(kind)).size(Size::Fixed(w), Size::Fixed(14.0)),
            );
        }
    }
    el = el.child(
        row()
            .size(Size::Fixed(16.0), Size::Fixed(24.0))
            .center()
            .child(
                El::text(letter, FS_3XS, color)
                    .bold()
                    .size(Size::Fixed(10.0), Size::Fixed(14.0)),
            ),
    );
    el
}

/// Tooltips of the history view's controls and rows.
pub(super) fn tooltip(state: &State, key: &str) -> Option<String> {
    if let Some(id) = key.strip_prefix("scm.commit.")
        && !id.contains('.')
    {
        let commit = state.scm_depth().commits().iter().find(|c| c.id == id)?;
        return Some(format!("{} {}", commit.short(), commit.subject));
    }
    if let Some(index) = key.strip_prefix("scm.commit.file.") {
        let index: usize = index.parse().ok()?;
        return state
            .scm_depth()
            .detail()
            .and_then(|d| d.files.get(index))
            .map(|f| f.path.clone());
    }
    Some(match key {
        "scm.history.refresh" => tr("git.history.refresh"),
        "scm.history.scope" => tr("git.history.scope"),
        "scm.history.retry" => tr("scm.retry"),
        "scm.commit.back" => tr("git.history.back"),
        "scm.commit.copy" => tr("git.commit.copy"),
        "scm.commit.checkout" => tr("git.history.checkout"),
        "scm.commit.cherry" => tr("git.history.cherry_pick"),
        "scm.commit.revert" => tr("git.history.revert"),
        "scm.commit.retry" => tr("scm.retry"),
        _ => return None,
    })
}
