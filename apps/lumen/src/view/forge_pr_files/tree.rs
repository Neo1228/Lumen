//! The changed-file tree sidebar.

use super::*;
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE, FS_CAPTION, FS_SMALL, ICON_MD, ICON_SM,
    LINE_H_SMALL, RADIUS_MD, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, canvas, edges,
    fg_text, over,
};

pub(super) const TREE_ROW_H: f32 = CONTROL_COMPACT;

pub(super) struct PrTreeDir {
    pub(super) name: String,
    pub(super) path: String,
    pub(super) dirs: Vec<PrTreeDir>,
    pub(super) files: Vec<(String, usize)>,
    pub(super) count: usize,
}

pub(super) fn build_pr_tree(
    items: &[(String, usize)],
    prefix: &str,
) -> (Vec<PrTreeDir>, Vec<(String, usize)>) {
    let base_len = if prefix.is_empty() {
        0
    } else {
        prefix.len() + 1
    };
    let mut names: Vec<String> = Vec::new();
    let mut files: Vec<(String, usize)> = Vec::new();
    for (path, idx) in items {
        if base_len > path.len() {
            continue;
        }
        let rel = &path[base_len..];
        if let Some((first, _)) = rel.split_once('/') {
            if !names.iter().any(|n| n == first) {
                names.push(first.to_owned());
            }
        } else {
            files.push((rel.to_owned(), *idx));
        }
    }
    names.sort();
    let mut dirs = Vec::new();
    for name in names {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let start = format!("{path}/");
        let sub: Vec<(String, usize)> = items
            .iter()
            .filter(|(p, _)| p.starts_with(&start))
            .cloned()
            .collect();
        let count = sub.len();
        let (subdirs, subfiles) = build_pr_tree(&sub, &path);
        dirs.push(PrTreeDir {
            name,
            path,
            dirs: subdirs,
            files: subfiles,
            count,
        });
    }
    (dirs, files)
}

pub(super) enum PrTreeRow {
    Dir {
        depth: usize,
        name: String,
        path: String,
        count: usize,
        collapsed: bool,
    },
    File {
        depth: usize,
        name: String,
        dir: String,
        index: usize,
    },
}

pub(super) fn flatten_pr_tree(
    dirs: &[PrTreeDir],
    files: &[(String, usize)],
    depth: usize,
    collapsed: &BTreeSet<String>,
    ignore_collapsed: bool,
    out: &mut Vec<PrTreeRow>,
) {
    for dir in dirs {
        let is_collapsed = !ignore_collapsed && collapsed.contains(&dir.path);
        out.push(PrTreeRow::Dir {
            depth,
            name: dir.name.clone(),
            path: dir.path.clone(),
            count: dir.count,
            collapsed: is_collapsed,
        });
        if !is_collapsed {
            flatten_pr_tree(
                &dir.dirs,
                &dir.files,
                depth + 1,
                collapsed,
                ignore_collapsed,
                out,
            );
        }
    }
    for (name, index) in files {
        let dir = match name.rsplit_once('/') {
            Some((d, _)) => d.to_owned(),
            None => String::new(),
        };
        let leaf = name.rsplit('/').next().unwrap_or(name).to_owned();
        out.push(PrTreeRow::File {
            depth,
            name: leaf,
            dir,
            index: *index,
        });
    }
}

