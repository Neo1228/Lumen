//! `lumen uninstall`: list what Lumen created on this computer and, with `--yes`, remove it.

use std::path::Path;

use lumen_common::secrets::SecretStore;
use lumen_state::data_removal::{self, Category, Inventory};
use serde_json::{Value, json};

use super::{invalid_argument, json_result, spec};
use crate::error::CliError;

fn label(category: Category) -> &'static str {
    match category {
        Category::Hook => "hook",
        Category::Secret => "secret",
        Category::LinkHandler => "link handler",
        Category::Data => "data",
        Category::Kept => "kept",
    }
}

fn report(found: &Inventory, removed: bool) -> Value {
    let entries: Vec<Value> = found
        .entries
        .iter()
        .map(|entry| {
            json!({
                "kind": label(entry.category),
                "name": entry.name,
                "bytes": entry.bytes,
            })
        })
        .collect();
    json!({
        "dataDir": found.data_dir.display().to_string(),
        "removed": removed,
        "recognisedDataDir": !found.unrecognised_data_dir,
        "entries": entries,
    })
}

fn print(found: &Inventory, removed: bool) {
    if found.entries.is_empty() {
        println!("nothing to remove");
        return;
    }
    for entry in &found.entries {
        println!("{:<12} {}", label(entry.category), entry.name);
    }
    if found.unrecognised_data_dir {
        println!(
            "{} does not look like a Lumen data folder: its files are kept",
            found.data_dir.display()
        );
    }
    if removed {
        println!("removed; delete the application itself the way you installed it");
    } else {
        println!("dry run: nothing was removed; run `lumen uninstall --yes` to remove");
    }
}

fn emit(found: &Inventory, removed: bool, json_out: bool) -> Result<i32, CliError> {
    if json_out {
        println!("{}", json_result(&report(found, removed))?);
    } else {
        print(found, removed);
    }
    Ok(0)
}

/// Run against explicit folders; `running` is whether a window holds the data directory.
fn uninstall(
    data_dir: &Path,
    home: &Path,
    secrets: &SecretStore,
    yes: bool,
    running: bool,
    json_out: bool,
) -> Result<i32, CliError> {
    let found = data_removal::inventory(data_dir, home, secrets);
    if !yes {
        return emit(&found, false, json_out);
    }
    if running {
        return Err(CliError::coded(
            "app_running",
            "quit Lumen first, then run `lumen uninstall --yes`".to_owned(),
        ));
    }
    let failures = data_removal::remove(&found, home, secrets);
    if !failures.is_empty() {
        return Err(CliError::coded("uninstall_failed", failures.join("; ")));
    }
    emit(&found, true, json_out)
}

pub(super) fn run(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let (command, _) = spec::find(&["uninstall".to_owned()])
        .ok_or_else(|| invalid_argument("uninstall is missing from the command table"))?;
    let parsed = spec::parse(command, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "uninstall takes no arguments, got '{extra}'"
        )));
    }
    let data_dir = data_dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf);
    let home = lumen_state::agent_status::user_home()
        .ok_or_else(|| CliError::coded("io", "no home folder".to_owned()))?;
    let yes = args.iter().any(|arg| arg == "--yes");
    // A running window would write its stores back.
    let running = yes
        && data_dir.is_dir()
        && !matches!(crate::open::acquire_desktop_lock(&data_dir), Ok(Some(_)));
    let secrets = SecretStore::open(&data_dir);
    uninstall(
        &data_dir,
        &home,
        &secrets,
        yes,
        running,
        args.iter().any(|arg| arg == "--json"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstall_is_a_dry_run_without_yes_and_refuses_while_running() {
        let root = lumen_core::testutil::TestDir::with_prefix("lumen-uninstall-cli", "dry");
        let (data, home) = (root.join("data"), root.join("home"));
        std::fs::create_dir_all(&data).expect("data");
        std::fs::write(data.join("preferences.json"), "{}").expect("prefs");
        let secrets = SecretStore::file_only(&data);
        assert_eq!(
            uninstall(&data, &home, &secrets, false, false, false).ok(),
            Some(0)
        );
        assert!(data.join("preferences.json").exists());
        assert!(uninstall(&data, &home, &secrets, true, true, false).is_err());
        assert!(data.join("preferences.json").exists());
        assert_eq!(
            uninstall(&data, &home, &secrets, true, false, false).ok(),
            Some(0)
        );
        assert!(!data.exists());
    }
}
