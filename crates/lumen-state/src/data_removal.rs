//! What Lumen created on this computer, and removing it: the data directory, the status hooks it
//! registered in agent CLIs, its credential-store entries and the Windows link handler.
//!
//! `lumen uninstall` and Settings > Privacy list the same [`Inventory`]. Projects are never
//! touched, and neither are worktrees: they can hold uncommitted work.

use std::fs;
use std::path::{Path, PathBuf};

use lumen_common::secrets::SecretStore;

use lumen_agent_status::{self as hooks, InstallState};
use lumen_platform::url_scheme::{self, Registration, Runner};

/// What kind of thing an [`Entry`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// A status hook in an agent CLI's own settings.
    Hook,
    /// A credential-store entry.
    Secret,
    /// The `lumen://` handler (Windows).
    LinkHandler,
    /// A file or folder of the data directory.
    Data,
    /// Found, and left where it is.
    Kept,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub category: Category,
    /// Path, account name or agent id.
    pub name: String,
    /// Size on disk for [`Category::Data`] and [`Category::Kept`].
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventory {
    pub data_dir: PathBuf,
    pub entries: Vec<Entry>,
    /// The data directory does not look like Lumen's, so none of its files are removed.
    pub unrecognised_data_dir: bool,
}

/// Files that only a Lumen data directory has.
const MARKERS: [&str; 6] = [
    "preferences.json",
    "sessions.json",
    "sessions.log.jsonl",
    "secrets-index.json",
    "provider.json",
    "onboarding.json",
];

fn size_of(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| size_of(&entry.path()))
        .sum()
}

/// Whether `path` is, or holds within `depth` levels, a git checkout.
fn holds_checkout(path: &Path, depth: u8) -> bool {
    if !fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir()) {
        return false;
    }
    path.join(".git").exists()
        || depth > 0
            && fs::read_dir(path)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .any(|entry| holds_checkout(&entry.path(), depth - 1))
}

/// A data directory is safe to empty only when it is clearly Lumen's own.
fn recognised(data_dir: &Path, home: &Path) -> bool {
    let canonical = |path: &Path| {
        lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    };
    let (data, home) = (canonical(data_dir), canonical(home));
    !home.starts_with(&data)
        && !data.join(".git").exists()
        && MARKERS.iter().any(|marker| data.join(marker).exists())
}

/// Installed plugins and catalogs are Lumen's clones, not the user's projects.
fn keep(path: &Path, name: &str) -> bool {
    match name {
        "plugins" | "marketplaces" | "catalogs" => false,
        "worktrees" => fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_some()),
        _ => holds_checkout(path, 3),
    }
}

