//! Canonical paths in the form other programs understand.
//!
//! `std::fs::canonicalize` returns the verbatim form (`\\?\C:\…`) on Windows. `cmd.exe` refuses it
//! as a working directory, `git` cannot create a directory from it, and it never equals the plain
//! spelling of the same folder. Use these instead of the standard function: a canonical path that
//! is compared with another one must come from the same function.

use std::io;
use std::path::{Path, PathBuf};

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
