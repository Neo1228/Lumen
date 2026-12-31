//! `worktree create` and its setup command.

use super::*;

pub(crate) fn validate_worktree_name(name: &str) -> Result<(), CliError> {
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

pub(crate) fn validate_branch(branch: &str) -> Result<(), CliError> {
    lumen_workspace::worktree::validate_branch_name(branch).map_err(invalid_argument)
}

pub(crate) fn validate_base(base: &str) -> Result<(), CliError> {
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

pub(crate) fn validate_timeout(raw: &str) -> Result<u32, CliError> {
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

pub(crate) fn link_kind_label(kind: lumen_state::LinkKind) -> &'static str {
    match kind {
        lumen_state::LinkKind::Issue => "issue",
        lumen_state::LinkKind::PullRequest => "pull_request",
    }
}

pub(crate) fn worktree_create(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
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
    let (name, branch, base) = worktree_names(&parsed, linked.as_ref(), &settings.default_base)?;
    let sparse = sparse_paths(parsed.value("--sparse"), &settings)?;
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
        name,
        branch: branch.clone(),
        base: base.unwrap_or_default().trim().to_owned(),
        fetch,
        sparse: sparse.clone(),
        include_globs: settings.include_globs,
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
    let data = resolved_data_dir(data_dir);
    let mut warnings = if run_setup {
        let explicit_script = parsed
            .value("--setup-script")
            .map(str::trim)
            .filter(|script| !script.is_empty());
        run_setup_in(
            &data,
            &repo_canon,
            &dest_canon,
            &branch,
            explicit_script,
            setup_timeout,
        )
    } else {
        Vec::new()
    };
    warnings.extend(tell_plugins(&data, &repo_canon, &dest_canon, &branch));
    for warning in &warnings {
        eprintln!("lumen: setup warning: {warning}");
    }
    let answers = ask_prompts(&prompts, &dest_canon, data_dir, json_out)?;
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
        println!("{}", super::super::json_result(&payload)?);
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

/// The worktree name, its branch and the base, from the flags or the linked item.
fn worktree_names(
    parsed: &spec::Parsed,
    linked: Option<&lumen_state::LinkedItem>,
    default_base: &str,
) -> Result<(String, String, Option<String>), CliError> {
    let name = match parsed.value("--name") {
        Some(name) => name.to_owned(),
        None => linked
            .map(lumen_state::LinkedItem::worktree_name)
            .ok_or_else(|| invalid_argument("worktree create requires --name <name>"))?,
    };
    validate_worktree_name(&name)?;
    let branch = match parsed.value("--branch") {
        Some(branch) => branch.to_owned(),
        None => linked
            .map(lumen_state::linked_branch_name)
            .unwrap_or_else(|| name.clone()),
    };
    validate_branch(&branch)?;
    let base = parsed
        .value("--base")
        .map(str::to_owned)
        .or_else(|| {
            linked
                .map(|item| item.base_ref.clone())
                .filter(|base| !base.trim().is_empty())
        })
        .or_else(|| (!default_base.trim().is_empty()).then(|| default_base.to_owned()));
    if let Some(base) = &base {
        validate_base(base)?;
    }
    Ok((name, branch, base))
}

/// Run each prompt in the new worktree and collect the answers for `--json`.
fn ask_prompts(
    prompts: &[String],
    dest: &Path,
    data_dir: Option<&Path>,
    json_out: bool,
) -> Result<Vec<Value>, CliError> {
    let mut answers = Vec::new();
    for (index, prompt) in prompts.iter().enumerate() {
        let answer = super::super::ask::ask_once(
            prompt,
            Some(dest),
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
    Ok(answers)
}

/// The paths a sparse checkout keeps: a named preset or a comma separated list.
fn sparse_paths(
    wanted: Option<&str>,
    settings: &lumen_workspace::repo_config::RepoSettings,
) -> Result<Vec<String>, CliError> {
    let sparse: Vec<String> = match wanted {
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
    Ok(sparse)
}

fn created_payload(repo: &Path, dest: &Path, branch: &str) -> Value {
    json!({
        "event": SETUP_EVENT,
        "workspace": dest.to_string_lossy(),
        "repository": repo.to_string_lossy(),
        "branch": branch,
    })
}

/// Tell the plugins of `repo` about its new worktree `dest`; returns what went wrong.
pub(crate) fn tell_plugins(data: &Path, repo: &Path, dest: &Path, branch: &str) -> Vec<String> {
    let payload = created_payload(repo, dest, branch);
    lumen_workspace::plugins::v2::standalone::announce(data, repo, dest, SETUP_EVENT, &payload)
}

/// Run the trusted setup hooks and setup script of `repo` inside its new worktree `dest`,
/// printing their output to stderr; returns what went wrong. `explicit_script` replaces the
/// repository's script.
pub(crate) fn run_setup_in(
    data: &Path,
    repo: &Path,
    dest: &Path,
    branch: &str,
    explicit_script: Option<&str>,
    setup_timeout: Option<u32>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    let settings = lumen_workspace::repo_config::load(repo);
    let payload = created_payload(repo, dest, branch).to_string();
    let cancel = AtomicBool::new(false);
    let env = lumen_workspace::worktree_env::env_for(data, dest);
    let hooks = lumen_workspace::hooks::event_hooks(data, repo, SETUP_EVENT);
    let mut sink = |stream: lumen_workspace::hooks::HookStream, line: &str| {
        if stream == lumen_workspace::hooks::HookStream::Stderr {
            eprintln!("! {line}");
        } else {
            eprintln!("{line}");
        }
    };
    if !hooks.is_empty() {
        for outcome in lumen_workspace::hooks::run_commands_streaming(
            dest,
            SETUP_EVENT,
            &payload,
            &env,
            &hooks,
            &cancel,
            &mut sink,
        ) {
            if !outcome.ok {
                warnings.push(outcome.failure_line());
            }
        }
    }
    let trusted = lumen_workspace::repo_config::load_trusted(data, repo);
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
        let outcome = lumen_workspace::hooks::run_shell_streaming(
            &lumen_workspace::hooks::Script {
                cwd: dest,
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
            warnings.push(outcome.failure_line());
        }
    }
    warnings
}
