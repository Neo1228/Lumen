//! What is at a guarded path: whether anything is, of which type, and its content.

use lumen_common::guarded::Content;
use std::fs::Metadata;
use std::path::{Path, PathBuf};

/// Largest guarded file that is compared and restored.
pub(super) const MAX_GUARDED_BYTES: u64 = 16 * 1024 * 1024;

/// Where the folder of a guarded path really is. A command may put a link in the place of any
/// folder above the path; Lumen would then write to and remove from another folder, outside the
/// sandbox that kept the command away from it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Home {
    folder: PathBuf,
    /// `None` when that cannot be told.
    pub(super) real: Option<PathBuf>,
    /// The links on the way to it, and where they led.
    links: Vec<(PathBuf, PathBuf)>,
}

/// The links among `folder` and the folders above it, the highest first.
fn links(folder: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut found: Vec<_> = folder
        .ancestors()
        .filter_map(|path| Some((path.to_path_buf(), std::fs::read_link(path).ok()?)))
        .collect();
    found.reverse();
    found
}

impl Home {
    pub(super) fn of(path: &Path) -> Self {
        let folder = path.parent().unwrap_or(path).to_path_buf();
        Self {
            real: real(&folder),
            links: links(&folder),
            folder,
        }
    }

    /// The path leads to another folder than it did.
    pub(super) fn moved(&self) -> bool {
        real(&self.folder) != self.real
    }

    /// # Errors
    /// Nothing may be written or removed there.
    pub(super) fn check(&self) -> std::io::Result<()> {
        if self.real.is_some() && !self.moved() {
            Ok(())
        } else {
            Err(moved(&self.why()))
        }
    }

    /// What is wrong with the way to the folder, for the person who has to put it right.
    pub(super) fn why(&self) -> String {
        let new = links(&self.folder)
            .into_iter()
            .find(|link| !self.links.contains(link));
        match new {
            Some((link, target)) => {
                format!("{} is now a link to {}", link.display(), target.display())
            }
            None => format!("{} now leads elsewhere", self.folder.display()),
        }
    }
}

pub(super) fn moved(why: &str) -> std::io::Error {
    std::io::Error::other(format!(
        "{why}, so nothing was written or removed there; put back yourself what was there"
    ))
}

/// `path` without links, also while its last folders do not exist. `None` for a link that leads
/// nowhere and for what cannot be looked at.
pub(super) fn real(path: &Path) -> Option<PathBuf> {
    let mut missing = Vec::new();
    let mut at = path;
    loop {
        match std::fs::symlink_metadata(at) {
            Ok(_) => {
                let mut found = lumen_common::paths::canonicalize(at).ok()?;
                found.extend(missing.iter().rev());
                return Some(found);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                missing.push(at.file_name()?);
                at = at.parent()?;
            }
            Err(_) => return None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum Kind {
    /// Nothing is there.
    Absent,
    File,
    Folder,
    /// A pipe, a socket, a device, a link to nothing, or a path that cannot be looked at.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct State {
    /// The type, a link followed.
    pub(super) kind: Kind,
    /// Where the path points when it is a symlink.
    pub(super) link: Option<PathBuf>,
    /// The content of a file that could be read.
    pub(super) bytes: Option<Vec<u8>>,
    /// Tells what could not be read from what is there later. Equal only when nothing touched it.
    trace: Option<Trace>,
    /// Whether the file is a program; the systems that do not say never have one.
    program: bool,
    /// The permission bits, for putting the file back.
    mode: Mode,
}

/// Permission bits. They are no change by themselves: only [`State::program`] is, and a file that
/// can no longer be read.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Mode(Option<u32>);

impl PartialEq for Mode {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for Mode {}

/// The numbers that change whenever a path is written, replaced or given other permissions.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Trace(Vec<i64>);

impl Trace {
    /// Of the path itself, a link not followed.
    pub(super) fn of(path: &Path) -> Option<Self> {
        std::fs::symlink_metadata(path)
            .ok()
            .map(|meta| Self::from(&meta))
    }

    fn from(meta: &Metadata) -> Self {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            Self(vec![
                meta.dev().cast_signed(),
                meta.ino().cast_signed(),
                i64::from(meta.mode()),
                meta.size().cast_signed(),
                meta.mtime(),
                meta.mtime_nsec(),
                meta.ctime(),
                meta.ctime_nsec(),
            ])
        }
        #[cfg(not(unix))]
        {
            let written = meta
                .modified()
                .ok()
                .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(-1, |at| i64::try_from(at.as_nanos()).unwrap_or(i64::MAX));
            Self(vec![
                meta.len().cast_signed(),
                written,
                i64::from(meta.is_dir()),
                i64::from(meta.is_file()),
            ])
        }
    }
}

impl State {
    /// The part of it that [`lumen_common::guarded`] keeps.
    pub(super) fn content(&self) -> Content {
        Content {
            link: self.link.clone(),
            bytes: self.bytes.clone(),
        }
    }

    /// The state after Lumen wrote `content` there.
    pub(super) fn holding(&self, content: Content) -> Self {
        let Content { link, bytes } = content;
        Self {
            kind: if bytes.is_some() {
                Kind::File
            } else {
                Kind::Absent
            },
            link,
            bytes,
            trace: None,
            program: self.program,
            mode: self.mode,
        }
    }

    pub(super) fn of(path: &Path) -> Self {
        use std::io::Read as _;
        let link = std::fs::read_link(path).ok();
        let nothing = |kind| Self {
            kind,
            link: link.clone(),
            bytes: None,
            trace: None,
            program: false,
            mode: Mode::default(),
        };
        let meta = match std::fs::metadata(path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && link.is_none() => {
                return nothing(Kind::Absent);
            }
            Err(_) => return nothing(Kind::Other),
        };
        if meta.is_dir() {
            return nothing(Kind::Folder);
        }
        if !meta.is_file() {
            return Self {
                trace: Some(Trace::from(&meta)),
                ..nothing(Kind::Other)
            };
        }
        let mut bytes = Vec::new();
        let read = lumen_common::scratch::open_regular(path)
            .and_then(|file| file.take(MAX_GUARDED_BYTES + 1).read_to_end(&mut bytes));
        let whole = read.is_ok() && bytes.len() as u64 <= MAX_GUARDED_BYTES;
        Self {
            trace: (!whole).then(|| Trace::from(&meta)),
            bytes: whole.then_some(bytes),
            program: is_program(&meta),
            mode: mode_of(&meta),
            ..nothing(Kind::File)
        }
    }

    /// Give the file at `path` the permissions it had.
    pub(super) fn set_mode(&self, path: &Path) -> std::io::Result<()> {
        #[cfg(unix)]
        if let Some(mode) = self.mode.0 {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
        }
        #[cfg(not(unix))]
        let _ = path;
        Ok(())
    }
}

fn is_program(meta: &Metadata) -> bool {
    mode_of(meta).0.is_some_and(|mode| mode & 0o111 != 0)
}

fn mode_of(meta: &Metadata) -> Mode {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        Mode(Some(meta.permissions().mode() & 0o7777))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        Mode(None)
    }
}
