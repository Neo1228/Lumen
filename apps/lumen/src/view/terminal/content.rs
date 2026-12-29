//! The terminal body: grid, exit row and prompts over it.

use super::*;
use crate::view::theme::{SPACE_2XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};

pub(in super::super) fn terminal_body(
    state: &State,
    pane_w: f32,
    height: f32,
    origin: (f32, f32),
) -> El {
    let inner_w = (pane_w - 16.0).max(160.0);
    let inner_h = (height - 16.0).max(100.0);
    row()
        .size(Size::Fixed(pane_w), Size::Fixed(height))
        .padding(Edges::xy(SPACE_MD, SPACE_MD))
        .align(Align::Start)
        .child(terminal_body_with(
            state,
            inner_w,
            inner_h,
            false,
            "",
            (origin.0 + 8.0, origin.1 + 8.0),
        ))
}

/// The terminal card. `origin` is the card's top-left in window coordinates (the grid reports
/// pointer geometry from it).
pub(in super::super) fn terminal_body_with(
    state: &State,
    chat_w: f32,
    height: f32,
    embedded: bool,
    key_prefix: &str,
    origin: (f32, f32),
) -> El {
    let split_mode =
        embedded || (state.panels().split_terminal && state.panels().center_tab == CenterTab::Chat);
    let card_h = height.max(100.0);
    let live = state.terminal_view();
    let flash = live.as_ref().is_some_and(|view| view.bell_flash);
    let mut card = crate::view::widgets::press::Pressable::new(
        format!("{key_prefix}terminal.body"),
        tr("terminal.focus"),
    )
    .rest(crate::theme_tokens::terminal_bg())
    .build(
        col()
            .size(Size::Fixed(chat_w), Size::Fixed(card_h))
            .border(
                if flash {
                    yellow()
                } else if key_prefix == "floating." || embedded || !split_mode {
                    // The floating panel, the split pane and the centre card draw the frame.
                    Color::TRANSPARENT
                } else {
                    over(t().border, crate::theme_tokens::terminal_bg())
                },
                if flash { 2.0 } else { 1.0 },
            )
            .radius(if key_prefix == "floating." {
                0.0
            } else {
                crate::theme_tokens::SHELL_CARD_RADIUS
            })
            .gap(0.0)
            .clip(),
        |s: &mut State| s.focus_terminal(),
    );
    let exited = live.as_ref().is_some_and(|view| view.exit.is_some())
        || (live.is_none() && state.terminal_screen().is_some_and(|screen| screen.3));
    let title = live.as_ref().and_then(|view| view.title.clone());
    let rename = live.as_ref().and_then(|view| view.rename.clone());
    card = card.child(terminal_toolbar(
        state,
        embedded,
        split_mode,
        key_prefix,
        title.as_deref(),
        rename.as_ref(),
        chat_w,
    ));
    if chips_row_h(state) > 0.0 {
        card = card.child(terminal_chip_row(state, chat_w, key_prefix));
    }
    card = card.child(terminal_content(
        state,
        live.as_ref(),
        chat_w,
        card_h,
        key_prefix,
        origin,
        exited,
    ));
    if exited {
        card = card.child(terminal_exit_row(state, live.as_ref(), chat_w, key_prefix));
    }
    let focus_serial = state.terminal_focus_serial();
    if focus_serial > 0 && !state.panels().split_terminal {
        card = card.child(pane_focus_rim(
            format!("{key_prefix}terminal.rim.{focus_serial}"),
            chat_w,
            card_h,
            crate::theme_tokens::SHELL_CARD_RADIUS,
            lumen_framework::Flash::pane_focus_rim(),
        ));
    }
    if flash {
        card = card.child(
            row()
                .key(format!("{key_prefix}terminal.bell"))
                .role("status")
                .label(tr("terminal.bell_aria"))
                .size(Size::Fixed(chat_w), Size::Fixed(card_h))
                .absolute(0.0, 0.0)
                .layer(3)
                .fill(crate::view::brand::TERMINAL_BELL_WASH),
        );
    }
    row()
        .size(Size::Fixed(chat_w), Size::Fixed(height))
        .align(Align::Start)
        .child(spacer())
        .child(card)
        .child(spacer())
}

