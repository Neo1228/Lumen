//! Fixture scenes for the plugin UI: the expanded plugin in Settings, the consent dialog and a
//! plugin-drawn page. The plugins are built in memory (no files, no processes) so the scenes are
//! deterministic.

use std::path::PathBuf;
use std::sync::Arc;

use lumen_workspace::plugins::Plugin;
use lumen_workspace::plugins::v2::consent::ConsentState;
use lumen_workspace::plugins::v2::lock::{Provenance, SourceKind};
use lumen_workspace::plugins::v2::manifest::{Format, parse_value};
use lumen_workspace::plugins::v2::registry::{PluginV2, into_plugin};
use serde_json::{Value, json};

use crate::State;

fn scene_plugin(manifest: &Value, consented: bool, installed: bool) -> Plugin {
    let manifest = parse_value(manifest).unwrap_or_else(|err| unreachable_scene(&err));
    let consent = if consented {
        ConsentState::Granted(manifest.capabilities.clone())
    } else {
        ConsentState::Missing
    };
    let id = manifest.id.clone();
    let provenance = installed.then(|| Provenance {
        kind: SourceKind::Git,
        origin: "https://git.acme.dev/acme/build-watch".into(),
        reference: Some("v1.2.0".into()),
        commit: Some("9f3c1d7a42b0e5f6".into()),
        content_hash: "0".repeat(64),
        version: manifest.version.to_string(),
        installed_at: 0,
        catalog: None,
    });
    let v2 = PluginV2 {
        manifest: Arc::new(manifest),
        dir: PathBuf::from("/plugins").join(&id),
        format: Format::Json,
        programs: String::new(),
        sandbox: None,
        consent,
        provenance,
    };
    let source = if installed { "local" } else { "repo" };
    into_plugin(v2, &id, source, "0".repeat(64), true)
}

/// A scene that cannot build its fixture is a bug in the fixture, found the first time it renders.
fn unreachable_scene(err: &str) -> ! {
    eprintln!("plugin scene fixture is invalid: {err}");
    std::process::exit(70)
}

fn build_watch() -> Value {
    serde_json::from_str(BUILD_WATCH).unwrap_or(Value::Null)
}

const BUILD_WATCH: &str = r##"{
        "manifestVersion": 2, "id": "build-watch", "name": "Build Watch", "version": "1.2.0", "execution": "declarative",
        "description": "Shows the state of your last build in the status bar.",
        "engines": {"lumen": ">=0.1.0", "hostApi": "1.0"}, "capabilities": ["settings:own"],
        "contributes": {
            "commands": [
                {"id": "open", "title": "Open build board", "action": {"panel": "board"}},
                {"id": "rebuild", "title": "Rebuild", "action": {"slash": "/run make"}}
            ],
            "settings": [
                {"key": "watch", "title": "Watch builds", "description": "Update the status bar while a build runs.", "type": "boolean", "default": true},
                {"key": "level", "title": "Notify on", "type": "string", "enum": ["failures", "everything"], "enumLabels": ["Failures", "Everything"], "default": "failures"},
                {"key": "branch", "title": "Branch filter", "type": "string", "default": "main"}
            ],
            "panels": [{"id": "board", "title": "Build board", "icon": "gauge", "tree": {"type": "stack", "gap": "md", "children": [
                {"type": "heading", "text": "Last build", "level": 2},
                {"type": "keyValue", "items": [{"label": "Branch", "value": "main"}, {"label": "Commit", "value": "9f3c1d7"}, {"label": "Duration", "value": "2m 14s"}]},
                {"type": "progress", "value": 0.72, "label": "Tests 72%"},
                {"type": "table", "columns": [{"key": "job", "title": "Job"}, {"key": "state", "title": "State"}, {"key": "secs", "title": "Seconds", "align": "right"}], "rows": [
                    {"job": "lint", "state": "passed", "secs": 41}, {"job": "unit", "state": "passed", "secs": 96}, {"job": "e2e", "state": "running", "secs": 77}
                ]},
                {"type": "list", "items": [
                    {"id": "a", "title": "Flaky test: reconnect", "subtitle": "failed twice this week", "badge": "flaky", "tone": "warning", "command": "rebuild"},
                    {"id": "b", "title": "Slow step: bundle", "subtitle": "took 48s", "command": "rebuild"}
                ]},
                {"type": "form", "command": "rebuild", "submitLabel": "Rebuild", "fields": [
                    {"key": "target", "label": "Target", "type": "select", "options": [{"value": "debug"}, {"value": "release"}], "default": "debug"},
                    {"key": "clean", "label": "Clean first", "type": "checkbox", "default": false},
                    {"key": "jobs", "label": "Parallel jobs", "type": "number", "default": 4}
                ]},
                {"type": "code", "text": "make test\n  PASS lint\n  PASS unit"},
                {"type": "stack", "direction": "row", "gap": "sm", "children": [
                    {"type": "badge", "text": "main", "tone": "accent"},
                    {"type": "button", "label": "Rebuild", "command": "rebuild", "variant": "primary"},
                    {"type": "button", "label": "Open", "command": "open"}
                ]}
            ]}}],
            "statusBarItems": [{"id": "state", "text": "build ok", "icon": "gauge", "tone": "success", "tooltip": "Last build passed", "command": "open"}]
        }
    }"##;

