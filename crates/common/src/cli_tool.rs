//! Where the running app's `lumen` command is, so that a command Lumen tells someone to run
//! also runs for them.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The running executable, when it is the `lumen` command itself.
#[must_use]
pub fn binary() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .filter(|exe| exe.file_stem().is_some_and(|stem| stem == "lumen"))
}

/// Whether the login shell finds a `lumen` command.
#[must_use]
pub fn on_login_path() -> bool {
    crate::proc::find_program("lumen").is_some()
}

/// `path` with `dir` after the user's own entries, so that theirs win. `None` when it is
/// already there.
#[must_use]
pub fn path_with(path: &OsStr, dir: &Path) -> Option<OsString> {
    let mut entries: Vec<PathBuf> = std::env::split_paths(path).collect();
    if entries.iter().any(|entry| entry == dir) {
        return None;
    }
    entries.push(dir.to_path_buf());
    std::env::join_paths(entries).ok()
}

/// `text` with every line that starts with `lumen ` naming `binary` in full, quoted.
#[must_use]
pub fn spelled_out(text: &str, binary: &Path) -> String {
    let path = binary.to_string_lossy();
    let quoted = if cfg!(windows) && !path.contains([' ', '&', '(', ')']) {
        // Runs in cmd.exe and PowerShell alike.
        path.into_owned()
    } else if cfg!(windows) {
        format!("\"{path}\"")
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    };
    text.split('\n')
        .map(|line| match line.strip_prefix("lumen ") {
            Some(rest) => format!("{quoted} {rest}"),
            None => line.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `text` as someone can paste it: unchanged when `lumen` is found on the login `PATH`.
#[must_use]
pub fn runnable(text: &str) -> String {
    match binary() {
        Some(binary) if !on_login_path() => spelled_out(text, &binary),
        _ => text.to_owned(),
    }
}

/// Where a link named `lumen` can go without administrator rights: the first folder of `path`
/// below `home`.
#[must_use]
pub fn link_place(path: &OsStr, home: &Path) -> Option<PathBuf> {
    // [`link`] needs a symlink, which Windows gives only to administrators.
    if !cfg!(unix) {
        return None;
    }
    std::env::split_paths(path)
        .find(|dir| {
            dir.starts_with(home)
                && dir != home
                && (!dir.exists()
                    || dir
                        .metadata()
                        .is_ok_and(|meta| meta.is_dir() && !meta.permissions().readonly()))
        })
        .map(|dir| dir.join("lumen"))
}

/// Link `link` to `binary`, creating its folder. Refuses to replace anything.
///
/// # Errors
///
/// The system's reason, or that something is already there.
pub fn link(binary: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        if let Some(dir) = link.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::os::unix::fs::symlink(binary, link)
    }
    #[cfg(not(unix))]
    {
        let _ = (binary, link);
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn a_path_is_quoted_only_when_it_has_to_be() {
        let bare = spelled_out("lumen status", Path::new(r"C:\Apps\lumen.exe"));
        assert_eq!(bare, r"C:\Apps\lumen.exe status");
        let spaced = spelled_out("lumen status", Path::new(r"C:\A b\lumen.exe"));
        assert_eq!(spaced, r#""C:\A b\lumen.exe" status"#);
        assert_eq!(
            link_place(OsStr::new(r"C:\Users\a\bin"), Path::new(r"C:\Users\a")),
            None
        );
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_missing_command_is_spelled_out_and_linked_only_into_the_users_own_path() {
        let text = spelled_out(
            "lumen orchestrate mcp\n# note",
            Path::new("/A b/it's/lumen"),
        );
        assert_eq!(text, "'/A b/it'\\''s/lumen' orchestrate mcp\n# note");
        let path = path_with(OsStr::new("/usr/bin"), Path::new("/app")).expect("added");
        assert_eq!(path, OsStr::new("/usr/bin:/app"));
        assert_eq!(path_with(&path, Path::new("/app")), None);

        let dir = crate::testutil::TestDir::with_prefix("lumen-cli-tool", "link");
        let home = dir.join("home");
        let search =
            std::env::join_paths([Path::new("/usr/bin"), &home.join(".local/bin")]).expect("paths");
        let place = link_place(&search, &home).expect("a folder of the user's");
        assert_eq!(place, home.join(".local/bin/lumen"));
        assert_eq!(
            link_place(OsStr::new("/usr/bin:/usr/local/bin"), &home),
            None
        );
        link(Path::new("/app/lumen"), &place).expect("linked");
        assert_eq!(
            std::fs::read_link(&place).ok().as_deref(),
            Some(Path::new("/app/lumen"))
        );
        assert!(link(Path::new("/other/lumen"), &place).is_err());
    }
}
