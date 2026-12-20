//! Install and update of agent CLIs: the confirmation, the terminal run, re-detection and the
//! daily release check, all against fake CLIs and a local registry.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lumen_agents::maintain::{CommandKind, CommandPlan};
use lumen_agents::release::Endpoints;

use super::support::*;
use crate::*;

/// A local npm-style registry answering every package with `version`; counts requests.
fn registry(version: &'static str) -> (Endpoints, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            counter.fetch_add(1, Ordering::SeqCst);
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok() && !line.trim().is_empty() {
                line.clear();
            }
            let body = format!("{{\"version\":\"{version}\",\"tag_name\":\"{version}\"}}");
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = reader.get_mut().write_all(reply.as_bytes());
        }
    });
    let base = format!("http://127.0.0.1:{port}");
    (
        Endpoints {
            npm: base.clone(),
            github_api: base,
        },
        hits,
    )
}

/// The startup detection of the real PATH must finish before a test sets statuses.
fn settle_detection(state: &mut State) {
    wait_for(state, |s| !s.agent_launch.detecting);
}

#[cfg(unix)]
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    fs::write(&path, body).expect("write script");
    let mut perms = fs::metadata(&path).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).expect("chmod");
    path
}

#[cfg(unix)]
#[test]
fn install_asks_first_runs_in_a_terminal_tab_and_detects_the_new_agent() {
    use lumen_agents::Platform;
    let (mut state, dir) = fresh_state("agent-install");
    settle_detection(&mut state);
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    state.set_detect_path_for_test(&bin.to_string_lossy());
    state.set_agent_cli_status_for_test("gemini", AgentCliStatus::Missing);
    assert!(state.agent_installable("gemini"));
    assert!(state.request_agent_install("gemini"));
    let prompt = state.agent_command_prompt().cloned().expect("prompt");
    assert_eq!(prompt.agent, "gemini");
    assert_eq!(prompt.kind, CommandKind::Install);
    assert_eq!(prompt.command, "npm install -g @google/gemini-cli");
    assert!(!prompt.via_shell);
    assert!(state.modal_open());
    // The fake installer: what actually runs. It drops a working `gemini` next to the others.
    let marker = dir.join("ran");
    let installer = script(
        &bin,
        "fake-installer",
        &format!(
            "#!/bin/sh\ntouch '{}'\nprintf '#!/bin/sh\\necho 0.31.0\\n' > '{}'\nchmod +x '{}'\n",
            marker.display(),
            bin.join("gemini").display(),
            bin.join("gemini").display()
        ),
    );
    state.set_maintain_plan_for_test(CommandPlan {
        kind: CommandKind::Install,
        display: prompt.command.clone(),
        program: installer.to_string_lossy().into_owned(),
        args: Vec::new(),
        via_shell: false,
    });
    // Cancel: nothing ran.
    assert!(state.modal_key(&lumen_input::KeyInput::Escape));
    assert!(state.agent_command_prompt().is_none());
    assert!(!marker.exists());
    // Confirm with Enter: it runs in the terminal tab and detection finds the result.
    assert!(state.request_agent_install("gemini"));
    assert!(!marker.exists(), "nothing runs before the confirmation");
    assert!(state.modal_key(&lumen_input::KeyInput::Enter));
    wait_for(&mut state, |s| {
        s.agent_cli("gemini")
            .is_some_and(|row| row.status.installed())
    });
    assert!(marker.exists());
    assert_eq!(
        state
            .agent_cli("gemini")
            .and_then(|row| row.status.version()),
        Some("0.31.0")
    );
    wait_for(&mut state, |s| s.status.text().contains("installed"));
    let _ = Platform::current();
}

#[cfg(unix)]
#[test]
fn a_failed_install_is_reported_with_its_exit() {
    let (mut state, dir) = fresh_state("agent-install-fail");
    settle_detection(&mut state);
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    state.set_detect_path_for_test(&bin.to_string_lossy());
    state.set_agent_cli_status_for_test("gemini", AgentCliStatus::Missing);
    let failing = script(&bin, "bad-installer", "#!/bin/sh\nexit 7\n");
    state.set_maintain_plan_for_test(CommandPlan {
        kind: CommandKind::Install,
        display: "npm install -g @google/gemini-cli".to_owned(),
        program: failing.to_string_lossy().into_owned(),
        args: Vec::new(),
        via_shell: false,
    });
    assert!(state.request_agent_install("gemini"));
    state.agent_command_confirm();
    wait_for(&mut state, |s| s.status.text().contains("did not finish"));
    assert!(state.status.text().contains("exited with code 7"));
    assert!(
        !state
            .agent_cli("gemini")
            .is_some_and(|row| row.status.installed())
    );
}

