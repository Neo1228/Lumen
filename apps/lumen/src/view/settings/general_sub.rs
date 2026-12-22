//! The General pane's sub-pages (`Workspace folder`, `Worktrees from other tools`, `Open in`,
//! `Editor and diffs`): the page title with its round back button, and the rows of each page.

use crate::state::open_in::{self, OpenInApp};
use crate::state::worktree_sources::BUILT_IN;
use crate::view::theme::{ICON_LG, ICON_MD, RADIUS_MD, RADIUS_SM};
use crate::view::widgets::controls::IconButtonSpec;

use crate::icons::{self, AppIcon};
use crate::state::{SettingsField, SettingsSub};
use crate::view::prelude::*;
use crate::view::settings::fields::{control_fill, outline_button, text_field_sized};
use crate::view::settings::glyphs;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{
    DESC_FS_PX, DESC_LINE_H_PX, PAGE_TITLE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX,
};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_group_marker, settings_group_marker_desc, settings_switch_row,
};
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{FS_SMALL, control_border, divider, edges, fg_text, muted, wash};
use crate::view::widgets::{
    blank, fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered, spacer,
    switch_control_with,
};

/// Round back button beside the sub-page title (`size-8 rounded-full bg-accent`).
const BACK_D: f32 = 32.0;
/// `h-9` input of a sub-page row.
const INPUT_H: f32 = 36.0;
/// Height of a `size-8` outline button and of a list row's ghost button.
const BUTTON_H: f32 = 32.0;
const ICON_BUTTON: f32 = 28.0;
/// Pane rows' `py-[9px]`.
const PAD_Y: f32 = 9.0;

/// The title row of a sub-page: the round back button, then the page title.
pub(super) fn sub_title(state: &State, kp: &str, sub: SettingsSub) -> El {
    let key = format!("{kp}settings.sub.back");
    let hovered = is_hovered(state, &key);
    let title = tr(sub.title());
    row()
        .size(Size::Grow(1.0), Size::Fixed(BACK_D))
        .align(Align::Center)
        .gap(8.0)
        .child(crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(&key, &tr("Back"), icons::svg(AppIcon::ArrowLeft))
                .size(BACK_D)
                .icon_size(ICON_LG)
                .ink(fg_text())
                .fill(if hovered {
                    crate::theme_tokens::mix(t().accent, fg_text(), 90.0)
                } else {
                    t().accent
                })
                .radius(BACK_D / 2.0),
            |s: &mut State| s.settings_close_sub(),
        ))
        .child(
            row()
                .key(format!("{kp}settings.title"))
                .heading(1)
                .label(title.clone())
                .size(Size::Grow(1.0), Size::Fixed(PAGE_TITLE_H_PX))
                .align(Align::Center)
                .child(fixed_label_semibold(
                    &title,
                    24.0,
                    fg_text(),
                    PAGE_TITLE_H_PX,
                )),
        )
}

/// The rows of `sub`, grouped by markers (an untitled marker draws a card with no heading).
pub(super) fn sub_rows(state: &State, sub: SettingsSub, cols: SettingsCols, kp: &str) -> Vec<El> {
    match sub {
        SettingsSub::WorkspaceFolder => folder_rows(state, cols, kp),
        SettingsSub::Worktrees => worktree_rows(state, cols, kp),
        SettingsSub::OpenIn => open_in_rows(state, cols, kp),
        SettingsSub::EditorDiffs => crate::view::settings::agent::editor_rows(state, cols, kp),
    }
}

fn hint_lines(text: &str, width: f32) -> Vec<String> {
    wrap_to_width(text, DESC_FS_PX, width, false)
}

fn hint_block(lines: &[String], color: Color, width: f32) -> El {
    let mut block = col().size(
        Size::Fixed(width),
        Size::Fixed(lines.len() as f32 * DESC_LINE_H_PX),
    );
    for line in lines {
        block = block.child(El::text(line.clone(), DESC_FS_PX, color).size(
            Size::Fixed(text_width_px(line, DESC_FS_PX, false) + 1.0),
            Size::Fixed(DESC_LINE_H_PX),
        ));
    }
    block
}

