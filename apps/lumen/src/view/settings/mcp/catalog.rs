//! The MCP server catalog overlay.

use super::*;
use crate::view::theme::{
    ALPHA_FAINT, ALPHA_SOFT, ALPHA_TINT, CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY,
    FS_CAPTION, FS_EMPHASIS, FS_SMALL, FS_TITLE, ICON_XL, LINE_H_BODY, LINE_H_SMALL, RADIUS_LG,
    RADIUS_MD, ROW_DETAIL_H, SPACE_3XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS,
    TEXT_PAIR_H, dim, fg_body, fg_text,
};

pub(super) fn catalog_pill(
    state: &State,
    key: &str,
    label: &str,
    width: f32,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let _ = width;
    let hovered = crate::view::widgets::is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key.to_owned(), label.to_owned())
        .frame(crate::view::widgets::badge_pill(
            label,
            FS_SMALL,
            true,
            fg_body(),
            if hovered {
                crate::theme_tokens::fg_u8(ALPHA_TINT)
            } else {
                crate::theme_tokens::fg_u8(ALPHA_SOFT)
            },
            None,
            10.0,
            CONTROL_COMPACT,
            RADIUS_LG,
            None,
        ))
        .on_press(on_press)
}

pub(super) fn catalog_chip(
    state: &State,
    key: &str,
    label: &str,
    selected: bool,
    width: f32,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let _ = width;
    let hovered = crate::view::widgets::is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key.to_owned(), label.to_owned())
        .frame(crate::view::widgets::badge_pill(
            label,
            FS_BODY,
            true,
            if selected { t().surface } else { fg_body() },
            if selected {
                t().text
            } else if hovered {
                t().selected
            } else {
                crate::theme_tokens::fg_u8(ALPHA_SOFT)
            },
            None,
            12.0,
            28.0,
            RADIUS_LG,
            None,
        ))
        .on_press(on_press)
}

pub(super) fn catalog_entry_row(
    state: &State,
    kp: &str,
    entry: &crate::state::McpCatalogEntry,
    width: f32,
    key_prefix: &str,
) -> El {
    let ui = state.settings_ui().mcp();
    let existing = ui.entries().iter().find(|server| {
        server.name == entry.id
            || server.target.trim_end_matches('/') == entry.url.trim_end_matches('/')
    });
    let added = existing.is_some();
    let key = format!("{kp}{key_prefix}.row.{}", entry.id);
    let hovered = crate::view::widgets::is_hovered(state, &key);
    let action_key = format!("{kp}{key_prefix}.action.{}", entry.id);
    let action = if added {
        let name = existing
            .map(|s| s.name.clone())
            .unwrap_or_else(|| entry.id.to_owned());
        catalog_pill(
            state,
            &action_key,
            &tr("settings_a.mcp.manage"),
            64.0,
            move |s| {
                s.mcp_catalog_close();
                s.mcp_form_open(Some(&name));
            },
        )
    } else {
        let id = entry.id.to_owned();
        catalog_pill(
            state,
            &action_key,
            &tr("settings_a.mcp.add"),
            52.0,
            move |s| {
                s.mcp_catalog_add(&id);
            },
        )
    };
    let row_target = existing.map(|s| s.name.clone());
    let row_id = entry.id;
    let text_w = (width - 16.0 - 40.0 - 12.0 - 64.0 - 8.0).max(60.0);
    crate::view::widgets::press::Pressable::new(key, entry.name).build(
        row()
            .size(Size::Fixed(width), Size::Fixed(60.0))
            .radius(RADIUS_MD)
            .then_if(hovered, |el| {
                el.fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
            })
            .align(Align::Center)
            .padding(Edges::xy(SPACE_MD, 0.0))
            .gap(SPACE_LG)
            .child(
                row()
                    .size(Size::Fixed(ROW_DETAIL_H), Size::Fixed(ROW_DETAIL_H))
                    .radius(RADIUS_MD)
                    .fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
                    .border(t().border, 1.0)
                    .center()
                    .child(
                        crate::view::brand_marks::mark_el(entry.id, ICON_XL, fg_body())
                            .unwrap_or_else(|| {
                                El::icon(
                                    crate::icons::svg(crate::icons::AppIcon::Plug),
                                    ICON_XL,
                                    fg_body(),
                                )
                            }),
                    ),
            )
            .child(
                col()
                    .size(Size::Fixed(text_w), Size::Fixed(TEXT_PAIR_H))
                    .justify(Justify::Center)
                    .gap(0.0)
                    .child(
                        El::text(
                            fit_text(entry.name, FS_EMPHASIS, text_w, false),
                            FS_EMPHASIS,
                            fg_text(),
                        )
                        .medium()
                        .size(Size::Fixed(text_w), Size::Fixed(LINE_H_BODY)),
                    )
                    .child(
                        El::text(
                            fit_text(&tr(entry.line), FS_SMALL, text_w, false),
                            FS_SMALL,
                            dim(),
                        )
                        .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
                    ),
            )
            .child(action),
        move |s: &mut State| {
            if let Some(name) = &row_target {
                s.mcp_catalog_close();
                s.mcp_form_open(Some(name));
            } else {
                s.mcp_catalog_add(row_id);
            }
        },
    )
}

