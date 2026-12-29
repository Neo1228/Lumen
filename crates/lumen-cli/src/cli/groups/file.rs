//! `lumen file`.

use super::*;

pub(crate) fn file_extra(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    match sub {
        "diff" | "open" => {
            let path = parsed
                .positionals
                .first()
                .cloned()
                .or_else(|| parsed.value("--path").map(str::to_owned))
                .ok_or_else(|| invalid_argument(format!("file {sub} requires <path>")))?;
            let value = live(
                dir,
                "open.file",
                json!({ "path": path, "diff": sub == "diff" }),
            )?;
            emit(&value, json_out, || println!("opened {path}"))
        }
        "open-changed" => {
            let output = lumen_common::proc::command("git")
                .args([
                    "-C",
                    &std::env::current_dir()
                        .unwrap_or_default()
                        .to_string_lossy(),
                    "diff",
                    "--name-only",
                ])
                .output()
                .map_err(|err| CliError::coded("git_failed", err.to_string()))?;
            if !output.status.success() {
                return Err(CliError::coded(
                    "git_failed",
                    String::from_utf8_lossy(&output.stderr).trim().to_owned(),
                ));
            }
            let files: Vec<String> = String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::to_owned)
                .collect();
            for path in &files {
                live(dir, "open.file", json!({ "path": path }))?;
            }
            emit(
                &json!({ "opened": files.len(), "files": files }),
                json_out,
                || {
                    println!("opened {} changed files", files.len());
                },
            )
        }
        other => Err(invalid_argument(format!(
            "unknown file subcommand '{other}'"
        ))),
    }
}
