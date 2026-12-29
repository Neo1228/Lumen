//! What plugins contribute that reaches the rest of the app: agents, skills, terminal profiles,
//! context-menu rows, and the app-facing host effects.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use super::support::*;
use crate::*;
use serde_json::json;

fn install(state: &mut State, id: &str, contributes: serde_json::Value) -> PathBuf {
    let dir = state.host.data_dir.join("plugins").join(id);
    assert!(fs::create_dir_all(&dir).is_ok());
    let manifest = json!({
        "manifestVersion": 2, "id": id, "name": "Contrib", "version": "1.0.0",
        "execution": "declarative", "engines": {"lumen": ">=0.1.0"},
        "contributes": contributes,
    });
    assert!(fs::write(dir.join("lumen-plugin.json"), manifest.to_string()).is_ok());
    state.refresh_plugins();
    state.handle_command(&format!("/plugins trust {id}"));
    state.confirm_accept();
    settle(state);
    state.plugin_host_tick();
    dir
}

/// The host re-reads plugin state at most twice a second; wait that out, then tick.
fn resync(state: &mut State) {
    std::thread::sleep(Duration::from_millis(600));
    state.plugin_host_tick();
}

#[test]
fn plugin_agents_join_the_catalog_and_leave_with_the_plugin() {
    let (mut state, dir) = fresh_state("plugin-agents");
    install(
        &mut state,
        "acmeagent",
        json!({"agents": [{"id": "bot", "name": "Acme Bot", "command": "/bin/sh", "args": ["-c", "true"]}]}),
    );
    let row = state
        .agent_clis()
        .iter()
        .find(|row| row.id == "plugin/acmeagent/bot")
        .cloned();
    let Some(row) = row else {
        panic!("no catalog row: {:?}", state.agent_clis().len())
    };
    assert_eq!(row.name, "Acme Bot");
    assert!(lumen_agents::spec("plugin/acmeagent/bot").is_some());
    // Withdrawing consent removes the row again.
    state.toggle_plugin_trusted("acmeagent");
    settle(&mut state);
    resync(&mut state);
    assert!(
        !state
            .agent_clis()
            .iter()
            .any(|row| row.id.starts_with("plugin/acmeagent/"))
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_gallery_lists_catalog_plugins_marks_installed_ones_and_reports_bad_catalogs() {
    use lumen_workspace::plugins::v2::catalog::{public_key_hex, sign_index};
    let (mut state, dir) = fresh_state("plugin-gallery");
    install(&mut state, "hello", json!({}));
    let index = json!({"catalogVersion": 1, "id": "t", "name": "Local set", "plugins": [
        {"id": "hello", "name": "Hello", "version": "1.0.0", "description": "Says hi", "author": "Acme",
         "capabilities": ["net:fetch"], "source": {"kind": "archive", "url": "https://dl.test/h.zip", "sha256": "a".repeat(64)}},
        {"id": "newer", "name": "Newer", "version": "2.0.0", "description": "Counts builds", "author": "Beta",
         "source": {"kind": "git", "url": "https://git.acme.dev/n", "commit": "0123456789abcdef"}}
    ]});
    let seed = [3u8; 32];
    let file = dir.join("catalog.json");
    assert!(
        fs::write(
            &file,
            sign_index(&index, seed).unwrap_or_default().to_string()
        )
        .is_ok()
    );
    let path = file.display().to_string();
    state.handle_command(&format!(
        "/plugins catalog add Local {path} {}",
        public_key_hex(seed)
    ));
    // A second catalog pinned to the wrong key reports why it was refused.
    state.handle_command(&format!(
        "/plugins catalog add Forged {path} {}",
        public_key_hex([4u8; 32])
    ));
    for _ in 0..100 {
        state.plugin_host_tick();
        if !state.plugin_gallery("").loading {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let gallery = state.plugin_gallery("");
    assert_eq!(gallery.sources.len(), 2);
    let forged = gallery.sources.iter().find(|s| s.name == "Forged");
    assert!(
        forged.is_some_and(|s| s.error.as_deref().is_some_and(|e| e.contains("signature"))),
        "{:?}",
        gallery.sources
    );
    let local = gallery.sources.iter().find(|s| s.name == "Local");
    assert!(local.is_some_and(|s| s.trust.as_deref().is_some_and(|t| t.starts_with("signed"))));
    assert_eq!(gallery.rows.len(), 2);
    let hello = gallery.rows.iter().find(|r| r.id == "hello");
    assert_eq!(hello.map(|r| r.action), Some(GalleryAction::Installed));
    let newer = gallery.rows.iter().find(|r| r.id == "newer");
    assert_eq!(newer.map(|r| r.action), Some(GalleryAction::Install));
    assert!(newer.is_some_and(|r| r.signed && r.origin.starts_with("git ")));
    assert_eq!(state.plugin_gallery("counts").rows.len(), 1);
    assert!(state.plugin_gallery("zzz").rows.is_empty());
    state.handle_command("/plugins catalog remove Forged");
    state.handle_command("/plugins catalog remove Local");
    assert!(state.plugin_gallery("").sources.is_empty());
    let _ = fs::remove_dir_all(&dir);
}
