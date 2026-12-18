//! `lumen-plugin.json` loading and validation. A manifest is declarative
//! data only; every list and string is bounded.

use super::{PluginCommand, PluginManifest, PluginMcpServer};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::Read as _;
use std::path::Path;

const MAX_MANIFEST_BYTES: u64 = 128 * 1024;
const MAX_NAME_CHARS: usize = 128;
const MAX_VERSION_CHARS: usize = 64;
const MAX_DESCRIPTION_CHARS: usize = 1024;
const MAX_COMMAND_DESCRIPTION_CHARS: usize = 256;
const MAX_HOOK_EVENT_CHARS: usize = 128;
const MAX_COMMANDS: usize = 32;
const MAX_HOOK_EVENTS: usize = 16;
const MAX_HOOK_COMMANDS: usize = 8;
const MAX_MCP_SERVERS: usize = 16;
const MAX_ALIAS_CHARS: usize = 128;
const MAX_COMMAND_CHARS: usize = 512;
const MAX_HOOK_COMMAND_CHARS: usize = 2048;
const MAX_MCP_NAME_CHARS: usize = 128;
const MAX_MCP_COMMAND_CHARS: usize = 4096;
const MAX_MCP_ARGS: usize = 128;
const MAX_MCP_ARG_CHARS: usize = 4096;
const MAX_MCP_ENV: usize = 64;
const MAX_ENV_KEY_CHARS: usize = 128;
const MAX_ENV_VALUE_CHARS: usize = 4096;

const ALLOWED_PERMISSIONS: [&str; 4] = ["commands", "hooks", "mcp", "theme"];

type Res<T> = Result<T, String>;

/// Read and validate `lumen-plugin.json`. The error names the offending field (`commands[2].alias: ...`)
/// so a plugin author can fix it. The returned hash covers the manifest bytes; [`super::discover()`] mixes in
/// the rest of the plugin directory and its scope.
pub(super) fn load_manifest(path: &Path) -> Res<(PluginManifest, String)> {
    let link_meta =
        fs::symlink_metadata(path).map_err(|err| format!("cannot read manifest: {err}"))?;
    if link_meta.file_type().is_symlink() {
        return Err(
            "manifest is a symbolic link; it must be a regular file inside the plugin".into(),
        );
    }
    let metadata = fs::metadata(path).map_err(|err| format!("cannot read manifest: {err}"))?;
    if !metadata.is_file() {
        return Err("manifest is not a file".into());
    }
    if metadata.len() > MAX_MANIFEST_BYTES {
        return Err(format!(
            "manifest is larger than {} KiB",
            MAX_MANIFEST_BYTES / 1024
        ));
    }
    let file = fs::File::open(path).map_err(|err| format!("cannot read manifest: {err}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("cannot read manifest: {err}"))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(format!(
            "manifest is larger than {} KiB",
            MAX_MANIFEST_BYTES / 1024
        ));
    }
    let hash = manifest_hash(&bytes);
    let raw =
        String::from_utf8(bytes).map_err(|_invalid| "manifest is not valid UTF-8".to_string())?;
    let value = serde_json::from_str::<Value>(&raw)
        .map_err(|err| format!("manifest is not valid JSON: {err}"))?;
    validate_manifest(&value).map(|manifest| (manifest, hash))
}

fn manifest_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    lumen_core::hash::hex_encode(&Sha256::digest(bytes))
}

