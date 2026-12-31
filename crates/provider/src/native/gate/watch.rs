//! The guarded files as they were before a call, and putting back what the call changed in them
//! without the user's say.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use lumen_common::guarded::{self, Watched};
use lumen_workspace::tool_pipeline::Reverted;

use super::keep::{Backup, Room};
use super::state::{Home, Kind, State};
use super::tree::Tree;
use super::write_whole;
use crate::native::paths::resolve_tool_path;
use crate::native::subagents::file_key;
use crate::native::user_input::Vault;
use crate::types::{ApprovalContext, ApprovalHook, ApprovalRequest};

/// Names spelled out in a question or a note; the rest are counted.
const NAMED: usize = 8;

/// A guarded file as it was.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Snapshot {
    pub(super) path: PathBuf,
    /// One spelling of the file `path` led to before the call.
    pub(super) identity: String,
    pub(super) state: State,
    home: Home,
}

impl Snapshot {
    pub(super) fn of(path: PathBuf) -> Self {
        Self {
            state: State::of(&path),
            identity: identity(&path),
            home: Home::of(&path),
            path,
        }
    }

    /// Put the file back as it was, when that is where it was.
    pub(super) fn restore(&self) -> std::io::Result<()> {
        self.home.check()?;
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

/// A guarded file outside the guarded folders. What Lumen itself writes there during the call
/// becomes the state to go back to.
struct Single {
    first: Snapshot,
    watched: Watched,
}

impl Single {
    fn of(first: Snapshot) -> Self {
        Self {
            watched: Watched::from(&first.path, first.state.content()),
            first,
        }
    }

    /// The file as the person or Lumen left it last.
    fn known(&self) -> Snapshot {
        let known = self.watched.known();
        let first = &self.first;
        Snapshot {
            path: first.path.clone(),
            identity: first.identity.clone(),
            state: if known == first.state.content() {
                first.state.clone()
            } else {
                first.state.holding(known)
            },
            home: first.home.clone(),
        }
    }

    /// What is there now, when neither the file nor the folder it is in is as it was, and not
    /// because Lumen wrote it.
    fn changed(&self) -> Option<State> {
        let now = State::of(&self.first.path);
        // What Lumen wrote is known by where the file really is.
        if self.first.home.moved() || self.watched.changed().is_some() {
            return Some(now);
        }
        // The content is right. Its type, its permissions and what cannot be read count too.
        let first = &self.first.state;
        let untouched = self.watched.known() == first.content() && now.content() == first.content();
        (untouched && now != *first).then_some(now)
    }
}

/// Remove whatever is at `path`; a link itself, not what it names.
pub(super) fn remove(path: &Path) -> std::io::Result<()> {
    let removed = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => {
            lumen_common::scratch::open_up(path);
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
    files: Vec<Single>,
    /// Folders in which everything counts: a new file and the folder itself too.
    trees: Vec<Tree>,
}

/// An exported [`Watch`].
#[derive(serde::Serialize)]
struct Kept<'a> {
    files: Vec<Snapshot>,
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
                .map(|path| Single::of(Snapshot::of(path)))
                .collect(),
            trees: folders.into_iter().map(Tree::of).collect(),
        }
    }

    /// The files as they were, for a turn that may end in a later run of the app.
    pub(crate) fn export(&self) -> Option<String> {
        serde_json::to_string(&Kept {
            files: self.files.iter().map(Single::known).collect(),
            trees: &self.trees,
        })
        .ok()
    }

