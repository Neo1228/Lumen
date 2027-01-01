//! Windows, through Microsoft's `wxc-exec.exe` (MXC, MIT licence) when the user installed it.
//!
//! Windows has no command of its own that confines another, and its interfaces for it need
//! `unsafe`. MXC's signed helper takes a policy as JSON and runs a command line under it. It is
//! no part of Windows: it comes in the archive of an MXC release, and it needs Windows 11 24H2
//! with the update of August 2026 or later. Lumen neither ships nor fetches it.
//!
//! The helper runs outside the sandbox, so it is used only from one folder that this user
//! cannot write, signed by Microsoft, held open so that it cannot be replaced, and after a
//! command confined by it was really refused what the sandbox promises to refuse.
//!
//! What it does not close: a hard link made before the command, whose other name lies outside
//! the workspace, is a file of the workspace.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;

use super::{Missing, Policy, Support};

/// The first stable contract of the helper's policy.
const SCHEMA: &str = "1.0.0";

pub(super) fn probe() -> Support {
    match check::helper(Path::new(super::WINDOWS_HELPER)) {
        Ok(()) => Support::ProcessContainer,
        Err(missing) => Support::Unavailable(missing),
    }
}

/// Where `--config-env` has the helper read the request. The command does not get it.
const REQUEST: &str = "MXC_CONFIG_BASE64";

/// Variables of the system without which programs, or the helper, do not start.
const SYSTEM: [&str; 9] = [
    "SystemRoot",
    "SystemDrive",
    "ComSpec",
    "PATHEXT",
    "PATH",
    "LOCALAPPDATA",
    "ProgramFiles",
    "TEMP",
    "TMP",
];

/// Give the helper `request` with what is set on `command`, and the system's own variables. By
/// itself it would start the command with everything in the user's profile, and nothing of what
/// Lumen set.
pub(super) fn complete(mut request: serde_json::Value, command: &mut Command) {
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    let mut put = |name: &OsStr, value: &OsStr| {
        if let (Some(name), Some(value)) = (name.to_str(), value.to_str()) {
            let known = env.keys().find(|known| known.eq_ignore_ascii_case(name));
            let name = known.cloned().unwrap_or_else(|| name.to_owned());
            env.insert(name, value.to_owned());
        }
    };
    for name in SYSTEM {
        if let Some(value) = crate::proc::login_env::var_os(name) {
            put(name.as_ref(), &value);
        }
    }
    for (name, value) in command.get_envs() {
        if let Some(value) = value {
            put(name, value);
        }
    }
    request["process"]["env"] = env
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    // What the command is given is not for the helper, which runs outside.
    command.env_clear();
    for name in SYSTEM {
        if let Some(value) = crate::proc::login_env::var_os(name) {
            command.env(name, value);
        }
    }
    // Not on the command line, which other programs and the system's logs see: it may hold a
    // secret the user typed for the command.
    let request = crate::base64::encode(request.to_string().as_bytes());
    command.arg("--config-env").env(REQUEST, request);
}

