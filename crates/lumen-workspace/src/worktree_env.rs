//! The environment a worktree's processes run with: where it is, its own block of ports, and
//! the project variables. Shared variables come from the trusted `.lumen/repo.json`; private
//! ones stay in the data directory (owner-only) and never reach the repository.
//!
//! Terminals, agent CLIs, the setup, run and archive scripts and repository hooks all get the
//! same values, so parallel worktrees do not fight over one port.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::repo_config;

/// First port of the worktree's block.
pub(crate) const PORT_VAR: &str = "LUMEN_PORT";
/// The checkout the process belongs to.
pub(crate) const WORKTREE_VAR: &str = "LUMEN_WORKTREE";
/// The repository's main checkout.
pub(crate) const ROOT_VAR: &str = "LUMEN_ROOT";
/// The checkout's directory name.
pub(crate) const NAME_VAR: &str = "LUMEN_WORKSPACE_NAME";

/// Ports in one block: `LUMEN_PORT` up to `LUMEN_PORT + 9` belong to the worktree.
pub(crate) const PORT_BLOCK: u16 = 10;
const FIRST_PORT: u16 = 20_000;
const BLOCKS: u16 = 1_000;
const PORT_FILE: &str = "port-blocks.json";
const LOCAL_ENV_FILE: &str = "project-env.json";
const MAX_FILE_BYTES: u64 = 256 * 1024;
/// Most variables one scope holds.
pub const MAX_VARS: usize = 64;
/// Longest value, in characters.
pub const MAX_VALUE_CHARS: usize = 4_000;

/// Serializes the read-modify-write of the port and private-variable files in this process.
static STORE: Mutex<()> = Mutex::new(());

/// Whether `name` may be set by a project: a shell identifier outside Lumen's own namespace, and
/// not one the dynamic linker takes libraries to load from: the variables also reach programs
/// that run outside the command sandbox.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= 128
        && !["LUMEN_", "LD_", "DYLD_"]
            .iter()
            .any(|prefix| name.to_ascii_uppercase().starts_with(prefix))
}

/// One `NAME=value` line as `.env` files write it: an optional `export`, and quotes around the
/// value are removed. `None` for anything else.
#[must_use]
pub fn parse_assignment(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    let line = line.strip_prefix("export ").unwrap_or(line);
    let (name, value) = line.split_once('=')?;
    let name = name.trim();
    let value = value.trim();
    let value = ['"', '\'']
        .iter()
        .find_map(|quote| {
            value
                .strip_prefix(*quote)
                .and_then(|rest| rest.strip_suffix(*quote))
        })
        .unwrap_or(value);
    (valid_name(name) && value.chars().count() <= MAX_VALUE_CHARS && !value.contains('\0'))
        .then(|| (name.to_owned(), value.to_owned()))
}

/// The checkout containing `start`: the nearest directory holding `.git`.
#[must_use]
pub(crate) fn checkout_root(start: &Path) -> Option<PathBuf> {
    let start = lumen_common::paths::canonicalize(start).unwrap_or_else(|_| start.to_path_buf());
    start
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
}

fn read_map<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    lumen_common::store_file::load_json_capped(path, MAX_FILE_BYTES)
}

fn write_map<T: serde::Serialize>(data_dir: &Path, file: &str, map: &T) -> Result<(), String> {
    lumen_core::fsutil::ensure_private_dir(data_dir)
        .map_err(|err| format!("cannot create {}: {err}", data_dir.display()))?;
    let text = serde_json::to_string_pretty(map).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(&data_dir.join(file), format!("{text}\n"))
        .map_err(|err| err.to_string())
}

fn key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The first port of `worktree`'s block. The block is remembered, so it stays the same across
/// restarts; blocks of deleted worktrees are reused.
#[must_use]
pub fn port_block(data_dir: &Path, worktree: &Path) -> u16 {
    let _guard = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut blocks: BTreeMap<String, u16> = read_map(&data_dir.join(PORT_FILE));
    let wanted = key(worktree);
    if let Some(port) = blocks.get(&wanted) {
        return *port;
    }
    blocks.retain(|path, _| Path::new(path).is_dir());
    // FNV-1a: the same path prefers the same block even after the store is lost.
    let hash = lumen_core::hash::fnv1a64(wanted.as_bytes());
    let preferred = u16::try_from(hash % u64::from(BLOCKS)).unwrap_or(0);
    let port = (0..BLOCKS)
        .map(|step| FIRST_PORT + (preferred + step) % BLOCKS * PORT_BLOCK)
        .find(|port| !blocks.values().any(|used| used == port))
        .unwrap_or(FIRST_PORT + preferred * PORT_BLOCK);
    blocks.insert(wanted, port);
    // A store that cannot be written still yields the hashed block. A data folder that is gone
    // is not made again: this also runs on threads that outlive what removed it.
    if data_dir.is_dir() {
        let _ = write_map(data_dir, PORT_FILE, &blocks);
    }
    port
}

/// The private variables of the repository at `root`.
#[must_use]
pub fn local_env(data_dir: &Path, root: &Path) -> BTreeMap<String, String> {
    let mut all: BTreeMap<String, BTreeMap<String, String>> =
        read_map(&data_dir.join(LOCAL_ENV_FILE));
    all.remove(&key(&repo_config::main_root(root)))
        .unwrap_or_default()
}

