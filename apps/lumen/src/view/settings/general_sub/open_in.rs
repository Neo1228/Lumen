//! The `Open in` sub-page: the app list, its menu and each app's details.

use crate::icons::{self, AppIcon};
use crate::state::SettingsField;
use crate::state::open_in::{self, OpenInApp};
use crate::view::prelude::*;
use crate::view::settings::fields::{control_fill, outline_button, text_field_sized};
use crate::view::settings::general_sub::{
    BUTTON_H, ICON_BUTTON, INPUT_H, PAD_Y, hint_block, hint_lines, hint_lines_for_error,
    icon_only_button,
};
use crate::view::settings::glyphs;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_FS_PX, DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{SettingsCols, anchored, settings_group_marker};
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    CONTROL_INNER, FS_BODY, FS_CAPTION, ICON_LG, ICON_MD, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD,
    RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, control_border, edges, fg_text, muted, wash,
};
use crate::view::widgets::{fixed_label, fixed_label_medium, is_hovered, spacer};

/// An app name over its command.
const OPEN_TEXT_H: f32 = LINE_H_BODY + SPACE_XS + LINE_H_SMALL;

/// A one-line glyph tile for an app: 28px, rounded, with a faint border.
fn app_tile(app: &OpenInApp) -> El {
    let svg = if open_in::preset_of(app).is_some() {
        crate::view::app_glyphs::open_in_glyph(&app.id)
    } else {
        glyphs::APP_WINDOW
    };
    row()
        .size(Size::Fixed(ICON_BUTTON), Size::Fixed(ICON_BUTTON))
        .radius(RADIUS_SM)
        .fill(crate::view::theme::over(
            wash(t().surface, 128),
            t().surface_raised,
        ))
        .border(
            crate::view::theme::over(wash(t().border, 128), t().surface_raised),
            1.0,
        )
        .center()
        .child(
            crate::view::brand_marks::mark_el(&app.id, ICON_LG, fg_text())
                .unwrap_or_else(|| El::icon(svg, ICON_LG, fg_text())),
        )
}

fn pill(text: &str, color: Color) -> El {
    crate::view::widgets::badge_pill(
        text,
        FS_CAPTION,
        true,
        color,
        Color::TRANSPARENT,
        Some((color, 1.0)),
        6.0,
        LINE_H_BODY,
        RADIUS_SM,
        None,
    )
}

