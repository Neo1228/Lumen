//! `worktree set`, hidden entries and settings.

use super::*;

/// `lumen worktree set`: say what a workspace is doing. The running app (or the next one to
/// start) shows the comment and status on the workspace's card.
pub(crate) fn worktree_set(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let parsed = spec::parse(subcommand("set")?, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "unexpected argument '{extra}' for worktree set; pass the text with --comment"
        )));
    }
    let comment = parsed.value("--comment").map(str::to_owned);
    let status = parsed.value("--status").map(str::to_owned);
    if comment.is_none() && status.is_none() {
        return Err(invalid_argument(
            "worktree set requires --comment <text> or --status <token>",
        ));
    }
    if let Some(status) = &status
        && !status
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(invalid_argument(
            "--status takes letters, digits, '-' and '_' only",
        ));
    }
    let workspace = match (parsed.value("--name"), parsed.value("--repo")) {
        (Some(name), Some(repo)) => {
            let repo = PathBuf::from(repo);
            ensure_repo_root(&repo)?;
            PathBuf::from(find_target(&repo, Some(name), None)?.1.path)
        }
        (Some(_), None) => return Err(invalid_argument("--name requires --repo <path>")),
        (None, _) => {
            let dir = parsed.value("--path").unwrap_or(".");
            // Cards are per checkout: a folder inside one means that checkout.
            run_git(Path::new(dir), &["rev-parse", "--show-toplevel"])
                .map_or_else(|_| PathBuf::from(dir), |top| PathBuf::from(top.trim()))
        }
    };
    let workspace = lumen_core::paths::canonicalize(&workspace)
        .ok()
        .filter(|path| path.is_dir())
        .ok_or_else(|| invalid_argument("the workspace folder does not exist"))?
        .to_string_lossy()
        .into_owned();
    lumen_companion::cli_queue::enqueue(
        &resolved_data_dir(data_dir),
        lumen_companion::cli_queue::CliRequest::SetCheckpoint {
            workspace: workspace.clone(),
            comment: comment.clone(),
            status: status.clone(),
        },
    )
    .map_err(CliError::from)?;
    if parsed.has("--json") {
        let payload = json!({ "path": workspace, "comment": comment, "status": status });
        println!("{}", super::super::json_result(&payload)?);
    } else {
        println!("Workspace {workspace} updated");
    }
    Ok(0)
}

/// Sleep or archive a worktree, or clear the mark with `--wake` / `--restore`.
pub(crate) fn worktree_hidden(
    args: &[String],
    data_dir: Option<&Path>,
    sleep: bool,
) -> Result<i32, CliError> {
    let command = if sleep { "sleep" } else { "archive" };
    let parsed = spec::parse(subcommand(command)?, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "unexpected argument '{extra}' for worktree {command}"
        )));
    }
    let repo_arg = parsed
        .value("--repo")
        .ok_or_else(|| invalid_argument(format!("worktree {command} requires --repo <path>")))?;
    let repo = PathBuf::from(repo_arg);
    ensure_repo_root(&repo)?;
    let repo_canon = lumen_core::paths::canonicalize(&repo)
        .map_err(|err| invalid_argument(format!("repo '{repo_arg}' is not accessible: {err}")))?;
    let (position, entry) =
        find_target(&repo_canon, parsed.value("--name"), parsed.value("--path"))?;
    if position == 0 && !parsed.has(if sleep { "--wake" } else { "--restore" }) {
        return Err(invalid_argument(
            "the main working tree cannot be hidden; pass a linked worktree",
        ));
    }
    let data = resolved_data_dir(data_dir);
    let clear = parsed.has(if sleep { "--wake" } else { "--restore" });
    let kind = if clear {
        None
    } else if sleep {
        Some(lumen_state::HiddenKind::Sleeping)
    } else {
        Some(lumen_state::HiddenKind::Archived)
    };
    lumen_state::set_hidden_kind(&data, Path::new(&entry.path), kind)
        .map_err(|err| CliError::from(format!("could not save workspace state: {err}")))?;
    let state = match kind {
        Some(lumen_state::HiddenKind::Sleeping) => "sleeping",
        Some(lumen_state::HiddenKind::Archived) => "archived",
        None => "awake",
    };
    let json_out = parsed.has("--json");
    let payload = json!({
        "path": entry.path,
        "branch": entry.branch,
        "state": state,
        "sleeping": kind == Some(lumen_state::HiddenKind::Sleeping),
        "archived": kind == Some(lumen_state::HiddenKind::Archived),
    });
    if json_out {
        println!("{}", super::super::json_result(&payload)?);
    } else {
        println!("Workspace {} is {state}", entry.path);
    }
    Ok(0)
}

/// `lumen worktree settings --repo PATH [--base REF] [--setup-script CMD] [--setup-timeout N]
/// [--include-globs LIST] [--json]`.
pub(crate) fn worktree_settings(args: &[String]) -> Result<i32, CliError> {
    let parsed = spec::parse(subcommand("settings")?, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "unexpected argument '{extra}' for worktree settings"
        )));
    }
    let repo_arg = parsed
        .value("--repo")
        .ok_or_else(|| invalid_argument("worktree settings requires --repo <path>"))?;
    let repo = PathBuf::from(repo_arg);
    ensure_repo_root(&repo)?;
    let repo_canon = lumen_core::paths::canonicalize(&repo)
        .map_err(|err| invalid_argument(format!("repo '{repo_arg}' is not accessible: {err}")))?;
    let mut settings = lumen_workspace::repo_config::load(&repo_canon);
    let mut changed = false;
    if let Some(base) = parsed.value("--base") {
        settings.default_base = base.trim().to_owned();
        changed = true;
    }
    if let Some(prefix) = parsed.value("--branch-prefix") {
        settings.branch_prefix = prefix.trim().to_owned();
        changed = true;
    }
    if let Some(script) = parsed.value("--setup-script") {
        settings.setup_script = script.trim().to_owned();
        changed = true;
    }
    if let Some(timeout) = parsed.value("--setup-timeout") {
        settings.setup_timeout_seconds = validate_timeout(timeout)?;
        changed = true;
    }
    if let Some(globs) = parsed.value("--include-globs") {
        settings.include_globs = lumen_workspace::repo_config::split_globs(globs);
        changed = true;
    }
    if changed {
        settings.normalize();
        lumen_workspace::repo_config::save(&repo_canon, &settings).map_err(|err| {
            invalid_argument(format!("could not save repository settings: {err}"))
        })?;
    }
    let payload = json!({
        "repo": repo_canon.to_string_lossy(),
        "defaultBase": settings.default_base,
        "branchPrefix": settings.branch_prefix,
        "setupScript": settings.setup_script,
        "setupTimeoutSeconds": settings.setup_timeout_seconds,
        "includeGlobs": settings.include_globs,
        "sparsePresets": settings.sparse_presets,
    });
    if parsed.has("--json") {
        println!("{}", super::super::json_result(&payload)?);
    } else {
        println!("Repository: {}", repo_canon.display());
        println!("defaultBase={}", settings.default_base);
        println!("branchPrefix={}", settings.branch_prefix);
        println!("setupScript={}", settings.setup_script);
        println!("setupTimeoutSeconds={}", settings.setup_timeout_seconds);
        println!("includeGlobs={}", settings.include_globs.join(", "));
        println!("sparsePresets={}", settings.sparse_presets.len());
    }
    Ok(0)
}