pub(super) fn pr_tree_sidebar(state: &State, width: f32, height: f32, key_prefix: &str) -> El {
    let files = &state.forge_pr().files;
    let query = files.query.trim().to_lowercase();
    let indices: Vec<(String, usize)> = files
        .files
        .iter()
        .enumerate()
        .filter(|(_, f)| query.is_empty() || f.file.path.to_lowercase().contains(&query))
        .map(|(i, f)| (f.file.path.clone(), i))
        .take(400)
        .collect();
    let (dirs, top_files) = build_pr_tree(&indices, "");
    let mut rows: Vec<PrTreeRow> = Vec::new();
    flatten_pr_tree(
        &dirs,
        &top_files,
        0,
        &files.collapsed_dirs,
        !query.is_empty(),
        &mut rows,
    );
    let head_key = format!("{key_prefix}pr.tree.collapse");
    let head_hover = is_hovered(state, &head_key);
    let header = row()
        .size(Size::Fixed(width), Size::Fixed(CONTROL_LARGE))
        .padding(edges(SPACE_MD, 0.0, SPACE_SM, 0.0))
        .align(Align::Center)
        .child(
            El::text(tr("forge.pr.tab_files").to_uppercase(), FS_CAPTION, muted())
                .semibold()
                .size(Size::Auto, Size::Fixed(LINE_H_SMALL)),
        )
        .child(spacer())
        .child(crate::view::widgets::hit_target(
            crate::view::widgets::press::Pressable::new(
                head_key,
                tr("forge.pr.files.tree_collapse"),
            )
            .build(row(), |s: &mut State| s.pr_toggle_file_tree()),
            row()
                .size(Size::Fixed(CONTROL_INNER), Size::Fixed(CONTROL_INNER))
                .fill(if head_hover {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM)
                .center()
                .child(El::icon(
                    icons::svg(AppIcon::LayoutPanelLeft),
                    ICON_MD,
                    muted(),
                )),
        ));
    let filter_h = 36.0;
    let filter_row = tree_filter_row(state, (width, filter_h), key_prefix);
    let list_h = (height - 32.0 - 1.0 - filter_h).max(0.0);
    let mut list = col().size(Size::Fixed(width), Size::Fixed(list_h)).clip();
    let mut y = 0.0_f32;
    for (count_shown, item) in rows.iter().enumerate() {
        if y + TREE_ROW_H > list_h + TREE_ROW_H || count_shown > 200 {
            break;
        }
        list = list.child(tree_row(state, item, width, key_prefix));
        y += TREE_ROW_H;
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .clip()
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(filter_row)
        .child(list)
}

/// One folder or file of the tree.
fn tree_row(state: &State, item: &PrTreeRow, width: f32, key_prefix: &str) -> El {
    match item {
        PrTreeRow::Dir {
            depth,
            name,
            path,
            count,
            collapsed,
        } => {
            let key = format!("{key_prefix}pr.tree.dir.{path}");
            let hovered = is_hovered(state, &key);
            let dir_path = path.clone();
            let row_h = TREE_ROW_H;
            let indent = 8.0 + *depth as f32 * 12.0;
            let name_budget = (width - indent - 14.0 - 4.0 - 12.0 - 16.0 - 8.0).max(20.0);
            let shown = fit_text(name, FS_SMALL, name_budget, false);
            let count_text = count.to_string();
            let count_w = text_width(&count_text, FS_CAPTION, false).ceil() + 1.0;

            crate::view::widgets::press::Pressable::new(key, path.clone())
                .rest(if hovered {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .checked(!*collapsed)
                        .size(Size::Fixed(width), Size::Fixed(row_h))
                        .padding(edges(indent, 0.0, SPACE_LG, 0.0))
                        .gap(SPACE_XS)
                        .align(Align::Center)
                        .child(El::icon(
                            icons::svg(if *collapsed {
                                AppIcon::ChevronRight
                            } else {
                                AppIcon::ChevronDown
                            }),
                            ICON_SM,
                            muted(),
                        ))
                        .child(El::icon(icons::svg(AppIcon::Folder), ICON_MD, muted()))
                        .child(fixed_label(&shown, FS_SMALL, fg_text(), LINE_H_SMALL))
                        .child(spacer())
                        .child(
                            El::text(count_text, FS_CAPTION, muted())
                                .size(Size::Fixed(count_w), Size::Fixed(LINE_H_SMALL)),
                        ),
                    move |s: &mut State| s.pr_toggle_dir(&dir_path),
                )
        }
        PrTreeRow::File {
            depth,
            name,
            dir,
            index,
        } => {
            let fle = &state.forge_pr().files.files[*index].file;
            let _ = dir;
            let key = format!("{key_prefix}pr.tree.file.{index}");
            let hovered = is_hovered(state, &key);
            let color = git_color(status_kind(&fle.status));
            let indent = 8.0 + *depth as f32 * 12.0 + 16.0;
            let row_h = TREE_ROW_H;
            let letter = status_letter(&fle.status).to_string();
            let letter_w = 14.0;
            let full_dir = fle.path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            let hint_w = if full_dir.is_empty() {
                0.0
            } else {
                text_width(full_dir, FS_CAPTION, false).min(76.0).ceil() + 1.0
            };
            let name_budget = (width
                - indent
                - 14.0
                - 4.0
                - if full_dir.is_empty() {
                    0.0
                } else {
                    6.0 + hint_w
                }
                - letter_w
                - 16.0)
                .max(16.0);
            let shown = fit_text(name, FS_SMALL, name_budget, false);
            let shown_w = text_width(&shown, FS_SMALL, false).ceil() + 1.0;
            let idx = *index;
            let mut row_el = crate::view::widgets::press::Pressable::new(key, fle.path.clone())
                .rest(if hovered {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(width), Size::Fixed(row_h))
                        .padding(edges(indent, 0.0, SPACE_LG, 0.0))
                        .gap(SPACE_XS)
                        .align(Align::Center)
                        .child(El::icon(
                            icons::svg(pr_file_icon(&fle.path)),
                            ICON_MD,
                            color,
                        ))
                        .child(
                            El::text(shown, FS_SMALL, fg_text())
                                .size(Size::Fixed(shown_w), Size::Fixed(LINE_H_SMALL)),
                        ),
                    move |s: &mut State| s.pr_toggle_file(idx),
                );
            if !full_dir.is_empty() && hint_w > 8.0 {
                let hint = fit_text(full_dir, FS_CAPTION, hint_w - 1.0, false);
                let hw = text_width(&hint, FS_CAPTION, false).ceil() + 1.0;
                row_el = row_el.child(
                    El::text(hint, FS_CAPTION, muted())
                        .size(Size::Fixed(hw), Size::Fixed(LINE_H_SMALL)),
                );
            }
            row_el = row_el.child(spacer()).child(
                row()
                    .size(Size::Fixed(letter_w), Size::Fixed(row_h))
                    .center()
                    .child(
                        El::text(letter, FS_CAPTION, color)
                            .bold()
                            .size(Size::Fixed(10.0), Size::Fixed(LINE_H_SMALL)),
                    ),
            );
            row_el
        }
    }
}

/// The file name filter and its clear button.
fn tree_filter_row(state: &State, (width, filter_h): (f32, f32), key_prefix: &str) -> El {
    let files = &state.forge_pr().files;
    // Filter row.
    let focus = files.filter_focus;
    let clear_w = if files.query.is_empty() {
        0.0
    } else {
        6.0 + 28.0
    };
    let field_w = (width - 20.0 - clear_w).max(60.0);
    let field = row()
        .key(format!("{key_prefix}pr.tree.filter"))
        .role("textbox")
        .label(tr("inspector.files.filter"))
        .focusable(true)
        .size(Size::Fixed(field_w), Size::Fixed(CONTROL))
        .fill(if t().dark {
            over(t().wash, canvas())
        } else {
            t().surface
        })
        .border(if focus { t().ring } else { divider() }, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .on_press(|s: &mut State| s.pr_focus_file_filter())
        .child(El::icon(icons::svg(AppIcon::Search), ICON_SM, muted()));
    let field = if files.query.is_empty() {
        field.child(
            El::text(tr("scm.filter_files"), FS_SMALL, muted())
                .fit_content()
                .height(Size::Fixed(16.0)),
        )
    } else {
        let budget = (field_w - 16.0 - 12.0 - 6.0).max(20.0);
        let shown = fit_text(&files.query, FS_SMALL, budget, false);
        field.child(
            El::text(shown, FS_SMALL, fg_text())
                .fit_content()
                .height(Size::Fixed(16.0)),
        )
    };
    let filter_hover = is_hovered(state, &format!("{key_prefix}pr.tree.filter_clear"));
    // The field itself takes focus on press; a button appears only when there is text to clear.
    let clear = (!files.query.is_empty()).then(|| {
        crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                &format!("{key_prefix}pr.tree.filter_clear"),
                &tr("inspector.search.clear_search"),
                icons::svg(AppIcon::Close),
            )
            .size(28.0)
            .icon_size(ICON_MD)
            .ink(fg_text())
            .fill(if filter_hover { t().selected } else { canvas() })
            .radius(RADIUS_MD),
            |s: &mut State| s.pr_clear_file_filter(),
        )
        .border(divider(), 1.0)
    });

    row()
        .size(Size::Fixed(width), Size::Fixed(filter_h))
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(field)
        .children(clear)
}
