//! The Files tab toolbar and per-file headers.

use super::*;
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_INNER, FS_SMALL, HAIRLINE, ICON_LG, ICON_MD, ICON_SM,
    LINE_H_SMALL, RADIUS_MD, RADIUS_SM, RADIUS_XS, ROW_DETAIL_H, SPACE_3XL, SPACE_LG, SPACE_MD,
    SPACE_SM, SPACE_XS, canvas, edges, fg_text, green, over, red,
};

pub(super) fn status_kind(status: &str) -> ScmKind {
    match status {
        "added" => ScmKind::Added,
        "removed" | "deleted" => ScmKind::Deleted,
        "renamed" => ScmKind::Renamed,
        "copied" => ScmKind::Copied,
        _ => ScmKind::Modified,
    }
}

pub(super) fn status_letter(status: &str) -> char {
    match status {
        "added" => 'A',
        "removed" | "deleted" => 'D',
        "renamed" => 'R',
        "copied" => 'C',
        _ => 'M',
    }
}

pub(super) fn pr_file_icon(path: &str) -> AppIcon {
    match path.rsplit_once('.').map(|(_, ext)| ext) {
        Some("rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "css" | "html" | "json") => {
            AppIcon::FileCode
        }
        Some("md" | "txt" | "toml" | "yaml" | "yml") => AppIcon::FileText,
        _ => AppIcon::File,
    }
}

/// Section header of one changed file: path on the left, line counts, Viewed checkbox, open
/// button and the section toggle on the right. 36px row plus its 1px bottom hairline.
pub(super) fn file_header(
    state: &State,
    index: usize,
    view: &PrFileView,
    width: f32,
    key_prefix: &str,
) -> El {
    let file = &view.file;
    let viewed = state.forge_pr().files.viewed.contains(&file.path);
    let key = format!("{key_prefix}pr.file.{index}");
    let hovered = is_hovered(state, &format!("{key}.header"));
    let toggle_label = tr_args(
        if view.expanded {
            "forge.pr.files.collapse"
        } else {
            "forge.pr.files.expand"
        },
        &[("path", Arg::Str(&file.path))],
    );
    let plus = format!("+{}", file.additions);
    let minus = format!("-{}", file.deletions);
    let plus_w = text_width(&plus, FS_SMALL, false).ceil() + 1.0;
    let minus_w = text_width(&minus, FS_SMALL, false).ceil() + 1.0;
    let counts_w = if file.additions > 0 && file.deletions > 0 {
        plus_w + 4.0 + minus_w
    } else if file.additions > 0 {
        plus_w
    } else if file.deletions > 0 {
        minus_w
    } else {
        0.0
    };
    let viewed_label = tr("forge.pr.files.viewed");
    let wide = width >= 520.0;
    let viewed_w = if wide {
        text_width(&viewed_label, FS_SMALL, false).ceil() + 1.0
    } else {
        0.0
    };
    let (dir, name) = file
        .path
        .rsplit_once('/')
        .map_or(("", file.path.as_str()), |(d, n)| (d, n));
    let dir_prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    let dir_w = if dir_prefix.is_empty() {
        0.0
    } else {
        text_width(&dir_prefix, FS_SMALL, false).ceil() + 1.0
    };
    let checkbox_w = 14.0 + if wide { 6.0 + viewed_w } else { 0.0 };
    let mut right_w = checkbox_w + 24.0 + 24.0 + 24.0 + 12.0;
    if counts_w > 0.0 {
        right_w += counts_w + 4.0;
    }
    let toggle_w = (width - 24.0 - right_w).max(60.0);
    let viewed_path_label = tr_args(
        if viewed {
            "forge.pr.files.unmark_viewed"
        } else {
            "forge.pr.files.mark_viewed"
        },
        &[("path", Arg::Str(&file.path))],
    );
    let viewed_hover = is_hovered(state, &format!("{key}.viewed"));
    let path_row = path_row(name, &dir_prefix, dir_w, toggle_w);
    let mut right = row()
        .size(Size::Auto, Size::Fixed(CONTROL_COMPACT))
        .align(Align::Center)
        .gap(SPACE_XS);
    if counts_w > 0.0 {
        let mut counts = row()
            .size(Size::Fixed(counts_w), Size::Fixed(LINE_H_SMALL))
            .align(Align::Center)
            .gap(SPACE_XS);
        if file.additions > 0 {
            counts = counts.child(
                El::text(plus, FS_SMALL, green())
                    .size(Size::Fixed(plus_w), Size::Fixed(LINE_H_SMALL)),
            );
        }
        if file.deletions > 0 {
            counts = counts.child(
                El::text(minus, FS_SMALL, red_text())
                    .size(Size::Fixed(minus_w), Size::Fixed(LINE_H_SMALL)),
            );
        }
        right = right.child(counts);
    }
    right = right.child(
        crate::view::widgets::press::Pressable::new(format!("{key}.viewed"), viewed_path_label)
            .rest(if viewed_hover {
                t().selected
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .role("checkbox")
                    .control()
                    .checked(viewed)
                    .size(
                        Size::Fixed(14.0 + if wide { 6.0 + viewed_w } else { 0.0 }),
                        Size::Fixed(24.0),
                    )
                    .radius(RADIUS_SM)
                    .gap(SPACE_SM)
                    .align(Align::Center)
                    .child(
                        row()
                            .size(Size::Fixed(14.0), Size::Fixed(14.0))
                            .border(if viewed { t().accent } else { t().text_muted }, 1.0)
                            .fill(if viewed {
                                t().accent
                            } else {
                                Color::TRANSPARENT
                            })
                            .radius(RADIUS_XS)
                            .center()
                            .child(if viewed {
                                El::icon(icons::svg(AppIcon::Check), ICON_SM, t().on_accent)
                            } else {
                                row().size(Size::Fixed(ICON_SM), Size::Fixed(ICON_SM))
                            }),
                    )
                    .then_if(wide, |el| {
                        el.child(fixed_label(&viewed_label, FS_SMALL, muted(), LINE_H_SMALL))
                    }),
                move |s: &mut State| s.pr_toggle_viewed(index),
            ),
    );
    let right = file_buttons(state, right, (index, view), (&key, toggle_label.clone()));
    col()
        .size(Size::Fixed(width), Size::Fixed(FILE_HEAD_H + 1.0))
        .fill(if hovered { t().selected } else { canvas() })
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(FILE_HEAD_H))
                .padding(edges(SPACE_LG, 0.0, SPACE_LG, 0.0))
                .align(Align::Center)
                .child(
                    crate::view::widgets::press::Pressable::new(
                        format!("{key}.header"),
                        toggle_label,
                    )
                    .build(
                        row()
                            .size(Size::Fixed(toggle_w), Size::Fixed(FILE_HEAD_H))
                            .align(Align::Center)
                            .child(
                                row()
                                    .size(Size::Fixed(toggle_w), Size::Fixed(LINE_H_SMALL))
                                    .clip()
                                    .align(Align::Center)
                                    .child(path_row),
                            ),
                        move |s: &mut State| s.pr_toggle_file(index),
                    ),
                )
                .child(right.size(Size::Fixed(right_w), Size::Fixed(CONTROL_COMPACT))),
        )
        .child(hairline(divider(), 1.0))
}