/// The "Add an MCP server" catalog dialog: search, category chips, catalog rows and custom server.
pub(in crate::view) fn mcp_catalog_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    use crate::view::widgets::{dialog_surface, modal_overlay, scrim};
    let ui = state.settings_ui().mcp();
    if !ui.catalog_open() {
        return None;
    }
    let kp = "";
    let panel_w = (width - 64.0).clamp(420.0, 920.0);
    let panel_h = (height - 64.0).clamp(380.0, 700.0);
    let x = ((width - panel_w) / 2.0).max(0.0);
    let y = ((height - panel_h) / 2.0).max(0.0);
    let inner_w = panel_w - 48.0;
    let header = catalog_header(state, panel_w);
    let search = catalog_search(state, panel_w);
    let (chips, chips_h) = category_chips(state, panel_w);
    // List contents.
    let query = state
        .settings_ui()
        .text(SettingsField::McpCatalogSearch)
        .trim()
        .to_lowercase();
    let list_h = panel_h - 64.0 - 52.0 - chips_h - 8.0;
    let col_count = if panel_w >= 700.0 { 2 } else { 1 };
    let gap = GRID_GAP;
    let cell_w = ((inner_w - gap * (col_count - 1) as f32) / col_count as f32).floor();
    let row_h = ROW_H;
    let fit_rows = ((list_h - 4.0 - 12.0 - 26.0 + 8.0) / (row_h + 8.0))
        .floor()
        .max(1.0) as usize;
    let list = col()
        .size(Size::Fixed(panel_w), Size::Fixed(list_h))
        .padding(Edges {
            left: 24.0,
            top: 4.0,
            right: 24.0,
            bottom: 12.0,
        })
        .gap(SPACE_MD)
        .clip();
    let grid = Grid {
        inner_w,
        cell_w,
        col_count,
        fit_rows,
    };
    let list = if ui.catalog_view() == "mine" {
        mine_servers(state, list, &grid, &query)
    } else {
        catalog_servers(state, list, &grid, &query)
    };
    let panel = dialog_surface(format!("{kp}settings.mcp.catalog.dialog"))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(x, y)
        .gap(0.0)
        .child(header)
        .child(search)
        .child(chips)
        .child(list);
    let scrim = scrim(
        &format!("{kp}settings.mcp.catalog.scrim"),
        &tr("settings_a.mcp.close"),
        width,
        height,
        140,
        |s: &mut State| s.mcp_catalog_close(),
    );
    Some(modal_overlay(width, height, scrim, panel))
}

/// The card grid of the list.
struct Grid {
    inner_w: f32,
    cell_w: f32,
    col_count: usize,
    fit_rows: usize,
}

const ROW_H: f32 = 60.0;
const GRID_GAP: f32 = SPACE_XL;

