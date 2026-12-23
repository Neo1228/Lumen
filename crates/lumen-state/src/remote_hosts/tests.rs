//! SSH remote host sessions driven by a hermetic fake `ssh` executable in a temp dir: no
//! network, no sshd, no host keys of the real machine.

use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

#[cfg(unix)]
use lumen_core::testutil::TestDir;

use super::*;
#[cfg(unix)]
use crate::settings::SettingsField;
use crate::settings::{valid_host, valid_identity_file, valid_jump_host};

#[cfg(unix)]
const FAKE_SSH: &str = r#"#!/bin/sh
dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
printf '%s\n' "$*" >> "$dir/calls.log"
if [ -f "$dir/fail_hostkey" ]; then
  echo "Host key verification failed." >&2
  exit 255
fi
if [ -f "$dir/hang" ]; then
  sleep 30
fi
has_stdio=0
has_tt=0
has_forward=0
for arg in "$@"; do
  case "$arg" in
    --stdio) has_stdio=1 ;;
    -tt) has_tt=1 ;;
    -L) has_forward=1 ;;
  esac
done
if [ "$has_stdio" = 1 ]; then
  while IFS= read -r line; do
    id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
    path=$(printf '%s' "$line" | sed -n 's/.*"path":"\([^"]*\)".*/\1/p')
    case "$line" in
      *'"op":"hello"'*)
        printf '{"id":%s,"ok":true,"version":"0.1.0-test","hostname":"build","workspace":"%s"}\n' "$id" "$dir/ws" ;;
      *'"op":"list_workspaces"'*)
        printf '{"id":%s,"ok":true,"root":"%s","workspaces":[{"name":"ws","path":"%s","active":true},{"name":"other","path":"%s","active":false}]}\n' "$id" "$dir" "$dir/ws" "$dir/other" ;;
      *'"op":"open_workspace"'*)
        printf '{"id":%s,"ok":true,"workspace":"%s"}\n' "$id" "$path" ;;
      *'"op":"list_dir"'*)
        case "$path" in
          src)
            printf '{"id":%s,"ok":true,"path":"src","entries":[{"name":"main.rs","path":"src/main.rs","kind":"file","size":12}],"truncated":false}\n' "$id" ;;
          other)
            printf '{"id":%s,"ok":true,"path":"other","entries":[{"name":"nested","path":"other/nested","kind":"dir","size":0}],"truncated":false}\n' "$id" ;;
          *)
            printf '{"id":%s,"ok":true,"path":"","entries":[{"name":"src","path":"src","kind":"dir","size":0},{"name":"README.md","path":"README.md","kind":"file","size":10}],"truncated":false}\n' "$id" ;;
        esac ;;
      *'"op":"prompt"'*)
        if [ -f "$dir/drop_once" ]; then
          rm -f "$dir/drop_once"
          exit 0
        fi
        printf '{"id":%s,"ok":true,"messages":[{"role":"system","text":"remote reply"}],"busy":false,"status":"Ready"}\n' "$id" ;;
      *)
        printf '{"id":%s,"ok":false,"error":"unknown op"}\n' "$id" ;;
    esac
  done
  exit 0
fi
if [ "$has_tt" = 1 ]; then
  echo "remote terminal"
  exit 0
fi
sleep 30
"#;

/// Apply the results of the remote actions that ran on worker threads.
#[cfg(unix)]
fn settle(state: &mut State) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        state.poll_tasks();
        if !state.has_running_tasks() || Instant::now() > deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
struct Fake {
    dir: TestDir,
    ssh: PathBuf,
}

#[cfg(unix)]
impl Fake {
    fn new(label: &str) -> Self {
        let dir = TestDir::with_prefix("lumen-remote-hosts", label);
        let ssh = dir.join("ssh");
        std::fs::write(&ssh, FAKE_SSH).expect("write fake ssh");
        let mut perms = std::fs::metadata(&ssh).expect("metadata").permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            perms.set_mode(0o755);
        }
        let _ = &mut perms;
        std::fs::set_permissions(&ssh, perms).expect("chmod");
        Self { dir, ssh }
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.dir.join("calls.log")).unwrap_or_default()
    }

    fn state(&self, workspace: &Path, data_dir: &Path) -> State {
        let mut state = State::headless_with_data_dir(data_dir.to_path_buf());
        state.set_headless_workspace(workspace.to_path_buf());
        state.settings_set_remote_ssh_bin(Some(self.ssh.clone()));
        state.settings_set_text(SettingsField::RemoteHost, "build.internal");
        state.settings_set_text(SettingsField::RemoteLabel, "Build box");
        state.settings_set_text(SettingsField::RemotePort, "2222");
        state.settings_remote_add();
        state
    }
}

