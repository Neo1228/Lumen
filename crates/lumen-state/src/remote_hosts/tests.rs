//! SSH remote host sessions driven by a hermetic fake `ssh` executable in a temp dir: no
//! network, no sshd, no host keys of the real machine.

use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

#[cfg(unix)]
use lumen_common::testutil::TestDir;

use super::*;
#[cfg(unix)]
use crate::settings::SettingsField;
use crate::settings::{valid_host, valid_identity_file, valid_jump_host};

/// Reads its requests with the shell alone: on a loaded machine the tools it would start for each
/// line take longer than the product waits for an answer.
#[cfg(unix)]
const FAKE_SSH: &str = r#"#!/bin/sh
dir=${0%/*}
printf '%s\n' "$*" >> "$dir/calls.log"
if [ -f "$dir/fail_hostkey" ]; then
  echo "Host key verification failed." >&2
  exit 255
fi
while [ -f "$dir/hang" ]; do sleep 0.05; done
case "$*" in
  *'.lumen/drops'*)
    cat > "$dir/upload.bin"
    printf '/home/dev/.lumen/drops/1-shot'
    exit 0 ;;
  *' -T '*'system=$(uname'*)
    printf 'system=Linux x86_64\ngit=/usr/bin/git\n'
    if [ ! -f "$dir/no_lumen" ]; then printf 'lumen=/usr/bin/lumen\ntmux=/usr/bin/tmux\n'; fi
    exit 0 ;;
  *' -T '*'kill-session'*) exit 0 ;;
  *' -T '*'lumen remote --stdio'*)
    if [ -f "$dir/no_lumen" ]; then echo "sh: lumen: not found" >&2; exit 127; fi ;;
esac
has_stdio=0
has_tt=0
has_forward=0
for arg in "$@"; do
  case "$arg" in
    *'exec lumen remote --stdio'*) has_stdio=1 ;;
    --stdio)
      if [ -f "$dir/no_path" ]; then
        echo "sh: lumen: command not found" >&2
        exit 127
      fi
      has_stdio=1 ;;
    -tt) has_tt=1 ;;
    -L) has_forward=1 ;;
  esac
done
if [ "$has_stdio" = 1 ]; then
  if [ -f "$dir/offline" ]; then
    echo "ssh: connect to host build.internal port 2222: Network is unreachable" >&2
    exit 255
  fi
  while IFS= read -r line; do
    printf '%s\n' "$line" >> "$dir/ops.log"
    before=${line%\"id\":[0-9]*}
    id=${line#"$before"\"id\":}
    id=${id%%[!0-9]*}
    before=${line%\"path\":\"*}
    path=${line#"$before"}
    path=${path#\"path\":\"}
    path=${path%%\"*}
    case "$line" in
      *'"op":"search_files"'*)
        printf '{"id":%s,"ok":true,"paths":["src/main.rs"],"truncated":false}\n' "$id" ;;
      *'"op":"search_text"'*)
        printf '{"id":%s,"ok":true,"matches":[{"path":"src/main.rs","line":1,"column":4,"text":"fn main() {}"}],"truncated":true}\n' "$id" ;;
      *'"op":"git_stage"'*|*'"op":"git_unstage"'*)
        printf '{"id":%s,"ok":true}\n' "$id" ;;
      *'"op":"git_commit"'*)
        printf '{"id":%s,"ok":true,"commit":"abc1234","subject":"round once"}\n' "$id" ;;
      *'"op":"git_branches"'*)
        printf '{"id":%s,"ok":true,"current":"main","branches":["main","feature/x"]}\n' "$id" ;;
      *'"op":"git_switch"'*)
        printf '{"id":%s,"ok":true,"branch":"feature/x"}\n' "$id" ;;
      *'"op":"worktrees"'*)
        printf '{"id":%s,"ok":true,"worktrees":[{"path":"%s","branch":"main","head":"1234abcd","main":true,"active":true}]}\n' "$id" "$dir/ws" ;;
      *'"op":"worktree_create"'*)
        printf '{"id":%s,"ok":true,"path":"%s","branch":"fix"}\n' "$id" "$dir/other" ;;
      *'"op":"models"'*)
        printf '{"id":%s,"ok":true,"models":[{"provider":"claude-cli","provider_label":"Claude Code","id":"opus","label":"Opus","efforts":["Low","High"],"available":true,"note":"","agentic":true}],"current":{"provider":"claude-cli","id":"opus"}}\n' "$id" ;;
      *'"op":"prompt"'*'ask me'*)
        printf '{"id":%s,"event":"started","turn":"a1","session":"s1"}\n' "$id"
        printf '{"id":%s,"event":"approval","approval":7,"tool":"AskUserQuestion","detail":"","questions":[{"id":"q1","question":"Which database?","options":[{"label":"SQLite"}],"allow_other":true}]}\n' "$id"
        IFS= read -r answer
        printf '%s\n' "$answer" >> "$dir/ops.log"
        printf '{"id":%s,"event":"delta","text":"Noted."}\n' "$id"
        printf '{"id":%s,"ok":true,"messages":[],"busy":false,"status":"Ready"}\n' "$id" ;;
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
      *'"op":"read_file"'*)
        printf '{"id":%s,"ok":true,"path":"src/main.rs","size":13,"truncated":false,"content":"fn main() {}\\n","sha256":"aaaa"}\n' "$id" ;;
      *'"op":"write_file"'*)
        printf '%s\n' "$line" >> "$dir/writes.log"
        if [ -f "$dir/changed_on_host" ]; then
          printf '{"id":%s,"ok":true,"conflict":true,"sha256":"bbbb"}\n' "$id"
        else
          printf '{"id":%s,"ok":true,"conflict":false,"sha256":"cccc"}\n' "$id"
        fi ;;
      *'"op":"ports"'*)
        printf '{"id":%s,"ok":true,"ports":[{"port":3000,"process":"node","workspace":true}]}\n' "$id" ;;
      *'"op":"git_status"'*)
        printf '{"id":%s,"ok":true,"repo":true,"branch":"main","files":[{"code":" M","path":"src/main.rs"}]}\n' "$id" ;;
      *'"op":"git_diff"'*)
        printf '{"id":%s,"ok":true,"diff":"+added line\\n","truncated":false}\n' "$id" ;;
      *'"op":"restore"'*)
        printf '%s\n' "$line" >> "$dir/ops.log"
        printf '{"id":%s,"ok":true,"messages":[{"role":"system","text":"restored on the host"}]}\n' "$id" ;;
      *'"op":"prompt"'*'card then drop'*)
        printf '{"id":%s,"event":"started","turn":"d1","session":"s1"}\n' "$id"
        printf '{"id":%s,"event":"approval","approval":9,"tool":"run_command","detail":"make"}\n' "$id"
        # The link dies with the answer in it.
        IFS= read -r lost
        exit 0 ;;
      *'"op":"attach"'*'"turn":"d1"'*)
        IFS= read -r answer
        printf '%s\n' "$answer" >> "$dir/answers.log"
        printf '{"id":%s,"event":"approval_closed","approval":9}\n' "$id"
        printf '{"id":%s,"event":"delta","text":"Built."}\n' "$id"
        printf '{"id":%s,"ok":true,"messages":[],"busy":false,"status":"Ready"}\n' "$id" ;;
      *'"op":"prompt"'*'answered elsewhere'*)
        printf '{"id":%s,"event":"started","turn":"c1","session":"s1"}\n' "$id"
        printf '{"id":%s,"event":"approval","approval":11,"tool":"run_command","detail":"make"}\n' "$id"
        while [ ! -f "$dir/close" ]; do sleep 0.05; done
        printf '{"id":%s,"event":"approval_closed","approval":11}\n' "$id"
        while [ ! -f "$dir/finish" ]; do sleep 0.05; done
        printf '{"id":%s,"event":"delta","text":"Moved on."}\n' "$id"
        printf '{"id":%s,"ok":true,"messages":[],"busy":false,"status":"Ready"}\n' "$id" ;;
      *'"op":"prompt"'*'lose the link'*)
        printf '{"id":%s,"event":"started","turn":"d2","session":"s1"}\n' "$id"
        printf '{"id":%s,"event":"delta","text":"Partial"}\n' "$id"
        : > "$dir/offline"
        exit 0 ;;
      *'"op":"attach"'*'"turn":"d2"'*)
        printf '{"id":%s,"event":"delta","text":"Partial and the rest"}\n' "$id"
        printf '{"id":%s,"ok":true,"messages":[],"busy":false,"status":"Ready"}\n' "$id" ;;
      *'"op":"prompt"'*'edit files'*)
        printf '{"id":%s,"event":"started","turn":"e1","session":"s1"}\n' "$id"
        printf '{"id":%s,"event":"usage","model":"opus","purpose":"turn","input_tokens":100,"output_tokens":20,"cached_input_tokens":0,"cost_usd":1.5}\n' "$id"
        printf '{"id":%s,"event":"file_change","path":"src/main.rs","added":3,"removed":1}\n' "$id"
        printf '{"id":%s,"event":"delta","text":"Edited."}\n' "$id"
        printf '{"id":%s,"ok":true,"messages":[],"busy":false,"status":"Ready"}\n' "$id" ;;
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
exec sleep 30
"#;

/// Apply the results of the remote actions that ran on worker threads.
#[cfg(unix)]
fn settle(state: &mut State) {
    let deadline = Instant::now() + lumen_common::testutil::CEILING;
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
        let mut state =
            State::headless_with_data_dir(data_dir.to_path_buf(), crate::HeadlessRun::STORED);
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
        terminal_args(&full, control, None, None),
        forward_args(&full, 41000, 7341),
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
    let terminal = terminal_args(&host("deploy@build.internal", 22), control, None, None).join(" ");
    assert!(
        terminal.contains("-tt -p 22 -- deploy@build.internal"),
        "{terminal}"
    );
    let forward = forward_args(&host("deploy@build.internal", 22), 41000, 7341).join(" ");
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

    let terminal = terminal_args(
        &host("build.internal", 2222),
        control,
        Some("/srv/app"),
        None,
    )
    .join(" ");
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

    let forward =
        forward_args(&host("build.internal", 2222), 41000, REMOTE_COMPANION_PORT).join(" ");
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

    // Open another remote workspace and run a turn there, in a chat of its own.
    let other = fake.dir.join("other");
    state.settings_remote_open_workspace(0, &other.to_string_lossy());
    settle(&mut state);
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.status, RemoteStatus::Connected);
    assert_eq!(
        session.workspace.as_deref(),
        Some(other.to_string_lossy().as_ref())
    );
    state.remote_new_chat(0);
    let chat = state.active_remote_chat().cloned().expect("remote chat");
    assert_eq!(chat.host.host, "build.internal");
    assert_eq!(chat.workspace, other.to_string_lossy());
    let session = state.active_session().expect("chat");
    assert_eq!(session.title, "Build box · other");
    assert!(state.send_prompt_text("list the files"));
    finish_turn(&mut state);
    let session = state.active_session().expect("chat");
    let [user, reply] = session.messages.as_slice() else {
        panic!("{:?}", session.messages);
    };
    assert_eq!(user.text, "list the files");
    assert_eq!(reply.text, "remote reply");
    assert!(!reply.error);

    // `!` and `/diff` must not act on this computer in a remote chat.
    state.composer.draft = "!echo local".to_owned();
    state.submit();
    assert!(state.status().contains("Build box"), "{}", state.status());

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
fn detected_ports_forward_in_one_step_and_come_back_with_the_host() {
    let fake = Fake::new("ports");
    let ws = fake.dir.join("local");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = fake.state(&ws, &data);
    state.settings_remote_connect(0);
    settle(&mut state);
    let detected = state.remote_ports_view();
    assert_eq!(detected.len(), 1, "{detected:?}");
    assert_eq!(detected[0].ports[0].port, 3000);

    state.remote_forward_port(0, 3000);
    let local = state.port_forwards()[0].local_port;
    assert_eq!(state.port_forwards()[0].remote_port, 3000);
    assert!(state.remote_ports_view().is_empty(), "already forwarded");

    state.settings_remote_disconnect(0);
    assert!(state.port_forwards().is_empty(), "stopped with its host");
    // A new run of the app remembers the forward and starts it when the host connects.
    let mut again = fake.state(&ws, &data);
    again.settings_remote_connect(0);
    settle(&mut again);
    let restored = again.port_forwards();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].remote_port, 3000);
    assert_eq!(restored[0].local_port, local);
}

#[cfg(unix)]
#[test]
fn changes_on_the_host_show_in_its_chat() {
    let fake = Fake::new("changes");
    let ws = fake.dir.join("local");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = fake.state(&ws, &data);
    state.settings_remote_connect(0);
    settle(&mut state);
    state.remote_new_chat(0);
    state.composer.draft = "/diff".to_owned();
    state.submit();
    settle(&mut state);
    let message = state
        .active_session()
        .and_then(|session| session.messages.last())
        .expect("changes");
    assert!(message.text.contains(" M src/main.rs"), "{}", message.text);
    assert!(message.text.contains("+added line"), "{}", message.text);
}

#[cfg(unix)]
#[test]
fn a_dropped_file_is_copied_to_the_host() {
    let fake = Fake::new("upload");
    let ws = fake.dir.join("local");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = fake.state(&ws, &data);
    let connect = state.remote_connect_for(0).expect("host");
    let path = upload::upload_bytes(&connect, "shot (1).png", b"png bytes").expect("upload");
    assert_eq!(path, "/home/dev/.lumen/drops/1-shot");
    let sent = std::fs::read(fake.dir.join("upload.bin")).expect("sent");
    assert_eq!(sent, b"png bytes");
    let calls = fake.calls();
    assert!(calls.contains("shot--1-.png"), "no quoting needed: {calls}");
}

#[cfg(unix)]
#[test]
fn a_host_with_lumen_off_the_login_path_is_still_reached() {
    let fake = Fake::new("path");
    let ws = fake.dir.join("local");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    std::fs::write(fake.dir.join("no_path"), "1").expect("marker");
    let mut state = fake.state(&ws, &data);
    state.settings_remote_connect(0);
    settle(&mut state);
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.status, RemoteStatus::Connected, "{session:?}");
    assert!(fake.calls().contains(".cargo/bin"), "{}", fake.calls());
}

#[cfg(unix)]
#[test]
fn a_remote_turn_is_counted_and_recorded_here_and_restored_on_the_host() {
    let fake = Fake::new("records");
    let ws = fake.dir.join("local");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(ws.join("src")).expect("workspace");
    std::fs::write(ws.join("src/main.rs"), "local file\n").expect("local file");
    let mut state = fake.state(&ws, &data);
    state.settings_remote_connect(0);
    settle(&mut state);
    state.remote_new_chat(0);
    let session = state.active_session_id();
    assert!(state.send_prompt_text("edit files"));
    finish_turn(&mut state);
    lumen_common::testutil::wait_for("the worker to be let go", || {
        state.tick();
        state.app.settings_ui.remote.live.is_empty()
    });

    // Stats and the chat's spend pause see the host's turn.
    let chat = state.active_session().expect("chat");
    let cost: f64 = chat.messages.iter().map(|msg| msg.cost_usd).sum();
    assert!((cost - 1.5).abs() < 1e-9, "{:?}", chat.messages);
    let usage = state.stats_entries();
    assert!(
        usage
            .iter()
            .any(|entry| entry.model == "opus" && entry.input_tokens == 100),
        "{usage:?}"
    );
    // The ledger has the spend and the changed file.
    state.open_evidence_of(&session);
    let records = state.evidence_records();
    assert!(
        records.iter().any(|record| matches!(
            &record.item,
            crate::evidence::EvidenceItem::File { path, added: 3, removed: 1, .. } if path == "Build box:src/main.rs"
        )),
        "{records:?}"
    );
    // No checkpoint of this computer's folder: the file is on the host.
    assert!(state.checkpoint_turns().is_empty());
    let offer = chat_texts(&state);
    assert!(
        offer.iter().any(|text| text.contains("/rewind files")),
        "{offer:?}"
    );

    assert!(
        state.remote_intercept_line("/rewind 2"),
        "a local rewind stays refused in a remote chat"
    );
    state.composer.draft = "/rewind files".to_owned();
    state.submit();
    finish_turn(&mut state);
    let texts = chat_texts(&state);
    assert!(
        texts
            .iter()
            .any(|text| text.contains("restored on the host")),
        "{texts:?}"
    );
    let ops = std::fs::read_to_string(fake.dir.join("ops.log")).expect("ops");
    assert!(ops.contains(r#""op":"restore""#), "{ops}");
    assert!(ops.contains(r#""session":"s1""#), "{ops}");
    assert_eq!(
        std::fs::read_to_string(ws.join("src/main.rs")).expect("local file"),
        "local file\n"
    );
}

#[cfg(unix)]
fn chat_texts(state: &State) -> Vec<String> {
    state
        .active_session()
        .map(|session| {
            session
                .messages
                .iter()
                .map(|msg| msg.text.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Tick until the running turn has ended.
#[cfg(unix)]
fn finish_turn(state: &mut State) {
    lumen_common::testutil::wait_for("the turn to end", || {
        if !state.busy() {
            return true;
        }
        state.tick();
        false
    });
}

#[cfg(unix)]
#[test]
fn a_remote_turn_whose_connection_closes_says_so() {
    let fake = Fake::new("drop");
    let ws = fake.dir.join("local");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = fake.state(&ws, &data);
    state.settings_remote_connect(0);
    settle(&mut state);
    state.remote_new_chat(0);
    std::fs::write(fake.dir.join("drop_once"), "1").expect("marker");
    assert!(state.send_prompt_text("hello"));
    finish_turn(&mut state);
    let reply = state
        .active_session()
        .and_then(|session| session.messages.last())
        .expect("reply");
    assert!(reply.error, "{reply:?}");
    assert!(reply.text.contains("build.internal"), "{}", reply.text);
}

#[cfg(unix)]
#[test]
fn a_remote_file_opens_in_the_editor_and_saves_back_to_the_host() {
    let fake = Fake::new("files");
    let ws = fake.dir.join("local");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = fake.state(&ws, &data);
    // A window always has a chat tab; the headless state starts without one.
    state.new_session();
    state.settings_remote_connect(0);
    settle(&mut state);
    state.remote_open_file(0, "src/main.rs");
    settle(&mut state);
    state.settle_for_snapshot(lumen_common::testutil::CEILING);
    let path = state.inspector().viewer.expect("viewer").path.clone();
    let label = state.remote_file_label(&path).expect("label");
    assert!(
        label.contains("Build box") && label.contains("src/main.rs"),
        "{label}"
    );

    state.enter_edit_mode();
    state.handle_key(lumen_input::KeyInput::Text("// edited ".into()));
    state.save_editor(false);
    settle(&mut state);
    let writes = std::fs::read_to_string(fake.dir.join("writes.log")).expect("write sent");
    assert!(writes.contains("// edited"), "{writes}");
    assert!(writes.contains("\"expected\":\"aaaa\""), "{writes}");
    assert!(state.status().contains("Build box"), "{}", state.status());

    // A second save while the first is on its way waits for it, and expects what it wrote.
    std::fs::remove_file(fake.dir.join("writes.log")).expect("reset");
    state.handle_key(lumen_input::KeyInput::Text("// one ".into()));
    state.save_editor(false);
    state.handle_key(lumen_input::KeyInput::Text("// two ".into()));
    state.save_editor(false);
    settle(&mut state);
    settle(&mut state);
    let writes = std::fs::read_to_string(fake.dir.join("writes.log")).expect("writes");
    let last = writes.lines().last().unwrap_or_default();
    assert!(
        last.contains("// two") && last.contains("\"expected\":\"cccc\""),
        "{writes}"
    );

    // A file changed on the host is not overwritten silently.
    std::fs::write(fake.dir.join("changed_on_host"), "1").expect("marker");
    state.handle_key(lumen_input::KeyInput::Text("// again ".into()));
    state.save_editor(false);
    settle(&mut state);
    assert!(state.status().contains("changed on"), "{}", state.status());

    // The save after that replaces the version the user was told about, and still checks.
    state.handle_key(lumen_input::KeyInput::Text("// third ".into()));
    state.save_editor(false);
    settle(&mut state);
    let writes = std::fs::read_to_string(fake.dir.join("writes.log")).expect("writes");
    let last = writes.lines().last().unwrap_or_default();
    assert!(last.contains("\"expected\":\"bbbb\""), "{writes}");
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
    // The abandoned attempt ends once the host answers; nothing of it stays.
    std::fs::remove_file(fake.dir.join("hang")).expect("remove marker");
    settle(&mut state);
    assert!(!state.has_running_tasks());
    assert_eq!(
        state.remote_session(0).map(|session| session.status),
        Some(RemoteStatus::Disconnected)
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
    let session = state
        .app
        .settings_ui
        .remote
        .session_mut(0)
        .expect("session");
    let child = session
        .transport
        .as_mut()
        .and_then(|transport| transport.child.as_mut())
        .expect("ssh process");
    child.kill().expect("kill fake ssh");
    child.wait().expect("reap fake ssh");
    assert!(state.remote_poll());
    // It reads as reconnecting, with the reason kept, until the retry answers.
    assert_eq!(
        state.remote_session(0).map(|session| session.status),
        Some(RemoteStatus::Reconnecting)
    );
    assert!(
        state
            .remote_session(0)
            .is_some_and(|session| session.error.is_some())
    );
}

#[cfg(unix)]
mod drops;
#[cfg(unix)]
mod flows;
#[cfg(unix)]
mod panel;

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
        let deadline = Instant::now() + lumen_common::testutil::CEILING;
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

#[test]
fn a_port_forward_never_shares_a_control_master() {
    let forward = forward_args(&host("build.internal", 22), 41000, 7341).join(" ");
    assert!(forward.contains("ControlMaster=no"), "{forward}");
    assert!(forward.contains("ControlPath=none"), "{forward}");
    assert!(!forward.contains("ControlPersist"), "{forward}");
}