#[test]
fn piped_installers_show_the_exact_text_and_say_they_use_the_shell() {
    let (mut state, _dir) = fresh_state("agent-install-shell");
    state.set_maintain_shell_for_test("/bin/zsh");
    state.set_agent_cli_status_for_test("claude", AgentCliStatus::Missing);
    assert!(state.request_agent_install("claude"));
    let prompt = state.agent_command_prompt().cloned().expect("prompt");
    if cfg!(windows) {
        assert!(prompt.command.contains("install.ps1"));
    } else {
        assert_eq!(
            prompt.command,
            "curl -fsSL https://claude.ai/install.sh | bash"
        );
    }
    assert!(prompt.via_shell);
    // An unknown agent offers nothing.
    state.agent_command_cancel();
    assert!(!state.request_agent_install("no-such-agent"));
}

#[test]
fn the_release_check_marks_a_newer_version_and_notifies_once() {
    let (mut state, _dir) = fresh_state("agent-update-check");
    settle_detection(&mut state);
    let (endpoints, hits) = registry("9.9.9");
    state.set_maintain_endpoints_for_test(endpoints);
    state.set_agent_cli_status_for_test(
        "claude",
        AgentCliStatus::Installed {
            path: "/bin/claude".into(),
            version: Some("2.0.0".into()),
        },
    );
    assert_eq!(state.agent_update_available("claude"), None);
    state.check_agent_updates_now();
    wait_for(&mut state, |s| !s.agent_update_check_running());
    assert_eq!(state.agent_update_available("claude"), Some("9.9.9"));
    let toasts = |s: &State| {
        s.toasts()
            .iter()
            .filter(|t| t.title.contains("Claude"))
            .count()
    };
    assert_eq!(toasts(&state), 1);
    assert!(state.agent_updatable("claude"));
    assert!(state.agent_update_last_check() > 0);
    // The same version does not notify again.
    state.check_agent_updates_now();
    wait_for(&mut state, |s| !s.agent_update_check_running());
    assert_eq!(toasts(&state), 1);
    assert!(hits.load(Ordering::SeqCst) >= 2);
}