fn host(name: &str, port: u16) -> RemoteHost {
    RemoteHost {
        label: name.to_owned(),
        host: name.to_owned(),
        port: Some(port),
        ..RemoteHost::default()
    }
}

#[test]
fn unset_fields_are_left_to_ssh_and_set_ones_are_passed() {
    let control = Path::new("/data/ssh");
    let bare = RemoteHost {
        label: "build".to_owned(),
        host: "build".to_owned(),
        ..RemoteHost::default()
    };
    let joined = stdio_args(&bare, control).join(" ");
    assert!(
        joined.ends_with("-T -- build lumen remote --stdio"),
        "{joined}"
    );
    assert!(!joined.contains(" -p "), "{joined}");
    assert_eq!(bare.ssh_command(), "ssh build");

    let full = RemoteHost {
        identity_file: "~/.ssh/work key".to_owned(),
        jump_host: "me@bastion:22".to_owned(),
        ..bare
    };
    for args in [
        stdio_args(&full, control),
        terminal_args(&full, control, None),
        forward_args(&full, control, 41000, 7341),
    ] {
        let joined = args.join(" ");
        assert!(
            joined.contains("-i ~/.ssh/work key -J me@bastion:22 -- build"),
            "{joined}"
        );
    }
    assert_eq!(
        full.ssh_command(),
        "ssh -i ~/'.ssh/work key' -J me@bastion:22 build"
    );
    assert!(!valid_jump_host("-oProxyCommand=x"));
    assert!(!valid_jump_host("a,b c"));
    assert!(!valid_identity_file("-oProxyCommand=x"));
}

#[cfg(unix)]
#[test]
fn editing_a_saved_host_replaces_it_and_closes_its_session() {
    let fake = Fake::new("edit");
    let ws = fake.dir.join("ws");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = fake.state(&ws, &data);
    state.settings_remote_connect(0);
    settle(&mut state);
    assert!(
        state
            .remote_session(0)
            .is_some_and(RemoteSession::connected)
    );

    state.settings_remote_edit(0);
    state.settings_set_text(SettingsField::RemotePort, "");
    state.settings_set_text(SettingsField::RemoteJump, "bastion");
    state.settings_remote_add();
    assert_eq!(state.remote_hosts().len(), 1);
    assert_eq!(
        state.remote_hosts()[0].ssh_command(),
        "ssh -J bastion build.internal"
    );
    assert!(state.remote_session(0).is_none());
    assert_eq!(state.remote_hosts_ui().editing(), None);
}

#[test]
fn a_saved_host_can_carry_its_own_login() {
    let control = Path::new("/data/ssh");
    // `user@host` picks the account; a bare host leaves it to ssh.
    assert!(valid_host("deploy@build.internal"));
    assert!(!valid_host("-oProxyCommand=x@host"));
    assert!(!valid_host("bad user@host"));
    assert!(!valid_host("@host"));
    assert!(!valid_host("a@b@c"));
    let stdio = stdio_args(&host("deploy@build.internal", 2222), control).join(" ");
    assert!(
        stdio.contains("-T -p 2222 -- deploy@build.internal lumen remote --stdio"),
        "{stdio}"
    );
    let terminal = terminal_args(&host("deploy@build.internal", 22), control, None).join(" ");
    assert!(
        terminal.contains("-tt -p 22 -- deploy@build.internal"),
        "{terminal}"
    );
    let forward = forward_args(&host("deploy@build.internal", 22), control, 41000, 7341).join(" ");
    assert!(
        forward.contains("-p 22 -- deploy@build.internal"),
        "{forward}"
    );
    assert!(!forward.contains("lumen@"), "{forward}");
    // Errors name the address and the account that was refused.
    let denied = classify_ssh_error("Permission denied (publickey)", "deploy@build.internal");
    assert!(
        denied.contains("build.internal") && denied.contains("`deploy`"),
        "{denied}"
    );
    let host_key = classify_ssh_error("Host key verification failed.", "deploy@build.internal");
    assert!(
        host_key.contains("ssh-keygen -F build.internal"),
        "{host_key}"
    );
    assert!(
        host_key.contains("`ssh deploy@build.internal`"),
        "{host_key}"
    );
    let saved = RemoteHost {
        label: "Build".to_owned(),
        host: "deploy@build.internal".to_owned(),
        port: Some(2200),
        ..RemoteHost::default()
    };
    assert_eq!(saved.ssh_command(), "ssh -p 2200 deploy@build.internal");
}

