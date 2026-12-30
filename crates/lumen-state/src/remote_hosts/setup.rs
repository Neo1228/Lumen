//! Getting a host ready: the connection test, the guided install of `lumen` on it, and the
//! `tmux` sessions that keep remote shells alive after the app (or the network) is gone.

use lumen_core::proc::WaitOutcome;
use std::io::Read;
use std::process::Stdio;
use std::time::Duration;

use lumen_core::hash::fnv1a64;
use serde_json::json;

use super::{
    REMOTE_TIMEOUT, RemoteConnect, classify_ssh_error, piped_command, shell_quote, terminal_args,
};
use crate::State;
use crate::settings::RemoteHost;
use crate::status::StatusMessage;
use lumen_terminal::terminal_store::RemoteTerminal;

/// Folders a non-login `PATH` often misses.
const EXTRA_PATH: &str =
    "PATH=\"$PATH:$HOME/.cargo/bin:$HOME/.local/bin:/usr/local/bin:/opt/homebrew/bin\"";
/// The tmux server Lumen's shells live in, apart from the user's own sessions.
const TMUX_SOCKET: &str = "lumen";
/// Where releases are downloaded from.
const REPOSITORY: &str = "https://github.com/Neo1228/Lumen";

/// What a connection test found on a host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteSetup {
    /// `ssh` logged in and ran a command.
    pub reachable: bool,
    /// Operating system and processor, as `uname` names them.
    pub system: String,
    /// Where `lumen` is installed, when it is.
    pub lumen: Option<String>,
    pub version: String,
    /// `lumen remote --stdio` answered.
    pub answers: bool,
    /// Remote shells can outlive the connection.
    pub tmux: bool,
    pub git: bool,
    /// Why the test stopped.
    pub error: Option<String>,
}

/// The read-only look at a host: one `name=value` line per fact.
fn probe_command() -> String {
    let script = format!(
        "{EXTRA_PATH}; echo \"system=$(uname -s) $(uname -m)\"; \
         for tool in lumen tmux git; do found=$(command -v \"$tool\") && echo \"$tool=$found\"; done; true"
    );
    format!("sh -c {}", shell_quote(&script))
}

fn parse_probe(output: &str) -> RemoteSetup {
    let mut setup = RemoteSetup::default();
    for line in output.lines() {
        match line.split_once('=') {
            Some(("system", value)) => {
                setup.reachable = true;
                value.trim().clone_into(&mut setup.system);
            }
            Some(("lumen", value)) => setup.lumen = Some(value.trim().to_owned()),
            Some(("tmux", _)) => setup.tmux = true,
            Some(("git", _)) => setup.git = true,
            _ => {}
        }
    }
    setup
}

/// Run `command` on the host, waiting at most `wait`: (success, stdout, stderr).
fn run(
    connect: &RemoteConnect,
    command: &str,
    wait: Duration,
) -> Result<(bool, String, String), String> {
    let mut child = piped_command(
        &connect.program,
        &connect.command_args(command),
        &connect.env,
    )?
    .stdin(Stdio::null())
    .spawn()
    .map_err(|err| format!("could not run {}: {err}", connect.program))?;
    let status = match lumen_core::proc::wait_bounded(&mut child, wait) {
        WaitOutcome::Exited(status) => status,
        WaitOutcome::TimedOut => {
            // A Tailscale SSH sign-in holds the connection open and prints its link.
            let mut said = String::new();
            if let Some(pipe) = child.stderr.take()
                && let Ok(lines) = super::line_reader(pipe)
            {
                while let Ok(line) = lines.recv_timeout(Duration::from_millis(200)) {
                    said.push_str(&line);
                    said.push('\n');
                }
            }
            if super::tailscale_check_url(&said).is_some() {
                return Err(classify_ssh_error(&said, &connect.host));
            }
            return Err(lumen_i18n::tr_with(
                "korean.msg.ssh_connection_to_timed_out_check_the_ne",
                &[("host", &connect.host)],
            ));
        }
        WaitOutcome::Failed(err) => return Err(err.to_string()),
    };
    let mut out = String::new();
    let mut errors = String::new();
    if let Some(mut pipe) = child.stdout.take() {
        let _ = pipe.read_to_string(&mut out);
    }
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut errors);
    }
    Ok((status.success(), out, errors))
}