/// Title, how many servers are added, and Close.
fn catalog_header(state: &State, panel_w: f32) -> El {
    let ui = state.settings_ui().mcp();
    let kp = "";
    row()
        .size(Size::Fixed(panel_w), Size::Fixed(64.0))
        .align(Align::Center)
        .padding(Edges {
            left: 24.0,
            top: 0.0,
            right: 18.0,
            bottom: 0.0,
        })
        .gap(SPACE_MD)
        .child(
            El::text(tr("settings_a.mcp.add_title"), FS_TITLE, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT)),
        )
        .child({
            let count = ui.entries().len();
            let label = tr_args("settings_a.mcp.added_count", &[("n", Arg::Usize(count))]);
            let view = ui.catalog_view().to_owned();
            let selected = view == "mine";
            crate::view::widgets::press::Pressable::new(
                format!("{kp}settings.mcp.catalog.added"),
                label.clone(),
            )
            .frame(row())
            .then_if(count > 0, |el| {
                el.size(Size::Fixed(78.0), Size::Fixed(CONTROL))
                    .radius(RADIUS_MD)
                    .fill(if selected {
                        t().selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .border(t().border, 1.0)
                    .center()
                    .on_press(move |s: &mut State| {
                        let next = if selected { "all" } else { "mine" };
                        s.mcp_catalog_select_view(next);
                    })
                    .child(El::text(label, FS_SMALL, fg_body()).medium().fit_content())
            })
        })
        .child(crate::view::widgets::controls::dialog_close(
            state,
            &format!("{kp}settings.mcp.catalog.close"),
            &tr("settings_a.mcp.close"),
            |s: &mut State| s.mcp_catalog_close(),
        ))
}

/// Server search and the custom server button.
fn catalog_search(state: &State, panel_w: f32) -> El {
    let kp = "";
    let inner_w = panel_w - 48.0;
    let custom_w = 152.0;
    let search_w = (inner_w - custom_w - 8.0).max(160.0);

    row()
        .size(Size::Fixed(panel_w), Size::Fixed(52.0))
        .align(Align::Center)
        .padding(Edges::xy(SPACE_3XL, 0.0))
        .gap(SPACE_MD)
        .child(crate::view::settings::fields::search_field(
            state,
            kp,
            SettingsField::McpCatalogSearch,
            "settings_a.mcp.search_servers",
            search_w,
            CONTROL_LARGE,
        ))
        .child(
            crate::view::settings::fields::outline_button(
                state,
                &tr("settings_a.mcp.custom_server"),
                &format!("{kp}settings.mcp.catalog.custom"),
                custom_w,
            )
            .on_press(|s: &mut State| {
                s.mcp_catalog_close();
                s.mcp_form_open(None);
            }),
        )
}

/// The category chips, wrapped onto more rows in a narrow panel, and their height.
fn category_chips(state: &State, panel_w: f32) -> (El, f32) {
    let kp = "";
    let view = state.settings_ui().mcp().catalog_view().to_owned();
    // Chips: wrap onto another row when the panel is narrow.
    let category_chips: [(&str, &str); 7] = [
        ("all", "settings_a.mcp.chip_all"),
        ("coding", "settings_a.mcp.cat_coding"),
        ("chat", "settings_a.mcp.cat_chat"),
        ("monitoring", "settings_a.mcp.cat_monitoring"),
        ("docs", "settings_a.mcp.cat_docs"),
        ("more", "settings_a.mcp.cat_more"),
        ("custom", "settings_a.mcp.chip_custom"),
    ];
    let chip_inner = (panel_w - 48.0).max(120.0);
    let mut chip_rows: Vec<Vec<El>> = vec![Vec::new()];
    let mut row_used = 0.0;
    for (id, label_key) in category_chips {
        let label = tr(label_key);
        let w = (crate::view::text::text_width_px(&label, FS_BODY, true) + 24.0).ceil();
        if row_used > 0.0 && row_used + 6.0 + w > chip_inner {
            chip_rows.push(Vec::new());
            row_used = 0.0;
        }
        row_used += if row_used > 0.0 { 6.0 + w } else { w };
        let target = id.to_owned();
        let Some(last_row) = chip_rows.last_mut() else {
            continue;
        };
        last_row.push(catalog_chip(
            state,
            &format!("{kp}settings.mcp.chip.{id}"),
            &label,
            view == id,
            w,
            move |s: &mut State| s.mcp_catalog_select_view(&target),
        ));
    }
    let chip_rows_n = chip_rows.len() as f32;
    let chips_h = chip_rows_n * 28.0 + (chip_rows_n - 1.0).max(0.0) * 6.0 + 10.0;
    let mut chips = col()
        .size(Size::Fixed(panel_w), Size::Fixed(chips_h))
        .padding(Edges::xy(SPACE_3XL, SPACE_XS))
        .gap(SPACE_XS);
    for chip_row in chip_rows {
        chips = chips.child(
            row()
                .size(Size::Fixed(chip_inner), Size::Fixed(CONTROL))
                .gap(SPACE_SM)
                .align(Align::Center)
                .children(chip_row),
        );
    }
    (chips, chips_h)
}

/// The servers already added, filtered by the search.
fn mine_servers(state: &State, mut list: El, grid: &Grid, query: &str) -> El {
    let ui = state.settings_ui().mcp();
    let Grid {
        inner_w,
        col_count,
        fit_rows,
        ..
    } = *grid;
    let (cell_w, row_h, gap) = (grid.cell_w, ROW_H, GRID_GAP);
    list = list.child(
        El::text(
            format!(
                "{} · {}",
                tr("settings_a.mcp.added_caption"),
                ui.entries().len()
            ),
            FS_CAPTION,
            dim(),
        )
        .semibold()
        .size(Size::Fixed(inner_w), Size::Fixed(LINE_H_SMALL)),
    );
    let servers: Vec<_> = ui
        .entries()
        .iter()
        .filter(|server| {
            query.is_empty()
                || server.name.to_lowercase().contains(query)
                || server.target.to_lowercase().contains(query)
        })
        .take(fit_rows * col_count)
        .collect();
    if servers.is_empty() {
        list = list.child(
            El::text(tr("settings_a.mcp.no_added"), FS_BODY, dim())
                .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_COMPACT)),
        );
    } else {
        for chunk in servers.chunks(col_count) {
            let mut row_el = row()
                .size(Size::Fixed(inner_w), Size::Fixed(row_h))
                .gap(gap);
            for server in chunk {
                row_el = row_el.child(mine_row(state, &server.name, &server.target, cell_w));
            }
            list = list.child(row_el);
        }
    }
    list
}