/// An outline button with a leading icon and a label (`Browse`).
fn icon_button(
    state: &State,
    key: String,
    svg: &'static str,
    label: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    let hovered = is_hovered(state, &key);
    let label_w = text_width_px(label, TITLE_FS_PX, true) + 1.0;
    let width = (2.0 + 20.0 + 14.0 + 6.0 + label_w).ceil();
    let el = crate::view::widgets::press::Pressable::new(key, label)
        .rest(if hovered { t().accent } else { control_fill() })
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
                .border(if hovered { t().ring } else { control_border() }, 1.0)
                .radius(RADIUS_MD)
                .padding(Edges::xy(10.0, 0.0))
                .align(Align::Center)
                .gap(6.0)
                .child(El::icon(svg, ICON_MD, fg_text()))
                .child(fixed_label_medium(label, TITLE_FS_PX, fg_text(), 20.0)),
            on_press,
        );
    (el, width)
}

fn folder_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let width = cols.content_w;
    let browse_label = tr("Browse");
    let (browse, browse_w) = icon_button(
        state,
        format!("{kp}settings.workspace.browse"),
        icons::svg(AppIcon::FolderOpen),
        &browse_label,
        |s: &mut State| s.pick_settings_folder(SettingsField::WorkspaceDir),
    );
    let field_w = (width - browse_w - 8.0).max(120.0);
    let hint = tr(
        "Use a relative path like .lumen/worktrees per project or an absolute path for a shared folder. Leave it empty to put each worktree next to its repository.",
    );
    let hint_lines = hint_lines(&hint, width);
    let error = state
        .settings_ui()
        .pages_error()
        .map(|text| hint_lines_for_error(text, width));
    let mut height = PAD_Y * 2.0
        + TITLE_LINE_H_PX
        + 8.0
        + INPUT_H
        + 8.0
        + hint_lines.len() as f32 * DESC_LINE_H_PX;
    let mut block = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(0.0, PAD_Y, 0.0, PAD_Y))
        .gap(8.0)
        .child(fixed_label_medium(
            &tr("Workspace directory"),
            TITLE_FS_PX,
            fg_text(),
            TITLE_LINE_H_PX,
        ))
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(INPUT_H))
                .gap(8.0)
                .child(text_field_sized(
                    state,
                    kp,
                    SettingsField::WorkspaceDir,
                    "Next to the repository",
                    field_w,
                    INPUT_H,
                    14.0,
                ))
                .child(browse),
        )
        .child(hint_block(&hint_lines, muted(), width));
    if let Some(lines) = error {
        let extra = 4.0 + lines.len() as f32 * DESC_LINE_H_PX;
        height += extra;
        block = block
            .size(Size::Grow(1.0), Size::Fixed(height))
            .child(hint_block(&lines, t().destructive, width));
    }
    let nest_on = state.nest_workspaces();
    vec![
        settings_group_marker(""),
        anchored(state, kp, "workspace-folder", block),
        anchored(
            state,
            kp,
            "workspace-nesting",
            settings_switch_row(
                state,
                cols,
                "Folder per project",
                "Create workspaces inside a repo-named subfolder (an absolute folder only).",
                nest_on,
                &format!("{kp}settings.workspace.nest"),
                State::set_nest_workspaces,
            ),
        ),
    ]
}

fn hint_lines_for_error(text: &str, width: f32) -> Vec<String> {
    hint_lines(&tr(text), width)
}

/// One entry of the sources box: title over subtitle on the left, `trailing` on the right.
fn source_row(title: &str, subtitle: &str, mono: bool, width: f32, trailing: Vec<El>) -> El {
    let mut controls = row().align(Align::Center).gap(8.0);
    let mut controls_w = 8.0 * trailing.len().saturating_sub(1) as f32;
    for control in &trailing {
        if let Size::Fixed(w) = control.style.width {
            controls_w += w;
        }
    }
    controls = controls.size(
        Size::Fixed(controls_w),
        Size::Fixed(TITLE_LINE_H_PX + DESC_LINE_H_PX),
    );
    for control in trailing {
        controls = controls.child(control);
    }
    let text_w = (width - controls_w - 16.0).max(60.0);
    let sub: El = if mono {
        El::mono(
            fit_text(subtitle, DESC_FS_PX, text_w, false),
            FS_SMALL,
            muted(),
        )
        .size(Size::Fixed(text_w), Size::Fixed(DESC_LINE_H_PX))
    } else {
        fixed_label(
            &fit_text(subtitle, DESC_FS_PX, text_w, false),
            DESC_FS_PX,
            muted(),
            DESC_LINE_H_PX,
        )
    };
    row()
        .size(
            Size::Fixed(width),
            Size::Fixed(PAD_Y * 2.0 + TITLE_LINE_H_PX + DESC_LINE_H_PX),
        )
        .padding(Edges::xy(10.0, PAD_Y))
        .align(Align::Center)
        .child(
            col()
                .size(
                    Size::Grow(1.0),
                    Size::Fixed(TITLE_LINE_H_PX + DESC_LINE_H_PX),
                )
                .child(fixed_label_medium(
                    &fit_text(title, TITLE_FS_PX, text_w, true),
                    TITLE_FS_PX,
                    fg_text(),
                    TITLE_LINE_H_PX,
                ))
                .child(sub),
        )
        .child(spacer())
        .child(controls)
}

