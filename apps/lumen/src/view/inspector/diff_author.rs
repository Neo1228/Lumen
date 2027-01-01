//! Line authorship in the diff view: the gutter marker, its tooltip and names, and the header's
//! filter with a legend. Authors differ by shape (a robot, a person, a question mark), never by
//! colour alone.

use crate::icons::{self, AppIcon};
use crate::state::{AuthorFilter, DiffView, LINE_H, LineAuthor};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::theme::ICON_MD;
use crate::view::theme::{FS_CAPTION, ICON_SM, LINE_H_SMALL, SPACE_SM, SPACE_LG, SPACE_XS, dim, edges, muted};
use crate::view::widgets::{segment_group, segment_group_height};
use crate::view::theme::{SPACE_MD};

/// Width of the marker column, when the diff has authorship to show.
pub(super) const MARK_W: f32 = ICON_MD;
const LEGEND_H: f32 = LINE_H_SMALL;
const PAD_X: f32 = SPACE_MD;

fn options(filter: AuthorFilter) -> [(String, &'static str, bool, AuthorFilter); 3] {
    [
        (tr("git.authorship.all"), "all", AuthorFilter::All),
        (tr("git.authorship.agent"), "agent", AuthorFilter::Agent),
        (tr("git.authorship.mine"), "mine", AuthorFilter::Human),
    ]
    .map(|(label, key, value)| (label, key, filter == value, value))
}

fn borrowed<'a>(
    options: &'a [(String, &'static str, bool, AuthorFilter); 3],
) -> [(&'a str, &'a str, bool, AuthorFilter); 3] {
    std::array::from_fn(|i| {
        let (label, key, selected, value) = &options[i];
        (label.as_str(), *key, *selected, *value)
    })
}

/// Height the header gains for the filter and legend; 0 without authorship.
pub(super) fn bar_height(diff: &DiffView, width: f32) -> f32 {
    if diff.authors.is_empty() {
        return 0.0;
    }
    let options = options(diff.author_filter);
    segment_group_height(&borrowed(&options), width - PAD_X * 2.0, true) + LEGEND_H + 6.0
}

fn name(author: LineAuthor) -> String {
    tr(match author {
        LineAuthor::Agent => "git.authorship.agent_tip",
        LineAuthor::Human => "git.authorship.mine_tip",
        LineAuthor::Unknown => "git.authorship.unknown_tip",
    })
}

fn glyph(author: LineAuthor) -> El {
    match author {
        LineAuthor::Agent => El::icon(icons::svg(AppIcon::Bot), ICON_SM, muted()),
        LineAuthor::Human => El::icon(icons::svg(AppIcon::UserRound), ICON_SM, muted()),
        LineAuthor::Unknown => row()
            .size(Size::Fixed(ICON_SM), Size::Fixed(LINE_H_SMALL))
            .center()
            .child(El::mono("?", FS_CAPTION, dim()).size(Size::Auto, Size::Fixed(LINE_H_SMALL))),
    }
}

fn kind_key(author: LineAuthor) -> &'static str {
    match author {
        LineAuthor::Agent => "agent",
        LineAuthor::Human => "mine",
        LineAuthor::Unknown => "unknown",
    }
}

/// The marker column of one changed line (blank for other lines). `key` is the row's key.
pub(super) fn mark(author: Option<LineAuthor>, key: &str, side: &str, height: f32) -> El {
    // The glyph sits on the first line of a wrapped row.
    let cell = col().size(Size::Fixed(MARK_W), Size::Fixed(height));
    let Some(author) = author else {
        return cell;
    };
    cell.key(format!("{key}|author.{}.{side}", kind_key(author)))
        .label(name(author))
        .child(
            row()
                .size(Size::Fixed(MARK_W), Size::Fixed(LINE_H))
                .center()
                .child(glyph(author)),
        )
}

/// The tooltip of a marker.
pub(in crate::view) fn tooltip(key: &str) -> Option<String> {
    let rest = key.split_once("|author.")?.1;
    let author = match rest.split('.').next()? {
        "agent" => LineAuthor::Agent,
        "mine" => LineAuthor::Human,
        "unknown" => LineAuthor::Unknown,
        _ => return None,
    };
    Some(name(author))
}

/// A diff row's accessible name with its author.
pub(super) fn row_label(label: String, author: Option<LineAuthor>) -> String {
    match author {
        Some(author) => format!("{label} · {}", name(author)),
        None => label,
    }
}

/// Why the filtered diff is empty.
pub(super) fn empty_message(filter: AuthorFilter) -> String {
    tr(if filter == AuthorFilter::Human {
        "git.authorship.none_mine"
    } else {
        "git.authorship.none_agent"
    })
}

/// The filter control and, under it, the legend with the number of changed lines per author.
pub(super) fn bar(state: &State, diff: &DiffView, width: f32) -> Option<El> {
    if diff.authors.is_empty() {
        return None;
    }
    let inner = width - PAD_X * 2.0;
    let options = options(diff.author_filter);
    let borrowed = borrowed(&options);
    let (agent, mine, unknown) = diff.author_counts();
    let mut legend = row()
        .size(Size::Fixed(inner), Size::Fixed(LEGEND_H))
        .gap(SPACE_LG)
        .align(Align::Center)
        .clip();
    for (author, id, count) in [
        (LineAuthor::Agent, "git.authorship.agent", agent),
        (LineAuthor::Human, "git.authorship.mine", mine),
        (LineAuthor::Unknown, "git.authorship.unknown", unknown),
    ] {
        let text = format!("{} {count}", tr(id));
        legend = legend.child(
            row()
                .gap(SPACE_XS)
                .align(Align::Center)
                .size(Size::Auto, Size::Fixed(LEGEND_H))
                .child(glyph(author))
                .child(El::text(text, FS_CAPTION, muted()).fit_content()),
        );
    }
    let segment_h = segment_group_height(&borrowed, inner, true);
    Some(
        col()
            .size(Size::Fixed(width), Size::Fixed(bar_height(diff, width)))
            .padding(edges(PAD_X, 0.0, PAD_X, SPACE_SM))
            .child(
                row()
                    .size(Size::Fixed(inner), Size::Fixed(segment_h))
                    .child(segment_group(
                        state,
                        &tr("git.authorship.filter"),
                        &borrowed,
                        inner,
                        "scm.diff.author-filter.",
                        true,
                        State::diff_set_author_filter,
                    )),
            )
            .child(legend),
    )
}