fn validate_manifest(value: &Value) -> Res<PluginManifest> {
    let object = value
        .as_object()
        .ok_or("the manifest must be a JSON object")?;
    // Metadata fields other tools write (`id`, `author`, ...) are accepted and ignored; anything else is
    // an error, so a typo such as "permisions" cannot silently drop a restriction.
    const KNOWN: [&str; 12] = [
        "name",
        "version",
        "description",
        "commands",
        "hooks",
        "mcp",
        "permissions",
        "id",
        "author",
        "license",
        "homepage",
        "repository",
    ];
    if let Some(unknown) = object.keys().find(|key| !KNOWN.contains(&key.as_str())) {
        return Err(format!(
            "unknown field '{unknown}' (expected one of: {})",
            KNOWN.join(", ")
        ));
    }
    let name = required_text(object.get("name"), MAX_NAME_CHARS, "name")?;
    let version = required_text(object.get("version"), MAX_VERSION_CHARS, "version")?;
    let description = optional_text(
        object.get("description"),
        MAX_DESCRIPTION_CHARS,
        "description",
    )?;

    let commands = parse_commands(object.get("commands"))?;
    let hooks = parse_hooks(object.get("hooks"))?;
    let mcp = parse_mcp(object.get("mcp"))?;
    let permissions = parse_permissions(object.get("permissions"))?;

    // What a plugin may contribute is exactly what it declared: a feature without its permission is an
    // error, not a silent grant. Hooks and MCP servers run programs, so they must be asked for by name.
    if let Some(declared) = &permissions {
        for (present, permission, what) in [
            (!commands.is_empty(), "commands", "commands"),
            (!hooks.is_empty(), "hooks", "hooks"),
            (!mcp.is_empty(), "mcp", "mcp servers"),
        ] {
            if present && !declared.iter().any(|item| item == permission) {
                return Err(format!(
                    "the plugin declares {what} but its permissions {declared:?} do not include \"{permission}\""
                ));
            }
        }
    }

    Ok(PluginManifest {
        name,
        version,
        description,
        commands,
        hooks,
        mcp,
        permissions: permissions.unwrap_or_default(),
    })
}

/// Display text shown in `/plugin` and help: single line, bounded, no control characters, so a
/// manifest cannot spoof other rows or inject terminal escapes into the trust prompt.
fn display_text(raw: &str, max_chars: usize, field: &str) -> Res<String> {
    let text = raw.trim();
    if text.chars().count() > max_chars {
        return Err(format!("{field}: longer than {max_chars} characters"));
    }
    if text.chars().any(char::is_control) {
        return Err(format!(
            "{field}: contains a control character (it must be one plain line)"
        ));
    }
    Ok(text.to_string())
}

fn as_text<'a>(value: &'a Value, field: &str) -> Res<&'a str> {
    value
        .as_str()
        .ok_or_else(|| format!("{field}: expected a string, found {}", kind(value)))
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

fn required_text(value: Option<&Value>, max_chars: usize, field: &str) -> Res<String> {
    let value = value.ok_or_else(|| format!("{field}: required"))?;
    let text = display_text(as_text(value, field)?, max_chars, field)?;
    if text.is_empty() {
        return Err(format!("{field}: must not be empty"));
    }
    Ok(text)
}

fn optional_text(value: Option<&Value>, max_chars: usize, field: &str) -> Res<String> {
    match value {
        None | Some(Value::Null) => Ok(String::new()),
        Some(other) => display_text(as_text(other, field)?, max_chars, field),
    }
}

fn too_many(field: &str, len: usize, max: usize) -> String {
    format!("{field}: {len} entries, at most {max} allowed")
}

pub(super) fn normalize_alias(input: &str) -> String {
    input.trim().trim_start_matches('/').trim().to_lowercase()
}

fn list<'a>(value: Option<&'a Value>, field: &str, max: usize) -> Res<&'a [Value]> {
    match value {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(array)) if array.len() > max => Err(too_many(field, array.len(), max)),
        Some(Value::Array(array)) => Ok(array),
        Some(other) => Err(format!("{field}: expected an array, found {}", kind(other))),
    }
}