#[test]
fn ssh_arguments_share_a_control_master_and_never_disable_host_key_checks() {
    let control = Path::new("/data/ssh");
    let stdio = stdio_args(&host("build.internal", 2222), control);
    let joined = stdio.join(" ");
    // Windows OpenSSH cannot share connections, so nothing about it is asked there.
    let multiplex = !cfg!(windows);
    assert_eq!(joined.contains("ControlMaster=auto"), multiplex, "{joined}");
    assert_eq!(
        joined.contains("ControlPath=/data/ssh/cm-%C.sock"),
        multiplex,
        "{joined}"
    );
    assert_eq!(joined.contains("ControlPersist=600"), multiplex, "{joined}");
    assert!(
        joined.contains("-T -p 2222 -- build.internal lumen remote --stdio"),
        "{joined}"
    );
    assert!(!joined.contains("StrictHostKeyChecking"), "{joined}");
    assert!(!joined.contains("UserKnownHostsFile"), "{joined}");
    assert!(joined.contains("ServerAliveInterval=5"), "{joined}");
    assert!(
        !joined.contains("BatchMode=yes"),
        "host key / password prompts stay with ssh"
    );

    let terminal =
        terminal_args(&host("build.internal", 2222), control, Some("/srv/app")).join(" ");
    assert!(
        terminal.contains("-tt -p 2222 -- build.internal"),
        "{terminal}"
    );
    assert!(terminal.contains("cd '/srv/app' && exec"), "{terminal}");
    assert_eq!(
        terminal.contains("ControlMaster=auto"),
        multiplex,
        "{terminal}"
    );
    assert!(!terminal.contains("StrictHostKeyChecking"), "{terminal}");

    let forward = forward_args(
        &host("build.internal", 2222),
        control,
        41000,
        REMOTE_COMPANION_PORT,
    )
    .join(" ");
    assert!(forward.contains("-N"), "{forward}");
    assert!(forward.contains("ExitOnForwardFailure=yes"), "{forward}");
    assert!(
        forward.contains("-L 127.0.0.1:41000:127.0.0.1:7341"),
        "{forward}"
    );
    assert!(forward.contains("-p 2222 -- build.internal"), "{forward}");
    assert!(!forward.contains("StrictHostKeyChecking"), "{forward}");

    assert_eq!(shell_quote("it's here"), "'it'\\''s here'");
}

#[test]
fn host_key_and_remote_errors_map_to_actionable_messages() {
    let changed = classify_ssh_error(
        "WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!\r\n...",
        "build.internal",
    );
    assert!(
        changed.contains("host key for build.internal changed"),
        "{changed}"
    );
    assert!(
        changed.contains("ssh-keygen -R build.internal"),
        "{changed}"
    );
    let failed = classify_ssh_error("Host key verification failed.\n", "build.internal");
    assert!(failed.contains("Host key verification failed"), "{failed}");
    assert!(failed.contains("ssh-keygen -F build.internal"), "{failed}");
    assert!(
        failed.contains("does not disable host key checking"),
        "{failed}"
    );
    let denied = classify_ssh_error(
        "build.internal: Permission denied (publickey).",
        "build.internal",
    );
    assert!(denied.contains("authentication failed"), "{denied}");
    let missing = classify_ssh_error("sh: 1: lumen: not found", "build.internal");
    assert!(
        missing.contains("did not run `lumen remote --stdio`"),
        "{missing}"
    );
    let empty = classify_ssh_error("", "build.internal");
    assert!(empty.contains("closed before answering"), "{empty}");
    let timeout = classify_ssh_error(
        "ssh: connect to host build.internal port 22: Operation timed out",
        "build.internal",
    );
    assert!(timeout.contains("timed out"), "{timeout}");
    let dns = classify_ssh_error(
        "ssh: Could not resolve hostname nope: Name or service not known",
        "nope",
    );
    assert!(dns.contains("Could not resolve host name nope"), "{dns}");
}

