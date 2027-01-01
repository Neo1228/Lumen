//! What a program that only reads the project may still write there: the folders its language builds
//! into, and what the person allowed after it was refused.

use std::path::{Component, Path, PathBuf};

use super::policy::RUN_LATER;

/// Folders a language builds into, when one of the files says that the project uses it. What is in
/// them is made again from the sources. `.venv` and `node_modules` itself are none: programs start
/// from there.
const BUILD_FOLDERS: [(&[&str], &[&str]); 9] = [
    (&["Cargo.toml"], &["target"]),
    (&["package.json"], &["node_modules/.cache"]),
    (&["pom.xml"], &["target"]),
    (
        &[
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ],
        &["build", ".gradle"],
    ),
    (
        &["compile_commands.json", "CMakeLists.txt"],
        &[".cache/clangd"],
    ),
    (
        &["pyproject.toml", "setup.py", "requirements.txt"],
        &[".mypy_cache", ".ruff_cache"],
    ),
    (&["mix.exs"], &["_build", ".elixir_ls"]),
    (&["Package.swift"], &[".build"]),
    (&["build.zig"], &[".zig-cache", "zig-out"]),
];

/// The build folder Cargo is told to use, by the person's environment.
pub(super) const CARGO_TARGET: &str = "CARGO_TARGET_DIR";

/// The build folders of `workspace` that are there. None is made: a project that was never built
/// stays as it is.
pub(super) fn build_folders(workspace: &Path) -> Vec<PathBuf> {
    let real = crate::paths::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let uses = |markers: &[&str]| markers.iter().any(|name| real.join(name).is_file());
    let mut found: Vec<PathBuf> = BUILD_FOLDERS
        .iter()
        .filter(|(markers, _)| uses(markers))
        .flat_map(|(_, folders)| folders.iter().map(|folder| real.join(folder)))
        .filter(|folder| folder.is_dir() && may_open(&real, folder))
        .collect();
    found.extend(named_by_person(&real));
    found.sort();
    found.dedup();
    found
}

/// The folder in [`CARGO_TARGET`], unless it holds more than what is built.
fn named_by_person(workspace: &Path) -> Option<PathBuf> {
    let named = PathBuf::from(crate::proc::login_env::var_os(CARGO_TARGET)?);
    let named = crate::paths::canonicalize(&named)
        .ok()
        .filter(|path| path.is_dir() && crate::host::allows(path))?;
    let home = crate::host::home_dir().map(|home| super::resolved(&home));
    let holds = home.is_none_or(|home| home.starts_with(&named)) || workspace.starts_with(&named);
    let inside = named.starts_with(workspace);
    (!holds && (!inside || may_open(workspace, &named))).then_some(named)
}

/// Whether `path` may be opened for writing in `workspace` (both absolute): it lies below it,
/// through no link, and neither belongs to git nor is a name that programs start from later.
#[must_use]
pub fn may_open(workspace: &Path, path: &Path) -> bool {
    let Ok(below) = path.strip_prefix(workspace) else {
        return false;
    };
    let names: Vec<String> = below
        .components()
        .map(|part| match part {
            // Some file systems take capitals for the same name.
            Component::Normal(name) => name.to_string_lossy().to_lowercase(),
            _ => "..".to_owned(),
        })
        .collect();
    let Some(first) = names.first() else {
        return false;
    };
    if names.iter().any(|name| name == ".git" || name == "..")
        || RUN_LATER.contains(&first.as_str())
        || names.iter().enumerate().any(|(at, name)| {
            let cache = names.get(at + 1).is_some_and(|next| next == ".cache");
            PROGRAM_FOLDERS.contains(&name.as_str()) && !cache
        })
    {
        return false;
    }
    let inside = path.ancestors().take_while(|at| *at != workspace);
    !inside.into_iter().any(Path::is_symlink)
}

/// Folders full of programs; a `.cache` in one is none.
const PROGRAM_FOLDERS: [&str; 3] = ["node_modules", ".venv", "venv"];

/// Make what the person allowed to be written, when it is missing: on Linux and Windows only what is
/// there can be opened.
///
/// # Errors
///
/// It may not be opened, or cannot be made.
pub fn make_allowed(workspace: &Path, refused: &RefusedWrite) -> Result<(), String> {
    let real = crate::paths::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let path = &refused.path;
    if !may_open(&real, path) {
        return Err(format!("{} stays closed to programs", path.display()));
    }
    if cfg!(target_os = "macos") || path.exists() {
        return Ok(());
    }
    let made = if refused.folder {
        std::fs::create_dir_all(path)
    } else {
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true).open(path).map(drop)
            })
    };
    made.map_err(|err| format!("cannot create {}: {err}", path.display()))
}

/// How the systems and runtimes say that the sandbox refused a write.
const REFUSED: [&str; 7] = [
    "read-only file system",
    "erofs",
    "operation not permitted",
    "eperm",
    "access is denied",
    "permission denied",
    "eacces",
];

/// How far apart a path and the reason stand in one message.
const NEAR: usize = 600;

