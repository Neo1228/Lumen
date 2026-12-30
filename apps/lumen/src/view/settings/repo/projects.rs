//! Projects and their repositories.

use super::*;

/// Each project with its repositories, then the repositories outside any project.
pub(super) fn project_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let git = state.settings_ui().git();
    let list = state.workspace_list_view();
    let mut groups: Vec<(String, String, usize)> = list
        .groups
        .iter()
        .map(|group| (group.root.clone(), group.name.clone(), group.total))
        .collect();
    let projects = state.extensions().projects.projects.clone();
    let mut out: Vec<El> = Vec::new();
    let mut claimed: Vec<String> = Vec::new();
    for project in projects {
        out.push(
            row()
                .size(Size::Grow(1.0), Size::Fixed(32.0))
                .align(Align::Center)
                .padding(Edges::xy(SPACE_3XL, 0.0))
                .child(
                    El::text(
                        fit_text(&project.name, 12.5, cols.content_w - 40.0, true),
                        FS_LABEL,
                        crate::view::theme::muted(),
                    )
                    .semibold()
                    .size(Size::Grow(1.0), Size::Fixed(18.0)),
                ),
        );
        for member in &project.members {
            claimed.push(member.path.clone());
            let root = member.path.as_str();
            let total = groups
                .iter()
                .find(|(group_root, _, _)| {
                    group_root == &member.path
                        || std::path::Path::new(group_root) == std::path::Path::new(root)
                })
                .map_or(1, |(_, _, total)| *total);
            out.push(repo_row(
                state,
                (cols, kp),
                (&project.id, &member.name, root),
                (total, true),
            ));
        }
        let project_name = project.name.clone();
        out.push(
            crate::view::widgets::press::Pressable::new(
                format!("{kp}settings.repo.{}.scripts", project.id),
                tr_args(
                    "settings_a.repo.project_scripts",
                    &[("name", Arg::Str(&project_name))],
                ),
            )
            .build(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(38.0))
                    .align(Align::Center)
                    .padding(Edges::xy(SPACE_6XL + SPACE_XS, 0.0))
                    .gap(SPACE_LG)
                    .child(El::icon(
                        crate::icons::svg(crate::icons::AppIcon::Settings),
                        ICON_MD,
                        crate::view::theme::muted(),
                    ))
                    .child(
                        El::text(
                            tr("skills.import_scripts"),
                            FS_BODY,
                            crate::view::theme::fg_text(),
                        )
                        .medium()
                        .size(Size::Grow(1.0), Size::Fixed(18.0)),
                    ),
                |s: &mut State| {
                    s.show_settings_anchor(
                        crate::state::SettingsPane::Repository,
                        "repo-setup-script",
                    );
                },
            ),
        );
    }
    groups.retain(|(root, _, _)| {
        !claimed.iter().any(|path| {
            path == root || std::path::Path::new(path) == std::path::Path::new(root.as_str())
        })
    });
    if groups.is_empty() && out.is_empty() && !git.root().is_empty() {
        let root = git.root().to_owned();
        let name = root
            .rsplit('/')
            .next()
            .map(str::to_owned)
            .unwrap_or_else(|| tr("settings.repository"));
        groups.push((root, name, 1));
    }
    for (root, name, total) in groups {
        out.push(repo_row(
            state,
            (cols, kp),
            ("workspace", &name, &root),
            (total, false),
        ));
    }

    out
}

/// One repository with its number of worktrees; opens its workspace.
fn repo_row(
    state: &State,
    (cols, kp): (SettingsCols, &str),
    (id, name, root): (&str, &str, &str),
    (count, indent): (usize, bool),
) -> El {
    let display = state.tilde_path(root);
    let subtitle = display.as_str();
    let text_w = (cols.content_w - 170.0 - if indent { 26.0 } else { 0.0 }).max(120.0);
    let key = format!("{kp}settings.repo.overview.{id}.{}", root.replace('/', "_"));
    let target = root.to_owned();
    crate::view::widgets::press::Pressable::new(key, name.to_owned()).build(
        row()
            .size(Size::Grow(1.0), Size::Fixed(56.0))
            .align(Align::Center)
            .padding(Edges::xy(if indent { 36.0 } else { SPACE_3XL }, 0.0))
            .gap(SPACE_LG)
            .child(
                row()
                    .size(Size::Fixed(28.0), Size::Fixed(28.0))
                    .radius(RADIUS_SM)
                    .fill(crate::theme_tokens::fg_u8(ALPHA_ROW_HOVER))
                    .border(crate::view::theme::control_border(), 1.0)
                    .center()
                    .child(El::icon(
                        crate::icons::svg(crate::icons::AppIcon::FolderGit),
                        ICON_LG,
                        crate::view::theme::muted(),
                    )),
            )
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(36.0))
                    .justify(Justify::Center)
                    .gap(0.0)
                    .child(
                        El::text(
                            fit_text(name, FS_LABEL, text_w, false),
                            FS_LABEL,
                            crate::view::theme::fg_text(),
                        )
                        .medium()
                        .size(Size::Grow(1.0), Size::Fixed(18.0)),
                    )
                    .child(
                        El::text(
                            fit_text(subtitle, crate::view::theme::FS_SMALL, text_w, false),
                            crate::view::theme::FS_SMALL,
                            crate::view::theme::muted(),
                        )
                        .size(Size::Grow(1.0), Size::Fixed(16.0)),
                    ),
            )
            .child(
                El::text(
                    fit_args_worktrees(count),
                    FS_LABEL,
                    crate::view::theme::muted(),
                )
                .size(Size::Auto, Size::Fixed(18.0)),
            ),
        move |s: &mut State| {
            if group_has_rows(s, &target) {
                s.open_workspace_row(&target);
            }
        },
    )
}