pub(super) fn open_in_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let width = cols.content_w;
    let apps = state.open_in_apps();
    let editing = state.settings_ui().editing_app().map(str::to_owned);
    let default_id = state
        .open_in_default_for(&state.cwd().to_string_lossy())
        .map(|app| app.id);
    let at_limit = apps.len() >= open_in::MAX_APPS;
    let add_label = tr("Add app");
    let add_key = format!("{kp}settings.open-in.add");
    let add_hover = is_hovered(state, &add_key);
    let add_w = (text_width_px(&add_label, TITLE_FS_PX, true) + 20.0 + 14.0 + 6.0 + 2.0).ceil();
    let add = crate::view::widgets::press::Pressable::new(add_key, add_label.clone())
        .rest(if add_hover {
            t().selected
        } else {
            control_fill()
        })
        .build(
            row()
                .size(Size::Fixed(add_w), Size::Fixed(BUTTON_H))
                .border(
                    if add_hover {
                        t().ring
                    } else {
                        control_border()
                    },
                    1.0,
                )
                .radius(RADIUS_MD)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .align(Align::Center)
                .gap(SPACE_SM)
                .child(fixed_label_medium(
                    &add_label,
                    TITLE_FS_PX,
                    fg_text(),
                    LINE_H_BODY,
                ))
                .child(El::icon(
                    icons::svg(AppIcon::ChevronDown),
                    ICON_MD,
                    fg_text(),
                )),
            move |s: &mut State| {
                if !at_limit {
                    s.toggle_open_in_menu();
                }
            },
        );
    let desc = tr("Choose the programs a workspace can be opened in.");
    let head_text_w = (width - add_w - 12.0).max(120.0);
    let desc_lines = hint_lines(&desc, head_text_w);
    let head_h = TITLE_LINE_H_PX + desc_lines.len() as f32 * DESC_LINE_H_PX;
    let head = row()
        .size(
            Size::Grow(1.0),
            Size::Fixed(head_h.max(BUTTON_H) + PAD_Y * 2.0),
        )
        .padding(Edges::xy(0.0, PAD_Y))
        .gap(SPACE_LG)
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(head_h))
                .child(fixed_label_medium(
                    &tr("Open in apps"),
                    TITLE_FS_PX,
                    fg_text(),
                    TITLE_LINE_H_PX,
                ))
                .child(hint_block(&desc_lines, muted(), head_text_w)),
        )
        .child(add);
    let mut out = vec![
        settings_group_marker(""),
        anchored(state, kp, "open-in-apps", head),
    ];
    if state.settings_ui().open_in_menu_open() {
        let mut menu = col()
            .size(Size::Grow(1.0), Size::Fixed(0.0))
            .padding(edges(0.0, SPACE_MD, 0.0, SPACE_MD));
        let mut menu_h = 16.0;
        for preset in &open_in::PRESETS {
            let added = apps.iter().any(|app| app.id == preset.id);
            let present = state.open_in_detected(preset.id);
            let key = format!("{kp}settings.open-in.preset.{}", preset.id);
            let hovered = is_hovered(state, &key);
            let id = preset.id;
            let trailing = if added {
                tr("Added")
            } else if !present {
                tr("Not installed")
            } else {
                String::new()
            };
            let mut line = crate::view::widgets::press::Pressable::new(key, preset.label)
                .rest(if hovered && !added {
                    crate::view::widgets::ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
                        .radius(RADIUS_MD)
                        .padding(Edges::xy(SPACE_MD, 0.0))
                        .align(Align::Center)
                        .gap(SPACE_MD)
                        .child({
                            let tone = if added { muted() } else { fg_text() };
                            crate::view::brand_marks::mark_el(preset.id, ICON_MD, tone)
                                .unwrap_or_else(|| {
                                    El::icon(
                                        crate::view::app_glyphs::open_in_glyph(preset.id),
                                        ICON_MD,
                                        tone,
                                    )
                                })
                        })
                        .child(fixed_label(
                            preset.label,
                            TITLE_FS_PX,
                            if added { muted() } else { fg_text() },
                            LINE_H_BODY,
                        ))
                        .child(spacer()),
                    move |s: &mut State| s.add_open_in_preset(id),
                );
            if !trailing.is_empty() {
                line = line.child(fixed_label(&trailing, DESC_FS_PX, muted(), DESC_LINE_H_PX));
            }
            menu = menu.child(line);
            menu_h += BUTTON_H;
        }
        let key = format!("{kp}settings.open-in.custom");
        let hovered = is_hovered(state, &key);
        menu = menu.child(
            crate::view::widgets::press::Pressable::new(key, tr("Custom app"))
                .rest(if hovered {
                    crate::view::widgets::ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
                        .radius(RADIUS_MD)
                        .padding(Edges::xy(SPACE_MD, 0.0))
                        .align(Align::Center)
                        .gap(SPACE_MD)
                        .child(El::icon(icons::svg(AppIcon::Plus), ICON_MD, fg_text()))
                        .child(fixed_label(
                            &tr("Custom app"),
                            TITLE_FS_PX,
                            fg_text(),
                            LINE_H_BODY,
                        )),
                    |s: &mut State| s.add_open_in_custom(),
                ),
        );
        menu_h += BUTTON_H;
        out.push(menu.size(Size::Grow(1.0), Size::Fixed(menu_h)));
    }
    let total = apps.len();
    let draft = state.settings_ui().open_in_draft().map(str::to_owned);
    let mut shown: Vec<OpenInApp> = apps;
    if let Some(id) = &draft
        && !shown.iter().any(|app| &app.id == id)
    {
        shown.push(OpenInApp {
            id: id.clone(),
            label: String::new(),
            command: String::new(),
        });
    }
    for (index, app) in shown.iter().enumerate() {
        out.push(app_row(
            state,
            kp,
            app,
            index,
            total,
            editing.as_deref() == Some(app.id.as_str()),
            default_id.as_deref() == Some(app.id.as_str()),
            width,
        ));
    }
    if let Some(error) = state.settings_ui().pages_error() {
        let lines = hint_lines_for_error(error, width);
        let h = lines.len() as f32 * DESC_LINE_H_PX + PAD_Y * 2.0;
        out.push(
            col()
                .size(Size::Grow(1.0), Size::Fixed(h))
                .padding(edges(0.0, PAD_Y, 0.0, PAD_Y))
                .child(hint_block(&lines, t().danger, width)),
        );
    }
    out
}

#[allow(
    clippy::too_many_arguments,
    reason = "one argument per part of the row"
)]
fn app_row(
    state: &State,
    kp: &str,
    app: &OpenInApp,
    index: usize,
    total: usize,
    editing: bool,
    is_default: bool,
    width: f32,
) -> El {
    let id = app.id.clone();
    let present = open_in::complete(app) && state.open_in_available(app);
    let title = if app.label.trim().is_empty() {
        tr("New app")
    } else {
        app.label.clone()
    };
    let command = if app.command.trim().is_empty() {
        if open_in::preset_of(app).is_some() {
            tr("Opens with the system")
        } else {
            tr("Set command")
        }
    } else {
        app.command.clone()
    };
    let mut title_row = row()
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER))
        .align(Align::Center)
        .gap(SPACE_MD);
    title_row = title_row.child(fixed_label_medium(
        &title,
        TITLE_FS_PX,
        fg_text(),
        LINE_H_BODY,
    ));
    if is_default && total > 1 {
        title_row = title_row.child(pill(&tr("Default"), muted()));
    }
    if !present && open_in::complete(app) {
        title_row = title_row.child(pill(&tr("Not installed"), crate::view::theme::yellow()));
    }
    let edit_id = id.clone();
    let remove_id = id.clone();
    let edit = icon_only_button(
        state,
        format!("{kp}settings.open-in.edit.{id}"),
        &if editing {
            tr("Collapse app details")
        } else {
            tr("Edit app")
        },
        icons::svg(AppIcon::Pencil),
        false,
        move |s: &mut State| s.edit_open_in(&edit_id),
    );
    let remove = icon_only_button(
        state,
        format!("{kp}settings.open-in.remove.{id}"),
        &tr("Remove app"),
        glyphs::TRASH,
        true,
        move |s: &mut State| s.remove_open_in(&remove_id),
    );
    let top_h = 12.0 + ICON_BUTTON.max(OPEN_TEXT_H);
    let mut block = col()
        .size(Size::Grow(1.0), Size::Fixed(0.0))
        .padding(edges(0.0, SPACE_LG, 0.0, SPACE_LG));
    let mut height = 24.0 + ICON_BUTTON.max(OPEN_TEXT_H);
    let line = row()
        .size(Size::Grow(1.0), Size::Fixed(ICON_BUTTON.max(OPEN_TEXT_H)))
        .align(Align::Start)
        .gap(SPACE_LG)
        .child(app_tile(app))
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(OPEN_TEXT_H))
                .gap(SPACE_XS)
                .child(title_row)
                .child(
                    El::mono(
                        fit_text(&command, FS_CAPTION, (width - 140.0).max(60.0), false),
                        FS_CAPTION,
                        muted(),
                    )
                    .size(
                        Size::Fixed((width - 140.0).max(60.0)),
                        Size::Fixed(LINE_H_SMALL),
                    ),
                ),
        )
        .child(
            row()
                .size(
                    Size::Fixed(ICON_BUTTON * 2.0 + 4.0),
                    Size::Fixed(ICON_BUTTON),
                )
                .gap(SPACE_XS)
                .child(edit)
                .child(remove),
        );
    let _ = top_h;
    block = block.child(line);
    if editing {
        let preset = open_in::preset_of(app).is_some();
        let indent = 40.0;
        let inner_w = width - indent;
        let two = !preset && inner_w >= 420.0;
        let col_w = if two { (inner_w - 8.0) / 2.0 } else { inner_w };
        let label_field =
            |f: SettingsField, name: &str, hint: &str, placeholder: &str| -> (El, f32) {
                let mut c = col()
                    .size(Size::Fixed(col_w), Size::Fixed(0.0))
                    .gap(SPACE_XS);
                let mut h = LINE_H_SMALL + 4.0 + INPUT_H;
                c = c.child(fixed_label(&tr(name), FS_CAPTION, muted(), LINE_H_SMALL));
                c = c.child(text_field_sized(
                    state,
                    kp,
                    f,
                    placeholder,
                    col_w,
                    INPUT_H,
                    FS_BODY,
                ));
                if !hint.is_empty() {
                    c = c.child(fixed_label(&tr(hint), FS_CAPTION, muted(), LINE_H_SMALL));
                    h += SPACE_XS + LINE_H_SMALL;
                }
                (c.size(Size::Fixed(col_w), Size::Fixed(h)), h)
            };
        let (label_col, label_h) =
            label_field(SettingsField::OpenInLabel, "Menu label", "", "App name");
        let (cmd_col, cmd_h) = label_field(
            SettingsField::OpenInCommand,
            "Terminal command",
            "What you would type in a shell to start this app.",
            "cursor",
        );
        let mut fields = col()
            .size(Size::Fixed(inner_w), Size::Fixed(0.0))
            .gap(SPACE_MD);
        let fields_h;
        if preset {
            fields = fields.child(cmd_col);
            fields_h = cmd_h;
        } else if two {
            fields = fields.child(
                row()
                    .size(Size::Fixed(inner_w), Size::Fixed(label_h.max(cmd_h)))
                    .gap(SPACE_MD)
                    .align(Align::Start)
                    .child(label_col)
                    .child(cmd_col),
            );
            fields_h = label_h.max(cmd_h);
        } else {
            fields = fields.child(label_col).child(cmd_col);
            fields_h = label_h + 8.0 + cmd_h;
        }
        let fields = fields.size(Size::Fixed(inner_w), Size::Fixed(fields_h));
        // Default and order controls.
        let mut buttons = row()
            .size(Size::Fixed(inner_w), Size::Fixed(ICON_BUTTON))
            .gap(SPACE_SM);
        let default_id = id.clone();
        let mut widths = 0.0;
        let make_label = if is_default {
            tr("Default app")
        } else {
            tr("Make default")
        };
        let make_w = (text_width_px(&make_label, TITLE_FS_PX, true) + 32.0).ceil();
        widths += make_w;
        buttons = buttons.child(
            outline_button(
                state,
                &make_label,
                &format!("{kp}settings.open-in.default.{id}"),
                make_w,
            )
            .on_press(move |s: &mut State| s.set_open_in_default(&default_id)),
        );
        if index > 0 && index < total {
            let up_id = id.clone();
            buttons = buttons.child(icon_only_button(
                state,
                format!("{kp}settings.open-in.up.{id}"),
                &tr("Move up"),
                glyphs::ARROW_UP,
                false,
                move |s: &mut State| s.move_open_in(&up_id, -1),
            ));
        }
        if index + 1 < total {
            let down_id = id.clone();
            buttons = buttons.child(icon_only_button(
                state,
                format!("{kp}settings.open-in.down.{id}"),
                &tr("Move down"),
                glyphs::ARROW_DOWN,
                false,
                move |s: &mut State| s.move_open_in(&down_id, 1),
            ));
        }
        let _ = widths;
        let panel = col()
            .size(
                Size::Fixed(inner_w),
                Size::Fixed(fields_h + 8.0 + ICON_BUTTON),
            )
            .gap(SPACE_MD)
            .child(fields)
            .child(buttons);
        height += 12.0 + fields_h + 8.0 + ICON_BUTTON;
        block = block.child(
            row()
                .size(
                    Size::Grow(1.0),
                    Size::Fixed(fields_h + 8.0 + ICON_BUTTON + 12.0),
                )
                .padding(edges(indent, SPACE_LG, 0.0, 0.0))
                .child(panel),
        );
    }
    anchored(
        state,
        kp,
        &format!("open-in-app-{id}"),
        block.size(Size::Grow(1.0), Size::Fixed(height)),
    )
}
