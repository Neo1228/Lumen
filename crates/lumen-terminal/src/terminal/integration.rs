//! Shell integration added per spawn: the user's interactive shell reports OSC 133 prompt
//! marks and its OSC 7 working directory, and none of the user's files is edited.
//!
//! A pane asks for it by naming a folder in [`SHELL_INTEGRATION_ENV`]; the scripts are written
//! there and the shell is pointed at them. Every other program, and a shell started to run
//! something (`-c`, a script), is left alone. A new shell is one row in [`SHELLS`].

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use portable_pty::CommandBuilder;

/// Pane variable naming the folder the integration scripts are written to. Without it a shell
/// starts exactly as asked. The shell itself never sees it.
pub const SHELL_INTEGRATION_ENV: &str = "LUMEN_SHELL_INTEGRATION_DIR";

struct Shell {
    /// Program file names, lower case, without extension.
    names: &'static [&'static str],
    /// Arguments that keep the shell interactive; any other argument means it was asked to do
    /// something else.
    flags: &'static [&'static str],
    /// Script files, relative to the integration folder.
    files: &'static [(&'static str, &'static str)],
    /// Point the shell at the scripts in `dir` and return the arguments to start it with.
    inject: fn(&mut CommandBuilder, &Path, &[&str]) -> Vec<OsString>,
}

const UNIX_FLAGS: &[&str] = &["-l", "--login", "-i"];

const SHELLS: &[Shell] = &[
    Shell {
        names: &["zsh"],
        flags: UNIX_FLAGS,
        files: &[
            ("zsh/.zshenv", include_str!("shell_integration/zshenv.zsh")),
            (
                "zsh/lumen-integration",
                include_str!("shell_integration/lumen.zsh"),
            ),
        ],
        inject: zsh,
    },
    Shell {
        names: &["bash"],
        flags: UNIX_FLAGS,
        files: &[("lumen.bash", include_str!("shell_integration/lumen.bash"))],
        inject: bash,
    },
    Shell {
        names: &["fish"],
        flags: &["-l", "--login", "-i", "--interactive"],
        files: &[(
            "fish/vendor_conf.d/lumen-shell-integration.fish",
            include_str!("shell_integration/lumen.fish"),
        )],
        inject: fish,
    },
    Shell {
        names: &["pwsh", "powershell"],
        flags: &["-l", "-login", "-nologo"],
        files: &[("lumen.ps1", include_str!("shell_integration/lumen.ps1"))],
        inject: powershell,
    },
];

/// The arguments to start `program` with, after adding the integration to `cmd` when the pane
/// asks for it and `program args` is an interactive shell. A folder that cannot be written
/// leaves the shell as asked.
pub(super) fn prepare(
    cmd: &mut CommandBuilder,
    program: &str,
    args: &[&str],
    env: &[(&str, &str)],
) -> Vec<OsString> {
    let plain = || args.iter().map(OsString::from).collect();
    cmd.env_remove(SHELL_INTEGRATION_ENV);
    let Some(dir) = env
        .iter()
        .rev()
        .find(|(name, _)| *name == SHELL_INTEGRATION_ENV)
        .map(|(_, dir)| Path::new(dir))
        .filter(|dir| !dir.as_os_str().is_empty())
    else {
        return plain();
    };
    let Some(shell) = shell_for(program, args) else {
        return plain();
    };
    // The shell may change directory before it reads the last script.
    let Ok(dir) = std::path::absolute(dir) else {
        return plain();
    };
    if write_scripts(&dir, shell.files).is_err() {
        return plain();
    }
    (shell.inject)(cmd, &dir, args)
}

fn shell_for(program: &str, args: &[&str]) -> Option<&'static Shell> {
    let name = Path::new(program)
        .file_stem()?
        .to_str()?
        .to_ascii_lowercase();
    let shell = SHELLS.iter().find(|s| s.names.contains(&name.as_str()))?;
    if cfg!(windows) && name == "bash" && !reads_windows_paths(program) {
        return None;
    }
    args.iter()
        .all(|arg| shell.flags.contains(&arg.to_ascii_lowercase().as_str()))
        .then_some(shell)
}

