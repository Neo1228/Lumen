//! Columns, cells and rows of the tasks table.

use super::*;
use crate::view::text::monogram;
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_INNER, FS_BODY, FS_CAPTION, FS_SMALL, ICON_LG, LINE_H_BODY,
    LINE_H_SMALL, RADIUS_MD, RADIUS_SM, ROW_DETAIL_H, SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_XS,
    fg_body, red, yellow,
};

/// The brand mark of a source.
pub(super) fn provider_icon(source: TaskSourceFilter) -> &'static str {
    crate::view::brand_marks::mark(provider_key(source))
        .map_or_else(|| icons::svg(AppIcon::ListChecks), |(svg, _)| svg)
}

pub(super) fn provider_key(source: TaskSourceFilter) -> &'static str {
    match source {
        TaskSourceFilter::GitLab => "gitlab",
        TaskSourceFilter::Linear => "linear",
        TaskSourceFilter::Jira => "jira",
        _ => "github",
    }
}

/// A semantic tone: foreground colour, tinted fill and border over the page.
#[derive(Clone, Copy)]
pub(super) struct Tone {
    pub(super) fg: Color,
    pub(super) fill: Color,
    pub(super) border: Color,
}

pub(super) fn tone(color: Color) -> Tone {
    let bg = t().surface;
    Tone {
        fg: color,
        fill: mix(color, bg, 10.0),
        border: mix(color, bg, 30.0),
    }
}

pub(super) fn tone_neutral() -> Tone {
    let bg = t().surface;
    Tone {
        fg: muted(),
        fill: mix(muted(), bg, 10.0),
        border: mix(muted(), bg, 30.0),
    }
}

pub(super) fn tone_merged() -> Tone {
    tone(t().important)
}

/// Small bordered pill for task labels, optionally with a leading glyph.
pub(super) fn pill(label: &str, glyph: Option<&'static str>, tone: Tone, max_w: f32) -> El {
    let g = glyph.map(|key| (key, tone.fg));
    crate::view::widgets::badge_pill_glyph(
        label,
        FS_CAPTION,
        g,
        tone.fg,
        tone.fill,
        Some((tone.border, 1.0)),
        8.0,
        20.0,
        RADIUS_MD,
        max_w,
    )
}

/// A 20 px avatar: the login's letter over a tint hashed from the name.
pub(super) fn avatar(login: &str) -> El {
    use crate::view::brand as rt;
    let palette = [
        rt::FORGE_BLUE,
        rt::FORGE_GREEN,
        rt::FORGE_YELLOW,
        rt::FORGE_PINK,
        rt::FORGE_PURPLE,
        rt::FORGE_ORANGE,
    ];
    let hash = login
        .bytes()
        .fold(7usize, |h, b| h.wrapping_mul(31) ^ usize::from(b));
    let color = palette[hash % palette.len()];
    let initials = monogram(login);
    let w = text_width_px(&initials, FS_CAPTION, true).ceil() + 1.0;
    row()
        .size(Size::Fixed(CONTROL_INNER), Size::Fixed(CONTROL_INNER))
        .fill(mix(color, t().surface, 22.0))
        .border(t().surface, 2.0)
        .radius(RADIUS_MD)
        .center()
        .child(
            El::text(initials, FS_CAPTION, mix(t().text, color, 45.0))
                .semibold()
                .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)),
        )
}

/// Overlapping avatars (up to three) and a `+n` for the rest.
pub(super) fn avatar_stack(people: &[String], empty: &str, width: f32) -> El {
    if people.is_empty() {
        return text_line(empty, FS_SMALL, dim(), LINE_H_SMALL);
    }
    let shown = people.iter().take(3);
    let count = people.len().min(3) as f32;
    let mut stack = row()
        .size(
            Size::Fixed(20.0 * count + 2.0 * (count - 1.0)),
            Size::Fixed(20.0),
        )
        .align(Align::Center)
        .gap(SPACE_2XS);
    for login in shown {
        stack = stack.child(avatar(login));
    }
    let mut out = row()
        .size(Size::Fixed(width), Size::Fixed(CONTROL_INNER))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(stack);
    if people.len() > 3 {
        out = out.child(text_line(
            format!("+{}", people.len() - 3),
            FS_CAPTION,
            muted(),
            LINE_H_SMALL,
        ));
    }
    out
}