/// The path in `workspace` that a program says it could not write, in something it printed or
/// sent, and whether it wanted a folder there. `None` when it says no such thing.
#[must_use]
pub fn refused_write(said: &str, workspace: &Path) -> Option<RefusedWrite> {
    let lower = said.to_lowercase();
    // Lower case can change the length of a text; then the places do not fit.
    let lower = if lower.len() == said.len() {
        lower
    } else {
        said.to_owned()
    };
    let reason = REFUSED.iter().filter_map(|words| lower.find(words)).min()?;
    let real = crate::paths::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let path = [workspace, real.as_path()].into_iter().find_map(|root| {
        let root = root.to_str()?;
        let before = said.get(..reason)?.rfind(root);
        let after = || Some(reason + said.get(reason..)?.find(root)?);
        let at = before.or_else(after)?;
        (at.abs_diff(reason) <= NEAR).then(|| path_at(said, at, root.len()))?
    })?;
    let below = path
        .strip_prefix(workspace)
        .or_else(|_| path.strip_prefix(&real))
        .ok()
        .filter(|below| !below.as_os_str().is_empty())?;
    let folder = [
        "mkdir",
        "create director",
        "creating director",
        "create dir",
    ]
    .iter()
    .any(|words| lower.contains(words));
    Some(RefusedWrite {
        path: real.join(below),
        folder,
    })
}

/// What [`refused_write`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusedWrite {
    pub path: PathBuf,
    /// The program wanted to make a folder.
    pub folder: bool,
}

/// The path that starts at `at` in `said` with `root` known bytes: up to the closing quote, or to a
/// space or colon behind those.
fn path_at(said: &str, at: usize, root: usize) -> Option<PathBuf> {
    let quote = said.get(..at)?.chars().next_back();
    let rest = said.get(at..)?;
    let end = match quote {
        Some(quote @ ('"' | '\'' | '`')) => rest.find(quote),
        _ => rest
            .char_indices()
            .skip_while(|(at, _)| *at < root)
            .find(|(_, c)| c.is_whitespace() || ":,;)\"'`".contains(*c))
            .map(|(at, _)| at),
    };
    let path = rest.get(..end.unwrap_or(rest.len()))?;
    Some(PathBuf::from(path.trim_end_matches(['.', '/', '\\'])))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions")]

    use super::*;
    use crate::testutil::TestDir;

    #[test]
    fn refusals_of_common_programs_are_understood() {
        let ws = Path::new("/w/my app");
        for (said, path, folder) in [
            (
                "error: failed to write `/w/my app/Cargo.lock`\n\nCaused by:\n  Read-only file system (os error 30)",
                "Cargo.lock",
                false,
            ),
            (
                "EROFS: read-only file system, mkdir '/w/my app/dist/types'",
                "dist/types",
                true,
            ),
            (
                "EPERM: operation not permitted, open '/w/my app/a.tsbuildinfo'",
                "a.tsbuildinfo",
                false,
            ),
            (
                "go: updating go.sum: open /w/my app/go.sum: operation not permitted",
                "go.sum",
                false,
            ),
            (
                "OSError: [Errno 30] Read-only file system: '/w/my app/.pytype'",
                ".pytype",
                false,
            ),
        ] {
            let found = refused_write(said, ws).expect(said);
            assert_eq!(found.path, ws.join(path), "{said}");
            assert_eq!(found.folder, folder, "{said}");
        }
        for said in [
            "loading /w/my app/src/main.rs",
            "open /elsewhere/x: read-only file system",
            "read-only file system",
            "/w/my app: read-only file system",
        ] {
            assert_eq!(refused_write(said, ws), None, "{said}");
        }
    }

    #[test]
    fn only_build_folders_that_are_there_are_open() {
        let dir = TestDir::with_prefix("lumen-outputs", "folders").canonical();
        let ws = dir.join("ws");
        for folder in ["target", "build", "node_modules/.cache", ".mypy_cache"] {
            std::fs::create_dir_all(ws.join(folder)).expect("folder");
        }
        std::fs::write(ws.join("Cargo.toml"), "").expect("marker");
        let open = |ws: &Path| {
            let mut found = build_folders(ws);
            found.retain(|path| path.starts_with(ws));
            found
        };
        assert_eq!(open(&ws), [ws.join("target")]);
        std::fs::write(ws.join("package.json"), "{}").expect("marker");
        assert_eq!(
            open(&ws),
            [ws.join("node_modules/.cache"), ws.join("target")]
        );
    }

    #[test]
    fn names_that_start_programs_are_never_opened() {
        let ws = Path::new("/w");
        for closed in [
            "/w",
            "/elsewhere/x",
            "/w/../x",
            "/w/.git",
            "/w/sub/.git/config",
            "/w/.GIT/hooks",
            "/w/.envrc",
            "/w/.cargo/config.toml",
            "/w/node_modules",
            "/w/app/.venv",
            "/w/.venv/bin/python",
            "/w/node_modules/left/index.js",
        ] {
            assert!(!may_open(ws, Path::new(closed)), "{closed}");
        }
        for open in ["/w/Cargo.lock", "/w/dist", "/w/node_modules/.cache"] {
            assert!(may_open(ws, Path::new(open)), "{open}");
        }
    }
}