fn parse_commands(value: Option<&Value>) -> Res<Vec<PluginCommand>> {
    let array = list(value, "commands", MAX_COMMANDS)?;
    let mut commands = Vec::with_capacity(array.len());
    let mut seen = HashSet::new();
    for (index, item) in array.iter().enumerate() {
        let at = format!("commands[{index}]");
        let (alias_raw, command_raw, description) = match item {
            Value::String(text) => {
                let (alias, command) = text.split_once('=').ok_or_else(|| {
                    format!("{at}: a string command must look like \"/alias=command\"")
                })?;
                (alias.to_string(), command.to_string(), String::new())
            }
            Value::Object(object) => {
                let alias = as_text(
                    object
                        .get("alias")
                        .ok_or_else(|| format!("{at}.alias: required"))?,
                    &format!("{at}.alias"),
                )?
                .to_string();
                let command = as_text(
                    object
                        .get("command")
                        .ok_or_else(|| format!("{at}.command: required"))?,
                    &format!("{at}.command"),
                )?
                .to_string();
                let description = optional_text(
                    object.get("description"),
                    MAX_COMMAND_DESCRIPTION_CHARS,
                    &format!("{at}.description"),
                )?;
                (alias, command, description)
            }
            other => {
                return Err(format!(
                    "{at}: expected a string or an object, found {}",
                    kind(other)
                ));
            }
        };
        let alias = normalize_alias(&alias_raw);
        if alias.is_empty() {
            return Err(format!("{at}: the alias is empty"));
        }
        if alias.chars().count() > MAX_ALIAS_CHARS {
            return Err(format!(
                "{at}: the alias is longer than {MAX_ALIAS_CHARS} characters"
            ));
        }
        let command = command_raw.trim().to_string();
        if command.is_empty() {
            return Err(format!("{at}: the command is empty"));
        }
        if command.chars().count() > MAX_COMMAND_CHARS {
            return Err(format!(
                "{at}: the command is longer than {MAX_COMMAND_CHARS} characters"
            ));
        }
        if !seen.insert(alias.clone()) {
            return Err(format!("{at}: the alias \"{alias}\" is defined twice"));
        }
        commands.push(PluginCommand {
            alias,
            command,
            description,
        });
    }
    Ok(commands)
}

fn parse_hooks(value: Option<&Value>) -> Res<Vec<(String, Vec<String>)>> {
    let object = match value {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Object(object)) => object,
        Some(other) => {
            return Err(format!(
                "hooks: expected an object of event -> commands, found {}",
                kind(other)
            ));
        }
    };
    if object.len() > MAX_HOOK_EVENTS {
        return Err(too_many("hooks", object.len(), MAX_HOOK_EVENTS));
    }
    let mut hooks = Vec::with_capacity(object.len());
    let mut seen = HashSet::new();
    for (event_raw, list_value) in object {
        let event = event_raw.trim();
        let at = format!("hooks.{event}");
        if event.is_empty() {
            return Err("hooks: an event name is empty".into());
        }
        if event.chars().count() > MAX_HOOK_EVENT_CHARS {
            return Err(format!(
                "hooks: the event name \"{event}\" is longer than {MAX_HOOK_EVENT_CHARS} characters"
            ));
        }
        if !seen.insert(event.to_string()) {
            return Err(format!("{at}: the event is listed twice"));
        }
        let array = list(Some(list_value), &at, MAX_HOOK_COMMANDS)?;
        let mut commands = Vec::with_capacity(array.len());
        for (index, item) in array.iter().enumerate() {
            let field = format!("{at}[{index}]");
            let command = as_text(item, &field)?.trim();
            if command.is_empty() {
                return Err(format!("{field}: the command is empty"));
            }
            if command.chars().count() > MAX_HOOK_COMMAND_CHARS {
                return Err(format!(
                    "{field}: the command is longer than {MAX_HOOK_COMMAND_CHARS} characters"
                ));
            }
            commands.push(command.to_string());
        }
        hooks.push((event.to_string(), commands));
    }
    Ok(hooks)
}

