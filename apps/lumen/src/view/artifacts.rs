//! Artifacts page: files the agent created or changed, grouped by session, with a bounded text
//! preview, copy path/content and open-in-inspector actions.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{Artifact, ArtifactActionFilter, ArtifactPreview, SettingsPane, State};
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args, tr_count};
use crate::view::pages::pill_button;
use crate::view::prelude::*;
use crate::view::text::{fit_mono_left, fit_text, format_bytes, mono_width, text_width_px};
use crate::view::theme::{ALPHA_HOVER, ICON_HERO, ICON_SM};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, LINE_H_SMALL, RADIUS_MD, accent, cyan, dim, fg_text, green, muted,
    red,
};
use crate::view::theme::{ICON_MD, RADIUS_LG, RADIUS_XS};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::press::Pressable;
use crate::view::widgets::{
    self, fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered, spacer,
};

const TOOLBAR_H: f32 = 34.0;
const ITEM_H: f32 = 54.0;
const GAP: f32 = 8.0;
const PREVIEW_LINE_H: f32 = 17.0;
const ITEM_LIMIT: usize = 60;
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
    if !state.pane_prefs().share_signed_in {
        let body = col()
            .key("artifacts.signed_out")
            .size(Size::Fixed(width), Size::Fixed(360.0))
            .justify(Justify::Center)
            .align(Align::Center)
            .gap(10.0)
            .child(El::icon(icons::svg(AppIcon::Files), ICON_HERO, muted()))
            .child(fixed_label_semibold(
                &tr("settings_a.account_signin.share_title"),
                FS_BODY,
                fg_text(),
                20.0,
            ))
            .child(fixed_label(
                &tr("settings_a.artifacts.signed_out_desc"),
                FS_SMALL,
                muted(),
                18.0,
            ))
            .child(fixed_label(
                &tr("settings_a.artifacts.signed_out_note"),
                FS_SMALL,
                dim(),
                18.0,
            ))
            .child(
                Pressable::new(
                    "artifacts.signed_out.open_account",
                    tr("settings_a.account_signin.open_account"),
                )
                .build(
                    row()
                        .size(Size::Fixed(200.0), Size::Fixed(32.0))
                        .radius(RADIUS_MD)
                        .border(t().border, 1.0)
                        .center()
                        .child(fixed_label_medium(
                            &tr("settings_a.account_signin.open_account"),
                            FS_SMALL,
                            fg_text(),
                            17.0,
                        )),
                    |s: &mut State| s.show_settings_pane(SettingsPane::Accounts),
                )
                .hover_wash(state),
            );
        return (body, 360.0);
    }
    let entries = state.artifacts();
    let mut blocks: Vec<El> = Vec::new();
    let mut total = 0.0_f32;
    blocks.push(search_row(state, width));
    total += TOOLBAR_H + GAP;
    blocks.push(toolbar(state, width, entries.len()));
    total += TOOLBAR_H + GAP;
    let checked = state.artifacts_checked_count();
    if checked > 0 {
        blocks.push(selection_bar(state, width, checked));
        total += 32.0 + GAP;
    }
    if entries.is_empty() {
        let h = 120.0;
        blocks.push(
            widgets::empty_state(
                &tr("artifacts.empty_title"),
                &tr("artifacts.empty_hint"),
                None,
                width,
                h,
            )
            .key("artifacts.empty"),
        );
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
        let shown = entries.len().min(ITEM_LIMIT);
        let header_h = 26.0;
        let list_h = header_h + shown as f32 * (ITEM_H + 4.0);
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
        list = list.child(table_header(list_w));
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

fn search_row(state: &State, width: f32) -> El {
    let placeholder = tr("artifacts.search_placeholder");
    let field = state.artifacts_query_field().clone();
    let body = single_line_body(
        state,
        "artifacts.field.search",
        &field,
        true,
        &placeholder,
        (width - 110.0).max(60.0),
        FieldLook {
            font: FS_BODY,
            color: if field.is_empty() { dim() } else { fg_text() },
            placeholder_color: dim(),
            height: 18.0,
        },
        None,
    );
    let mut row_el = row()
        .key("artifacts.search")
        .size(Size::Fixed(width), Size::Fixed(TOOLBAR_H))
        .fill(t().input)
        .border(t().ring, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(10.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
        .child(
            Pressable::new("artifacts.field.search", placeholder.clone()).build(
                row()
                    .role("text")
                    .size(Size::Grow(1.0), Size::Fixed(18.0))
                    .child(body),
                |_s: &mut State| {},
            ),
        );
    if !field.is_empty() {
        row_el = row_el.child(
            pill_button(
                state,
                &tr("artifacts.search_clear"),
                "artifacts.search.clear",
                52.0,
                false,
            )
            .on_press(|s: &mut State| s.artifacts_clear_query()),
        );
    }
    row_el
}

fn action_chip(state: &State, label: &str, key: &str, active: bool, width: f32) -> El {
    let hovered = is_hovered(state, key);
    Pressable::new(key, label.to_owned())
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(26.0))
        .fill(if active {
            t().accent
        } else if hovered {
            crate::theme_tokens::fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .border(
            if active {
                Color::TRANSPARENT
            } else {
                t().panel_border
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .center()
        .child(fixed_label_medium(
            &fit_text(label, FS_SMALL, width - 12.0, false),
            FS_SMALL,
            if active { fg_text() } else { muted() },
            17.0,
        ))
}

fn action_label(filter: ArtifactActionFilter) -> String {
    match filter {
        ArtifactActionFilter::All => tr("artifacts.action.all"),
        ArtifactActionFilter::Created => tr("artifacts.action.created"),
        ArtifactActionFilter::Edited => tr("artifacts.action.edited"),
        ArtifactActionFilter::Written => tr("artifacts.action.written"),
    }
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
    let active_action = state.artifacts_action_filter();
    let mut row_el = row()
        .key("artifacts.toolbar")
        .size(Size::Fixed(width), Size::Fixed(TOOLBAR_H))
        .align(Align::Center)
        .gap(6.0);
    for filter in ArtifactActionFilter::ALL {
        let label = action_label(filter);
        let chip_w = (text_width_px(&label, FS_SMALL, false) + 24.0).max(46.0);
        row_el = row_el.child(
            action_chip(
                state,
                &label,
                &format!("artifacts.action.{}", filter.key()),
                filter == active_action,
                chip_w,
            )
            .on_press(move |s: &mut State| s.artifacts_set_action_filter(filter)),
        );
    }
    row_el = row_el.child(spacer());
    let count_label = tr_count("artifacts.file_count", count);
    row_el = row_el.child(fixed_label(
        &fit_text(&count_label, FS_SMALL, 90.0, false),
        FS_SMALL,
        muted(),
        17.0,
    ));
    let session_label = tr_args(
        "artifacts.filter_session",
        &[("name", Arg::Str(&filter_label))],
    );
    let session_w = 150.0_f32;
    row_el = row_el.child(
        pill_button(
            state,
            &session_label,
            "artifacts.filter",
            session_w,
            state.artifacts_filter_session().is_some(),
        )
        .on_press(|s: &mut State| s.artifacts_cycle_session()),
    );
    row_el = row_el.child(
        pill_button(
            state,
            &tr("artifacts.refresh"),
            "artifacts.refresh",
            68.0,
            false,
        )
        .on_press(|s: &mut State| {
            s.artifacts_refresh();
        }),
    );
    row_el
}

fn selection_bar(state: &State, width: f32, count: usize) -> El {
    let label = tr_args("artifacts.selection_count", &[("n", Arg::Usize(count))]);
    row()
        .key("artifacts.selection")
        .role("status")
        .label(label.clone())
        .access(lumen_framework::AccessInfo::default().with_live(lumen_framework::Live::Polite))
        .size(Size::Fixed(width), Size::Fixed(32.0))
        .fill(t().panel_surface)
        .border(t().panel_border, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(10.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(fixed_label_medium(&label, FS_SMALL, fg_text(), 17.0))
        .child(spacer())
        .child(
            pill_button(
                state,
                &tr("fixup.artifacts.selection.copy"),
                "fixup.artifacts.selection.copy",
                86.0,
                false,
            )
            .on_press(|s: &mut State| {
                s.artifacts_copy_checked_paths();
            }),
        )
        .child(
            pill_button(
                state,
                &tr("artifacts.selection_all"),
                "artifacts.selection.all",
                62.0,
                false,
            )
            .on_press(|s: &mut State| s.artifacts_select_all_checked()),
        )
        .child(
            pill_button(
                state,
                &tr("artifacts.selection_clear"),
                "artifacts.selection.clear",
                54.0,
                false,
            )
            .on_press(|s: &mut State| s.artifacts_clear_checked()),
        )
}

fn artifact_columns(width: f32) -> (f32, f32, f32) {
    let action_w = 72.0;
    let session_w = ((width - 16.0 - action_w) * 0.42).floor().max(60.0);
    let name_w = (width - action_w - session_w - 16.0 - 18.0 - 8.0 - 32.0).max(40.0);
    (name_w, session_w, action_w)
}

fn table_header(width: f32) -> El {
    let (name_w, session_w, action_w) = artifact_columns(width);
    row()
        .key("artifacts.table.header")
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .padding(Edges::xy(8.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(row().size(Size::Fixed(18.0), Size::Fixed(16.0)))
        .child(row().size(Size::Fixed(8.0), Size::Fixed(16.0)))
        .child(
            fixed_label(
                &fit_text(&tr("artifacts.column.name"), FS_TINY, name_w, false),
                FS_TINY,
                muted(),
                16.0,
            )
            .size(Size::Fixed(name_w), Size::Fixed(16.0)),
        )
        .child(
            fixed_label(
                &fit_text(&tr("artifacts.column.session"), FS_TINY, session_w, false),
                FS_TINY,
                muted(),
                16.0,
            )
            .size(Size::Fixed(session_w), Size::Fixed(16.0)),
        )
        .child(
            fixed_label(&tr("artifacts.column.action"), FS_TINY, muted(), 16.0)
                .size(Size::Fixed(action_w), Size::Fixed(16.0)),
        )
}

fn artifact_item(state: &State, width: f32, index: usize, artifact: &Artifact) -> El {
    let selected = index == state.artifacts_selected();
    // Row chrome: border, checkbox, dot, text columns.
    let (name_w, session_w, action_w) = artifact_columns(width);
    let path = crate::view::inspector::fit_path::fit_middle(&artifact.path, FS_BODY, name_w, false);
    let session = short_workspace(&artifact.session_title);
    let action = match artifact.action {
        "Created" => tr("artifacts.action.created"), // i18n-ignore
        "Edited" => tr("artifacts.action.edited"),   // i18n-ignore
        "Written" => tr("artifacts.action.written"), // i18n-ignore
        other => other.to_owned(),
    };
    let checked = state.artifacts_is_checked(&artifact.path);
    let check_path = artifact.path.clone();
    Pressable::new(
        format!("artifacts.item.{index}"),
        format!("{} ({})", artifact.path, artifact.action),
    )
    .frame(row().key(format!("artifacts.item.{index}")))
    .size(Size::Fixed(width), Size::Fixed(ITEM_H))
    .fill(if selected {
        t().accent
    } else {
        t().panel_surface
    })
    .border(t().panel_border, 1.0)
    .radius(RADIUS_MD)
    .padding(Edges::xy(8.0, 0.0))
    .align(Align::Center)
    .gap(8.0)
    .on_press(move |s: &mut State| s.artifacts_select(index))
    .child(
        Pressable::new(
            format!("artifacts.check.{index}"),
            tr_args(
                "artifacts.check_aria",
                &[("path", Arg::Str(&artifact.path))],
            ),
        )
        .rest(if checked {
            t().primary
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(18.0), Size::Fixed(18.0))
                .border(
                    if checked {
                        Color::TRANSPARENT
                    } else {
                        t().input
                    },
                    1.0,
                )
                .radius(RADIUS_XS)
                .center()
                .then_if(checked, |el| {
                    el.child(El::icon(
                        icons::svg(AppIcon::Check),
                        ICON_SM,
                        t().primary_foreground,
                    ))
                }),
            move |s: &mut State| s.artifacts_toggle_checked(&check_path),
        ),
    )
    .child(
        row()
            .size(Size::Fixed(8.0), Size::Fixed(8.0))
            .fill(if artifact.action == "Created" {
                green()
            } else {
                accent()
            })
            .radius(RADIUS_XS),
    )
    .child(
        col()
            .size(Size::Fixed(name_w), Size::Fixed(38.0))
            .justify(Justify::Center)
            .gap(2.0)
            .child(fixed_label_medium(&path, FS_BODY, fg_text(), 18.0))
            .child(fixed_label(
                &fit_text(&artifact.tool, FS_TINY, name_w, false),
                FS_TINY,
                muted(),
                LINE_H_SMALL,
            )),
    )
    .child(
        row()
            .size(Size::Fixed(session_w), Size::Fixed(24.0))
            .align(Align::Center)
            .child(fixed_label(
                &fit_text(&session, FS_SMALL, session_w - 8.0, false),
                FS_SMALL,
                muted(),
                17.0,
            )),
    )
    .child(
        row()
            .size(Size::Fixed(action_w), Size::Fixed(24.0))
            .align(Align::Center)
            .child(fixed_label(
                &fit_text(&action, FS_SMALL, action_w, false),
                FS_SMALL,
                if artifact.action == "Created" {
                    green()
                } else {
                    accent()
                },
                17.0,
            )),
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
            .child(
                pill_button(
                    state,
                    &tr("artifacts.share"),
                    "artifacts.share",
                    56.0,
                    false,
                )
                .on_press(|s: &mut State| {
                    s.share_active_artifact();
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
        .radius(RADIUS_LG)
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
            "a11y_i18n.plural.artifacts.preview_partial",
            &[
                ("size", Arg::Str(&format_bytes(preview.bytes))),
                ("lines", Arg::Usize(preview.lines)),
            ],
        )
    } else {
        tr_args(
            "a11y_i18n.plural.artifacts.preview_meta",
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