/// The directory and file name, shortened in the middle to fit the toggle.
fn path_row(name: &str, dir_prefix: &str, dir_w: f32, toggle_w: f32) -> El {
    let path_budget = (toggle_w - 12.0).max(40.0);
    let name_full_w = text_width(name, FS_SMALL, false);
    let mut shown_dir = if dir_w + name_full_w <= path_budget || dir_prefix.is_empty() {
        dir_prefix.to_owned()
    } else {
        let name_reserve = name_full_w.min((path_budget * 0.55).max(24.0));
        let dir_budget = (path_budget - name_reserve - 2.0).max(0.0);
        if dir_budget >= 12.0 {
            fit_middle(dir_prefix, FS_SMALL, dir_budget, false)
        } else {
            String::new()
        }
    };
    let mut dir_shown_w = if shown_dir.is_empty() {
        0.0
    } else {
        text_width(&shown_dir, FS_SMALL, false).ceil() + 1.0
    };
    if dir_shown_w > path_budget - 16.0 {
        shown_dir = fit_middle(dir_prefix, FS_SMALL, (path_budget - 16.0).max(0.0), false);
        dir_shown_w = if shown_dir.is_empty() {
            0.0
        } else {
            text_width(&shown_dir, FS_SMALL, false).ceil() + 1.0
        };
    }
    let name_budget = (path_budget - dir_shown_w - 2.0).max(16.0);
    let shown_name = if dir_shown_w + name_full_w <= path_budget {
        name.to_owned()
    } else {
        fit_middle(name, FS_SMALL, name_budget, false)
    };
    let name_shown_w = text_width(&shown_name, FS_SMALL, false).ceil() + 1.0;
    if shown_dir.is_empty() {
        row()
            .size(Size::Fixed(name_shown_w), Size::Fixed(LINE_H_SMALL))
            .align(Align::Center)
            .child(
                El::text(shown_name, FS_SMALL, fg_text())
                    .size(Size::Fixed(name_shown_w), Size::Fixed(LINE_H_SMALL)),
            )
    } else {
        row()
            .size(
                Size::Fixed(dir_shown_w + name_shown_w + 2.0),
                Size::Fixed(16.0),
            )
            .align(Align::Center)
            .child(
                El::text(shown_dir, FS_SMALL, muted())
                    .size(Size::Fixed(dir_shown_w), Size::Fixed(LINE_H_SMALL)),
            )
            .child(
                El::text(shown_name, FS_SMALL, fg_text())
                    .size(Size::Fixed(name_shown_w), Size::Fixed(LINE_H_SMALL)),
            )
    }
}

