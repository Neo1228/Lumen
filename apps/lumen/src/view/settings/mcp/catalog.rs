//! The MCP server catalog overlay.

use super::*;
use crate::theme_tokens::SPACE_XS_PLUS;
use crate::view::theme::{SPACE_4XL, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};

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
            12.0,
            true,
            fg_body(),
            if hovered {
                crate::theme_tokens::fg_u8(ALPHA_TINT)
            } else {
                crate::theme_tokens::fg_u8(ALPHA_SOFT)
            },
            None,
            10.0,
            26.0,
            13.0,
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
            13.0,
            true,
            if selected { t().background } else { fg_body() },
            if selected {
                t().foreground
            } else if hovered {
                t().accent
            } else {
                crate::theme_tokens::fg_u8(ALPHA_SOFT)
            },
            None,
            12.0,
            28.0,
            14.0,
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
            .gap(SPACE_XL)
            .child(
                row()
                    .size(Size::Fixed(40.0), Size::Fixed(40.0))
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
                    .size(Size::Fixed(text_w), Size::Fixed(36.0))
                    .justify(Justify::Center)
                    .gap(0.0)
                    .child(
                        El::text(fit_text(entry.name, 14.0, text_w, false), FS_MD, fg_text())
                            .medium()
                            .size(Size::Fixed(text_w), Size::Fixed(20.0)),
                    )
                    .child(
                        El::text(
                            fit_text(&tr(entry.line), 12.0, text_w, false),
                            FS_SMALL,
                            dim(),
                        )
                        .size(Size::Fixed(text_w), Size::Fixed(16.0)),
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
    let header = row()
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
            El::text(tr("settings_a.mcp.add_title"), FS_XL, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(24.0)),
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
                el.size(Size::Fixed(78.0), Size::Fixed(28.0))
                    .radius(RADIUS_MD)
                    .fill(if selected {
                        t().accent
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
        ));
    let custom_w = 152.0;
    let search_w = (inner_w - custom_w - 8.0).max(160.0);
    let search = row()
        .size(Size::Fixed(panel_w), Size::Fixed(52.0))
        .align(Align::Center)
        .padding(Edges::xy(SPACE_4XL, 0.0))
        .gap(SPACE_MD)
        .child(crate::view::settings::fields::search_field(
            state,
            kp,
            SettingsField::McpCatalogSearch,
            "settings_a.mcp.search_servers",
            search_w,
            36.0,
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
        );
    // Chips: wrap onto another row when the panel is narrow.
    let view = ui.catalog_view().to_owned();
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
        let w = (crate::view::text::text_width_px(&label, 13.0, true) + 24.0).ceil();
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
        .padding(Edges::xy(SPACE_4XL, SPACE_XS_PLUS))
        .gap(SPACE_SM);
    for chip_row in chip_rows {
        chips = chips.child(
            row()
                .size(Size::Fixed(chip_inner), Size::Fixed(28.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .children(chip_row),
        );
    }
    // List contents.
    let query = state
        .settings_ui()
        .text(SettingsField::McpCatalogSearch)
        .trim()
        .to_lowercase();
    let list_h = panel_h - 64.0 - 52.0 - chips_h - 8.0;
    let col_count = if panel_w >= 700.0 { 2 } else { 1 };
    let gap = 16.0;
    let cell_w = ((inner_w - gap * (col_count - 1) as f32) / col_count as f32).floor();
    let row_h = 60.0;
    let fit_rows = ((list_h - 4.0 - 12.0 - 26.0 + 8.0) / (row_h + 8.0))
        .floor()
        .max(1.0) as usize;
    let mut list = col()
        .size(Size::Fixed(panel_w), Size::Fixed(list_h))
        .padding(Edges {
            left: 24.0,
            top: 4.0,
            right: 24.0,
            bottom: 12.0,
        })
        .gap(SPACE_MD)
        .clip();
    let mut rendered = 0usize;
    if view == "mine" {
        list = list.child(
            El::text(
                format!(
                    "{} · {}",
                    tr("settings_a.mcp.added_caption"),
                    ui.entries().len()
                ),
                FS_TINY,
                dim(),
            )
            .semibold()
            .size(Size::Fixed(inner_w), Size::Fixed(18.0)),
        );
        let servers: Vec<_> = ui
            .entries()
            .iter()
            .filter(|server| {
                query.is_empty()
                    || server.name.to_lowercase().contains(&query)
                    || server.target.to_lowercase().contains(&query)
            })
            .take(fit_rows * col_count)
            .collect();
        if servers.is_empty() {
            list = list.child(
                El::text(tr("settings_a.mcp.no_added"), FS_BODY, dim())
                    .size(Size::Fixed(inner_w), Size::Fixed(24.0)),
            );
        } else {
            for chunk in servers.chunks(col_count) {
                let mut row_el = row()
                    .size(Size::Fixed(inner_w), Size::Fixed(row_h))
                    .gap(gap);
                for server in chunk {
                    let name = server.name.clone();
                    let row_name = server.name.clone();
                    let detail = server.target.clone();
                    let key = format!("{kp}settings.mcp.mine.row.{}", server.name);
                    let hovered = crate::view::widgets::is_hovered(state, &key);
                    let text_w = (cell_w - 16.0 - 40.0 - 12.0 - 64.0 - 8.0).max(60.0);
                    row_el = row_el.child(
                        crate::view::widgets::press::Pressable::new(key, name.clone()).build(
                            row()
                                .size(Size::Fixed(cell_w), Size::Fixed(row_h))
                                .radius(RADIUS_MD)
                                .then_if(hovered, |el| {
                                    el.fill(crate::theme_tokens::fg_u8(ALPHA_FAINT))
                                })
                                .align(Align::Center)
                                .padding(Edges::xy(SPACE_MD, 0.0))
                                .gap(SPACE_XL)
                                .child(
                                    row()
                                        .size(Size::Fixed(40.0), Size::Fixed(40.0))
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
                                        .size(Size::Fixed(text_w), Size::Fixed(38.0))
                                        .justify(Justify::Center)
                                        .gap(0.0)
                                        .child(
                                            El::text(
                                                fit_text(&name, 14.0, text_w, false),
                                                FS_MD,
                                                fg_text(),
                                            )
                                            .medium()
                                            .size(Size::Fixed(text_w), Size::Fixed(20.0)),
                                        )
                                        .child(
                                            El::text(
                                                fit_text(&detail, 12.0, text_w, false),
                                                FS_SMALL,
                                                dim(),
                                            )
                                            .size(Size::Fixed(text_w), Size::Fixed(16.0)),
                                        ),
                                )
                                .child(catalog_pill(
                                    state,
                                    &format!("{kp}settings.mcp.mine.action.{}", server.name),
                                    &tr("settings_a.mcp.manage"),
                                    64.0,
                                    move |s| s.mcp_form_open(Some(&name)),
                                )),
                            move |s: &mut State| s.mcp_form_open(Some(&row_name)),
                        ),
                    );
                }
                list = list.child(row_el);
            }
        }
    } else {
        let entries: Vec<&crate::state::McpCatalogEntry> = crate::state::MCP_CATALOG
            .iter()
            .filter(|entry| {
                (view == "all" || view == "custom" && false || entry.category == view)
                    && (view != "custom")
                    && (query.is_empty()
                        || entry.name.to_lowercase().contains(&query)
                        || entry.line.to_lowercase().contains(&query)
                        || entry.id.contains(&query))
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
                    .contains(&query));
        if view == "custom" {
            list = list.child(
                El::text(
                    format!("{} · 1", tr("settings_a.mcp.chip_custom")),
                    FS_TINY,
                    dim(),
                )
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(18.0)),
            );
            list = list.child(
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
                        .gap(SPACE_XL)
                        .child(
                            row()
                                .size(Size::Fixed(40.0), Size::Fixed(40.0))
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
                                .size(Size::Grow(1.0), Size::Fixed(36.0))
                                .justify(Justify::Center)
                                .gap(0.0)
                                .child(
                                    El::text(tr("settings_a.mcp.custom_server"), FS_MD, fg_text())
                                        .medium()
                                        .size(Size::Grow(1.0), Size::Fixed(20.0)),
                                )
                                .child(
                                    El::text(tr("settings_a.mcp.custom_line"), FS_SMALL, dim())
                                        .size(Size::Grow(1.0), Size::Fixed(16.0)),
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
                ),
            );
        } else if entries.is_empty() && !show_custom {
            list = list.child(
                El::text(
                    tr_args(
                        "settings_a.mcp.no_match",
                        &[("query", Arg::Str(query.trim()))],
                    ),
                    FS_MD,
                    dim(),
                )
                .size(Size::Fixed(inner_w), Size::Fixed(48.0)),
            );
        } else {
            list = list.child(
                El::text(
                    format!("{} · {}", caption, entries.len() + usize::from(show_custom)),
                    FS_TINY,
                    dim(),
                )
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(18.0)),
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
                rendered += 1;
                let _ = rendered;
                list = list.child(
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
                            .gap(SPACE_XL)
                            .child(
                                row()
                                    .size(Size::Fixed(40.0), Size::Fixed(40.0))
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
                                    .size(Size::Grow(1.0), Size::Fixed(36.0))
                                    .justify(Justify::Center)
                                    .gap(SPACE_XS)
                                    .child(
                                        El::text(
                                            tr("settings_a.mcp.custom_server"),
                                            FS_MD,
                                            fg_text(),
                                        )
                                        .medium()
                                        .size(Size::Grow(1.0), Size::Fixed(20.0)),
                                    )
                                    .child(
                                        El::text(tr("settings_a.mcp.custom_line"), FS_SMALL, dim())
                                            .size(Size::Grow(1.0), Size::Fixed(16.0)),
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
                    ),
                );
            }
        }
    }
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