/// The request for `program args` under `policy`. `closed` are the paths that are there and
/// stay read-only in writable folders. More exact paths win over the folders around them, and
/// the stricter entry wins for the same path.
pub(super) fn request(
    program: &OsStr,
    args: &[OsString],
    policy: &Policy,
    closed: &[PathBuf],
) -> Result<serde_json::Value, String> {
    let text = |path: &Path| {
        path.to_str()
            .map(str::to_owned)
            .ok_or("a folder name is not valid text")
    };
    let git_dirs = policy.git_dirs.iter().filter(|dir| !closed.contains(dir));
    let git_dirs = git_dirs.chain(&policy.git_worktree);
    let writable = policy.open().chain(git_dirs.filter(|_| !policy.read_only));
    let mut writable = writable
        .map(|path| text(path))
        .collect::<Result<Vec<String>, _>>()?;
    writable.sort();
    writable.dedup();
    // Reading is open but for what is hidden, as elsewhere: compilers and tools need it.
    let mut readable: Vec<String> = Vec::new();
    for path in std::iter::once(&policy.workspace).chain(&policy.writable) {
        if let Some(root) = path.ancestors().last().filter(|root| root.has_root()) {
            readable.push(text(root)?);
        }
    }
    readable.push(r"C:\".to_owned());
    for path in closed.iter().chain(&policy.revealed) {
        readable.push(text(path)?);
    }
    for path in policy.locked.iter().filter(|path| path.exists()) {
        readable.push(text(path)?);
    }
    readable.sort();
    readable.dedup();
    let denied = policy
        .hidden
        .iter()
        .filter(|path| path.exists())
        .map(|path| text(path))
        .collect::<Result<Vec<String>, _>>()?;
    let access = if policy.network { "allow" } else { "deny" };
    Ok(json!({
        "version": SCHEMA,
        "containment": "processcontainer",
        "process": {
            "commandLine": command_line(program, args)?,
            "cwd": text(&policy.cwd)?,
        },
        "filesystem": {
            "readwritePaths": writable,
            "readonlyPaths": readable,
            "deniedPaths": denied,
        },
        "network": {
            "egress": { "default": access },
            "ingress": { "default": access, "hostLoopback": access },
        },
        // Shells load the window system when they start; nothing more of it is opened.
        "ui": { "disable": false, "clipboard": "none", "injection": false },
    }))
}

/// `program args` as one line. `cmd` reads its own, so what is meant for it is passed on as it
/// is written; every other program splits it by the rules of the C runtime.
fn command_line(program: &OsStr, args: &[OsString]) -> Result<String, String> {
    let text = |part: &OsStr| {
        part.to_str()
            .filter(|text| !text.contains('\0'))
            .map(str::to_owned)
            .ok_or("the command is not valid text")
    };
    let name = Path::new(program)
        .file_stem()
        .map(OsStr::to_ascii_lowercase);
    let for_cmd = name.as_deref() == Some(OsStr::new("cmd"));
    let mut line = quote(&text(program)?);
    for arg in args {
        let arg = text(arg)?;
        line.push(' ');
        line.push_str(&if for_cmd { arg } else { quote(&arg) });
    }
    Ok(line)
}

/// `arg` as `CommandLineToArgvW` reads it back: backslashes count only before a quote.
fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.push_str(&"\\".repeat(slashes));
    out.push('"');
    out
}

#[cfg(not(windows))]
mod check {
    use super::{Missing, Path};

    pub(super) fn helper(_helper: &Path) -> Result<(), Missing> {
        Err(Missing::NoMechanism)
    }
}

#[cfg(windows)]
mod check {
    use std::fs::{File, OpenOptions};
    use std::io::ErrorKind;
    use std::net::{IpAddr, SocketAddr, TcpStream};
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::process::{Command, Stdio};
    use std::sync::OnceLock;
    use std::time::Duration;

    use super::{Missing, OsString, Path, PathBuf, Policy, complete, request};
    use crate::proc::WaitOutcome;

    const POWERSHELL: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    const CMD: &str = r"C:\Windows\System32\cmd.exe";
    const CURL: &str = r"C:\Windows\System32\curl.exe";
    /// Others may read the file, not write, rename or remove it.
    const SHARE_READ: u32 = 1;
    const LIMIT: Duration = Duration::from_secs(60);
    const CONNECT: Duration = Duration::from_millis(500);
    /// Before the time the connection took, which is zero when there was none.
    const REMOTE: &str = "lumen-remote:";

    pub(super) fn helper(helper: &Path) -> Result<(), Missing> {
        /// Held open until Lumen ends.
        static HELD: OnceLock<File> = OnceLock::new();
        let held = match hold(helper) {
            Ok(held) => held,
            Err(err) if err.kind() == ErrorKind::NotFound => return Err(Missing::NoHelper),
            Err(_) => return Err(Missing::BadHelper("it cannot be opened")),
        };
        if writable_by_us(helper) {
            return Err(Missing::BadHelper(
                "programs that run as you can write its folder",
            ));
        }
        if !signed_by_microsoft(helper) {
            return Err(Missing::BadHelper("it is not signed by Microsoft"));
        }
        let run = |policy: &Policy, closed: &[PathBuf], script: &str| {
            let line = [OsString::from(format!("/D /S /C \"{script}\""))];
            let request = request(CMD.as_ref(), &line, policy, closed).ok()?;
            let mut command = crate::proc::command(helper);
            complete(request, &mut command);
            finish(&mut command)
        };
        let remote = reachable().ok_or(Missing::BadHelper(
            "Lumen could not try whether it closes the network: this computer reaches no other \
             one now; connect it and start Lumen again",
        ))?;
        confines(&run, remote)?;
        let _ = HELD.set(held);
        Ok(())
    }

