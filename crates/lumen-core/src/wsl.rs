//! Windows Subsystem for Linux paths and launch plans, as pure functions: translating between
//! `C:\dir` / `\\wsl.localhost\<distro>\dir` and `/mnt/c/dir` / `/dir`, reading the distro list
//! `wsl.exe` prints, and building the argument list that runs a program inside a distro. Nothing
//! here touches the machine, so every rule is tested on any platform.

use std::path::{Component, Path};

/// Host names Windows serves a distro's files under.
const UNC_HOSTS: [&str; 2] = ["wsl.localhost", "wsl$"];

/// The distro and Linux path a `\\wsl.localhost\<distro>\...` (or `\\wsl$\...`) path names.
/// Forward slashes are accepted too. The distro name is compared exactly as written.
#[must_use]
pub fn parse_unc(path: &str) -> Option<(String, String)> {
    let normalised = path.replace('/', "\\");
    let rest = normalised.strip_prefix("\\\\")?;
    let mut parts = rest.split('\\');
    let host = parts.next()?;
    if !UNC_HOSTS
        .iter()
        .any(|known| host.eq_ignore_ascii_case(known))
    {
        return None;
    }
    let distro = parts.next().filter(|name| !name.is_empty())?;
    let segments: Vec<&str> = parts.filter(|segment| !segment.is_empty()).collect();
    if segments.contains(&"..") || segments.iter().any(|s| s.contains('\0')) {
        return None;
    }
    let linux = if segments.is_empty() {
        "/".to_owned()
    } else {
        format!("/{}", segments.join("/"))
    };
    Some((distro.to_owned(), linux))
}

/// The drive letter (lower-case) and the remaining path of a `C:\dir\file` path.
fn split_drive(path: &str) -> Option<(char, &str)> {
    let mut chars = path.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    if chars.next() != Some(':') {
        return None;
    }
    let rest = &path[2..];
    // `C:foo` is relative to the drive's current directory: not a path this can place.
    if !rest.is_empty() && !rest.starts_with(['\\', '/']) {
        return None;
    }
    Some((letter.to_ascii_lowercase(), rest))
}

/// The Linux path a Windows path has inside WSL: `C:\a\b` becomes `/mnt/c/a/b`, a
/// `\\wsl.localhost\<distro>\a` path becomes `/a`. `None` for relative paths, other UNC shares and
/// paths with `..` segments.
#[must_use]
pub fn windows_to_linux(path: &str) -> Option<String> {
    let path = path.trim();
    if let Some((_, linux)) = parse_unc(path) {
        return Some(linux);
    }
    let (drive, rest) = split_drive(path)?;
    let segments: Vec<&str> = rest
        .split(['\\', '/'])
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.contains(&"..") || segments.iter().any(|s| s.contains('\0')) {
        return None;
    }
    if segments.is_empty() {
        Some(format!("/mnt/{drive}"))
    } else {
        Some(format!("/mnt/{drive}/{}", segments.join("/")))
    }
}

/// The Windows path of a Linux path in `distro`: `/mnt/c/a` becomes `C:\a`, anything else
/// `\\wsl.localhost\<distro>\...`. `None` for relative paths and `..` segments.
#[must_use]
pub fn linux_to_windows(path: &str, distro: &str) -> Option<String> {
    let rest = path.trim().strip_prefix('/')?;
    let segments: Vec<&str> = rest
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.contains(&"..") || segments.iter().any(|s| s.contains('\0')) {
        return None;
    }
    if segments.first() == Some(&"mnt")
        && let Some(letter) = segments
            .get(1)
            .filter(|drive| drive.len() == 1 && drive.chars().all(|c| c.is_ascii_alphabetic()))
    {
        let drive = letter.to_ascii_uppercase();
        return Some(if segments.len() == 2 {
            format!("{drive}:\\")
        } else {
            format!("{drive}:\\{}", segments[2..].join("\\"))
        });
    }
    if distro.is_empty() || distro.contains(['\\', '/', '\0']) {
        return None;
    }
    Some(if segments.is_empty() {
        format!("\\\\wsl.localhost\\{distro}\\")
    } else {
        format!("\\\\wsl.localhost\\{distro}\\{}", segments.join("\\"))
    })
}

/// Whether `path` is a Linux-side path of a distro (a `\\wsl.localhost\...` UNC path).
#[must_use]
pub fn is_wsl_path(path: &str) -> bool {
    parse_unc(path.trim()).is_some()
}

