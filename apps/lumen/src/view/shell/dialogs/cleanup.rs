//! The workspace cleanup dialog.

use super::*;
use crate::theme_tokens::{SPACE_3XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_TINT, CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_SMALL, FS_TITLE,
    ICON_MD, ICON_SM, LINE_H_BODY, LINE_H_SMALL, RADIUS_LG, RADIUS_MD, RADIUS_XS, ROW_DETAIL_H,
    TEXT_PAIR_H, cyan, edges, field_edge, green, red, wash, yellow,
};
use crate::view::widgets::inline_empty;
use crate::view::widgets::line_label;

// ---- cleanup ---------------------------------------------------------------------------------

pub(super) const CLEANUP_ROW_H: f32 = 52.0;

/// `Review workspaces`: 720px tall, header padded 16px by 12px.
pub(super) const CLEANUP_PANEL_H: f32 = 720.0;

pub(super) const CLEANUP_HEADER_H: f32 = crate::view::widgets::frame::HEADER_H;

/// A row of 28px pills, 16px sides and 8px below, and the 28px search row under it.
pub(super) const CLEANUP_PILLS_H: f32 = ROW_DETAIL_H;

pub(super) const CLEANUP_SEARCH_H: f32 = CONTROL_LARGE;

pub(super) const CLEANUP_FIELD_H: f32 = CONTROL;

pub(super) const CLEANUP_FOOTER_H: f32 = 56.0;

pub(super) fn tone_color(tone: EvidenceTone) -> Color {
    match tone {
        EvidenceTone::Good => green(),
        EvidenceTone::Warn => yellow(),
        EvidenceTone::Neutral => muted(),
    }
}

pub(super) fn cleanup_row(
    state: &State,
    index: usize,
    row_view: &CleanupRowView,
    inner: f32,
    pick: bool,
) -> El {
    let key = format!("cleanup.row.{index}");
    let hovered = is_hovered(state, &key);
    let name = fit_text(&row_view.name, FS_BODY, inner * 0.35, true);
    let detail = if row_view.project.is_empty() {
        row_view.branch.clone()
    } else if row_view.branch.is_empty() {
        row_view.project.clone()
    } else {
        format!("{} · {}", row_view.project, row_view.branch)
    };
    let branch = fit_text(&detail, FS_SMALL, inner * 0.4, false);
    let mut tags = row()
        .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
        .gap(0.0);
    let mut used = 0.0;
    let budget = inner - 16.0 - 16.0 - 12.0;
    for (i, tag) in row_view.tags.iter().enumerate() {
        let text = if i == 0 {
            tag.text.clone()
        } else {
            format!(" · {}", tag.text)
        };
        let w = (text_width_px(&text, FS_SMALL, false) + 1.0).ceil();
        if used + w > budget {
            break;
        }
        used += w;
        tags = tags.child(line_label(&text, FS_SMALL, tone_color(tag.tone)));
    }
    let checked = row_view.selected;
    let path = row_view.path.clone();
    let mut line = row()
        .key(key)
        .role(if pick { "button" } else { "listitem" })
        .control()
        .label(format!("{}, {}", row_view.name, row_view.branch))
        .focusable(pick)
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_LG)
        .align(Align::Center)
        .fill(if row_view.cursor {
            fg_u8(ALPHA_TINT)
        } else if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        });
    if pick {
        line = line
            .checked(checked)
            .child(checkbox(checked, row_view.blocked.is_some()));
    }
    line = line.child(
        col()
            .size(Size::Grow(1.0), Size::Fixed(TEXT_PAIR_H))
            .gap(0.0)
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .child(fixed_label_semibold(
                        &name,
                        FS_BODY,
                        fg_text(),
                        LINE_H_SMALL,
                    ))
                    .child(fixed_label(&branch, FS_SMALL, muted(), LINE_H_SMALL))
                    .then_if(row_view.blocked.is_some(), |r| {
                        r.child(line_label(
                            row_view.blocked.as_deref().unwrap_or(""),
                            FS_SMALL,
                            red(),
                        ))
                    })
                    .child(spacer())
                    .child(fixed_label(&row_view.age, FS_SMALL, muted(), LINE_H_SMALL)),
            )
            .child(tags),
    );
    line = crate::view::widgets::press::gate(line, pick, move |s: &mut State| {
        s.cleanup_toggle_path(&path)
    });
    line
}

