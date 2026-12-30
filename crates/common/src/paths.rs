//! Canonical paths in the form other programs understand.
//!
//! `std::fs::canonicalize` returns the verbatim form (`\\?\C:\…`) on Windows. `cmd.exe` refuses it
//! as a working directory, `git` cannot create a directory from it, and it never equals the plain
//! spelling of the same folder. Use these instead of the standard function: a canonical path that
//! is compared with another one must come from the same function.

use std::io::{self, Read as _};
use std::path::{Component, Path, PathBuf};

/// Resolve `path` like [`std::fs::canonicalize`], then drop the verbatim prefix ([`simplified`]).
///
/// # Errors
///
/// Returns the error of [`std::fs::canonicalize`].
pub fn canonicalize(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let real = std::fs::canonicalize(path)?;
    Ok(match simplified(&real) {
        plain if plain.as_os_str().len() == real.as_os_str().len() => real,
        plain => plain.to_path_buf(),
    })
}

/// `\\?\C:\dir` as `C:\dir`. UNC and device paths, and names that mean something else without the
/// prefix (`CON`, a trailing dot or space), are returned unchanged, as is every path outside
/// Windows.
#[must_use]
pub fn simplified(path: &Path) -> &Path {
    #[cfg(windows)]
    if let Some(plain) = without_verbatim_disk(path) {
        return plain;
    }
    path
}