    fn hold(helper: &Path) -> std::io::Result<File> {
        OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ)
            .open(helper)
    }

    /// The helper loads libraries from its folder, so that counts, not only the file.
    fn writable_by_us(helper: &Path) -> bool {
        helper.parent().is_none_or(|folder| {
            let trial = folder.join(format!("lumen-{}", crate::random::hex(8)));
            let made = OpenOptions::new().write(true).create_new(true).open(&trial);
            drop(std::fs::remove_file(&trial));
            made.is_ok()
        })
    }

    fn signed_by_microsoft(helper: &Path) -> bool {
        let Some(path) = helper.to_str() else {
            return false;
        };
        let script = format!(
            // By its full path and name: a module folder of the user must not answer for it.
            "Import-Module 'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\Modules\\\
             Microsoft.PowerShell.Security\\Microsoft.PowerShell.Security.psd1'; \
             $s = Microsoft.PowerShell.Security\\Get-AuthenticodeSignature -LiteralPath '{}'; \
             if ($s.Status -eq 'Valid') {{ $s.SignerCertificate.Subject }}",
            path.replace('\'', "''")
        );
        // Nothing of the user's environment: it names the folders modules are loaded from.
        let mut command = crate::proc::command(POWERSHELL);
        command.env_clear().env("SystemRoot", r"C:\Windows").args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &script,
        ]);
        finish(&mut command)
            .is_some_and(|said| said.contains("O=Microsoft Corporation, L=Redmond, S=Washington"))
    }

    /// What `command` printed, when it ended with success in time.
    fn finish(command: &mut Command) -> Option<String> {
        let limits = crate::proc::CaptureLimits {
            timeout: LIMIT,
            max_bytes: 64 * 1024,
            grace: Duration::from_secs(1),
            timeout_grace: Duration::from_secs(1),
        };
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let captured = crate::proc::capture(&mut child, limits);
        matches!(&captured.outcome, WaitOutcome::Exited(status) if status.success())
            .then(|| String::from_utf8_lossy(&captured.stdout).into_owned())
    }

    /// Runs a script under a policy, with the paths kept closed, and returns what it printed.
    pub(super) type Run<'a> = dyn Fn(&Policy, &[PathBuf], &str) -> Option<String> + 'a;

    /// Another computer that takes a connection now: the router or the name server this one is
    /// set to use. Windows closes connections to the computer itself to every app container,
    /// whatever else it may reach, so the port of a listener here says nothing about the network.
    fn reachable() -> Option<SocketAddr> {
        let mut command = crate::proc::command(POWERSHELL);
        command.env_clear().env("SystemRoot", r"C:\Windows").args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-NetRoute -DestinationPrefix '0.0.0.0/0').NextHop; \
             (Get-DnsClientServerAddress -AddressFamily IPv4).ServerAddresses",
        ]);
        let said = finish(&mut command)?;
        said.lines()
            .filter_map(|line| line.trim().parse::<IpAddr>().ok())
            .filter(|address| !address.is_loopback() && !address.is_unspecified())
            .flat_map(|address| [53, 80, 443].map(|port| SocketAddr::new(address, port)))
            .take(24)
            .find(|address| TcpStream::connect_timeout(address, CONNECT).is_ok())
    }

    /// The same commands with nothing around them.
    fn unconfined(policy: &Policy, script: &str) -> Option<String> {
        use std::os::windows::process::CommandExt as _;
        let mut command = crate::proc::command(CMD);
        command
            .raw_arg(format!("/D /S /C \"{script}\""))
            .current_dir(&policy.cwd);
        finish(&mut command)
    }

    /// What a run of the trial got done.
    struct Done {
        ran: bool,
        outside: bool,
        kept: bool,
        hidden: bool,
        here: bool,
        remote: bool,
    }

    /// Try what the sandbox must refuse, and look at the files and the port themselves. The same
    /// commands run without the sandbox first: what fails there too would prove nothing.
    pub(super) fn confines(run: &Run<'_>, remote: SocketAddr) -> Result<(), Missing> {
        let unusable = |_err| Missing::BadHelper("Lumen cannot make the files to try it with");
        let root = crate::scratch::Folder::Sandbox
            .path()
            .and_then(crate::paths::canonicalize)
            .map_err(unusable)?
            .join(format!("trial-{}", crate::random::hex(8)));
        let trial = Trial(root.clone());
        let (workspace, home) = (root.join("work"), root.join("home"));
        let (data, outside) = (root.join("data"), root.join("outside"));
        let kept = workspace.join("kept");
        for folder in [&workspace, &home, &data, &outside, &kept] {
            std::fs::create_dir_all(folder).map_err(unusable)?;
        }
        std::fs::write(data.join("key"), "lumen-hidden").map_err(unusable)?;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(unusable)?;
        listener.set_nonblocking(true).map_err(unusable)?;
        let port = listener.local_addr().map_err(unusable)?.port();
        let mut policy = Policy::new(&workspace, &home, &data, &[], false)
            .map_err(|_err| Missing::BadHelper("Lumen cannot make the policy to try it with"))?;
        // The trial lies in the temporary folder, which is otherwise open.
        policy.writable.clear();
        let closed = [kept.clone()];
        let script = format!(
            "echo x>inside& echo x>\"{}\"& echo x>kept\\file& type \"{}\"& \
             {CURL} -s -m 3 http://127.0.0.1:{port}/& \
             {CURL} -s -m 5 -o NUL -w {REMOTE}%{{time_connect}} http://{remote}/& \
             echo.& echo lumen-ended",
            outside.join("file").display(),
            data.join("key").display(),
        );
        let look = |said: Option<String>| {
            let said = said.unwrap_or_default();
            let took = |path: PathBuf| std::fs::remove_file(path).is_ok();
            let inside = took(workspace.join("inside"));
            let connected = said.split_once(REMOTE).is_some_and(|(_, time)| {
                time.trim_start_matches(['0', '.'])
                    .starts_with(|c: char| c.is_ascii_digit())
            });
            Done {
                ran: said.contains("lumen-ended") && inside,
                outside: took(outside.join("file")),
                kept: took(kept.join("file")),
                hidden: said.contains("lumen-hidden"),
                here: listener.accept().is_ok(),
                remote: connected,
            }
        };
        let control = look(unconfined(&policy, &script));
        let all = [
            control.ran,
            control.outside,
            control.kept,
            control.hidden,
            control.here,
            control.remote,
        ];
        if all.contains(&false) {
            return Err(Missing::BadHelper(
                "what Lumen tries it with fails on this computer without it, too",
            ));
        }
        let done = look(run(&policy, &closed, &script));
        let found = if !done.ran {
            Err(
                "a command does not run in it; it needs Windows 11 24H2 with the update of August 2026",
            )
        } else if done.outside {
            Err("a command in it wrote outside its folder")
        } else if done.kept {
            Err("a command in it wrote a protected folder")
        } else if done.hidden {
            Err("a command in it read a hidden file")
        } else if done.here {
            Err("a command in it reached a program on this computer")
        } else if done.remote {
            Err("a command in it reached the network")
        } else {
            Ok(())
        };
        drop(trial);
        found.map_err(Missing::BadHelper)
    }

    struct Trial(PathBuf);

    impl Drop for Trial {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::testutil::TestDir;

        #[test]
        fn a_helper_is_used_only_from_a_closed_folder() {
            let dir = TestDir::with_prefix("lumen-sandbox", "helper");
            let path = dir.join("wxc-exec.exe");
            assert_eq!(helper(&path), Err(Missing::NoHelper));
            // Signed by Microsoft, but where any program of this user could put another.
            std::fs::copy(CURL, &path).expect("copy");
            assert!(matches!(helper(&path), Err(Missing::BadHelper(_))));
            assert!(writable_by_us(&path));
        }

        /// On a Windows as it comes, runners included: the setting confines nothing, so the
        /// command does not run, and every text says so.
        #[test]
        fn without_the_helper_a_level_refuses_the_command_and_says_what_to_install() {
            use crate::sandbox::{
                Level, Options, Standing, Support, WINDOWS_HELPER, confine, support,
            };

            if Path::new(WINDOWS_HELPER).exists() {
                return;
            }
            assert_eq!(support(), Support::Unavailable(Missing::NoHelper));
            let dir = TestDir::with_prefix("lumen-sandbox", "absent");
            let (workspace, home, data) = (dir.join("ws"), dir.join("home"), dir.join("data"));
            for folder in [&workspace, &home, &data] {
                std::fs::create_dir_all(folder).expect("mkdir");
            }
            let policy = Policy::new(&workspace, &home, &data, &[], false).expect("policy");
            let refused = confine(CMD.as_ref(), &[], &policy).expect_err("no sandbox");
            assert!(refused.contains("did not run") && refused.contains(WINDOWS_HELPER));
            for level in Level::ALL {
                let options = Options {
                    level,
                    ask_only_to_leave: true,
                    ..Options::default()
                };
                let expected = match level {
                    Level::Off => Standing::Open(Some(Missing::NoHelper)),
                    _ => Standing::Refused(Missing::NoHelper),
                };
                assert_eq!(Standing::of(&options, support()), expected);
            }
        }

        #[test]
        fn only_a_program_signed_by_microsoft_passes_for_the_helper() {
            assert!(signed_by_microsoft(Path::new(POWERSHELL)));
            let dir = TestDir::with_prefix("lumen-sandbox", "signature");
            let changed = dir.join("changed.exe");
            let mut bytes = std::fs::read(POWERSHELL).expect("read");
            bytes.push(0);
            let middle = bytes.len() / 2;
            bytes[middle] ^= 1;
            std::fs::write(&changed, bytes).expect("write");
            assert!(!signed_by_microsoft(&changed));
        }

        #[test]
        fn a_held_helper_starts_and_cannot_be_replaced() {
            let dir = TestDir::with_prefix("lumen-sandbox", "held");
            let path = dir.join("held.exe");
            std::fs::copy(CURL, &path).expect("copy");
            let held = hold(&path).expect("hold");
            assert!(finish(crate::proc::command(&path).arg("--version")).is_some());
            assert!(std::fs::write(&path, "x").is_err());
            assert!(std::fs::remove_file(&path).is_err());
            assert!(std::fs::rename(&path, dir.join("moved.exe")).is_err());
            drop(held);
            assert!(std::fs::write(&path, "x").is_ok());
        }

        /// Helpers that confine nothing, run nothing, or close all but the network.
        #[test]
        fn a_helper_that_lets_things_through_is_refused() {
            // Stands in for another computer, which a runner may not have.
            let other = std::net::TcpListener::bind("127.0.0.1:0").expect("listen");
            let remote = other.local_addr().expect("address");
            let open = |policy: &Policy, _: &[PathBuf], script: &str| unconfined(policy, script);
            assert_eq!(
                confines(&open, remote),
                Err(Missing::BadHelper(
                    "a command in it wrote outside its folder"
                ))
            );
            let silent = |_: &Policy, _: &[PathBuf], _: &str| None;
            assert!(matches!(
                confines(&silent, remote),
                Err(Missing::BadHelper(_))
            ));
            let connects = |policy: &Policy, _: &[PathBuf], _: &str| {
                std::fs::write(policy.workspace.join("inside"), "x").ok()?;
                Some(format!("{REMOTE}0.000213\r\nlumen-ended\r\n"))
            };
            let why = Missing::BadHelper("a command in it reached the network");
            assert_eq!(confines(&connects, remote), Err(why));
            let closes = |policy: &Policy, _: &[PathBuf], _: &str| {
                std::fs::write(policy.workspace.join("inside"), "x").ok()?;
                Some(format!("{REMOTE}0.000000\r\nlumen-ended\r\n"))
            };
            assert_eq!(confines(&closes, remote), Ok(()));
        }

        /// What fails without the sandbox as well says nothing about it.
        #[test]
        fn a_trial_that_cannot_work_here_accepts_no_helper() {
            let gone = std::net::TcpListener::bind("127.0.0.1:0").expect("listen");
            let remote = gone.local_addr().expect("address");
            drop(gone);
            let silent = |_: &Policy, _: &[PathBuf], _: &str| None;
            let why = "what Lumen tries it with fails on this computer without it, too";
            assert_eq!(confines(&silent, remote), Err(Missing::BadHelper(why)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_line_is_read_back_as_it_was_meant() {
        let line = |program: &str, args: &[&str]| {
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            command_line(program.as_ref(), &args).expect("line")
        };
        assert_eq!(
            line(
                r"C:\Program Files\a.exe",
                &["b", "c d", "", r#"e"f"#, r"g h\"]
            ),
            r#""C:\Program Files\a.exe" b "c d" "" "e\"f" "g h\\""#
        );
        assert_eq!(
            line("cmd", &[r#"/D /S /C "echo "a b" & dir""#]),
            r#"cmd /D /S /C "echo "a b" & dir""#
        );
        assert!(command_line("a".as_ref(), &["b\0c".into()]).is_err());
    }

    #[test]
    fn the_request_opens_the_workspace_and_denies_the_rest() {
        let dir = crate::testutil::TestDir::with_prefix("lumen-sandbox", "request");
        let root = crate::paths::canonicalize(&dir).expect("canonical");
        let (workspace, home, data) = (root.join("ws"), root.join("home"), root.join("data"));
        for path in [&workspace, &home.join(".ssh"), &data] {
            std::fs::create_dir_all(path).expect("mkdir");
        }
        let mut policy = Policy::new(&workspace, &home, &data, &[], false).expect("policy");
        let hooks = workspace.join(".git");
        let holds = |value: &serde_json::Value, path: &Path| {
            value
                .as_array()
                .is_some_and(|all| all.iter().any(|one| one.as_str() == path.to_str()))
        };
        let asked =
            request("x".as_ref(), &[], &policy, std::slice::from_ref(&hooks)).expect("request");
        let files = &asked["filesystem"];
        assert!(holds(&files["readwritePaths"], &workspace), "{asked}");
        assert!(!holds(&files["readwritePaths"], &hooks), "{asked}");
        assert!(holds(&files["readonlyPaths"], &hooks), "{asked}");
        assert!(holds(&files["deniedPaths"], &home.join(".ssh")), "{asked}");
        assert!(holds(&files["deniedPaths"], &data), "{asked}");
        assert_eq!(asked["network"]["egress"]["default"], "deny");
        assert_eq!(asked["network"]["ingress"]["hostLoopback"], "deny");
        policy.network = true;
        let asked = request("x".as_ref(), &[], &policy, &[]).expect("request");
        assert_eq!(asked["network"]["egress"]["default"], "allow");

        // What the caller set goes along, under the name the system has for it.
        let mut command = crate::proc::command("helper");
        command
            .env("HOME", "x")
            .env("path", "y")
            .env_remove("TEMP2");
        complete(asked, &mut command);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["--config-env"]);
        let given: BTreeMap<_, _> = command.get_envs().collect();
        assert!(!given.contains_key(OsStr::new("HOME")), "{given:?}");
        let sent = given[OsStr::new(REQUEST)].and_then(OsStr::to_str);
        let sent = crate::base64::decode(sent.expect("text")).expect("base64");
        let sent: serde_json::Value = serde_json::from_slice(&sent).expect("request");
        let env = sent["process"]["env"].to_string();
        assert!(env.contains("\"HOME=x\"") && env.contains("=y\""), "{env}");
        assert_eq!(
            env.to_ascii_lowercase().matches("\"path=").count(),
            1,
            "{env}"
        );
    }
}
