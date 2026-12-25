//! `lumen worktree list|create|set|remove|sleep|archive|settings|trust`: git worktree management with
//! strict argument validation, plus the workspace settings, setup, link and sleep state the
//! desktop app uses.

use crate::error::CliError;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde_json::{Value, json};

use super::git::{ensure_repo_root, run_git};
use super::{invalid_argument, spec};

const MAX_WORKTREE_NAME: usize = 64;
const DEFAULT_SETUP_TIMEOUT_SECS: u32 = 300;
const MAX_SETUP_TIMEOUT_SECS: u32 = 3_600;
const SETUP_EVENT: &str = lumen_workspace::hooks::SETUP_EVENT;

pub(super) fn run_worktree(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Err(invalid_argument(
            "usage: lumen worktree <list|create|set|remove|sleep|archive|settings|trust> [options]",
        ));
    };
    match subcommand {
        "list" => worktree_list(&args[1..], data_dir),
        "create" => worktree_create(&args[1..], data_dir),
        "set" => worktree_set(&args[1..], data_dir),
        "remove" => worktree_remove(&args[1..], data_dir),
        "sleep" => worktree_hidden(&args[1..], data_dir, true),
        "archive" => worktree_hidden(&args[1..], data_dir, false),
        "settings" => worktree_settings(&args[1..]),
        "trust" => worktree_trust(&args[1..], data_dir),
        other => Err(invalid_argument(format!(
            "unknown worktree subcommand '{other}'. Try: lumen help"
        ))),
    }
}

fn resolved_data_dir(data_dir: Option<&Path>) -> PathBuf {
    data_dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WorktreeEntry {
    pub(super) path: String,
    pub(super) head: String,
    pub(super) branch: Option<String>,
    pub(super) bare: bool,
    pub(super) detached: bool,
    pub(super) locked: bool,
    pub(super) prunable: bool,
}

impl WorktreeEntry {
    pub(super) fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "head": self.head,
            "branch": self.branch,
            "bare": self.bare,
            "detached": self.detached,
            "locked": self.locked,
            "prunable": self.prunable,
        })
    }
}

pub(super) fn parse_worktree_porcelain(output: &str) -> Vec<WorktreeEntry> {
    let mut entries = Vec::new();
    let mut current: Option<WorktreeEntry> = None;
    let flush = |entry: &mut Option<WorktreeEntry>, entries: &mut Vec<WorktreeEntry>| {
        if let Some(done) = entry.take()
            && !done.path.is_empty()
        {
            entries.push(done);
        }
    };
    for raw_line in output.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            flush(&mut current, &mut entries);
            continue;
        }
        if let Some(path) = line.strip_prefix("worktree ") {
            flush(&mut current, &mut entries);
            current = Some(WorktreeEntry {
                path: path.to_owned(),
                head: String::new(),
                branch: None,
                bare: false,
                detached: false,
                locked: false,
                prunable: false,
            });
            continue;
        }
        let Some(entry) = current.as_mut() else {
            continue;
        };
        if let Some(head) = line.strip_prefix("HEAD ") {
            entry.head = head.trim().to_owned();
        } else if let Some(branch) = line.strip_prefix("branch ") {
            let branch = branch.trim();
            entry.branch = Some(
                branch
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch)
                    .to_owned(),
            );
        } else if line == "bare" {
            entry.bare = true;
        } else if line == "detached" {
            entry.detached = true;
        } else if line == "locked" || line.starts_with("locked ") {
            entry.locked = true;
        } else if line == "prunable" || line.starts_with("prunable ") {
            entry.prunable = true;
        }
    }
    flush(&mut current, &mut entries);
    entries
}

fn parse_repo_and_json(args: &[String], command: &str) -> Result<(String, bool), CliError> {
    let parsed = spec::parse(subcommand(command)?, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "unexpected argument '{extra}' for worktree {command}"
        )));
    }
    let Some(repo) = parsed
        .value("--repo")
        .filter(|value| !value.trim().is_empty())
    else {
        return Err(invalid_argument(format!(
            "worktree {command} requires --repo <path>"
        )));
    };
    Ok((repo.to_owned(), parsed.has("--json")))
}