/// How a state word reads on the status chips: green open, purple merged, red or grey closed.
pub(super) fn state_tone(state: &str) -> Tone {
    let lower = state.to_ascii_lowercase();
    if lower.contains("merge") {
        tone_merged()
    } else if lower.contains("clos") || lower.contains("cancel") {
        tone_neutral()
    } else if lower.contains("done") || lower.contains("complete") || lower.contains("resolved") {
        tone_merged()
    } else {
        tone(t().success)
    }
}

pub(in crate::view) fn state_label(state: &str) -> String {
    let lower = state.to_ascii_lowercase();
    if lower == "open" || lower == "opened" {
        tr("forge.tasks.status.open")
    } else if lower == "closed" {
        tr("forge.tasks.status.closed")
    } else if lower.contains("merge") {
        tr("forge.tasks.merge.merged")
    } else {
        state.to_owned()
    }
}

/// A pill with the check outcome.
pub(super) fn checks_cell(task: &ForgeTask, width: f32) -> El {
    let (mut passed, mut failed, mut pending) = (0usize, 0usize, 0usize);
    for part in task.checks.split(", ") {
        let mut words = part.split_whitespace();
        let (Some(count), Some(kind)) = (words.next(), words.next()) else {
            continue;
        };
        let count = count.parse::<usize>().unwrap_or(0);
        match kind {
            "passed" => passed += count,
            "failed" => failed += count,
            "pending" => pending += count,
            _ => {}
        }
    }
    let total = passed + failed + pending;
    let (label, glyph, tone) = if total == 0 {
        (tr("forge.tasks.checks.none"), "minus", tone_neutral())
    } else if failed > 0 {
        (
            tr_args(
                "forge.tasks.checks.failing",
                &[("count", Arg::Usize(failed))],
            ),
            "alert",
            tone(red()),
        )
    } else if pending > 0 {
        (
            tr_args(
                "forge.tasks.checks.pending",
                &[("count", Arg::Usize(pending))],
            ),
            "clock",
            tone(yellow()),
        )
    } else {
        (
            tr_args(
                "settings_a.tasks.checks_all_passed",
                &[("n", Arg::Usize(total))],
            ),
            "check",
            tone(t().success),
        )
    };
    let icon = match glyph {
        "alert" => Some(CIRCLE_ALERT),
        "clock" => Some(CLOCK),
        "check" => Some(CHECK_CIRCLE),
        _ => None,
    };
    pill(&label, icon, tone, width)
}

/// Where the pull request stands for merging.
pub(super) fn merge_cell(task: &ForgeTask, width: f32) -> El {
    let state = task.state.to_ascii_lowercase();
    let (label, tone) = if state.contains("merge") {
        (tr("forge.tasks.merge.merged"), tone_merged())
    } else if state.contains("clos") {
        (tr("forge.tasks.merge.closed"), tone_neutral())
    } else if task.draft || task.merge_state == "DRAFT" {
        (tr("forge.tasks.merge.draft"), tone_neutral())
    } else {
        match task.merge_state.as_str() {
            "CLEAN" | "HAS_HOOKS" | "UNSTABLE" => {
                (tr("forge.tasks.merge.ready"), tone(t().success))
            }
            "DIRTY" => (tr("forge.tasks.merge.conflicts"), tone(red())),
            "BLOCKED" | "BEHIND" => (tr("forge.tasks.merge.blocked"), tone(yellow())),
            _ if task.mergeable.eq_ignore_ascii_case("CONFLICTING") => {
                (tr("forge.tasks.merge.conflicts"), tone(red()))
            }
            _ => (tr("forge.tasks.merge.checking"), tone_neutral()),
        }
    };
    let glyph = if state.contains("merge") || label == tr("forge.tasks.merge.ready") {
        Some(GIT_MERGE)
    } else {
        None
    };
    pill(&label, glyph, tone, width)
}

/// One column of the table.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Col {
    Reviewers,
    Checks,
    Merge,
    Assignees,
    Status,
    Updated,
}

impl Col {
    pub(super) fn width(self) -> f32 {
        match self {
            Self::Reviewers => REVIEWERS_W,
            Self::Checks => CHECKS_W,
            Self::Merge => MERGE_W,
            Self::Assignees => ASSIGNEES_W,
            Self::Status => STATUS_W,
            Self::Updated => UPDATED_W,
        }
    }

