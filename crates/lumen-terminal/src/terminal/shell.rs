//! Default shell resolution.
//!
//! Apps started from Finder/the Dock usually have no `$SHELL`, so a bare `$SHELL` lookup lands in
//! `/bin/sh` (`sh-3.2$`). Rules, first match wins:
//! 1. `$SHELL`, when it names an existing file;
//! 2. the account's login shell (macOS `dscl`, Linux `/etc/passwd`), when that file exists;
//! 3. macOS: `/bin/zsh`; elsewhere `/bin/bash`, each only if present;
//! 4. `/bin/sh` (Windows: `$COMSPEC`, else `powershell.exe`).
//!
//! On macOS the shell is started as a login shell (`-l`), as Terminal.app does, so Finder-launched
//! windows still get the user's profile and `PATH`.

use std::path::Path;

/// The program to run and whether to pass `-l`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellChoice {
    pub program: String,
    pub login: bool,
}

/// Pure resolution over already-gathered facts; `exists` reports whether a path is a file.
pub fn resolve_shell(
    env_shell: Option<&str>,
    account_shell: Option<&str>,
    macos: bool,
    exists: &dyn Fn(&str) -> bool,
) -> ShellChoice {
    let usable = |candidate: Option<&str>| {
        candidate
            .map(str::trim)
            .filter(|path| !path.is_empty() && exists(path))
            .map(str::to_owned)
    };
    let program = usable(env_shell)
        .or_else(|| usable(account_shell))
        .or_else(|| usable(Some(if macos { "/bin/zsh" } else { "/bin/bash" })))
        .unwrap_or_else(|| "/bin/sh".to_owned());
    ShellChoice {
        program,
        login: macos,
    }
}

/// The shell for a new terminal on this machine.
pub fn default_shell() -> ShellChoice {
    if cfg!(windows) {
        let program = lumen_core::proc::login_env::var("COMSPEC")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "powershell.exe".to_owned());
        return ShellChoice {
            program,
            login: false,
        };
    }
    let env_shell = lumen_core::proc::login_env::var("SHELL").ok();
    let account = account_shell();
    resolve_shell(
        env_shell.as_deref(),
        account.as_deref(),
        cfg!(target_os = "macos"),
        &|path| Path::new(path).is_file() && lumen_core::host::allows(Path::new(path)),
    )
}

fn user_name() -> Option<String> {
    lumen_core::proc::login_env::var("USER")
        .ok()
        .or_else(|| lumen_core::proc::login_env::var("LOGNAME").ok())
        .filter(|name| !name.trim().is_empty())
        .or_else(|| {
            let out = lumen_core::proc::command("id").arg("-un").output().ok()?;
            let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            (!name.is_empty()).then_some(name)
        })
}

#[cfg(target_os = "macos")]
fn account_shell() -> Option<String> {
    let user = user_name()?;
    let out = lumen_core::proc::command("dscl")
        .args([".", "-read", &format!("/Users/{user}"), "UserShell"])
        .output()
        .ok()?;
    parse_dscl_shell(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(target_os = "macos"))]
fn account_shell() -> Option<String> {
    let user = user_name()?;
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    parse_passwd_shell(&passwd, &user)
}

/// `UserShell: /bin/zsh` from `dscl . -read /Users/<name> UserShell`.
#[cfg_attr(
    not(target_os = "macos"),
    allow(
        dead_code,
        reason = "only the macOS account lookup and the tests call this"
    )
)]
fn parse_dscl_shell(output: &str) -> Option<String> {
    output
        .lines()
        .find_map(|line| line.strip_prefix("UserShell:"))
        .map(|shell| shell.trim().to_owned())
        .filter(|shell| !shell.is_empty())
}

/// The shell field (last) of `/etc/passwd`'s line for `user`.
#[cfg_attr(
    target_os = "macos",
    allow(
        dead_code,
        reason = "only the non-macOS fallback and the tests read /etc/passwd"
    )
)]
fn parse_passwd_shell(passwd: &str, user: &str) -> Option<String> {
    passwd.lines().find_map(|line| {
        let mut fields = line.split(':');
        (fields.next()? == user)
            .then(|| fields.next_back().map(str::to_owned))
            .flatten()
            .filter(|shell| !shell.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn present(paths: &'static [&'static str]) -> impl Fn(&str) -> bool {
        move |path| paths.contains(&path)
    }

    #[test]
    fn env_shell_wins_when_it_exists() {
        let choice = resolve_shell(
            Some("/opt/homebrew/bin/fish"),
            Some("/bin/zsh"),
            true,
            &present(&["/opt/homebrew/bin/fish", "/bin/zsh"]),
        );
        assert_eq!(choice.program, "/opt/homebrew/bin/fish");
        assert!(choice.login);
    }

    #[test]
    fn missing_env_shell_uses_the_account_shell_then_platform_default() {
        let exists = present(&["/bin/zsh", "/bin/bash", "/bin/sh"]);
        assert_eq!(
            resolve_shell(None, Some("/bin/zsh"), true, &exists).program,
            "/bin/zsh"
        );
        assert_eq!(
            resolve_shell(Some("/gone/fish"), Some("/gone/x"), true, &exists).program,
            "/bin/zsh"
        );
        let linux = resolve_shell(Some(""), None, false, &exists);
        assert_eq!((linux.program.as_str(), linux.login), ("/bin/bash", false));
        let bare = resolve_shell(None, None, false, &present(&[]));
        assert_eq!(bare.program, "/bin/sh");
    }

    #[test]
    fn account_shell_parsers() {
        assert_eq!(
            parse_dscl_shell("UserShell: /bin/zsh\n").as_deref(),
            Some("/bin/zsh")
        );
        assert_eq!(parse_dscl_shell("No such key"), None);
        let passwd = "root:x:0:0:root:/root:/bin/bash\nme:x:1000:1000:Me:/home/me:/usr/bin/fish\n";
        assert_eq!(
            parse_passwd_shell(passwd, "me").as_deref(),
            Some("/usr/bin/fish")
        );
        assert_eq!(parse_passwd_shell(passwd, "nobody"), None);
    }
}
