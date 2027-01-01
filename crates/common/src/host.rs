//! What Lumen takes from the machine it runs on: the user's folders and the installed tools that
//! hold accounts or reach the network, devices and desktop (agent CLIs, `gh`, `ssh`, …).
//!
//! A production build takes all of it as it is: every function here then returns its input. A
//! test build (`test-support`) takes none of it. A folder or a program counts only when it lies
//! in a scratch directory, where tests put their fakes, so no test reads or writes the real home
//! or starts an installed tool, whatever the environment of the test run says. Opt-in tests that
//! exist to drive the real machine set `LUMEN_TEST_REAL_HOST=1`, which turns this off.
//! `scripts/ci/host_guard.sh` enforces the rule for the whole suite.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Whether this process may use the folder or program at `path`.
#[must_use]
pub fn allows(path: &Path) -> bool {
    #[cfg(any(test, feature = "test-support"))]
    return scratch::allows(path);
    #[cfg(not(any(test, feature = "test-support")))]
    {
        let _ = path;
        true
    }
}

/// What to hand `Command::new` for the host tool `name` (a bare name or a path).
///
/// In a test build a tool outside the scratch directories becomes a path that does not exist, so
/// starting it fails the way it does on a machine without the tool.
#[must_use]
pub fn program(name: impl Into<PathBuf>) -> PathBuf {
    let name = name.into();
    #[cfg(any(test, feature = "test-support"))]
    return scratch::program(name);
    #[cfg(not(any(test, feature = "test-support")))]
    name
}

/// The folder the environment variable `name` points to (`XDG_CONFIG_HOME`, `CODEX_HOME`, …).
/// Unset when empty.
#[must_use]
pub fn dir_var(name: &str) -> Option<PathBuf> {
    crate::proc::login_env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| allows(path))
}

/// The user's home directory: `HOME`, else `USERPROFILE` (Windows sets only the latter).
///
/// In a test build an inherited home outside the scratch directories is replaced by an empty one
/// that belongs to this process.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    let home = ["HOME", "USERPROFILE"].into_iter().find_map(dir_var);
    #[cfg(any(test, feature = "test-support"))]
    let home = home.or_else(|| Some(scratch::home()));
    home
}

/// The `HOME` to give a child that would otherwise inherit the real one: none in a production
/// build.
#[must_use]
pub fn child_home() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-support"))]
    return scratch::child_home();
    #[cfg(not(any(test, feature = "test-support")))]
    None
}

/// Keep a child of a test build away from the real home. Production builds change nothing.
pub fn isolate(command: &mut Command) {
    #[cfg(any(test, feature = "test-support"))]
    scratch::isolate(command);
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = command;
}

/// Keep git in a scratch directory of a test build from finding a repository around it: the
/// temporary folder may lie inside a checkout. Production builds change nothing.
pub fn bound_git(command: &mut Command) {
    #[cfg(any(test, feature = "test-support"))]
    scratch::bound_git(command);
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = command;
}

/// Whether git, started in `folder` or below it, looks for a repository in `folder`. In a test
/// build it does not at the top of a scratch directory or above, which [`bound_git`] closes off;
/// in a production build it looks everywhere.
#[must_use]
pub fn git_looks_in(folder: &Path) -> bool {
    #[cfg(any(test, feature = "test-support"))]
    return scratch::git_looks_in(folder);
    #[cfg(not(any(test, feature = "test-support")))]
    {
        let _ = folder;
        true
    }
}

#[cfg(any(test, feature = "test-support"))]
mod scratch {
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::LazyLock;

    /// Parts of the operating system that tests use for real.
    const BASICS: &[&str] = &[
        "bash", "cat", "cmd", "dash", "echo", "env", "false", "git", "printf", "python", "python3",
        "sh", "sleep", "true", "zsh",
    ];

    fn real_host() -> bool {
        crate::proc::login_env::var_os("LUMEN_TEST_REAL_HOST").is_some_and(|value| value == "1")
    }

    static ROOTS: LazyLock<Vec<PathBuf>> = LazyLock::new(|| {
        let temp = std::env::temp_dir();
        let mut roots = vec![PathBuf::from("/tmp"), PathBuf::from("/private/tmp")];
        roots.extend(crate::paths::canonicalize(&temp).ok());
        roots.push(temp);
        roots
    });

    fn inside(path: &Path) -> bool {
        real_host() || ROOTS.iter().any(|root| path.starts_with(root))
    }

    fn basic(path: &Path) -> bool {
        path.file_stem()
            .and_then(OsStr::to_str)
            .is_some_and(|name| BASICS.contains(&name))
    }

