//! The JSON Schema of manifest format 2 and the host API reference table, generated from the same
//! constants the validator uses. Goldens under `docs/` pin both: change a limit or a name and the
//! golden test fails until the files are regenerated (`LUMEN_UPDATE_GOLDEN=1 cargo test ...`).

use super::caps::ALL_KINDS;
use super::contrib::{ICONS, LIMITS, MENU_TARGETS, PUSH_EVENTS};
use super::hooks::{HOOK_EVENTS, OnError};
use super::host::method_table;
use super::profile::{ALL_PROFILES, POINT_PROFILES, RESERVED_POINTS};
use super::ui_tree;
use crate::hook_gate::PRE_TOOL_EVENT;
use serde_json::{Value, json};

const ID_PATTERN: &str = "^[a-z][a-z0-9_-]{0,63}$";
const IDENT_PATTERN: &str = "^[a-z][a-z0-9._-]{0,63}$";

fn ident() -> Value {
    json!({"type": "string", "pattern": IDENT_PATTERN})
}

fn path() -> Value {
    json!({"type": "string", "description": "Relative path inside the plugin; no '..', absolute paths, backslashes or device names."})
}

fn array_of(item: Value, point: &str) -> Value {
    let max = LIMITS
        .iter()
        .find(|(name, _)| *name == point)
        .map_or(16, |(_, max)| *max);
    json!({"type": "array", "maxItems": max, "items": item})
}

fn object(required: &[&str], properties: Value) -> Value {
    json!({"type": "object", "additionalProperties": false, "required": required, "properties": properties})
}

fn env() -> Value {
    json!({"type": "object", "maxProperties": 32, "additionalProperties": {"type": "string", "maxLength": 1024}})
}

fn strings(max: usize) -> Value {
    json!({"type": "array", "maxItems": max, "items": {"type": "string", "maxLength": 512}})
}

fn capability() -> Value {
    json!({"oneOf": [
        {"type": "string", "enum": ["storage:own", "secrets:own", "settings:own", "notifications:show", "terminal:send", "terminal:read", "workspace:read", "workspace:write", "agent:read", "agent:launch", "appearance:write", "automation:read", "automation:write", "history:read"]},
        object(&["kind", "roots"], json!({"kind": {"enum": ["fs:read", "fs:write"]}, "roots": {"type": "array", "minItems": 1, "items": {"enum": ["workspace", "plugin-data", "plugin-dir"]}}})),
        object(&["kind", "hosts"], json!({"kind": {"const": "net:fetch"}, "hosts": {"type": "array", "minItems": 1, "maxItems": 16, "items": {"type": "string", "description": "api.acme.dev or *.acme.dev"}}})),
        object(&["kind", "programs"], json!({"kind": {"const": "process:spawn"}, "programs": {"type": "array", "minItems": 1, "maxItems": 16, "items": {"type": "string", "description": "A bare program name or ./path inside the plugin"}}})),
    ]})
}

fn hook() -> Value {
    let mut hook = object(
        &["event"],
        json!({"event": {"enum": HOOK_EVENTS}, "onError": {"enum": OnError::NAMES, "description": "What happens to the tool call when the plugin ends by itself or answers something else; pass when absent. Any other missing answer refuses the call"}}),
    );
    // The other events tell of something that already happened: there is nothing to refuse.
    hook["if"] = json!({"required": ["onError"], "properties": {"onError": {"const": OnError::Deny.name()}}});
    hook["then"] = json!({"properties": {"event": {"const": PRE_TOOL_EVENT}}});
    hook
}

