//! Running an agent's command under the sandbox level the user chose
//! ([`lumen_common::sandbox`]).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::types::Reach;
use lumen_common::sandbox::{self, Hold, Level, Options, Policy, Proxy, Standing};
use serde_json::{Value, json};

/// The `run_command` argument that asks for the network at [`Level::Offline`].
const NETWORK_ARG: &str = "network";

/// The `run_command` argument that asks to run outside the sandbox, offered in the mode that
/// otherwise asks about nothing.
const OUTSIDE_ARG: &str = "outside_sandbox";

/// The level in force.
pub(crate) fn level() -> Level {
    options().level
}

fn options() -> Options {
    sandbox::load_options(&crate::config::lumen_data_dir())
}

/// Whether commands run unasked inside the sandbox: chosen, and only where having no network
/// is enforced.
fn asks_only_to_leave() -> bool {
    let options = options();
    options.ask_only_to_leave && options.level == Level::Offline && sandbox::enforces_ask_to_leave()
}

/// Whether the call asks to run outside the sandbox. A person must approve such a call.
pub(super) fn asks_to_leave(args: &Value) -> bool {
    args.get(OUTSIDE_ARG).and_then(Value::as_bool) == Some(true) && asks_only_to_leave()
}

/// Whether the call may run without anyone being asked.
pub(super) fn is_contained(args: &Value) -> bool {
    asks_only_to_leave() && !asks_to_leave(args) && !asks_for_network(args)
}

/// The level this call runs at.
pub(super) fn level_for(args: &Value) -> Level {
    if asks_to_leave(args) {
        Level::Off
    } else {
        level()
    }
}

/// What holds for this call, for the card that asks about it: [`Standing`] of this system.
pub(super) fn standing(args: &Value) -> Standing {
    let mut options = options();
    options.level = level_for(args);
    let standing = Standing::of(&options, sandbox::support());
    if asks_for_network(args) {
        standing.with_network()
    } else {
        standing
    }
}

/// What the card says a call can touch, as [`confined`] will have it once it is approved.
pub(super) fn reach_of(args: &Value) -> Reach {
    match level_for(args) {
        Level::Off => Reach::Open,
        Level::Offline if !asks_for_network(args) => Reach::Offline,
        Level::Workspace | Level::Offline => Reach::Workspace,
    }
}

/// The proxy for a call without network, when the user listed hosts it may still reach. It
/// must live as long as the command.
pub(super) fn host_proxy(level: Level, network_granted: bool) -> Result<Option<Proxy>, String> {
    let hosts = options().allowed_hosts;
    if level != Level::Offline
        || network_granted
        || hosts.is_empty()
        || !sandbox::enforces_host_list()
    {
        return Ok(None);
    }
    Proxy::start(hosts)
        .map(Some)
        .map_err(|err| sandbox::refusal(&format!("the host list cannot be served: {err}")))
}

/// Whether the call asks to use the network although the sandbox closes it. A person must
/// approve such a call.
pub(super) fn asks_for_network(args: &Value) -> bool {
    args.get(NETWORK_ARG).and_then(Value::as_bool) == Some(true) && level() == Level::Offline
}

/// Declare the network argument while the sandbox closes the network.
pub(super) fn advertise_network(definitions: &mut [Value]) {
    let options = options();
    if options.level != Level::Offline {
        return;
    }
    let mut network = "The network is off for commands. Set true only when this one needs it; the user is asked first.".to_owned();
    if !options.allowed_hosts.is_empty() && sandbox::enforces_host_list() {
        network.push_str(&format!(
            " HTTP and HTTPS through the proxy variables already reach: {}.",
            options.allowed_hosts.join(", ")
        ));
    }
    let leaving = asks_only_to_leave();
    for definition in definitions {
        if definition["function"]["name"] == "run_command" {
            let properties = &mut definition["function"]["parameters"]["properties"];
            properties[NETWORK_ARG] = json!({"type": "boolean", "description": network});
            if leaving {
                properties[OUTSIDE_ARG] = json!({
                    "type": "boolean",
                    "description": "Commands run in a sandbox without being asked about. Set true only when this one cannot work inside it; the user is asked first."
                });
            }
        }
    }
}

/// What an agent does with a command that cannot work in the sandbox.
macro_rules! way_out {
    () => {
        "For a command that must write those (git init, git config, git worktree add, git \
         submodule add) or needs Unix sockets or containers, ask the user to run it in a terminal."
    };
}

