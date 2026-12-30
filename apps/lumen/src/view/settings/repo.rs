//! Git and Repository panes: what git says about the workspace, and the per-workspace trust,
//! mute and checkpoint settings.

use crate::state::{SettingsField, WorkspaceMcpTrust};
use crate::theme_tokens::{SPACE_6XL, SPACE_XS};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, controls_width, settings_action_row, settings_control_row,
    settings_group_marker, settings_group_marker_desc, settings_info_row, settings_switch_row,
};
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::FS_LABEL;
use crate::view::theme::{
    ALPHA_ROW_HOVER, FS_BODY, ICON_LG, ICON_MD, RADIUS_SM, SPACE_3XL, SPACE_LG, SPACE_MD, SPACE_SM,
};
use lumen_i18n::Arg;

fn budget(cols: SettingsCols) -> f32 {
    (cols.content_w - 32.0).max(120.0)
}

pub(in crate::view) fn git_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    super::git_behavior::git_workflow_rows(state, cols, kp)
}

/// Repository facts shown at the top of the Repository pane.
fn repository_fact_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let git = state.settings_ui().git();
    let fit = |text: &str| text.to_owned();
    // A path or URL loses its middle, never its end.
    let fit_path = |text: &str| {
        crate::view::inspector::fit_path::fit_middle(
            text,
            FS_LABEL,
            (cols.content_w - 160.0).max(120.0),
            false,
        )
    };
    let loading = git.loading() && !git.loaded();
    let root = if loading {
        "…".to_owned()
    } else if git.root().is_empty() {
        tr("settings.not_inside_a_git_repository")
    } else {
        state.tilde_path(git.root())
    };
    let remote = if loading {
        "…".to_owned()
    } else if git.remote().is_empty() {
        tr("settings.no_origin_remote")
    } else {
        git.remote().to_owned()
    };
    let identity = if git.user().is_empty() && git.email().is_empty() {
        tr("settings.not_set")
    } else {
        format!("{} <{}>", git.user(), git.email())
    };
    let branch = state
        .workspace_branch()
        .unwrap_or_else(|| tr("settings.not_inside_a_git_repository"));
    let worktrees = tr_args(
        "settings.n_plural_one_worktree_other_worktrees",
        &[("n", Arg::Usize(git.worktrees()))],
    );
    let changed = tr_args(
        "settings.n_plural_one_changed_file_other_changed_files",
        &[("n", Arg::Usize(git.changed()))],
    );
    vec![
        settings_group_marker(""),
        anchored(
            state,
            kp,
            "git-repository",
            settings_action_row(
                cols,
                "settings.repository_root",
                &fit_path(&root),
                vec![action_button(
                    state,
                    kp,
                    "git.refresh",
                    "settings.refresh",
                    |s| {
                        s.settings_select_pane(crate::state::SettingsPane::Git);
                    },
                )],
            ),
        ),
        settings_info_row("settings.branch", fit(&branch)),
        settings_info_row("settings.remote", fit_path(&remote)),
        settings_group_marker_desc(
            "settings.identity",
            "settings.git_author_name_and_email_from_your_configuration",
        ),
        anchored(
            state,
            kp,
            "git-identity",
            settings_info_row("settings.git_identity", fit(&identity)),
        ),
        anchored(
            state,
            kp,
            "git-worktrees",
            settings_info_row(
                "settings.worktrees",
                if loading {
                    "…".to_owned()
                } else {
                    tr_args(
                        "settings.worktrees_changed",
                        &[
                            ("worktrees", Arg::Str(&worktrees)),
                            ("changed", Arg::Str(&changed)),
                        ],
                    )
                },
            ),
        ),
    ]
}

/// What a trust row shows and does.
struct TrustSpec {
    title: &'static str,
    id: &'static str,
    status: WorkspaceMcpTrust,
    absent: &'static str,
    detail: &'static str,
    trust: fn(&mut State),
    untrust: fn(&mut State),
}

