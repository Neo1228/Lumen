//! The guarded files as they were before a call, and putting back what the call changed in them
//! without the user's say.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use lumen_workspace::tool_pipeline::Reverted;

use super::state::{Kind, State};
use super::tree::Tree;
use super::write_whole;
use crate::native::paths::resolve_tool_path;
use crate::native::subagents::file_key;
use crate::native::user_input::Vault;
use crate::types::{ApprovalContext, ApprovalHook, ApprovalRequest};

/// Names spelled out in a question or a note; the rest are counted.
const NAMED: usize = 8;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Snapshot {
    pub(super) path: PathBuf,
    /// One spelling of the file `path` led to before the call.
    pub(super) identity: String,
    pub(super) state: State,
    #[serde(skip)]
    generation: u64,
}

impl Snapshot {
    pub(super) fn of(path: PathBuf) -> Self {
        Self {
            state: State::of(&path),
            generation: lumen_common::guarded::generation(&path),
            identity: identity(&path),
            path,
        }
    }

    /// The file is not as it was, and not because Lumen wrote it.
    fn changed(&self) -> Option<State> {
        if lumen_common::guarded::generation(&self.path) != self.generation {
            return None;
        }
        let now = State::of(&self.path);
        (now != self.state).then_some(now)
    }

    /// Put the file back as it was.
    pub(super) fn restore(&self) -> std::io::Result<()> {
        let State {
            kind, link, bytes, ..
        } = &self.state;
        #[cfg(unix)]
        if let Some(target) = link {
            remove(&self.path)?;
            return std::os::unix::fs::symlink(target, &self.path);
        }
        match (kind, bytes) {
            (Kind::Absent, _) => remove(&self.path),
            (Kind::File, Some(bytes)) if link.is_none() => {
                if let Some(parent) = self.path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                // Removed first when it is no plain file: writing through a link would change its
                // target, and a pipe would never take the bytes.
                if std::fs::symlink_metadata(&self.path).is_ok_and(|meta| !meta.is_file()) {
                    remove(&self.path)?;
                }
                write_whole(&self.path, bytes)?;
                self.state.set_mode(&self.path)
            }
            _ => Err(std::io::Error::other(
                "its former content was not kept, so it cannot be put back",
            )),
        }
    }
}

/// Remove whatever is at `path`; a link itself, not what it names.
pub(super) fn remove(path: &Path) -> std::io::Result<()> {
    let removed = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => {
            super::tree::open_up(path);
            std::fs::remove_dir_all(path)
        }
        Ok(_) => std::fs::remove_file(path),
        Err(error) => Err(error),
    };
    match removed {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// One spelling per file, through links and letter case.
pub(super) fn identity(path: &Path) -> String {
    let resolved = resolve_tool_path(Path::new("/"), &path.to_string_lossy(), true).ok();
    file_key(resolved.as_deref().unwrap_or(path))
}

/// The guarded files as they were before a call.
pub(crate) struct Watch {
    data_dir: PathBuf,
    files: Vec<Snapshot>,
    /// Folders in which everything counts: a new file and the folder itself too.
    trees: Vec<Tree>,
}

/// An exported [`Watch`].
#[derive(serde::Serialize)]
struct Kept<'a> {
    files: &'a [Snapshot],
    trees: &'a [Tree],
}

#[derive(serde::Deserialize)]
struct Read {
    files: Vec<Snapshot>,
    trees: Vec<Tree>,
}

impl Watch {
    /// Remember `files` and everything in `folders`.
    pub(super) fn of(data_dir: &Path, files: Vec<PathBuf>, folders: Vec<PathBuf>) -> Self {
        // A development folder may be a link: the link counts, and so does what it leads to.
        let led_to: Vec<PathBuf> = folders
            .iter()
            .filter(|folder| std::fs::symlink_metadata(folder).is_ok_and(|meta| meta.is_symlink()))
            .filter_map(|folder| lumen_common::paths::canonicalize(folder).ok())
            .collect();
        let mut folders = folders;
        folders.extend(led_to);
        let inside = |path: &PathBuf| folders.iter().any(|folder| path.starts_with(folder));
        Self {
            data_dir: data_dir.to_path_buf(),
            files: files
                .into_iter()
                .filter(|path| !inside(path))
                .map(Snapshot::of)
                .collect(),
            trees: folders.into_iter().map(Tree::of).collect(),
        }
    }

    /// The files as they were, for a turn that may end in a later run of the app.
    pub(crate) fn export(&self) -> Option<String> {
        serde_json::to_string(&Kept {
            files: &self.files,
            trees: &self.trees,
        })
        .ok()
    }

    /// An exported watch. What Lumen itself wrote since counts as a change, because this run
    /// cannot tell it from the agent's.
    pub(crate) fn import(text: &str) -> Option<Self> {
        let Read {
            mut files,
            mut trees,
        } = serde_json::from_str(text).ok()?;
        for file in &mut files {
            file.generation = lumen_common::guarded::generation(&file.path);
        }
        for tree in &mut trees {
            tree.read_generation();
        }
        Some(Self {
            data_dir: crate::mcp::config_dir(),
            files,
            trees,
        })
    }