    /// An exported watch. What Lumen itself wrote since counts as a change, because this run
    /// cannot tell it from the agent's.
    pub(crate) fn import(text: &str) -> Option<Self> {
        let Read { files, mut trees } = serde_json::from_str(text).ok()?;
        for tree in &mut trees {
            tree.read_generation();
        }
        Some(Self {
            data_dir: crate::mcp::config_dir(),
            files: files.into_iter().map(Single::of).collect(),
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
        let files: Vec<(&Single, State)> = self
            .files
            .iter()
            .filter(|file| written.is_none_or(|files| files.contains(&file.first.identity)))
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
        let mut asked: Vec<PathBuf> = files
            .iter()
            .map(|(file, _)| file.first.path.clone())
            .collect();
        for (_, changes) in &trees {
            asked.extend(changes.iter().map(|change| change.path.clone()));
        }
        let names = list(&asked);
        // What a refusal would lose for good is said before it is given.
        let mut room = Room::default();
        let mut lost: usize = files
            .iter()
            .filter(|(file, _)| file.first.home.check().is_ok())
            .map(|(file, _)| room.would_lose(&file.first.path))
            .sum();
        for (tree, changes) in &trees {
            lost += tree.would_lose(changes, &mut room);
        }
        // Neither is what it cannot undo.
        let ways = files.iter().map(|(file, _)| &file.first.home);
        let ways = ways.map(|home| home.check().is_err().then(|| home.why()));
        let ways: Vec<Option<String>> = ways
            .chain(trees.iter().map(|(tree, _)| tree.stuck()))
            .collect();
        let question = question(lost, &ways);
        if approved(what, &names, question, hook) {
            // Accounted for: another call watching the same files does not ask about it again.
            for (file, seen) in &files {
                guarded::accept(&file.first.path, &seen.content());
            }
            for (tree, _) in &trees {
                guarded::replaced(&tree.folder);
            }
            return None;
        }
        let mut undone = Undone::default();
        let mut backup = Backup::new(&self.data_dir, vault);
        for (file, seen) in &files {
            let Some(now) = file.changed() else {
                // Put right meanwhile.
                continue;
            };
            // Written again since the question: that is not what was refused, unless Lumen wrote
            // on top of it.
            if now != *seen && !guarded::is_own(&file.first.path) {
                undone.left(&file.first.path);
                continue;
            }
            if file.first.home.check().is_ok() {
                backup.keep(&file.first.path);
            }
            let known = file.known();
            match known.restore() {
                Ok(()) => {
                    guarded::accept(&known.path, &known.state.content());
                    undone.restored.push(known.path);
                }
                Err(error) => undone.failed(&file.first.path, &error),
            }
        }
        for (tree, changes) in &trees {
            tree.restore(changes, &mut backup, &mut undone);
            guarded::replaced(&tree.folder);
        }
        Some(undone.report(&names, &backup))
    }
}

/// The first names and how many more there are.
pub(super) fn list(paths: &[PathBuf]) -> String {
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

/// What the person has to know to decide: `lost` files are deleted without a copy, and each of
/// `ways` that says something leads to a place Lumen will not touch.
fn question(lost: usize, ways: &[Option<String>]) -> String {
    let stuck: BTreeSet<&str> = ways.iter().flatten().map(String::as_str).collect();
    let mut text =
        "These files decide what the agent may do. Allow keeps the change, also one you \
                    made yourself meanwhile"
            .to_owned();
    if ways.iter().any(Option::is_none) {
        let which = if stuck.is_empty() { "the" } else { "the other" };
        text.push_str(&format!("; deny puts {which} files back"));
    }
    text.push('.');
    if !stuck.is_empty() {
        let stuck: Vec<&str> = stuck.into_iter().collect();
        text.push_str(&format!(
            " Lumen cannot undo this: {}. Deny leaves that as it is, and the next call starts from \
             it. To undo it, stop the agent and put back yourself what was there.",
            stuck.join("; ")
        ));
    }
    if lost > 0 {
        text.push_str(&format!(
            " Lumen keeps a copy of what deny takes away, but not of {lost} of these files: there \
             are too many, or they are too large or cannot be read. Deny deletes those for good."
        ));
    }
    text
}

fn approved(what: &str, names: &str, question: String, hook: Option<&ApprovalHook>) -> bool {
    hook.is_some_and(|hook| {
        let request = ApprovalRequest {
            context: ApprovalContext {
                reason: Some(question),
                explicit: true,
                ..ApprovalContext::default()
            },
            ..ApprovalRequest::tool(what, format!("{what} changed protected files: {names}"))
        };
        hook(request).is_approved()
    })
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

    fn report(self, names: &str, backup: &Backup<'_>) -> Reverted {
        let mut note = if self.restored.is_empty() {
            format!("\n[the change to {names} was not approved]")
        } else {
            format!(
                "\n[the change to {} was not approved and has been undone{}]",
                list(&self.restored),
                backup.says()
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