/// Copy the path, open the link and fold the file.
fn file_buttons(
    state: &State,
    mut right: El,
    (index, view): (usize, &PrFileView),
    (key, toggle_label): (&str, String),
) -> El {
    let file = &view.file;
    let link_hover = is_hovered(state, &format!("{key}.link"));
    let toggle_hover = is_hovered(state, &format!("{key}.toggle"));
    let copy_path = file.path.clone();
    let copy_hover = is_hovered(state, &format!("{key}.copy"));
    right = right.child(crate::view::widgets::hit_target(
        crate::view::widgets::press::Pressable::new(
            format!("{key}.copy"),
            tr("git.forge.pr.files.copy_path"),
        )
        .build(row(), move |s: &mut State| s.copy_text(&copy_path, "path")),
        row()
            .size(Size::Fixed(CONTROL_INNER), Size::Fixed(CONTROL_INNER))
            .fill(if copy_hover {
                t().selected
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .center()
            .child(El::icon(icons::svg(AppIcon::Copy), ICON_MD, muted())),
    ));
    right = right.child(crate::view::widgets::hit_target(
        crate::view::widgets::press::Pressable::new(
            format!("{key}.link"),
            tr_args("forge.pr.files.expand", &[("path", Arg::Str(&file.path))]),
        )
        .build(row(), move |s: &mut State| s.pr_toggle_file(index)),
        row()
            .size(Size::Fixed(CONTROL_INNER), Size::Fixed(CONTROL_INNER))
            .fill(if link_hover {
                t().selected
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .center()
            .child(El::icon(icons::svg(AppIcon::Link), ICON_MD, muted())),
    ));
    right = right.child(crate::view::widgets::hit_target(
        crate::view::widgets::press::Pressable::new(format!("{key}.toggle"), toggle_label)
            .build(row().checked(view.expanded), move |s: &mut State| {
                s.pr_toggle_file(index)
            }),
        row()
            .size(Size::Fixed(CONTROL_INNER), Size::Fixed(CONTROL_INNER))
            .fill(if toggle_hover {
                t().selected
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .center()
            .child(El::icon(
                icons::svg(if view.expanded {
                    AppIcon::ChevronDown
                } else {
                    AppIcon::ChevronRight
                }),
                ICON_MD,
                muted(),
            )),
    ));
    right
}

pub(super) fn red_text() -> Color {
    red()
}

pub(super) const TOOLBAR_H: f32 = ROW_DETAIL_H;

pub(super) fn files_toolbar(state: &State, width: f32, key_prefix: &str) -> El {
    let files = &state.forge_pr().files;
    let total = files.files.len();
    let viewed = state.pr_viewed_count();
    let label = tr_args(
        "forge.pr.files.viewed_short",
        &[("viewed", Arg::Usize(viewed)), ("count", Arg::Usize(total))],
    );
    let show_bar = width >= 460.0;
    let show_toggle = width >= 520.0;
    let bar_w = 64.0;
    let fill_w = if total > 0 {
        (bar_w * viewed as f32 / total as f32).round()
    } else {
        0.0
    };
    let mut bar = row()
        .size(Size::Fixed(width), Size::Fixed(TOOLBAR_H - HAIRLINE))
        .padding(edges(SPACE_3XL, 0.0, SPACE_3XL, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center);
    if files.tree_collapsed || width < 620.0 {
        let key = format!("{key_prefix}pr.tree.show");
        let hovered = is_hovered(state, &key);
        let toggle_label = if files.tree_collapsed {
            tr("forge.pr.files.tree_show")
        } else {
            tr("forge.pr.files.tree_collapse")
        };
        bar = bar.child(crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(&key, &toggle_label, icons::svg(AppIcon::LayoutPanelLeft))
                .icon_size(ICON_LG)
                .ink(muted())
                .fill(if hovered {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM),
            |s: &mut State| s.pr_toggle_file_tree(),
        ));
    }
    if show_bar {
        bar = bar.child(
            row()
                .size(Size::Fixed(bar_w), Size::Fixed(4.0))
                .fill(over(t().wash, canvas()))
                .radius(RADIUS_XS)
                .clip_rounded()
                .child(
                    row()
                        .size(Size::Fixed(fill_w), Size::Fixed(4.0))
                        .fill(green())
                        .radius(RADIUS_XS),
                ),
        );
    }
    let label_budget = (width
        - 48.0
        - 28.0
        - if show_bar { bar_w + 8.0 } else { 0.0 }
        - if show_toggle { 110.0 } else { 0.0 }
        - 16.0)
        .max(40.0);
    let label_shown = fit_text(&label, FS_SMALL, label_budget, false);
    bar = bar
        .child(fixed_label(&label_shown, FS_SMALL, muted(), LINE_H_SMALL))
        .child(spacer());
    // Unified / Split toggle group.
    let layout = files.layout;
    let defs = [
        ("unified", tr("forge.pr.files.unified"), DiffLayout::Inline),
        ("split", tr("forge.pr.files.split"), DiffLayout::Split),
    ];
    let widths: Vec<f32> = defs
        .iter()
        .map(|(_, text, _)| text_width(text, FS_SMALL, true).ceil() + 1.0 + 14.0)
        .collect();
    let seg_w: f32 = widths.iter().sum();
    let mut group = row()
        .size(Size::Fixed(seg_w), Size::Fixed(CONTROL))
        .fill(canvas())
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .clip_rounded();
    for (i, ((slug, text, value), seg_w_one)) in defs.iter().zip(widths.iter()).enumerate() {
        let active = layout == *value;
        let key = format!("{key_prefix}pr.layout.{slug}");
        let hovered = is_hovered(state, &key);
        let fill = if active {
            over(t().wash, canvas())
        } else if hovered {
            t().selected
        } else {
            Color::TRANSPARENT
        };
        let value = *value;
        if i > 0 {
            group = group.child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(CONTROL_COMPACT))
                    .fill(divider()),
            );
        }
        group = group.child(
            crate::view::widgets::press::Pressable::new(key, text.clone())
                .rest(fill)
                .build(
                    row()
                        .checked(active)
                        .role("radio")
                        .control()
                        .size(
                            Size::Fixed((seg_w_one - if i > 0 { 1.0 } else { 0.0 }).max(20.0)),
                            Size::Fixed(CONTROL_COMPACT),
                        )
                        .center()
                        .child(
                            El::text(
                                text.clone(),
                                FS_SMALL,
                                if active { fg_text() } else { muted() },
                            )
                            .medium()
                            .size(
                                Size::Fixed(text_width(text, FS_SMALL, true) + 1.0),
                                Size::Fixed(LINE_H_SMALL),
                            ),
                        ),
                    move |s: &mut State| s.pr_set_file_layout(value),
                ),
        );
    }
    if show_toggle {
        bar = bar.child(group);
    }
    let ellipsis_key = format!("{key_prefix}pr.files.more");
    let ellipsis_hover = is_hovered(state, &ellipsis_key);
    bar = bar.child(crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &ellipsis_key,
            &tr("inspector.files.collapse_all"),
            icons::svg(AppIcon::Ellipsis),
        )
        .size(28.0)
        .icon_size(ICON_LG)
        .ink(muted())
        .fill(if ellipsis_hover {
            t().selected
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_SM),
        |s: &mut State| s.pr_toggle_all_files(),
    ));
    col()
        .size(Size::Fixed(width), Size::Fixed(TOOLBAR_H))
        .child(bar)
        .child(hairline(divider(), 1.0))
}
