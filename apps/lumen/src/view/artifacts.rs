//! Artifacts page: files the agent created or changed, grouped by session, with a bounded text
//! preview, copy path/content and open-in-inspector actions.

use crate::state::i18n::Arg;
use crate::state::{Artifact, ArtifactPreview, State};
use crate::view::i18n::{tr, tr_args, tr_count};
use crate::view::pages::{ToolPill, pill_button, pill_toolbar};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_left, fit_text, format_bytes, mono_width};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, LINE_H_SMALL, RADIUS_MD, accent, cyan, dim, fg_text, green, muted,
    red,
};
use crate::view::widgets::{fixed_label, fixed_label_medium, fixed_label_semibold, spacer};

const TOOLBAR_H: f32 = 34.0;
const ITEM_H: f32 = 54.0;
const GAP: f32 = 8.0;
const PREVIEW_LINE_H: f32 = 17.0;
const PREVIEW_LINES: usize = 60;
/// Page width under which the preview stacks below the list.
const STACK_BELOW_W: f32 = 560.0;

fn line(text: impl Into<String>, size: f32, color: Color, h: f32) -> El {
    El::text(text, size, color)
        .fit_content()
        .height(Size::Fixed(h))
}

fn short_workspace(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_owned()
}

pub(super) fn artifacts_body(state: &State, width: f32) -> (El, f32) {
    let entries = state.artifacts();
    let mut blocks: Vec<El> = Vec::new();
    let mut total = 0.0_f32;
    blocks.push(toolbar(state, width, entries.len()));
    total += TOOLBAR_H + GAP;
    if entries.is_empty() {
        let h = 120.0;
        blocks.push(empty_state(width, h));
        total += h + GAP;
    } else {
        // Narrow pages stack the preview under the list so its three actions keep their labels.
        let stacked = width < STACK_BELOW_W;
        let list_w = if stacked {
            width
        } else {
            (width * 0.38).clamp(220.0, 380.0).floor()
        };
        let preview_w = if stacked {
            width
        } else {
            (width - list_w - 12.0).max(180.0).floor()
        };
        let shown = entries.len().min(60);
        let list_h = shown as f32 * (ITEM_H + 4.0);
        let (preview, preview_h) = preview_panel(state, preview_w);
        let column_h = if stacked {
            list_h + 12.0 + preview_h
        } else {
            list_h.max(preview_h).max(120.0)
        };
        let list_h_box = if stacked { list_h } else { column_h };
        let mut list = col()
            .key("artifacts.list")
            .role("list")
            .label(tr("artifacts.title"))
            .size(Size::Fixed(list_w), Size::Fixed(list_h_box))
            .gap(4.0);
        for (index, artifact) in entries.iter().take(shown).enumerate() {
            list = list.child(artifact_item(state, list_w, index, artifact));
        }
        if entries.len() > shown {
            list = list.child(fixed_label(
                &tr_args(
                    "artifacts.more_not_shown",
                    &[("n", Arg::Usize(entries.len() - shown))],
                ),
                FS_TINY,
                dim(),
                16.0,
            ));
        }
        let split = if stacked {
            col()
                .key("artifacts.split")
                .size(Size::Fixed(width), Size::Fixed(column_h))
                .gap(12.0)
                .child(list)
                .child(preview)
        } else {
            row()
                .key("artifacts.split")
                .size(Size::Fixed(width), Size::Fixed(column_h))
                .align(Align::Start)
                .gap(12.0)
                .child(list)
                .child(preview)
        };
        blocks.push(split);
        total += column_h + GAP;
    }
    let body = col()
        .key("artifacts.body")
        .size(Size::Fixed(width), Size::Fixed(total))
        .gap(GAP)
        .children(blocks);
    (body, total)
}

fn toolbar(state: &State, width: f32, count: usize) -> El {
    let filter_label = match state.artifacts_filter_session() {
        None => tr("artifacts.all_sessions"),
        Some(id) => state
            .artifact_sessions()
            .into_iter()
            .find(|(sid, _)| sid == id)
            .map_or_else(
                || tr("artifacts.session"),
                |(_, title)| short_workspace(&title),
            ),
    };
    let pills = vec![
        ToolPill::new(
            tr_args(
                "artifacts.filter_session",
                &[("name", Arg::Str(&filter_label))],
            ),
            "artifacts.filter",
            200.0,
            state.artifacts_filter_session().is_some(),
            |s: &mut State| s.artifacts_cycle_session(),
        ),
        ToolPill::new(
            tr("artifacts.refresh"),
            "artifacts.refresh",
            72.0,
            false,
            |s: &mut State| {
                s.artifacts_refresh();
            },
        ),
    ];
    pill_toolbar(
        state,
        "artifacts.toolbar",
        width,
        TOOLBAR_H,
        pills,
        Some((
            tr_count("artifacts.file_count", count),
            FS_SMALL,
            muted(),
            17.0,
        )),
    )
}