/// Rows the card shows between the toolbar and the hint row.
pub(super) fn grid_rows(state: &State, card_h: f32, row_h: f32, exited: bool) -> u16 {
    let top = TERMINAL_TOOLBAR_H + chips_row_h(state);
    let free = card_h - 2.0 * CARD_BORDER - top - exit_row_h(exited) - 2.0 * GRID_PAD_Y;
    (free / row_h).floor().max(4.0) as u16
}

/// Height reserved under the grid: only the exited-shell row takes space.
pub(super) fn exit_row_h(exited: bool) -> f32 {
    if exited { TERMINAL_EXIT_ROW_H } else { 0.0 }
}

/// Columns that fit between the left padding and the scrollbar lane.
pub(super) fn grid_cols(card_w: f32, font_size: f32, family: Option<&str>) -> u16 {
    let free = card_w - 2.0 * CARD_BORDER - GRID_PAD_X - LANE_W;
    (free / cell_width(font_size, family)).floor().max(8.0) as u16
}

/// What fills the card under the toolbar: the error, the live grid, the restored screen or the
/// not-started hint.
pub(super) fn terminal_content(
    state: &State,
    live: Option<&TerminalView>,
    card_w: f32,
    card_h: f32,
    key_prefix: &str,
    origin: (f32, f32),
    exited: bool,
) -> El {
    let font_size = terminal_font(state);
    let family = terminal_family(state);
    let row_h = terminal_row_h(state);
    let region_h =
        card_h - 2.0 * CARD_BORDER - TERMINAL_TOOLBAR_H - chips_row_h(state) - exit_row_h(exited);
    let region = col()
        .size(Size::Grow(1.0), Size::Fixed(region_h.max(0.0)))
        .padding(edges(GRID_PAD_X, GRID_PAD_Y, 0.0, GRID_PAD_Y));
    if let Some(error) = &state.inspector().terminal_error {
        state.report_terminal_grid(None);
        return region.child(
            El::text(
                fit_text(
                    &tr_args("terminal.unavailable", &[("error", Arg::Str(error))]),
                    FS_BODY,
                    (card_w - 28.0).max(80.0),
                    false,
                ),
                FS_BODY,
                red(),
            )
            .size(Size::Grow(1.0), Size::Fixed(32.0)),
        );
    }
    let fg = crate::theme_tokens::terminal_fg();
    let Some(live) = live else {
        state.report_terminal_grid(None);
        return match state.terminal_screen() {
            Some((lines, ..)) => {
                let rows = usize::from(grid_rows(state, card_h, row_h, exited));
                let skip = lines.len().saturating_sub(rows);
                let max_cols = usize::from(grid_cols(card_w, font_size, family));
                let mut region = region;
                for line in lines.iter().skip(skip) {
                    let text: String = line.chars().take(max_cols).collect();
                    region = region.child(
                        row().size(Size::Grow(1.0), Size::Fixed(row_h)).child(
                            mono_el(text, font_size, fg, family)
                                .size(Size::Grow(1.0), Size::Fixed(row_h)),
                        ),
                    );
                }
                region
            }
            None => {
                let text = fit_text(
                    &tr("shell_ux.terminal.not_started"),
                    FS_SMALL,
                    (card_w - 52.0).max(80.0),
                    false,
                );
                let text_w = text_width_px(&text, FS_SMALL, false) + 1.0;
                region.child(
                    col()
                        .key(format!("{key_prefix}terminal.empty"))
                        .size(Size::Grow(1.0), Size::Grow(1.0))
                        .align(Align::Center)
                        .justify(Justify::Center)
                        .gap(SPACE_MD)
                        .padding(Edges::xy(SPACE_2XL, 0.0))
                        .child(
                            row()
                                .size(Size::Fixed(36.0), Size::Fixed(36.0))
                                .fill(over(divider(), crate::theme_tokens::terminal_bg()))
                                .border(divider(), 1.0)
                                .radius(RADIUS_MD)
                                .center()
                                .child(El::icon(
                                    icons::svg(AppIcon::Terminal),
                                    ICON_LG_PLUS,
                                    muted(),
                                )),
                        )
                        .child(
                            El::text(text, FS_SMALL, muted())
                                .key(format!("{key_prefix}terminal.empty.text"))
                                .size(Size::Fixed(text_w), Size::Fixed(16.0)),
                        )
                        .child(crate::view::widgets::controls::footer_button(
                            state,
                            &format!("{key_prefix}terminal.start"),
                            &tr("ui_polish.start_terminal"),
                            crate::view::widgets::controls::ButtonVariant::Primary,
                            true,
                            |s: &mut State| s.terminal_restart(),
                        )),
                )
            }
        };
    };
    let rows = grid_rows(state, card_h, row_h, exited);
    let cols = grid_cols(card_w, font_size, family);
    let adv = cell_width(font_size, family);
    let grid_w = f32::from(cols) * adv;
    let grid_h = f32::from(rows) * row_h;
    // Window position of cell (0, 0): card + title toolbar + padding.
    let grid_x = origin.0 + GRID_PAD_X;
    let grid_y = origin.1 + TERMINAL_TOOLBAR_H + chips_row_h(state) + GRID_PAD_Y;
    let lane_x = origin.0 + card_w - CARD_BORDER - LANE_W;
    let track = (live.snapshot.history > 0).then_some(GridRect {
        x: lane_x,
        y: grid_y,
        w: LANE_W,
        h: grid_h,
    });
    state.report_terminal_grid(Some(TerminalGrid {
        x: grid_x,
        y: grid_y,
        cell_w: adv,
        row_h,
        rows,
        cols,
        track,
    }));
    let focused = state.terminal_has_focus();
    let cursor_row = live.snapshot.cursor.map(|cursor| (cursor.row, cursor));
    let mut grid = col()
        .key(format!("{key_prefix}terminal.grid"))
        .role("group")
        .label(tr("terminal.output_aria"))
        .size(Size::Fixed(grid_w), Size::Fixed(grid_h))
        .gap(0.0);
    for (index, cells) in live
        .snapshot
        .cells
        .iter()
        .take(usize::from(rows))
        .enumerate()
    {
        let cursor = cursor_row
            .filter(|(row_index, _)| usize::from(*row_index) == index)
            .map(|(_, cursor)| CursorDraw {
                col: cursor.col,
                shape: cursor.shape,
                focused,
            });
        grid = grid.child(terminal_row_el(
            cells,
            cursor,
            font_size,
            row_h,
            usize::from(cols),
            fg,
            family,
        ));
    }
    if !live.preedit.is_empty()
        && let Some(cursor) = live.snapshot.cursor
    {
        // The IME composition sits on the cursor, underlined, until it commits.
        let cells = crate::terminal::text_cells(&live.preedit).max(1);
        let width = cells as f32 * adv;
        grid = grid.child(
            row()
                .size(Size::Fixed(width + 0.6), Size::Fixed(row_h))
                .absolute(f32::from(cursor.col) * adv, f32::from(cursor.row) * row_h)
                .fill(crate::theme_tokens::terminal_bg())
                .child(
                    mono_el(live.preedit.clone(), font_size, fg, family)
                        .size(Size::Fixed(width + 0.6), Size::Fixed(row_h)),
                )
                .child(rule(0.0, row_h - 3.0, width, 1.2, fg)),
        );
    }
    if state.pane_prefs().terminal_inline_images {
        for (index, placed) in live.snapshot.inline_images.iter().enumerate() {
            if let Some(image) =
                inline_image_el(placed, index, adv, row_h, grid_w, grid_h, key_prefix)
            {
                grid = grid.child(image);
            }
        }
    }
    // Overlays are children of the region (not the grid) so they do not shift any row.
    let mut region = region.child(grid);
    for (index, badge) in live.snapshot.exit_badges.iter().enumerate() {
        region = region.child(exit_badge_el(*badge, index, grid_w, row_h, key_prefix));
    }
    if let Some((top, height)) = live.thumb {
        let thumb_h = height * grid_h;
        let thumb_h = thumb_h.max(thumb_len(grid_h, 1.0, 1.0).min(28.0));
        region = region.child(
            scroll_thumb(
                ScrollThumb::Sleek,
                card_w - CARD_BORDER - LANE_W - GRID_PAD_X,
                0.0,
                grid_h,
                thumb_h,
                top * grid_h,
            )
            // `.xterm-slider` has a 4px radius.
            .radius(RADIUS_XS)
            .key(format!("{key_prefix}terminal.thumb"))
            .role("scrollbar")
            .label(tr("terminal.scrollback_aria")),
        );
    }
    if live.scrolled_back() {
        region = region.child(jump_to_bottom(state, live, card_w, grid_h, key_prefix));
    }
    if let Some(bar) = &live.search {
        region = region.child(search_bar(state, bar, card_w, key_prefix));
    }
    if let Some(history) = &live.history {
        region = region.child(history_picker_el(history, card_w, key_prefix, family));
    }
    if let Some(paste) = &live.paste {
        region = region.child(paste_prompt_el(state, paste, card_w, key_prefix));
    }
    region
}

