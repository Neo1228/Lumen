//! What a child process inherits from Lumen's environment.
//!
//! The user's terminal and agent CLIs need the user's own variables (provider keys, proxies,
//! toolchain settings), so an allowlist there would break working setups: they inherit
//! everything except Lumen's own secrets, as other editors' terminals do.
//!
//! Language servers and formatters keep the same environment, provider keys included: some
//! call a model themselves. Only a helper process of Lumen's own, which runs no user code
//! itself, is cut down to an allowlist.

use std::process::Command;

use super::login_env;

/// Credentials Lumen puts into the processes it starts: a terminal's status-hook token and the
/// password-prompt channel of its `ssh`. A copy inherited from an outer Lumen is stale, so no
/// child gets one it was not handed.
pub const INJECTED_SECRET_VARS: [&str; 2] = ["LUMEN_AGENT_HOOK_TOKEN", "LUMEN_ASKPASS"];

/// Credentials only Lumen itself (or its release scripts) reads. An agent CLI has no use for
/// them. `LUMEN_IPC_TOKEN` is deliberately not listed: it is a scoped token, the `lumen`
/// command an agent runs signs in with it, and without it would use the unrestricted token on
/// disk.
pub const APP_SECRET_VARS: [&str; 3] = [
    "LUMEN_REMOTE_PASSWORD",
    "LUMEN_GITEA_TOKEN",
    "LUMEN_UPDATE_KEY",
];

/// What tells an orchestration agent which run and task it is. A copy inherited from an outer
/// run is not this process's, so only what a launch sets on purpose is passed on.
pub const ORCHESTRATION_VARS: [&str; 8] = [
    "LUMEN_ORCHESTRATION_DATA_DIR",
    "LUMEN_ORCHESTRATION_DEPTH",
    "LUMEN_ORCHESTRATION_DISPATCH_ID",
    "LUMEN_ORCHESTRATION_DISPATCH_PROOF",
    "LUMEN_ORCHESTRATION_ROLE",
    "LUMEN_ORCHESTRATION_RUN_ID",
    "LUMEN_ORCHESTRATION_TASK_ID",
    "LUMEN_ORCHESTRATION_WORKTREE",
];

/// What a helper process of Lumen's own needs to start, find programs and files, and print in
/// the user's locale, on Unix and Windows.
const HELPER_VARS: [&str; 39] = [
    "HOME",
    "PATH",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "LANG",
    "LANGUAGE",
    "TZ",
    "__CF_USER_TEXT_ENCODING",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "TEMP",
    "TMP",
    "USERNAME",
    "USERDOMAIN",
    "COMPUTERNAME",
    "PROCESSOR_ARCHITECTURE",
    "NUMBER_OF_PROCESSORS",
    "RUST_BACKTRACE",
    "RUST_LOG",
    "DO_NOT_TRACK",
    "LUMEN_TELEMETRY_DISABLED",
    "LUMEN_STARTUP_DIAGNOSTICS",
    "LUMEN_TEST_REAL_HOST",
    "LUMEN_LOGIN_ENVIRONMENT",
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
];

/// Keep Lumen's own credentials out of an agent process, a hook or `git`. Everything else it
/// inherits stays, the provider keys and tokens of the user's environment included, as does a
/// variable `command` was explicitly given.
pub fn withhold_lumen_secrets(command: &mut Command) {
    for name in INJECTED_SECRET_VARS
        .into_iter()
        .chain(APP_SECRET_VARS)
        .chain(ORCHESTRATION_VARS)
    {
        let given = command
            .get_envs()
            .any(|(key, value)| key == name && value.is_some());
        if !given {
            command.env_remove(name);
        }
    }
}

fn is_helper_var(name: &str) -> bool {
    // Windows names are case-insensitive (`Path`, `SystemRoot`).
    let same = |known: &&str| {
        if cfg!(windows) {
            known.eq_ignore_ascii_case(name)
        } else {
            *known == name
        }
    };
    name.starts_with("LC_") || HELPER_VARS.iter().any(same)
}