/// Set (`Some`) or remove (`None`) one private variable of the repository at `root`.
///
/// # Errors
///
/// Returns a message when the name is not allowed, the list is full or the file cannot be written.
pub fn set_local_env(
    data_dir: &Path,
    root: &Path,
    name: &str,
    value: Option<&str>,
) -> Result<(), String> {
    let _guard = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut all: BTreeMap<String, BTreeMap<String, String>> =
        read_map(&data_dir.join(LOCAL_ENV_FILE));
    let entry = all.entry(key(&repo_config::main_root(root))).or_default();
    match value {
        Some(value) => {
            if !valid_name(name) {
                return Err(format!("`{name}` is not a variable name a project can set"));
            }
            if !entry.contains_key(name) && entry.len() >= MAX_VARS {
                return Err(format!("at most {MAX_VARS} variables are accepted"));
            }
            entry.insert(
                name.to_owned(),
                value.chars().take(MAX_VALUE_CHARS).collect(),
            );
        }
        None => {
            entry.remove(name);
        }
    }
    all.retain(|_, vars| !vars.is_empty());
    write_map(data_dir, LOCAL_ENV_FILE, &all)
}

/// Everything a process started in `cwd` should get on top of its inherited environment. Empty
/// outside a repository. Private variables win over shared ones.
#[must_use]
pub fn env_for(data_dir: &Path, cwd: &Path) -> Vec<(String, String)> {
    let Some(worktree) = checkout_root(cwd) else {
        return Vec::new();
    };
    let root = repo_config::main_root(&worktree);
    let mut vars = repo_config::load_trusted(data_dir, &root)
        .map(|settings| settings.env)
        .unwrap_or_default();
    vars.extend(local_env(data_dir, &root));
    vars.retain(|name, _| valid_name(name));
    vars.insert(
        PORT_VAR.to_owned(),
        port_block(data_dir, &worktree).to_string(),
    );
    vars.insert(
        WORKTREE_VAR.to_owned(),
        key(lumen_common::paths::simplified(&worktree)),
    );
    vars.insert(
        ROOT_VAR.to_owned(),
        key(lumen_common::paths::simplified(&root)),
    );
    vars.insert(
        NAME_VAR.to_owned(),
        worktree
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    vars.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo_config::RepoSettings;
    use lumen_common::testutil::TestDir;
    use std::fs;

    fn checkout(dir: &TestDir, name: &str) -> PathBuf {
        let root = dir.join(name);
        assert!(fs::create_dir_all(root.join(".git")).is_ok());
        lumen_common::paths::canonicalize(&root).unwrap_or(root)
    }

    fn get<'a>(env: &'a [(String, String)], name: &str) -> Option<&'a str> {
        env.iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn each_worktree_keeps_its_own_port_block() {
        let dir = TestDir::new("worktree-env-ports");
        let data = dir.join("data");
        let a = checkout(&dir, "a");
        let b = checkout(&dir, "b");
        let first = port_block(&data, &a);
        let second = port_block(&data, &b);
        assert_ne!(first, second);
        assert_eq!(first % PORT_BLOCK, 0);
        assert_eq!(port_block(&data, &a), first);
    }

    #[test]
    fn shared_variables_need_trust_and_private_ones_win() {
        let dir = TestDir::new("worktree-env-vars");
        let data = dir.join("data");
        let root = checkout(&dir, "repo");
        let settings = RepoSettings {
            env: [("STAGE", "shared"), ("URL", "http://x.test")]
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .into(),
            ..RepoSettings::default()
        };
        assert!(repo_config::save(&root, &settings).is_ok());
        assert_eq!(
            get(&env_for(&data, &root), "STAGE"),
            None,
            "not trusted yet"
        );

        let pending = repo_config::pending_trust(&data, &root);
        assert!(pending.is_some_and(|p| repo_config::trust(&data, &p).is_ok()));
        assert!(set_local_env(&data, &root, "STAGE", Some("mine")).is_ok());
        let env = env_for(&data, &root.join("sub"));
        assert_eq!(get(&env, "STAGE"), Some("mine"));
        assert_eq!(get(&env, "URL"), Some("http://x.test"));
        assert_eq!(get(&env, NAME_VAR), Some("repo"));
        assert!(get(&env, PORT_VAR).is_some());

        assert!(set_local_env(&data, &root, "STAGE", None).is_ok());
        assert_eq!(get(&env_for(&data, &root), "STAGE"), Some("shared"));
        assert!(set_local_env(&data, &root, "LUMEN_PORT", Some("1")).is_err());
    }

    #[test]
    fn assignments_read_like_dotenv_lines() {
        let pair = |k: &str, v: &str| Some((k.to_owned(), v.to_owned()));
        assert_eq!(parse_assignment(" export A=\"x y\" "), pair("A", "x y"));
        assert_eq!(parse_assignment("B='q=1'"), pair("B", "q=1"));
        assert_eq!(parse_assignment("C="), pair("C", ""));
        assert_eq!(parse_assignment("1X=2"), None);
        assert_eq!(parse_assignment("no equals"), None);
    }
}