    pub(super) fn heading(self) -> String {
        tr(match self {
            Self::Reviewers => "forge.tasks.col.reviewers",
            Self::Checks => "forge.tasks.col.checks",
            Self::Merge => "forge.tasks.col.merge",
            Self::Assignees => "forge.tasks.col.assignees",
            Self::Status => "forge.tasks.col.status",
            Self::Updated => "forge.tasks.col.updated",
        })
    }
}

/// The columns that fit: drop Merge, Reviewers, Updated and Checks (in that order) until the
/// title keeps its minimum.
pub(super) fn columns(kind: TaskKind, inner: f32) -> Vec<Col> {
    let mut cols = match kind {
        TaskKind::PullRequest => vec![Col::Reviewers, Col::Checks, Col::Merge, Col::Updated],
        TaskKind::Issue => vec![Col::Assignees, Col::Status, Col::Updated],
    };
    let used = |cols: &[Col]| {
        ID_W + ACTIONS_W
            + cols.iter().map(|c| c.width()).sum::<f32>()
            + GAP * (cols.len() as f32 + 2.0)
    };
    for drop in [
        Col::Merge,
        Col::Reviewers,
        Col::Assignees,
        Col::Updated,
        Col::Checks,
    ] {
        if inner - used(&cols) >= TITLE_MIN_W {
            break;
        }
        cols.retain(|c| *c != drop);
    }
    cols
}

pub(super) fn tab_kind_key(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::PullRequest => "prs",
        TaskKind::Issue => "issues",
    }
}