fn net_sync() -> Value {
    json!({
        "manifestVersion": 2, "id": "net-sync", "name": "Net Sync", "version": "0.4.0", "execution": "command",
        "description": "Pulls release notes from the web and files them as notes.",
        "engines": {"lumen": ">=0.1.0", "hostApi": "1.4"}, "main": {"program": "python3", "args": ["sync.py"]},
        "capabilities": [
            "notifications:show", "storage:own",
            {"kind": "net:fetch", "hosts": ["api.acme.dev", "*.cdn.acme.dev"]},
            {"kind": "fs:write", "roots": ["workspace"]},
            {"kind": "process:spawn", "programs": ["git"]}
        ],
        "contributes": {"commands": [{"id": "sync", "title": "Sync release notes"}], "keybindings": [{"command": "sync", "key": "Mod+Alt+S"}]}
    })
}

impl State {
    fn scene_plugins(&mut self, plugins: Vec<Plugin>, selected: Option<&str>) {
        self.ext.plugins = plugins;
        self.ext.plugin_host.selected = selected.map(str::to_owned);
        self.show_settings_pane(crate::SettingsPane::Plugins);
    }

    /// Settings → Plugins with the Build Watch plugin expanded.
    pub(crate) fn scene_plugin_detail(&mut self) {
        let dusk = json!({
            "manifestVersion": 2, "id": "dusk-pack", "name": "Dusk Pack", "version": "1.0.0", "execution": "data",
            "engines": {"lumen": ">=0.1.0"}, "contributes": {"themes": [{"id": "dusk", "title": "Dusk", "path": "dusk.json"}]}
        });
        let plugins = vec![
            scene_plugin(&build_watch(), true, true),
            scene_plugin(&dusk, false, false),
            scene_plugin(&net_sync(), false, false),
        ];
        self.scene_plugins(plugins, Some("build-watch"));
    }

    /// The consent dialog of a plugin that runs a program and asks for scoped permissions.
    pub(crate) fn scene_plugin_consent(&mut self) {
        self.scene_plugins(vec![scene_plugin(&net_sync(), false, false)], None);
        self.request_plugin_consent("net-sync");
    }

    /// A panel drawn from a plugin's declarative tree, with its status bar item.
    pub(crate) fn scene_plugin_page(&mut self) {
        self.ext.plugins = vec![scene_plugin(&build_watch(), true, true)];
        self.open_plugin_surface("build-watch", false, "board");
    }

    /// Settings -> Plugins with two catalogs loaded: one signed, one that failed to verify.
    pub(crate) fn scene_plugin_gallery(&mut self) {
        use lumen_workspace::plugins::v2::catalog::{self, CatalogSource};
        let index = json!({"catalogVersion": 1, "id": "acme", "name": "Acme plugins", "plugins": [
            {"id": "build-watch", "name": "Build Watch", "version": "1.3.0", "description": "Shows the state of your last build in the status bar.",
             "author": "Acme", "execution": "declarative", "capabilities": ["settings:own"],
             "source": {"kind": "archive", "url": "https://plugins.acme.dev/build-watch-1.3.0.zip", "sha256": "0".repeat(64)}},
            {"id": "release-notes", "name": "Release Notes", "version": "0.4.0", "description": "Drafts release notes from merged pull requests.",
             "author": "Acme", "execution": "command", "capabilities": ["net:fetch", "fs:write"],
             "source": {"kind": "git", "url": "https://git.acme.dev/acme/release-notes", "commit": "9f3c1d7a42b0e5f6"}}
        ]});
        let seed = [5u8; 32];
        let signed = catalog::sign_index(&index, seed).unwrap_or(Value::Null);
        let pinned = catalog::public_key_hex(seed);
        let sources = [
            CatalogSource {
                name: "Acme".into(),
                location: "https://plugins.acme.dev/index.json".into(),
                key: Some(pinned),
            },
            CatalogSource {
                name: "Community".into(),
                location: "https://community.invalid/plugins.json".into(),
                key: Some(catalog::public_key_hex([6u8; 32])),
            },
        ];
        let mut loaded = Vec::new();
        for source in &sources {
            let _ = catalog::add_source(&self.host.data_dir, source.clone());
            let bytes = signed.to_string();
            loaded.push((
                source.clone(),
                catalog::parse_index(bytes.as_bytes(), source.key.as_deref()),
            ));
        }
        self.ext.plugin_host.catalog.set_loaded(loaded);
        self.ext.plugins = vec![scene_plugin(&build_watch(), true, true)];
        self.ext.plugin_host.selected = None;
        self.show_settings_pane(crate::SettingsPane::Plugins);
    }
}