fn empty_state(width: f32, height: f32) -> El {
    col()
        .key("artifacts.empty")
        .size(Size::Fixed(width), Size::Fixed(height))
        .center()
        .gap(6.0)
        .child(fixed_label_semibold(
            &tr("artifacts.empty_title"),
            FS_BODY,
            fg_text(),
            20.0,
        ))
        .child(fixed_label(
            &tr("artifacts.empty_hint"),
            FS_SMALL,
            muted(),
            18.0,
        ))
}

fn artifact_item(state: &State, width: f32, index: usize, artifact: &Artifact) -> El {
    let selected = index == state.artifacts_selected();
    // Row chrome: 1px border, 10px padding, the 8px dot and its 8px gap on each side of the text.
    let text_budget = (width - 2.0 - 20.0 - 8.0 - 8.0).max(40.0);
    let path =
        crate::view::inspector::fit_path::fit_middle(&artifact.path, FS_BODY, text_budget, false);
    let session = short_workspace(&artifact.session_title);
    let meta = fit_text(
        &format!(
            "{} · {} · {}",
            artifact.action,
            fit_text(&session, FS_TINY, width * 0.4, false),
            artifact.tool
        ),
        FS_TINY,
        text_budget,
        false,
    );
    row()
        .key(format!("artifacts.item.{index}"))
        .button(
            format!("artifacts.item.{index}"),
            format!("{} ({})", artifact.path, artifact.action),
        )
        .size(Size::Fixed(width), Size::Fixed(ITEM_H))
        .fill(if selected {
            t().accent
        } else {
            t().panel_surface
        })
        .border(t().panel_border, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(10.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .on_press(move |s: &mut State| s.artifacts_select(index))
        .child(
            row()
                .size(Size::Fixed(8.0), Size::Fixed(8.0))
                .fill(if artifact.action == "Created" {
                    green()
                } else {
                    accent()
                })
                .radius(4.0),
        )
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(38.0))
                .justify(Justify::Center)
                .gap(2.0)
                .child(fixed_label_medium(&path, FS_BODY, fg_text(), 18.0))
                .child(fixed_label(&meta, FS_TINY, muted(), LINE_H_SMALL)),
        )
}

fn preview_panel(state: &State, width: f32) -> (El, f32) {
    let selected = state.artifacts().get(state.artifacts_selected()).cloned();
    let preview = state.artifacts_preview().cloned();
    let header_h = 38.0;
    let action_h = 34.0;
    let mut rows: Vec<El> = Vec::new();
    let mut total = 20.0_f32;
    let (title, subtitle) = match &selected {
        Some(artifact) => (
            artifact.path.clone(),
            format!(
                "{} · {} · {}",
                artifact.action, artifact.session_title, artifact.tool
            ),
        ),
        None => (tr("artifacts.no_selected"), String::new()),
    };
    rows.push(
        row()
            .key("artifacts.preview.header")
            .size(Size::Fixed(width), Size::Fixed(header_h))
            .align(Align::Center)
            .gap(8.0)
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(36.0))
                    .justify(Justify::Center)
                    .gap(1.0)
                    .child(fixed_label_medium(
                        &fit_text(&title, FS_BODY, width - 20.0, false),
                        FS_BODY,
                        fg_text(),
                        18.0,
                    ))
                    .child(fixed_label(
                        &fit_text(&subtitle, FS_TINY, width - 20.0, false),
                        FS_TINY,
                        muted(),
                        LINE_H_SMALL,
                    )),
            ),
    );
    total += header_h + 6.0;
    let body_content = preview_body(preview.as_ref(), width - 20.0);
    rows.push(
        row()
            .key("artifacts.preview.actions")
            .size(Size::Fixed(width), Size::Fixed(action_h))
            .align(Align::Center)
            .gap(6.0)
            .child(
                pill_button(
                    state,
                    &tr("artifacts.copy_path"),
                    "artifacts.copy.path",
                    84.0,
                    false,
                )
                .on_press(|s: &mut State| {
                    s.artifacts_copy_path();
                }),
            )
            .child(
                pill_button(
                    state,
                    &tr("artifacts.copy_content"),
                    "artifacts.copy.content",
                    104.0,
                    false,
                )
                .on_press(|s: &mut State| {
                    s.artifacts_copy_content();
                }),
            )
            .child(spacer())
            .child(
                pill_button(
                    state,
                    &tr("artifacts.reveal"),
                    "artifacts.reveal",
                    68.0,
                    false,
                )
                .on_press(|s: &mut State| {
                    s.artifacts_reveal();
                }),
            ),
    );
    total += action_h + 6.0;
    total += body_content.1 + 20.0;
    rows.push(body_content.0);
    let panel = col()
        .key("artifacts.preview")
        .size(Size::Fixed(width), Size::Fixed(total))
        .fill(t().panel_surface)
        .border(t().panel_border, 1.0)
        .radius(10.0)
        .padding(Edges::xy(10.0, 10.0))
        .gap(6.0)
        .children(rows);
    (panel, total)
}