pub(super) fn cleanup_dialog(state: &State, view: &CleanupView, width: f32, height: f32) -> El {
    if view.phase == CleanupPhase::Pick {
        let (body, panel_w, panel_h) = cleanup_review_panel(state, view, width, height);
        return dialog_frame(
            "cleanup.scrim",
            &tr("cleanup.title"),
            body,
            panel_w,
            panel_h,
            width,
            height,
        );
    }
    let panel_w = crate::view::widgets::frame::DialogWidth::Detail.fit(width);
    let inner = panel_w - 2.0 * DIALOG_PAD - 2.0;
    let mut blocks: Vec<(El, f32)> = Vec::new();
    match view.phase {
        CleanupPhase::Pick | CleanupPhase::Confirm => {
            cleanup_confirm(state, view, inner, &mut blocks);
        }
        CleanupPhase::Removing => {
            blocks.push(title_block(
                &tr("cleanup.removing_title"),
                &tr("cleanup.removing_desc"),
                inner,
            ));
            blocks.push((
                row()
                    .size(Size::Grow(1.0), Size::Fixed(ROW_DETAIL_H))
                    .align(Align::Center)
                    .gap(SPACE_MD)
                    .child(crate::view::widgets::loading_spinner(ICON_MD, cyan()))
                    .child(line_label(
                        &fit_text(&view.progress, FS_BODY, inner - 24.0, false),
                        FS_BODY,
                        fg_body(),
                    )),
                40.0,
            ));
        }
        CleanupPhase::Done => cleanup_done(state, view, inner, &mut blocks),
    }
    let (body, panel_h) = stack(panel("cleanup.panel"), blocks);
    let Fitted {
        panel: body,
        panel_h,
        ..
    } = fit_panel(state, "cleanup", body, panel_w, panel_h, height, (1, 1));
    dialog_frame(
        "cleanup.scrim",
        &tr("cleanup.title"),
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}

/// The "Review workspaces" dialog (picking phase): a header with the select-all box, preset
/// pills with counts, a search field with a sort toggle, the rows and a footer with the
/// destructive action.
pub(super) fn cleanup_review_panel(
    state: &State,
    view: &CleanupView,
    width: f32,
    height: f32,
) -> (El, f32, f32) {
    let panel_w = crate::view::widgets::frame::DialogWidth::Detail.fit(width);
    let panel_h = CLEANUP_PANEL_H
        .min(height - 64.0)
        .max(360.0)
        .min(height - 2.0 * DIALOG_MARGIN);
    let inner = panel_w - 2.0;
    let meta = if view.scanning {
        tr("cleanup.scanning_short")
    } else if let Some(secs) = view.scanned_secs_ago {
        tr_args("cleanup.scanned_ago", &[("n", Arg::Usize(secs as usize))])
    } else {
        String::new()
    };
    let shown = tr_args("cleanup.n_shown", &[("n", Arg::Usize(view.total))]);
    let all_key = "cleanup.all";
    let header = row()
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_HEADER_H))
        .padding(crate::view::widgets::frame::header_pad())
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            El::text(tr("cleanup.title"), FS_TITLE, fg_text())
                .semibold()
                .key("frame.title")
                .size(
                    Size::Fixed(text_width_px(&tr("cleanup.title"), FS_TITLE, true) + 2.0),
                    Size::Fixed(24.0),
                ),
        )
        .child(line_label(
            &fit_text(&meta, FS_SMALL, 220.0, false),
            FS_SMALL,
            dim(),
        ))
        .child(spacer())
        .child(fixed_label(&shown, FS_SMALL, muted(), LINE_H_SMALL))
        .child(cleanup_refresh_button(state, view.scanning))
        .child(crate::view::widgets::controls::dialog_close(
            state,
            "cleanup.close.x",
            &tr("cleanup.close"),
            |s: &mut State| s.close_nav_overlay(),
        ));
    let mut pills = row()
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_PILLS_H))
        .padding(Edges::xy(SPACE_3XL, SPACE_MD))
        .gap(SPACE_SM)
        .align(Align::Center);
    for (index, filter) in CleanupFilter::ALL.into_iter().enumerate() {
        pills = pills.child(cleanup_pill(
            state,
            filter,
            view.counts[index],
            view.filter == filter,
        ));
    }
    let query_empty = view.query.is_empty();
    let query_text = if query_empty {
        tr("cleanup.search")
    } else {
        view.query.clone()
    };
    let sort_label = if view.newest_first {
        tr("cleanup.newest_first")
    } else {
        tr("cleanup.oldest_first")
    };
    let sort_w = (text_width_px(&sort_label, FS_SMALL, false) + 44.0).ceil();
    let search_border = field_edge(view.searching);
    let mut search =
        crate::view::widgets::press::Pressable::new("cleanup.search", tr("cleanup.search")).build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CLEANUP_FIELD_H))
                .radius(RADIUS_MD)
                .border(over(search_border, t().surface_raised), 1.0)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(line_label(
                    &fit_text(&query_text, FS_SMALL, inner - sort_w - 80.0, false),
                    FS_SMALL,
                    if query_empty { dim() } else { fg_text() },
                )),
            |s: &mut State| s.cleanup_focus_search(true),
        );
    if view.searching {
        search = search.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(14.0))
                .fill(fg_text())
                .radius(RADIUS_XS),
        );
    }
    let sort_hover = is_hovered(state, "cleanup.sort");
    let sort = crate::view::widgets::press::Pressable::new("cleanup.sort", sort_label.clone())
        .rest(if sort_hover {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(sort_w), Size::Fixed(CLEANUP_FIELD_H))
                .radius(RADIUS_MD)
                .border(over(t().border_strong, t().surface_raised), 1.0)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(fixed_label(&sort_label, FS_SMALL, fg_body(), LINE_H_SMALL))
                .child(spacer())
                .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_SM, muted())),
            |s: &mut State| s.cleanup_toggle_sort(),
        );
    let search_row = row()
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_SEARCH_H))
        .padding(edges(SPACE_3XL, 0.0, SPACE_3XL, SPACE_MD))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(search)
        .child(sort);
    // Header, rule, pills, search field and footer are fixed; the rows take the rest.
    let list_h = (panel_h
        - 2.0
        - CLEANUP_HEADER_H
        - 1.0
        - CLEANUP_PILLS_H
        - CLEANUP_SEARCH_H
        - CONTROL_COMPACT
        - CLEANUP_FOOTER_H)
        .max(32.0);
    let select_all = select_all_row(view, all_key);
    let mut list = col()
        .key("cleanup.list")
        .role("list")
        .label(tr("cleanup.removable_list"))
        .size(Size::Fixed(inner), Size::Fixed(list_h))
        .padding(Edges::xy(SPACE_XL, SPACE_XS))
        .gap(0.0);
    if view.rows.is_empty() {
        let message = if view.scanning {
            tr("cleanup.looking")
        } else {
            tr("cleanup.none")
        };
        list = list.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(120.0))
                .center()
                .child(inline_empty(&message, "", inner)),
        );
    }
    for (index, row_view) in view.rows.iter().enumerate() {
        list = list.child(cleanup_row(
            state,
            view.offset + index,
            row_view,
            inner - 2.0 * SPACE_XL,
            true,
        ));
    }
    let summary = if view.selected == 0 {
        String::new()
    } else {
        tr_args(
            "cleanup.selected_summary",
            &[("selected", Arg::Usize(view.selected))],
        )
    };
    let remove_label = if view.selected == 0 {
        tr("cleanup.remove")
    } else {
        tr_args("cleanup.remove_n", &[("n", Arg::Usize(view.selected))])
    };
    let footer_row = row()
        .key("frame.footer")
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_FOOTER_H))
        .padding(Edges::xy(SPACE_3XL, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(line_label(
            &fit_text(&summary, FS_SMALL, inner - 300.0, false),
            FS_SMALL,
            muted(),
        ))
        .child(spacer())
        .child(footer_button(
            state,
            "cleanup.close",
            &tr("cleanup.close"),
            ButtonVariant::Outline,
            true,
            |s: &mut State| s.close_nav_overlay(),
        ))
        .child(footer_button(
            state,
            "cleanup.review",
            &remove_label,
            ButtonVariant::Danger,
            view.selected > 0,
            |s: &mut State| s.cleanup_review(),
        ));
    let (list, _, _) = scroll_body(state, "cleanup", list, inner, list_h);
    let body = dialog_surface("cleanup.panel")
        .padding(Edges::all(0.0))
        .gap(0.0)
        .child(header)
        .child(hairline(
            wash(t().border, (f32::from(t().border.a) * 0.6).round() as u8),
            1.0,
        ))
        .child(pills)
        .child(search_row)
        .child(select_all)
        .child(list)
        .child(footer_row);
    (body, panel_w, panel_h)
}

/// Heads the rows' checkboxes, and says what it does.
fn select_all_row(view: &CleanupView, all_key: &'static str) -> El {
    let all_label = tr("cleanup.select_all");
    let all_w = (text_width_px(&all_label, FS_SMALL, false) + 1.0).ceil();
    row()
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
        .padding(Edges::xy(SPACE_3XL, 0.0))
        .child(
            crate::view::widgets::press::Pressable::new(all_key, all_label.clone()).build(
                row()
                    .checked(view.all_selected)
                    .size(
                        Size::Fixed(CONTROL_COMPACT + SPACE_SM + all_w),
                        Size::Fixed(CONTROL_COMPACT),
                    )
                    .gap(SPACE_SM)
                    .align(Align::Center)
                    .child(checkbox(view.all_selected, view.total == 0))
                    .child(fixed_label(&all_label, FS_SMALL, fg_body(), LINE_H_SMALL)),
                |s: &mut State| s.cleanup_toggle_all(),
            ),
        )
}

/// A preset pill: label and count; the active one is filled with the foreground colour.
pub(super) fn cleanup_pill(state: &State, filter: CleanupFilter, count: usize, active: bool) -> El {
    let key = format!("cleanup.filter.{}", filter.slug());
    let label = tr(&format!("cleanup.filter.{}", filter.slug()));
    let label = if filter == CleanupFilter::Idle {
        tr_args(
            "cleanup.filter.idle_days",
            &[("n", Arg::Usize(CLEANUP_IDLE_DAYS as usize))],
        )
    } else {
        label
    };
    let count_text = count.to_string();
    let label_w = text_width_px(&label, FS_SMALL, true) + 1.0;
    let count_w = text_width_px(&count_text, FS_SMALL, false) + 1.0;
    let width = (label_w + count_w + 6.0 + 16.0).ceil();
    let hovered = is_hovered(state, &key);
    let (fill, text, count_color) = if active {
        (t().text, t().surface, wash(t().surface, 150))
    } else {
        (
            if hovered {
                fg_u8(ALPHA_TINT)
            } else {
                fg_u8(ALPHA_HOVER)
            },
            fg_text(),
            muted(),
        )
    };
    crate::view::widgets::press::Pressable::new(key, label.clone())
        .rest(fill)
        .build(
            row()
                .checked(active)
                .size(Size::Fixed(width), Size::Fixed(CONTROL))
                .radius(RADIUS_LG)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(fixed_label_medium(&label, FS_SMALL, text, LINE_H_SMALL))
                .child(line_label(&count_text, FS_SMALL, count_color)),
            move |s: &mut State| s.cleanup_set_filter(filter),
        )
}

pub(super) fn cleanup_refresh_button(state: &State, scanning: bool) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let label = tr("cleanup.refresh");
    let width = (text_width_px(&label, FS_SMALL, false) + 16.0 + 6.0 + 16.0).ceil();
    let spec = ButtonSpec::new("cleanup.refresh", &label)
        .variant(ButtonVariant::Ghost)
        .ink(fg_body())
        .icon(AppIcon::Refresh)
        .icon_size(ICON_MD)
        .busy(scanning)
        .height(CONTROL)
        .width(width)
        .font(FS_SMALL);
    Button::new(spec)
        .on_press(|s: &mut State| s.cleanup_refresh())
        .build(state)
}

