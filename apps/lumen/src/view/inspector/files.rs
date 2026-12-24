//! Explorer part of the inspector: header, path row and the windowed file tree.

use super::fit_path::fit_middle;
use crate::icons::{self, AppIcon};
use crate::state::{FileInlineView, FileTreeEntry, GitMark, InlineMode};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::ICON_SM;
use crate::view::theme::RADIUS_XXS;
use crate::view::theme::{
    FS_LABEL, FS_SMALL, RADIUS_MD, RADIUS_SM, blue, edges, fg_text, green, muted, red,
    sidebar_surface, wash, yellow,
};
use crate::view::widgets::{
    ScrollThumb, fixed_label, fixed_label_medium, icon_button, is_hovered, scroll_thumb, spacer,
    thumb_len,
};

pub(in crate::view) fn inspector_files_header(state: &State, width: f32) -> El {
    let controls_inset = if cfg!(not(target_os = "macos")) {
        crate::view::theme::WINDOW_CONTROLS_W
    } else {
        0.0
    };
    // What the strip leaves the tabs: both insets, a gap either side of the spacer and the
    // 24px close button.
    let tabs_w = width - 9.0 - 10.0 - controls_inset - 12.0 - 24.0;
    // `right-sidebar-top-activity-bar.tsx:95-170` + `activity-bar-buttons.tsx:228-262`: a 36px
    // strip (`border-b`), `pl-2` + 4px inset, 28px `rounded-md` active pill (`bg-pill-active-bg`)
    // around a 14px icon (measured pill x+13/y3.5, icon centre x+27), close toggle at the far end.
    let pill = super::source_control::activity_tabs(state, state.inspector_tab(), tabs_w);
    row()
        .size(Size::Grow(1.0), Size::Fixed(35.0))
        .fill(sidebar_surface())
        .padding(edges(9.0, 0.0, 10.0 + controls_inset, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .child(pill)
        .child(spacer())
        .child(
            icon_button(
                state,
                AppIcon::PanelRight,
                "inspector.close",
                &tr("inspector.files.close_inspector"),
                16.0,
                muted(),
            )
            .on_press(|s: &mut State| s.toggle_inspector()),
        )
}

/// `FileExplorerToolbar.tsx:91-120`: `h-7 gap-1.5 px-2` row with the repo name (`text-xs
/// font-medium text-foreground`) and 24px `icon-xs` ghost buttons with 12px glyphs (measured
/// refresh centre 20px from the right edge, label x+8).
pub(in crate::view) fn inspector_path_row(state: &State, width: f32) -> El {
    let cwd = state.cwd_display();
    let leaf = cwd
        .trim_end_matches('/')
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or("~")
        .to_owned();
    let leaf = fit_text(&leaf, FS_SMALL, (width - 8.0 - 96.0 - 8.0).max(40.0), true);
    row()
        .size(Size::Grow(1.0), Size::Fixed(28.0))
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .child(
            // Repo name is a plain label: no button semantics.
            row()
                .size(Size::Grow(1.0), Size::Fixed(28.0))
                .align(Align::Center)
                .child(fixed_label_medium(&leaf, FS_SMALL, fg_text(), 16.0)),
        )
        .child(
            icon_button(
                state,
                AppIcon::Search,
                "files.filter",
                &tr("inspector.files.filter"),
                12.0,
                if state.file_filter_open() {
                    fg_text()
                } else {
                    muted()
                },
            )
            .on_press(|s: &mut State| s.toggle_file_filter()),
        )
        .child(toolbar_glyph(
            state,
            "files.collapse_all",
            super::source_control_icons::LIST_COLLAPSE,
            &tr("inspector.files.collapse_all"),
            state.file_any_expanded(),
            |s: &mut State| s.file_collapse_all(),
        ))
        .child(
            icon_button(
                state,
                AppIcon::Refresh,
                "files.refresh",
                &tr("inspector.files.refresh"),
                12.0,
                muted(),
            )
            .on_press(|s: &mut State| {
                s.reload_files();
            }),
        )
        .child(toolbar_glyph(
            state,
            "files.more",
            super::source_control_icons::ELLIPSIS,
            &tr("inspector.files.more_actions"),
            true,
            |s: &mut State| s.open_file_toolbar_menu(),
        ))
}

/// 24px ghost button over a raw glyph, dimmed and inert while `enabled` is false.
fn toolbar_glyph(
    state: &State,
    key: &str,
    glyph: &'static str,
    label: &str,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = enabled && is_hovered(state, key);
    let mut el = crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .fill(if hovered {
            crate::view::widgets::ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .center()
        .child(El::icon(
            glyph,
            ICON_SM,
            if hovered {
                t().accent_foreground
            } else if enabled {
                muted()
            } else {
                {
                    let base = muted();
                    wash(base, 110)
                }
            },
        ));
    el = crate::view::widgets::press::gate(el, enabled, press);
    el
}

/// `FileExplorerFilesTreePane.tsx:150-163` + `FileExplorerTreeStatus.tsx:109-121`: a ghost Retry
/// button strip (`px-2 py-1 text-xs`) over a centred `text-[11px] text-muted-foreground` status
/// that breaks anywhere (`wrap-anywhere`).
fn root_error_status(state: &State, error: &str, width: f32, height: f32) -> El {
    const STATUS_PX: f32 = 11.0;
    const STATUS_LINE_H: f32 = 17.0;
    const RETRY_H: f32 = 24.0;
    const RETRY_GAP: f32 = 8.0;
    let dir = String::new();
    let text_w = (width - 32.0).max(60.0);
    let message = format!("{} {error}", tr("editor_files.files.root_error")); // i18n-ignore
    let wrapped = wrap_anywhere(&message, STATUS_PX, text_w);
    let block_h = wrapped.len() as f32 * STATUS_LINE_H + RETRY_GAP + RETRY_H;
    let avail = height.max(block_h);
    let mut block = col()
        .size(Size::Fixed(text_w), Size::Fixed(block_h))
        .absolute(16.0, ((avail - block_h) / 2.0).max(0.0));
    for line in wrapped {
        block = block.child(
            row()
                .size(Size::Fixed(text_w), Size::Fixed(STATUS_LINE_H))
                .justify(Justify::Center)
                .child(
                    El::text(line, STATUS_PX, muted())
                        .fit_content()
                        .height(Size::Fixed(STATUS_LINE_H)),
                ),
        );
    }
    let label = tr("editor_files.files.retry");
    let retry_w = text_width_px(&label, FS_SMALL, false).ceil() + 16.0;
    let retry = crate::view::widgets::press::Pressable::new("files.root.retry", label.clone())
        .rest(if is_hovered(state, "files.root.retry") {
            crate::view::widgets::ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(retry_w), Size::Fixed(RETRY_H))
                .padding(Edges::xy(8.0, 0.0))
                .radius(RADIUS_MD)
                .align(Align::Center)
                .child(El::text(label, FS_SMALL, muted()).fit_content()),
            move |s: &mut State| s.retry_dir_scan(&dir),
        );
    let block = block.child(
        row()
            .size(Size::Fixed(text_w), Size::Fixed(RETRY_H + RETRY_GAP))
            .justify(Justify::Center)
            .align(Align::End)
            .child(retry),
    );
    col().size(Size::Grow(1.0), Size::Fixed(avail)).child(block)
}

/// Break `text` into lines at most `width` wide: at spaces where possible, anywhere otherwise.
fn wrap_anywhere(text: &str, size: f32, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for ch in text.chars() {
        let mut next = line.clone();
        next.push(ch);
        if !line.is_empty() && text_width_px(&next, size, false) > width {
            match line.rfind(' ') {
                Some(at) if ch != ' ' => {
                    let rest = line[at + 1..].to_owned();
                    line.truncate(at);
                    lines.push(std::mem::take(&mut line));
                    line = rest;
                }
                _ => lines.push(std::mem::take(&mut line)),
            }
            if ch == ' ' && line.is_empty() {
                continue;
            }
        }
        line.push(ch);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn caret() -> El {
    row()
        .size(Size::Fixed(1.5), Size::Fixed(14.0))
        .fill(fg_text())
        .radius(RADIUS_XXS)
}

fn git_color(mark: GitMark) -> Color {
    match mark {
        GitMark::Modified => yellow(),
        GitMark::Added => green(),
        GitMark::Deleted => red(),
        GitMark::Renamed | GitMark::Copied => blue(),
        GitMark::Untracked => muted(),
    }
}

fn filter_box(state: &State, width: f32) -> El {
    // Always drawn: the collapsible wrapper keeps the box mounted while it folds, so the bar
    // stays visible as its height and opacity ease out.
    let (text, focused) = state
        .file_filter()
        .unwrap_or_else(|| (String::new(), false));
    let budget = (width - 16.0 - 24.0).max(40.0);
    let shown = fit_text(&text, FS_SMALL, budget, true);
    let shown = if shown.is_empty() {
        tr("inspector.files.filter")
    } else {
        shown
    };
    let color = if text.is_empty() { muted() } else { fg_text() };
    let mut el = crate::view::widgets::press::Pressable::new(
        "files.filter.box",
        tr("inspector.files.filter"),
    )
    .rest(t().accent)
    .build(
        row()
            .size(Size::Grow(1.0), Size::Fixed(26.0))
            .radius(RADIUS_SM)
            .padding(edges(6.0, 2.0, 6.0, 2.0))
            .gap(4.0)
            .align(Align::Center)
            .child(El::icon(icons::svg(AppIcon::Search), ICON_SM, muted()))
            .child(fixed_label(&shown, FS_SMALL, color, 16.0)),
        |s: &mut State| s.focus_file_filter(),
    );
    if focused {
        el = el.child(caret());
    }
    el
}

fn inline_row(view: &FileInlineView, width: f32, indent: f32) -> El {
    let is_dir = view.mode == InlineMode::NewFolder;
    let placeholder = if is_dir {
        tr("inspector.files.new_folder")
    } else {
        tr("inspector.files.new_file")
    };
    let budget = (width - indent - 46.0).max(40.0);
    let shown = if view.text.is_empty() {
        placeholder.to_owned()
    } else {
        fit_text(&view.text, FS_SMALL, budget, true)
    };
    let color = if view.text.is_empty() {
        muted()
    } else {
        fg_text()
    };
    row()
        .key("files.inline")
        .role("text")
        .label(tr("inspector.files.new_file_name"))
        .focusable(true)
        .size(Size::Grow(1.0), Size::Fixed(26.0))
        .radius(RADIUS_SM)
        .padding(edges(indent, 2.0, 8.0, 2.0))
        .gap(4.0)
        .align(Align::Center)
        .fill(t().explorer_selected)
        .border(t().accent, 1.0)
        .child(El::icon(
            icons::svg(if is_dir {
                AppIcon::Folder
            } else {
                AppIcon::File
            }),
            ICON_SM,
            muted(),
        ))
        .child(fixed_label(&shown, FS_SMALL, color, 16.0))
        .child(caret())
}

pub(in crate::view) fn inspector_files_body(state: &State, width: f32, height: f32) -> El {
    let filter_open = state.file_filter_open();
    let inline = state.file_inline();
    let rename_target = inline
        .as_ref()
        .filter(|view| view.mode == InlineMode::Rename)
        .map(|view| view.target.clone());
    let new_inline = inline
        .as_ref()
        .filter(|view| view.mode != InlineMode::Rename);
    let inline_extra = if new_inline.is_some() { 26.0 } else { 0.0 };
    let filter_h = if filter_open { 32.0 } else { 0.0 };
    let view_h = (height - 16.0 - filter_h - inline_extra).max(40.0);
    let row_h = state.files_row_h();
    let visible = ((view_h / row_h).floor() as usize).max(1);
    let rows = state.file_rows();
    let start = state
        .scroll()
        .files_scroll
        .min(rows.len().saturating_sub(visible));
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(1.0, 8.0, 0.0, 8.0));
    body = body.child(
        col()
            .key("files.filter.panel")
            .size(Size::Grow(1.0), Size::Fixed(32.0))
            .collapse(filter_open)
            .clip()
            .child(filter_box(state, width)),
    );
    if let Some(view) = new_inline
        && view.target.is_empty()
    {
        body = body.child(inline_row(view, width, 8.0));
    }
    if rows.len() == 1
        && rows[0].retry
        && rows[0].depth == 0
        && let Some(error) = state.dir_error("")
    {
        return body.child(root_error_status(
            state,
            &error,
            width,
            height - 16.0 - filter_h,
        ));
    }
    if rows.is_empty() {
        let message = if state.files_loading() {
            tr("inspector.files.loading")
        } else if filter_open {
            tr("inspector.files.no_matching")
        } else {
            tr("inspector.files.no_files")
        };
        body = body.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(52.0))
                .padding(Edges::xy(10.0, 8.0))
                .align(Align::Center)
                .child(
                    El::text(message, FS_LABEL, muted())
                        .fit_content()
                        .height(Size::Fixed(18.0)),
                ),
        );
        return body;
    }
    let target = state.file_drag_target();
    let cursor = state.file_cursor();
    for entry in rows.iter().skip(start).take(visible) {
        let rename = rename_target
            .as_deref()
            .is_some_and(|path| path == entry.path);
        let inline_view = if rename { inline.as_ref() } else { None };
        body = body.child(inspector_file_row_with(
            state,
            entry,
            width,
            inline_view,
            cursor,
            target,
        ));
        if let Some(view) = new_inline
            && view.target == entry.path
        {
            let indent = 8.0 + (entry.depth as f32 + 1.0) * 16.0;
            body = body.child(inline_row(view, width, indent));
        }
    }
    if let Some(view) = new_inline
        && !view.target.is_empty()
        && !rows
            .iter()
            .skip(start)
            .take(visible)
            .any(|e| e.path == view.target)
    {
        body = body.child(inline_row(view, width, 8.0));
    }
    if rows.len() > visible {
        // `ui/scroll-area.tsx` thumb over the explorer's `ScrollArea` (track `py-2`).
        let track_h = (height - 16.0).max(1.0);
        let thumb_h = thumb_len(track_h, visible as f32, rows.len() as f32);
        let travel = (rows.len() - visible) as f32;
        let thumb_y = (track_h - thumb_h) * (start as f32 / travel);
        body = body.child(scroll_thumb(
            ScrollThumb::Radix,
            width - 12.0,
            8.0,
            track_h,
            thumb_h,
            thumb_y,
        ));
    }
    body
}

fn inspector_file_row_with(
    state: &State,
    entry: &FileTreeEntry,
    width: f32,
    inline: Option<&FileInlineView>,
    cursor: Option<&str>,
    drop_target: Option<&str>,
) -> El {
    // FileExplorerRow.tsx:149-155: `h-[26px] gap-1 rounded-sm px-2 py-1 text-xs`, padding-left
    // `depth * 16 + 8`, 12px chevron / file / folder glyphs in muted-foreground.
    let indent = 8.0 + entry.depth as f32 * 16.0;
    if entry.more {
        let dir = entry.path.clone();
        return crate::view::widgets::press::Pressable::new(
            format!("more.{}", entry.path),
            entry.path.clone(),
        )
        .build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(state.files_row_h()))
                .radius(RADIUS_SM)
                .padding(edges(indent + 16.0, 2.0, 8.0, 2.0))
                .align(Align::Center)
                .child(El::text(entry.name.clone(), FS_SMALL, muted()).fit_content()),
            move |s: &mut State| s.load_more_in_dir(&dir),
        );
    }
    if entry.retry {
        let dir = entry.path.clone();
        let message = fit_text(
            &entry.name,
            FS_SMALL,
            (width - indent - 40.0).max(48.0),
            false,
        );
        return crate::view::widgets::press::Pressable::new(
            format!("retry.{}", entry.path),
            entry.path.clone(),
        )
        .build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(state.files_row_h()))
                .radius(RADIUS_SM)
                .padding(edges(indent + 16.0, 2.0, 8.0, 2.0))
                .gap(4.0)
                .align(Align::Center)
                .child(El::icon(
                    icons::svg(AppIcon::Refresh),
                    ICON_SM,
                    t().destructive,
                ))
                .child(El::text(message, FS_SMALL, t().destructive).fit_content()),
            move |s: &mut State| s.retry_dir_scan(&dir),
        );
    }
    let badge_w = if entry.git_mark.is_some() { 16.0 } else { 0.0 };
    let name_budget = (width - indent - 48.0 - badge_w).max(48.0);
    let selected = state.file_is_selected(&entry.path);
    let is_cursor = cursor.is_some_and(|path| path == entry.path);
    let drop_over = drop_target.is_some_and(|path| path == entry.path);
    let dimmed = entry.ignored || entry.name.starts_with('.');
    if entry.is_dir {
        let expanded = state.expanded_dirs_contains(&entry.path);
        let path = entry.path.clone();
        let name = fit_middle(&entry.name, FS_SMALL, name_budget, false);
        let dir_key = format!("dir.{}", entry.path);
        let hovered = is_hovered(state, &dir_key);
        let label_color = if selected {
            t().accent_foreground
        } else if dimmed {
            muted()
        } else {
            fg_text()
        };
        let leading = if let Some(view) = inline {
            row()
                .size(Size::Grow(1.0), Size::Fixed(16.0))
                .gap(4.0)
                .align(Align::Center)
                .child(fixed_label(&view.text, FS_SMALL, fg_text(), 16.0))
                .child(caret())
        } else {
            fixed_label(&name, FS_SMALL, label_color, 16.0)
        };
        let chev_key = format!("{dir_key}.chev");
        let mut row_el = crate::view::widgets::press::Pressable::new(dir_key, entry.path.clone())
            .build(
                row()
                    .checked(expanded)
                    .size(Size::Grow(1.0), Size::Fixed(state.files_row_h()))
                    .radius(RADIUS_SM)
                    .padding(edges(indent, 2.0, 8.0, 2.0))
                    .gap(4.0)
                    .align(Align::Center)
                    .child(crate::view::widgets::disclosure_chevron(
                        chev_key,
                        expanded,
                        12.0,
                        muted(),
                    ))
                    .child(El::icon(
                        icons::svg(if expanded {
                            AppIcon::FolderOpen
                        } else {
                            AppIcon::Folder
                        }),
                        ICON_SM,
                        muted(),
                    ))
                    .child(leading),
                move |s: &mut State| s.file_row_pressed(&path, true),
            );
        if let Some(mark) = entry.git_mark {
            row_el = row_el.child(spacer()).child(fixed_label(
                mark.letter(),
                10.0,
                git_color(mark),
                14.0,
            ));
        }
        if selected {
            row_el = row_el.fill(if hovered {
                t().explorer_hover
            } else {
                t().explorer_selected
            });
        } else if hovered {
            row_el = row_el.fill(t().accent);
        }
        if drop_over {
            row_el = row_el.fill(t().accent).border(t().accent_foreground, 1.0);
        } else if is_cursor || (selected && inline.is_some()) {
            row_el = row_el.border(t().accent_foreground, 1.0);
        }
        return row_el;
    }
    let path = entry.path.clone();
    let hover_key = format!("file.{}", entry.path);
    let hovered = is_hovered(state, &hover_key);
    let icon = if entry.symlink {
        AppIcon::Link
    } else {
        file_icon(&entry.name)
    };
    let active = state
        .inspector()
        .viewer
        .as_ref()
        .is_some_and(|viewer| viewer.path == entry.path);
    let name = fit_middle(&entry.name, FS_SMALL, name_budget, false);
    let label_color = if selected || active {
        t().accent_foreground
    } else if dimmed {
        muted()
    } else {
        fg_text()
    };
    let leading = if let Some(view) = inline {
        row()
            .size(Size::Grow(1.0), Size::Fixed(16.0))
            .gap(4.0)
            .align(Align::Center)
            .child(fixed_label(&view.text, FS_SMALL, fg_text(), 16.0))
            .child(caret())
    } else {
        fixed_label(&name, FS_SMALL, label_color, 16.0)
    };
    let mut row_el = crate::view::widgets::press::Pressable::new(hover_key, entry.path.clone())
        .build(
            row()
                .checked(active)
                .size(Size::Grow(1.0), Size::Fixed(state.files_row_h()))
                .radius(RADIUS_SM)
                .padding(edges(indent + 16.0, 2.0, 8.0, 2.0))
                .gap(4.0)
                .align(Align::Center)
                .child(El::icon(icons::svg(icon), ICON_SM, muted()))
                .child(leading),
            move |s: &mut State| s.file_row_pressed(&path, false),
        );
    if let Some(mark) = entry.git_mark {
        row_el =
            row_el
                .child(spacer())
                .child(fixed_label(mark.letter(), 10.0, git_color(mark), 14.0));
    }
    if selected || active {
        // Selected explorer row: accent wash + inset border hairline (no ring in dark).
        row_el = row_el
            .fill(if hovered {
                t().explorer_hover
            } else {
                t().explorer_selected
            })
            .border(t().border, 1.0);
    } else if hovered {
        row_el = row_el.fill(t().accent);
    }
    if drop_over {
        row_el = row_el.fill(t().accent).border(t().accent_foreground, 1.0);
    } else if is_cursor {
        row_el = row_el.border(t().accent_foreground, 1.0);
    }
    row_el
}

pub(in crate::view) fn file_icon(name: &str) -> AppIcon {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    match ext {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "go" | "java" | "c" | "cpp"
        | "h" | "hpp" | "cs" | "rb" | "php" | "swift" | "kt" | "scala" | "lua" | "css" | "scss"
        | "sass" | "less" | "html" | "htm" | "vue" | "svelte" | "sh" | "bash" | "zsh" | "fish"
        | "sql" | "toml" | "json" | "jsonc" | "yaml" | "yml" | "xml" | "proto" | "graphql" => {
            AppIcon::FileCode
        }
        "md" | "markdown" | "txt" | "rst" | "adoc" | "lock" | "csv" | "tsv" | "env" | "ini"
        | "cfg" | "conf" | "log" => AppIcon::FileText,
        _ if matches!(
            lower.as_str(),
            "makefile"
                | "dockerfile"
                | "justfile"
                | "gemfile"
                | "rakefile"
                | "cargo.toml"
                | "package.json"
                | "go.mod"
                | "readme"
                | "license"
        ) =>
        {
            AppIcon::FileText
        }
        _ => AppIcon::File,
    }
}
