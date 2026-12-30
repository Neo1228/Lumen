//! Registering the `lumen://` URL scheme with the operating system.
//!
//! macOS reads the scheme from `Info.plist` and Linux packages from the desktop entry
//! (`x-scheme-handler/lumen`), so only Windows needs a runtime step: the per-user registry keys
//! under `HKCU\Software\Classes\lumen`. Only a packaged desktop launch registers, so a
//! development build never takes over the machine's handler. The commands are plain argument
//! lists run without a shell; a [`Runner`] stands in for the system in tests.

use std::path::Path;
use std::process::Stdio;

const ROOT_KEY: &str = r"HKCU\Software\Classes\lumen";

/// What a registration attempt did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registration {
    /// This platform registers the scheme at install time, or the launch is not a packaged desktop one.
    NotNeeded,
    /// The current user's handler already points at this executable.
    AlreadyRegistered,
    /// The keys were written.
    Registered,
    /// A command failed; the handler is unchanged or partly written.
    Failed,
}

/// Output of one command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub success: bool,
    pub stdout: String,
}

/// Runs a program with arguments (no shell). The real one spawns a process.
pub trait Runner {
    /// Run `program` with `args` and return its result, or why it could not start.
    ///
    /// # Errors
    /// The program could not be started.
    fn run(&mut self, program: &str, args: &[String]) -> Result<Output, String>;
}

impl<F> Runner for F
where
    F: FnMut(&str, &[String]) -> Result<Output, String>,
{
    fn run(&mut self, program: &str, args: &[String]) -> Result<Output, String> {
        self(program, args)
    }
}

/// The system runner: spawns the program with no stdin and captured output.
#[derive(Debug, Default)]
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&mut self, program: &str, args: &[String]) -> Result<Output, String> {
        let output = lumen_common::proc::command(lumen_common::host::program(program))
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|err| format!("could not run {program}: {err}"))?;
        Ok(Output {
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        })
    }
}

/// The `shell\open\command` value: the executable and the link as one argument.
#[must_use]
pub(crate) fn open_command(exe: &Path) -> String {
    format!("\"{}\" \"%1\"", exe.display())
}

/// `reg query` arguments that read the registered open command.
#[must_use]
pub(crate) fn query_args() -> Vec<String> {
    vec![
        "query".to_owned(),
        format!(r"{ROOT_KEY}\shell\open\command"),
        "/ve".to_owned(),
    ]
}

/// The `reg add` argument lists that register `exe` as the `lumen://` handler for the user.
#[must_use]
pub(crate) fn registration_commands(exe: &Path) -> Vec<Vec<String>> {
    let add = |key: String, value: Option<&str>, data: String| {
        let mut args = vec!["add".to_owned(), key];
        match value {
            Some(name) => {
                args.push("/v".to_owned());
                args.push(name.to_owned());
            }
            None => args.push("/ve".to_owned()),
        }
        args.extend(["/d".to_owned(), data, "/f".to_owned()]);
        args
    };
    vec![
        add(ROOT_KEY.to_owned(), None, "URL:Lumen Protocol".to_owned()),
        add(ROOT_KEY.to_owned(), Some("URL Protocol"), String::new()),
        add(
            format!(r"{ROOT_KEY}\DefaultIcon"),
            None,
            format!("\"{}\",0", exe.display()),
        ),
        add(
            format!(r"{ROOT_KEY}\shell\open\command"),
            None,
            open_command(exe),
        ),
    ]
}

/// Whether `exe` looks like an installed build rather than one run from a cargo target folder.
#[must_use]
pub(crate) fn is_packaged_exe(exe: &Path) -> bool {
    !exe.components().any(|part| {
        let part = part.as_os_str().to_string_lossy();
        part == "target" || part == "deps"
    })
}

/// Register the scheme when `platform` (a `std::env::consts::OS` value) needs it.
pub fn register(
    platform: &str,
    packaged: bool,
    desktop_launch: bool,
    exe: &Path,
    runner: &mut dyn Runner,
) -> Registration {
    if platform != "windows" || !packaged || !desktop_launch {
        return Registration::NotNeeded;
    }
    let wanted = open_command(exe);
    if let Ok(found) = runner.run("reg", &query_args())
        && found.success
        && found.stdout.contains(&wanted)
    {
        return Registration::AlreadyRegistered;
    }
    for args in registration_commands(exe) {
        match runner.run("reg", &args) {
            Ok(output) if output.success => {}
            _ => return Registration::Failed,
        }
    }
    Registration::Registered
}