/// What a failed command is told about the sandbox it ran in, so a refusal is not mistaken for
/// a fault of the machine.
pub(super) fn failure_note(level: Level, network_granted: bool) -> Option<&'static str> {
    if level == Level::Offline && asks_only_to_leave() {
        return Some(
            "[command sandbox: writes are limited to the workspace and temporary folders, settings \
             of editors and agents (.claude, .vscode, .envrc and the like) are read-only, and \
             credentials are hidden. If the command cannot work inside it, call run_command \
             again with \"outside_sandbox\": true, or with \"network\": true when it only needs the \
             network; the user is asked first.]",
        );
    }
    match level {
        Level::Off => None,
        Level::Offline if !network_granted => Some(concat!(
            "[command sandbox: network is off, writes are limited to the workspace and temporary \
             folders, settings that other programs run (.git/config, .git/rebase-merge, .cargo, \
             .vscode and the like) are read-only, and credentials are hidden. If the command needs \
             the network, call run_command again with \"network\": true; the user is asked first. ",
            way_out!(),
            "]"
        )),
        Level::Workspace | Level::Offline => Some(concat!(
            "[command sandbox: writes are limited to the workspace and temporary folders, \
             settings that other programs run (.git/config, .git/rebase-merge, .cargo, .vscode \
             and the like) are read-only, and credentials are hidden. ",
            way_out!(),
            "]"
        )),
    }
}

/// What a confined command may do with the network at [`Level::Offline`].
#[derive(Clone, Copy)]
pub(crate) enum Network<'a> {
    Closed,
    /// A person allowed it for this command.
    Granted,
    /// Only the hosts of the user's list, through this proxy.
    Hosts(&'a Proxy),
}

/// A command behind the sandbox helper, and what its caller has to do for it.
pub(crate) struct Confinement {
    pub command: Command,
    /// The folder it must be given as `TMPDIR`.
    pub tmpdir: PathBuf,
    /// The input it must be started with, in place of none.
    pub input: Option<Stdio>,
    /// Keep it until the command has ended.
    pub hold: Hold,
}

/// Where a confined command works, and with what of Lumen's.
#[derive(Clone, Copy)]
pub(crate) struct Place<'a> {
    /// The workspace.
    pub root: &'a Path,
    /// The folder in it that the command starts in.
    pub cwd: &'a Path,
    /// Folders of Lumen's it may write.
    pub shared: &'a [PathBuf],
    /// Of the secret files of this process it reads only those in here, its own.
    pub secrets: Option<&'a Path>,
}

