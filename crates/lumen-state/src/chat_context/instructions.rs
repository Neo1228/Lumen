use super::*;

/// Base system prompt sent with every chat turn (memory and skills are appended separately).
pub(crate) fn base_system_prompt(cwd: &Path, mode: HarnessMode, goal: Option<&str>) -> String {
    let mut prompt = format!(
        "You are Lumen, a concise coding agent inside the Lumen native desktop app. Working directory: {}. Harness mode: {}. Inspect files before editing, keep changes minimal, and never reveal or request secrets.",
        cwd.display(),
        mode.label()
    );
    if mode == HarnessMode::Plan {
        prompt.push_str(
            " Plan mode is on: do not edit files or run commands. Investigate with the read-only tools, then reply with a numbered plan (files to change, what changes, risks) and wait for the user's go-ahead before any edit.",
        );
    }
    if let Some(goal) = goal.filter(|goal| !goal.trim().is_empty()) {
        prompt.push_str(
            " Standing goal for this session, which every reply works toward until it is met: ",
        );
        prompt.push_str(goal.trim());
        prompt.push('.');
        prompt.push_str(crate::goal_check::GOAL_CHECK_PROMPT);
    }
    prompt
}

// ---- workspace instructions ----

/// Project memory file names, in load order inside one directory.
pub(super) const INSTRUCTION_FILES: [&str; 3] = ["LUMEN.md", "AGENTS.md", "CLAUDE.md"];

/// Bytes read from an instructions file.
pub(super) const INSTRUCTION_BYTE_CAP: u64 = 64 * 1024;

/// Characters of one instructions file that reach the system prompt.
pub(super) const INSTRUCTION_CHAR_CAP: usize = 8000;

/// Characters all project memory files together may contribute to the system prompt.
pub(super) const MEMORY_TOTAL_CHAR_CAP: usize = 16_000;

/// One project memory file found in the workspace or one of its parents up to the repo root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MemoryFile {
    /// File name (`AGENTS.md`, `LUMEN.md`, `CLAUDE.md`).
    pub(crate) name: String,
    /// Path relative to the repository root (or the file name outside a repository).
    pub(crate) display: String,
    /// Full path on disk (shown in the Context panel).
    pub(crate) path: String,
    /// Bounded text included in the system prompt.
    pub(crate) text: String,
    /// True when the file was cut at the per-file or total cap.
    pub(crate) truncated: bool,
    /// Bytes in the source file (bounded read may be smaller).
    pub(crate) bytes: usize,
    /// The file differs from the approved one: `text` is the approved version (empty when that
    /// was not kept) until the user reviews the change.
    pub(crate) changed: bool,
}

