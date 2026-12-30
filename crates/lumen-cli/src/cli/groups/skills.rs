//! `lumen skills`.

use super::*;

pub(crate) fn skills(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let mut state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
    let entries = skill_entries(&mut state);
    match sub {
        "list" | "installed" => {
            let rows: Vec<Value> = entries
                .iter()
                .filter(|entry| {
                    sub == "list" || entry.freshness != lumen_state::SkillFreshness::Local
                })
                .map(|entry| {
                    json!({
                        "name": entry.name,
                        "description": entry.description,
                        "kind": format!("{:?}", entry.kind).to_lowercase(),
                        "path": entry.path.display().to_string(),
                        "enabled": entry.enabled,
                        "needsReview": entry.review.held,
                        "warnings": entry.review.warnings,
                        "tokens": entry.review.tokens,
                    })
                })
                .collect();
            emit(&json!({"skills": rows}), json_out, || {
                for row in &rows {
                    println!("{}  {}", row["name"], row["description"]);
                }
            })
        }
        "get" => {
            let topic = parsed
                .value("--topic")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument("skills get requires a topic"))?;
            let entry = entries
                .iter()
                .find(|entry| entry.name == topic)
                .ok_or_else(|| CliError::coded("not_found", format!("no skill '{topic}'")))?;
            let text = std::fs::read_to_string(&entry.path)
                .map_err(|err| CliError::coded("io", err.to_string()))?;
            if json_out {
                println!(
                    "{}",
                    json_result(&json!({"name": entry.name, "markdown": text}))?
                );
            } else {
                print!("{text}");
            }
            Ok(0)
        }
        "install" | "update" => {
            let mut requested: Vec<String> = parsed
                .values("--skill")
                .into_iter()
                .map(str::to_owned)
                .collect();
            requested.extend(parsed.positionals.iter().cloned());
            let all = parsed.has("--all");
            if requested.is_empty() && !all {
                return Err(invalid_argument(format!(
                    "skills {sub} requires --skill SKILL or --all"
                )));
            }
            let dry_run = parsed.has("--dry-run");
            let force = parsed.has("--force");
            let local = parsed.has("--local");
            let agent = parsed.value("--agent");
            let root = if local {
                std::env::current_dir()
                    .map_err(|err| CliError::coded("io", err.to_string()))?
                    .join(".lumen")
                    .join("skills")
            } else {
                let home = lumen_core::proc::home_dir()
                    .ok_or_else(|| CliError::coded("io", "cannot find home directory"))?;
                let dir_name = match agent.map(str::to_ascii_lowercase).as_deref() {
                    // Not a CLI: the folder several CLIs share.
                    Some("agents") => ".agents",
                    Some("claude-code") => ".claude",
                    Some(id) => lumen_state::agent_spec(id)
                        .and_then(|spec| spec.skills_dir)
                        .unwrap_or(".lumen"),
                    None => ".lumen",
                };
                home.join(dir_name).join("skills")
            };
            let sources = requested;
            if sources.is_empty() {
                // Installed names are not sources: nothing to update them from.
                return Err(CliError::coded(
                    "unavailable",
                    "no bundled skill guides are shipped with this build",
                ));
            }
            let mut installed = Vec::new();
            let mut state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
            for source in &sources {
                let fetched = source.contains("://") || source.starts_with("git@");
                if !fetched && !Path::new(source).exists() {
                    return Err(CliError::coded(
                        "not_found",
                        format!("no bundled skill or file '{source}'"),
                    ));
                }
                let (name, target) = skill_target(&root, source)?;
                if target.exists() && !force && !dry_run {
                    return Err(CliError::coded(
                        "already_exists",
                        format!("{} exists; pass --force to replace it", target.display()),
                    ));
                }
                if dry_run {
                    installed.push(json!({"skill": source, "name": name, "path": target.display().to_string(), "dry_run": true}));
                    continue;
                }
                if Path::new(source).exists() {
                    let _ = std::fs::create_dir_all(&root);
                    let staging = target.with_file_name(format!(".{name}.install"));
                    let _ = std::fs::remove_dir_all(&staging);
                    let src = Path::new(source);
                    if src.is_dir() {
                        copy_tree(src, &staging)?;
                    } else {
                        std::fs::create_dir_all(&staging)
                            .map_err(|err| CliError::coded("io", err.to_string()))?;
                        std::fs::copy(
                            src,
                            staging.join(
                                src.file_name()
                                    .unwrap_or_else(|| std::ffi::OsStr::new("SKILL.md")),
                            ),
                        )
                        .map_err(|err| CliError::coded("io", err.to_string()))?;
                    }
                    if target.exists() {
                        std::fs::remove_dir_all(&target)
                            .map_err(|err| CliError::coded("io", err.to_string()))?;
                    }
                    std::fs::rename(&staging, &target)
                        .map_err(|err| CliError::coded("io", err.to_string()))?;
                    installed.push(json!({"skill": source, "name": name, "path": target.display().to_string()}));
                } else {
                    state
                        .skills_install_from(source)
                        .map_err(|err| CliError::coded("invalid", err))?;
                    installed.push(json!({"skill": source, "name": name}));
                }
            }
            emit(
                &json!({"installed": installed, "workspace": root.display().to_string(), "dry_run": dry_run}),
                json_out,
                || {
                    for row in &installed {
                        println!(
                            "{} {}{}",
                            if dry_run {
                                "would install"
                            } else {
                                "installed"
                            },
                            row["name"],
                            row["path"]
                                .as_str()
                                .map(|p| format!(" -> {p}"))
                                .unwrap_or_default()
                        );
                    }
                },
            )
        }
        "remove" => {
            let requested = parsed
                .value("--skill")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument("skills remove requires --skill SKILL"))?;
            let matches: Vec<String> = entries
                .iter()
                .filter(|entry| {
                    entry.name == requested || entry.path.display().to_string() == requested
                })
                .map(|entry| entry.path.to_string_lossy().into_owned())
                .collect();
            let path = match matches.as_slice() {
                [only] => only,
                [] => {
                    return Err(CliError::coded(
                        "not_found",
                        format!("no skill '{requested}'"),
                    ));
                }
                _ => {
                    return Err(invalid_argument(format!(
                        "several skills are named '{requested}'; pass one path: {}",
                        matches.join(", ")
                    )));
                }
            };
            let removed = state
                .skills_remove_path(path)
                .map_err(|err| CliError::coded("invalid", err))?;
            let removed = removed.display().to_string();
            emit(&json!({"removed": removed}), json_out, || {
                println!("moved to the Trash: {removed}");
            })
        }
        "share" => {
            let requested = parsed
                .value("--skill")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument("skills share requires --skill SKILL"))?;
            let path = entries
                .iter()
                .find(|entry| {
                    entry.name == requested || entry.path.display().to_string() == requested
                })
                .map(|entry| entry.path.display().to_string())
                .unwrap_or(requested);
            let mut state = lumen_state::State::headless_with_data_dir(dir.to_path_buf());
            if !state.pane_prefs().share_allow_publish {
                return Err(CliError::coded(
                    "permission",
                    "publishing skill links is off; turn on Settings > Sharing > Allow agents and the Lumen CLI to publish skill links",
                ));
            }
            let shown = state
                .skills_share_path(&path)
                .ok_or_else(|| CliError::coded("io", "could not publish the skill bundle"))?;
            emit(&json!({"shared": shown}), json_out, || println!("{shown}"))
        }
        other => Err(invalid_argument(format!(
            "unknown skills subcommand '{other}'"
        ))),
    }
}

