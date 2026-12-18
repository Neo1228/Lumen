//! Git and Repository panes: what git says about the workspace, and the per-workspace trust,
//! mute and checkpoint settings.

use crate::state::{SettingsField, WorkspaceMcpTrust};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, text_field};
use crate::view::settings::i18n::{count, lang, tr};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
    settings_switch_row,
};
use crate::view::text::fit_text;
use crate::view::theme::FS_LABEL;

fn budget(cols: SettingsCols) -> f32 {
    (cols.content_w - 32.0).max(120.0)
}

pub(super) fn git_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let git = state.settings_ui().git();
    let fit = |text: &str| fit_text(text, FS_LABEL, budget(cols), false);
    let loading = git.loading() && !git.loaded();
    let root = if loading {
        "…".to_owned()
    } else if git.root().is_empty() {
        tr("Not inside a git repository").into_owned()
    } else {
        git.root().to_owned()
    };
    let remote = if loading {
        "…".to_owned()
    } else if git.remote().is_empty() {
        tr("No origin remote").into_owned()
    } else {
        git.remote().to_owned()
    };
    let identity = if git.user().is_empty() && git.email().is_empty() {
        tr("Not set").into_owned()
    } else {
        format!("{} <{}>", git.user(), git.email())
    };
    let branch = state
        .workspace_branch()
        .unwrap_or_else(|| tr("Not inside a git repository").into_owned());
    let (worktrees, changed) = match lang() {
        crate::state::Language::En => (
            count(git.worktrees(), "worktree", "worktrees", "개"),
            count(git.changed(), "changed file", "changed files", "개"),
        ),
        crate::state::Language::Ko => (
            format!("워크트리 {}개", git.worktrees()),
            format!("변경된 파일 {}개", git.changed()),
        ),
    };
    vec![
        settings_group_marker("Repository"),
        anchored(
            state,
            kp,
            "git-repository",
            settings_action_row(
                cols,
                "Repository root",
                &fit(&root),
                vec![action_button(state, kp, "git.refresh", "Refresh", |s| {
                    s.settings_select_pane(crate::state::SettingsPane::Git);
                })],
            ),
        ),
        settings_info_row("Branch", fit(&branch)),
        settings_info_row("Remote", fit(&remote)),
        settings_group_marker("Identity"),
        anchored(
            state,
            kp,
            "git-identity",
            settings_info_row("Git identity", fit(&identity)),
        ),
        anchored(
            state,
            kp,
            "git-worktrees",
            settings_info_row(
                "Worktrees",
                if loading {
                    "…".to_owned()
                } else {
                    format!("{worktrees} · {changed}")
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
        WorkspaceMcpTrust::NoFile => (tr(spec.absent).into_owned(), Vec::new()),
        WorkspaceMcpTrust::Trusted => (
            format!("{} · {detail}", tr("Trusted")),
            vec![action_button(
                state,
                kp,
                &format!("{id}.untrust"),
                "Untrust",
                spec.untrust,
            )],
        ),
        WorkspaceMcpTrust::Pending { changed } => (
            format!(
                "{} · {detail}",
                tr(if changed {
                    "Changed since trusted"
                } else {
                    "Pending approval"
                })
            ),
            vec![action_button(
                state,
                kp,
                &format!("{id}.trust"),
                "Trust",
                spec.trust,
            )],
        ),
    };
    settings_action_row(
        cols,
        spec.title,
        &fit_text(&text, FS_LABEL, (cols.content_w - 130.0).max(80.0), false),
        buttons,
    )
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

pub(super) fn repository_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let git = state.settings_ui().git();
    let include = match git.include_entries() {
        Some(n) => match lang() {
            crate::state::Language::En => format!(
                ".worktreeinclude lists {n} {} copied into new worktrees",
                if n == 1 { "path" } else { "paths" }
            ),
            crate::state::Language::Ko => {
                format!(".worktreeinclude: 새 워크트리에 복사할 경로 {n}개")
            }
        },
        None => match lang() {
            crate::state::Language::En => "No .worktreeinclude file".to_owned(),
            crate::state::Language::Ko => ".worktreeinclude 파일 없음".to_owned(),
        },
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
                format!("{status} · {}", meta.comment)
            }
        }
        None => match lang() {
            crate::state::Language::En => {
                "None yet · set one with /worktree set --comment".to_owned()
            }
            crate::state::Language::Ko => "아직 없음 · /worktree set --comment 로 설정".to_owned(),
        },
    };
    let repo_root = git.repo_root().to_owned();
    let repo_file = if repo_root.is_empty() {
        ".lumen/repo.json".to_owned()
    } else {
        format!("{repo_root}/.lumen/repo.json")
    };
    vec![
        settings_group_marker("Repository settings"),
        anchored(
            state,
            kp,
            "repo-default-base",
            repo_field_row(
                state,
                cols,
                kp,
                "Default base branch",
                "Branch or ref new worktrees start from; empty asks Git.",
                SettingsField::RepoBase,
                "main",
            ),
        ),
        anchored(
            state,
            kp,
            "repo-setup-script",
            repo_field_row(
                state,
                cols,
                kp,
                "Setup script",
                "Shell command run inside each new worktree once this file is trusted.",
                SettingsField::RepoScript,
                "npm ci",
            ),
        ),
        anchored(
            state,
            kp,
            "repo-setup-timeout",
            repo_field_row(
                state,
                cols,
                kp,
                "Setup timeout",
                "Seconds the setup script may run before it is stopped.",
                SettingsField::RepoTimeout,
                "300",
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
                "Include globs",
                "Comma-separated globs of extra files copied into new worktrees.",
                SettingsField::RepoGlobs,
                ".env*, config/*.toml",
            ),
        ),
        anchored(
            state,
            kp,
            "repo-settings-save",
            settings_action_row(
                cols,
                "Repository settings file",
                &fit_text(&repo_file, FS_LABEL, budget(cols), false),
                vec![action_button(
                    state,
                    kp,
                    "repo.settings.save",
                    "Save settings",
                    |s| s.settings_repo_save(),
                )],
            ),
        ),
        settings_group_marker("Trust"),
        anchored(
            state,
            kp,
            "repo-file-trust",
            trust_row(
                state,
                kp,
                cols,
                &TrustSpec {
                    title: "Repository settings",
                    id: "repo.file",
                    status: git.repo_trust(),
                    absent: "No .lumen/repo.json in this repository",
                    detail: "its setup script runs in new worktrees",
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
                    title: "Workspace hooks",
                    id: "repo.hooks",
                    status: git.hooks(),
                    absent: "No .lumen/hooks.json in this workspace",
                    detail: "runs on the events it names",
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
                    title: "Workspace MCP trust",
                    id: "repo.mcp",
                    status: state.settings_ui().mcp().trust(),
                    absent: "No mcp.json in this workspace",
                    detail: "servers start when a tool needs them",
                    trust: State::mcp_trust_workspace,
                    untrust: State::mcp_untrust_workspace,
                },
            ),
        ),
        settings_group_marker("This workspace"),
        anchored(
            state,
            kp,
            "repo-notifications",
            settings_switch_row(
                state,
                cols,
                "Mute this workspace",
                "No desktop notifications from this workspace.",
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
                "Worktree include file",
                fit_text(&include, FS_LABEL, budget(cols), false),
            ),
        ),
        anchored(
            state,
            kp,
            "checkpoint",
            settings_info_row(
                "Checkpoint",
                fit_text(&checkpoint, FS_LABEL, budget(cols), false),
            ),
        ),
    ]
}