/// The table entry of `lumen worktree <name>`.
fn subcommand(name: &str) -> Result<&'static spec::Command, CliError> {
    Ok(spec::find(&["worktree".to_owned(), name.to_owned()])
        .map(|(command, _)| command)
        .ok_or_else(|| format!("internal: `worktree {name}` is missing from the command table"))?)
}

fn worktree_list(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let (repo_arg, json_out) = parse_repo_and_json(args, "list")?;
    let repo = PathBuf::from(repo_arg);
    ensure_repo_root(&repo)?;
    let output = run_git(&repo, lumen_core::git::WORKTREE_LIST_PORCELAIN)?;
    let entries = parse_worktree_porcelain(&output);
    let data = resolved_data_dir(data_dir);
    if json_out {
        let rows: Vec<Value> = entries
            .iter()
            .map(|entry| {
                let mut value = entry.to_json();
                if let Some(object) = value.as_object_mut() {
                    let hidden = lumen_state::hidden_kind_for(&data, Path::new(&entry.path));
                    object.insert(
                        "sleeping".into(),
                        json!(hidden == Some(lumen_state::HiddenKind::Sleeping)),
                    );
                    object.insert(
                        "archived".into(),
                        json!(hidden == Some(lumen_state::HiddenKind::Archived)),
                    );
                    if let Some(kind) = hidden {
                        object.insert("state".into(), json!(kind.label()));
                    }
                }
                value
            })
            .collect();
        println!("{}", super::json_result(&json!(rows))?);
    } else {
        for entry in &entries {
            let branch = match (&entry.branch, entry.detached) {
                (Some(branch), _) => branch.as_str(),
                (None, true) => "(detached)",
                (None, false) => "(unknown)",
            };
            let mut flags = Vec::new();
            if entry.bare {
                flags.push("bare");
            }
            if entry.locked {
                flags.push("locked");
            }
            if entry.prunable {
                flags.push("prunable");
            }
            if let Some(kind) = lumen_state::hidden_kind_for(&data, Path::new(&entry.path)) {
                flags.push(match kind {
                    lumen_state::HiddenKind::Sleeping => "sleeping",
                    lumen_state::HiddenKind::Archived => "archived",
                });
            }
            let suffix = if flags.is_empty() {
                String::new()
            } else {
                format!("\t[{}]", flags.join(","))
            };
            println!("{}\t{}\t{}{suffix}", entry.path, branch, entry.head);
        }
    }
    Ok(0)
}

pub(super) fn validate_worktree_name(name: &str) -> Result<(), CliError> {
    if name.is_empty() || name.chars().count() > MAX_WORKTREE_NAME {
        return Err(invalid_argument(format!(
            "worktree name must be 1..{MAX_WORKTREE_NAME} characters"
        )));
    }
    if name == "." || name == ".." || name.contains("..") {
        return Err(invalid_argument(
            "worktree name must not contain path traversal",
        ));
    }
    if name.contains('/') || name.contains('\\') {
        return Err(invalid_argument(
            "worktree name must not contain path separators",
        ));
    }
    let valid = name.bytes().enumerate().all(|(index, byte)| match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-' => true,
        b'.' => index > 0,
        _ => false,
    });
    let starts_ok = name
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric());
    if !valid || !starts_ok {
        return Err(invalid_argument(format!(
            "worktree name '{name}' must be a safe slug (letters, digits, '.', '_', '-')"
        )));
    }
    Ok(())
}

fn validate_branch(branch: &str) -> Result<(), CliError> {
    lumen_workspace::worktree::validate_branch_name(branch).map_err(invalid_argument)
}

fn validate_base(base: &str) -> Result<(), CliError> {
    if base.trim().is_empty() {
        return Err(invalid_argument("--base must not be empty"));
    }
    if base.starts_with('-') {
        return Err(invalid_argument("--base must not start with '-'"));
    }
    if base.chars().any(char::is_control) {
        return Err(invalid_argument(
            "--base must not contain control characters",
        ));
    }
    Ok(())
}

