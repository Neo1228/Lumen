//! `lumen automations`.

use super::*;

pub(crate) fn automations(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    use lumen_workspace::automations;
    let mut store = automations::load(dir);
    let selector = |parsed: &spec::Parsed| -> Result<String, CliError> {
        parsed
            .positionals
            .first()
            .cloned()
            .or_else(|| parsed.value("--id").map(str::to_owned))
            .ok_or_else(|| invalid_argument("automations command requires an id"))
    };
    match sub {
        "list" => emit(&json!({"automations": store.items}), json_out, || {
            if store.items.is_empty() {
                println!("no automations");
            }
            for item in &store.items {
                println!(
                    "{}  {}  {}  {}",
                    item.id,
                    item.name,
                    item.schedule,
                    if item.enabled { "on" } else { "off" }
                );
            }
        }),
        "show" => {
            let id = selector(parsed)?;
            let item = store
                .items
                .iter()
                .find(|item| item.id == id || item.name == id)
                .ok_or_else(|| CliError::coded("not_found", format!("no automation '{id}'")))?;
            emit(&json!({"automation": item}), json_out, || {
                println!("{}  {}  {}", item.id, item.name, item.schedule)
            })
        }
        "create" => {
            let name = needed(parsed, "--name", "automations create")?;
            let prompt = needed(parsed, "--prompt", "automations create")?;
            let workspace = flag(parsed, "--workspace")
                .map(str::to_owned)
                .or_else(|| {
                    std::env::current_dir()
                        .ok()
                        .map(|path| path.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| ".".to_owned());
            let schedule = flag(parsed, "--schedule").unwrap_or("0 9 * * *");
            let item = automations::add(&mut store, name, schedule, &workspace, prompt, "")
                .map_err(|err| CliError::coded("invalid", err.to_string()))?;
            automations::save(&store).map_err(|err| CliError::coded("io", err.to_string()))?;
            emit(&json!({"automation": item}), json_out, || {
                println!("created {} ({})", item.id, item.name)
            })
        }
        "edit" => {
            let id = selector(parsed)?;
            let current = store
                .items
                .iter()
                .find(|item| item.id == id || item.name == id)
                .cloned()
                .ok_or_else(|| CliError::coded("not_found", format!("no automation '{id}'")))?;
            let name = flag(parsed, "--name").unwrap_or(&current.name);
            let schedule = flag(parsed, "--schedule").unwrap_or(&current.schedule);
            let workspace = flag(parsed, "--workspace").unwrap_or(&current.workspace);
            let prompt = flag(parsed, "--prompt").unwrap_or(&current.prompt);
            let item = automations::update(
                &mut store,
                &id,
                name,
                schedule,
                workspace,
                prompt,
                &current.precheck,
                current.fresh_worktree,
            )
            .map_err(|err| CliError::coded("invalid", err.to_string()))?;
            automations::save(&store).map_err(|err| CliError::coded("io", err.to_string()))?;
            emit(&json!({"automation": item}), json_out, || {
                println!("updated {} ({})", item.id, item.name)
            })
        }
        "remove" => {
            let id = selector(parsed)?;
            automations::remove(&mut store, &id)
                .map_err(|err| CliError::coded("not_found", err.to_string()))?;
            automations::save(&store).map_err(|err| CliError::coded("io", err.to_string()))?;
            emit(&json!({"removed": id}), json_out, || {
                println!("removed {id}")
            })
        }
        "runs" => {
            let max = flag(parsed, "--limit")
                .and_then(|value| value.parse().ok())
                .unwrap_or(20);
            let rows = automations::history(dir, max);
            emit(&json!({"runs": rows}), json_out, || {
                for run in &rows {
                    println!("{}  {}  {}", run.automation_id, run.status, run.detail);
                }
            })
        }
        "run" => {
            let id = selector(parsed)?;
            let item = store
                .items
                .iter()
                .find(|item| item.id == id || item.name == id)
                .cloned()
                .ok_or_else(|| CliError::coded("not_found", format!("no automation '{id}'")))?;
            if let Ok(value) = live(
                dir,
                "prompt.send",
                json!({"text": item.prompt, "workspace": item.workspace}),
            ) {
                return emit(
                    &json!({"started": true, "automation": item.id, "live": value}),
                    json_out,
                    || println!("started automation {}", item.id),
                );
            }
            Err(CliError::coded(
                "unavailable",
                format!(
                    "automation '{}' needs the Lumen desktop app to run",
                    item.id
                ),
            ))
        }
        other => Err(invalid_argument(format!(
            "unknown automations subcommand '{other}'"
        ))),
    }
}