/// Give `command`, a helper process of Lumen's own, only the variables in the allowlist. Call
/// it before adding the command's own variables: it drops those set earlier.
pub fn helper_environment(command: &mut Command) {
    command.env_clear();
    command.envs(login_env::vars_os().filter(|(name, _)| name.to_str().is_some_and(is_helper_var)));
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::super::command;
    use super::*;

    fn removed(command: &Command, name: &str) -> bool {
        command
            .get_envs()
            .any(|(key, value)| key == OsStr::new(name) && value.is_none())
    }

    #[test]
    fn agents_get_no_lumen_credentials_but_keep_provider_keys() {
        let mut command = command("agent");
        command
            .env("ANTHROPIC_API_KEY", "user-key")
            .env("LUMEN_GITEA_TOKEN", "given-on-purpose");
        withhold_lumen_secrets(&mut command);
        for name in [
            "LUMEN_AGENT_HOOK_TOKEN",
            "LUMEN_ASKPASS",
            "LUMEN_REMOTE_PASSWORD",
            "LUMEN_UPDATE_KEY",
        ] {
            assert!(removed(&command, name), "{name}");
        }
        assert!(!removed(&command, "LUMEN_GITEA_TOKEN"), "explicitly given");
        for name in [
            "ANTHROPIC_API_KEY",
            "OPENAI_API_KEY",
            "LUMEN_IPC_TOKEN",
            "PATH",
        ] {
            assert!(!removed(&command, name), "{name} is the user's");
        }
    }

    #[test]
    fn the_helper_allowlist_keeps_locale_and_paths_and_no_secret() {
        for name in ["PATH", "HOME", "LC_CTYPE", "XDG_RUNTIME_DIR"] {
            assert!(is_helper_var(name), "{name}");
        }
        for name in INJECTED_SECRET_VARS
            .into_iter()
            .chain(APP_SECRET_VARS)
            .chain([
                "ANTHROPIC_API_KEY",
                "LUMEN_IPC_TOKEN",
                "GH_TOKEN",
                "SSH_AUTH_SOCK",
                "USER_VAR",
            ])
        {
            assert!(!is_helper_var(name), "{name}");
        }
    }

    /// Real processes: this test starts itself with secrets planted in the environment, and
    /// that copy (standing in for Lumen) starts `env` under each policy.
    #[cfg(unix)]
    #[test]
    fn a_spawned_child_sees_the_users_environment_but_no_lumen_secret() {
        const PROBE: &str = "LUMEN_ENV_POLICY_PROBE";
        if login_env::var_os(PROBE).is_some() {
            let seen = |policy: fn(&mut Command)| {
                let mut child = command("/usr/bin/env");
                policy(&mut child);
                let out = child.output().expect("run env");
                String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .filter_map(|line| line.split_once('=').map(|(name, _)| name.to_owned()))
                    .collect::<std::collections::HashSet<_>>()
            };
            for (policy, user_vars) in [
                (withhold_lumen_secrets as fn(&mut Command), true),
                (helper_environment, false),
            ] {
                let names = seen(policy);
                assert!(
                    names.contains("PATH") && names.contains("HOME"),
                    "{names:?}"
                );
                assert_eq!(names.contains("MY_PROJECT_VAR"), user_vars);
                assert_eq!(names.contains("ANTHROPIC_API_KEY"), user_vars);
                for secret in INJECTED_SECRET_VARS.into_iter().chain(APP_SECRET_VARS) {
                    assert!(!names.contains(secret), "{secret} reached the child");
                }
            }
            return;
        }
        let name = "a_spawned_child_sees_the_users_environment_but_no_lumen_secret";
        let module = module_path!()
            .split_once("::")
            .map_or("", |(_, module)| module);
        let mut outer = command(std::env::current_exe().expect("test binary"));
        outer
            .args([&format!("{module}::{name}"), "--exact"])
            .env(PROBE, "1")
            .env("HOME", std::env::temp_dir())
            .env("MY_PROJECT_VAR", "kept")
            .env("ANTHROPIC_API_KEY", "user-key");
        for secret in INJECTED_SECRET_VARS.into_iter().chain(APP_SECRET_VARS) {
            outer.env(secret, "planted");
        }
        let out = outer.output().expect("run the test binary");
        let report = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && report.contains("1 passed"),
            "{report}{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