/// Split a comma-separated list, keeping commas inside `{a,b}` groups together.
fn split_globs(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut brace = 0usize;
    let mut class = false;
    for ch in raw.chars() {
        match ch {
            '{' if !class => {
                brace += 1;
                current.push(ch);
            }
            '}' if !class => {
                brace = brace.saturating_sub(1);
                current.push(ch);
            }
            '[' if !class => {
                class = true;
                current.push(ch);
            }
            ']' if class => {
                class = false;
                current.push(ch);
            }
            ',' if !class && brace == 0 => {
                let trimmed = current.trim();
                if !trimmed.is_empty() {
                    out.push(trimmed.to_owned());
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_owned());
    }
    out
}

fn validate_timeout(raw: &str) -> Result<u32, CliError> {
    let seconds: u32 = raw
        .trim()
        .parse()
        .map_err(|_| invalid_argument("--setup-timeout expects a whole number of seconds"))?;
    if seconds == 0 || seconds > MAX_SETUP_TIMEOUT_SECS {
        return Err(invalid_argument(format!(
            "--setup-timeout must be 1..{MAX_SETUP_TIMEOUT_SECS} seconds"
        )));
    }
    Ok(seconds)
}

fn describe_failure(outcome: &lumen_workspace::hooks::HookOutcome) -> String {
    if outcome.cancelled {
        return format!("`{}` cancelled", outcome.command);
    }
    if outcome.timed_out {
        return format!("`{}` timed out", outcome.command);
    }
    let reason = outcome
        .stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .or_else(|| {
            outcome
                .stdout
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
        })
        .unwrap_or("failed");
    let reason: String = reason.chars().take(120).collect();
    format!("`{}` {reason}", outcome.command)
}

fn link_kind_label(kind: lumen_state::LinkKind) -> &'static str {
    match kind {
        lumen_state::LinkKind::Issue => "issue",
        lumen_state::LinkKind::PullRequest => "pull_request",
    }
}

fn worktree_create(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let parsed = spec::parse(subcommand("create")?, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "unexpected argument '{extra}' for worktree create"
        )));
    }
    let repo_arg = parsed
        .value("--repo")
        .map(str::to_owned)
        .ok_or_else(|| invalid_argument("worktree create requires --repo <path>"))?;
    let json_out = parsed.has("--json");
    let fetch = parsed.has("--fetch");
    let run_setup = !parsed.has("--no-setup");
    let setup_timeout = parsed
        .value("--setup-timeout")
        .map(validate_timeout)
        .transpose()?;
    let prompts: Vec<String> = parsed
        .values("--prompt")
        .into_iter()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .collect();
    ensure_repo_root(Path::new(&repo_arg))?;
    let repo_canon = lumen_core::paths::canonicalize(&repo_arg)
        .map_err(|err| invalid_argument(format!("repo '{repo_arg}' is not accessible: {err}")))?;
    if !repo_canon.is_dir() {
        return Err(invalid_argument(format!(
            "repo is not a directory: {}",
            repo_canon.display()
        )));
    }
    let settings = lumen_workspace::repo_config::load(&repo_canon);
    let linked = parsed
        .value("--link")
        .map(|selector| {
            lumen_state::fetch_linked_item(&repo_canon, selector)
                .map_err(|err| CliError::from(format!("error: link_failed: {err}")))
        })
        .transpose()?;
    let name = match parsed.value("--name") {
        Some(name) => name.to_owned(),
        None => linked
            .as_ref()
            .map(lumen_state::LinkedItem::worktree_name)
            .ok_or_else(|| invalid_argument("worktree create requires --name <name>"))?,
    };
    validate_worktree_name(&name)?;
    let branch = match parsed.value("--branch") {
        Some(branch) => branch.to_owned(),
        None => linked
            .as_ref()
            .map(lumen_state::LinkedItem::branch_name)
            .unwrap_or_else(|| name.clone()),
    };
    validate_branch(&branch)?;
    let base = parsed
        .value("--base")
        .map(str::to_owned)
        .or_else(|| {
            linked
                .as_ref()
                .map(|item| item.base_ref.clone())
                .filter(|base| !base.trim().is_empty())
        })
        .or_else(|| {
            (!settings.default_base.trim().is_empty()).then(|| settings.default_base.clone())
        });
    if let Some(base) = &base {
        validate_base(base)?;
    }
    let sparse: Vec<String> = match parsed.value("--sparse") {
        Some(raw) => {
            let raw = raw.trim();
            if raw.is_empty() {
                return Err(invalid_argument("--sparse must not be empty"));
            }
            if let Some(preset) = settings
                .sparse_presets
                .iter()
                .find(|preset| preset.name.eq_ignore_ascii_case(raw))
            {
                preset.paths.clone()
            } else {
                raw.split(',')
                    .map(str::trim)
                    .filter(|path| !path.is_empty())
                    .map(str::to_owned)
                    .collect()
            }
        }
        None => Vec::new(),
    };
    for path in &sparse {
        lumen_workspace::repo_config::validates_sparse_path(path)
            .map_err(|reason| invalid_argument(format!("--sparse: {reason}")))?;
    }
    // Same place as the app's `/worktree new`: next to the repository, never inside it (a
    // nested checkout would show up as untracked content of the main working tree).
    // `Settings > General > Workspace folder` moves it (`general.json` of the data directory).
    let placement = lumen_workspace::placement::load(&resolved_data_dir(data_dir));
    let home = lumen_core::proc::home_dir();
    let dest = placement
        .destination(&repo_canon, &name, home.as_deref())
        .ok_or_else(|| invalid_argument("cannot place a worktree in the workspace folder"))?;
    if dest.exists() {
        return Err(format!(
            "error: already_exists: worktree destination exists: {}",
            dest.display()
        )
        .into());
    }
    let spec = lumen_workspace::worktree_scan::CreateSpec {
        name: name.clone(),
        branch: branch.clone(),
        base: base.clone().unwrap_or_default().trim().to_owned(),
        fetch,
        sparse: sparse.clone(),
        include_globs: settings.include_globs.clone(),
        placement,
        home,
    };
    if let Some(problem) = lumen_workspace::worktree_scan::validate_spec(&repo_canon, &spec) {
        if problem.contains("already exists") {
            return Err(CliError::coded("already_exists", problem));
        }
        return Err(invalid_argument(problem));
    }
    let dest = lumen_workspace::worktree_scan::create(&repo_canon, &spec)
        .map_err(|err| CliError::git_failed(format!("git worktree add failed: {err}")))?;
    let head = run_git(&dest, lumen_core::git::REV_PARSE_HEAD)
        .map(|value| value.trim().to_owned())
        .unwrap_or_default();
    let dest_canon = lumen_core::paths::canonicalize(&dest).unwrap_or_else(|_| dest.clone());
    let mut warnings = Vec::new();
    let data = resolved_data_dir(data_dir);
    if run_setup {
        let payload = json!({
            "event": SETUP_EVENT,
            "workspace": dest_canon.to_string_lossy(),
            "repository": repo_canon.to_string_lossy(),
            "branch": branch,
        })
        .to_string();
        let cancel = AtomicBool::new(false);
        let env = lumen_workspace::worktree_env::env_for(&data, &dest_canon);
        let hooks = lumen_workspace::hooks::event_hooks(&data, &repo_canon, SETUP_EVENT);
        if !hooks.is_empty() {
            let mut sink = |stream: lumen_workspace::hooks::HookStream, line: &str| {
                if stream == lumen_workspace::hooks::HookStream::Stderr {
                    eprintln!("! {line}");
                } else {
                    eprintln!("{line}");
                }
            };
            for outcome in lumen_workspace::hooks::run_commands_streaming(
                &dest_canon,
                SETUP_EVENT,
                &payload,
                &env,
                &hooks,
                &cancel,
                &mut sink,
            ) {
                if !outcome.ok {
                    warnings.push(describe_failure(&outcome));
                }
            }
        }
        let explicit_script = parsed
            .value("--setup-script")
            .map(str::trim)
            .filter(|script| !script.is_empty());
        let trusted = lumen_workspace::repo_config::load_trusted(&data, &repo_canon);
        let (script, timeout) = if let Some(script) = explicit_script {
            (
                Some(script.to_owned()),
                Duration::from_secs(u64::from(
                    setup_timeout.unwrap_or(DEFAULT_SETUP_TIMEOUT_SECS),
                )),
            )
        } else if let Some(trusted) = trusted
            && !trusted.setup_script.trim().is_empty()
        {
            let seconds = setup_timeout.unwrap_or_else(|| {
                trusted
                    .setup_timeout_seconds
                    .clamp(1, MAX_SETUP_TIMEOUT_SECS)
            });
            (
                Some(trusted.setup_script.trim().to_owned()),
                Duration::from_secs(u64::from(seconds)),
            )
        } else {
            if !settings.setup_script.trim().is_empty() {
                warnings.push(
                    "repository setup script skipped: .lumen/repo.json is not trusted · run `lumen worktree trust --repo PATH`"
                        .to_owned(),
                );
            }
            (None, Duration::from_secs(0))
        };
        if let Some(script) = script {
            let mut sink = |stream: lumen_workspace::hooks::HookStream, line: &str| {
                if stream == lumen_workspace::hooks::HookStream::Stderr {
                    eprintln!("! {line}");
                } else {
                    eprintln!("{line}");
                }
            };
            let outcome = lumen_workspace::hooks::run_shell_streaming(
                &lumen_workspace::hooks::Script {
                    cwd: &dest_canon,
                    command: &script,
                    env: &env,
                },
                SETUP_EVENT,
                &payload,
                timeout,
                &cancel,
                &mut sink,
            );
            if !outcome.ok {
                warnings.push(describe_failure(&outcome));
            }
        }
    }
    for warning in &warnings {
        eprintln!("lumen: setup warning: {warning}");
    }
    let mut answers = Vec::new();
    for (index, prompt) in prompts.iter().enumerate() {
        let answer = super::ask::ask_once(
            prompt,
            Some(&dest_canon),
            data_dir,
            lumen_state::ApprovalMode::Deny,
            index == 0,
        )?;
        if json_out {
            answers.push(json!({ "text": answer.text, "error": answer.error }));
        } else {
            println!("{}", answer.text);
        }
        if let Some(failure) = &answer.failure {
            eprintln!("lumen: turn failed: {failure}");
        }
    }
    let link_value = linked.as_ref().map(|item| {
        json!({
            "kind": link_kind_label(item.kind),
            "number": item.number,
            "title": item.title,
            "url": item.url,
        })
    });
    let prompt_value = linked
        .as_ref()
        .filter(|_| prompts.is_empty())
        .map(lumen_state::LinkedItem::prompt_text);
    let payload = json!({
        "path": dest_canon.to_string_lossy(),
        "branch": branch,
        "repo": repo_canon.to_string_lossy(),
        "head": head,
        "base": spec.base,
        "fetch": fetch,
        "sparse": sparse,
        "setup_warnings": warnings,
        "prompts": prompts.len(),
        "answers": answers,
        "link": link_value,
        "prompt": prompt_value,
    });
    if json_out {
        println!("{}", super::json_result(&payload)?);
    } else {
        println!(
            "Created worktree {} on branch {} ({})",
            dest_canon.display(),
            branch,
            if head.is_empty() {
                "unknown HEAD"
            } else {
                head.as_str()
            }
        );
        if let Some(item) = &linked {
            println!("Linked: {}", item.label());
        }
        if let Some(prompt) = prompt_value {
            println!("Prompt: {prompt}");
        }
    }
    Ok(0)
}