/// Unlike [`dunce::simplified`] this has no length limit: a deep file and its short root must keep
/// the same spelling or a containment check fails, and `std` restores the prefix for long paths
/// itself. `dunce` still decides, one component at a time, whether a name is safe without it.
#[cfg(windows)]
fn without_verbatim_disk(path: &Path) -> Option<&Path> {
    use std::path::{Component, Prefix};

    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return None;
    };
    if !matches!(prefix.kind(), Prefix::VerbatimDisk(_)) {
        return None;
    }
    let plain_names = components.all(|component| match component {
        Component::RootDir => true,
        Component::Normal(name) => {
            let probe = Path::new(r"\\?\C:\").join(name);
            dunce::simplified(&probe) != probe.as_path()
        }
        _ => false,
    });
    if !plain_names {
        return None;
    }
    path.to_str()?.strip_prefix(r"\\?\").map(Path::new)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn portable_file_names_refuse_what_windows_rewrites() {
        for ok in ["a.tar.gz", ".hidden", "console", "com10", "nul-x", "a b"] {
            assert!(is_portable_file_name(ok), "{ok}");
        }
        for bad in [
            "",
            ".",
            "..",
            ".. ",
            "a.",
            "a ",
            "a/b",
            "a\\b",
            "C:x",
            "a:stream",
            "x\0y",
            "CON",
            "nul.txt",
            "Aux .md",
            "com1",
            "LPT9.log",
            "com\u{b9}",
            "conin$",
        ] {
            assert!(!is_portable_file_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn lexical_normalize_resolves_dots_without_leaving_the_root() {
        for (path, out) in [
            ("/a/./b/../c", "/a/c"),
            ("/../../etc", "/etc"),
            ("/a/..", "/"),
        ] {
            assert_eq!(lexical_normalize(Path::new(path)), Path::new(out), "{path}");
        }
        assert_eq!(folder_name(Path::new("/a/b")), "b");
        assert_eq!(folder_name(Path::new("/")), "/");
    }

    #[test]
    fn read_within_refuses_an_oversized_file() {
        let dir = crate::testutil::TestDir::new("read-within");
        let path = dir.join("f");
        std::fs::write(&path, b"12345").unwrap();
        assert_eq!(read_within(&path, 5), Some(b"12345".to_vec()));
        assert_eq!(read_within(&path, 4), None);
        assert_eq!(read_within(&dir.join("missing"), 4), None);
    }

    #[test]
    fn tilde_expands_only_as_a_whole_first_component() {
        let home = Some(Path::new("/h"));
        assert_eq!(expand_tilde("~", home), Some(PathBuf::from("/h")));
        assert_eq!(
            expand_tilde("~/a/b", home),
            Some(Path::new("/h").join("a/b"))
        );
        assert_eq!(expand_tilde("~\\a", home), Some(Path::new("/h").join("a")));
        assert_eq!(expand_tilde("~//a", home), Some(Path::new("/h").join("a")));
        assert_eq!(expand_tilde("~a", home), None);
        assert_eq!(expand_tilde("/a/~", home), None);
        assert_eq!(expand_tilde("~/a", None), None);
    }

    #[test]
    fn canonical_paths_lose_the_verbatim_prefix() {
        let dir = canonicalize(std::env::temp_dir()).expect("temp dir");
        assert!(!dir.to_string_lossy().starts_with(r"\\?\"), "{dir:?}");
    }

    #[test]
    fn long_paths_are_simplified_like_their_root() {
        let long = format!(r"\\?\C:\{}", ["segment"; 60].join(r"\"));
        assert_eq!(simplified(Path::new(&long)), Path::new(&long[4..]));
    }

    #[test]
    fn names_that_need_the_prefix_keep_it() {
        for kept in [
            r"\\?\C:\dir\CON",
            r"\\?\C:\dir\trailing.",
            r"\\?\UNC\server\share",
        ] {
            assert_eq!(simplified(Path::new(kept)), Path::new(kept), "{kept}");
        }
    }
}

/// Whether both paths name the same file, following links when the files exist.
#[must_use]
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || canonicalize(a).is_ok_and(|a| canonicalize(b).is_ok_and(|b| a == b))
}

/// `input` with a leading `~` (alone, or before `/` or `\`) replaced by `home`; further leading
/// separators of the tail are dropped, so the result stays under `home`. `None` when there is no
/// such prefix or no home.
#[must_use]
pub fn expand_tilde(input: &str, home: Option<&Path>) -> Option<PathBuf> {
    if input != "~" && !input.starts_with("~/") && !input.starts_with("~\\") {
        return None;
    }
    let tail = input[1..].trim_start_matches(['/', '\\']);
    home.map(|home| {
        if tail.is_empty() {
            home.to_path_buf()
        } else {
            home.join(tail)
        }
    })
}

/// Whether `name` is one path component that every platform reads as that same name: no
/// separator, drive or stream colon, control character, trailing dot or space (which covers `.`
/// and `..`), and not a Windows device name such as `CON` or `com1.txt`.
#[must_use]
pub fn is_portable_file_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    let device = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
        || stem.split_at_checked(3).is_some_and(|(port, digit)| {
            (port.eq_ignore_ascii_case("COM") || port.eq_ignore_ascii_case("LPT"))
                && matches!(digit.as_bytes(), [b'0'..=b'9'] | [0xC2, 0xB2 | 0xB3 | 0xB9])
        });
    !(name.is_empty()
        || device
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control))
}

/// `path` with `.` and `..` resolved as written, without reading the file system, so a `..`
/// after a symlink is not followed. Meant for absolute paths: a `..` with nothing left to
/// remove is dropped.
#[must_use]
pub fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The last component of `path` for display, or the whole path when it has none.
#[must_use]
pub fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The whole file, or `None` when it cannot be read or holds more than `cap` bytes.
#[must_use]
pub fn read_within(path: &Path, cap: u64) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= cap).then_some(bytes)
}

/// `path` with a leading `home` replaced by `~`. Matches whole path components, so
/// `/Users/ann2` is not shown as `~2` for the home `/Users/ann`.
#[must_use]
pub fn tilde_display(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home
        && !home.as_os_str().is_empty()
        && let Ok(rest) = path.strip_prefix(home)
    {
        return if rest.as_os_str().is_empty() {
            "~".to_owned()
        } else {
            format!("~/{}", rest.to_string_lossy().replace('\\', "/"))
        };
    }
    path.to_string_lossy().into_owned()
}