/// `program args` confined to the workspace of `place` at `level`, which must not be
/// [`Level::Off`].
///
/// # Errors
///
/// The level cannot be enforced; the command must not run.
pub(crate) fn confined(
    place: Place<'_>,
    program: &OsStr,
    args: &[OsString],
    level: Level,
    network: Network<'_>,
) -> Result<Confinement, String> {
    let home = lumen_common::host::home_dir()
        .ok_or_else(|| sandbox::refusal("the home folder is unknown"))?;
    let mut policy = Policy::new(
        place.root,
        &home,
        &crate::config::lumen_data_dir(),
        place.shared,
        level != Level::Offline || matches!(network, Network::Granted),
    )?;
    policy.seal(&sandbox::secret_root()?, place.secrets);
    policy.start_in(place.cwd)?;
    let (confined, input) = match network {
        Network::Hosts(proxy) => sandbox::confine_through(proxy, program, args, &mut policy)?,
        Network::Closed | Network::Granted => (sandbox::confine(program, args, &policy)?, None),
    };
    let mut command = lumen_common::proc::confined_command(confined.program)?;
    command.args(confined.args);
    Ok(Confinement {
        command,
        tmpdir: policy.tmpdir,
        input,
        hold: confined.hold,
    })
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;
    use crate::native::approval::request_approval;
    use crate::native::fs_tools::ToolOutcome;
    use crate::native::shell::tool_run_command;
    use crate::types::{ApprovalDecision, ApprovalHook, HarnessMode};
    use lumen_common::sandbox::{Reach, Support, scoped_level, scoped_options};
    use lumen_common::testutil::TestDir;
    use std::sync::{Arc, Mutex};

    fn available() -> bool {
        match sandbox::support() {
            Support::Unavailable(missing) => {
                let required = cfg!(target_os = "macos")
                    || lumen_common::proc::login_env::var_os("LUMEN_REQUIRE_SANDBOX")
                        .is_some_and(|value| value == "1");
                assert!(!required, "a sandbox is required here: {missing}");
                false
            }
            _ => true,
        }
    }

    fn run(root: &Path, command: &str) -> String {
        match tool_run_command(root, &json!({"command": command})) {
            ToolOutcome::Done(text) | ToolOutcome::Error(text) | ToolOutcome::Denied(text) => text,
        }
    }

    /// An agent must not try the same command again and again: the note names the way out.
    #[test]
    fn the_note_after_a_failure_names_the_way_out() {
        assert_eq!(failure_note(Level::Off, false), None);
        for (level, network) in [
            (Level::Workspace, false),
            (Level::Offline, false),
            (Level::Offline, true),
        ] {
            let note = failure_note(level, network).expect("a note");
            let named = ["git worktree add", "Unix sockets", "in a terminal"];
            assert!(named.iter().all(|what| note.contains(what)), "{note}");
        }
    }

    #[test]
    fn the_command_tool_is_confined_at_a_chosen_level() {
        if !available() {
            return;
        }
        let dir = TestDir::with_prefix("lumen-command-sandbox", "ws");
        let _level = scoped_level(Level::Offline);
        let text = run(&dir, "echo ok > made && cat made");
        assert!(text.starts_with("exit code: 0\nok"), "{text}");
        let text = run(&dir, "cat \"$HOME/../nothing\" /no/such/file");
        assert!(text.contains("command sandbox: network is off"), "{text}");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listen");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("address").port();
        run(&dir, &format!("curl -s -m 3 http://127.0.0.1:{port}/"));
        assert!(listener.accept().is_err(), "the offline command connected");
    }

    #[test]
    fn asking_for_the_network_needs_a_person_in_every_mode() {
        let _level = scoped_level(Level::Offline);
        let seen: Arc<Mutex<Vec<(bool, bool)>>> = Arc::default();
        let record = Arc::clone(&seen);
        let hook: ApprovalHook = Arc::new(move |request| {
            record
                .lock()
                .expect("lock")
                .push((request.context.explicit, request.context.network));
            ApprovalDecision::Deny
        });
        let args = json!({"command": "true", "network": true});
        for mode in [HarnessMode::Build, HarnessMode::Full] {
            let asked = |hook| {
                request_approval(mode, "run_command", &args, String::new(), None, hook, None)
            };
            assert!(asked(Some(&hook)).is_err());
            assert!(asked(None).is_err(), "no hook must refuse");
            assert!(asked(Some(&crate::auto_approve_hook())).is_err());
        }
        assert_eq!(*seen.lock().expect("lock"), [(true, true), (true, true)]);
        // Without the sandbox there is nothing to ask about.
        let _off = scoped_level(Level::Off);
        assert!(
            request_approval(
                HarnessMode::Full,
                "run_command",
                &args,
                String::new(),
                None,
                Some(&hook),
                None
            )
            .is_ok()
        );
    }

    #[test]
    fn asking_only_to_leave_runs_inside_unasked_and_asks_to_get_out() {
        if !available() {
            return;
        }
        let dir = TestDir::with_prefix("lumen-command-sandbox", "leave");
        let _mode = scoped_options(Options {
            level: Level::Offline,
            ask_only_to_leave: true,
            ..Options::default()
        });
        let seen: Arc<Mutex<Vec<(bool, bool)>>> = Arc::default();
        let record = Arc::clone(&seen);
        let hook: ApprovalHook = Arc::new(move |request| {
            record
                .lock()
                .expect("lock")
                .push((request.context.contained, request.context.explicit));
            ApprovalDecision::Deny
        });
        let ask = |mode, args: &Value, hook: &ApprovalHook| {
            request_approval(
                mode,
                "run_command",
                args,
                String::new(),
                None,
                Some(hook),
                None,
            )
        };
        let outside = PathBuf::from(format!("/var/tmp/lumen-leave-{}", std::process::id()));
        let write = format!("echo x > '{}'", outside.display());
        let inside = json!({"command": write});
        let leaving = json!({"command": write, "outside_sandbox": true});
        let network = json!({"command": "true", "network": true});
        for args in [&inside, &leaving, &network] {
            assert!(ask(HarnessMode::Build, args, &hook).is_err());
        }
        assert!(ask(HarnessMode::Full, &leaving, &crate::auto_approve_hook()).is_err());
        assert_eq!(
            *seen.lock().expect("lock"),
            [(true, false), (false, true), (false, true)]
        );
        // Whatever else there is to say on the card, it says that the command leaves.
        for second in [None, Some("a gate hook asks".to_owned())] {
            let asked: Arc<Mutex<Vec<crate::ApprovalContext>>> = Arc::default();
            let record = Arc::clone(&asked);
            let hook: ApprovalHook = Arc::new(move |request| {
                record.lock().expect("lock").push(request.context);
                ApprovalDecision::Deny
            });
            let asks = |args: &Value| {
                let (mode, second) = (HarnessMode::Full, second.clone());
                let name = "run_command";
                request_approval(mode, name, args, String::new(), None, Some(&hook), second)
            };
            assert!(asks(&leaving).is_err());
            assert_eq!(asks(&inside).is_err(), second.is_some());
            let asked = asked.lock().expect("lock");
            assert!(asked[0].leaves && asked[0].sandbox.is_none());
            assert_eq!(asked[0].reason, second);
            assert!(asked.iter().skip(1).all(|other| !other.leaves));
        }
        let run = |args: &Value| tool_run_command(&dir, args);
        assert!(matches!(run(&inside), ToolOutcome::Error(_)));
        assert!(!outside.exists(), "a contained command wrote outside");
        let refused = run(&json!({"command": "echo x > .envrc"}));
        assert!(
            matches!(&refused, ToolOutcome::Error(text) if text.contains("outside_sandbox")),
            "the model is told it can ask to leave"
        );
        assert!(!dir.join(".envrc").exists());
        let left = run(&leaving);
        let wrote = outside.exists();
        let _ = std::fs::remove_file(&outside);
        assert!(matches!(left, ToolOutcome::Done(_)) && wrote);
        // Without the choice the argument means nothing.
        let _plain = scoped_level(Level::Offline);
        assert!(!asks_to_leave(&leaving) && !is_contained(&inside));
    }

    /// Stands in for Lumen's launcher, which only a program of Lumen has.
    #[cfg(target_os = "linux")]
    const LAUNCHER: &str = r#"#!/usr/bin/python3
import os, socket, sys
flag, args = sys.argv[1], sys.argv[2:]
if flag == "__lumen-proxied":
    line, port = socket.socket(fileno=0), socket.create_server(("127.0.0.1", 0))
    socket.send_fds(line, [b"+"], [port.fileno()])
    line.recv(1)
    os.dup2(os.open("/dev/null", os.O_RDONLY), 0)
    os.environ["http_proxy"] = "http://127.0.0.1:%d" % port.getsockname()[1]
    port.close()
else:
    args = args[1:]
os.execvp(args[0], args)
"#;

    #[test]
    fn a_command_reaches_the_hosts_the_user_listed_and_no_other() {
        use std::io::{Read as _, Write as _};

        if !available() {
            return;
        }
        let dir = TestDir::with_prefix("lumen-command-sandbox", "hosts");
        // The command sees of the temporary folder only its workspace.
        #[cfg(target_os = "linux")]
        let launcher = dir.join("launcher");
        #[cfg(target_os = "linux")]
        lumen_common::testutil::write_script(&launcher, LAUNCHER);
        #[cfg(target_os = "linux")]
        lumen_common::proc::use_launcher_for_tests(Some(&launcher));
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("listen");
        let port = server.local_addr().expect("address").port();
        std::thread::spawn(move || {
            for mut stream in server.incoming().flatten() {
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nserved");
            }
        });
        let _hosts = scoped_options(Options {
            level: Level::Offline,
            allowed_hosts: vec![format!("localhost:{port}")],
            ..Options::default()
        });
        let listed = run(&dir, &format!("curl -sS -m 5 http://localhost:{port}/"));
        let other = run(&dir, &format!("curl -sSf -m 5 http://127.0.0.1:{port}/"));
        #[cfg(target_os = "linux")]
        lumen_common::proc::use_launcher_for_tests(None);
        assert!(listed.contains("served"), "{listed}");
        assert!(other.contains("403"), "{other}");
    }

    #[test]
    fn the_card_says_what_holds_for_the_command_it_asks_about() {
        let (plain, network) = (json!({"command": "true"}), json!({"network": true}));
        let _off = scoped_level(Level::Off);
        assert!(matches!(standing(&plain), Standing::Open(_)));
        let _closed = scoped_level(Level::Offline);
        let reach = |args| match standing(args) {
            Standing::Confined { reach, .. } => Some(reach),
            _ => None,
        };
        if available() {
            assert_eq!(reach(&plain), Some(Reach::Nothing));
            assert_eq!(reach(&network), Some(Reach::Everything));
        } else {
            assert!(matches!(standing(&plain), Standing::Refused(_)));
        }
        let _leaving = scoped_options(Options {
            level: Level::Offline,
            ask_only_to_leave: true,
            ..Options::default()
        });
        if available() {
            let args = json!({"command": "true", "outside_sandbox": true});
            assert_eq!(standing(&args), Standing::Open(None));
        }
    }

    #[test]
    fn the_network_argument_is_declared_only_when_it_means_something() {
        let definitions =
            || vec![json!({"function": {"name": "run_command", "parameters": {"properties": {}}}})];
        for (level, declared) in [
            (Level::Off, false),
            (Level::Workspace, false),
            (Level::Offline, true),
        ] {
            let _level = scoped_level(level);
            let mut defs = definitions();
            advertise_network(&mut defs);
            let found = !defs[0]["function"]["parameters"]["properties"][NETWORK_ARG].is_null();
            assert_eq!(found, declared, "{level:?}");
        }
    }
}