/// Whether this Windows `bash.exe` can read a script by its Windows path: Git Bash and MSYS2
/// can. The WSL launchers (`System32`, `WindowsApps`) and a bare name, which finds them, cannot,
/// and `--init-file` there would replace the user's `.bashrc` with nothing.
fn reads_windows_paths(program: &str) -> bool {
    let parts: Vec<String> = program
        .split(['/', '\\'])
        .map(str::to_ascii_lowercase)
        .collect();
    let [folders @ .., bin, _file] = parts.as_slice() else {
        return false;
    };
    bin == "bin"
        && folders
            .iter()
            .any(|part| part == "git" || part == "portablegit" || part.starts_with("msys"))
}

/// Write the scripts that are missing or differ, in an owner-only folder.
fn write_scripts(dir: &Path, files: &[(&str, &str)]) -> std::io::Result<()> {
    for (name, contents) in files {
        let path = dir.join(name);
        if std::fs::read(&path).is_ok_and(|held| held == contents.as_bytes()) {
            continue;
        }
        if let Some(parent) = path.parent() {
            lumen_core::fsutil::ensure_private_dir(parent)?;
        }
        lumen_core::fsutil::write_private(&path, contents)?;
    }
    Ok(())
}

/// zsh reads `.zshenv` from `ZDOTDIR` first; ours puts the user's value back and carries on
/// with the user's files, so login and interactive startup stay as they were.
fn zsh(cmd: &mut CommandBuilder, dir: &Path, args: &[&str]) -> Vec<OsString> {
    const KEPT: &str = "LUMEN_ZSH_ZDOTDIR";
    let shim = dir.join("zsh");
    match cmd.get_env("ZDOTDIR").map(OsStr::to_os_string) {
        // Inherited from a shell that never got as far as restoring it.
        Some(current) if Path::new(&current) == shim => {}
        Some(current) => cmd.env(KEPT, current),
        None => cmd.env_remove(KEPT),
    }
    cmd.env("ZDOTDIR", shim);
    args.iter().map(OsString::from).collect()
}

/// bash ignores `--init-file` in a login shell, so it is started without `-l` and the script
/// reads the login files itself.
fn bash(cmd: &mut CommandBuilder, dir: &Path, args: &[&str]) -> Vec<OsString> {
    if args.iter().any(|arg| matches!(*arg, "-l" | "--login")) {
        cmd.env("LUMEN_BASH_LOGIN", "1");
    } else {
        cmd.env_remove("LUMEN_BASH_LOGIN");
    }
    let script = dir.join("lumen.bash").into_os_string();
    // Git Bash takes `C:/...`; a backslash is an escape to some of its path handling.
    #[cfg(windows)]
    let script = OsString::from(script.to_string_lossy().replace('\\', "/"));
    vec!["--init-file".into(), script]
}

/// fish loads `vendor_conf.d` from every folder in `XDG_DATA_DIRS`; the script takes ours out
/// again.
fn fish(cmd: &mut CommandBuilder, dir: &Path, args: &[&str]) -> Vec<OsString> {
    let mut dirs = vec![dir.to_path_buf()];
    let held = cmd
        .get_env("XDG_DATA_DIRS")
        .filter(|value| !value.is_empty())
        .map_or_else(
            || OsString::from("/usr/local/share:/usr/share"),
            OsStr::to_os_string,
        );
    dirs.extend(std::env::split_paths(&held).filter(|entry| entry != dir));
    if let Ok(joined) = std::env::join_paths(dirs) {
        cmd.env("XDG_DATA_DIRS", joined);
        cmd.env("LUMEN_FISH_XDG_DIR", dir);
    }
    args.iter().map(OsString::from).collect()
}

