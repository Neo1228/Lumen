//! What a skill asks for, before it runs.

use super::*;
use crate::view::theme::{
    CONTROL, FS_CAPTION, FS_SMALL, RADIUS_MD, SPACE_LG, SPACE_SM, cyan, edges, fg_text, green,
    muted, reading_line, red, yellow,
};

/// Inner side padding of the kind badge.
pub(super) const KIND_PAD: f32 = SPACE_SM;

/// Width of the kind column: the longest kind name of the current language, so every row's badge
/// and title start at the same place.
pub(super) fn kind_column_width() -> f32 {
    [
        SkillKind::Skill,
        SkillKind::Command,
        SkillKind::Instructions,
    ]
    .into_iter()
    .map(|kind| text_width_px(&kind_label(kind), FS_CAPTION, false) + 2.0 * KIND_PAD)
    .fold(56.0, f32::max)
    .ceil()
}

pub(super) fn kind_label(kind: SkillKind) -> String {
    if kind == SkillKind::Instructions {
        tr("sidebar_home.pins.kind_instructions")
    } else {
        lumen_i18n::tr_source(kind.label())
    }
}

pub(super) fn finding_label(finding: &FileFinding) -> String {
    let what = tr(match finding.kind {
        FindingKind::HiddenText => "sidebar_home.pins.hidden_text",
        FindingKind::RemoteExecution => "sidebar_home.pins.remote_execution",
        FindingKind::CredentialAccess => "sidebar_home.pins.credential_access",
        FindingKind::EncodedBlob => "sidebar_home.pins.encoded_blob",
    });
    format!(
        "{}:{}  {}",
        lumen_core::visible::reveal(&finding.file),
        finding.line,
        what
    )
}

/// Load mode and approximate token cost of an entry.
pub(super) fn cost_label(entry: &SkillEntry) -> String {
    let review = entry.review;
    let load = tr(match review.load {
        LoadMode::Always => "sidebar_home.pins.always",
        LoadMode::OnDemand => "sidebar_home.pins.on_demand",
    });
    let tokens = format_context_tokens(review.tokens);
    let tokens = if review.index_tokens > 0 {
        tr_args(
            "sidebar_home.pins.tokens_listed",
            &[
                ("n", Arg::Str(&tokens)),
                (
                    "listed",
                    Arg::Str(&format_context_tokens(review.index_tokens)),
                ),
            ],
        )
    } else {
        tr_args("sidebar_home.pins.tokens", &[("n", Arg::Str(&tokens))])
    };
    [load, tokens].join(" · ")
}

/// `text` cut into lines of at most `columns` monospace cells; wide characters take two.
pub(super) fn code_lines(text: &str, columns: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let (ch, cells) = match ch {
            '\t' => (' ', 1),
            ch if ch.is_ascii() => (ch, 1),
            ch => (ch, 2),
        };
        if used + cells > columns && !current.is_empty() {
            lines.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += cells;
    }
    lines.push(current);
    lines
}

/// The warnings and unapproved difference of one entry, under its row.
pub(super) fn review_block(
    state: &State,
    width: f32,
    entry: &SkillEntry,
    review: &SkillReview,
) -> (El, f32) {
    const PAD: f32 = SPACE_LG;
    const LINE: f32 = 16.0;
    let inner = width - 2.0 * PAD - 2.0;
    let mut rows: Vec<El> = Vec::new();
    let mut height = 0.0_f32;
    let mut prose = |rows: &mut Vec<El>, text: &str, color: Color| {
        let parts = wrap_to_width(text, FS_SMALL, inner, false);
        let line_h = reading_line(FS_SMALL, parts.len());
        for part in parts {
            rows.push(fixed_label(&part, FS_SMALL, color, line_h));
            height += line_h;
        }
    };
    if review.changed {
        let id = if entry.kind == SkillKind::Instructions {
            "sidebar_home.pins.review_changed_file"
        } else {
            "sidebar_home.pins.review_changed"
        };
        prose(&mut rows, &tr(id), yellow());
    }
    if let Some(error) = &review.error {
        prose(
            &mut rows,
            &tr_args("sidebar_home.pins.unreadable", &[("err", Arg::Str(error))]),
            red(),
        );
    }
    let short = |commit: &str| commit.chars().take(8).collect::<String>();
    if !review.approved_commit.is_empty() && review.approved_commit != review.commit {
        prose(
            &mut rows,
            &tr_args(
                "sidebar_home.pins.review_commit",
                &[
                    ("from", Arg::Str(&short(&review.approved_commit))),
                    ("to", Arg::Str(&short(&review.commit))),
                ],
            ),
            muted(),
        );
    }
    for finding in &review.findings {
        prose(&mut rows, &finding_label(finding), yellow());
    }
    let columns = ((inner / mono_width("0", FS_CAPTION).max(1.0)).floor() as usize).max(8);
    for line in &review.lines {
        let (color, text) = match line.kind {
            ReviewLineKind::File => (fg_text(), line.text.clone()),
            ReviewLineKind::Hunk => (cyan(), line.text.clone()),
            ReviewLineKind::Added => (green(), line.text.clone()),
            ReviewLineKind::Removed => (red(), line.text.clone()),
            ReviewLineKind::Context => (muted(), line.text.clone()),
            ReviewLineKind::Unshown => (
                yellow(),
                tr_args(
                    "sidebar_home.pins.unshown",
                    &[("name", Arg::Str(&line.text))],
                ),
            ),
        };
        for part in code_lines(&text, columns) {
            rows.push(El::mono(part.clone(), FS_CAPTION, color).size(
                Size::Fixed((mono_width(&part, FS_CAPTION) + 1.0).min(inner)),
                Size::Fixed(LINE),
            ));
            height += LINE;
        }
    }
    if review.omitted > 0 {
        let note = tr_args(
            "sidebar_home.pins.omitted",
            &[("n", Arg::Usize(review.omitted))],
        );
        let parts = wrap_to_width(&note, FS_SMALL, inner, false);
        let line_h = reading_line(FS_SMALL, parts.len());
        for part in parts {
            rows.push(fixed_label(&part, FS_SMALL, yellow(), line_h));
            height += line_h;
        }
    }
    // The skill's row closes the review; only approval needs a button here.
    let mut height = height + 2.0 * PAD;
    if review.changed {
        let approve = tr("sidebar_home.pins.approve");
        rows.push(
            row()
                .size(Size::Fixed(inner), Size::Fixed(CONTROL))
                .align(Align::Center)
                .justify(Justify::End)
                .child(
                    pill_button(
                        state,
                        &approve,
                        "skills.review.approve",
                        pill_width(&approve, 72.0),
                        true,
                    )
                    .on_press(|s: &mut State| {
                        s.skills_review_approve();
                    }),
                ),
        );
        height += CONTROL;
    }
    let block = col()
        .key("skills.review")
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().surface)
        .border(t().border_raised, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(PAD, PAD, PAD, PAD))
        .gap(0.0)
        .children(rows);
    (block, height)
}