/// One added server with its Manage pill.
fn mine_row(state: &State, server_name: &str, target: &str, cell_w: f32) -> El {
    let kp = "";
    let row_h = ROW_H;
    let name = server_name.to_owned();
    let row_name = server_name.to_owned();
    let detail = target.to_owned();
    let key = format!("{kp}settings.mcp.mine.row.{server_name}");
    let hovered = crate::view::widgets::is_hovered(state, &key);
    let text_w = (cell_w - 16.0 - 40.0 - 12.0 - 64.0 - 8.0).max(60.0);

    crate::view::widgets::press::Pressable::new(key, name.clone()).build(
        row()
            .size(Size::Fixed(cell_w), Size::Fixed(row_h))
            .radius(RADIUS_MD)
            .then_if(hovered, |el| {
                el.fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
            })
            .align(Align::Center)
            .padding(Edges::xy(SPACE_MD, 0.0))
            .gap(SPACE_LG)
            .child(
                row()
                    .size(Size::Fixed(ROW_DETAIL_H), Size::Fixed(ROW_DETAIL_H))
                    .radius(RADIUS_MD)
                    .fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
                    .border(t().border, 1.0)
                    .center()
                    .child(
                        crate::view::brand_marks::mark_el(
                            &name.to_ascii_lowercase(),
                            ICON_XL,
                            fg_body(),
                        )
                        .unwrap_or_else(|| {
                            El::icon(
                                crate::icons::svg(crate::icons::AppIcon::Plug),
                                ICON_XL,
                                fg_body(),
                            )
                        }),
                    ),
            )
            .child(
                col()
                    .size(Size::Fixed(text_w), Size::Fixed(TEXT_PAIR_H))
                    .justify(Justify::Center)
                    .gap(0.0)
                    .child(
                        El::text(
                            fit_text(&name, FS_EMPHASIS, text_w, false),
                            FS_EMPHASIS,
                            fg_text(),
                        )
                        .medium()
                        .size(Size::Fixed(text_w), Size::Fixed(LINE_H_BODY)),
                    )
                    .child(
                        El::text(fit_text(&detail, FS_SMALL, text_w, false), FS_SMALL, dim())
                            .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
                    ),
            )
            .child(catalog_pill(
                state,
                &format!("{kp}settings.mcp.mine.action.{server_name}"),
                &tr("settings_a.mcp.manage"),
                64.0,
                move |s| s.mcp_form_open(Some(&name)),
            )),
        move |s: &mut State| s.mcp_form_open(Some(&row_name)),
    )
}