/// Status text and trust buttons shared by the hooks and MCP rows.
fn trust_row(state: &State, kp: &str, cols: SettingsCols, spec: &TrustSpec) -> El {
    let id = spec.id;
    let detail = tr(spec.detail);
    let (text, buttons) = match spec.status {
        WorkspaceMcpTrust::NoFile => (tr(spec.absent), Vec::new()),
        WorkspaceMcpTrust::Trusted => (
            tr_args(
                "settings.trusted_detail",
                &[
                    ("trusted", Arg::Str(&tr("settings.trusted"))),
                    ("detail", Arg::Str(&detail)),
                ],
            ),
            vec![action_button(
                state,
                kp,
                &format!("{id}.untrust"),
                "settings.untrust",
                spec.untrust,
            )],
        ),
        WorkspaceMcpTrust::Pending { changed } => (
            tr_args(
                "settings.trusted_detail",
                &[
                    (
                        "trusted",
                        Arg::Str(&tr(if changed {
                            "settings.changed_since_trusted"
                        } else {
                            "settings.pending_approval"
                        })),
                    ),
                    ("detail", Arg::Str(&detail)),
                ],
            ),
            vec![action_button(
                state,
                kp,
                &format!("{id}.trust"),
                "settings.trust",
                spec.trust,
            )],
        ),
    };
    settings_action_row(cols, spec.title, &text, buttons)
}

/// The commands the user always allows here, each with what it is bound to and Revoke.
fn approval_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "chat_agents.approval.saved_title",
        "chat_agents.approval.saved_detail",
    )];
    let approvals = state.settings_ui().git().approvals();
    if approvals.is_empty() {
        rows.push(anchored(
            state,
            kp,
            "repo-approvals",
            settings_info_row("chat_agents.approval.saved_none", String::new()),
        ));
    }
    for (index, approval) in approvals.iter().enumerate() {
        let revoke = action_button(
            state,
            kp,
            &format!("repo.approval.revoke.{index}"),
            "chat_agents.approval.saved_forget",
            move |s: &mut State| s.revoke_saved_approval(index),
        );
        let width = (cols.content_w - 160.0).max(120.0);
        let row = settings_action_row(
            cols,
            &fit_text(&approval.command, FS_BODY, width, false),
            &approval.bound_to,
            vec![revoke],
        );
        rows.push(if index == 0 {
            anchored(state, kp, "repo-approvals", row)
        } else {
            row
        });
    }
    rows
}

/// The project variables: one row each with Remove, then the field that adds one.
fn env_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "review_loop.env.title",
        "review_loop.env.detail",
    )];
    for (index, var) in state.settings_ui().git().repo_env().iter().enumerate() {
        let shared = var.shared;
        let name = var.name.clone();
        let scope = if shared {
            tr_args(
                "review_loop.env.shared_value",
                &[("value", Arg::Str(&var.value))],
            )
        } else {
            tr("review_loop.env.local")
        };
        let remove = action_button(
            state,
            kp,
            &format!("repo.env.remove.{index}"),
            "review_loop.env.remove",
            move |s: &mut State| s.settings_repo_env_remove(shared, &name),
        );
        rows.push(settings_action_row(cols, &var.name, &scope, vec![remove]));
    }
    let buttons = vec![
        action_button(
            state,
            kp,
            "repo.env.add_local",
            "review_loop.env.add_local",
            |s: &mut State| s.settings_repo_env_add(false),
        ),
        action_button(
            state,
            kp,
            "repo.env.add_shared",
            "review_loop.env.add_shared",
            |s: &mut State| s.settings_repo_env_add(true),
        ),
    ];
    // The field takes its own line over the two buttons, so it never shrinks to fit them.
    let buttons_w = controls_width(&buttons).min(cols.content_w - 8.0);
    let field = text_field(
        state,
        kp,
        SettingsField::RepoEnv,
        "STAGE=local", // i18n-ignore
        buttons_w,
    );
    let field_h = match field.style.height {
        Size::Fixed(h) => h,
        _ => 32.0,
    };
    let button_h = 28.0;
    let control_h = field_h + 8.0 + button_h;
    let control = col()
        .size(Size::Fixed(buttons_w), Size::Fixed(control_h))
        .gap(SPACE_MD)
        .child(field)
        .child(
            row()
                .size(Size::Fixed(buttons_w), Size::Fixed(button_h))
                .gap(SPACE_SM)
                .align(Align::Center)
                .children(buttons),
        );
    rows.push(anchored(
        state,
        kp,
        "repo-env",
        settings_control_row(
            cols,
            &tr("review_loop.env.add"),
            &tr("review_loop.env.add_detail"),
            control,
            buttons_w,
            control_h,
        ),
    ));
    rows
}

fn repo_field_row(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    title: &str,
    description: &str,
    field: SettingsField,
    placeholder: &str,
) -> El {
    let width = if cols.stacked {
        (cols.content_w - 8.0).max(120.0)
    } else {
        232.0
    };
    settings_action_row(
        cols,
        title,
        description,
        vec![text_field(state, kp, field, placeholder, width)],
    )
}

