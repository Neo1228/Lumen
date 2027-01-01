//! Running an agent's command under the sandbox level the user chose
//! ([`lumen_common::sandbox`]).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::types::Reach;
use lumen_common::sandbox::{self, Level, Options, Policy, Proxy};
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
        Level::Offline if !network_granted => Some(
            "[command sandbox: network is off, writes are limited to the workspace and temporary \
             folders, and credentials are hidden. If the command needs the network, call \
             run_command again with \"network\": true; the user is asked first.]",
        ),
        Level::Workspace | Level::Offline => Some(
            "[command sandbox: writes are limited to the workspace and temporary folders, and \
             credentials are hidden]",
        ),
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

/// `program args` confined to the workspace `root` at `level`, with the temporary folder the
/// command must be given as `TMPDIR`. `shared` are folders of Lumen's the command works with.
/// Of the secret files of this process it reads only those in `secrets`, its own.
///
/// The level must not be [`Level::Off`].
///
/// # Errors
///
/// The level cannot be enforced; the command must not run.
pub(crate) fn confined(
    root: &Path,
    program: &OsStr,
    args: &[OsString],
    level: Level,
    network: Network<'_>,
    shared: &[PathBuf],
    secrets: Option<&Path>,
) -> Result<(Command, PathBuf), String> {
    let (granted, proxy) = match network {
        Network::Closed => (false, None),
        Network::Granted => (true, None),
        Network::Hosts(proxy) => (false, Some(proxy)),
    };
    let home = lumen_common::host::home_dir()
        .ok_or_else(|| sandbox::refusal("the home folder is unknown"))?;
    let network = level != Level::Offline || granted;
    let mut policy = Policy::new(
        root,
        &home,
        &crate::config::lumen_data_dir(),
        shared,
        network,
    )?;
    policy.seal(&sandbox::secret_root()?, secrets);
    policy.proxy = proxy.map(Proxy::port);
    policy.guard_later_run = asks_only_to_leave();
    let confined = match proxy {
        // Set inside the sandbox, after whatever environment the caller gives the command.
        Some(proxy) => {
            let mut through: Vec<OsString> =
                proxy.variables().into_iter().map(OsString::from).collect();
            through.push(program.to_owned());
            through.extend_from_slice(args);
            sandbox::confine("/usr/bin/env".as_ref(), &through, &policy)?
        }
        None => sandbox::confine(program, args, &policy)?,
    };
    let mut command = lumen_common::proc::confined_command(confined.program)?;
    command.args(confined.args);
    Ok((command, policy.tmpdir))
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;
    use crate::native::approval::request_approval;
    use crate::native::fs_tools::ToolOutcome;
    use crate::native::shell::tool_run_command;
    use crate::types::{ApprovalDecision, ApprovalHook, HarnessMode};
    #[cfg(target_os = "macos")]
    use lumen_common::sandbox::scoped_options;
    use lumen_common::sandbox::{Support, scoped_level};
    use lumen_common::testutil::TestDir;
    use std::sync::{Arc, Mutex};

    fn available() -> bool {
        match sandbox::support() {
            Support::Unavailable(reason) => {
                assert_ne!(
                    std::env::consts::OS,
                    "macos",
                    "macOS must enforce: {reason}"
                );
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

    #[cfg(target_os = "macos")]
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