pub(super) fn task_row(
    state: &State,
    index: usize,
    task: &ForgeTask,
    width: f32,
    title_w: f32,
    cols: &[Col],
    key_prefix: &str,
) -> El {
    let key = format!("{key_prefix}tasks.item.{index}");
    let hovered = is_hovered(state, &key);
    let kind_word = match task.kind {
        TaskKind::PullRequest => tr("forge.tasks.kind.pr"),
        TaskKind::Issue => tr("forge.tasks.kind.issue"),
    };
    // ID pill: glyph and `#n`, mono 11 px, a faint border.
    let raw_id = if task.id.is_empty() {
        String::new()
    } else if task.id.chars().all(|c| c.is_ascii_digit()) {
        format!("#{}", task.id)
    } else {
        task.id.clone()
    };
    let id = if !raw_id.is_empty() && task.source.eq_ignore_ascii_case("github") {
        format!("gh {raw_id}")
    } else {
        raw_id
    };
    let id_shown = {
        let mut text = id;
        while mono_width(&text, FS_CAPTION) > ID_W - 12.0 - 20.0 && text.chars().count() > 3 {
            text.pop();
        }
        text
    };
    let glyph_tone = state_tone(&task.state);
    let (glyph, glyph_color) = match task.kind {
        TaskKind::PullRequest if task.draft => (PULL_REQUEST_DRAFT, muted()),
        TaskKind::PullRequest => (PULL_REQUEST, glyph_tone.fg),
        TaskKind::Issue => (icons::svg(AppIcon::CircleDot), glyph_tone.fg),
    };
    let id_shown_w = (mono_width(&id_shown, FS_CAPTION) + 1.0).ceil();
    let id_pill = row()
        .size(
            Size::Fixed((id_shown_w + 12.0 + 20.0 + 1.0).ceil().min(ID_W)),
            Size::Fixed(CONTROL_INNER),
        )
        .border(over(divider(), t().surface), 1.0)
        .radius(RADIUS_SM)
        .padding(edges(SPACE_SM, 0.0, SPACE_SM, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(El::icon(glyph, ICON_LG, glyph_color))
        .child(
            El::mono(id_shown, FS_CAPTION, muted())
                .size(Size::Fixed(id_shown_w), Size::Fixed(LINE_H_SMALL)),
        );
    // Title and the meta line: author, draft marker, up to three labels.
    let title = fit_text(&task.title, FS_BODY, title_w, true);
    let mut meta = row().gap(SPACE_MD).align(Align::Center);
    let author = if task.author.is_empty() {
        tr("forge.tasks.unknown_author")
    } else {
        task.author.clone()
    };
    let mut meta_used = 0.0;
    let author_shown = fit_text(&author, FS_SMALL, (title_w * 0.4).max(60.0), false);
    let author_w = text_width_px(&author_shown, FS_SMALL, false).ceil() + 1.0;
    meta = meta.child(
        El::text(author_shown, FS_SMALL, muted())
            .size(Size::Fixed(author_w), Size::Fixed(LINE_H_SMALL)),
    );
    meta_used += author_w;
    if !task.repo.is_empty() {
        let shown = fit_text(&task.repo, FS_CAPTION, 110.0, false);
        let w = text_width_px(&shown, FS_CAPTION, false).ceil() + 1.0 + 12.0;
        if meta_used + 10.0 + w <= title_w {
            meta_used += 10.0 + w;
            meta = meta.child(
                row()
                    .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL))
                    .fill(mix(t().selected, t().surface, 18.0))
                    .border(mix(t().selected, t().surface, 30.0), 1.0)
                    .radius(RADIUS_MD)
                    .center()
                    .child(
                        El::text(shown, FS_CAPTION, fg_body())
                            .size(Size::Fixed(w - 12.0), Size::Fixed(LINE_H_SMALL)),
                    ),
            );
        }
    }
    if task.draft {
        let word = tr("forge.tasks.draft");
        let w = text_width_px(&word, FS_SMALL, false).ceil() + 1.0;
        if meta_used + 10.0 + w <= title_w {
            meta = meta.child(
                El::text(word, FS_SMALL, muted()).size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)),
            );
            meta_used += 10.0 + w;
        }
    }
    for label in task.labels.iter().take(3) {
        let shown = fit_text(label, FS_CAPTION, 120.0, false);
        let w = text_width_px(&shown, FS_CAPTION, false).ceil() + 1.0 + 12.0;
        if meta_used + 10.0 + w > title_w {
            break;
        }
        meta_used += 10.0 + w;
        meta = meta.child(
            row()
                .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL))
                .fill(mix(muted(), t().surface, 12.0))
                .border(over(divider(), t().surface), 1.0)
                .radius(RADIUS_MD)
                .center()
                .child(
                    El::text(shown, FS_CAPTION, muted())
                        .size(Size::Fixed(w - 12.0), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    }
    let mut row_el = crate::view::widgets::press::Pressable::new(
        key,
        tr_args(
            "forge.tasks.row_aria",
            &[
                ("kind", Arg::Str(&kind_word)),
                ("title", Arg::Str(&task.title)),
            ],
        ),
    )
    .rest(if hovered {
        ghost_hover_fill()
    } else {
        Color::TRANSPARENT
    })
    .build(
        row()
            .role("listitem")
            .size(Size::Fixed(width), Size::Fixed(ROW_H))
            .padding(Edges::xy(GUTTER, 0.0))
            .gap(GAP)
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Fixed(ID_W), Size::Fixed(CONTROL_COMPACT))
                    .align(Align::Center)
                    .child(id_pill),
            )
            .child(
                col()
                    .size(Size::Fixed(title_w), Size::Fixed(ROW_DETAIL_H))
                    .gap(SPACE_XS)
                    .justify(Justify::Center)
                    .child(
                        El::text(title, FS_BODY, fg_text())
                            .medium()
                            .size(Size::Fixed(title_w), Size::Fixed(LINE_H_BODY)),
                    )
                    .child(meta.size(Size::Fixed(title_w), Size::Fixed(LINE_H_SMALL))),
            ),
        move |s: &mut State| s.open_forge_task(index),
    );
    for col_kind in cols {
        let w = col_kind.width();
        let cell = match col_kind {
            Col::Reviewers => avatar_stack(&task.reviewers, &tr("forge.tasks.no_reviewers"), w),
            Col::Assignees => {
                let people = if task.assignees.is_empty() && !task.assignee.is_empty() {
                    task.assignee.split(", ").map(str::to_owned).collect()
                } else {
                    task.assignees.clone()
                };
                avatar_stack(&people, &tr("forge.tasks.unassigned"), w)
            }
            Col::Checks if task.kind == TaskKind::PullRequest => checks_cell(task, w),
            Col::Merge if task.kind == TaskKind::PullRequest => merge_cell(task, w),
            Col::Status => pill(&state_label(&task.state), None, state_tone(&task.state), w),
            Col::Updated => {
                let label = state.task_updated_label(task);
                El::text(fit_text(&label, FS_CAPTION, w, false), FS_CAPTION, muted())
                    .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL))
            }
            _ => row().size(Size::Fixed(w), Size::Fixed(1.0)),
        };
        row_el = row_el.child(
            row()
                .size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT))
                .align(Align::Center)
                .child(cell),
        );
    }
    row_el
        .child(start_buttons(state, index, task, key_prefix))
        .child(hairline(over(divider(), t().surface), 1.0).absolute(0.0, ROW_H - 1.0))
}