/// Confirmation card for a multi-line paste: line count, preview and Cancel / Paste.
pub(super) fn paste_prompt_el(
    state: &State,
    paste: &lumen_state::PastePromptView,
    card_w: f32,
    key_prefix: &str,
) -> El {
    let width = (card_w - 2.0 * GRID_PAD_X - 24.0).clamp(240.0, 420.0);
    let page = crate::theme_tokens::terminal_bg();
    let preview_lines: Vec<String> = paste
        .preview
        .lines()
        .take(3)
        .map(|line| fit_text(line, FS_SMALL, width - 32.0, false))
        .collect();
    let title = tr_args(
        "a11y_i18n.plural.terminal.paste.title",
        &[("n", Arg::Str(&paste.lines.to_string()))],
    );
    let body = if preview_lines.is_empty() {
        tr("terminal.paste.only_breaks")
    } else {
        preview_lines.join("\n")
    };
    let x = ((card_w - width) / 2.0).max(8.0);
    let mut panel = col()
        .key(format!("{key_prefix}terminal.paste"))
        .role("dialog")
        .label(tr("terminal.paste.aria"))
        .size(Size::Fixed(width), Size::Grow(1.0))
        .absolute(x, 8.0)
        .layer(5)
        .fill(over(t().card, page))
        .border(yellow(), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_XL, SPACE_LG, SPACE_XL, SPACE_LG))
        .gap(SPACE_MD)
        .child(El::text(title, FS_BODY, t().foreground))
        .child(
            mono_el(body, FS_TINY, muted(), terminal_family(state))
                .wrap()
                .size(Size::Grow(1.0), Size::Fixed(54.0)),
        );
    if paste.truncated {
        panel = panel.child(El::text(tr("terminal.paste.truncated"), FS_TINY, muted()));
    }
    panel = panel.child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(28.0))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(spacer())
            .child(
                small_button(
                    state,
                    &tr("common.cancel"),
                    &format!("{key_prefix}terminal.paste.cancel"),
                    68.0,
                )
                .on_press(|s: &mut State| s.terminal_cancel_paste()),
            )
            .child(
                small_button(
                    state,
                    &tr("terminal.paste.confirm"),
                    &format!("{key_prefix}terminal.paste.confirm"),
                    68.0,
                )
                .on_press(|s: &mut State| s.terminal_confirm_paste()),
            ),
    );
    panel
}

