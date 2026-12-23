//! Windows Subsystem for Linux paths and launch plans, as pure functions: recognising
//! `\\wsl.localhost\<distro>\dir` shares and building the argument list that runs a program
//! inside a distro. Nothing here touches the machine, so every rule is tested on any platform.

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