fn parse_mcp(value: Option<&Value>) -> Res<Vec<PluginMcpServer>> {
    let array = list(value, "mcp", MAX_MCP_SERVERS)?;
    let mut servers = Vec::with_capacity(array.len());
    let mut seen = HashSet::new();
    for (index, item) in array.iter().enumerate() {
        let at = format!("mcp[{index}]");
        let object = item
            .as_object()
            .ok_or_else(|| format!("{at}: expected an object, found {}", kind(item)))?;
        let field = |key: &str| format!("{at}.{key}");
        let name = as_text(
            object
                .get("name")
                .ok_or_else(|| format!("{}: required", field("name")))?,
            &field("name"),
        )?
        .trim()
        .to_string();
        if name.is_empty()
            || name.chars().count() > MAX_MCP_NAME_CHARS
            || name.chars().any(char::is_control)
        {
            return Err(format!(
                "{}: must be 1-{MAX_MCP_NAME_CHARS} printable characters",
                field("name")
            ));
        }
        if !seen.insert(name.clone()) {
            return Err(format!(
                "{}: the server \"{name}\" is defined twice",
                field("name")
            ));
        }
        let command = as_text(
            object
                .get("command")
                .ok_or_else(|| format!("{}: required", field("command")))?,
            &field("command"),
        )?
        .trim()
        .to_string();
        if command.is_empty()
            || command.chars().count() > MAX_MCP_COMMAND_CHARS
            || command.chars().any(char::is_control)
        {
            return Err(format!(
                "{}: must be 1-{MAX_MCP_COMMAND_CHARS} printable characters",
                field("command")
            ));
        }
        let args = match object.get("args") {
            None | Some(Value::Null) => Vec::new(),
            Some(other) => {
                let array = list(Some(other), &field("args"), MAX_MCP_ARGS)?;
                let mut args = Vec::with_capacity(array.len());
                for (arg_index, arg) in array.iter().enumerate() {
                    let arg_field = format!("{}[{arg_index}]", field("args"));
                    let arg = as_text(arg, &arg_field)?;
                    if arg.chars().count() > MAX_MCP_ARG_CHARS {
                        return Err(format!(
                            "{arg_field}: longer than {MAX_MCP_ARG_CHARS} characters"
                        ));
                    }
                    args.push(arg.to_string());
                }
                args
            }
        };
        let env = match object.get("env") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Object(map)) => {
                if map.len() > MAX_MCP_ENV {
                    return Err(too_many(&field("env"), map.len(), MAX_MCP_ENV));
                }
                let mut env = Vec::with_capacity(map.len());
                for (key, val) in map {
                    let env_field = format!("{}.{key}", field("env"));
                    if key.is_empty()
                        || key.chars().count() > MAX_ENV_KEY_CHARS
                        || key
                            .chars()
                            .any(|ch| ch == '=' || ch == '\0' || ch.is_control())
                    {
                        return Err(format!("{}: invalid variable name \"{key}\"", field("env")));
                    }
                    let val = as_text(val, &env_field)?;
                    if val.chars().count() > MAX_ENV_VALUE_CHARS {
                        return Err(format!(
                            "{env_field}: longer than {MAX_ENV_VALUE_CHARS} characters"
                        ));
                    }
                    env.push((key.clone(), val.to_string()));
                }
                env
            }
            Some(other) => {
                return Err(format!(
                    "{}: expected an object, found {}",
                    field("env"),
                    kind(other)
                ));
            }
        };
        servers.push(PluginMcpServer {
            name,
            command,
            args,
            env,
        });
    }
    Ok(servers)
}

