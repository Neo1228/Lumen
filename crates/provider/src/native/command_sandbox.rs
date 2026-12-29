//! Running an agent's command under the sandbox level the user chose
//! ([`lumen_common::sandbox`]).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use lumen_common::sandbox::{self, Level, Policy};
use serde_json::{Value, json};

/// The `run_command` argument that asks for the network at [`Level::Offline`].
const NETWORK_ARG: &str = "network";

/// The level in force.
pub(crate) fn level() -> Level {
    sandbox::load_level(&crate::config::lumen_data_dir())
}

/// Whether the call asks to use the network although the sandbox closes it. A person must
/// approve such a call.
pub(super) fn asks_for_network(args: &Value) -> bool {
    args.get(NETWORK_ARG).and_then(Value::as_bool) == Some(true) && level() == Level::Offline
}

/// Declare the network argument while the sandbox closes the network.
pub(super) fn advertise_network(definitions: &mut [Value]) {
    if level() != Level::Offline {
        return;
    }
    for definition in definitions {
        if definition["function"]["name"] == "run_command" {
            definition["function"]["parameters"]["properties"][NETWORK_ARG] = json!({
                "type": "boolean",
                "description": "The network is off for commands. Set true only when this one needs it; the user is asked first."
            });
        }
    }
}

/// What a failed command is told about the sandbox it ran in, so a refusal is not mistaken for
/// a fault of the machine.
pub(super) const fn failure_note(level: Level, network_granted: bool) -> Option<&'static str> {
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
    network_granted: bool,
    shared: &[PathBuf],
    secrets: Option<&Path>,
) -> Result<(Command, PathBuf), String> {
    let home = lumen_common::host::home_dir()
        .ok_or_else(|| sandbox::refusal("the home folder is unknown"))?;
    let network = level != Level::Offline || network_granted;
    let mut policy = Policy::new(
        root,
        &home,
        &crate::config::lumen_data_dir(),
        shared,
        network,
    )?;
    policy.seal(&sandbox::secret_root(), secrets);
    let confined = sandbox::confine(program, args, &policy)?;
    let mut command = lumen_common::proc::command(confined.program);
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
