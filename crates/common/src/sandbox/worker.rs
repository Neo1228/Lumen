//! The tightest sandbox there is here, for a helper of Lumen's own that needs nothing but its
//! pipes ([`crate::isolate`]): no network, and no files but the program and its libraries.

use std::ffi::OsString;
use std::path::Path;

use super::{Confined, Hold, Support, macos, sbpl_quote, support};

/// `program args` in that sandbox; `None` where the system offers none. The limits the helper
/// puts on itself also keep it from opening files and sockets, so it may run without.
#[must_use]
pub fn confine_worker(program: &Path, args: &[OsString]) -> Option<Confined> {
    let program = crate::paths::canonicalize(program).ok()?;
    let (sandbox, mut wrapped) = match support() {
        Support::Seatbelt => (
            macos::SANDBOX_EXEC,
            vec![
                "-p".into(),
                seatbelt(&program).into(),
                program.into_os_string(),
            ],
        ),
        Support::Bubblewrap(bwrap) => (bwrap, bubblewrap(&program, Path::exists)),
        // What `wxc-exec.exe` needs to start a program is more than this one gets.
        Support::ProcessContainer | Support::Unavailable(_) => return None,
    };
    wrapped.extend_from_slice(args);
    Some(Confined {
        program: sandbox.into(),
        args: wrapped,
        // Its environment is Lumen's alone, and nothing is missing that would have to be closed.
        hold: Hold::default(),
    })
}

fn seatbelt(program: &Path) -> String {
    let program = sbpl_quote(program);
    format!(
        "(version 1)\n(deny default)\n(allow process-exec (literal {program}))\n\
         (allow sysctl-read)\n(allow file-read-metadata)\n\
         (allow file-read* (literal {program}) (literal \"/\") (subpath \"/usr/lib\") \
         (subpath \"/System/Library\") (subpath \"/System/Volumes/Preboot/Cryptexes\") \
         (literal \"/dev/null\") (literal \"/dev/urandom\"))\n"
    )
}

/// Where the program is inside.
const INSIDE: &str = "/lumen-helper";

fn bubblewrap(program: &Path, exists: impl Fn(&Path) -> bool) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "--die-with-parent",
        "--new-session",
        "--unshare-all",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
    ]
    .map(OsString::from)
    .to_vec();
    let libraries = crate::proc::login_env::var_os(crate::isolate::LIBRARIES).unwrap_or_default();
    let own = std::env::split_paths(&libraries).filter(|path| path.is_absolute());
    let system = ["/usr", "/lib", "/lib64", "/etc/ld.so.cache", "/nix/store"].map(Into::into);
    for path in system.into_iter().chain(own) {
        if exists(&path) {
            args.extend(["--ro-bind".into(), path.clone().into(), path.into()]);
        }
    }
    args.extend(["--ro-bind".into(), program.into(), INSIDE.into()]);
    args.extend(["--".into(), INSIDE.into()]);
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_but_the_program_and_its_libraries_is_open() {
        let text = seatbelt(Path::new("/x/a\"b"));
        assert!(
            text.contains(r#"(allow process-exec (literal "/x/a\"b"))"#),
            "{text}"
        );
        for open in [
            "network",
            "file-write",
            "mach-lookup",
            "process-fork",
            "/Users",
        ] {
            assert!(!text.contains(open), "{open}: {text}");
        }
        let args = bubblewrap(Path::new("/home/a/lumen"), |path| path == Path::new("/usr"));
        let args: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
        assert!(args.contains(&"--unshare-all".into()));
        assert!(
            !args
                .iter()
                .any(|arg| arg == "--share-net" || arg == "--bind")
        );
        let bound: Vec<_> = args
            .windows(3)
            .filter(|part| part[0] == "--ro-bind")
            .map(|part| part[1].as_ref())
            .collect();
        assert_eq!(bound, ["/usr", "/home/a/lumen"]);
    }
}