    pub(super) fn allows(path: &Path) -> bool {
        inside(path) || (path.is_file() && basic(path))
    }

    pub(super) fn program(name: PathBuf) -> PathBuf {
        let bare = name.parent().is_some_and(|dir| dir.as_os_str().is_empty());
        if real_host() || bare && basic(&name) || !bare && allows(&name) {
            return name;
        }
        let fake = bare
            .then(|| {
                let dirs = crate::proc::login_env::var_os("PATH")?;
                let dirs = std::env::join_paths(std::env::split_paths(&dirs).filter(|d| inside(d)));
                crate::proc::find_on_path(name.to_str()?, &dirs.ok()?)
            })
            .flatten();
        fake.unwrap_or_else(|| {
            std::env::temp_dir()
                .join("lumen-no-host-tool")
                .join(name.file_name().unwrap_or(name.as_os_str()))
        })
    }

    /// Not created here: a test that only reads it leaves nothing behind, and one that writes
    /// into it is reported by the host guard.
    pub(super) fn home() -> PathBuf {
        std::env::temp_dir().join(format!("lumen-test-home-{}", std::process::id()))
    }

    pub(super) fn child_home() -> Option<PathBuf> {
        let inherited =
            crate::proc::login_env::var_os("HOME").is_some_and(|home| inside(Path::new(&home)));
        (!inherited).then(home)
    }

    pub(super) fn git_looks_in(folder: &Path) -> bool {
        real_host() || !ROOTS.iter().any(|root| root == folder)
    }

    pub(super) fn bound_git(command: &mut Command) {
        if !real_host()
            && let Ok(ceilings) = std::env::join_paths(ROOTS.iter())
        {
            command.env("GIT_CEILING_DIRECTORIES", ceilings);
        }
    }

    pub(super) fn isolate(command: &mut Command) {
        // Python otherwise writes its bytecode cache under the home folder. A caller that sets
        // this itself is left alone, so that a test can see what a product build does.
        const NO_CACHE: &str = "PYTHONDONTWRITEBYTECODE";
        if !command.get_envs().any(|(key, _)| key == NO_CACHE) {
            command.env(NO_CACHE, "1");
        }
        if !command.get_envs().any(|(key, _)| key == "HOME")
            && let Some(home) = child_home()
        {
            command.env("HOME", home);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn test_builds_take_only_scratch_tools_and_folders() {
        let fake = std::env::temp_dir().join("bin/gh");
        assert_eq!(program(fake.clone()), fake);
        assert_eq!(program("sh"), PathBuf::from("sh"));
        for name in ["gh", "claude", "ssh", "/usr/bin/ssh", "/usr/bin/security"] {
            let picked = program(name);
            // Never the installed one; a fake in a scratch folder on PATH is fine.
            assert!(
                !picked.exists() || allows(&picked),
                "{name} resolved to {}",
                picked.display()
            );
            assert_eq!(picked.file_name(), Path::new(name).file_name());
        }
        assert!(!allows(Path::new("/usr/bin/ssh")));
        assert!(allows(Path::new("/bin/sh")));
        assert!(home_dir().is_some_and(|home| allows(&home)));
    }

    /// The data folder comes from these variables and from the home folder.
    #[test]
    fn a_test_run_cannot_resolve_the_real_data_folder() {
        let real = std::ffi::OsStr::new("/usr/local/lumen-real");
        let variables = [
            "HOME",
            "USERPROFILE",
            "LUMEN_HOME",
            "XDG_DATA_HOME",
            "APPDATA",
        ];
        if crate::testutil::rerun_with_env(
            module_path!(),
            "a_test_run_cannot_resolve_the_real_data_folder",
            &variables.map(|name| (name, real)),
        ) {
            return;
        }
        for name in &variables[2..] {
            assert_eq!(dir_var(name), None, "{name}");
        }
        assert!(home_dir().is_some_and(|home| allows(&home)));
    }

    #[test]
    fn git_in_a_test_build_does_not_look_above_a_scratch_directory() {
        let dir = crate::testutil::TestDir::new("ceiling");
        assert!(git_looks_in(&dir));
        for root in [std::env::temp_dir(), PathBuf::from("/tmp")] {
            assert!(!git_looks_in(&root), "{}", root.display());
        }
    }

    #[test]
    fn a_child_keeps_a_home_the_caller_chose() {
        let mut command = crate::proc::command("sh");
        command.env("HOME", "/chosen");
        isolate(&mut command);
        assert!(
            command
                .get_envs()
                .any(|(key, value)| key == "HOME" && value == Some("/chosen".as_ref()))
        );
    }
}