/// `lumen worktree remove --repo PATH (--name NAME | --path DIR) [--delete-branch] [--force] [--json]`.
fn worktree_remove(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let parsed = spec::parse(subcommand("remove")?, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "unexpected argument '{extra}' for worktree remove"
        )));
    }
    let repo = parsed.value("--repo").map(str::to_owned);
    let name = parsed.value("--name").map(str::to_owned);
    let path = parsed.value("--path").map(str::to_owned);
    let (delete_branch, force, json_out) = (
        parsed.has("--delete-branch"),
        parsed.has("--force"),
        parsed.has("--json"),
    );
    let repo_arg =
        repo.ok_or_else(|| invalid_argument("worktree remove requires --repo <path>"))?;
    let repo = PathBuf::from(&repo_arg);
    ensure_repo_root(&repo)?;
    let repo_canon = lumen_core::paths::canonicalize(&repo)
        .map_err(|err| invalid_argument(format!("repo '{repo_arg}' is not accessible: {err}")))?;
    let (position, entry) = find_target(&repo_canon, name.as_deref(), path.as_deref())?;
    // `git worktree list` always names the main working tree first.
    if position == 0 {
        return Err(invalid_argument(
            "refusing to remove the main working tree; pass a linked worktree",
        ));
    }
    if !force && Path::new(&entry.path).is_dir() {
        let lost = lumen_workspace::worktree_scan::ignored_losses(Path::new(&entry.path))
            .map_err(|err| CliError::coded("git_failed", err.to_string()))?;
        if !lost.is_empty() {
            return Err(invalid_argument(format!(
                "the worktree holds ignored files found nowhere else: {} (pass --force to delete them)",
                lost.join(", ")
            )));
        }
    }
    if !force {
        lumen_workspace::repo_config::run_archive(
            &resolved_data_dir(data_dir),
            &repo_canon,
            Path::new(&entry.path),
        )
        .map_err(invalid_argument)?;
    }
    let mut git_args = vec!["worktree", "remove"];
    if force {
        git_args.push("--force");
    }
    git_args.push(entry.path.as_str());
    run_git(&repo_canon, &git_args)?;
    let mut branch_deleted = false;
    if delete_branch && let Some(branch) = entry.branch.as_deref() {
        run_git(
            &repo_canon,
            &["branch", if force { "-D" } else { "-d" }, "--", branch],
        )?;
        branch_deleted = true;
    }
    let data = resolved_data_dir(data_dir);
    let _ = lumen_state::set_hidden_kind(&data, Path::new(&entry.path), None);
    let payload = json!({
        "removed": entry.path,
        "branch": entry.branch,
        "branch_deleted": branch_deleted,
        "repo": repo_canon.to_string_lossy(),
    });
    if json_out {
        println!("{}", super::json_result(&payload)?);
    } else {
        println!(
            "Removed worktree {}{}",
            entry.path,
            match (&entry.branch, branch_deleted) {
                (Some(branch), true) => format!(" and branch {branch}"),
                (Some(branch), false) => format!(" (branch {branch} kept)"),
                (None, _) => String::new(),
            }
        );
    }
    Ok(0)
}

