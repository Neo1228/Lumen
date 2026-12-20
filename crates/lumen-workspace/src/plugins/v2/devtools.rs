//! Authoring tools behind `lumen plugin new | validate | pack`: scaffolding per execution profile,
//! a validator that checks the manifest *and* every file it names, and a deterministic packer.

use super::manifest::{Format, ManifestV2, parse_text};
use super::profile::Profile;
use super::zip;
use crate::plugins::discover::installed_content_hash;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_THEME_BYTES: u64 = 64 * 1024;
pub const MAX_LANGUAGE_PACK_BYTES: u64 = 256 * 1024;
pub const MAX_SKILL_BYTES: u64 = 64 * 1024;
pub const MAX_ICON_BYTES: u64 = 256 * 1024;
const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Result of validating a plugin folder.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub manifest: Option<ManifestV2>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub files: usize,
}

impl Report {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty() && self.manifest.is_some()
    }

    /// Human-readable text for the CLI.
    pub fn render(&self) -> String {
        let mut out = String::new();
        if let Some(manifest) = &self.manifest {
            out.push_str(&format!(
                "{} {} ({}, {} files)\n",
                manifest.id,
                manifest.version,
                manifest.profile.name(),
                self.files
            ));
        }
        for error in &self.errors {
            out.push_str(&format!("error: {error}\n"));
        }
        for warning in &self.warnings {
            out.push_str(&format!("warning: {warning}\n"));
        }
        out.push_str(if self.is_ok() { "ok\n" } else { "invalid\n" });
        out
    }
}

fn manifest_file(dir: &Path) -> Result<(PathBuf, Format), String> {
    match (
        dir.join("lumen-plugin.json").is_file(),
        dir.join("lumen-plugin.toml").is_file(),
    ) {
        (true, false) => Ok((dir.join("lumen-plugin.json"), Format::Json)),
        (false, true) => Ok((dir.join("lumen-plugin.toml"), Format::Toml)),
        (true, true) => Err("both lumen-plugin.json and lumen-plugin.toml exist; keep one".into()),
        (false, false) => Err("no lumen-plugin.json or lumen-plugin.toml in this folder".into()),
    }
}

fn file_size(
    dir: &Path,
    rel: &str,
    max: u64,
    what: &str,
    errors: &mut Vec<String>,
) -> Option<PathBuf> {
    let path = dir.join(rel);
    match fs::symlink_metadata(&path) {
        Err(_) => errors.push(format!("{what}: \"{rel}\" does not exist")),
        Ok(meta) if meta.file_type().is_symlink() => {
            errors.push(format!("{what}: \"{rel}\" is a symbolic link"))
        }
        Ok(meta) if !meta.is_file() => errors.push(format!("{what}: \"{rel}\" is not a file")),
        Ok(meta) if meta.len() > max => errors.push(format!(
            "{what}: \"{rel}\" is larger than {} KiB",
            max / 1024
        )),
        Ok(_) => return Some(path),
    }
    None
}

fn read_json_object(path: &Path) -> Result<serde_json::Map<String, Value>, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("cannot read: {err}"))?;
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err("must be a JSON object".into()),
        Err(err) => Err(format!("is not valid JSON: {err}")),
    }
}

/// Validate the plugin in `dir`: manifest rules, then every referenced file.
pub fn validate_dir(dir: &Path) -> Report {
    let mut report = Report::default();
    let (path, format) = match manifest_file(dir) {
        Ok(found) => found,
        Err(err) => {
            report.errors.push(err);
            return report;
        }
    };
    let parsed =
        crate::plugins::manifest::read_manifest_file(&path, super::manifest::MAX_MANIFEST_BYTES)
            .and_then(|(text, _)| parse_text(&text, format));
    let manifest = match parsed {
        Ok(manifest) => manifest,
        Err(err) => {
            report.errors.push(err);
            return report;
        }
    };
    match zip::list_files(dir) {
        Ok(files) => report.files = files.len(),
        Err(err) => report.errors.push(err),
    }
    if let Err(err) = installed_content_hash(dir) {
        report.errors.push(err);
    }
    check_files(dir, &manifest, &mut report);
    check_style(&manifest, &mut report);
    report.manifest = Some(manifest);
    report
}