fn contributes() -> Value {
    let command = object(
        &["id", "title"],
        json!({
            "id": ident(), "title": {"type": "string", "maxLength": 128}, "description": {"type": "string", "maxLength": 256},
            "when": {"enum": ["global", "workspace"]}, "slash": {"type": "string", "description": "Slash alias, lowercase letters, digits and '-'"},
            "palette": {"type": "boolean", "default": true},
            "action": {"type": "object", "minProperties": 1, "maxProperties": 1, "additionalProperties": false, "properties": {"slash": {"type": "string", "pattern": "^/"}, "panel": ident(), "page": ident()}}
        }),
    );
    let file_entry = object(
        &["id", "title", "path"],
        json!({"id": ident(), "title": {"type": "string", "maxLength": 128}, "path": path()}),
    );
    let program_entry = |extra: Value| {
        let mut props = json!({"id": ident(), "title": {"type": "string", "maxLength": 128}, "program": {"type": "string"}, "args": strings(32), "env": env()});
        if let (Some(map), Some(extra)) = (props.as_object_mut(), extra.as_object()) {
            map.extend(extra.clone());
        }
        props
    };
    let panel = object(
        &["id", "title"],
        json!({"id": ident(), "title": {"type": "string", "maxLength": 64}, "icon": {"enum": ICONS}, "tree": {"$ref": "#/$defs/uiNode"}}),
    );
    let mut props = serde_json::Map::new();
    props.insert("commands".into(), array_of(command, "commands"));
    props.insert("keybindings".into(), array_of(object(&["command", "key"], json!({"command": ident(), "key": {"type": "string", "description": "A chord such as Mod+Shift+K"}, "when": {"enum": ["global", "workspace"]}})), "keybindings"));
    props.insert("themes".into(), array_of(file_entry.clone(), "themes"));
    props.insert(
        "terminalThemes".into(),
        array_of(file_entry, "terminalThemes"),
    );
    props.insert(
        "terminalProfiles".into(),
        array_of(
            object(&["id", "title", "program"], program_entry(json!({}))),
            "terminalProfiles",
        ),
    );
    props.insert("quickCommands".into(), array_of(object(&["id", "title", "text"], json!({"id": ident(), "title": {"type": "string"}, "text": {"type": "string", "maxLength": 1024}, "enter": {"type": "boolean"}})), "quickCommands"));
    props.insert("agents".into(), array_of(object(&["id", "name", "command"], json!({"id": ident(), "name": {"type": "string", "maxLength": 64}, "command": {"type": "string"}, "args": strings(32), "env": env(), "description": {"type": "string", "maxLength": 256}})), "agents"));
    props.insert("mcpServers".into(), array_of(object(&["name"], json!({"name": {"type": "string", "pattern": "^[A-Za-z0-9_-]{1,64}$"}, "url": {"type": "string", "pattern": "^https://"}, "command": {"type": "string"}, "args": strings(64), "env": env()})), "mcpServers"));
    props.insert("settings".into(), array_of(object(&["key", "title", "type"], json!({"key": ident(), "title": {"type": "string"}, "description": {"type": "string"}, "type": {"enum": ["string", "number", "integer", "boolean"]}, "default": {"type": ["string", "number", "boolean"]}, "enum": {"type": "array", "maxItems": 64}, "enumLabels": strings(64), "minimum": {"type": "number"}, "maximum": {"type": "number"}, "maxLength": {"type": "integer"}, "multiline": {"type": "boolean"}, "placeholder": {"type": "string"}})), "settings"));
    props.insert("panels".into(), array_of(panel.clone(), "panels"));
    props.insert("pages".into(), array_of(panel, "pages"));
    props.insert("statusBarItems".into(), array_of(object(&["id"], json!({"id": ident(), "text": {"type": "string", "maxLength": 48}, "icon": {"enum": ICONS}, "tone": {"enum": ["neutral", "accent", "success", "warning", "danger"]}, "tooltip": {"type": "string"}, "alignment": {"enum": ["left", "right"]}, "command": ident()})), "statusBarItems"));
    props.insert("skills".into(), array_of(object(&["id", "title", "path"], json!({"id": ident(), "title": {"type": "string"}, "description": {"type": "string"}, "path": {"type": "string", "pattern": "\\.md$"}})), "skills"));
    props.insert("contextMenus".into(), array_of(object(&["id", "title", "target", "command"], json!({"id": ident(), "title": {"type": "string", "maxLength": 64}, "target": {"enum": MENU_TARGETS}, "command": ident()})), "contextMenus"));
    props.insert("languagePacks".into(), array_of(object(&["locale", "path"], json!({"locale": {"type": "string"}, "path": path(), "displayName": {"type": "string"}})), "languagePacks"));
    props.insert("hooks".into(), array_of(hook(), "hooks"));
    props.insert(
        "events".into(),
        array_of(
            object(&["on"], json!({"on": {"enum": PUSH_EVENTS}})),
            "events",
        ),
    );
    for reserved in RESERVED_POINTS {
        props.insert(reserved.into(), json!({"type": "array", "maxItems": 0, "description": "Reserved for a later format; must be empty."}));
    }
    json!({"type": "object", "additionalProperties": false, "properties": props})
}

fn ui_node() -> Value {
    json!({
        "description": format!("A declarative UI node. At most {} nodes, {} levels deep, {} KiB.", ui_tree::MAX_NODES, ui_tree::MAX_DEPTH, ui_tree::MAX_TREE_BYTES / 1024),
        "type": "object", "required": ["type"],
        "properties": {"type": {"enum": ["stack", "text", "heading", "badge", "button", "list", "table", "keyValue", "form", "progress", "code", "divider"]}},
    })
}

