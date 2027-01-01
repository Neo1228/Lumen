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

/// The paths in `workspace` that a program says it could not write, in something it printed or
/// sent, in the order it says so.
#[must_use]
pub fn refused_writes(said: &str, workspace: &Path) -> Vec<RefusedWrite> {
    let real = crate::paths::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let (lower, reasons) = reasons(said);
    let mut found: Vec<RefusedWrite> = Vec::new();
    for reason in reasons {
        let roots = [workspace, real.as_path()];
        let path = roots
            .iter()
            .find_map(|root| path_near(said, reason, root.to_str()?));
        let below = path.as_ref().and_then(|path| {
            let below = roots.iter().find_map(|root| path.strip_prefix(root).ok())?;
            (!below.as_os_str().is_empty()).then_some(below)
        });
        let Some(below) = below else {
            continue;
        };
        let path = real.join(below);
        if found.iter().any(|known| known.path == path) {
            continue;
        }
        let folder = ["mkdir", "create dir", "creating dir"]
            .iter()
            .any(|words| line_at(&lower, reason).contains(words));
        found.push(RefusedWrite { path, folder });
    }
    found
}

/// `said` in lower case, and where in it a refusal is named.
fn reasons(said: &str) -> (String, Vec<usize>) {
    let lower = said.to_lowercase();
    // Lower case can change the length of a text; then the places do not fit.
    let lower = if lower.len() == said.len() {
        lower
    } else {
        said.to_owned()
    };
    let mut places: Vec<usize> = REFUSED
        .iter()
        .flat_map(|words| lower.match_indices(words).map(|(at, _)| at))
        .collect();
    places.sort_unstable();
    (lower, places)
}

/// Like [`refused_writes`], the paths outside `workspace`: caches and settings of the program.
#[must_use]
pub fn refused_elsewhere(said: &str, workspace: &Path) -> Vec<PathBuf> {
    let real = crate::paths::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let mut found: Vec<PathBuf> = Vec::new();
    for reason in reasons(said).1 {
        let line = line_start(said, reason);
        let end = line + line_at(said, reason).len();
        let first = reason.saturating_sub(NEAR);
        let starts: Vec<usize> = absolute_paths(said)
            .filter(|at| (first..reason + NEAR).contains(at))
            .collect();
        let before = |from: usize| starts.iter().rfind(|at| (from..reason).contains(*at));
        let behind = |to: usize| starts.iter().find(|at| (reason..to).contains(*at));
        let at = before(line)
            .or_else(|| behind(end))
            .or_else(|| before(0))
            .or_else(|| behind(said.len()));
        let Some(path) = at.and_then(|at| path_at(said, *at, 1)) else {
            continue;
        };
        let inside = path.starts_with(workspace) || path.starts_with(&real);
        if !inside && path.parent().is_some() && !found.contains(&path) {
            found.push(path);
        }
    }
    found
}

/// Where in `said` an absolute path starts: at the front of a word.
fn absolute_paths(said: &str) -> impl Iterator<Item = usize> + '_ {
    let fronts = said.char_indices().scan(' ', |last, (at, c)| {
        let front = last.is_whitespace() || "\"'`(=".contains(*last);
        *last = c;
        Some((at, front))
    });
    fronts.filter(|(_, front)| *front).filter_map(|(at, _)| {
        let word = said.get(at..)?;
        let mut chars = word.chars();
        let (one, two, three) = (chars.next()?, chars.next()?, chars.next()?);
        let unix = one == '/' && two.is_alphanumeric() || one == '/' && two == '.';
        let drive = one.is_ascii_alphabetic() && two == ':' && matches!(three, '\\' | '/');
        (unix || cfg!(windows) && drive).then_some(at)
    })
}

/// The path below `root` that belongs to the reason at `reason`: in the same line before it or
/// behind it, else the last one before, else the next one behind.
fn path_near(said: &str, reason: usize, root: &str) -> Option<PathBuf> {
    let line = line_start(said, reason);
    let end = line + line_at(said, reason).len();
    let before = |from: usize| Some(from + said.get(from..reason)?.rfind(root)?);
    let behind = |to: usize| Some(reason + said.get(reason..to)?.find(root)?);
    let at = before(line)
        .or_else(|| behind(end))
        .or_else(|| before(0))
        .or_else(|| behind(said.len()))?;
    (at.abs_diff(reason) <= NEAR).then(|| path_at(said, at, root.len()))?
}

fn line_start(text: &str, at: usize) -> usize {
    let before = text.get(..at).unwrap_or_default();
    before.rfind('\n').map_or(0, |newline| newline + 1)
}

fn line_at(text: &str, at: usize) -> &str {
    let rest = text.get(line_start(text, at)..).unwrap_or_default();
    rest.lines().next().unwrap_or_default()
}

/// What [`refused_writes`] found.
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
    #![allow(clippy::expect_used, clippy::panic, reason = "test assertions")]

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
            let all = refused_writes(said, ws);
            let [found] = all.as_slice() else {
                panic!("{said}: {all:?}");
            };
            assert_eq!(found.path, ws.join(path), "{said}");
            assert_eq!(found.folder, folder, "{said}");
        }
        for said in [
            "loading /w/my app/src/main.rs",
            "open /elsewhere/x: read-only file system",
            "read-only file system",
            "/w/my app: read-only file system",
        ] {
            assert_eq!(refused_writes(said, ws), [], "{said}");
        }
    }

    /// What a server prints in one go is read whole.
    #[test]
    fn every_refusal_in_a_text_is_found() {
        let said = "sh: 1: cannot create /w/.envrc: Read-only file system\n\
                    sh: 1: cannot create /w/made.lock: Read-only file system\n\
                    OSError: [Errno 30] Read-only file system: '/w/a'\n\
                    OSError: [Errno 30] Read-only file system: '/w/b'\n\
                    EROFS: read-only file system, mkdir '/w/c'\n\
                    failed to write `/w/d`\n\nCaused by:\n  Operation not permitted\n";
        let found = refused_writes(said, Path::new("/w"));
        let paths: Vec<&Path> = found.iter().map(|one| one.path.as_path()).collect();
        assert_eq!(
            paths,
            ["/w/.envrc", "/w/made.lock", "/w/a", "/w/b", "/w/c", "/w/d"].map(Path::new)
        );
        let folders: Vec<bool> = found.iter().map(|one| one.folder).collect();
        assert_eq!(folders, [false, false, false, false, true, false]);
    }

    #[test]
    fn refusals_outside_the_project_are_found() {
        let ws = Path::new("/w");
        for (said, paths) in [
            (
                "error: failed to open `/h/my cargo/registry/a.crate`\n\nCaused by:\n  Operation not permitted (os error 1)",
                &["/h/my cargo/registry/a.crate"][..],
            ),
            (
                "mkdir /h/go/pkg/mod: read-only file system\nopen /h/x: permission denied",
                &["/h/go/pkg/mod", "/h/x"][..],
            ),
            ("open /w/go.sum: read-only file system", &[][..]),
            ("see https://a.test/x: permission denied", &[][..]),
            ("loaded /h/x", &[][..]),
        ] {
            let paths: Vec<&Path> = paths.iter().map(Path::new).collect();
            assert_eq!(refused_elsewhere(said, ws), paths, "{said}");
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
