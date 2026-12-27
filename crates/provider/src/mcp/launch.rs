//! Launch commands that fetch whatever is newest. `npx -y some-server` runs a different program
//! tomorrow than the one the user looked at today.

use std::path::Path;

/// The package an `npx` or `uvx` launch would fetch without an exact version.
pub fn unpinned_mcp_package(command: &str, args: &[String]) -> Option<String> {
    let mut program = program_name(command);
    let mut args = args;
    // Windows configurations often go through `cmd /c npx …`.
    if program == "cmd"
        && let [flag, inner, rest @ ..] = args
        && flag.eq_ignore_ascii_case("/c")
    {
        program = program_name(inner);
        args = rest;
    }
    match program.as_str() {
        "npx" => unpinned(
            args,
            &["-p", "--package"],
            &[
                "-c",
                "--call",
                "--cache",
                "--registry",
                "--prefix",
                "--userconfig",
            ],
            npm_pinned,
        ),
        "uvx" => unpinned(args, &["--from", "--with"], &UV_VALUE_FLAGS, python_pinned),
        "uv" if args.first().is_some_and(|a| a == "tool")
            && args.get(1).is_some_and(|a| a == "run") =>
        {
            unpinned(
                &args[2..],
                &["--from", "--with"],
                &UV_VALUE_FLAGS,
                python_pinned,
            )
        }
        _ => None,
    }
}

const UV_VALUE_FLAGS: [&str; 7] = [
    "-p",
    "--python",
    "--index",
    "--index-url",
    "--cache-dir",
    "--env-file",
    "--with-requirements",
];

fn program_name(command: &str) -> String {
    let file = command.rsplit(['/', '\\']).next().unwrap_or(command);
    Path::new(file)
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// The first package the arguments name that `pinned` rejects. `package_flags` name packages; when
/// none is given, the first plain argument is the package.
fn unpinned(
    args: &[String],
    package_flags: &[&str],
    value_flags: &[&str],
    pinned: fn(&str) -> bool,
) -> Option<String> {
    let mut named = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let (flag, value) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with('-') => (flag, Some(value)),
            _ => (arg.as_str(), None),
        };
        let spec = if package_flags.contains(&flag) {
            // `--with` adds to the program; it does not name it.
            named |= flag != "--with";
            value.or_else(|| args.next().map(String::as_str))
        } else if value_flags.contains(&flag) {
            if value.is_none() {
                args.next();
            }
            continue;
        } else if flag.starts_with('-') {
            continue;
        } else if named {
            return None;
        } else {
            return Some(flag)
                .filter(|spec| !is_local(spec) && !pinned(spec))
                .map(str::to_string);
        };
        if let Some(spec) = spec.filter(|spec| !is_local(spec) && !pinned(spec)) {
            return Some(spec.to_string());
        }
    }
    None
}

fn is_local(spec: &str) -> bool {
    spec.starts_with(['.', '/', '~']) || spec.contains('\\') || spec.starts_with("file:")
}

/// `1.2.3`, with an optional pre-release or build part; not `1`, `^1.2.3` or `latest`.
fn exact_version(version: &str) -> bool {
    let core = version.split(['-', '+']).next().unwrap_or_default();
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() >= 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// A repository reference fixed to a commit.
fn commit_pinned(reference: &str) -> bool {
    reference.len() >= 7 && reference.bytes().all(|b| b.is_ascii_hexdigit())
}

fn npm_pinned(spec: &str) -> bool {
    if let Some((_, reference)) = spec.rsplit_once('#') {
        return commit_pinned(reference);
    }
    // A scope starts with `@`; the version follows the next one.
    let name = spec.strip_prefix('@').unwrap_or(spec);
    name.rsplit_once('@')
        .is_some_and(|(_, version)| exact_version(version.strip_prefix('v').unwrap_or(version)))
}

fn python_pinned(spec: &str) -> bool {
    if let Some((_, version)) = spec.split_once("==") {
        return !version.contains('*') && version.starts_with(|c: char| c.is_ascii_digit());
    }
    spec.rsplit_once('@').is_some_and(|(_, reference)| {
        commit_pinned(reference)
            || (reference.starts_with(|c: char| c.is_ascii_digit()) && !reference.contains('*'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(command: &str, args: &[&str]) -> Option<String> {
        let args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
        unpinned_mcp_package(command, &args)
    }

    #[test]
    fn packages_without_an_exact_version_are_named() {
        let some = |s: &str| Some(s.to_string());
        assert_eq!(found("npx", &["-y", "files-mcp"]), some("files-mcp"));
        assert_eq!(
            found("/usr/bin/npx", &["@acme/mcp@latest"]),
            some("@acme/mcp@latest")
        );
        assert_eq!(
            found("npx", &["-y", "files-mcp@^1.2.0", "/tmp"]),
            some("files-mcp@^1.2.0")
        );
        assert_eq!(found("npx.cmd", &["--package=a", "run-it"]), some("a"));
        assert_eq!(found("cmd", &["/c", "npx", "-y", "a"]), some("a"));
        assert_eq!(
            found("uvx", &["mcp-git", "--repository", "."]),
            some("mcp-git")
        );
        assert_eq!(
            found("uvx", &["--from", "mcp-git", "mcp-git"]),
            some("mcp-git")
        );
        assert_eq!(
            found("uvx", &["--with", "extra", "tool==1.0"]),
            some("extra")
        );
        assert_eq!(
            found("uv", &["tool", "run", "mcp-git@latest"]),
            some("mcp-git@latest")
        );

        for (command, args) in [
            ("npx", vec!["-y", "files-mcp@1.2.3"]),
            ("npx", vec!["@acme/mcp@2.0.0-beta.1", "--port", "3"]),
            ("npx", vec!["./server.js"]),
            ("uvx", vec!["mcp-git==1.4.0"]),
            ("uvx", vec!["--python", "3.12", "mcp-git@1.4.0"]),
            (
                "uvx",
                vec!["--from", "git+https://git.internal/x@0a1b2c3d", "x"],
            ),
            ("node", vec!["server.js"]),
            ("python3", vec!["-m", "server"]),
        ] {
            assert_eq!(found(command, &args), None, "{command} {args:?}");
        }
    }
}