fn fit_args_worktrees(n: usize) -> String {
    tr_args(
        "settings.n_plural_one_worktree_other_worktrees",
        &[("n", Arg::Usize(n))],
    )
}

fn group_has_rows(state: &State, root: &str) -> bool {
    state
        .workspace_list_view()
        .groups
        .iter()
        .any(|group| group.root == root && !group.rows.is_empty())
}

pub(in crate::view) fn repository_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "settings_a.repo.projects",
        "settings_a.repo.projects_desc",
    )];
    let project_rows = project_rows(state, cols, kp);
    if project_rows.is_empty() {
        rows.push(settings_info_row(
            "settings_a.repo.no_projects",
            String::new(),
        ));
    } else {
        rows.extend(project_rows);
    }
    rows.extend(repository_fact_rows(state, cols, kp));
    rows.extend(config_rows(state, cols, kp));
    rows.extend(trust_rows(state, cols, kp));
    rows.extend(workspace_rows(state, cols, kp));
    rows.extend(approval_rows(state, cols, kp));
    rows.extend(env_rows(state, cols, kp));
    rows.extend(super::git_behavior::repository_git_rows(state, cols, kp));
    rows
}

/// Each project with its repositories, then the repositories outside any project.
fn project_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
    let repo_row = |id: &str, name: &str, root: &str, count: usize, indent: bool| -> El {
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
    };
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
            out.push(repo_row(&project.id, &member.name, root, total, true));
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
        out.push(repo_row("workspace", &name, &root, total, false));
    }

    out
}

/// Base branch, scripts and the settings file of the repository.
fn config_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let git = state.settings_ui().git();
    let repo_root = git.repo_root().to_owned();
    let repo_file = if repo_root.is_empty() {
        ".lumen/repo.json".to_owned()
    } else {
        state.tilde_path(&format!("{repo_root}/.lumen/repo.json"))
    };
    vec![
        settings_group_marker_desc(
            "settings.repository_settings",
            "settings.base_branch_setup_script_and_extra_files_for_new_worktrees",
        ),
        anchored(
            state,
            kp,
            "repo-default-base",
            repo_field_row(
                state,
                cols,
                kp,
                "settings.default_base_branch",
                "settings.branch_or_ref_new_worktrees_start_from_empty_asks_git",
                SettingsField::RepoBase,
                "main",
            ),
        ),
        repo_field_row(
            state,
            cols,
            kp,
            "task.settings.prefix",
            "task.settings.prefix_desc",
            SettingsField::RepoPrefix,
            "feat/",
        ),
        anchored(
            state,
            kp,
            "repo-setup-script",
            repo_field_row(
                state,
                cols,
                kp,
                "settings.setup_script",
                "settings.shell_command_run_inside_each_new_worktree_once_this_file_is_tru",
                SettingsField::RepoScript,
                "settings.npm_ci",
            ),
        ),
        anchored(
            state,
            kp,
            "repo-setup-timeout",
            settings_action_row(
                cols,
                "settings.setup_timeout",
                "settings.seconds_the_setup_script_may_run_before_it_is_stopped",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::RepoTimeout,
                        "300",
                        if cols.stacked { 80.0 } else { 96.0 },
                    ),
                    El::text("s", FS_LABEL, crate::view::theme::muted()).size(
                        Size::Fixed(text_width_px("s", FS_LABEL, false) + 1.0),
                        Size::Fixed(17.0),
                    ),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "repo-include-globs",
            repo_field_row(
                state,
                cols,
                kp,
                "settings.include_globs",
                "settings.comma_separated_globs_of_extra_files_copied_into_new_worktrees",
                SettingsField::RepoGlobs,
                "settings.env_config_toml",
            ),
        ),
        anchored(
            state,
            kp,
            "repo-run-script",
            repo_field_row(
                state,
                cols,
                kp,
                "review_loop.settings.run_script",
                "review_loop.settings.run_script_detail",
                SettingsField::RepoRun,
                "review_loop.settings.run_script_example",
            ),
        ),
        anchored(
            state,
            kp,
            "repo-settings-save",
            settings_action_row(
                cols,
                "settings.repository_settings_file",
                &crate::view::inspector::fit_path::fit_middle(
                    &repo_file,
                    FS_LABEL,
                    (cols.content_w - 160.0).max(120.0),
                    false,
                ),
                vec![action_button(
                    state,
                    kp,
                    "repo.settings.save",
                    "settings.save_settings",
                    |s| s.settings_repo_save(),
                )],
            ),
        ),
    ]
}