/// Decode what `wsl.exe` prints for `-l -q`: UTF-16 little endian (with or without a byte-order
/// mark), or already UTF-8 when it was captured through a converter.
#[must_use]
pub fn decode_output(bytes: &[u8]) -> String {
    let utf16 = bytes.starts_with(&[0xFF, 0xFE])
        || (bytes.len() >= 2 && bytes.iter().skip(1).step_by(2).take(8).all(|b| *b == 0));
    if !utf16 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let body = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
    let units: Vec<u16> = body
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16_lossy(&units)
}

/// The installed distros listed by `wsl.exe -l -q` (already decoded). The default distro is
/// first; blank lines, the `(Default)` marker and BOMs are dropped.
#[must_use]
pub fn parse_distro_list(output: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in output.lines() {
        let name = line
            .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}' || c == '\0')
            .trim_end_matches("(Default)")
            .trim();
        if !name.is_empty() && !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// Whether `name` can be passed to `wsl.exe -d`: letters, digits and `._-`, as distro names are.
#[must_use]
pub fn valid_distro_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The argument list (program first) that runs `program args...` in `distro` from the Linux
/// directory `cwd`. Every piece is its own argument, so nothing is parsed by a shell.
/// `None` for an invalid distro name.
#[must_use]
pub fn command(
    distro: &str,
    cwd: Option<&str>,
    program: &str,
    args: &[&str],
) -> Option<Vec<String>> {
    if !valid_distro_name(distro) {
        return None;
    }
    let mut argv = vec!["wsl.exe".to_owned(), "-d".to_owned(), distro.to_owned()];
    if let Some(dir) = cwd.filter(|dir| !dir.is_empty()) {
        argv.push("--cd".to_owned());
        argv.push(dir.to_owned());
    }
    argv.push("--".to_owned());
    argv.push(program.to_owned());
    argv.extend(args.iter().map(|arg| (*arg).to_owned()));
    Some(argv)
}

/// The argument list (program first) that opens the distro's own shell in the Linux directory
/// a `\\wsl.localhost\<distro>\...` working directory names. `None` for any other directory,
/// or a distro name `wsl.exe` would not take.
#[must_use]
pub fn shell_launch(cwd: &str) -> Option<Vec<String>> {
    let (distro, linux) = parse_unc(cwd.trim())?;
    if !valid_distro_name(&distro) {
        return None;
    }
    Some(vec![
        "wsl.exe".to_owned(),
        "-d".to_owned(),
        distro,
        "--cd".to_owned(),
        linux,
    ])
}

/// The directory to start in for a Windows-side `cwd`: the Linux translation when there is one.
#[must_use]
pub fn start_directory(cwd: &Path) -> Option<String> {
    let text = cwd.to_str()?;
    if cwd.components().any(|part| part == Component::ParentDir) {
        return None;
    }
    windows_to_linux(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_paths_map_under_mnt() {
        assert_eq!(
            windows_to_linux(r"C:\Users\Ada\code"),
            Some("/mnt/c/Users/Ada/code".into())
        );
        assert_eq!(windows_to_linux("d:/work/x/"), Some("/mnt/d/work/x".into()));
        assert_eq!(windows_to_linux(r"C:\"), Some("/mnt/c".into()));
        assert_eq!(windows_to_linux("C:"), Some("/mnt/c".into()));
        assert_eq!(windows_to_linux(r"C:rel\x"), None);
        assert_eq!(windows_to_linux(r"relative\x"), None);
        assert_eq!(
            windows_to_linux(r"C:\a\..\b"),
            None,
            "parent segments are refused"
        );
        assert_eq!(windows_to_linux(r"\\server\share\x"), None);
        assert_eq!(windows_to_linux(""), None);
    }

    #[test]
    fn distro_unc_paths_map_to_the_linux_side() {
        assert_eq!(
            parse_unc(r"\\wsl.localhost\Ubuntu-24.04\home\ada\repo"),
            Some(("Ubuntu-24.04".into(), "/home/ada/repo".into()))
        );
        assert_eq!(
            parse_unc(r"\\wsl$\Debian\etc"),
            Some(("Debian".into(), "/etc".into()))
        );
        assert_eq!(
            parse_unc("//WSL.LOCALHOST/Debian/"),
            Some(("Debian".into(), "/".into()))
        );
        assert_eq!(parse_unc(r"\\wsl.localhost\"), None);
        assert_eq!(parse_unc(r"\\wsl.localhost\Debian\..\x"), None);
        assert_eq!(parse_unc(r"\\other\Debian\x"), None);
        assert_eq!(
            windows_to_linux(r"\\wsl.localhost\Debian\home\ada"),
            Some("/home/ada".into())
        );
        assert!(is_wsl_path(r"\\wsl$\Debian\x"));
        assert!(!is_wsl_path(r"C:\x"));
    }

    #[test]
    fn linux_paths_map_back() {
        assert_eq!(
            linux_to_windows("/mnt/c/Users/Ada", "Ubuntu"),
            Some(r"C:\Users\Ada".into())
        );
        assert_eq!(linux_to_windows("/mnt/d", "Ubuntu"), Some(r"D:\".into()));
        assert_eq!(
            linux_to_windows("/home/ada/repo", "Ubuntu"),
            Some(r"\\wsl.localhost\Ubuntu\home\ada\repo".into())
        );
        assert_eq!(
            linux_to_windows("/", "Ubuntu"),
            Some(r"\\wsl.localhost\Ubuntu\".into())
        );
        assert_eq!(
            linux_to_windows("/mnt/cc/x", "Ubuntu"),
            Some(r"\\wsl.localhost\Ubuntu\mnt\cc\x".into())
        );
        assert_eq!(linux_to_windows("home/x", "Ubuntu"), None);
        assert_eq!(linux_to_windows("/home/../etc", "Ubuntu"), None);
        assert_eq!(linux_to_windows("/home/x", ""), None);
        assert_eq!(linux_to_windows("/home/x", r"a\b"), None);
    }

    #[test]
    fn a_round_trip_keeps_the_path() {
        for path in [
            r"C:\Users\Ada\code",
            r"E:\x",
            r"\\wsl.localhost\Ubuntu\home\ada",
        ] {
            let linux = windows_to_linux(path).expect("linux path");
            let back = linux_to_windows(&linux, "Ubuntu").expect("windows path");
            let again = windows_to_linux(&back).expect("linux path again");
            assert_eq!(linux, again, "{path}");
        }
    }

    #[test]
    fn distro_lists_decode_from_utf16_and_utf8() {
        let utf16: Vec<u8> = "Ubuntu-24.04 (Default)\r\nDebian\r\n\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let mut with_bom = vec![0xFF, 0xFE];
        with_bom.extend_from_slice(&utf16);
        for bytes in [&utf16, &with_bom] {
            assert_eq!(
                parse_distro_list(&decode_output(bytes)),
                ["Ubuntu-24.04", "Debian"],
                "{bytes:?}"
            );
        }
        assert_eq!(
            parse_distro_list("Alpine\nAlpine\n"),
            ["Alpine"],
            "duplicates collapse"
        );
        assert_eq!(parse_distro_list(""), Vec::<String>::new());
        assert_eq!(decode_output(b"plain"), "plain");
    }

    #[test]
    fn launch_plans_are_argument_lists_without_a_shell() {
        assert_eq!(
            command(
                "Ubuntu",
                Some("/home/ada/my repo"),
                "claude",
                &["--resume", "a b"]
            ),
            Some(
                [
                    "wsl.exe",
                    "-d",
                    "Ubuntu",
                    "--cd",
                    "/home/ada/my repo",
                    "--",
                    "claude",
                    "--resume",
                    "a b"
                ]
                .map(str::to_owned)
                .to_vec()
            )
        );
        assert_eq!(
            command("Ubuntu", None, "bash", &[]),
            Some(
                ["wsl.exe", "-d", "Ubuntu", "--", "bash"]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
        assert_eq!(command("-d evil", None, "bash", &[]), None);
        assert_eq!(command("a b", None, "bash", &[]), None);
        assert_eq!(command("", None, "bash", &[]), None);
        assert!(valid_distro_name("Ubuntu-22.04"));
        assert!(!valid_distro_name("../x"));
    }

    #[test]
    fn a_distro_directory_opens_the_distros_own_shell() {
        assert_eq!(
            shell_launch(r"\\wsl.localhost\Ubuntu\home\ada\repo"),
            Some(
                ["wsl.exe", "-d", "Ubuntu", "--cd", "/home/ada/repo"]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
        assert_eq!(shell_launch(r"C:\Users\Ada"), None);
        assert_eq!(shell_launch(r"\\wsl.localhost\bad name\x"), None);
    }

    #[test]
    fn start_directories_come_from_windows_paths() {
        assert_eq!(
            start_directory(Path::new(r"C:\Users\Ada")),
            Some("/mnt/c/Users/Ada".into())
        );
        assert_eq!(start_directory(Path::new("relative")), None);
    }
}
