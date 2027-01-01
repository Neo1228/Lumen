//! `lumen repo` and `lumen project`.

use super::*;

pub(crate) fn repo(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let mut store = lumen_workspace::projects::load(dir);
    match sub {
        "list" => {
            let rows: Vec<Value> = store
                .projects
                .iter()
                .map(|project| {
                    json!({
                        "id": project.id,
                        "name": project.name,
                        "path": project.task_root,
                        "members": project.members,
                        "active": store.active.as_deref() == Some(project.id.as_str()),
                    })
                })
                .collect();
            emit(&json!({"repos": rows}), json_out, || {
                if rows.is_empty() {
                    println!("no repos registered");
                }
                for project in &store.projects {
                    println!("{}  {}  {}", project.id, project.name, project.task_root);
                }
            })
        }
        "add" => {
            let path = needed(parsed, "--path", "repo add")?;
            let root = PathBuf::from(path);
            let name = root
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("repo")
                .to_owned();
            let canonical = lumen_core::paths::canonicalize(&root)
                .unwrap_or(root)
                .to_string_lossy()
                .into_owned();
            let existing = store.projects.iter().position(|project| {
                project.task_root == canonical
                    || project
                        .members
                        .iter()
                        .any(|member| member.path == canonical)
            });
            let project = match existing {
                Some(index) => store.projects[index].clone(),
                None => {
                    let created = lumen_workspace::projects::create(&mut store, &name, &canonical)
                        .map_err(|err| CliError::coded("invalid", err))?;
                    store.projects.push(created.clone());
                    lumen_workspace::projects::save(&store)
                        .map_err(|err| CliError::coded("io", err))?;
                    created
                }
            };
            emit(&json!({"repo": project}), json_out, || {
                println!("registered {} at {}", project.name, project.task_root)
            })
        }
        "show" | "set-base-ref" | "search-refs" => {
            let selector = needed(parsed, "--repo", "repo")?;
            let index = store
                .projects
                .iter()
                .position(|project| {
                    project.id == selector
                        || project.name == selector
                        || project.task_root == selector
                })
                .ok_or_else(|| {
                    CliError::coded("not_found", format!("no repo matches '{selector}'"))
                })?;
            match sub {
                "show" => emit(&json!({"repo": store.projects[index]}), json_out, || {
                    let project = &store.projects[index];
                    println!("{}  {}  {}", project.id, project.name, project.task_root);
                }),
                "set-base-ref" => {
                    let reference = needed(parsed, "--ref", "repo set-base-ref")?.to_owned();
                    let root = PathBuf::from(&store.projects[index].task_root);
                    let mut settings = lumen_workspace::repo_config::load(&root);
                    settings.default_base = reference;
                    lumen_workspace::repo_config::save(&root, &settings)
                        .map_err(|err| CliError::coded("io", err))?;
                    let mut store = lumen_workspace::projects::load(dir);
                    if let Some(project) = store.projects.get_mut(index) {
                        for member in &mut project.members {
                            member.base_ref = settings.default_base.clone();
                        }
                        lumen_workspace::projects::save(&store)
                            .map_err(|err| CliError::coded("io", err))?;
                    }
                    emit(
                        &json!({"repo": selector, "base_ref": settings.default_base}),
                        json_out,
                        || println!("base ref for {selector}: {}", settings.default_base),
                    )
                }
                "search-refs" => {
                    let query = flag(parsed, "--query").unwrap_or("");
                    let root = &store.projects[index].task_root;
                    let output = lumen_common::proc::git_in(
                        root,
                        &["for-each-ref", "--format=%(refname:short)"],
                    )
                    .output()
                    .map_err(|err| CliError::coded("git_failed", err.to_string()))?;
                    let rows: Vec<String> = String::from_utf8_lossy(&output.stdout)
                        .lines()
                        .filter(|line| line.contains(query))
                        .take(200)
                        .map(str::to_owned)
                        .collect();
                    emit(&json!({"refs": rows}), json_out, || {
                        for row in &rows {
                            println!("{row}");
                        }
                    })
                }
                other => Err(invalid_argument(format!(
                    "unknown repo subcommand '{other}'"
                ))),
            }
        }
        _ => Err(invalid_argument(format!(
            "unknown repo subcommand '{sub}'. Try: lumen repo list"
        ))),
    }
}