/// The catalog entries of the chosen category that match the search.
fn catalog_servers(state: &State, mut list: El, grid: &Grid, query: &str) -> El {
    let kp = "";
    let view = state.settings_ui().mcp().catalog_view();
    let Grid {
        inner_w,
        cell_w,
        col_count,
        fit_rows,
    } = *grid;
    let (row_h, gap) = (ROW_H, GRID_GAP);
    let entries: Vec<&crate::state::McpCatalogEntry> = crate::state::MCP_CATALOG
        .iter()
        .filter(|entry| {
            (view == "all" || view == "custom" && false || entry.category == view)
                && (view != "custom")
                && (query.is_empty()
                    || entry.name.to_lowercase().contains(query)
                    || entry.line.to_lowercase().contains(query)
                    || entry.id.contains(query))
        })
        .collect();
    let caption = if view == "all" {
        tr("settings_a.mcp.caption_servers")
    } else if view == "coding" {
        tr("settings_a.mcp.cat_coding")
    } else if view == "chat" {
        tr("settings_a.mcp.cat_chat")
    } else if view == "monitoring" {
        tr("settings_a.mcp.cat_monitoring")
    } else if view == "docs" {
        tr("settings_a.mcp.cat_docs")
    } else {
        tr("settings_a.mcp.cat_more")
    };
    let show_custom = view == "custom"
        || (view == "all"
            && !query.is_empty()
            && tr("settings_a.mcp.custom_server")
                .to_lowercase()
                .contains(query));
    if view == "custom" {
        list = list.child(
            El::text(
                format!("{} · 1", tr("settings_a.mcp.chip_custom")),
                FS_CAPTION,
                dim(),
            )
            .semibold()
            .size(Size::Fixed(inner_w), Size::Fixed(LINE_H_SMALL)),
        );
        list = list.child(custom_server_row(state, inner_w));
    } else if entries.is_empty() && !show_custom {
        list = list.child(
            El::text(
                tr_args(
                    "settings_a.mcp.no_match",
                    &[("query", Arg::Str(query.trim()))],
                ),
                FS_EMPHASIS,
                dim(),
            )
            .size(Size::Fixed(inner_w), Size::Fixed(48.0)),
        );
    } else {
        list = list.child(
            El::text(
                format!("{} · {}", caption, entries.len() + usize::from(show_custom)),
                FS_CAPTION,
                dim(),
            )
            .semibold()
            .size(Size::Fixed(inner_w), Size::Fixed(LINE_H_SMALL)),
        );
        let max_items = fit_rows * col_count;
        let shown: Vec<_> = entries
            .iter()
            .take(max_items.saturating_sub(usize::from(show_custom)))
            .copied()
            .collect();
        for chunk in shown.chunks(col_count) {
            let mut row_el = row()
                .size(Size::Fixed(inner_w), Size::Fixed(row_h))
                .gap(gap);
            for entry in chunk {
                row_el = row_el.child(catalog_entry_row(
                    state,
                    kp,
                    entry,
                    cell_w,
                    "settings.mcp.catalog",
                ));
            }
            list = list.child(row_el);
        }
        if show_custom {
            list = list.child(custom_server_row(state, inner_w));
        }
    }
    list
}

/// The row that opens the form for a server outside the catalog.
fn custom_server_row(state: &State, inner_w: f32) -> El {
    let kp = "";
    let row_h = ROW_H;

    crate::view::widgets::press::Pressable::new(
        format!("{kp}settings.mcp.custom.row"),
        tr("settings_a.mcp.custom_server"),
    )
    .build(
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(row_h))
            .radius(RADIUS_MD)
            .align(Align::Center)
            .padding(Edges::xy(SPACE_MD, 0.0))
            .gap(SPACE_LG)
            .child(
                row()
                    .size(Size::Fixed(ROW_DETAIL_H), Size::Fixed(ROW_DETAIL_H))
                    .radius(RADIUS_MD)
                    .fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
                    .border(t().border, 1.0)
                    .center()
                    .child(El::icon(
                        crate::icons::svg(crate::icons::AppIcon::Link),
                        ICON_XL,
                        fg_body(),
                    )),
            )
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(TEXT_PAIR_H))
                    .justify(Justify::Center)
                    .gap(0.0)
                    .child(
                        El::text(tr("settings_a.mcp.custom_server"), FS_EMPHASIS, fg_text())
                            .medium()
                            .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY)),
                    )
                    .child(
                        El::text(tr("settings_a.mcp.custom_line"), FS_SMALL, dim())
                            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                    ),
            )
            .child(catalog_pill(
                state,
                &format!("{kp}settings.mcp.custom.add"),
                &tr("settings_a.mcp.add"),
                52.0,
                |s: &mut State| {
                    s.mcp_catalog_close();
                    s.mcp_form_open(None);
                },
            )),
        |s: &mut State| {
            s.mcp_catalog_close();
            s.mcp_form_open(None);
        },
    )
}