/// Log in, look around, and greet `lumen` when it is there.
fn test(connect: &RemoteConnect) -> RemoteSetup {
    let wait = if connect.env.is_empty() {
        REMOTE_TIMEOUT
    } else {
        super::askpass::ASKPASS_WAIT
    };
    let mut setup = match run(connect, &probe_command(), wait) {
        Ok((_, out, errors)) => {
            let mut setup = parse_probe(&out);
            if !setup.reachable {
                setup.error = Some(classify_ssh_error(&errors, &connect.host));
            }
            setup
        }
        Err(error) => RemoteSetup {
            error: Some(error),
            ..RemoteSetup::default()
        },
    };
    if !setup.reachable {
        return setup;
    }
    // The built-in server has no shell to probe with, and answers by itself.
    match connect
        .open(None)
        .and_then(|mut link| link.call("hello", json!({})))
    {
        Ok(hello) => {
            setup.answers = true;
            hello
                .get("version")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .clone_into(&mut setup.version);
        }
        Err(error) if setup.lumen.is_some() => {
            setup.error = Some(lumen_i18n::error_text::localize(&error));
        }
        Err(_) => {}
    }
    setup
}

/// The shell script that puts release `version` of `lumen` in `~/.local/bin`, verifying its
/// checksum, and builds it with `cargo` where no release fits.
#[must_use]
pub fn install_script(version: &str) -> String {
    format!(
        r#"{EXTRA_PATH}
V={version}
BASE={REPOSITORY}/releases/download/v$V
BIN="$HOME/.local/bin"
TMP=$(mktemp -d) || exit 1
fetch() {{ curl -fL --proto '=https' -o "$TMP/$1" "$BASE/$1"; }}
verify() {{
  (cd "$TMP" && awk -v f="$1" '$2 == f || $2 == "*" f' SHA256SUMS > one && test -s one &&
    if command -v sha256sum >/dev/null 2>&1; then sha256sum -c one; else shasum -a 256 -c one; fi)
}}
release() {{
  command -v curl >/dev/null 2>&1 || return 1
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64)
      FILE="Lumen-x86_64-$V.tar.gz"
      fetch "$FILE" && fetch SHA256SUMS && verify "$FILE" &&
        mkdir -p "$HOME/.local/opt" "$BIN" &&
        tar -xzf "$TMP/$FILE" -C "$HOME/.local/opt" &&
        ln -sf "$HOME/.local/opt/Lumen.AppDir/usr/bin/lumen" "$BIN/lumen" ;;
    Darwin-*)
      FILE="Lumen-$V-macos-universal.app.zip"
      fetch "$FILE" && fetch SHA256SUMS && verify "$FILE" &&
        mkdir -p "$HOME/Applications" "$BIN" &&
        unzip -q -o "$TMP/$FILE" -d "$HOME/Applications" &&
        ln -sf "$HOME/Applications/Lumen.app/Contents/MacOS/lumen" "$BIN/lumen" ;;
    *) return 1 ;;
  esac
}}
if release; then :
elif command -v cargo >/dev/null 2>&1; then
  cargo install --locked --git {REPOSITORY} --tag "v$V" lumen
else
  echo "no release for this system and no cargo: install Rust from https://rustup.rs" >&2
fi
rm -rf "$TMP"
lumen --version
exec "${{SHELL:-sh}}" -l"#
    )
}