fn preview_body(preview: Option<&ArtifactPreview>, width: f32) -> (El, f32) {
    let Some(preview) = preview else {
        return (
            col()
                .key("artifacts.preview.body")
                .size(Size::Fixed(width), Size::Fixed(60.0))
                .center()
                .child(fixed_label(
                    &tr("artifacts.select_hint"),
                    FS_SMALL,
                    muted(),
                    18.0,
                )),
            60.0,
        );
    };
    if let Some(error) = &preview.error {
        let mut body = col()
            .key("artifacts.preview.body")
            .size(Size::Fixed(width), Size::Fixed(60.0))
            .gap(4.0)
            .padding(Edges::xy(4.0, 4.0))
            .child(line(
                fit_text(error, FS_SMALL, width - 8.0, false),
                FS_SMALL,
                red(),
                18.0,
            ))
            .child(line(
                format!("{} · {}", preview.path, format_bytes(preview.bytes)),
                FS_TINY,
                dim(),
                16.0,
            ));
        body = body.child(line(tr("artifacts.reveal_hint"), FS_TINY, dim(), 16.0));
        return (body, 68.0);
    }
    if preview.binary {
        return (
            col()
                .key("artifacts.preview.body")
                .size(Size::Fixed(width), Size::Fixed(60.0))
                .center()
                .gap(4.0)
                .child(fixed_label_semibold(
                    &tr("artifacts.binary"),
                    FS_BODY,
                    fg_text(),
                    20.0,
                ))
                .child(fixed_label(
                    &tr_args(
                        "artifacts.binary_unavailable",
                        &[("size", Arg::Str(&format_bytes(preview.bytes)))],
                    ),
                    FS_SMALL,
                    muted(),
                    18.0,
                )),
            60.0,
        );
    }
    let lines: Vec<&str> = preview.text.split('\n').take(PREVIEW_LINES).collect();
    let shown = lines.len().max(1);
    let body_h = shown as f32 * PREVIEW_LINE_H + 8.0;
    let mut body = col()
        .key("artifacts.preview.body")
        .size(Size::Fixed(width), Size::Fixed(body_h))
        .gap(0.0)
        .padding(Edges::xy(4.0, 4.0));
    for source in &lines {
        let text = fit_mono_left(source.trim_end_matches('\r'), FS_SMALL, width - 12.0);
        // `fit_content` estimates a mono cell at 0.58 em; measure the run instead.
        let text_w = (mono_width(&text, FS_SMALL).ceil() + 1.0).min(width - 8.0);
        body = body.child(
            El::mono(text, FS_SMALL, fg_text())
                .size(Size::Fixed(text_w), Size::Fixed(PREVIEW_LINE_H)),
        );
    }
    let truncated_note = if preview.truncated || preview.lines > PREVIEW_LINES {
        tr_args(
            "artifacts.preview_partial",
            &[
                ("size", Arg::Str(&format_bytes(preview.bytes))),
                ("lines", Arg::Usize(preview.lines)),
            ],
        )
    } else {
        tr_args(
            "artifacts.preview_meta",
            &[
                ("size", Arg::Str(&format_bytes(preview.bytes))),
                ("lines", Arg::Usize(preview.lines)),
            ],
        )
    };
    let mut col_out = col()
        .key("artifacts.preview.wrap")
        .size(Size::Fixed(width), Size::Fixed(body_h + 18.0))
        .gap(4.0)
        .child(body)
        .child(fixed_label(
            &fit_text(&truncated_note, FS_TINY, width - 8.0, false),
            FS_TINY,
            if preview.truncated { cyan() } else { dim() },
            16.0,
        ));
    if preview.truncated {
        col_out = col_out.child(fixed_label(
            &tr("artifacts.preview_bounded"),
            FS_TINY,
            dim(),
            16.0,
        ));
        return (col_out, body_h + 36.0);
    }
    (col_out, body_h + 18.0)
}
