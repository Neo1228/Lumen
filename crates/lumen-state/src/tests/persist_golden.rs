//! Byte-for-byte pin of the on-disk `sessions.json` and of what a reload restores.
//!
//! The golden file was recorded from the pre-dedup implementation; any change to the
//! persisted schema (field set, order, number formatting) must fail here first.

use std::fs;

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::tabs::{TabKind, TabModel};
use lumen_integrations::keepawake::KeepAwakeMode;

use super::support::*;
use crate::types::{FocusArea, InboxEntry, ViewerState, WorkspaceMeta};
use crate::*;

const GOLDEN: &str = include_str!("golden/store_v4.json");

fn msg(role: RoleKind, text: &str) -> Msg {
    let mut m = Msg::user(text);
    m.role = role;
    m
}

/// A state whose every persisted field holds a non-default, deterministic value.
fn populated() -> (State, TestDir) {
    let dir = fresh_dir("golden");
    let mut state = State::new_with_data_dir(dir.join("data"));
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    state.ws.cwd = workspace;
    state.chats.sessions = vec![
        Session {
            extra: Default::default(),
            id: "s1-100-aaaaaa".into(),
            parent_id: None,
            title: "First".into(),
            badge: "A".into(),
            badge_color: 2,
            messages: vec![msg(RoleKind::User, "hello"), {
                let mut reply = msg(RoleKind::Assistant, "hi · ünïcode \"quoted\"\nline2");
                reply.cached_tokens = 7;
                reply
            }],
            updated: 100,
            unread: false,
        },
        Session {
            extra: Default::default(),
            id: "s2-200-bbbbbb".into(),
            parent_id: Some("s1-100-aaaaaa".into()),
            title: "Second".into(),
            badge: "B".into(),
            badge_color: 5,
            messages: vec![msg(RoleKind::System, "note")],
            updated: 200,
            unread: true,
        },
    ];
    state.chats.active = 1;
    state.models.provider = "opengateway".into();
    state.models.model = "deepseek/deepseek-v4.1-flash-eco".into();
    state.chats.total_tokens = 12_345;
    state.chats.total_cost = 0.625;
    state.chats.set_serial(7);
    state.attention.keepawake_mode = KeepAwakeMode::Always;
    state.attention.notifications = false;
    state.app.theme_dark = false;
    state.host.sample_data = true;
    state.layout.sidebar_open = false;
    state.layout.sidebar_width = 301.5;
    state.layout.inspector_open = false;
    state.layout.inspector_width = 333.25;
    state.layout.inspector_wide = true;
    state.models.permission = Permission::Refuse;
    // The desktop app has started in this folder before.
    state.host.new_install = false;
    state.set_focus(FocusArea::Viewer);
    state.code.vim_mode = true;
    state.code.format_on_save = true;
    state.code.diag.completed = true;
    state.preview.viewer_scroll = 42.5;
    state.preview.viewer = Some(ViewerState {
        rev: 0,
        path: "src/main.rs".into(),
        is_binary: false,
        size: 3,
        lines: Arc::new(vec!["fn"].into()),
        image_png: None,
        encoding: None,
        eol: None,
        truncated: false,
        search: String::new(),
        search_matches: vec![],
        search_index: 0,
        selected_line: None,
    });
    state.ws.recent_files = vec!["a.rs".into(), "b.rs".into()];
    state.ws.recent_workspaces = vec!["/w1".into()];
    state.attention.load_muted(vec!["/muted".into()]);
    state.ws.workspace_meta.insert(
        "/w1".into(),
        WorkspaceMeta {
            extra: Default::default(),
            comment: "c".into(),
            status: "s".into(),
        },
    );
    state.attention.inbox = vec![InboxEntry {
        extra: Default::default(),
        id: 3,
        session_id: "s1-100-aaaaaa".into(),
        title: "t".into(),
        body: "b".into(),
        kind: "turn".into(),
        ts: 99,
        read: true,
    }];
    state.replace_tabs(TabModel::new("s1-100-aaaaaa".into()));
    state
        .layout
        .bench
        .show_in_primary(TabKind::Session(("s2-200-bbbbbb").to_string()));
    state.layout.bench.show_in_primary(TabKind::Settings);
    state.composer.draft = "unsent".into();
    state.composer.cursor = 3;
    state.layout.bench.split(
        TabKind::Terminal,
        PRIMARY_GROUP,
        lumen_core::dock::DockEdge::Right,
    );
    state.layout.bench.set_root_ratio(0.375);
    let _ = PRIMARY_GROUP;
    (state, dir)
}

fn normalised(text: &str, dir: &Path) -> String {
    // The golden spells the workspace with `/`, whatever the host's separator.
    text.replace(&json_path(&dir.join("workspace")), "<DIR>/workspace")
        .replace(&json_path(dir), "<DIR>")
}

