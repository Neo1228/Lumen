//! The guarded files as they were before a call, and putting back what the call changed in them
//! without the user's say.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use lumen_workspace::tool_pipeline::Reverted;

use super::write_whole;
use crate::native::paths::resolve_tool_path;
use crate::native::subagents::file_key;
use crate::native::user_input::Vault;
use crate::types::{ApprovalContext, ApprovalHook, ApprovalRequest};

/// Largest guarded file that is compared and restored.
const MAX_GUARDED_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
struct State {
    /// Where the path points when it is a symlink.
    link: Option<PathBuf>,
    /// `None` without a readable file.
    bytes: Option<Vec<u8>>,
    /// Whether the file is a program; the systems that do not say never have one.
    program: bool,
}

impl State {
    fn of(path: &Path) -> Self {
        let meta = std::fs::metadata(path)
            .ok()
            .filter(|meta| meta.is_file() && meta.len() <= MAX_GUARDED_BYTES);
        let program = meta.as_ref().is_some_and(is_program);
        let bytes = meta.and_then(|_| std::fs::read(path).ok());
        Self {
            link: std::fs::read_link(path).ok(),
            bytes,
            program,
        }
    }
}

/// Whether anyone may run the file.
fn is_program(meta: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

/// Make the file at `path` a program, or make it none.
#[cfg(unix)]
fn set_program(path: &Path, program: bool) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = std::fs::metadata(path)?.permissions().mode();
    let mode = if program { mode | 0o100 } else { mode & !0o111 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

struct Snapshot {
    path: PathBuf,
    /// One spelling of the file `path` led to before the call.
    identity: String,
    state: State,
    generation: u64,
}

impl Snapshot {
    fn of(path: PathBuf) -> Self {
        Self {
            state: State::of(&path),
            generation: lumen_common::guarded::generation(&path),
            identity: identity(&path),
            path,
        }
    }

    /// A file of a guarded folder that was not there before.
    fn absent(path: PathBuf) -> Self {
        Self {
            state: State {
                link: None,
                bytes: None,
                program: false,
            },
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
}

/// One spelling per file, through links and letter case.
pub(super) fn identity(path: &Path) -> String {
    let resolved = resolve_tool_path(Path::new("/"), &path.to_string_lossy(), true).ok();
    file_key(resolved.as_deref().unwrap_or(path))
}

/// Whether Lumen replaced `folder` since it did so `generation` times.
fn replaced(folder: &Path, generation: u64) -> bool {
    lumen_common::guarded::generation(folder) != generation
}

fn with_generation(folders: Vec<PathBuf>) -> Vec<(PathBuf, u64)> {
    folders
        .into_iter()
        .map(|folder| {
            let generation = lumen_common::guarded::generation(&folder);
            (folder, generation)
        })
        .collect()
}

/// The guarded files as they were before a call.
pub(crate) struct Watch {
    data_dir: PathBuf,
    files: Vec<Snapshot>,
    /// Folders in which a new file is a change too, with how often Lumen replaced each.
    folders: Vec<(PathBuf, u64)>,
}

/// The files below `folder`, links not followed. More than a plugin may have are not told apart
/// from the plugin having changed, which the gates see by themselves.
fn files_below(folder: &Path) -> Vec<PathBuf> {
    const MOST: usize = 1024;
    let mut files = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                Ok(_) => files.push(entry.path()),
                Err(_) => {}
            }
            if files.len() + folders.len() >= MOST {
                return files;
            }
        }
    }
    files
}

/// One guarded file of an exported [`Watch`].
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    path: PathBuf,
    identity: String,
    link: Option<PathBuf>,
    bytes: Option<Vec<u8>>,
    #[serde(default)]
    program: bool,
    /// This is a folder whose files are entries of their own.
    #[serde(default)]
    folder: bool,
}

impl Watch {
    /// Remember `files` and everything in `folders`.
    pub(super) fn of(data_dir: &Path, files: Vec<PathBuf>, folders: Vec<PathBuf>) -> Self {
        let mut files = files;
        files.extend(folders.iter().flat_map(|folder| files_below(folder)));
        files.sort();
        files.dedup();
        Self {
            data_dir: data_dir.to_path_buf(),
            files: files.into_iter().map(Snapshot::of).collect(),
            folders: with_generation(folders),
        }
    }

    /// The files that appeared in the guarded folders. A folder Lumen replaced meanwhile has none.
    fn added(&self) -> Vec<Snapshot> {
        self.folders
            .iter()
            .filter(|(folder, generation)| !replaced(folder, *generation))
            .flat_map(|(folder, _)| files_below(folder))
            .filter(|path| !self.files.iter().any(|file| file.path == *path))
            .map(Snapshot::absent)
            .collect()
    }

    /// Whether Lumen itself replaced the folder that holds `path`, as an update of a plugin does.
    fn in_replaced(&self, path: &Path) -> bool {
        self.folders
            .iter()
            .any(|(folder, generation)| path.starts_with(folder) && replaced(folder, *generation))
    }