/// List everything Lumen created for `data_dir`.
#[must_use]
pub fn inventory(data_dir: &Path, home: &Path, secrets: &SecretStore) -> Inventory {
    let mut entries = Vec::new();
    for status in hooks::status_all(home, data_dir) {
        if matches!(
            status.state,
            InstallState::Installed | InstallState::Partial
        ) {
            entries.push(Entry {
                category: Category::Hook,
                name: format!("{}: {}", status.agent, status.config_path),
                bytes: 0,
            });
        }
    }
    entries.extend(secrets.list("").into_iter().map(|secret| Entry {
        category: Category::Secret,
        name: secret.account,
        bytes: 0,
    }));
    if cfg!(windows) {
        entries.push(Entry {
            category: Category::LinkHandler,
            name: "lumen://".to_owned(),
            bytes: 0,
        });
    }
    let known = recognised(data_dir, home);
    let mut files: Vec<PathBuf> = fs::read_dir(data_dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    files.sort();
    for path in &files {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let category = if !known || keep(path, &name) {
            Category::Kept
        } else {
            Category::Data
        };
        entries.push(Entry {
            category,
            name: path.display().to_string(),
            bytes: size_of(path),
        });
    }
    Inventory {
        data_dir: data_dir.to_path_buf(),
        entries,
        unrecognised_data_dir: !known && !files.is_empty(),
    }
}

/// Remove what `inventory` lists (all but [`Category::Kept`]). Returns one line per failure.
/// `system` runs the registry commands of the Windows link handler.
#[must_use]
pub fn remove(
    inventory: &Inventory,
    home: &Path,
    secrets: &SecretStore,
    system: &mut dyn Runner,
) -> Vec<String> {
    let mut failures = Vec::new();
    let data_dir = &inventory.data_dir;
    // Hooks and secrets first: their records live in the data directory.
    for category in [
        Category::Hook,
        Category::Secret,
        Category::LinkHandler,
        Category::Data,
    ] {
        for entry in inventory.entries.iter().filter(|e| e.category == category) {
            let result = match category {
                Category::Hook => {
                    let agent = entry.name.split(':').next().unwrap_or_default();
                    let status = hooks::remove(agent, home, data_dir);
                    match status.state {
                        InstallState::Error => Err(status.detail.unwrap_or_default()),
                        _ => Ok(()),
                    }
                }
                Category::Secret => secrets.delete(&entry.name).map_err(|e| e.to_string()),
                Category::LinkHandler => {
                    match url_scheme::unregister(std::env::consts::OS, system) {
                        Registration::Failed => Err("could not remove the link handler".to_owned()),
                        _ => Ok(()),
                    }
                }
                Category::Data => {
                    let path = Path::new(&entry.name);
                    let is_dir = fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
                    let removed = if is_dir {
                        fs::remove_dir_all(path)
                    } else {
                        fs::remove_file(path)
                    };
                    match removed {
                        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                        _ => Ok(()),
                    }
                }
                Category::Kept => Ok(()),
            };
            if let Err(why) = result {
                failures.push(format!("{}: {why}", entry.name));
            }
        }
    }
    // Only succeeds once it is empty.
    let _ = fs::remove_dir(data_dir);
    failures
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(name: &str) -> (lumen_common::testutil::TestDir, PathBuf, PathBuf) {
        let root = lumen_common::testutil::TestDir::with_prefix("lumen-uninstall", name);
        let (data, home) = (root.join("data"), root.join("home"));
        fs::create_dir_all(data.join("worktrees/app/feature")).expect("worktree");
        fs::create_dir_all(home.join("project/.git")).expect("project");
        fs::write(data.join("preferences.json"), "{}").expect("prefs");
        fs::write(data.join("worktrees/app/feature/work.txt"), "unsaved").expect("work");
        (root, data, home)
    }

    #[test]
    fn uninstall_removes_data_hooks_and_secrets_but_keeps_worktrees_and_projects() {
        let (_root, data, home) = layout("full");
        let secrets = SecretStore::file_only(&data);
        secrets.put("provider.openai", "sk-test").expect("secret");
        hooks::install("claude", &home, &data);
        let found = inventory(&data, &home, &secrets);
        assert!(found.entries.iter().any(|e| e.category == Category::Hook));
        assert!(found.entries.iter().any(|e| e.category == Category::Secret));
        assert!(found.entries.iter().any(|e| e.category == Category::Kept));
        let mut registry = |_: &str, _: &[String]| {
            Ok(url_scheme::Output {
                success: true,
                stdout: String::new(),
            })
        };
        assert_eq!(
            remove(&found, &home, &secrets, &mut registry),
            Vec::<String>::new()
        );
        assert!(!data.join("preferences.json").exists());
        assert!(data.join("worktrees/app/feature/work.txt").exists());
        assert!(home.join("project/.git").exists());
        let after = inventory(&data, &home, &secrets);
        assert!(after.entries.iter().all(|e| e.category != Category::Hook));
        assert!(after.entries.iter().all(|e| e.category != Category::Secret));
    }

    #[test]
    fn uninstall_never_empties_a_folder_that_is_not_lumens() {
        let (_root, _data, home) = layout("foreign");
        fs::write(home.join("preferences.json"), "{}").expect("lookalike");
        let secrets = SecretStore::file_only(&home);
        let found = inventory(&home, &home, &secrets);
        assert!(found.unrecognised_data_dir);
        assert!(found.entries.iter().all(|e| e.category != Category::Data));
    }
}
