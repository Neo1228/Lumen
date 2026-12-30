//! Discovery of format-2 plugins, consent gating and supervision, end to end with the fake plugin.

use super::consent;
#[cfg(unix)]
use super::fakeplugin::spec;
#[cfg(unix)]
use super::runtime::{PluginRuntime, RunState, TEST_SPEC};
use crate::plugins::{Plugin, discover, resolve_alias, set_enabled};
use lumen_common::testutil::TestDir;
use serde_json::json;
use std::fs;
use std::path::Path;

fn write_plugin(base: &Path, id: &str, manifest: &serde_json::Value) {
    let dir = base.join(id);
    assert!(fs::create_dir_all(&dir).is_ok());
    assert!(fs::write(dir.join("lumen-plugin.json"), manifest.to_string()).is_ok());
}

fn command_manifest(id: &str) -> serde_json::Value {
    json!({
        "manifestVersion": 2, "id": id, "name": "Fake", "version": "1.0.0", "execution": "command",
        "engines": {"lumen": ">=0.1.0", "hostApi": "1.5"}, "main": {"program": "fake"},
        "capabilities": ["storage:own"],
        "contributes": {
            "commands": [
                {"id": "store", "title": "Store"},
                {"id": "forbidden", "title": "Forbidden"},
                {"id": "status", "title": "Status"},
                {"id": "hello", "title": "Hello", "slash": "hello", "action": {"slash": "/help"}}
            ],
            "statusBarItems": [{"id": "s", "text": "idle"}],
            "hooks": [{"event": "on_turn_complete"}],
            "events": [{"on": "appearance.changed"}]
        }
    })
}

fn grant_all(data: &Path, plugins: &[Plugin], id: &str) {
    let plugin = plugins.iter().find(|p| p.id == id);
    let Some(Plugin {
        v2: Some(v2),
        manifest_hash,
        ..
    }) = plugin
    else {
        panic!("plugin {id} not found: {plugins:?}");
    };
    assert!(consent::grant(data, &v2.manifest, manifest_hash, None).is_ok());
}

#[test]
fn v2_plugins_need_consent_before_anything_is_contributed() {
    let root = TestDir::new("v2-discover");
    let (cwd, data) = (root.join("repo"), root.join("data"));
    write_plugin(
        &data.join("plugins"),
        "fake-one",
        &command_manifest("fake-one"),
    );
    let plugins = discover(&cwd, &data);
    assert_eq!(plugins.len(), 1);
    assert!(plugins[0].v2.is_some() && !plugins[0].trusted);
    assert_eq!(
        resolve_alias(&plugins, "/hello"),
        None,
        "an unconsented plugin contributes nothing"
    );
    grant_all(&data, &plugins, "fake-one");
    let plugins = discover(&cwd, &data);
    assert!(plugins[0].trusted && !plugins[0].changed);
    assert_eq!(resolve_alias(&plugins, "/hello"), Some("/help".to_owned()));
    assert!(set_enabled(&data, "fake-one", false).is_ok());
    assert_eq!(resolve_alias(&discover(&cwd, &data), "/hello"), None);
}

#[test]
fn editing_a_file_or_widening_capabilities_revokes_consent() {
    let root = TestDir::new("v2-stale");
    let (cwd, data) = (root.join("repo"), root.join("data"));
    let base = data.join("plugins");
    write_plugin(&base, "fake-one", &command_manifest("fake-one"));
    let plugins = discover(&cwd, &data);
    grant_all(&data, &plugins, "fake-one");
    assert!(discover(&cwd, &data)[0].trusted);
    // A script next to the manifest changes: consent is stale, not silently inherited.
    assert!(fs::write(base.join("fake-one").join("run.sh"), "echo hi").is_ok());
    let plugins = discover(&cwd, &data);
    assert!(!plugins[0].trusted && plugins[0].changed);
    grant_all(&data, &plugins, "fake-one");
    assert!(discover(&cwd, &data)[0].trusted);
    let mut wider = command_manifest("fake-one");
    wider["capabilities"] = json!(["storage:own", {"kind": "net:fetch", "hosts": ["a.dev"]}]);
    wider["engines"]["hostApi"] = json!("1.5");
    write_plugin(&base, "fake-one", &wider);
    let plugins = discover(&cwd, &data);
    assert!(!plugins[0].trusted && plugins[0].changed);
}

#[test]
fn id_must_match_the_folder_and_both_manifest_files_are_refused() {
    let root = TestDir::new("v2-id");
    let (cwd, data) = (root.join("repo"), root.join("data"));
    let base = data.join("plugins");
    write_plugin(&base, "folder-name", &command_manifest("other-name"));
    write_plugin(&base, "twice", &command_manifest("twice"));
    assert!(fs::write(base.join("twice").join("lumen-plugin.toml"), "x = 1").is_ok());
    assert!(discover(&cwd, &data).is_empty());
    let problems = crate::plugins::problems(&cwd, &data);
    assert!(
        problems
            .iter()
            .any(|(id, why)| id == "folder-name" && why.contains("must match")),
        "{problems:?}"
    );
    assert!(
        problems
            .iter()
            .any(|(id, why)| id == "twice" && why.contains("keep one")),
        "{problems:?}"
    );
}

#[cfg(unix)]
mod running {
    use super::*;

    fn hook_fake(mode: &'static str, data: &Path, cwd: &Path) {
        let (data, cwd) = (data.to_path_buf(), cwd.to_path_buf());
        TEST_SPEC.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |_original| spec(mode, &data, &cwd)))
        });
    }

    fn setup(label: &str) -> (TestDir, std::path::PathBuf, std::path::PathBuf, Vec<Plugin>) {
        let root = TestDir::new(label);
        let (cwd, data) = (root.join("repo"), root.join("data"));
        write_plugin(
            &data.join("plugins"),
            "fake-one",
            &command_manifest("fake-one"),
        );
        let plugins = discover(&cwd, &data);
        grant_all(&data, &plugins, "fake-one");
        let plugins = discover(&cwd, &data);
        (root, cwd, data, plugins)
    }

    #[test]
    fn a_plugin_that_keeps_crashing_is_parked_until_reset() {
        let (root, cwd, data, plugins) = setup("v2-crash");
        hook_fake("crash-at-start", &root, &root);
        let runtime = PluginRuntime::detached(&data);
        runtime.sync(&plugins, Some(&cwd));
        for _ in 0..4 {
            assert!(
                runtime
                    .run_command("fake-one", "store", &json!(null))
                    .is_err()
            );
        }
        let status = runtime.status();
        assert_eq!(status[0].state, RunState::Failed, "{status:?}");
        assert!(
            status[0]
                .last_error
                .as_deref()
                .is_some_and(|e| e.contains("reload"))
        );
        hook_fake("echo", &root, &root);
        runtime.reset("fake-one");
        assert!(runtime.run_command("fake-one", "store", &json!(1)).is_ok());
        runtime.stop_all();
    }
}