fn parse_permissions(value: Option<&Value>) -> Res<Option<Vec<String>>> {
    let array = match value {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(array)) => array,
        Some(other) => {
            return Err(format!(
                "permissions: expected an array, found {}",
                kind(other)
            ));
        }
    };
    let mut permissions = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let field = format!("permissions[{index}]");
        let permission = as_text(item, &field)?.trim().to_lowercase();
        if !ALLOWED_PERMISSIONS.contains(&permission.as_str()) {
            return Err(format!(
                "{field}: unknown permission \"{permission}\" (allowed: {})",
                ALLOWED_PERMISSIONS.join(", ")
            ));
        }
        if !permissions.contains(&permission) {
            permissions.push(permission);
        }
    }
    Ok(Some(permissions))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::discover::discover;
    use crate::plugins::test_support::{test_dir, write_manifest};

    #[test]
    fn permission_violation_rejected() {
        let root = test_dir("perm");
        let cwd = root.join("repo");
        let data = root.join("data");
        let base = cwd.join(".lumen").join("plugins");
        write_manifest(
            &base,
            "missing-command-perm",
            r#"{
                "name": "Nope",
                "version": "1",
                "commands": [{"alias": "a", "command": "b"}],
                "permissions": ["hooks"]
            }"#,
        );
        write_manifest(
            &base,
            "unknown-perm",
            r#"{"name":"Bad","version":"1","permissions":["network"]}"#,
        );
        write_manifest(
            &base,
            "ok-theme-only",
            r#"{"name":"Theme","version":"1","permissions":["theme"]}"#,
        );
        write_manifest(
            &base,
            "missing-hook-perm",
            r#"{
                "name": "Hooker",
                "version": "1",
                "hooks": {"on_turn_complete": ["x"]},
                "permissions": ["commands"]
            }"#,
        );
        write_manifest(
            &base,
            "missing-mcp-perm",
            r#"{
                "name": "Mcp",
                "version": "1",
                "mcp": [{"name": "s", "command": "c"}],
                "permissions": ["commands"]
            }"#,
        );
        let plugins = discover(&cwd, &data);
        assert_eq!(plugins.len(), 1);
        let Some(plugin) = plugins.first() else {
            return;
        };
        assert_eq!(plugin.id, "ok-theme-only");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn malformed_and_invalid_manifests_skipped() {
        let root = test_dir("malformed");
        let cwd = root.join("repo");
        let data = root.join("data");
        let base = cwd.join(".lumen").join("plugins");
        write_manifest(&base, "not-json", "{ nope");
        write_manifest(&base, "empty-name", r#"{"name":"","version":"1"}"#);
        write_manifest(&base, "missing-version", r#"{"name":"X"}"#);
        write_manifest(
            &base,
            "dup-alias",
            r#"{"name":"D","version":"1","commands":["a=x","/A=y"]}"#,
        );
        write_manifest(
            &base,
            "bad-command-form",
            r#"{"name":"D","version":"1","commands":["no-equals"]}"#,
        );
        write_manifest(
            &base,
            "bad-arg",
            r#"{"name":"D","version":"1","mcp":[{"name":"s","command":"c","args":[1]}]}"#,
        );
        write_manifest(
            &base,
            "dup-mcp",
            r#"{"name":"D","version":"1","mcp":[{"name":"s","command":"a"},{"name":"s","command":"b"}]}"#,
        );
        write_manifest(
            &base,
            "empty-hook-cmd",
            r#"{"name":"D","version":"1","hooks":{"on_turn_complete":["  "]}}"#,
        );
        write_manifest(
            &base,
            "empty-hook-event",
            r#"{"name":"D","version":"1","hooks":{"": ["x"]}}"#,
        );
        // Invalid directory id (contains "..").
        write_manifest(&base, "bad..id", r#"{"name":"X","version":"1"}"#);
        // Oversized manifest.
        let padding = "x".repeat(MAX_MANIFEST_BYTES as usize);
        let oversized = format!(r#"{{"name":"Big","version":"1","description":"{padding}"}}"#);
        write_manifest(&base, "oversized", &oversized);
        // A directory without a manifest.
        assert!(fs::create_dir_all(base.join("empty-dir")).is_ok());
        write_manifest(&base, "good", r#"{"name":"Good","version":"1"}"#);

        let plugins = discover(&cwd, &data);
        assert_eq!(plugins.len(), 1);
        let Some(plugin) = plugins.first() else {
            return;
        };
        assert_eq!(plugin.id, "good");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn bounds_enforced() {
        let root = test_dir("bounds");
        let cwd = root.join("repo");
        let data = root.join("data");
        let base = cwd.join(".lumen").join("plugins");

        let too_many_commands: Vec<String> = (0..=MAX_COMMANDS)
            .map(|index| format!(r#"{{"alias":"a{index}","command":"c{index}"}}"#))
            .collect();
        write_manifest(
            &base,
            "too-many-commands",
            &format!(
                r#"{{"name":"C","version":"1","commands":[{}]}}"#,
                too_many_commands.join(",")
            ),
        );

        let mut hooks = String::new();
        for index in 0..=MAX_HOOK_EVENTS {
            if index > 0 {
                hooks.push(',');
            }
            hooks.push_str(&format!(r#""event{index}":["x"]"#));
        }
        write_manifest(
            &base,
            "too-many-events",
            &format!(r#"{{"name":"H","version":"1","hooks":{{"on_turn_complete":["{hooks}"]}}}}"#),
        );

        let hook_cmds = ["x"; MAX_HOOK_COMMANDS + 1].join(",");
        write_manifest(
            &base,
            "too-many-hook-cmds",
            &format!(
                r#"{{"name":"H","version":"1","hooks":{{"on_turn_complete":[{}]}}}}"#,
                hook_cmds
                    .split(',')
                    .map(|cmd| format!(r#""{cmd}""#))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        );

        let too_many_mcp: Vec<String> = (0..=MAX_MCP_SERVERS)
            .map(|index| format!(r#"{{"name":"s{index}","command":"c"}}"#))
            .collect();
        write_manifest(
            &base,
            "too-many-mcp",
            &format!(
                r#"{{"name":"M","version":"1","mcp":[{}]}}"#,
                too_many_mcp.join(",")
            ),
        );

        let long_alias = "a".repeat(MAX_ALIAS_CHARS + 1);
        write_manifest(
            &base,
            "long-alias",
            &format!(r#"{{"name":"L","version":"1","commands":["{long_alias}=cmd"]}}"#),
        );

        let long_command = "c".repeat(MAX_COMMAND_CHARS + 1);
        write_manifest(
            &base,
            "long-command",
            &format!(r#"{{"name":"L","version":"1","commands":["alias={long_command}"]}}"#),
        );

        let at_limit_alias = "a".repeat(MAX_ALIAS_CHARS);
        let at_limit_command = "c".repeat(MAX_COMMAND_CHARS);
        write_manifest(
            &base,
            "at-limits",
            &format!(
                r#"{{"name":"Ok","version":"1","commands":["{at_limit_alias}={at_limit_command}"]}}"#
            ),
        );

        let plugins = discover(&cwd, &data);
        assert_eq!(plugins.len(), 1);
        let Some(plugin) = plugins.first() else {
            return;
        };
        assert_eq!(plugin.id, "at-limits");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn display_text_with_control_characters_or_excess_length_is_rejected() {
        let root = test_dir("display-text");
        let cwd = root.join("repo");
        let data = root.join("data");
        let plugins = cwd.join(".lumen").join("plugins");
        let long_name = "n".repeat(MAX_NAME_CHARS + 1);
        let long_description = "d".repeat(MAX_DESCRIPTION_CHARS + 1);
        let bad = [
            r#"{"name":"A\n- fake [repo] Fake (trusted, enabled)","version":"1"}"#.to_string(),
            r#"{"name":"A","version":"1\u001b[31m"}"#.to_string(),
            r#"{"name":"A","version":"1","description":"x\ny"}"#.to_string(),
            r#"{"name":"A","version":"1","commands":[{"alias":"a","command":"/help","description":"x\u0007"}]}"#.to_string(),
            format!(r#"{{"name":"{long_name}","version":"1"}}"#),
            format!(r#"{{"name":"A","version":"1","description":"{long_description}"}}"#),
        ];
        for (index, manifest) in bad.iter().enumerate() {
            write_manifest(&plugins, &format!("bad{index}"), manifest);
        }
        write_manifest(
            &plugins,
            "good",
            r#"{"name":"Good Plugin","version":"1.2","description":"Fine text, unicode ok: 한글"}"#,
        );
        let found = discover(&cwd, &data);
        let ids: Vec<&str> = found.iter().map(|plugin| plugin.id.as_str()).collect();
        assert_eq!(ids, vec!["good"], "found {ids:?}");
        let _ = fs::remove_dir_all(&root);
    }
}