fn find_target(
    repo: &Path,
    name: Option<&str>,
    path: Option<&str>,
) -> Result<(usize, WorktreeEntry), CliError> {
    if name.is_some() == path.is_some() {
        return Err(invalid_argument(
            "pass exactly one of --name <name> or --path <dir>",
        ));
    }
    if let Some(name) = name {
        validate_worktree_name(name)?;
    }
    let listing = run_git(repo, lumen_core::git::WORKTREE_LIST_PORCELAIN)?;
    let entries = parse_worktree_porcelain(&listing);
    let wanted = match (name, path) {
        (Some(name), _) => Wanted::Name(name.to_owned(), repo.to_path_buf()),
        (None, Some(path)) => Wanted::Path(
            lumen_core::paths::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path)),
        ),
        (None, None) => return Err(invalid_argument("pass --name or --path")),
    };
    let (position, entry) = entries
        .iter()
        .enumerate()
        .find(|(_, entry)| wanted.matches(&entry.path))
        .ok_or_else(|| {
            CliError::coded(
                "not_found",
                format!("no linked worktree matches {}", wanted.describe()),
            )
        })?;
    Ok((position, entry.clone()))
}

/// `lumen worktree set`: say what a workspace is doing. The running app (or the next one to
/// start) shows the comment and status on the workspace's card.
fn worktree_set(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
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
        println!("{}", super::json_result(&payload)?);
    } else {
        println!("Workspace {workspace} updated");
    }
    Ok(0)
}