#[test]
fn store_json_matches_the_golden_file_byte_for_byte() {
    let (mut state, dir) = populated();
    state.save();
    let written = fs::read_to_string(dir.join("data").join("sessions.json")).unwrap_or_default();
    let written = normalised(&written, &dir);
    if lumen_common::proc::login_env::var_os("LUMEN_RECORD_GOLDEN").is_some() {
        let target = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/tests/golden/store_v4.json"
        );
        let _ = fs::write(target, &written);
    }
    assert_eq!(written, GOLDEN);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn golden_store_reloads_every_persisted_field() {
    let (mut state, dir) = populated();
    state.save();
    let reloaded = reload(&dir);
    assert_eq!(reloaded.chats.sessions.len(), 2);
    assert_eq!(reloaded.chats.sessions[0].messages[1].cached_tokens, 7);
    assert_eq!(reloaded.chats.active, 1);
    assert_eq!(reloaded.models.model, state.models.model);
    assert_eq!(reloaded.chats.total_tokens, 12_345);
    assert_eq!(reloaded.chats.serial(), 7);
    assert_eq!(reloaded.attention.keepawake_mode, KeepAwakeMode::Always);
    assert!(
        !reloaded.attention.notifications && !reloaded.app.theme_dark && reloaded.host.sample_data
    );
    assert!(
        !reloaded.layout.sidebar_open
            && !reloaded.layout.inspector_open
            && reloaded.layout.inspector_wide
    );
    assert_eq!(reloaded.layout.sidebar_width, 301.5);
    assert_eq!(reloaded.layout.inspector_width, 333.25);
    assert_eq!(reloaded.models.permission, Permission::Refuse);
    assert_eq!(reloaded.focus(), FocusArea::Viewer);
    assert!(reloaded.code.vim_mode && reloaded.code.format_on_save && reloaded.code.diag.completed);
    assert_eq!(reloaded.ws.recent_files, state.ws.recent_files);
    assert_eq!(reloaded.ws.recent_workspaces, state.ws.recent_workspaces);
    assert_eq!(
        reloaded.attention.muted_workspaces(),
        state.attention.muted_workspaces()
    );
    assert_eq!(reloaded.ws.workspace_meta, state.ws.workspace_meta);
    assert_eq!(reloaded.attention.inbox, state.attention.inbox);
    // The legacy Settings tab of the fixture is a route now, so it does not come back.
    let kept: Vec<TabKind> = state
        .tabs()
        .tabs
        .iter()
        .filter(|tab| **tab != TabKind::Settings)
        .cloned()
        .collect();
    assert_eq!(reloaded.tabs().tabs, kept);
    assert!(reloaded.dock().is_split());
    assert_eq!(reloaded.dock().root_ratio(), 0.375);
    // The draft lives in its sidecar, not in the store.
    assert_eq!(reloaded.composer.draft, "unsent");
    assert_eq!(reloaded.composer.cursor, 3);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn legacy_messages_without_cached_tokens_load_as_zero() {
    let legacy = r#"{"role":"Assistant","text":"hi","thought":"","thought_secs":null,"tools":[],"error":false,"tokens":12,"cost_usd":0.5}"#;
    let msg: Msg = serde_json::from_str(legacy).expect("legacy message deserializes");
    assert_eq!(msg.tokens, 12);
    assert_eq!(msg.cached_tokens, 0);
}

const GOLDEN_TIMESTAMP: &str = include_str!("golden/store_v4_timestamp.json");

/// The `populated` store with the first reply stamped.
fn populated_with_timestamp() -> (State, TestDir) {
    let (mut state, dir) = populated();
    state.chats.sessions[0].messages[1].timestamp = 1_797_781_320;
    (state, dir)
}

#[test]
fn stamped_message_matches_the_timestamp_golden_byte_for_byte() {
    let (mut state, dir) = populated_with_timestamp();
    state.save();
    let written = fs::read_to_string(dir.join("data").join("sessions.json")).unwrap_or_default();
    let written = normalised(&written, &dir);
    if lumen_common::proc::login_env::var_os("LUMEN_RECORD_GOLDEN").is_some() {
        let target = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/tests/golden/store_v4_timestamp.json"
        );
        let _ = fs::write(target, &written);
    }
    assert_eq!(written, GOLDEN_TIMESTAMP);
    // The only difference to the unstamped golden is the one added field.
    assert_eq!(
        GOLDEN_TIMESTAMP.replace(r#","timestamp":1797781320"#, ""),
        GOLDEN,
        "an unstamped message keeps its exact bytes"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn message_timestamp_survives_reload_and_old_files_load_without_one() {
    let (mut state, dir) = populated_with_timestamp();
    state.save();
    let reloaded = reload(&dir);
    assert_eq!(
        reloaded.chats.sessions[0].messages[1].timestamp,
        1_797_781_320
    );
    assert_eq!(reloaded.chats.sessions[0].messages[0].timestamp, 0);
    let _ = fs::remove_dir_all(&dir);

    let old: Msg = serde_json::from_str(r#"{"role":"User","text":"hi"}"#).expect("old message");
    assert_eq!(old.timestamp, 0);
    let json = serde_json::to_string(&old).expect("serializes");
    assert!(
        !json.contains("timestamp"),
        "unknown time is not written: {json}"
    );
    let stamped = serde_json::to_string(&old.at(42)).expect("serializes");
    assert!(stamped.ends_with(r#""timestamp":42}"#), "{stamped}");
}