/// A tmux session name Lumen made: anything else in the saved file is not put in a command.
fn valid_session(name: &str) -> bool {
    name.starts_with("lumen-")
        && name.len() <= 40
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// The command of a remote terminal: a shell in `workspace`, kept in tmux session `session`
/// when the host has tmux, so it is still there after a reconnect.
pub(super) fn shell_command(workspace: Option<&str>, session: Option<&str>) -> Option<String> {
    let cd = workspace
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(|path| format!("cd {} && ", shell_quote(path)))
        .unwrap_or_default();
    let Some(session) = session.filter(|name| valid_session(name)) else {
        return (!cd.is_empty()).then(|| format!("{cd}exec \"${{SHELL:-sh}}\" -l"));
    };
    // `-u`: a non-login shell may have no UTF-8 locale, and tmux would replace the text.
    let script = format!(
        "{cd}{EXTRA_PATH}; if command -v tmux >/dev/null 2>&1; then \
         exec tmux -u -L {TMUX_SOCKET} new-session -A -s {session} \\; set-option status off \\; set-option mouse on; \
         fi; exec \"${{SHELL:-sh}}\" -l"
    );
    Some(format!("exec sh -c {}", shell_quote(&script)))
}

/// The command that ends tmux session `session` on the host.
fn end_command(session: &str) -> Option<String> {
    valid_session(session).then(|| {
        let script = format!(
            "{EXTRA_PATH}; tmux -L {TMUX_SOCKET} kill-session -t ={session} 2>/dev/null; true"
        );
        format!("sh -c {}", shell_quote(&script))
    })
}

impl State {
    /// A session name for a new shell in `workspace` of `host`: the first one no open tab
    /// shows, so a new terminal after a restart joins the shell left running.
    pub(super) fn new_remote_shell(&self, host: &RemoteHost, workspace: Option<&str>) -> String {
        let text = format!(
            "{}\n{}\n{}",
            self.host.data_dir.display(),
            host.host,
            workspace.unwrap_or_default()
        );
        let base = format!("lumen-{:08x}", fnv1a64(text.as_bytes()) as u32);
        let used = self.open_remote_shells();
        if !used.contains(&base) {
            return base;
        }
        (2..)
            .map(|n| format!("{base}-{n}"))
            .find(|name| !used.contains(name))
            .unwrap_or(base)
    }

    /// Sessions of `ended` tabs that no other open tab shows are closed on their host, as
    /// closing a local terminal stops its shell.
    pub(crate) fn end_remote_shells(&mut self, ended: Vec<RemoteTerminal>) {
        if ended.is_empty() {
            return;
        }
        let used = self.open_remote_shells();
        for remote in ended {
            let Some(session) = remote.session.as_deref() else {
                continue;
            };
            // The closed tabs are still counted: one other holder keeps the shell.
            if used.iter().filter(|name| name.as_str() == session).count() > 1 {
                continue;
            }
            let Some(host) = self.saved_host(&remote).cloned() else {
                continue;
            };
            let Some(command) = end_command(session) else {
                continue;
            };
            let connect = self.remote_connect_to(&host);
            let spawned = std::thread::Builder::new()
                .name("lumen-remote-end".to_owned())
                .spawn(lumen_i18n::inherit(move || {
                    let _ = run(&connect, &command, REMOTE_TIMEOUT);
                }));
            if let Err(err) = spawned {
                self.status = StatusMessage::error(err.to_string());
            }
        }
    }

    /// Test the connection to the host of the open dialog.
    pub fn remote_test_connection(&mut self) {
        let Some((index, busy)) = self.remote_panel().map(|panel| (panel.index, panel.busy)) else {
            return;
        };
        if busy || !self.can_spawn_task() {
            return;
        }
        let Some(connect) = self.remote_connect_for(index) else {
            return;
        };
        let Some(panel) = self.app.settings_ui.remote.panel.as_mut() else {
            return;
        };
        panel.seq += 1;
        panel.busy = true;
        panel.setup = None;
        let seq = panel.seq;
        self.spawn_task(
            "ssh",
            move || test(&connect),
            move |state, setup| {
                if let Some(panel) = state
                    .app
                    .settings_ui
                    .remote
                    .panel
                    .as_mut()
                    .filter(|panel| panel.seq == seq)
                {
                    panel.busy = false;
                    panel.setup = Some(setup);
                }
            },
        );
    }

    /// Run the install script in a terminal on the host, where the user can follow it.
    pub fn remote_install_lumen(&mut self, index: usize) {
        let Some(host) = self.remote_hosts().get(index).cloned() else {
            self.status = StatusMessage::error(lumen_i18n::tr("settings_a.remote.host_gone"));
            return;
        };
        let control_dir = self.ssh_control_dir();
        let mut args = terminal_args(&host, &control_dir, None, None);
        args.push(format!(
            "sh -c {}",
            shell_quote(&install_script(env!("CARGO_PKG_VERSION")))
        ));
        let program = self.app.settings_ui.remote.program();
        let title = lumen_i18n::tr_with(
            "terminal_browser.remote.install_title",
            &[("host", &host.label)],
        );
        self.remote_panel_close();
        self.close_settings();
        if let Err(reason) = crate::admin::check_ssh(&program, &args) {
            self.status = StatusMessage::error(reason);
            return;
        }
        match self.open_terminal_program(&program, &args, &[], &title) {
            Ok(()) => {
                self.terms.term.remote = Some(RemoteTerminal {
                    host: host.host,
                    port: host.port,
                    jump_host: host.jump_host,
                    workspace: None,
                    session: None,
                });
            }
            Err(err) => self.status = StatusMessage::error(err),
        }
    }

    /// The install script, on the clipboard.
    pub fn remote_copy_install_script(&mut self) {
        let script = install_script(env!("CARGO_PKG_VERSION"));
        self.clipboard_set(&script);
        self.settings_note(lumen_i18n::tr("terminal_browser.remote.script_copied"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lumen_session_names_reach_a_command() {
        assert!(valid_session("lumen-00ff-2"));
        for bad in ["work", "lumen-a; rm -rf ~", "lumen-$(id)", ""] {
            assert!(!valid_session(bad), "{bad}");
            assert_eq!(end_command(bad), None, "{bad}");
            let command = shell_command(Some("/srv/app"), Some(bad)).expect("command");
            assert_eq!(command, "cd '/srv/app' && exec \"${SHELL:-sh}\" -l");
        }
        assert_eq!(shell_command(None, None), None);
    }

    #[test]
    fn a_kept_shell_attaches_or_starts_and_works_without_tmux() {
        let command = shell_command(Some("/srv/my app"), Some("lumen-1f")).expect("command");
        assert!(command.starts_with("exec sh -c '"), "{command}");
        assert!(
            command.contains("tmux -u -L lumen new-session -A -s lumen-1f"),
            "{command}"
        );
        assert!(command.contains("exec \"${SHELL:-sh}\" -l"), "{command}");
        assert!(command.contains("my app"), "{command}");
    }

    #[test]
    fn the_probe_output_is_read() {
        let setup = parse_probe("system=Linux x86_64\nlumen=/usr/bin/lumen\ngit=/usr/bin/git\n");
        assert!(setup.reachable && setup.git && !setup.tmux);
        assert_eq!(setup.system, "Linux x86_64");
        assert_eq!(setup.lumen.as_deref(), Some("/usr/bin/lumen"));
        assert!(!parse_probe("motd\n").reachable);
    }

    #[test]
    fn the_install_script_verifies_the_download() {
        let script = install_script("1.2.3");
        assert!(script.contains("V=1.2.3\n"));
        assert!(script.contains("releases/download/v$V"));
        assert_eq!(script.matches("verify \"$FILE\"").count(), 2);
    }
}
