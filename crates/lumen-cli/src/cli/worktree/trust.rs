//! `worktree trust`.

use super::*;

/// `lumen worktree trust --repo PATH [--hooks] [--untrust] [--json]`.
pub(crate) fn worktree_trust(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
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
    // Gate commands this trust lets run outside the command sandbox.
    let unsandboxed = if hooks && trusted {
        std::fs::read_to_string(&file)
            .map(|text| lumen_workspace::hook_gate::unsandboxed(&text))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    // Keys that look like events and never run, such as a misspelt gate.
    let unknown = if hooks && trusted {
        std::fs::read_to_string(&file)
            .map(|text| lumen_workspace::hooks::unknown_events(&text))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let payload = json!({
        "repo": repo_canon.to_string_lossy(),
        "kind": if hooks { "hooks" } else { "repo" },
        "file": file.to_string_lossy(),
        "trusted": trusted,
        "unsandboxed": unsandboxed,
        "unknownEvents": unknown,
    });
    if parsed.has("--json") {
        println!("{}", super::super::json_result(&payload)?);
    } else {
        println!(
            "{} {}",
            file.display(),
            if trusted { "trusted" } else { "untrusted" }
        );
        for command in &unsandboxed {
            println!("runs outside the command sandbox: {command}");
        }
        for event in &unknown {
            println!("unknown event, never runs: {event}");
        }
    }
    Ok(0)
}