/// The manifest JSON Schema (draft 2020-12).
pub(crate) fn manifest_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://raw.githubusercontent.com/Neo1228/Lumen/main/docs/schemas/plugins/lumen-plugin.v2.schema.json",
        "title": "Lumen plugin manifest (format 2)",
        "type": "object",
        "additionalProperties": false,
        "required": ["manifestVersion", "id", "name", "version", "engines", "execution"],
        "properties": {
            "$schema": {"type": "string"},
            "manifestVersion": {"const": 2},
            "id": {"type": "string", "pattern": ID_PATTERN},
            "name": {"type": "string", "maxLength": 64},
            "version": {"type": "string", "description": "Semantic version, 1.2.3"},
            "description": {"type": "string", "maxLength": 1024},
            "author": object(&["name"], json!({"name": {"type": "string", "maxLength": 64}, "url": {"type": "string", "pattern": "^https://"}})),
            "repository": {"type": "string", "pattern": "^https://"},
            "license": {"type": "string"},
            "homepage": {"type": "string", "pattern": "^https://"},
            "icon": path(),
            "engines": object(&["lumen"], json!({"lumen": {"type": "string", "pattern": "^>=\\d+\\.\\d+\\.\\d+", "description": "Oldest Lumen the plugin runs on"}, "hostApi": {"type": "string", "pattern": "^\\d+\\.\\d+$", "description": "Host API version the plugin targets; must cover every capability it uses"}})),
            "execution": {"enum": ALL_PROFILES.map(|profile| profile.name()), "description": "Most authority the plugin needs, least first"},
            "main": object(&["program"], json!({"program": {"type": "string", "description": "A program name or ./path inside the plugin"}, "args": strings(32), "env": env()})),
            "capabilities": {"type": "array", "maxItems": 32, "items": capability()},
            "contributes": contributes(),
        },
        "$defs": {"uiNode": ui_node()},
        "x-lumen": {
            "capabilityKinds": ALL_KINDS.map(|kind| kind.name()),
            "pointProfiles": POINT_PROFILES.iter().map(|(point, profile)| json!({"point": point, "minimumProfile": profile.name()})).collect::<Vec<_>>(),
        },
    })
}

/// Pretty JSON with a trailing newline, the form the golden stores.
pub fn manifest_schema_text() -> String {
    serde_json::to_string_pretty(&manifest_schema()).unwrap_or_default() + "\n"
}

/// The host API as a Markdown table.
pub fn host_api_table() -> String {
    let mut out = String::from("| Method | Capability | Since |\n| --- | --- | --- |\n");
    for (method, capability, (major, minor)) in method_table() {
        out.push_str(&format!(
            "| `{method}` | {} | {major}.{minor} |\n",
            capability.map_or_else(|| "none".to_owned(), |cap| format!("`{cap}`"))
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str, actual: &str) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/schemas/plugins")
            .join(name);
        if lumen_common::proc::login_env::var_os("LUMEN_UPDATE_GOLDEN").is_some() {
            assert!(std::fs::write(&path, actual).is_ok());
            return;
        }
        assert!(
            std::fs::read_to_string(&path).unwrap_or_default() == actual,
            "{name} is out of date; run LUMEN_UPDATE_GOLDEN=1 cargo test -p lumen-workspace golden"
        );
    }

    #[test]
    fn generated_docs_match_the_golden_files() {
        check("lumen-plugin.v2.schema.json", &manifest_schema_text());
        check("host-api-methods.md", &host_api_table());
    }

    #[test]
    fn schema_mentions_every_point_and_profile() {
        let schema = manifest_schema();
        let points = schema["properties"]["contributes"]["properties"]
            .as_object()
            .map_or(0, |map| map.len());
        assert_eq!(points, 17 + 3, "17 points plus 3 reserved");
        assert_eq!(
            schema["properties"]["execution"]["enum"],
            json!(["data", "declarative", "mcp", "command"])
        );
        assert_eq!(
            schema["x-lumen"]["capabilityKinds"]
                .as_array()
                .map(Vec::len),
            Some(18)
        );
    }

    /// Valid and invalid manifests are accepted and refused the way the schema says (a hand check of
    /// the keys the schema requires, as the validator is the source of truth).
    #[test]
    fn schema_required_keys_are_the_validators() {
        let schema = manifest_schema();
        let required: Vec<&str> = schema["required"]
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let mut manifest = json!({"manifestVersion": 2, "id": "a-b", "name": "A", "version": "1.0.0", "execution": "data", "engines": {"lumen": ">=0.1.0"}});
        assert!(super::super::manifest::parse_value(&manifest).is_ok());
        for key in required {
            let mut without = manifest.clone();
            without.as_object_mut().map(|map| map.remove(key));
            assert!(
                super::super::manifest::parse_value(&without).is_err(),
                "{key} must be required"
            );
        }
        manifest["extra"] = json!(1);
        assert!(super::super::manifest::parse_value(&manifest).is_err());
    }
}