/// The text of the instructions file `name` in `root`, or `None`. Only a regular file that
/// lives under `root` counts: a symlink (to `~/.ssh/id_rsa`, say), a directory or a special
/// file is ignored, and at most [`INSTRUCTION_BYTE_CAP`] bytes are read.
pub(super) fn read_instructions(root: &Path, name: &str) -> Option<String> {
    let path = root.join(name);
    if !fs::symlink_metadata(&path).ok()?.file_type().is_file() {
        return None;
    }
    let inside = lumen_common::paths::canonicalize(&path)
        .ok()
        .zip(lumen_common::paths::canonicalize(root).ok())
        .is_some_and(|(file, root)| file.starts_with(root));
    if !inside {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .ok()?
        .take(INSTRUCTION_BYTE_CAP)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Nearest ancestor with a `.git` directory or worktree pointer; `cwd` itself when outside a
/// repository (so no unrelated parent directory is read).
pub(super) fn repo_root_for(cwd: &Path) -> PathBuf {
    let mut dir = Some(cwd);
    while let Some(current) = dir {
        if current.join(".git").exists() {
            return current.to_path_buf();
        }
        dir = current.parent();
    }
    cwd.to_path_buf()
}

/// Directories from the repository root down to the workspace, plus any extra workspace parents
/// up to and including the root. An outside-repository workspace only reads itself.
pub(super) fn memory_dirs(cwd: &Path) -> Vec<PathBuf> {
    let root = repo_root_for(cwd);
    let mut chain = vec![cwd.to_path_buf()];
    let mut current = cwd.parent();
    while let Some(parent) = current {
        chain.push(parent.to_path_buf());
        if parent == root {
            break;
        }
        if parent.parent().is_none() {
            break;
        }
        current = parent.parent();
    }
    if root == cwd {
        chain.truncate(1);
    } else if chain.last() != Some(&root) {
        // `root` was not an ancestor after canonicalization differences: stay with the workspace.
        chain.truncate(1);
    }
    chain.reverse();
    chain
}

/// One instructions file found for a workspace, as it is on disk (bounded read).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InstructionFile {
    pub(crate) name: &'static str,
    /// Path relative to the repository root (or the file name outside a repository).
    pub(crate) display: String,
    pub(crate) path: PathBuf,
    pub(crate) text: String,
}

impl InstructionFile {
    pub(super) fn pin_item(&self) -> (String, Snapshot, PathBuf) {
        (
            content_pins::file_key(&self.path),
            Snapshot::of_text(self.name, &self.text),
            self.path.clone(),
        )
    }
}

/// The instructions files from the repository root down to the workspace (inclusive).
/// LUMEN.md, AGENTS.md and CLAUDE.md are all read when present; symlinks, escapes and blank
/// files are ignored.
pub(crate) fn instruction_files(cwd: &Path) -> Vec<InstructionFile> {
    let cwd = lumen_common::paths::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let root = repo_root_for(&cwd);
    let mut files = Vec::new();
    for dir in memory_dirs(&cwd) {
        for name in INSTRUCTION_FILES {
            let Some(text) = read_instructions(&dir, name) else {
                continue;
            };
            if text.trim().is_empty() {
                continue;
            }
            let path = dir.join(name);
            let display = path
                .strip_prefix(&root)
                .ok()
                .and_then(|relative| relative.to_str())
                .map(|relative| relative.replace('\\', "/"))
                .unwrap_or_else(|| name.to_owned());
            files.push(InstructionFile {
                name,
                display,
                path,
                text,
            });
        }
    }
    files
}

/// Cut each `(file, text to send, changed)` to the per-file and total caps.
pub(super) fn bounded_memory_files(
    files: impl Iterator<Item = (InstructionFile, String, bool)>,
) -> Vec<MemoryFile> {
    let mut out = Vec::new();
    let mut remaining = MEMORY_TOTAL_CHAR_CAP;
    for (file, text, changed) in files {
        if remaining == 0 {
            break;
        }
        let trimmed = text.trim();
        let cap = INSTRUCTION_CHAR_CAP.min(remaining);
        let truncated = trimmed.chars().count() > cap;
        let bounded = if truncated {
            truncate_output(trimmed, cap)
        } else {
            trimmed.to_owned()
        };
        remaining = remaining.saturating_sub(bounded.chars().count());
        out.push(MemoryFile {
            name: file.name.to_owned(),
            display: file.display,
            path: file.path.to_string_lossy().into_owned(),
            bytes: text.len(),
            text: bounded,
            truncated,
            changed,
        });
    }
    out
}

/// Bounded project memory files to send: a file that changed since it was approved contributes
/// its approved text.
pub(crate) fn pinned_memory_files(cwd: &Path, pins: &ContentPins) -> Vec<MemoryFile> {
    let files = instruction_files(cwd);
    let items: Vec<_> = files.iter().map(InstructionFile::pin_item).collect();
    let verdicts = pins.check_all(&items);
    bounded_memory_files(files.into_iter().zip(verdicts).map(|(file, verdict)| {
        let (text, changed) = match verdict {
            Verdict::Approved => (file.text.clone(), false),
            Verdict::Changed(pin) => (
                pin.files
                    .first()
                    .and_then(|approved| approved.text.clone())
                    .unwrap_or_default(),
                true,
            ),
            Verdict::Unreadable(_) => (String::new(), true),
        };
        (file, text, changed)
    }))
}

/// Names of the instructions files and indexed skills of `cwd` that are held back for review.
/// At most `budget` bytes of skills are hashed: a skill that does not fit is not named here
/// (the turn's own thread still checks it before it offers it).
pub(crate) fn held_content(cwd: &Path, pins: &ContentPins, budget: u64) -> Vec<String> {
    let files = instruction_files(cwd);
    let items: Vec<_> = files.iter().map(InstructionFile::pin_item).collect();
    let mut held: Vec<String> = files
        .into_iter()
        .zip(pins.check_all(&items))
        .filter(|(_, verdict)| verdict.held())
        .map(|(file, _)| file.display)
        .collect();
    let (skills, items) = index_candidates(cwd, budget);
    held.extend(
        skills
            .into_iter()
            .zip(pins.check_all(&items))
            .filter(|(_, verdict)| verdict.held())
            .map(|(skill, _)| skill.name),
    );
    held
}

pub(crate) fn compose_system_prompt(base: &str, cwd: &Path, pins: &ContentPins) -> String {
    let mut prompt = base.to_owned();
    for file in pinned_memory_files(cwd, pins) {
        if file.text.is_empty() {
            continue;
        }
        prompt = format!(
            "{prompt}\n\nWorkspace instructions from {}:\n{}",
            file.display, file.text
        );
    }
    if let Some(index) = skills_index(cwd, pins) {
        prompt.push_str("\n\n");
        prompt.push_str(&index);
    }
    prompt
}