fn check_files(dir: &Path, m: &ManifestV2, report: &mut Report) {
    let c = &m.contributes;
    let errors = &mut report.errors;
    for theme in c.themes.iter().chain(&c.terminal_themes) {
        let what = format!("theme \"{}\"", theme.id);
        if let Some(path) = file_size(dir, &theme.path, MAX_THEME_BYTES, &what, errors) {
            match read_json_object(&path) {
                Ok(map) => {
                    if map
                        .get("name")
                        .and_then(Value::as_str)
                        .is_none_or(|name| name.trim().is_empty())
                    {
                        errors.push(format!(
                            "{what}: \"{}\" needs a non-empty \"name\"",
                            theme.path
                        ));
                    }
                }
                Err(err) => errors.push(format!("{what}: \"{}\" {err}", theme.path)),
            }
        }
    }
    for pack in &c.language_packs {
        let what = format!("language pack \"{}\"", pack.locale);
        if let Some(path) = file_size(dir, &pack.path, MAX_LANGUAGE_PACK_BYTES, &what, errors) {
            match read_json_object(&path) {
                Ok(map) => {
                    if let Some(key) = map
                        .iter()
                        .find(|(_, value)| !value.is_string())
                        .map(|(key, _)| key)
                    {
                        errors.push(format!(
                            "{what}: \"{}\" key \"{key}\" must map to a string",
                            pack.path
                        ));
                    }
                }
                Err(err) => errors.push(format!("{what}: \"{}\" {err}", pack.path)),
            }
        }
    }
    for skill in &c.skills {
        let what = format!("skill \"{}\"", skill.id);
        if let Some(path) = file_size(dir, &skill.path, MAX_SKILL_BYTES, &what, errors)
            && fs::read_to_string(&path).is_err()
        {
            errors.push(format!("{what}: \"{}\" is not UTF-8 text", skill.path));
        }
    }
    if let Some(icon) = &m.icon
        && let Some(path) = file_size(dir, icon, MAX_ICON_BYTES, "icon", errors)
        && fs::read(&path)
            .map(|bytes| !bytes.starts_with(&PNG_MAGIC))
            .unwrap_or(true)
    {
        errors.push(format!("icon: \"{icon}\" is not a PNG image"));
    }
    if let Some(main) = &m.main
        && main.program.starts_with("./")
    {
        file_size(
            dir,
            &main.program[2..],
            8 * 1024 * 1024,
            "main.program",
            errors,
        );
    }
    for server in &c.mcp_servers {
        if let Some(command) = server.command.as_deref()
            && let Some(relative) = command.strip_prefix("./")
        {
            file_size(
                dir,
                relative,
                8 * 1024 * 1024,
                &format!("mcp server \"{}\"", server.name),
                errors,
            );
        }
    }
}

fn check_style(m: &ManifestV2, report: &mut Report) {
    let warnings = &mut report.warnings;
    if m.description.is_empty() {
        warnings.push("description: add one or two sentences for the plugin list".into());
    }
    if m.license.is_none() {
        warnings.push("license: add an SPDX license identifier".into());
    }
    if m.profile == Profile::Command && m.host_api.is_none() {
        warnings.push("engines.hostApi: declare the host API version you test against".into());
    }
    for command in &m.contributes.commands {
        let used = m
            .contributes
            .keybindings
            .iter()
            .any(|k| k.command == command.id)
            || m.contributes
                .status_bar_items
                .iter()
                .any(|s| s.command.as_deref() == Some(&command.id))
            || m.contributes
                .context_menus
                .iter()
                .any(|menu| menu.command == command.id)
            || command.palette
            || command.slash.is_some();
        if !used {
            warnings.push(format!("commands: \"{}\" cannot be reached (not in the palette, no slash alias, shortcut, menu or status item)", command.id));
        }
    }
}

/// Where `pack` wrote the archive and what is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packed {
    pub path: PathBuf,
    pub files: usize,
    pub bytes: u64,
    pub content_hash: String,
}

