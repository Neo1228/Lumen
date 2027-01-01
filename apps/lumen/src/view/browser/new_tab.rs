//! The new tab page.

use super::*;
use crate::theme_tokens::SPACE_4XL;
use crate::view::theme::{
    ALPHA_SOFT, CONTROL_INNER, FS_CAPTION, FS_EMPHASIS, ICON_XL, LINE_H_BODY, LINE_H_SMALL,
    RADIUS_LG, RADIUS_PILL, SPACE_LG, SPACE_MD, muted,
};

/// New Tab page: a centered empty state, or Suggested tiles from bookmarks and recent visits.
pub(super) fn browser_new_tab_page(state: &State, width: f32, height: f32) -> El {
    let ui = state.browser();
    let bookmarks: Vec<(String, String)> = ui
        .bookmarks
        .iter()
        .map(|b| (b.title.clone(), b.url.clone()))
        .collect();
    let recent: Vec<(String, String)> = ui
        .history
        .iter()
        .filter(|entry| !ui.is_bookmarked(&entry.url))
        .map(|entry| (entry.title.clone(), entry.url.clone()))
        .collect();
    let has_suggested = !bookmarks.is_empty() || !recent.is_empty();
    if !has_suggested {
        let hint = tr("terminal_browser.newtab.empty_hint");
        let hint_w = (width - 80.0).clamp(200.0, 384.0);
        let lines = crate::view::text::wrap_to_width(&hint, FS_EMPHASIS, hint_w, false);
        let hint_h = lines.len().max(1) as f32 * LINE_H_BODY;
        let mut hint_col = col()
            .size(Size::Fixed(hint_w), Size::Fixed(hint_h))
            .gap(0.0);
        for line in lines {
            hint_col = hint_col.child(
                El::text(line, FS_EMPHASIS, muted())
                    .size(Size::Fixed(hint_w), Size::Fixed(LINE_H_BODY)),
            );
        }
        return col()
            .key("browser.newtab")
            .size(Size::Grow(1.0), Size::Grow(1.0))
            .fill(canvas())
            .align(Align::Center)
            .padding(Edges::xy(0.0, SPACE_4XL * 2.0))
            .gap(SPACE_MD)
            .clip()
            .child(
                row()
                    .size(Size::Fixed(52.0), Size::Fixed(52.0))
                    .radius(RADIUS_PILL)
                    .border(t().border, 1.0)
                    .center()
                    .child(El::icon(icons::svg(AppIcon::Globe), ICON_XL, muted())),
            )
            .child(
                El::text(tr("terminal_browser.newtab.title"), FS_EMPHASIS, fg_text())
                    .semibold()
                    .fit_content()
                    .height(Size::Fixed(24.0)),
            )
            .child(hint_col);
    }
    // A centred column of at most 680px, so that a wide pane keeps readable lines.
    let inner_w = (width - 24.0).clamp(120.0, 680.0);
    let mut page = col()
        .key("browser.newtab")
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .fill(canvas())
        .padding(Edges {
            left: ((width - inner_w) / 2.0).max(12.0),
            top: 56.0,
            right: ((width - inner_w) / 2.0).max(12.0),
            bottom: 48.0,
        })
        .gap(SPACE_4XL)
        .clip();
    if !bookmarks.is_empty() {
        page = page.child(newtab_section(
            state,
            "terminal_browser.newtab.bookmarks",
            &bookmarks,
            inner_w,
            "bookmarks",
        ));
    }
    if !recent.is_empty() {
        page = page.child(newtab_section(
            state,
            "terminal_browser.newtab.suggested",
            &recent,
            inner_w,
            "suggested",
        ));
    }
    let _ = height;
    page
}

/// One New Tab section: an uppercase label over a grid of site tiles.
pub(super) fn newtab_section(
    state: &State,
    label_key: &str,
    items: &[(String, String)],
    inner_w: f32,
    id: &str,
) -> El {
    let cols = if inner_w >= 480.0 { 4 } else { 2 };
    let gap = 8.0;
    let tile_w = ((inner_w - gap * (cols - 1) as f32) / cols as f32).max(80.0);
    let tile_h = if inner_w >= 480.0 { 112.0 } else { 96.0 };
    let mut grid = col().size(Size::Fixed(inner_w), Size::Fixed(0.0)).gap(gap);
    let mut rows_h = 0.0;
    for (row_index, chunk) in items.chunks(cols).enumerate() {
        let mut tile_row = row()
            .size(Size::Fixed(inner_w), Size::Fixed(tile_h))
            .align(Align::Start)
            .gap(gap);
        for (index, (title, url)) in chunk.iter().enumerate() {
            let key = format!("browser.newtab.tile.{id}.{row_index}.{index}");
            let label_text = if title.trim().is_empty() { url } else { title };
            let shown = fit_text(label_text, FS_EMPHASIS, (tile_w - 14.0).max(24.0), false);
            let url_owned = url.clone();
            let hovered = is_hovered(state, &key);
            let label_w = (tile_w - 12.0).max(24.0);
            tile_row = tile_row.child(
                crate::view::widgets::press::Pressable::new(key, label_text)
                    .frame(
                        col()
                            .size(Size::Fixed(tile_w), Size::Fixed(tile_h))
                            .radius(RADIUS_LG)
                            .then_if(hovered, |el| el.fill(fg_u8(ALPHA_SOFT)))
                            .align(Align::Center)
                            .justify(Justify::Center)
                            .gap(SPACE_LG),
                    )
                    .on_press(move |s: &mut State| s.browser_navigate_to(&url_owned))
                    .child(favicon_tile(
                        &state.browser().favicon_letter_for(title, url),
                        32.0,
                    ))
                    .child(
                        row()
                            .size(Size::Fixed(label_w), Size::Fixed(CONTROL_INNER))
                            .justify(Justify::Center)
                            .child(El::text(shown, FS_EMPHASIS, fg_text()).fit_content()),
                    ),
            );
        }
        rows_h += tile_h + gap;
        grid = grid.child(tile_row);
    }
    if rows_h > 0.0 {
        rows_h -= gap;
    }
    grid.style.height = Size::Fixed(rows_h);
    col()
        .size(
            Size::Fixed(inner_w),
            Size::Fixed(LINE_H_SMALL + SPACE_MD + rows_h),
        )
        .gap(SPACE_MD)
        .child(
            El::text(tr(label_key).to_uppercase(), FS_CAPTION, muted())
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(LINE_H_SMALL)),
        )
        .child(grid)
}