/// Folder name and destination for installing `source` under `root`.
///
/// `.` and `..` have no file name of their own, so the source is resolved first: otherwise
/// `--force` would delete the skills folder or its parent.
/// Every skill on disk. A fresh headless state has not scanned yet.
pub(crate) fn skill_entries(state: &mut lumen_state::State) -> Vec<lumen_state::SkillEntry> {
    state.skills_refresh();
    state.skills_all()
}

pub(crate) fn skill_target(root: &Path, source: &str) -> Result<(String, PathBuf), CliError> {
    let resolved = Path::new(source).canonicalize().ok();
    let path = resolved.as_deref().unwrap_or(Path::new(source));
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|name| name != "." && name != "..")
        .ok_or_else(|| invalid_argument(format!("'{source}' does not name a skill folder")))?;
    // Copying a folder that holds the destination would copy into itself.
    if let Some(resolved) = &resolved
        && root
            .ancestors()
            .find_map(|dir| dir.canonicalize().ok())
            .is_some_and(|dir| dir.starts_with(resolved))
    {
        return Err(invalid_argument(format!(
            "'{source}' contains the folder skills are installed into"
        )));
    }
    let target = root.join(&name);
    Ok((name, target))
}

pub(crate) fn copy_tree(src: &Path, dst: &Path) -> Result<(), CliError> {
    std::fs::create_dir_all(dst).map_err(|err| CliError::coded("io", err.to_string()))?;
    for entry in std::fs::read_dir(src).map_err(|err| CliError::coded("io", err.to_string()))? {
        let entry = entry.map_err(|err| CliError::coded("io", err.to_string()))?;
        let target = dst.join(entry.file_name());
        if entry
            .file_type()
            .map_err(|err| CliError::coded("io", err.to_string()))?
            .is_dir()
        {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)
                .map_err(|err| CliError::coded("io", err.to_string()))?;
        }
    }
    Ok(())
}