/// Validate, then pack `dir` into `<out_dir>/<id>-<version>.lumenplugin`.
pub fn pack(dir: &Path, out_dir: &Path) -> Result<Packed, String> {
    let report = validate_dir(dir);
    let manifest = match (&report.manifest, report.errors.is_empty()) {
        (Some(manifest), true) => manifest.clone(),
        _ => {
            return Err(format!(
                "the plugin is not valid:\n{}",
                report.render().trim_end()
            ));
        }
    };
    let files = zip::list_files(dir)?;
    fs::create_dir_all(out_dir)
        .map_err(|err| format!("cannot create {}: {err}", out_dir.display()))?;
    let path = out_dir.join(format!("{}-{}.lumenplugin", manifest.id, manifest.version));
    let bytes = zip::create(dir, &files, &path)?;
    Ok(Packed {
        path,
        files: files.len(),
        bytes,
        content_hash: installed_content_hash(dir)?,
    })
}

/// Create a new plugin folder `<parent>/<id>` for `profile`. Returns the files written.
pub fn scaffold(parent: &Path, id: &str, profile: Profile) -> Result<Vec<String>, String> {
    if !super::fields::valid_ident(id) || id.contains('.') {
        return Err(format!(
            "\"{id}\" is not a valid plugin id (lowercase letters, digits, '-' and '_')"
        ));
    }
    let dir = parent.join(id);
    if dir.exists() {
        return Err(format!("{} already exists", dir.display()));
    }
    let title: String = id
        .split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut files: Vec<(String, String)> = Vec::new();
    let mut manifest = json!({
        "$schema": "https://raw.githubusercontent.com/Neo1228/Lumen/main/docs/schemas/plugins/lumen-plugin.v2.schema.json",
        "manifestVersion": 2, "id": id, "name": title, "version": "0.1.0",
        "description": format!("{title}: describe what this plugin adds."),
        "license": "MIT OR Apache-2.0",
        "engines": {"lumen": ">=0.1.0"}, "execution": profile.name(),
    });
    let contributes = match profile {
        Profile::Data => {
            files.push(("themes/dusk.json".into(), serde_json::to_string_pretty(&json!({"name": format!("{title} Dusk"), "dark": true, "colors": {"background": "#14121c", "foreground": "#e8e4f4", "accent": "#7c6cf0"}})).map_err(|e| e.to_string())? + "\n"));
            json!({"themes": [{"id": "dusk", "title": format!("{title} Dusk"), "path": "themes/dusk.json"}]})
        }
        Profile::Declarative => json!({
            "commands": [{"id": "status", "title": "Git status", "slash": "gs", "action": {"slash": "/git status"}}],
            "quickCommands": [{"id": "list", "title": "List files", "text": "ls -la", "enter": true}],
            "panels": [{"id": "home", "title": title, "icon": "puzzle", "tree": {"type": "stack", "gap": "md", "children": [
                {"type": "heading", "text": title, "level": 2},
                {"type": "text", "text": "This panel is data: Lumen draws it natively.", "tone": "muted"},
                {"type": "button", "label": "Git status", "command": "status", "variant": "primary"}
            ]}}]
        }),
        Profile::Mcp => {
            json!({"mcpServers": [{"name": id.replace('-', "_"), "command": "./server.sh", "args": []}]})
        }
        Profile::Command => {
            manifest["main"] = json!({"program": "python3", "args": ["plugin.py"]});
            manifest["capabilities"] = json!(["storage:own", "notifications:show"]);
            manifest["engines"] = json!({"lumen": ">=0.1.0", "hostApi": "1.0"});
            files.push(("plugin.py".into(), PYTHON_STUB.to_owned()));
            json!({"commands": [{"id": "hello", "title": format!("{title}: say hello"), "slash": id}], "statusBarItems": [{"id": "state", "text": "ready", "icon": "puzzle", "command": "hello"}]})
        }
    };
    if profile == Profile::Mcp {
        files.push(("server.sh".into(), "#!/bin/sh\n# Replace with your MCP server; Lumen starts it with no shell and talks MCP over stdio.\nexec cat\n".into()));
    }
    manifest["contributes"] = contributes;
    if profile == Profile::Command {
        // `statusBar.update` needs the declared item; the stub keeps it fresh.
        manifest["contributes"]["statusBarItems"][0]["tone"] = json!("accent");
    }
    files.push((
        "lumen-plugin.json".into(),
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n",
    ));
    files.push(("README.md".into(), format!("# {title}\n\nA Lumen plugin (`{}` profile).\n\n```sh\nlumen plugin validate .\nlumen plugin pack .\nlumen plugin install .\n```\n", profile.name())));
    let mut written = Vec::new();
    for (name, body) in &files {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
        }
        fs::write(&path, body).map_err(|err| format!("cannot write {}: {err}", path.display()))?;
        #[cfg(unix)]
        if name.ends_with(".sh") || name.ends_with(".py") {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o755));
        }
        written.push(name.clone());
    }
    written.sort();
    // The scaffold must always validate: a template that fails its own validator is a bug.
    let report = validate_dir(&dir);
    if !report.is_ok() {
        return Err(format!(
            "internal error: the generated plugin is invalid:\n{}",
            report.render()
        ));
    }
    Ok(written)
}

