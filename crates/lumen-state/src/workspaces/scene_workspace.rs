//! The folder a scene window shows when nothing gave it a workspace.
//!
//! The launch folder may be a checkout with uncommitted work, and a folder under `TMPDIR` would
//! put a machine-dependent path on screen. So the folder has one short, fixed path: a clean
//! repository of fixed files, shared by every render and put in place in one rename.

use std::path::{Path, PathBuf};

use crate::State;

/// The files the editor, viewer and centre-tab scenes open.
/// Lines of declarations above the functions of a code file.
const DECLARATIONS: usize = 80;

const FILES: [(&str, &str); 6] = [
    ("README.md", "# Workspace\n\nA small project.\n"),
    ("Cargo.toml", "[package]\nname = \"workspace\"\n"),
    (
        "docs/guide/files.md",
        "# Files\n\nThe workspace is fixed.\n",
    ),
    (
        "crates/framework/src/lib.rs",
        "pub fn total() -> u32 {\n    let a = 1;\n    let b = 2;\n    a + b\n}\n\npub fn line_count(text: &str) -> usize {\n    text.lines().count()\n}\n",
    ),
    (
        "crates/lumen-editor/src/fold.rs",
        "pub fn fold_ranges(lines: &[String]) -> Vec<(usize, usize)> {\n    let mut stack = Vec::new();\n    let mut ranges = Vec::new();\n    for (index, line) in lines.iter().enumerate() {\n        for ch in line.chars() {\n            if ch == '{' {\n                stack.push(index);\n            } else if ch == '}'\n                && let Some(open) = stack.pop()\n            {\n                ranges.push((open, index));\n            }\n        }\n    }\n    ranges\n}\n\npub fn line_count(text: &str) -> usize {\n    text.lines().count()\n}\n",
    ),
    (
        "assets/lumen-mark.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\"><circle cx=\"32\" cy=\"32\" r=\"24\" fill=\"#7c6cf0\"/></svg>\n",
    ),
];

/// The pictures the image scenes open.
const IMAGES: [(&str, &[u8]); 4] = [
    (
        "crates/lumen-editor/tests/fixtures/photo.jpg",
        include_bytes!("../../../lumen-editor/tests/fixtures/photo.jpg"),
    ),
    (
        "crates/lumen-editor/tests/fixtures/photo.webp",
        include_bytes!("../../../lumen-editor/tests/fixtures/photo.webp"),
    ),
    (
        "crates/lumen-editor/tests/fixtures/tiles.gif",
        include_bytes!("../../../lumen-editor/tests/fixtures/tiles.gif"),
    ),
    (
        "crates/lumen-editor/tests/fixtures/tiles.png",
        include_bytes!("../../../lumen-editor/tests/fixtures/tiles.png"),
    ),
];

/// `git` for a scene repository: fixed identity and dates, none of the machine's settings.
pub(crate) fn scene_git(root: &Path, args: &[&str]) -> std::io::Result<()> {
    let mut command = lumen_common::proc::git_command();
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
    ] {
        command.env_remove(name);
    }
    let status = command
        .current_dir(root)
        .args(args)
        .env("HOME", root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", root.join(".git/no-global-config"))
        .env("GIT_AUTHOR_NAME", "Mina Park")
        .env("GIT_AUTHOR_EMAIL", "mina@host.invalid")
        .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
        .env("GIT_COMMITTER_NAME", "Mina Park")
        .env("GIT_COMMITTER_EMAIL", "mina@host.invalid")
        .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("git failed"))
    }
}

fn contents(name: &str, text: &str) -> String {
    if !name.ends_with(".rs") {
        return text.to_owned();
    }
    let mut out = String::from("//! Part of the scene workspace.\n\n");
    for part in 0..DECLARATIONS {
        out.push_str(&format!("mod part_{part:02};\n"));
    }
    out.push('\n');
    out.push_str(text);
    out
}

fn all_files() -> impl Iterator<Item = (&'static str, Vec<u8>)> {
    let texts = FILES
        .iter()
        .map(|(name, text)| (*name, contents(name, text).into_bytes()));
    texts.chain(IMAGES.iter().map(|(name, bytes)| (*name, bytes.to_vec())))
}

fn is_current(root: &Path) -> bool {
    root.join(".git/index").is_file()
        && all_files()
            .all(|(name, bytes)| std::fs::read(root.join(name)).is_ok_and(|old| old == bytes))
}

/// Make `root` the committed fixture repository. It is built beside `root` and renamed into
/// place, so a render running at the same time sees all of it or none.
fn prepare(root: &Path) -> std::io::Result<()> {
    static BUILDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let parent = root
        .parent()
        .ok_or_else(|| std::io::Error::other("no parent"))?;
    // Someone else's link at the shared path must not redirect the writes.
    for dir in [parent, root] {
        if std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_symlink()) {
            return Err(std::io::Error::other("the scene folder is a link"));
        }
    }
    if is_current(root) {
        return Ok(());
    }
    let build = BUILDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let staging = parent.join(format!(".build-{}-{build}", std::process::id()));
    for (name, bytes) in all_files() {
        let path = staging.join(name);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, bytes)?;
    }
    scene_git(
        &staging,
        &["init", "--quiet", "--template=", "--initial-branch=main"],
    )?;
    scene_git(&staging, &["config", "core.autocrlf", "false"])?;
    scene_git(&staging, &["add", "."])?;
    scene_git(&staging, &["commit", "--quiet", "-m", "Add the workspace"])?;
    // An older build's folder makes way; another render's current one stays.
    if !is_current(root) {
        let _ = std::fs::remove_dir_all(root);
    }
    let renamed = std::fs::rename(&staging, root);
    let _ = std::fs::remove_dir_all(&staging);
    if is_current(root) { Ok(()) } else { renamed }
}

impl State {
    /// Move a window that sits in the launch folder to the fixed scene folder, or to one under
    /// its data dir when the fixed one cannot be written.
    pub(crate) fn leave_launch_folder(&mut self) {
        if !std::env::current_dir().is_ok_and(|launch| launch == self.ws.cwd) {
            return;
        }
        let shared = if cfg!(unix) {
            PathBuf::from("/tmp")
        } else {
            std::env::temp_dir()
        }
        .join("lumen-scene")
        .join("workspace");
        let own = self.host.data_dir.join("workspace");
        for root in [shared, own] {
            if prepare(&root).is_ok() {
                self.ws.cwd = root;
                self.invalidate_workspace_branch();
                return;
            }
        }
    }
}