fn icon_only_button(
    state: &State,
    key: String,
    label: &str,
    svg: &'static str,
    danger: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &key);
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(&key, label, svg)
            .size(ICON_BUTTON)
            .icon_size(ICON_MD)
            .ink(if hovered && danger {
                t().destructive
            } else if hovered {
                fg_text()
            } else {
                muted()
            })
            .fill(if hovered {
                crate::view::widgets::ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_MD),
        on_press,
    )
}

fn worktree_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let width = cols.content_w;
    let box_w = width;
    let inner_w = box_w - 2.0;
    let visibility = state.worktree_visibility();
    let mut entries: Vec<El> = Vec::new();
    for source in BUILT_IN {
        let on = visibility.built_in_shown(source.id);
        let id = source.id;
        let switch = switch_control_with(
            state,
            &format!("{kp}settings.worktrees.built-in.{id}"),
            source.label,
            on,
            move |s: &mut State, on| s.set_worktree_built_in_shown(id, on),
        );
        entries.push(source_row(
            source.label,
            &format!("{}/*", source.folder),
            true,
            inner_w,
            vec![switch],
        ));
    }
    for custom in &visibility.custom {
        let id = custom.id.clone();
        let remove_id = id.clone();
        let switch = switch_control_with(
            state,
            &format!("{kp}settings.worktrees.custom.{id}"),
            &custom.root,
            custom.shown,
            move |s: &mut State, on| s.set_worktree_custom_shown(&id, on),
        );
        let remove = icon_only_button(
            state,
            format!("{kp}settings.worktrees.remove.{}", custom.id),
            &tr("Remove folder"),
            glyphs::TRASH,
            true,
            move |s: &mut State| s.remove_worktree_source(&remove_id),
        );
        entries.push(source_row(
            &custom.root,
            &format!("{}/*", custom.root.trim_end_matches('/')),
            true,
            inner_w,
            vec![remove, switch],
        ));
    }
    let other = switch_control_with(
        state,
        &format!("{kp}settings.worktrees.other"),
        &tr("Other locations"),
        visibility.other_shown,
        |s: &mut State, on| s.set_worktree_other_shown(on),
    );
    entries.push(source_row(
        &tr("Other locations"),
        &tr("Outside listed sources"),
        false,
        inner_w,
        vec![other],
    ));
    let mut list = col()
        .size(Size::Fixed(box_w), Size::Fixed(0.0))
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .clip();
    let mut list_h = 2.0;
    for (index, entry) in entries.into_iter().enumerate() {
        if index > 0 {
            list = list.child(crate::view::widgets::hairline(divider(), 1.0));
            list_h += 1.0;
        }
        if let Size::Fixed(h) = entry.style.height {
            list_h += h;
        }
        list = list.child(entry);
    }
    // `Add folder…` sits at the foot of the box.
    let add_label = tr("Add folder…");
    let add_w = (text_width_px(&add_label, TITLE_FS_PX, true) + 24.0).ceil();
    let add_key = format!("{kp}settings.worktrees.add");
    let add_hover = is_hovered(state, &add_key);
    list = list.child(
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(BUTTON_H))
            .child(
                crate::view::widgets::press::Pressable::new(add_key, add_label.clone())
                    .rest(if add_hover {
                        crate::view::widgets::ghost_hover_fill()
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .size(Size::Fixed(add_w), Size::Fixed(BUTTON_H))
                            .radius(RADIUS_MD)
                            .padding(Edges::xy(12.0, 0.0))
                            .align(Align::Center)
                            .child(fixed_label_medium(&add_label, TITLE_FS_PX, fg_text(), 20.0)),
                        |s: &mut State| s.pick_settings_folder(SettingsField::WorktreeRoot),
                    ),
            ),
    );
    list_h += BUTTON_H;
    let mut extra: Vec<El> = Vec::new();
    let mut extra_h = 0.0;
    if !state.folder_chooser_available() {
        // No native chooser here: type the folder instead.
        let add_btn_label = tr("Add");
        let add_btn_w = (text_width_px(&add_btn_label, TITLE_FS_PX, true) + 32.0).ceil();
        extra.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(INPUT_H))
                .gap(8.0)
                .child(text_field_sized(
                    state,
                    kp,
                    SettingsField::WorktreeRoot,
                    "/absolute/folder",
                    width - add_btn_w - 8.0,
                    INPUT_H,
                    14.0,
                ))
                .child(
                    outline_button(
                        state,
                        &add_btn_label,
                        &format!("{kp}settings.worktrees.add-typed"),
                        add_btn_w,
                    )
                    .on_press(|s: &mut State| s.add_worktree_source_from_field()),
                ),
        );
        extra_h += 8.0 + INPUT_H;
    }
    let error = state
        .settings_ui()
        .pages_error()
        .map(|text| hint_lines_for_error(text, width));
    if let Some(lines) = &error {
        extra.push(hint_block(lines, t().destructive, width));
        extra_h += 8.0 + lines.len() as f32 * DESC_LINE_H_PX;
    }
    let intro = tr("Shown sources include current and future worktrees in the sidebar.");
    let intro_lines = hint_lines(&intro, width);
    let height = 13.0
        + TITLE_LINE_H_PX
        + intro_lines.len() as f32 * DESC_LINE_H_PX
        + 8.0
        + list_h
        + extra_h
        + 12.0;
    let mut block = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(0.0, 13.0, 0.0, 12.0))
        .child(fixed_label_medium(
            &tr("Sources"),
            TITLE_FS_PX,
            fg_text(),
            TITLE_LINE_H_PX,
        ))
        .child(hint_block(&intro_lines, muted(), width))
        .child(blank(8.0))
        .child(list.size(Size::Fixed(box_w), Size::Fixed(list_h)));
    for item in extra {
        block = block.child(blank(8.0)).child(item);
    }
    let mut out = vec![
        settings_group_marker(""),
        anchored(state, kp, "external-worktrees", block),
    ];
    let hidden = state.hidden_worktrees();
    if !hidden.is_empty() {
        out.push(settings_group_marker_desc(
            "Hidden worktrees",
            "Worktrees hidden from the sidebar. Show one to bring it back.",
        ));
        for (index, item) in hidden.iter().enumerate().take(50) {
            let path = item.path.clone();
            let name = if item.branch.is_empty() {
                std::path::Path::new(&item.path)
                    .file_name()
                    .map_or_else(|| item.path.clone(), |n| n.to_string_lossy().into_owned())
            } else {
                item.branch.clone()
            };
            let show = outline_button(
                state,
                &tr("Show"),
                &format!("{kp}settings.worktrees.show.{index}"),
                64.0,
            )
            .on_press(move |s: &mut State| s.show_hidden_worktree_source(&path));
            out.push(source_row(
                &name,
                &format!("{} · {}", item.source, item.path),
                false,
                width,
                vec![show],
            ));
        }
    }
    out
}