const PYTHON_STUB: &str = r#"#!/usr/bin/env python3
"""A Lumen `command` plugin: JSON-RPC 2.0 over stdio, one message per line."""
import json
import sys

_next_id = 1000


def send(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()


def call(method, params):
    """Call a host API method and wait for its answer."""
    global _next_id
    _next_id += 1
    send({"jsonrpc": "2.0", "id": _next_id, "method": method, "params": params})
    for line in sys.stdin:
        reply = json.loads(line)
        if reply.get("id") == _next_id:
            return reply


def main():
    for line in sys.stdin:
        message = json.loads(line)
        method, mid = message.get("method"), message.get("id")
        if method == "initialize":
            send({"jsonrpc": "2.0", "id": mid, "result": {"ready": True}})
        elif method == "commands/run":
            call("notifications.show", {"body": "Hello from the plugin"})
            call("statusBar.update", {"id": "state", "text": "hello sent"})
            send({"jsonrpc": "2.0", "id": mid, "result": {"ok": True}})
        elif method == "shutdown":
            send({"jsonrpc": "2.0", "id": mid, "result": None})
        elif method == "exit":
            return


if __name__ == "__main__":
    main()
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    #[test]
    fn every_scaffold_validates_and_packs() {
        let dir = TestDir::new("scaffold");
        for (id, profile) in [
            ("data-pack", Profile::Data),
            ("decl-pack", Profile::Declarative),
            ("mcp-pack", Profile::Mcp),
            ("cmd-pack", Profile::Command),
        ] {
            let written = scaffold(&dir, id, profile);
            let Ok(written) = written else {
                panic!("{id}: {written:?}")
            };
            assert!(
                written.contains(&"lumen-plugin.json".to_owned())
                    && written.contains(&"README.md".to_owned())
            );
            let report = validate_dir(&dir.join(id));
            assert!(report.is_ok(), "{id}: {}", report.render());
            assert!(report.warnings.is_empty(), "{id}: {:?}", report.warnings);
            let packed = pack(&dir.join(id), &dir.join("dist"));
            let Ok(packed) = packed else {
                panic!("{id}: {packed:?}")
            };
            assert!(packed.path.ends_with(format!("{id}-0.1.0.lumenplugin")));
            assert!(packed.bytes > 0);
        }
        assert!(
            scaffold(&dir, "data-pack", Profile::Data)
                .err()
                .is_some_and(|e| e.contains("already exists"))
        );
        assert!(scaffold(&dir, "Bad Id", Profile::Data).is_err());
        assert!(scaffold(&dir, "a.b", Profile::Data).is_err());
    }

    #[test]
    fn packing_is_deterministic_and_installable() {
        let dir = TestDir::new("pack");
        assert!(scaffold(&dir, "pack-me", Profile::Declarative).is_ok());
        let one = pack(&dir.join("pack-me"), &dir.join("a"));
        let two = pack(&dir.join("pack-me"), &dir.join("b"));
        let (Ok(one), Ok(two)) = (one, two) else {
            panic!("pack")
        };
        assert_eq!(fs::read(&one.path).ok(), fs::read(&two.path).ok());
        assert_eq!(one.content_hash, two.content_hash);
        let data = dir.join("data");
        let git = NoGit;
        let installed = super::super::install::install(
            &data,
            &super::super::install::Source::Archive(one.path),
            &git,
            &super::super::semver::Version::new(0, 1, 0),
        );
        assert_eq!(
            installed.map(|i| i.content_hash),
            Ok(one.content_hash),
            "packing and installing agree on the content hash"
        );
    }

    struct NoGit;
    impl super::super::install::GitRunner for NoGit {
        fn clone_shallow(&self, _: &str, _: Option<&str>, _: &Path) -> Result<String, String> {
            Err("no git".into())
        }
        fn remote_commit(&self, _: &str, _: Option<&str>) -> Result<String, String> {
            Err("no git".into())
        }
    }

    #[test]
    fn validation_checks_the_files_the_manifest_names() {
        let dir = TestDir::new("validate");
        assert!(scaffold(&dir, "broken", Profile::Data).is_ok());
        let root = dir.join("broken");
        assert!(fs::remove_file(root.join("themes").join("dusk.json")).is_ok());
        let report = validate_dir(&root);
        assert!(
            report.errors.iter().any(|e| e.contains("does not exist")),
            "{report:?}"
        );
        assert!(fs::write(root.join("themes").join("dusk.json"), "[1]").is_ok());
        assert!(
            validate_dir(&root)
                .errors
                .iter()
                .any(|e| e.contains("must be a JSON object"))
        );
        assert!(fs::write(root.join("themes").join("dusk.json"), r#"{"colors": {}}"#).is_ok());
        assert!(
            validate_dir(&root)
                .errors
                .iter()
                .any(|e| e.contains("non-empty \"name\""))
        );
        assert!(fs::write(root.join("themes").join("dusk.json"), "x".repeat(70 * 1024)).is_ok());
        assert!(
            validate_dir(&root)
                .errors
                .iter()
                .any(|e| e.contains("larger than 64 KiB"))
        );
        assert!(
            pack(&root, &dir.join("out"))
                .err()
                .is_some_and(|e| e.contains("not valid"))
        );
        assert!(
            !dir.join("out").exists()
                || fs::read_dir(dir.join("out"))
                    .map(|d| d.count())
                    .unwrap_or(0)
                    == 0
        );
        assert!(validate_dir(&dir.join("nowhere")).errors[0].contains("no lumen-plugin"));
    }

    #[test]
    fn language_packs_icons_and_skills_are_checked() {
        let dir = TestDir::new("validate-more");
        let root = dir.join("more");
        assert!(fs::create_dir_all(root.join("l")).is_ok());
        let manifest = json!({
            "manifestVersion": 2, "id": "more", "name": "More", "version": "1.0.0", "execution": "declarative",
            "engines": {"lumen": ">=0.1.0"}, "icon": "icon.png", "description": "d", "license": "MIT",
            "contributes": {
                "languagePacks": [{"locale": "ko", "path": "l/ko.json"}],
                "skills": [{"id": "s", "title": "S", "path": "s.md"}]
            }
        });
        assert!(fs::write(root.join("lumen-plugin.json"), manifest.to_string()).is_ok());
        assert!(fs::write(root.join("l").join("ko.json"), r#"{"a": "b", "n": 3}"#).is_ok());
        assert!(fs::write(root.join("s.md"), [0xff, 0xfe]).is_ok());
        assert!(fs::write(root.join("icon.png"), "not a png").is_ok());
        let errors = validate_dir(&root).errors.join("\n");
        assert!(
            errors.contains("key \"n\" must map to a string"),
            "{errors}"
        );
        assert!(errors.contains("not UTF-8"), "{errors}");
        assert!(errors.contains("not a PNG"), "{errors}");
        assert!(fs::write(root.join("l").join("ko.json"), r#"{"a": "b"}"#).is_ok());
        assert!(fs::write(root.join("s.md"), "# skill").is_ok());
        let mut png = PNG_MAGIC.to_vec();
        png.extend_from_slice(&[0; 16]);
        assert!(fs::write(root.join("icon.png"), png).is_ok());
        assert!(validate_dir(&root).is_ok());
    }

    #[test]
    fn unreachable_commands_warn() {
        let dir = TestDir::new("validate-warn");
        let root = dir.join("warn");
        assert!(fs::create_dir_all(&root).is_ok());
        let manifest = json!({
            "manifestVersion": 2, "id": "warn", "name": "Warn", "version": "1.0.0", "execution": "declarative",
            "engines": {"lumen": ">=0.1.0"},
            "contributes": {"commands": [{"id": "lost", "title": "Lost", "palette": false, "action": {"slash": "/help"}}]}
        });
        assert!(fs::write(root.join("lumen-plugin.json"), manifest.to_string()).is_ok());
        let report = validate_dir(&root);
        assert!(report.is_ok());
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("cannot be reached"))
        );
        assert!(report.warnings.iter().any(|w| w.starts_with("description")));
    }
}
