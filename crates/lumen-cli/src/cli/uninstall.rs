//! `lumen uninstall`: list what Lumen created on this computer and, with `--yes`, remove it.

use std::path::Path;

use lumen_common::secrets::SecretStore;
use lumen_platform::url_scheme::{Runner, SystemRunner};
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

/// Run against explicit folders; `running` is whether a window holds the data directory, and
/// `system` runs the registry commands of the Windows link handler.
fn uninstall(
    data_dir: &Path,
    home: &Path,
    secrets: &SecretStore,
    yes: bool,
    running: bool,
    json_out: bool,
    system: &mut dyn Runner,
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
    let failures = data_removal::remove(&found, home, secrets, system);
    if !failures.is_empty() {
        return Err(CliError::coded("uninstall_failed", failures.join("; ")));
    }
    emit(&found, true, json_out)
}

/// The desktop lock, held for as long as the caller keeps it, and whether any window is live:
/// further windows never take that lock, so the window registry is asked too.
fn hold_for_removal(data_dir: &Path) -> (Option<crate::open::DesktopLock>, bool) {
    let lock = crate::open::acquire_desktop_lock(data_dir).ok().flatten();
    let running =
        lock.is_none() || !lumen_state::window_registry::live_windows(data_dir).is_empty();
    (lock, running)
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
    let home = lumen_state::user_home()
        .ok_or_else(|| CliError::coded("io", "no home folder".to_owned()))?;
    let yes = args.iter().any(|arg| arg == "--yes");
    // A running window would write its stores back. Hold the lock until removal is done.
    let (_lock, running) = if yes && data_dir.is_dir() {
        hold_for_removal(&data_dir)
    } else {
        (None, false)
    };
    let secrets = SecretStore::open(&data_dir);
    uninstall(
        &data_dir,
        &home,
        &secrets,
        yes,
        running,
        args.iter().any(|arg| arg == "--json"),
        &mut SystemRunner,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstall_is_a_dry_run_without_yes_and_refuses_while_running() {
        let root = lumen_common::testutil::TestDir::with_prefix("lumen-uninstall-cli", "dry");
        let (data, home) = (root.join("data"), root.join("home"));
        std::fs::create_dir_all(&data).expect("data");
        std::fs::write(data.join("preferences.json"), "{}").expect("prefs");
        let secrets = SecretStore::file_only(&data);
        let run = |yes, running| {
            let mut registry = |_: &str, _: &[String]| {
                Ok(lumen_platform::url_scheme::Output {
                    success: true,
                    stdout: String::new(),
                })
            };
            uninstall(&data, &home, &secrets, yes, running, false, &mut registry)
        };
        assert_eq!(run(false, false).ok(), Some(0));
        assert!(data.join("preferences.json").exists());
        assert!(run(true, true).is_err());
        assert!(data.join("preferences.json").exists());
        assert_eq!(run(true, false).ok(), Some(0));
        assert!(!data.exists());
    }

    #[test]
    fn uninstall_refuses_while_any_window_is_live_and_holds_the_lock() {
        let root = lumen_common::testutil::TestDir::with_prefix("lumen-uninstall-cli", "live");
        let data = root.join("data");
        std::fs::create_dir_all(&data).expect("data");
        let (lock, running) = hold_for_removal(&data);
        assert!(lock.is_some() && !running);
        assert!(hold_for_removal(&data).1, "the lock stays held");
        drop(lock);
        // A `--new-window` process registers but never takes the desktop lock.
        let window =
            lumen_state::window_registry::WindowHandle::register(&data, None).expect("register");
        assert!(hold_for_removal(&data).1);
        drop(window);
        assert!(!hold_for_removal(&data).1);
    }
}
