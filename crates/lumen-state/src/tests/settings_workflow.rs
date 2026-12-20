//! Tasks, Browser, Artifacts and Quick commands settings: values persist and reach their users.


use super::support::*;
use crate::*;

#[test]
fn search_engine_builds_encoded_urls_and_rejects_schemes() {
    let google = SearchEngine::Google;
    assert_eq!(
        google.search_url("rust lifetimes & traits").as_deref(),
        Some("https://www.google.com/search?q=rust+lifetimes+%26+traits")
    );
    assert!(google.search_url("ftp://host/file").is_none());
    assert!(google.search_url("  ").is_none());
    assert!(google.search_url("a\u{7}b").is_none());
    assert!(
        SearchEngine::DuckDuckGo
            .search_url("한")
            .is_some_and(|url| url.ends_with("%ED%95%9C"))
    );
}

#[test]
fn browser_home_is_validated_and_saved() {
    let (mut state, dir) = fresh_state("wf-home");
    state.settings_set_text(SettingsField::BrowserHome, "docs.rs");
    state.settings_save_browser_home();
    assert_eq!(state.browser_home(), "https://docs.rs");
    state.settings_set_text(SettingsField::BrowserHome, "ftp://nope.test");
    state.settings_save_browser_home();
    assert_eq!(state.browser_home(), "https://docs.rs");
    assert_eq!(reload(&dir).browser_home(), "https://docs.rs");
    state.settings_set_text(SettingsField::BrowserHome, "");
    state.settings_save_browser_home();
    assert_eq!(state.browser_home(), "");
}

#[test]
fn artifact_limits_persist_and_are_clamped() {
    let (mut state, dir) = fresh_state("wf-artifacts");
    state.settings_set_artifact_preview(16);
    state.settings_set_artifact_limit(100);
    let reloaded = reload(&dir);
    let prefs = reloaded.settings_ui().workflow();
    assert_eq!(prefs.artifact_preview_bytes(), 16 * 1024);
    assert_eq!(prefs.artifact_limit(), 100);
    let wild = WorkflowPrefs {
        artifact_preview_kib: 0,
        artifact_limit: u32::MAX,
        ..WorkflowPrefs::default()
    };
    assert_eq!(wild.artifact_preview_bytes(), 4 * 1024);
    assert_eq!(wild.artifact_limit(), 5000);
}

#[test]
fn damaged_workflow_file_falls_back_to_defaults() {
    let (state, dir) = fresh_state("wf-damaged");
    drop(state);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data").join("workflow.json"), "{ nope").unwrap();
    let reloaded = reload(&dir);
    assert_eq!(*reloaded.settings_ui().workflow(), WorkflowPrefs::default());
}

#[test]
fn remote_hosts_validate_save_and_build_the_ssh_command() {
    use crate::SettingsField;
    let (mut state, _dir) = fresh_state("remote-hosts");
    state.settings_set_text(SettingsField::RemoteHost, "bad host;rm");
    state.settings_remote_add();
    assert!(state.remote_hosts().is_empty());
    state.settings_set_text(SettingsField::RemoteHost, "build.internal");
    state.settings_set_text(SettingsField::RemoteLabel, "Build box");
    state.settings_set_text(SettingsField::RemotePort, "70000");
    state.settings_remote_add();
    assert!(state.remote_hosts().is_empty());
    state.settings_set_text(SettingsField::RemotePort, "2200");
    state.settings_remote_add();
    assert_eq!(state.remote_hosts().len(), 1);
    assert_eq!(
        state.remote_hosts()[0].ssh_command(),
        "ssh -p 2200 lumen@build.internal"
    );
    state.settings_set_text(SettingsField::RemoteHost, "build.internal");
    state.settings_set_text(SettingsField::RemotePort, "2200");
    state.settings_remote_add();
    assert_eq!(state.remote_hosts().len(), 1, "duplicates are refused");
    state.settings_remote_remove(0);
    assert!(state.remote_hosts().is_empty());
}

#[test]
fn default_base_branch_is_validated_and_saved() {
    use crate::SettingsField;
    let (mut state, _dir) = fresh_state("base-branch");
    state.settings_set_text(SettingsField::GitDefaultBase, "origin/main");
    state.settings_save_default_base();
    assert_eq!(state.settings_ui().workflow().default_base, "origin/main");
    state.settings_set_text(SettingsField::GitDefaultBase, "bad..name");
    state.settings_save_default_base();
    assert_eq!(state.settings_ui().workflow().default_base, "origin/main");
}