pub(super) fn cleanup_confirm(
    state: &State,
    view: &CleanupView,
    inner: f32,
    blocks: &mut Vec<(El, f32)>,
) {
    let confirm_title = tr_args(
        "cleanup.remove_confirm_title",
        &[("n", Arg::Usize(view.selected))],
    );
    blocks.push(title_block(
        &confirm_title,
        &tr("cleanup.remove_confirm_desc"),
        inner,
    ));
    let rows_h = CLEANUP_ROW_H * view.rows.len().max(1) as f32;
    let mut list = col()
        .key("cleanup.confirm")
        .role("list")
        .label(tr("cleanup.workspaces_to_remove"))
        .size(Size::Grow(1.0), Size::Fixed(rows_h))
        .gap(0.0);
    for (index, row_view) in view.rows.iter().enumerate() {
        list = list.child(cleanup_row(state, index, row_view, inner, false));
    }
    blocks.push((list, rows_h));
    if view.selected > view.rows.len() {
        blocks.push((
            row()
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
                .child(line_label(
                    &tr_args(
                        "cleanup.and_more",
                        &[("n", Arg::Usize(view.selected - view.rows.len()))],
                    ),
                    FS_SMALL,
                    muted(),
                )),
            16.0,
        ));
    }
    if !view.ignored.is_empty() {
        const SHOWN: usize = 6;
        let mut lines = vec![tr("git.ignored.cleanup_heading")];
        lines.extend(view.ignored.iter().take(SHOWN).cloned());
        if view.ignored.len() > SHOWN {
            lines.push(tr_args(
                "git.ignored.more",
                &[("n", Arg::Usize(view.ignored.len() - SHOWN))],
            ));
        }
        let height = LINE_H_SMALL * lines.len() as f32;
        let mut list = col()
            .key("cleanup.ignored")
            .role("list")
            .label(tr("git.ignored.cleanup_heading"))
            .size(Size::Grow(1.0), Size::Fixed(height))
            .gap(0.0);
        for line in lines {
            list = list.child(line_label(
                &fit_text(&line, FS_SMALL, inner, false),
                FS_SMALL,
                yellow(),
            ));
        }
        blocks.push((list, height));
    }
    if view.discarding > 0 {
        blocks.push(nav_error(
            &tr_args("cleanup.discarding", &[("n", Arg::Usize(view.discarding))]),
            inner,
        ));
    }
    blocks.push(footer(vec![
        footer_button(
            state,
            "cleanup.back",
            &tr("cleanup.back"),
            ButtonVariant::Outline,
            true,
            |s: &mut State| s.cleanup_back(),
        ),
        footer_button(
            state,
            "cleanup.confirm.remove",
            &remove_count_label(view.selected),
            ButtonVariant::Danger,
            true,
            |s: &mut State| s.cleanup_confirm(),
        ),
    ]));
}

pub(super) fn remove_count_label(count: usize) -> String {
    tr_args("cleanup.remove_n", &[("n", Arg::Usize(count))])
}

pub(super) fn cleanup_done(
    state: &State,
    view: &CleanupView,
    inner: f32,
    blocks: &mut Vec<(El, f32)>,
) {
    blocks.push(title_block(
        &tr("cleanup.done_title"),
        &tr("cleanup.done_desc"),
        inner,
    ));
    let shown: Vec<&CleanupResult> = view.results.iter().take(8).collect();
    let height = 20.0 * shown.len().max(1) as f32;
    let mut list = col().size(Size::Grow(1.0), Size::Fixed(height)).gap(0.0);
    for line in shown {
        let failed = line.outcome == CleanupOutcome::Failed;
        list = list.child(line_label(
            &fit_text(&line.text, FS_BODY, inner, false),
            FS_BODY,
            if failed { red() } else { fg_body() },
        ));
    }
    blocks.push((list, height));
    blocks.push(footer(vec![footer_button(
        state,
        "cleanup.done",
        &tr("cleanup.close"),
        ButtonVariant::Primary,
        true,
        |s: &mut State| s.close_nav_overlay(),
    )]));
}