#[test]
fn the_daily_schedule_runs_once_when_due_and_respects_the_switch() {
    let (mut state, dir) = fresh_state("agent-update-daily");
    settle_detection(&mut state);
    let (endpoints, hits) = registry("9.9.9");
    state.set_maintain_endpoints_for_test(endpoints);
    state.set_agent_cli_status_for_test(
        "codex",
        AgentCliStatus::Installed {
            path: "/bin/codex".into(),
            version: Some("0.100.0".into()),
        },
    );
    // Not armed (tests, headless runs): the clock alone never starts a request.
    for _ in 0..10 {
        state.tick();
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    // Armed but switched off.
    state.set_check_agent_updates(false);
    state.agent_updates_arm();
    for _ in 0..10 {
        state.tick();
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    // On and due: exactly one pass, then quiet until tomorrow.
    state.set_check_agent_updates(true);
    wait_for(&mut state, |s| s.agent_update_available("codex").is_some());
    let first = hits.load(Ordering::SeqCst);
    assert!(first >= 1);
    for _ in 0..20 {
        state.tick();
    }
    assert_eq!(hits.load(Ordering::SeqCst), first, "not due again");
    // The result and the notification record survive a restart: no second toast.
    drop(state);
    let mut reopened = State::new_with_data_dir(dir.join("data"));
    assert_eq!(reopened.agent_update_last_check() > 0, true);
    reopened.set_agent_cli_status_for_test(
        "codex",
        AgentCliStatus::Installed {
            path: "/bin/codex".into(),
            version: Some("0.100.0".into()),
        },
    );
    assert_eq!(reopened.agent_update_available("codex"), Some("9.9.9"));
}

mod surface {
    use std::sync::{Arc, Mutex};

    use lumen_provider::{ChatEvent, ChatRequest};

    use super::*;
    use crate::{AgentSurface, chat_provider_for};

    #[test]
    fn providers_follow_the_catalog_ids() {
        assert_eq!(chat_provider_for("claude").as_deref(), Some("claude-cli"));
        assert_eq!(chat_provider_for("codex").as_deref(), Some("codex-cli"));
        assert_eq!(chat_provider_for("qwen-code").as_deref(), Some("acp-qwen"));
        assert_eq!(chat_provider_for("gemini").as_deref(), Some("acp-gemini"));
        assert_eq!(
            chat_provider_for("cursor-agent").as_deref(),
            Some("acp-cursor")
        );
    }

    #[test]
    fn the_default_surface_and_per_agent_choices_persist_and_apply() {
        let (mut state, dir) = fresh_state("agent-surface-prefs");
        assert_eq!(state.agent_surface("gemini"), AgentSurface::Terminal);
        state.set_agent_default_surface(AgentSurface::Chat);
        assert_eq!(state.agent_surface("gemini"), AgentSurface::Chat);
        state.set_agent_surface_override("gemini", Some(AgentSurface::Terminal));
        state.set_agent_surface_override("cursor-agent", Some(AgentSurface::Terminal));
        assert_eq!(state.agent_surface("gemini"), AgentSurface::Terminal);
        assert_eq!(state.agent_surface("claude"), AgentSurface::Chat);
        drop(state);
        let reopened = State::new_with_data_dir(dir.join("data"));
        assert_eq!(reopened.agent_surface("gemini"), AgentSurface::Terminal);
        assert_eq!(reopened.agent_surface("cursor"), AgentSurface::Terminal);
        assert_eq!(reopened.agent_surface("claude"), AgentSurface::Chat);
        let mut reopened = reopened;
        reopened.set_agent_surface_override("gemini", None);
        assert_eq!(reopened.agent_surface("gemini"), AgentSurface::Chat);
    }

    #[test]
    fn chat_surface_opens_a_session_on_the_agents_backend_and_sends_the_prompt() {
        let (mut state, _dir) = fresh_state("agent-surface-chat");
        let seen: Arc<Mutex<Vec<ChatRequest>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        assert!(
            state.add_fake_model("acp-gemini", "default", move |request, emit| {
                if let Ok(mut list) = sink.lock() {
                    list.push(request.clone());
                }
                emit(ChatEvent::Delta("hello back".into()));
                emit(ChatEvent::Done {
                    text: "hello back".into(),
                });
            })
        );
        assert!(state.agent_chat_available("gemini"));
        assert!(!state.agent_chat_available("aider"));
        let sessions_before = state.sessions.len();
        state.set_agent_default_surface(AgentSurface::Chat);
        assert!(state.open_agent("gemini", None, Some("say hi")));
        assert_eq!(state.provider, "acp-gemini");
        assert_eq!(state.sessions.len(), sessions_before + 1);
        wait_for(&mut state, |_| !seen.lock().expect("lock").is_empty());
        let requests = seen.lock().expect("lock");
        assert_eq!(requests[0].provider, "acp-gemini");
        assert!(requests[0].messages.iter().any(|m| m.content == "say hi"));
    }

    #[test]
    fn an_agent_without_a_chat_backend_falls_back_to_the_terminal() {
        let (mut state, _dir) = fresh_state("agent-surface-fallback");
        state.set_agent_default_surface(AgentSurface::Chat);
        let provider = state.provider.clone();
        // Not installed either: the terminal launch reports that, and nothing switched to chat.
        state.set_agent_cli_status_for_test("aider", AgentCliStatus::Missing);
        assert!(!state.open_agent("aider", None, None));
        assert_eq!(state.provider, provider);
        assert!(!state.open_agent_in_chat("aider", None, None));
    }

    #[cfg(unix)]
    #[test]
    fn terminal_surface_still_launches_the_cli() {
        let (mut state, dir) = fresh_state("agent-surface-terminal");
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).expect("bin");
        let out = dir.join("ran.txt");
        let cli = script(
            &bin,
            "fake-aider",
            &format!("#!/bin/sh\nprintf ran > '{}'\nsleep 5\n", out.display()),
        );
        state.set_agent_cli_status_for_test(
            "aider",
            AgentCliStatus::Installed {
                path: cli.to_string_lossy().into_owned(),
                version: Some("1.0.0".into()),
            },
        );
        assert_eq!(state.agent_surface("aider"), AgentSurface::Terminal);
        assert!(state.open_agent("aider", None, None));
        wait_for(&mut state, |_| out.exists());
    }
}