#[cfg(unix)]
#[test]
fn connect_lists_workspaces_opens_tree_and_runs_prompts_over_fake_ssh() {
    let fake = Fake::new("flow");
    let workspace = fake.dir.join("local");
    let data_dir = fake.dir.join("data");
    let remote_ws = fake.dir.join("ws");
    for dir in [&workspace, &data_dir, &remote_ws] {
        std::fs::create_dir_all(dir).expect("dir");
    }
    let mut state = fake.state(&workspace, &data_dir);
    state.settings_remote_connect(0);
    settle(&mut state);
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.status, RemoteStatus::Connected, "{session:?}");
    assert_eq!(session.version, "0.1.0-test");
    assert_eq!(session.hostname, "build");
    assert_eq!(
        session.workspace.as_deref(),
        Some(remote_ws.to_string_lossy().as_ref())
    );
    assert_eq!(session.workspaces.len(), 2);
    assert!(
        session
            .workspaces
            .iter()
            .any(|item| item.name == "ws" && item.active)
    );
    assert!(
        session
            .workspaces
            .iter()
            .any(|item| item.name == "other" && !item.active)
    );
    assert!(!session.tree.is_empty(), "connect loads the file tree");
    assert_eq!(session.tree[0].name, "src");
    assert_eq!(session.tree[0].kind, "dir");
    assert_eq!(state.remote_connected().len(), 1);
    assert_eq!(state.remote_hosts_ui().connected_count(), 1);

    // Expand a remote directory: the child appears indented below it.
    state.settings_remote_toggle_dir(0, "src");
    settle(&mut state);
    let tree = &state.remote_session(0).expect("session").tree;
    let src = tree.iter().find(|entry| entry.path == "src").expect("src");
    assert!(src.expanded);
    let main = tree
        .iter()
        .find(|entry| entry.path == "src/main.rs")
        .expect("child");
    assert_eq!(main.depth, 1);
    assert_eq!(main.kind, "file");
    assert_eq!(main.size, 12);

    // Open another remote workspace and run a prompt there.
    let other = fake.dir.join("other");
    state.settings_remote_open_workspace(0, &other.to_string_lossy());
    settle(&mut state);
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.status, RemoteStatus::Connected);
    assert_eq!(
        session.workspace.as_deref(),
        Some(other.to_string_lossy().as_ref())
    );
    state.settings_set_text(SettingsField::RemotePrompt, "list the files");
    state.settings_remote_prompt(0);
    settle(&mut state);
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.messages.len(), 1, "{:?}", session.messages);
    assert_eq!(session.messages[0].role, "system");
    assert_eq!(session.messages[0].text, "remote reply");
    assert_eq!(session.prompt_status.as_deref(), Some("Ready"));
    assert_eq!(state.settings_ui().text(SettingsField::RemotePrompt), "");

    let calls = fake.calls();
    // A temp dir too long for a socket path connects without sharing.
    assert_eq!(
        calls.contains("ControlMaster=auto"),
        can_multiplex(&state.ssh_control_dir()),
        "{calls}"
    );
    assert!(
        calls.contains("build.internal lumen remote --stdio"),
        "{calls}"
    );
    assert!(!calls.contains("StrictHostKeyChecking"), "{calls}");

    state.settings_remote_disconnect(0);
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.status, RemoteStatus::Disconnected);
    assert!(!session.connected());
    assert!(state.remote_connected().is_empty());
}

#[cfg(unix)]
#[test]
fn host_key_failure_is_reported_and_reconnect_succeeds_after_it_is_fixed() {
    let fake = Fake::new("hostkey");
    let workspace = fake.dir.join("local");
    let data_dir = fake.dir.join("data");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::create_dir_all(&data_dir).expect("data");
    std::fs::write(fake.dir.join("fail_hostkey"), "1").expect("marker");
    let mut state = fake.state(&workspace, &data_dir);
    state.settings_remote_connect(0);
    settle(&mut state);
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.status, RemoteStatus::Failed, "{session:?}");
    let error = session.error.clone().unwrap_or_default();
    assert!(error.contains("Host key verification failed"), "{error}");
    assert!(error.contains("ssh-keygen -F build.internal"), "{error}");
    assert!(!session.connected());

    std::fs::remove_file(fake.dir.join("fail_hostkey")).expect("remove marker");
    state.settings_remote_reconnect(0);
    settle(&mut state);
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.status, RemoteStatus::Connected, "{session:?}");
    assert!(session.error.is_none());
    assert!(!session.workspaces.is_empty());
}

