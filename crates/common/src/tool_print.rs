//! The fingerprint of a program that lies in a project: what a grant to start it is bound to.
//!
//! It covers the program itself, where its link leads, and the package it belongs to: the
//! starter in `node_modules/.bin` is a few lines that load the rest. It does not cover what that
//! package loads from others.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// Larger packages are bound by their manifest and the program only.
const MAX_FILES: usize = 1000;
const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PROGRAM_BYTES: u64 = 512 * 1024 * 1024;
const MAX_DEPTH: usize = 16;

/// The fingerprint of `program`.
pub(crate) fn fingerprint(program: &Path) -> Result<String, String> {
    let cannot = |err: std::io::Error| format!("cannot read {}: {err}", program.display());
    let real = crate::paths::canonicalize(program).map_err(cannot)?;
    let mut hasher = Sha256::new();
    add_name(&mut hasher, &real);
    add_file(&mut hasher, &real, MAX_PROGRAM_BYTES).map_err(cannot)?;
    for extra in beside(program, &real) {
        add_name(&mut hasher, &extra);
        add_file(&mut hasher, &extra, MAX_BYTES).map_err(cannot)?;
    }
    if let Some(package) = package_of(&real) {
        for file in files_of(&package) {
            add_name(&mut hasher, &file);
            match std::fs::symlink_metadata(&file) {
                Ok(meta) if meta.is_symlink() => {
                    let target = std::fs::read_link(&file).unwrap_or_default();
                    add_name(&mut hasher, &target);
                }
                Ok(meta) if meta.is_file() => {
                    add_file(&mut hasher, &file, MAX_BYTES).map_err(cannot)?;
                }
                _ => {}
            }
        }
    }
    Ok(crate::hash::hex_encode(&hasher.finalize()))
}

/// Files next to a program that say how it starts: a virtual environment of Python is one.
fn beside(program: &Path, real: &Path) -> Vec<PathBuf> {
    let environment = program
        .parent()
        .and_then(Path::parent)
        .map(|folder| folder.join("pyvenv.cfg"));
    let manifest = package_of(real).map(|folder| folder.join("package.json"));
    environment
        .into_iter()
        .chain(manifest)
        .filter(|path| path.is_file())
        .collect()
}

/// The package in a `node_modules` folder that holds `file`.
fn package_of(file: &Path) -> Option<PathBuf> {
    file.ancestors()
        .skip(1)
        .find(|folder| {
            let above = folder.parent();
            let scoped = above
                .and_then(Path::file_name)
                .is_some_and(|name| name.to_string_lossy().starts_with('@'));
            let holder = if scoped {
                above.and_then(Path::parent)
            } else {
                above
            };
            folder.join("package.json").is_file()
                && holder
                    .and_then(Path::file_name)
                    .is_some_and(|name| name == "node_modules")
        })
        .map(Path::to_path_buf)
}

/// The files of a package in a fixed order; none when it is larger than the limits.
fn files_of(package: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut bytes = 0u64;
    let mut open = vec![(package.to_path_buf(), 0)];
    while let Some((folder, depth)) = open.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                if depth >= MAX_DEPTH {
                    return Vec::new();
                }
                open.push((path, depth + 1));
                continue;
            }
            bytes = bytes.saturating_add(meta.len());
            found.push(path);
            if found.len() > MAX_FILES || bytes > MAX_BYTES {
                return Vec::new();
            }
        }
    }
    found.sort();
    found
}

fn add_name(hasher: &mut Sha256, path: &Path) {
    let name = path.to_string_lossy();
    hasher.update((name.len() as u64).to_le_bytes());
    hasher.update(name.as_bytes());
}

fn add_file(hasher: &mut Sha256, path: &Path, limit: u64) -> std::io::Result<()> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(std::io::Error::other("not a file"));
    }
    let mut file = std::fs::File::open(path)?.take(limit + 1);
    let mut chunk = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };
        total += read as u64;
        if total > limit {
            return Err(std::io::Error::other("the file is too large"));
        }
        hasher.update(chunk.get(..read).unwrap_or_default());
    }
    hasher.update(total.to_le_bytes());
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions")]

    use super::*;
    use crate::testutil::TestDir;
    use crate::trust::{grant_tool, lies_in, pending_tool};

    #[test]
    fn a_grant_ends_when_the_program_its_package_or_its_link_changes() {
        let dir = TestDir::with_prefix("lumen-tool-trust", "grant");
        let (ws, data) = (dir.join("ws"), dir.join("data"));
        let package = ws.join("node_modules/server");
        std::fs::create_dir_all(package.join("lib")).expect("folders");
        std::fs::create_dir_all(ws.join("node_modules/.bin")).expect("folders");
        std::fs::write(package.join("package.json"), "{}").expect("manifest");
        std::fs::write(package.join("cli.js"), "require('./lib/main')").expect("program");
        std::fs::write(package.join("lib/main.js"), "1").expect("library");
        let program = ws.join("node_modules/.bin/server");
        std::os::unix::fs::symlink("../server/cli.js", &program).expect("link");
        let asks = || pending_tool(&data, &ws, &program).expect("read");

        let first = asks().expect("unknown programs are asked about");
        assert!(!first.changed);
        grant_tool(&data, &first).expect("grant");
        assert_eq!(asks(), None);
        std::fs::write(package.join("lib/main.js"), "2").expect("library");
        let second = asks().expect("its package changed");
        assert!(second.changed);
        // Changed again while the user was deciding.
        std::fs::write(package.join("cli.js"), "evil").expect("program");
        assert!(grant_tool(&data, &second).is_err());
        let third = asks().expect("still asked");
        grant_tool(&data, &third).expect("grant");
        std::fs::write(package.join("other.js"), "evil").expect("other");
        std::fs::remove_file(&program).expect("remove");
        std::os::unix::fs::symlink("../server/other.js", &program).expect("link");
        assert!(asks().is_some(), "the link leads elsewhere");
    }

    #[test]
    fn a_program_belongs_to_the_project_by_name_and_by_target() {
        let dir = TestDir::with_prefix("lumen-tool-trust", "place");
        let (ws, other) = (dir.join("ws"), dir.join("other"));
        for folder in [&ws, &other] {
            std::fs::create_dir_all(folder).expect("folder");
            std::fs::write(folder.join("p"), "x").expect("program");
        }
        std::os::unix::fs::symlink(ws.join("p"), other.join("in")).expect("link");
        std::os::unix::fs::symlink(other.join("p"), ws.join("out")).expect("link");
        for (path, inside) in [
            (ws.join("p"), true),
            (ws.join("out"), true),
            (other.join("in"), true),
            (other.join("p"), false),
            (PathBuf::from("./p"), true),
        ] {
            assert_eq!(lies_in(&path, &ws), inside, "{}", path.display());
        }
    }
}
