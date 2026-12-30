//! The injected shell integration against real shells on a PTY. A shell that is not installed
//! is skipped; fish and PowerShell also need `LUMEN_TEST_REAL_HOST=1`.
#![cfg(unix)]

use super::*;
use lumen_common::testutil::{TestDir, temp_dir, wait_for};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, sync_channel};

const PROMPT: &str = "P> ";

/// One shell with a home of its own, asked for the integration.
struct Pane {
    session: TerminalSession,
    dir: TestDir,
}

impl Pane {
    /// Write `files` under a fresh home and start `program`; `ZDOTDIR` is the home's `zdot`
    /// folder when a file goes there.
    fn start(tag: &str, program: &str, args: &[&str], files: &[(&str, &str)]) -> Self {
        let dir = temp_dir(tag);
        let home = dir.join("home");
        std::fs::create_dir_all(home.join("zdot")).unwrap();
        std::fs::create_dir_all(home.join("sub dir")).unwrap();
        for (name, contents) in files {
            let path = home.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let home_text = text(home.clone());
        let scripts = text(dir.join("integration"));
        let config = text(home.join(".config"));
        let data = text(home.join(".local/share"));
        let cache = text(home.join(".cache"));
        let mut env = vec![
            (SHELL_INTEGRATION_ENV, scripts.as_str()),
            ("HOME", home_text.as_str()),
            ("XDG_CONFIG_HOME", config.as_str()),
            ("XDG_DATA_HOME", data.as_str()),
            ("XDG_CACHE_HOME", cache.as_str()),
            ("BASH_SILENCE_DEPRECATION_WARNING", "1"),
            ("POWERSHELL_TELEMETRY_OPTOUT", "1"),
            ("POWERSHELL_UPDATECHECK", "Off"),
        ];
        let zdot = text(home.join("zdot"));
        if files.iter().any(|(name, _)| name.starts_with("zdot/")) {
            env.push(("ZDOTDIR", zdot.as_str()));
        }
        let session = TerminalSession::spawn_with_env(&home, program, args, &env, 30, 100)
            .unwrap_or_else(|err| panic!("cannot spawn {program}: {err}"));
        let mut pane = Self { session, dir };
        pane.wait_prompts(1);
        pane
    }

    /// The screen without the one right-hand prompt a test uses, so a waiting prompt ends it.
    fn screen(&self) -> String {
        self.session.lines().join("\n").replace("[right]", "")
    }

    /// Wait until the screen holds `count` prompts and nothing after the last one.
    fn wait_prompts(&mut self, count: usize) {
        let mut seen = String::new();
        wait_for("the next prompt", || {
            self.session.poll();
            seen = self.screen();
            seen.matches(PROMPT.trim_end()).count() >= count
                && seen.trim_end().ends_with(PROMPT.trim_end())
        });
    }

    fn prompts(&self) -> usize {
        self.screen().matches(PROMPT.trim_end()).count()
    }

    /// Type `line` and wait for the prompt after it.
    fn run(&mut self, line: &str) {
        let next = self.prompts() + 1;
        self.session.write(format!("{line}\r").as_bytes());
        self.wait_prompts(next);
    }

    fn exits(&self) -> Vec<Option<i32>> {
        self.session.commands().iter().map(|c| c.exit).collect()
    }

    fn output(&self) -> String {
        self.session.last_command_output().unwrap_or_default()
    }

    /// The bytes the shell writes from here on.
    fn tap(&self) -> Receiver<Vec<u8>> {
        let (tx, rx) = sync_channel(4096);
        self.session.attach_tap(tx);
        rx
    }

    fn assert_cwd_follows_cd(&mut self) {
        self.run("cd 'sub dir'");
        let want = lumen_core::paths::canonicalize(self.dir.join("home/sub dir")).unwrap();
        let got = self.session.reported_cwd().expect("an OSC 7 report");
        assert_eq!(lumen_core::paths::canonicalize(&got).unwrap(), want);
    }
}

fn count(bytes: &[u8], needle: &str) -> usize {
    bytes
        .windows(needle.len())
        .filter(|window| *window == needle.as_bytes())
        .count()
}

fn installed(name: &str) -> Vec<String> {
    let mut found: Vec<PathBuf> = ["/bin", "/usr/bin"]
        .iter()
        .map(|dir| Path::new(dir).join(name))
        .filter(|path| path.is_file())
        .take(1)
        .collect();
    let path = lumen_core::proc::login_env::var_os("PATH").unwrap_or_default();
    found.extend(lumen_common::proc::find_on_path(name, &path));
    let mut unique = Vec::new();
    for path in found {
        let real = std::fs::canonicalize(&path).unwrap_or(path.clone());
        // A test build runs only the basic tools unless `LUMEN_TEST_REAL_HOST=1`.
        if lumen_core::host::allows(&path) && !unique.iter().any(|(_, held)| *held == real) {
            unique.push((path.to_string_lossy().into_owned(), real));
        }
    }
    unique.into_iter().map(|(path, _)| path).collect()
}

/// Two commands, one failing, then an empty line: marks, exit codes, history and output.
fn assert_commands_are_marked(pane: &mut Pane) {
    pane.run("echo one");
    assert_eq!(pane.output(), "one");
    pane.run("false");
    pane.run("");
    assert_eq!(pane.exits(), [Some(0), Some(1)], "{}", pane.screen());
    assert_eq!(pane.session.command_history(), ["echo one", "false"]);
    assert!(pane.session.prompt_lines().len() >= 4);
}

#[test]
fn zsh_login_reads_the_users_files_and_marks_commands() {
    for zsh in installed("zsh") {
        let mut pane = Pane::start(
            "integration-zsh",
            &zsh,
            &["-l"],
            &[
                ("zdot/.zshenv", "export LZ_ENV=env\n"),
                ("zdot/.zprofile", "export LZ_PROFILE=profile\n"),
                ("zdot/.zshrc", "export LZ_RC=rc\nPS1='P> '\n"),
                ("zdot/.zlogin", "export LZ_LOGIN=login\n"),
            ],
        );
        assert_commands_are_marked(&mut pane);
        pane.run("echo $LZ_ENV $LZ_PROFILE $LZ_RC $LZ_LOGIN");
        assert_eq!(pane.output(), "env profile rc login");
        pane.run("echo ${ZDOTDIR:t} ${HISTFILE:h:t}");
        assert_eq!(pane.output(), "zdot zdot");
        pane.assert_cwd_follows_cd();
    }
}

#[test]
fn zsh_without_zdotdir_stays_without_one() {
    if lumen_core::proc::login_env::var_os("ZDOTDIR").is_some() {
        return;
    }
    for zsh in installed("zsh") {
        let mut pane = Pane::start(
            "integration-zsh-home",
            &zsh,
            &[],
            &[(".zshrc", "PS1='P> '\n")],
        );
        pane.run("echo ${ZDOTDIR-unset} ${LUMEN_SHELL_INTEGRATION_DIR-unset}");
        assert_eq!(pane.output(), "unset unset");
        assert_eq!(pane.exits(), [Some(0)]);
    }
}

#[test]
fn zsh_theme_that_rebuilds_the_prompt_is_still_marked() {
    for zsh in installed("zsh") {
        let mut pane = Pane::start(
            "integration-zsh-theme",
            &zsh,
            &[],
            &[(
                "zdot/.zshrc",
                "theme() { PS1='P> ' }\nprecmd_functions+=(theme)\n",
            )],
        );
        assert_commands_are_marked(&mut pane);
    }
}

/// What the history picker runs again must be what was typed: no right-hand prompt, no
/// continuation prompt, no break where the screen wrapped.
#[test]
fn history_holds_the_command_as_typed() {
    let long = format!("echo {}", "word ".repeat(30).trim_end());
    let shells = installed("zsh")
        .into_iter()
        .map(|zsh| (zsh, "zdot/.zshrc", "PS1='P> '\nRPROMPT='[right]'\n"))
        .chain(
            installed("bash")
                .into_iter()
                .map(|bash| (bash, ".bashrc", "PS1='P> '\nPS2='more> '\n")),
        );
    for (shell, file, rc) in shells {
        let mut pane = Pane::start("integration-typed", &shell, &[], &[(file, rc)]);
        pane.run("echo 'a;b é %'");
        pane.run(&long);
        pane.run("echo one \\\rtwo");
        assert_eq!(
            pane.session.command_history(),
            ["echo 'a;b é %'", long.as_str(), "echo one \\\ntwo"],
            "{shell}: {}",
            pane.screen()
        );
    }
}

#[test]
fn zsh_setup_with_its_own_marks_gets_no_second_set() {
    let in_prompt = "PS1=$'%{\\e]133;A\\a%}P> %{\\e]133;B\\a%}'\n\
         preexec() { print -n '\\e]133;C\\a' }\n\
         precmd() { print -n \"\\e]133;D;$?\\a\" }\n";
    let in_hooks = "PS1='P> '\n\
         preexec() { print -n '\\e]133;C\\a' }\n\
         precmd() { print -n \"\\e]133;D;$?\\a\\e]133;A\\a\" }\n";
    for zsh in installed("zsh") {
        for rc in [in_prompt, in_hooks] {
            let mut pane = Pane::start("integration-zsh-own", &zsh, &[], &[("zdot/.zshrc", rc)]);
            let tap = pane.tap();
            pane.run("echo one");
            pane.run("false");
            let bytes: Vec<u8> = tap.try_iter().flatten().collect();
            assert_eq!(count(&bytes, "\x1b]133;A"), 2, "{rc}");
            assert_eq!(count(&bytes, "\x1b]133;C"), 2, "{rc}");
            assert_eq!(count(&bytes, "\x1b]133;D"), 2, "{rc}");
        }
    }
}

#[test]
fn bash_login_reads_the_profile_and_keeps_the_users_hooks() {
    let profile = "export LB=profile\nPS1='P> '\n\
         PROMPT_COMMAND='user_status=$?'\n\
         trap 'user_trap=ran' DEBUG\n";
    for bash in installed("bash") {
        let mut pane = Pane::start(
            "integration-bash",
            &bash,
            &["-l"],
            &[(".bash_profile", profile)],
        );
        assert_commands_are_marked(&mut pane);
        pane.run("false");
        pane.run("echo $LB $user_status $user_trap ${LUMEN_BASH_LOGIN-clean}");
        assert_eq!(pane.output(), "profile 1 ran clean", "{bash}");
        pane.assert_cwd_follows_cd();
    }
}

#[test]
fn bash_login_exit_and_logout_run_the_logout_file_once_before_the_users_trap() {
    for (bash, leave) in installed("bash")
        .iter()
        .flat_map(|bash| [(bash, "exit\r"), (bash, "logout\r")])
    {
        let mut pane = Pane::start(
            "integration-logout",
            bash,
            &["-l"],
            &[
                (
                    ".bash_profile",
                    "PS1='P> '\ntrap 'echo trap >> ~/left' EXIT\n",
                ),
                (".bash_logout", "echo logout >> ~/left\n"),
            ],
        );
        pane.session.write(leave.as_bytes());
        let left = pane.dir.join("home/left");
        wait_for("the logout file and the trap", || {
            pane.session.poll();
            std::fs::read_to_string(&left).is_ok_and(|text| text == "logout\ntrap\n")
        });
    }
}

#[test]
fn bash_without_login_reads_bashrc() {
    for bash in installed("bash") {
        let mut pane = Pane::start(
            "integration-bashrc",
            &bash,
            &[],
            &[
                (".bashrc", "PS1='P> '\n"),
                (".bash_profile", "PS1='wrong> '\n"),
            ],
        );
        assert_commands_are_marked(&mut pane);
    }
}

#[test]
fn bash_setup_with_its_own_marks_gets_no_second_set() {
    let rc = "PS1='P> '\nmine() { printf '\\033]133;A\\007'; }\nPROMPT_COMMAND=mine\n";
    for bash in installed("bash") {
        let mut pane = Pane::start("integration-bash-own", &bash, &[], &[(".bashrc", rc)]);
        let tap = pane.tap();
        pane.run("echo one");
        pane.run("false");
        let bytes: Vec<u8> = tap.try_iter().flatten().collect();
        assert_eq!(count(&bytes, "\x1b]133;A"), 2, "{bash}");
        assert_eq!(count(&bytes, "\x1b]133;C"), 0, "{bash}");
        assert_eq!(count(&bytes, "\x1b]133;D"), 0, "{bash}");
    }
}

#[test]
fn fish_marks_commands() {
    for fish in installed("fish") {
        let mut pane = Pane::start(
            "integration-fish",
            &fish,
            &["-l"],
            &[(
                ".config/fish/config.fish",
                "function fish_prompt; echo -n 'P> '; end\nset -g fish_greeting\n",
            )],
        );
        assert_commands_are_marked(&mut pane);
        pane.assert_cwd_follows_cd();
    }
}

#[test]
fn powershell_marks_commands() {
    for pwsh in installed("pwsh") {
        let mut pane = Pane::start(
            "integration-pwsh",
            &pwsh,
            &["-NoLogo"],
            &[(
                ".config/powershell/Microsoft.PowerShell_profile.ps1",
                "function prompt { 'P> ' }\n",
            )],
        );
        pane.run("echo one");
        assert_eq!(pane.output(), "one");
        pane.run("/usr/bin/false");
        pane.run("");
        assert_eq!(pane.exits(), [Some(0), Some(1)], "{}", pane.screen());
        assert_eq!(
            pane.session.command_history(),
            ["echo one", "/usr/bin/false"]
        );
        pane.assert_cwd_follows_cd();
    }
}