/// Per-command exit status badge at the right edge of the row where the command finished.
pub(super) fn exit_badge_el(
    badge: crate::terminal::ExitBadge,
    index: usize,
    grid_w: f32,
    row_h: f32,
    key_prefix: &str,
) -> El {
    let label = tr_args(
        "terminal.exit_badge",
        &[("n", Arg::Usize(badge.exit as usize))],
    );
    let width = 48.0;
    let x = (grid_w - width - 2.0).max(0.0);
    let y = f32::from(badge.row) * row_h + 2.0;
    let (tone, icon) = if badge.failed {
        (red(), AppIcon::Close)
    } else {
        (t().success, AppIcon::Check)
    };
    row()
        .key(format!("{key_prefix}terminal.badge.{index}"))
        .role("status")
        .label(tr_args(
            "terminal.command_aria",
            &[("label", Arg::Str(&label))],
        ))
        .size(Size::Fixed(width), Size::Fixed((row_h - 4.0).max(12.0)))
        .absolute(x, y)
        .layer(2)
        .fill(over(tone, crate::theme_tokens::terminal_bg()))
        .radius(RADIUS_XS)
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(El::icon(icons::svg(icon), ICON_2XS, t().accent_foreground))
        .child(El::text(
            badge.exit.to_string(),
            FS_TINY,
            t().accent_foreground,
        ))
}