/// Sleep or archive a worktree, or clear the mark with `--wake` / `--restore`.
fn worktree_hidden(args: &[String], data_dir: Option<&Path>, sleep: bool) -> Result<i32, CliError> {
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
        println!("{}", super::json_result(&payload)?);
    } else {
        println!("Workspace {} is {state}", entry.path);
    }
    Ok(0)
}

/// `lumen worktree settings --repo PATH [--base REF] [--setup-script CMD] [--setup-timeout N]
/// [--include-globs LIST] [--json]`.
fn worktree_settings(args: &[String]) -> Result<i32, CliError> {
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
    if let Some(script) = parsed.value("--setup-script") {
        settings.setup_script = script.trim().to_owned();
        changed = true;
    }
    if let Some(timeout) = parsed.value("--setup-timeout") {
        settings.setup_timeout_seconds = validate_timeout(timeout)?;
        changed = true;
    }
    if let Some(globs) = parsed.value("--include-globs") {
        settings.include_globs = split_globs(globs);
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
        "setupScript": settings.setup_script,
        "setupTimeoutSeconds": settings.setup_timeout_seconds,
        "includeGlobs": settings.include_globs,
        "sparsePresets": settings.sparse_presets,
    });
    if parsed.has("--json") {
        println!("{}", super::json_result(&payload)?);
    } else {
        println!("Repository: {}", repo_canon.display());
        println!("defaultBase={}", settings.default_base);
        println!("setupScript={}", settings.setup_script);
        println!("setupTimeoutSeconds={}", settings.setup_timeout_seconds);
        println!("includeGlobs={}", settings.include_globs.join(", "));
        println!("sparsePresets={}", settings.sparse_presets.len());
    }
    Ok(0)
}