    /// The files as they were, for a turn that may end in a later run of the app.
    pub(crate) fn export(&self) -> Option<String> {
        let kept: Vec<Kept> = self
            .files
            .iter()
            .map(|file| Kept {
                path: file.path.clone(),
                identity: file.identity.clone(),
                link: file.state.link.clone(),
                bytes: file.state.bytes.clone(),
                program: file.state.program,
                folder: false,
            })
            .chain(self.folders.iter().map(|(folder, _)| Kept {
                path: folder.clone(),
                identity: String::new(),
                link: None,
                bytes: None,
                program: false,
                folder: true,
            }))
            .collect();
        serde_json::to_string(&kept).ok()
    }

    /// An exported watch. What Lumen itself wrote since counts as a change, because this run
    /// cannot tell it from the agent's.
    pub(crate) fn import(text: &str) -> Option<Self> {
        let kept: Vec<Kept> = serde_json::from_str(text).ok()?;
        let (folders, kept): (Vec<Kept>, Vec<Kept>) =
            kept.into_iter().partition(|entry| entry.folder);
        Some(Self {
            data_dir: crate::mcp::config_dir(),
            folders: with_generation(folders.into_iter().map(|entry| entry.path).collect()),
            files: kept
                .into_iter()
                .map(|file| Snapshot {
                    generation: lumen_common::guarded::generation(&file.path),
                    identity: file.identity,
                    state: State {
                        link: file.link,
                        bytes: file.bytes,
                        program: file.program,
                    },
                    path: file.path,
                })
                .collect(),
        })
    }
}

impl Watch {
    /// Keep the changes `what` made to guarded files only if the user approves them. `written`
    /// limits the look to the files a file tool named.
    pub(crate) fn settle(
        &self,
        what: &str,
        written: Option<&[String]>,
        hook: Option<&ApprovalHook>,
        vault: &Vault,
    ) -> Option<Reverted> {
        let added = self.added();
        let changed: Vec<(&Snapshot, State)> = self
            .files
            .iter()
            .filter(|file| !self.in_replaced(&file.path))
            .chain(&added)
            .filter(|file| written.is_none_or(|files| files.contains(&file.identity)))
            .filter_map(|file| Some((file, file.changed()?)))
            .collect();
        if changed.is_empty() {
            return None;
        }
        let list = |paths: &[PathBuf]| {
            paths
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let asked: Vec<PathBuf> = changed.iter().map(|(file, _)| file.path.clone()).collect();
        let names = list(&asked);
        let approved = hook.is_some_and(|hook| {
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
        });
        if approved {
            // Accounted for: another call watching the same files does not ask about it again.
            for path in &asked {
                lumen_common::guarded::wrote(path);
            }
            return None;
        }
        let mut restored = Vec::new();
        let mut problems = Vec::new();
        for (file, seen) in &changed {
            // Written again since the question: that is not what was refused.
            if file.changed().as_ref() != Some(seen) {
                problems.push(format!(
                    "{} changed again meanwhile and was left as it is",
                    file.path.display()
                ));
                continue;
            }
            match self.restore(file, vault) {
                Ok(backup) => {
                    lumen_common::guarded::wrote(&file.path);
                    restored.push(file.path.clone());
                    if let Some(error) = backup {
                        problems.push(format!(
                            "{}: restored, but the replaced content could not be kept: {error}",
                            file.path.display()
                        ));
                    }
                }
                Err(error) => problems.push(format!("{}: {error}", file.path.display())),
            }
        }
        let mut note = if restored.is_empty() {
            format!("\n[the change to {names} was not approved]")
        } else {
            format!(
                "\n[the change to {} was not approved and has been undone; the replaced content \
                 is kept in {}]",
                list(&restored),
                self.data_dir.join("reverted").display()
            )
        };
        if !problems.is_empty() {
            note.push_str(&format!("\n[could not restore: {}]", problems.join("; ")));
        }
        Some(Reverted {
            paths: restored,
            note,
        })
    }

    /// Keep a copy of what is there now.
    fn keep_replaced(&self, file: &Snapshot, vault: &Vault) -> std::io::Result<()> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let now = State::of(&file.path);
        if let Some(bytes) = &now.bytes {
            let folder = self.data_dir.join("reverted");
            std::fs::create_dir_all(&folder)?;
            let name = file
                .path
                .file_name()
                .map_or_else(Default::default, |name| name.to_string_lossy());
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            // The copy stays on disk: a secret the command wrote there is masked in it.
            std::fs::write(
                folder.join(format!("{}-{number}-{name}", std::process::id())),
                vault.masked(bytes),
            )?;
        }
        Ok(())
    }

    /// Put the file back. A backup that cannot be written does not keep a refused change in
    /// place; its error is returned beside the success.
    fn restore(&self, file: &Snapshot, vault: &Vault) -> std::io::Result<Option<std::io::Error>> {
        let backup = self.keep_replaced(file, vault).err();
        let remove = || match std::fs::remove_file(&file.path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
        #[cfg(unix)]
        if let Some(target) = &file.state.link {
            remove()?;
            std::os::unix::fs::symlink(target, &file.path)?;
            return Ok(backup);
        }
        match &file.state.bytes {
            Some(bytes) => {
                if let Some(parent) = file.path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                // Removed first when it is a link: writing through it would change its target.
                if std::fs::symlink_metadata(&file.path).is_ok_and(|meta| meta.is_symlink()) {
                    remove()?;
                }
                write_whole(&file.path, bytes)?;
                #[cfg(unix)]
                set_program(&file.path, file.state.program)?;
            }
            None => remove()?,
        }
        Ok(backup)
    }
}