/// "Jump to bottom" chip at the lower right of the grid while the view is in the history.
/// Overlay coordinates are relative to the region's content box (inside its padding).
pub(super) fn jump_to_bottom(
    state: &State,
    live: &TerminalView,
    card_w: f32,
    grid_h: f32,
    key_prefix: &str,
) -> El {
    let key = format!("{key_prefix}terminal.jump");
    let label = tr_args(
        "a11y_i18n.plural.terminal.rows_below",
        &[("n", Arg::Usize(live.snapshot.offset))],
    );
    let width = text_width_px(&label, FS_SMALL, false) + 56.0;
    let x = (card_w - GRID_PAD_X - LANE_W - width - 8.0).max(8.0);
    let y = (grid_h - 32.0).max(0.0);
    let hovered = is_hovered(state, &key);
    crate::view::widgets::press::Pressable::new(key, tr("terminal.jump_bottom"))
        .rest(if hovered {
            over(t().accent, crate::theme_tokens::terminal_bg())
        } else {
            over(t().card, crate::theme_tokens::terminal_bg())
        })
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(24.0))
                .absolute(x, y)
                .layer(2)
                .border(over(t().border, crate::theme_tokens::terminal_bg()), 1.0)
                .radius(RADIUS_CARD)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(El::icon(
                    icons::svg(AppIcon::ArrowDown),
                    ICON_SM,
                    t().foreground,
                ))
                .child(El::text(label, FS_SMALL, t().foreground).size(
                    Size::Fixed(
                        text_width_px(
                            &tr_args(
                                "a11y_i18n.plural.terminal.rows_below",
                                &[("n", Arg::Usize(live.snapshot.offset))],
                            ),
                            FS_SMALL,
                            false,
                        ) + 2.0,
                    ),
                    Size::Fixed(16.0),
                )),
            |s: &mut State| s.terminal_jump_to_bottom(),
        )
}

/// Bottom row shown once the shell is gone: how it ended, with a Restart button.
pub(super) fn terminal_exit_row(
    state: &State,
    live: Option<&TerminalView>,
    card_w: f32,
    key_prefix: &str,
) -> El {
    let budget = (card_w - 28.0).max(80.0);
    let how = live
        .and_then(|view| view.exit.clone())
        .unwrap_or_else(|| tr("terminal.exited"));
    let restart = state.terminal_resume_agent().map_or_else(
        || tr("terminal.restart"),
        |agent| tr_args("terminal.resume_agent", &[("agent", Arg::Str(agent))]),
    );
    let button_w = (text_width_px(&restart, FS_CAPTION, true) + 24.0).max(72.0);
    let text = fit_text(
        &tr_args("terminal.process_exited", &[("how", Arg::Str(&how))]),
        FS_CAPTION,
        (budget - button_w - 8.0).max(60.0),
        false,
    );
    row()
        .size(Size::Grow(1.0), Size::Fixed(TERMINAL_EXIT_ROW_H))
        .align(Align::Center)
        .padding(Edges::xy(14.0, 0.0))
        .gap(SPACE_MD)
        .child(
            fixed_label(&text, FS_CAPTION, red(), 16.0).key(format!("{key_prefix}terminal.hint")),
        )
        .child(spacer())
        .child(
            small_button(
                state,
                &restart,
                &format!("{key_prefix}terminal.restart.exit"),
                button_w,
            )
            .on_press(|s: &mut State| s.terminal_restart()),
        )
}

/// Full toolbar title for the hover tooltip of a truncated title.
pub(in crate::view) fn terminal_title_tooltip(state: &State) -> String {
    state
        .terminal_view()
        .and_then(|view| view.title)
        .unwrap_or_else(|| tr("terminal.title"))
}