/// `lumen worktree trust --repo PATH [--hooks] [--untrust] [--json]`.
fn worktree_trust(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let parsed = spec::parse(subcommand("trust")?, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "unexpected argument '{extra}' for worktree trust"
        )));
    }
    let repo_arg = parsed
        .value("--repo")
        .ok_or_else(|| invalid_argument("worktree trust requires --repo <path>"))?;
    let repo = PathBuf::from(repo_arg);
    ensure_repo_root(&repo)?;
    let repo_canon = lumen_core::paths::canonicalize(&repo)
        .map_err(|err| invalid_argument(format!("repo '{repo_arg}' is not accessible: {err}")))?;
    let data = resolved_data_dir(data_dir);
    let hooks = parsed.has("--hooks");
    let untrust = parsed.has("--untrust");
    let file = if hooks {
        lumen_workspace::hooks::hooks_file(&repo_canon)
    } else {
        lumen_workspace::repo_config::repo_file(&repo_canon)
    };
    let trusted = if hooks {
        if untrust {
            lumen_workspace::hooks::untrust(&data, &repo_canon)
                .map_err(|err| CliError::from(format!("error: trust_failed: {err}")))?;
            false
        } else if let Some(pending) = lumen_workspace::hooks::pending_trust(&data, &repo_canon) {
            lumen_workspace::hooks::trust(&data, &pending)
                .map_err(|err| CliError::from(format!("error: trust_failed: {err}")))?;
            true
        } else if file.is_file() {
            true
        } else {
            return Err(CliError::coded(
                "not_found",
                format!("no .lumen/hooks.json in {}", repo_canon.display()),
            ));
        }
    } else if untrust {
        lumen_workspace::repo_config::untrust(&data, &repo_canon)
            .map_err(|err| CliError::from(format!("error: trust_failed: {err}")))?;
        false
    } else {
        match lumen_workspace::repo_config::trust_state(&data, &repo_canon) {
            Ok(lumen_workspace::repo_config::TrustState::Trusted) => true,
            Ok(lumen_workspace::repo_config::TrustState::Pending { .. }) => {
                let pending = lumen_workspace::repo_config::pending_trust(&data, &repo_canon)
                    .ok_or_else(|| {
                        CliError::from("error: trust_failed: settings could not be read".to_owned())
                    })?;
                lumen_workspace::repo_config::trust(&data, &pending)
                    .map_err(|err| CliError::from(format!("error: trust_failed: {err}")))?;
                true
            }
            Ok(lumen_workspace::repo_config::TrustState::NoFile) => {
                return Err(CliError::coded(
                    "not_found",
                    format!("no .lumen/repo.json in {}", repo_canon.display()),
                ));
            }
            Err(err) => return Err(CliError::from(format!("error: trust_failed: {err}"))),
        }
    };
    let payload = json!({
        "repo": repo_canon.to_string_lossy(),
        "kind": if hooks { "hooks" } else { "repo" },
        "file": file.to_string_lossy(),
        "trusted": trusted,
    });
    if parsed.has("--json") {
        println!("{}", super::json_result(&payload)?);
    } else {
        println!(
            "{} {}",
            file.display(),
            if trusted { "trusted" } else { "untrusted" }
        );
    }
    Ok(0)
}