/// Remove the per-user `lumen://` handler on Windows (uninstall/cleanup). Other platforms
/// register the scheme in their package manifest and return [`Registration::NotNeeded`], as does
/// Windows when no handler is registered.
pub fn unregister(platform: &str, runner: &mut dyn Runner) -> Registration {
    if platform != "windows" {
        return Registration::NotNeeded;
    }
    match runner.run("reg", &["query".to_owned(), ROOT_KEY.to_owned()]) {
        Ok(found) if found.success => {}
        Ok(_) => return Registration::NotNeeded,
        Err(_) => return Registration::Failed,
    }
    let delete = ["delete".to_owned(), ROOT_KEY.to_owned(), "/f".to_owned()];
    match runner.run("reg", &delete) {
        Ok(output) if output.success => Registration::Registered,
        _ => Registration::Failed,
    }
}

/// [`register`] for this process: the current platform and executable, the system runner.
pub fn register_current(desktop_launch: bool) -> Registration {
    let Ok(exe) = std::env::current_exe() else {
        return Registration::NotNeeded;
    };
    register(
        std::env::consts::OS,
        is_packaged_exe(&exe),
        desktop_launch,
        &exe,
        &mut SystemRunner,
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[derive(Default)]
    struct Fake {
        calls: Vec<(String, Vec<String>)>,
        registered: Option<String>,
        fail_on: Option<usize>,
    }

    impl Runner for Fake {
        fn run(&mut self, program: &str, args: &[String]) -> Result<Output, String> {
            let index = self.calls.len();
            self.calls.push((program.to_owned(), args.to_vec()));
            if self.fail_on == Some(index) {
                return Ok(Output {
                    success: false,
                    stdout: String::new(),
                });
            }
            let is_query = args.first().map(String::as_str) == Some("query");
            Ok(Output {
                success: !is_query || self.registered.is_some(),
                stdout: if is_query {
                    self.registered.clone().unwrap_or_default()
                } else {
                    String::new()
                },
            })
        }
    }

    fn exe() -> PathBuf {
        PathBuf::from(r"C:\Users\ada\AppData\Local\Programs\Lumen\lumen.exe")
    }

    #[test]
    fn only_a_packaged_windows_desktop_launch_registers() {
        for (platform, packaged, desktop) in [
            ("macos", true, true),
            ("linux", true, true),
            ("windows", false, true),
            ("windows", true, false),
        ] {
            let mut fake = Fake::default();
            assert_eq!(
                register(platform, packaged, desktop, &exe(), &mut fake),
                Registration::NotNeeded
            );
            assert!(fake.calls.is_empty());
        }
    }

    #[test]
    fn registration_writes_the_four_keys_without_a_shell() {
        let mut fake = Fake::default();
        assert_eq!(
            register("windows", true, true, &exe(), &mut fake),
            Registration::Registered
        );
        assert_eq!(fake.calls.len(), 5, "one query and four writes");
        assert!(fake.calls.iter().all(|(program, _)| program == "reg"));
        let command = &fake.calls[4].1;
        assert_eq!(
            command[1],
            r"HKCU\Software\Classes\lumen\shell\open\command"
        );
        assert_eq!(
            command[4],
            r#""C:\Users\ada\AppData\Local\Programs\Lumen\lumen.exe" "%1""#
        );
        assert_eq!(fake.calls[2].1[2..4], ["/v", "URL Protocol"]);
    }

    #[test]
    fn unregister_removes_the_protocol_key_only_on_windows() {
        let mut fake = Fake::default();
        assert_eq!(unregister("macos", &mut fake), Registration::NotNeeded);
        assert!(fake.calls.is_empty());
        let registered = || Fake {
            registered: Some(ROOT_KEY.to_owned()),
            ..Fake::default()
        };
        let mut fake = registered();
        assert_eq!(unregister("windows", &mut fake), Registration::Registered);
        assert_eq!(fake.calls.len(), 2);
        assert!(fake.calls.iter().all(|(program, _)| program == "reg"));
        assert_eq!(fake.calls[1].1, vec!["delete", ROOT_KEY, "/f"]);
    }

    #[test]
    fn unregister_tells_a_missing_key_from_a_refused_delete() {
        let mut fake = Fake::default();
        assert_eq!(unregister("windows", &mut fake), Registration::NotNeeded);
        assert_eq!(fake.calls.len(), 1, "nothing to delete");
        let mut fake = Fake {
            registered: Some(ROOT_KEY.to_owned()),
            fail_on: Some(1),
            ..Fake::default()
        };
        assert_eq!(unregister("windows", &mut fake), Registration::Failed);
    }
}
