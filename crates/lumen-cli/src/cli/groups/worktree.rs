//! `lumen worktree`.

use super::*;

pub(crate) fn worktree(
    sub: &str,
    args: &[String],
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    match sub {
        "rm" | "create" | "set" | "remove" | "sleep" | "archive" | "settings" | "trust" => {
            let mut forwarded = args.get(1..).unwrap_or(&[]).to_vec();
            if sub == "rm" {
                forwarded[0] = "remove".to_owned();
            }
            super::super::worktree::run_worktree(&forwarded, Some(dir))
        }
        "current" => {
            let output = lumen_common::proc::command("git")
                .args(["rev-parse", "--show-toplevel"])
                .output()
                .map_err(|err| CliError::coded("git_failed", err.to_string()))?;
            if !output.status.success() {
                return Err(CliError::coded("git_failed", "not inside a git worktree"));
            }
            let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            emit(&json!({"worktree": path}), json_out, || println!("{path}"))
        }
        "list" | "ps" | "show" | "activate" => {
            if sub == "show" || sub == "activate" {
                let selector = flag(parsed, "--worktree")
                    .or_else(|| parsed.positionals.first().map(String::as_str))
                    .ok_or_else(|| {
                        invalid_argument(format!("worktree {sub} requires --worktree"))
                    })?;
                let target = resolve_worktree(selector)?;
                if sub == "activate" {
                    live(dir, "open.workspace", json!({"path": target}))?;
                    return emit(&json!({"activated": target}), json_out, || {
                        println!("activated {target}")
                    });
                }
                return emit(&json!({"worktree": target}), json_out, || {
                    println!("{target}")
                });
            }
            let mut forwarded = vec!["list".to_owned()];
            if json_out {
                forwarded.push("--json".to_owned());
            }
            if let Some(repo) = flag(parsed, "--repo") {
                forwarded.push("--repo".to_owned());
                forwarded.push(repo.to_owned());
            }
            super::super::worktree::run_worktree(&forwarded, Some(dir))
        }
        _ => Err(invalid_argument(format!(
            "unknown worktree subcommand '{sub}'"
        ))),
    }
}

pub(crate) fn resolve_worktree(selector: &str) -> Result<String, CliError> {
    let path = PathBuf::from(selector);
    lumen_core::paths::canonicalize(path)
        .map(|path| path.to_string_lossy().into_owned())
        .map_err(|_| CliError::coded("not_found", format!("no worktree matches '{selector}'")))
}