#[cfg(unix)]
#[test]
fn a_hung_host_never_blocks_the_ui_thread() {
    let fake = Fake::new("hang");
    let workspace = fake.dir.join("local");
    let data_dir = fake.dir.join("data");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::create_dir_all(&data_dir).expect("data");
    std::fs::write(fake.dir.join("hang"), "1").expect("marker");
    let mut state = fake.state(&workspace, &data_dir);
    let started = Instant::now();
    state.settings_remote_connect(0);
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "connect blocked"
    );
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.status, RemoteStatus::Connecting);
    assert!(session.busy);
    // A second click while the first runs is ignored, and Disconnect abandons the attempt.
    state.settings_remote_connect(0);
    state.settings_remote_disconnect(0);
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.status, RemoteStatus::Disconnected);
    assert!(!session.busy);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "disconnect blocked"
    );
}

#[test]
fn removing_a_saved_host_drops_and_shifts_runtime_sessions() {
    let first = RemoteHost {
        label: "first".into(),
        host: "a.internal".into(),
        port: Some(22),
        ..RemoteHost::default()
    };
    let second = RemoteHost {
        label: "second".into(),
        host: "b.internal".into(),
        port: Some(22),
        ..RemoteHost::default()
    };
    let mut ui = RemoteHostsUi::default();
    let _ = ui.slot(0, &first, "ssh");
    let _ = ui.slot(1, &second, "ssh");
    ui.remove(0);
    assert_eq!(ui.session(0).map(|s| s.host.as_str()), Some("b.internal"));
    assert!(ui.session(1).is_none());
}

#[test]
fn a_changed_host_key_is_reported_as_changed() {
    let stderr =
        "@@@@\nWARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!\nHost key verification failed.";
    let changed = classify_ssh_error(stderr, "build.internal");
    assert_ne!(
        changed,
        classify_ssh_error("Host key verification failed.", "build.internal")
    );
}

#[test]
fn a_long_data_dir_disables_multiplexing_instead_of_failing() {
    let long = Path::new("/srv/a-very-long-directory-name/that-does-not-fit/in-sun-path/ssh");
    let joined = stdio_args(&host("build.internal", 22), long).join(" ");
    assert!(!joined.contains("ControlMaster"), "{joined}");
    assert!(joined.contains("ConnectTimeout=10"), "{joined}");
}

#[cfg(unix)]
#[test]
fn removing_an_earlier_host_does_not_strand_a_running_connect() {
    let fake = Fake::new("shift");
    let ws = fake.dir.join("ws");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = fake.state(&ws, &data);
    state.settings_set_text(SettingsField::RemoteHost, "second.internal");
    state.settings_remote_add();
    state.settings_remote_connect(1);
    state.settings_remote_remove(0);
    settle(&mut state);
    assert!(
        state
            .remote_session(0)
            .is_some_and(|session| session.status == RemoteStatus::Connected && !session.busy)
    );
}

#[cfg(unix)]
#[test]
fn a_dead_session_stops_reading_as_connected() {
    let fake = Fake::new("dead");
    let ws = fake.dir.join("ws");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = fake.state(&ws, &data);
    state.settings_remote_connect(0);
    settle(&mut state);
    let session = state.settings_ui.remote.session_mut(0).expect("session");
    let child = session
        .transport
        .as_mut()
        .and_then(|transport| transport.child.as_mut())
        .expect("ssh process");
    child.kill().expect("kill fake ssh");
    child.wait().expect("reap fake ssh");
    assert!(state.remote_poll());
    assert_eq!(
        state.remote_session(0).map(|session| session.status),
        Some(RemoteStatus::Failed)
    );
}

#[cfg(unix)]
#[test]
fn restarting_a_remote_terminal_never_starts_a_local_shell() {
    let fake = Fake::new("restart");
    let ws = fake.dir.join("ws");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = fake.state(&ws, &data);
    state.settings_remote_terminal(0);
    assert!(state.terminal_remote().is_some());
    assert_eq!(state.terminal_cwd(), None);
    // The fake runs in a pty of its own: wait until it has logged each launch.
    let launched = |count: usize| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while fake.calls().matches("-tt").count() < count && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        fake.calls().matches("-tt").count()
    };
    assert_eq!(launched(1), 1, "{}", fake.calls());
    state.terminal_restart();
    assert!(state.terminal_remote().is_some());
    assert_eq!(launched(2), 2, "{}", fake.calls());

    // The host is gone: Restart says so and opens nothing in its place.
    state.settings_remote_remove(0);
    let tabs = state.terminal_tab_count();
    state.terminal_restart();
    assert_eq!(state.terminal_tab_count(), tabs);
    assert!(state.terminal_remote().is_some());
}