/// Which worktree `remove`/`sleep`/`archive` was asked for.
enum Wanted {
    /// `--name`: the app's sibling location, or the `.worktrees/<name>` and `.local/wt/<name>`
    /// directories older versions of `worktree create` used.
    Name(String, PathBuf),
    /// `--path`: a canonical directory.
    Path(PathBuf),
}

impl Wanted {
    fn matches(&self, listed: &str) -> bool {
        let listed =
            lumen_core::paths::canonicalize(listed).unwrap_or_else(|_| PathBuf::from(listed));
        match self {
            Self::Path(path) => &listed == path,
            Self::Name(name, repo) => {
                let sibling = lumen_workspace::worktree::sibling_destination(repo, name)
                    .and_then(|path| lumen_core::paths::canonicalize(path).ok());
                sibling.as_ref() == Some(&listed)
                    || [".worktrees", ".local/wt"]
                        .iter()
                        .any(|legacy| listed == repo.join(legacy).join(name))
            }
        }
    }

    fn describe(&self) -> String {
        match self {
            Self::Path(path) => path.display().to_string(),
            Self::Name(name, _) => format!("name '{name}'"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod validate_branch {
        use super::super::validate_branch;

        #[test]
        fn branch_validation_is_the_shared_branch_name_type() {
            assert_eq!(validate_branch("feature/login"), Ok(()));
            for bad in [
                "",
                "-x",
                "a b",
                "a..b",
                "/a",
                "a/",
                ".hidden",
                "topic.lock",
                "a:b",
            ] {
                let err = validate_branch(bad)
                    .err()
                    .map(|err| err.to_string())
                    .unwrap_or_default();
                assert!(
                    err.starts_with("error: invalid_argument: branch name"),
                    "{bad:?}: {err}"
                );
            }
        }
    }

    #[test]
    fn include_glob_splitting_keeps_brace_groups() {
        assert_eq!(
            split_globs("*.env, config/{a,b}.toml ,[xy].md,"),
            ["*.env", "config/{a,b}.toml", "[xy].md"]
        );
        assert!(split_globs(" ").is_empty());
    }

    #[test]
    fn repeatable_prompt_flags_keep_their_order() {
        let command = spec::find(&["worktree".to_owned(), "create".to_owned()])
            .map(|(command, _)| command)
            .expect("create command");
        let parsed = spec::parse(
            command,
            &[
                "--repo".to_owned(),
                "/repo".to_owned(),
                "--name".to_owned(),
                "feat".to_owned(),
                "--prompt".to_owned(),
                "one".to_owned(),
                "--prompt=two".to_owned(),
                "--fetch".to_owned(),
            ],
        )
        .expect("valid flags");
        assert_eq!(parsed.values("--prompt"), ["one", "two"]);
        assert!(parsed.has("--fetch"));
        assert_eq!(parsed.value("--name"), Some("feat"));
    }

    #[test]
    fn setup_timeout_validation_bounds_seconds() {
        assert_eq!(validate_timeout("300"), Ok(300));
        assert!(validate_timeout("0").is_err());
        assert!(validate_timeout("4000").is_err());
        assert!(validate_timeout("soon").is_err());
    }
}