/// A one-line glyph tile for an app (28px, `rounded-md border border-border/50`).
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
            wash(t().background, 128),
            t().card,
        ))
        .border(
            crate::view::theme::over(wash(t().border, 128), t().card),
            1.0,
        )
        .center()
        .child(El::icon(svg, ICON_LG, fg_text()))
}

fn pill(text: &str, color: Color) -> El {
    crate::view::widgets::badge_pill(
        text,
        11.0,
        true,
        color,
        Color::TRANSPARENT,
        Some((color, 1.0)),
        6.0,
        18.0,
        6.0,
        None,
    )
}

fn open_in_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
            t().accent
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
                .padding(Edges::xy(10.0, 0.0))
                .align(Align::Center)
                .gap(6.0)
                .child(fixed_label_medium(&add_label, TITLE_FS_PX, fg_text(), 20.0))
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
    let desc = tr("Choose apps for the workspace’s Open in menu.");
    let head_text_w = (width - add_w - 12.0).max(120.0);
    let desc_lines = hint_lines(&desc, head_text_w);
    let head_h = TITLE_LINE_H_PX + desc_lines.len() as f32 * DESC_LINE_H_PX;
    let head = row()
        .size(
            Size::Grow(1.0),
            Size::Fixed(head_h.max(BUTTON_H) + PAD_Y * 2.0),
        )
        .padding(Edges::xy(0.0, PAD_Y))
        .gap(12.0)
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
            .padding(edges(0.0, 8.0, 0.0, 8.0));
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
                        .padding(Edges::xy(8.0, 0.0))
                        .align(Align::Center)
                        .gap(8.0)
                        .child(El::icon(
                            crate::view::app_glyphs::open_in_glyph(preset.id),
                            ICON_MD,
                            if added { muted() } else { fg_text() },
                        ))
                        .child(fixed_label(
                            preset.label,
                            TITLE_FS_PX,
                            if added { muted() } else { fg_text() },
                            20.0,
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
                        .padding(Edges::xy(8.0, 0.0))
                        .align(Align::Center)
                        .gap(8.0)
                        .child(El::icon(icons::svg(AppIcon::Plus), ICON_MD, fg_text()))
                        .child(fixed_label(&tr("Custom app"), TITLE_FS_PX, fg_text(), 20.0)),
                    |s: &mut State| s.add_open_in_custom(),
                ),
        );
        menu_h += BUTTON_H;
        out.push(menu.size(Size::Grow(1.0), Size::Fixed(menu_h)));
    }
    let total = apps.len();
    let draft = state.settings_ui().open_in_draft().map(str::to_owned);
    let mut shown: Vec<OpenInApp> = apps.clone();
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
                .child(hint_block(&lines, t().destructive, width)),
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
        .size(Size::Grow(1.0), Size::Fixed(20.0))
        .align(Align::Center)
        .gap(8.0);
    title_row = title_row.child(fixed_label_medium(&title, TITLE_FS_PX, fg_text(), 20.0));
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
    let top_h = 12.0 + ICON_BUTTON.max(20.0 + 4.0 + 15.0);
    let mut block = col()
        .size(Size::Grow(1.0), Size::Fixed(0.0))
        .padding(edges(0.0, 12.0, 0.0, 12.0));
    let mut height = 24.0 + ICON_BUTTON.max(39.0);
    let line = row()
        .size(Size::Grow(1.0), Size::Fixed(ICON_BUTTON.max(39.0)))
        .align(Align::Start)
        .gap(12.0)
        .child(app_tile(app))
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(39.0))
                .gap(4.0)
                .child(title_row)
                .child(
                    El::mono(
                        fit_text(&command, 11.0, (width - 140.0).max(60.0), false),
                        11.0,
                        muted(),
                    )
                    .size(Size::Fixed((width - 140.0).max(60.0)), Size::Fixed(15.0)),
                ),
        )
        .child(
            row()
                .size(
                    Size::Fixed(ICON_BUTTON * 2.0 + 4.0),
                    Size::Fixed(ICON_BUTTON),
                )
                .gap(4.0)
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
                let mut c = col().size(Size::Fixed(col_w), Size::Fixed(0.0)).gap(4.0);
                let mut h = 15.0 + 4.0 + INPUT_H;
                c = c.child(fixed_label(&tr(name), 11.0, muted(), 15.0));
                c = c.child(text_field_sized(
                    state,
                    kp,
                    f,
                    placeholder,
                    col_w,
                    INPUT_H,
                    14.0,
                ));
                if !hint.is_empty() {
                    c = c.child(fixed_label(&tr(hint), 11.0, muted(), 15.0));
                    h += 4.0 + 15.0;
                }
                (c.size(Size::Fixed(col_w), Size::Fixed(h)), h)
            };
        let (label_col, label_h) =
            label_field(SettingsField::OpenInLabel, "Menu label", "", "App name");
        let (cmd_col, cmd_h) = label_field(
            SettingsField::OpenInCommand,
            "Terminal command",
            "Command to open this app from a terminal.",
            "cursor",
        );
        let mut fields = col().size(Size::Fixed(inner_w), Size::Fixed(0.0)).gap(8.0);
        let fields_h;
        if preset {
            fields = fields.child(cmd_col);
            fields_h = cmd_h;
        } else if two {
            fields = fields.child(
                row()
                    .size(Size::Fixed(inner_w), Size::Fixed(label_h.max(cmd_h)))
                    .gap(8.0)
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
            .gap(6.0);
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
            .gap(8.0)
            .child(fields)
            .child(buttons);
        height += 12.0 + fields_h + 8.0 + ICON_BUTTON;
        block = block.child(
            row()
                .size(
                    Size::Grow(1.0),
                    Size::Fixed(fields_h + 8.0 + ICON_BUTTON + 12.0),
                )
                .padding(edges(indent, 12.0, 0.0, 0.0))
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