/// PowerShell loads the profiles first, then runs the command. A script execution policy that
/// forbids the file leaves the shell without marks and without an error.
fn powershell(_: &mut CommandBuilder, dir: &Path, args: &[&str]) -> Vec<OsString> {
    let script: PathBuf = dir.join("lumen.ps1");
    let quoted = script.to_string_lossy().replace('\'', "''");
    let mut out: Vec<OsString> = args.iter().map(OsString::from).collect();
    out.extend([
        "-NoExit".into(),
        "-Command".into(),
        format!("try {{ . '{quoted}' }} catch {{}}").into(),
    ]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::temp_dir;

    fn args_for(program: &str, args: &[&str], dir: Option<&Path>) -> Vec<String> {
        #[expect(clippy::disallowed_methods, reason = "a builder that is never spawned")]
        let mut cmd = CommandBuilder::new(program);
        let dir = dir.map(|dir| dir.to_string_lossy().into_owned());
        let env: Vec<(&str, &str)> = dir
            .iter()
            .map(|dir| (SHELL_INTEGRATION_ENV, dir.as_str()))
            .collect();
        prepare(&mut cmd, program, args, &env)
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn only_an_interactive_shell_that_asks_is_changed() {
        let dir = temp_dir("integration-gate");
        for (program, args) in [
            ("/bin/bash", &["-c", "true"][..]),
            ("/bin/bash", &["script.sh"]),
            ("/bin/zsh", &["-f"]),
            ("/usr/bin/pwsh", &["-File", "x.ps1"]),
            ("sh", &["-l"]),
            ("/usr/bin/git", &[]),
        ] {
            assert_eq!(args_for(program, args, Some(&dir)), args, "{program}");
        }
        assert_eq!(args_for("/bin/bash", &["-l"], None), ["-l"]);
        assert!(std::fs::read_dir(&*dir).unwrap().next().is_none());

        let script = dir.join("lumen.bash").to_string_lossy().into_owned();
        let (bash, script) = if cfg!(windows) {
            (
                r"C:\Program Files\Git\bin\bash.exe",
                script.replace('\\', "/"),
            )
        } else {
            ("/opt/homebrew/bin/bash", script)
        };
        assert_eq!(
            args_for(bash, &["-l"], Some(&dir)),
            ["--init-file", script.as_str()]
        );
    }

    #[test]
    fn only_git_and_msys_bash_read_a_windows_script_path() {
        for bash in [
            r"C:\Program Files\Git\bin\bash.exe",
            r"C:\Program Files\Git\usr\bin\bash.exe",
            r"D:\PortableGit\bin\bash.exe",
            r"C:\msys64\usr\bin\bash.exe",
            "C:/Users/me/scoop/apps/git/current/bin/bash.exe",
        ] {
            assert!(reads_windows_paths(bash), "{bash}");
        }
        for bash in [
            r"C:\Windows\System32\bash.exe",
            r"C:\Users\me\AppData\Local\Microsoft\WindowsApps\bash.exe",
            r"C:\cygwin64\bin\bash.exe",
            "bash.exe",
            "bash",
        ] {
            assert!(!reads_windows_paths(bash), "{bash}");
        }
    }

    #[test]
    fn an_unwritable_folder_leaves_the_shell_alone() {
        let dir = temp_dir("integration-unwritable");
        let file = dir.join("taken");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(args_for("/bin/bash", &["-l"], Some(&file)), ["-l"]);
    }

    #[test]
    fn the_users_zdotdir_is_kept_and_the_folder_variable_is_not_passed_on() {
        let dir = temp_dir("integration-zdotdir");
        let held = dir.to_string_lossy().into_owned();
        #[expect(clippy::disallowed_methods, reason = "a builder that is never spawned")]
        let mut cmd = CommandBuilder::new("zsh");
        cmd.env("ZDOTDIR", "/home/me/.config/zsh");
        cmd.env(SHELL_INTEGRATION_ENV, &held);
        prepare(&mut cmd, "zsh", &[], &[(SHELL_INTEGRATION_ENV, &held)]);
        assert_eq!(
            cmd.get_env("LUMEN_ZSH_ZDOTDIR"),
            Some(OsStr::new("/home/me/.config/zsh"))
        );
        assert_eq!(cmd.get_env("ZDOTDIR"), Some(dir.join("zsh").as_os_str()));
        assert_eq!(cmd.get_env(SHELL_INTEGRATION_ENV), None);
    }
}