    /// Keep the changes `what` made to guarded files only if the user approves them. `written`
    /// limits the look to the files a file tool named.
    pub(crate) fn settle(
        &self,
        what: &str,
        written: Option<&[String]>,
        hook: Option<&ApprovalHook>,
        vault: &Vault,
    ) -> Option<Reverted> {
        let files: Vec<(&Snapshot, State)> = self
            .files
            .iter()
            .filter(|file| written.is_none_or(|files| files.contains(&file.identity)))
            .filter_map(|file| Some((file, file.changed()?)))
            .collect();
        let trees: Vec<_> = self
            .trees
            .iter()
            .map(|tree| (tree, tree.changes(written)))
            .filter(|(_, changes)| !changes.is_empty())
            .collect();
        if files.is_empty() && trees.is_empty() {
            return None;
        }
        let mut asked: Vec<PathBuf> = files.iter().map(|(file, _)| file.path.clone()).collect();
        for (_, changes) in &trees {
            asked.extend(changes.iter().map(|change| change.path.clone()));
        }
        let names = list(&asked);
        if approved(what, &names, hook) {
            // Accounted for: another call watching the same files does not ask about it again.
            for (file, _) in &files {
                lumen_common::guarded::wrote(&file.path);
            }
            for (tree, _) in &trees {
                lumen_common::guarded::wrote(&tree.folder);
            }
            return None;
        }
        let mut undone = Undone::default();
        let backup = Backup {
            folder: self.data_dir.join("reverted"),
            vault,
        };
        for (file, seen) in &files {
            // Written again since the question: that is not what was refused.
            if file.changed().as_ref() != Some(seen) {
                undone.left(&file.path);
                continue;
            }
            let kept = backup.keep(&file.path);
            match file.restore() {
                Ok(()) => {
                    lumen_common::guarded::wrote(&file.path);
                    undone.restored.push(file.path.clone());
                    undone.kept(&file.path, kept);
                }
                Err(error) => undone.failed(&file.path, &error),
            }
        }
        for (tree, changes) in &trees {
            tree.restore(changes, &backup, &mut undone);
            lumen_common::guarded::wrote(&tree.folder);
        }
        Some(undone.report(&names, &backup.folder))
    }
}

/// The first names and how many more there are.
fn list(paths: &[PathBuf]) -> String {
    let mut names: Vec<String> = paths
        .iter()
        .take(NAMED)
        .map(|path| path.display().to_string())
        .collect();
    if paths.len() > NAMED {
        names.push(format!("and {} more", paths.len() - NAMED));
    }
    names.join(", ")
}

fn approved(what: &str, names: &str, hook: Option<&ApprovalHook>) -> bool {
    hook.is_some_and(|hook| {
        let request = ApprovalRequest {
            context: ApprovalContext {
                reason: Some(
                    "These files decide what the agent may do. Allow keeps the change, also \
                     one you made yourself meanwhile; deny puts the files back."
                        .to_owned(),
                ),
                explicit: true,
                ..ApprovalContext::default()
            },
            ..ApprovalRequest::tool(what, format!("{what} changed protected files: {names}"))
        };
        hook(request).is_approved()
    })
}

/// Where the content that a refusal takes away is kept.
pub(super) struct Backup<'a> {
    folder: PathBuf,
    vault: &'a Vault,
}

impl Backup<'_> {
    /// Keep a copy of what is at `path` now.
    pub(super) fn keep(&self, path: &Path) -> std::io::Result<()> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        if let Some(bytes) = &State::of(path).bytes {
            std::fs::create_dir_all(&self.folder)?;
            let name = path
                .file_name()
                .map_or_else(Default::default, |name| name.to_string_lossy());
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            // The copy stays on disk: a secret the command wrote there is masked in it.
            std::fs::write(
                self.folder
                    .join(format!("{}-{number}-{name}", std::process::id())),
                self.vault.masked(bytes),
            )?;
        }
        Ok(())
    }
}

/// What a refusal came to.
#[derive(Default)]
pub(super) struct Undone {
    pub(super) restored: Vec<PathBuf>,
    problems: Vec<String>,
}

impl Undone {
    pub(super) fn left(&mut self, path: &Path) {
        self.problems.push(format!(
            "{} changed again meanwhile and was left as it is",
            path.display()
        ));
    }

    pub(super) fn failed(&mut self, path: &Path, error: &std::io::Error) {
        self.problems.push(format!("{}: {error}", path.display()));
    }

    /// A backup that cannot be written does not keep a refused change in place.
    pub(super) fn kept(&mut self, path: &Path, kept: std::io::Result<()>) {
        if let Err(error) = kept {
            self.problems.push(format!(
                "{}: restored, but the replaced content could not be kept: {error}",
                path.display()
            ));
        }
    }

    fn report(self, names: &str, kept_in: &Path) -> Reverted {
        let mut note = if self.restored.is_empty() {
            format!("\n[the change to {names} was not approved]")
        } else {
            format!(
                "\n[the change to {} was not approved and has been undone; the replaced content \
                 is kept in {}]",
                list(&self.restored),
                kept_in.display()
            )
        };
        if !self.problems.is_empty() {
            let more = self.problems.len().saturating_sub(NAMED);
            let mut shown: Vec<String> = self.problems.into_iter().take(NAMED).collect();
            if more > 0 {
                shown.push(format!("and {more} more"));
            }
            note.push_str(&format!("\n[could not restore: {}]", shown.join("; ")));
        }
        Reverted {
            paths: self.restored,
            note,
        }
    }
}