/// Which of the repository's own files this workspace lets run.
fn trust_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let git = state.settings_ui().git();
    vec![
        settings_group_marker_desc(
            "settings.trust",
            "settings.allow_this_workspace_s_settings_hooks_and_mcp_servers_to_run",
        ),
        anchored(
            state,
            kp,
            "repo-file-trust",
            trust_row(
                state,
                kp,
                cols,
                &TrustSpec {
                    title: "settings.repository_settings",
                    id: "repo.file",
                    status: git.repo_trust(),
                    absent: "settings.no_lumen_repo_json_in_this_repository",
                    detail: "settings.its_setup_script_runs_in_new_worktrees",
                    trust: State::repo_settings_trust_workspace,
                    untrust: State::repo_settings_untrust_workspace,
                },
            ),
        ),
        anchored(
            state,
            kp,
            "hooks",
            trust_row(
                state,
                kp,
                cols,
                &TrustSpec {
                    title: "settings.workspace_hooks",
                    id: "repo.hooks",
                    status: git.hooks(),
                    absent: "settings.no_lumen_hooks_json_in_this_workspace",
                    detail: "settings.runs_on_the_events_it_names",
                    trust: State::hooks_trust_workspace,
                    untrust: State::hooks_untrust_workspace,
                },
            ),
        ),
        anchored(
            state,
            kp,
            "repo-mcp",
            trust_row(
                state,
                kp,
                cols,
                &TrustSpec {
                    title: "settings.workspace_mcp_trust",
                    id: "repo.mcp",
                    status: state.settings_ui().mcp().trust(),
                    absent: "settings.no_mcp_json_in_this_workspace",
                    detail: "settings.servers_start_when_a_tool_needs_them",
                    trust: State::mcp_trust_workspace,
                    untrust: State::mcp_untrust_workspace,
                },
            ),
        ),
    ]
}

/// Settings that belong to the open workspace.
fn workspace_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let git = state.settings_ui().git();
    let include = match git.include_entries() {
        Some(n) => tr_args(
            "settings.n_plural_one_worktreeinclude_lists_path_copied_into_new_worktree",
            &[("n", Arg::Usize(n))],
        ),
        None => tr("settings.no_worktreeinclude_file"),
    };
    let checkpoint = match state
        .active_workspace_meta()
        .filter(|meta| !meta.comment.is_empty() || !meta.status.is_empty())
    {
        Some(meta) => {
            let status = if meta.status.is_empty() {
                "todo"
            } else {
                meta.status.as_str()
            };
            if meta.comment.is_empty() {
                status.to_owned()
            } else {
                tr_args(
                    "settings.status_comment",
                    &[
                        ("status", Arg::Str(status)),
                        ("comment", Arg::Str(&meta.comment)),
                    ],
                )
            }
        }
        None => tr("settings.none_yet_set_one_with_worktree_set_comment"),
    };
    vec![
        settings_group_marker_desc(
            "settings.this_workspace",
            "settings.mute_notifications_and_inspect_files_copied_into_worktrees",
        ),
        anchored(
            state,
            kp,
            "repo-notifications",
            settings_switch_row(
                state,
                cols,
                "settings.mute_this_workspace",
                "settings.no_desktop_notifications_from_this_workspace",
                state.workspace_muted(),
                &format!("{kp}settings.repo.mute"),
                State::set_workspace_muted,
            ),
        ),
        anchored(
            state,
            kp,
            "worktreeinclude",
            settings_info_row(
                "settings.worktree_include_file",
                fit_text(&include, FS_LABEL, budget(cols), false),
            ),
        ),
        anchored(
            state,
            kp,
            "checkpoint",
            settings_info_row(
                "settings.checkpoint",
                fit_text(&checkpoint, FS_LABEL, budget(cols), false),
            ),
        ),
        settings_group_marker_desc(
            "Sidebar",                                                                  // i18n-ignore
            "Hide this project from the sidebar. You can show it again from Settings.", // i18n-ignore
        ),
        anchored(
            state,
            kp,
            "repo-hidden",
            settings_switch_row(
                state,
                cols,
                "Hide from sidebar",                   // i18n-ignore
                "Hide this project from the sidebar.", // i18n-ignore
                state.settings_hidden_repo(),
                &format!("{kp}settings.repo.hidden"),
                State::settings_set_hidden_repo,
            ),
        ),
    ]
}