pub(crate) fn project(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    if sub == "list" {
        let mut forwarded = vec!["list".to_owned()];
        if json_out {
            forwarded.push("--json".to_owned());
        }
        return super::super::live::run_project(&forwarded, Some(dir));
    }
    let mut store = lumen_workspace::projects::load(dir);
    match sub {
        "setups" => {
            let selector = flag(parsed, "--project");
            let rows: Vec<Value> = store
                .projects
                .iter()
                .filter(|project| {
                    selector.is_none_or(|want| want == project.id || want == project.name)
                })
                .flat_map(|project| {
                    project.members.iter().map(move |member| {
                        json!({
                            "project": project.id,
                            "name": member.name,
                            "path": member.path,
                            "base_ref": member.base_ref,
                        })
                    })
                })
                .collect();
            emit(&json!({"setups": rows}), json_out, || {
                for row in &rows {
                    println!("{}  {}", row["project"], row["path"]);
                }
            })
        }
        "setup-existing-folder" => {
            let selector = needed(parsed, "--project", "project setup")?;
            let index = store
                .projects
                .iter()
                .position(|project| project.id == selector || project.name == selector)
                .ok_or_else(|| {
                    CliError::coded("not_found", format!("no project matches '{selector}'"))
                })?;
            let path = flag(parsed, "--path").unwrap_or("").to_owned();
            let name = flag(parsed, "--display-name")
                .map(str::to_owned)
                .or_else(|| {
                    Path::new(&path)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| format!("repo-{}", store.projects[index].members.len() + 1));
            let base_ref = flag(parsed, "--base-ref").unwrap_or("").to_owned();
            let selector = store.projects[index].id.clone();
            let member = lumen_workspace::projects::add_member(
                &mut store, &selector, &name, &path, &base_ref,
            )
            .map_err(|err| CliError::coded("invalid", err))?;
            lumen_workspace::projects::save(&store).map_err(|err| CliError::coded("io", err))?;
            emit(&json!({"member": member}), json_out, || {
                println!("added {} -> {}", member.name, member.path)
            })
        }
        "setup-delete" => {
            let setup = needed(parsed, "--setup", "project setup-delete")?;
            let mut removed = None;
            for project in &mut store.projects {
                if let Some(at) = project
                    .members
                    .iter()
                    .position(|member| member.name == setup || member.path == setup)
                {
                    removed = Some(project.members.remove(at));
                    break;
                }
            }
            removed.ok_or_else(|| CliError::coded("not_found", format!("no setup '{setup}'")))?;
            lumen_workspace::projects::save(&store).map_err(|err| CliError::coded("io", err))?;
            emit(&json!({"removed": setup}), json_out, || {
                println!("removed setup {setup}")
            })
        }
        "setup-update" => {
            let setup = needed(parsed, "--setup", "project setup-update")?;
            let mut updated = false;
            for project in &mut store.projects {
                if let Some(member) = project
                    .members
                    .iter_mut()
                    .find(|member| member.name == setup)
                {
                    if let Some(name) = flag(parsed, "--display-name") {
                        member.name = name.to_owned();
                    }
                    if let Some(path) = flag(parsed, "--path") {
                        member.path = path.to_owned();
                    }
                    if let Some(base) = flag(parsed, "--base-ref") {
                        member.base_ref = base.to_owned();
                    }
                    updated = true;
                }
            }
            if !updated {
                return Err(CliError::coded("not_found", format!("no setup '{setup}'")));
            }
            lumen_workspace::projects::save(&store).map_err(|err| CliError::coded("io", err))?;
            emit(&json!({"updated": setup}), json_out, || {
                println!("updated setup {setup}")
            })
        }
        other => Err(invalid_argument(format!(
            "unknown project subcommand '{other}'. Try: lumen project list"
        ))),
    }
}

pub(crate) fn maybe_json(json_out: bool) -> String {
    if json_out {
        "--json".to_owned()
    } else {
        String::new()
    }
}
