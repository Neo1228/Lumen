//! A changed agent executable is held until allowed, and agents are added from the registry.

use std::io::Write;
use std::net::TcpListener;

use super::support::*;
use crate::*;

#[cfg(unix)]
#[test]
fn a_changed_agent_is_not_launched_until_the_user_allows_it() {
    let (mut state, dir) = fresh_state("agent-changed");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    let script = bin.join("fake-claude");
    let out = dir.join("runs.log");
    lumen_common::testutil::write_script(&script, "#!/bin/sh\necho first >> \"$OUT_FILE\"\n");
    state.set_agent_cli_status_for_test(
        "claude",
        AgentCliStatus::Installed {
            path: script.to_string_lossy().into_owned(),
            version: Some("2.1.0".to_owned()),
        },
    );
    assert!(state.set_agent_env("claude", &format!("OUT_FILE={}", out.display())));
    assert!(state.launch_agent_cli("claude"), "first sight is recorded");
    wait_for(&mut state, |s| s.terminal_exit_info().is_some());

    lumen_common::testutil::write_script(&script, "#!/bin/sh\necho second >> \"$OUT_FILE\"\n");
    assert!(!state.launch_agent_cli("claude"));
    let held = state.agent_change().expect("held");
    assert_eq!(held.agent_id, "claude");
    assert_ne!(held.change.old.sha256, held.change.new.sha256);
    state.dismiss_agent_change();
    assert!(!state.launch_agent_cli("claude"), "still not allowed");

    state.allow_agent_change();
    assert!(state.agent_change().is_none());
    wait_for(&mut state, |_| {
        std::fs::read_to_string(&out).is_ok_and(|text| text == "first\nsecond\n")
    });
}

#[test]
fn an_agent_added_from_the_registry_is_saved_and_can_be_removed() {
    const DOCUMENT: &str = r#"{"version":"1.0.0","agents":[{"id":"packaged","name":"Packaged",
        "version":"1.2.0","license":"MIT","distribution":{"npx":{"package":"packaged@1.2.0"}}}]}"#;
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = lumen_common::testutil::read_http_request(&mut stream);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{DOCUMENT}",
                DOCUMENT.len()
            );
        }
    });
    let (mut state, dir) = fresh_state("agent-registry");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    for name in ["npx", "npx.exe"] {
        std::fs::write(bin.join(name), "").expect("fake npx");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(bin.join("npx"), std::fs::Permissions::from_mode(0o755))
            .expect("mode");
    }
    state.fleet.agent_launch.registry.url = format!("http://127.0.0.1:{port}/registry.json");
    state.fleet.agent_launch.registry.path_var = Some(bin.to_string_lossy().into_owned());
    state.browse_agent_registry();
    wait_for(&mut state, |s| !s.agent_registry_loading());
    assert_eq!(state.agent_registry_error(), None);
    let row = &state.agent_registry_rows()[0];
    assert_eq!(row.status, RegistryStatus::Available);
    assert_eq!(row.command, "npx -y packaged@1.2.0");
    assert!(state.add_registry_agent("packaged"));
    assert_eq!(state.agent_registry_rows()[0].status, RegistryStatus::Added);
    let saved = std::fs::read_to_string(dir.join("data/acp_agents.json")).expect("saved");
    assert!(saved.contains("packaged@1.2.0"), "{saved}");
    assert!(state.remove_registry_agent("packaged"));
    assert_eq!(
        state.agent_registry_rows()[0].status,
        RegistryStatus::Available
    );
}
