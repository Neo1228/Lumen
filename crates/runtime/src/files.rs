//! All content names come from validated policy or a host-generated hex run id.
//! The database and private directories remain trusted, single-owner host state.
use crate::{Error, Result};
use hearth_core::{Instance, MAX_TEXT_BYTES, Observation, Proposal, Reason, note, sha256};
use rustix::fs::{self as unix, AtFlags, Mode, OFlags};
use std::{
    fs::{self, DirBuilder, File, Metadata},
    io::{self, Read, Seek, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
};

const STAGE: &str = "stage";
const WITNESS: &str = "witness";
const LOCK: &str = "owner.lock";
const DB: &str = "hearth.sqlite3";
const DIR_FLAGS: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY);

fn uid() -> u32 {
    rustix::process::geteuid().as_raw()
}
fn io_error(err: rustix::io::Errno) -> Error {
    Error::Io(err.into())
}

fn open(parent: &File, leaf: &str, flags: OFlags) -> io::Result<File> {
    let options = flags | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let handle = unix::openat(parent, leaf, options, Mode::from_raw_mode(0o600))?;
    Ok(handle.into())
}

fn private(meta: &Metadata, directory: bool) -> bool {
    let kind = if directory {
        meta.is_dir()
    } else {
        meta.is_file()
    };
    let mode = if directory { 0o700 } else { 0o600 };
    kind && meta.uid() == uid() && meta.mode() & 0o7777 == mode
}

fn root_fd(root: &Path) -> Result<File> {
    let fd: File = unix::open(
        root,
        DIR_FLAGS | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io_error)?
    .into();
    if !private(&fd.metadata()?, true) {
        return Err(Error::UnsafeStore);
    }
    Ok(fd)
}

fn same(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev() && a.ino() == b.ino()
}

pub(crate) struct Files {
    root: PathBuf,
    root_fd: File,
    stage: File,
    witness: File,
    _lock: File,
}

impl Files {
    pub(crate) fn attach(path: &Path, create: bool) -> Result<Self> {
        if create {
            DirBuilder::new().mode(0o700).create(path)?;
        }
        if path.components().as_path().is_symlink() {
            return Err(Error::UnsafeStore);
        }
        let root_fd = root_fd(path)?;
        let root = path.canonicalize()?;
        let displayed = root.to_str().ok_or(Error::UnsafeStore)?;
        if note(displayed.as_bytes()).is_err() || displayed.chars().any(char::is_control) {
            return Err(Error::UnsafeStore);
        }
        if !same(&root_fd.metadata()?, &root.metadata()?) {
            return Err(Error::UnsafeStore);
        }
        if create {
            for name in [STAGE, WITNESS] {
                unix::mkdirat(&root_fd, name, Mode::from_raw_mode(0o700)).map_err(io_error)?;
            }
            for name in [LOCK, DB] {
                open(&root_fd, name, OFlags::CREATE | OFlags::EXCL | OFlags::RDWR)?.sync_all()?;
            }
            root_fd.sync_all()?;
            File::open(root.parent().ok_or(Error::UnsafeStore)?)?.sync_all()?;
        }
        let lock = open(&root_fd, LOCK, OFlags::RDWR)?;
        let meta = lock.metadata()?;
        if !private(&meta, false) || meta.nlink() != 1 {
            return Err(Error::UnsafeStore);
        }
        lock.try_lock().map_err(|err| match err {
            fs::TryLockError::WouldBlock => Error::Busy,
            fs::TryLockError::Error(e) => Error::Io(e),
        })?;
        let db = open(&root_fd, DB, OFlags::RDONLY)?.metadata()?;
        if !private(&db, false) || db.nlink() != 1 {
            return Err(Error::UnsafeStore);
        }
        let stage = open(&root_fd, STAGE, DIR_FLAGS)?;
        let witness = open(&root_fd, WITNESS, DIR_FLAGS)?;
        Ok(Self {
            root,
            root_fd,
            stage,
            witness,
            _lock: lock,
        })
    }

    pub(crate) fn db_path(&self) -> PathBuf {
        self.root.join(DB)
    }
    pub(crate) fn destination(&self, p: &Proposal) -> PathBuf {
        self.root.join(STAGE).join(&p.target)
    }

    // Recheck directory identity at the actual use boundary, not just during open().
    pub(crate) fn instance(&self, id: &str) -> Result<Instance> {
        let root = self.root_fd.metadata()?;
        if !same(&root, &root_fd(&self.root)?.metadata()?) {
            return Err(Error::UnsafeStore);
        }
        let stage = self.stage.metadata()?;
        let witness = self.witness.metadata()?;
        for (name, meta) in [(STAGE, &stage), (WITNESS, &witness)] {
            if !private(meta, true)
                || meta.dev() != root.dev()
                || !same(meta, &open(&self.root_fd, name, DIR_FLAGS)?.metadata()?)
            {
                return Err(Error::UnsafeStore);
            }
        }
        Ok(Instance {
            id: id.to_string(),
            uid: uid(),
            root_device: root.dev(),
            root_inode: root.ino(),
            stage_inode: stage.ino(),
            witness_inode: witness.ino(),
            location_sha256: sha256(self.root.as_os_str().as_encoded_bytes()),
        })
    }

    pub(crate) fn check_instance(&self, expected: &Instance) -> Result<()> {
        if self.instance(&expected.id)? != *expected {
            return Err(Error::UnsafeStore);
        }
        Ok(())
    }

    pub(crate) fn prepare(&self, p: &Proposal, bytes: &[u8]) -> Result<()> {
        self.check_instance(&p.instance)?;
        p.verify_content(bytes)?;
        let mut file = open(
            &self.witness,
            &p.run_id,
            OFlags::RDWR | OFlags::CREATE | OFlags::EXCL,
        )?;
        file.write_all(bytes)?;
        file.sync_all()?;
        self.witness.sync_all()?;
        let meta = file.metadata()?;
        if !private(&meta, false) || meta.nlink() != 1 || meta.len() != p.bytes {
            return Err(Error::UnsafeStore);
        }
        file.rewind()?;
        let mut readback = Vec::with_capacity(bytes.len());
        file.take(MAX_TEXT_BYTES as u64 + 1)
            .read_to_end(&mut readback)?;
        p.verify_content(&readback)?;
        Ok(())
    }

    // linkat is create-only: an existing entry, even a dangling symlink, cannot be replaced.
    pub(crate) fn publish(&self, p: &Proposal) -> Result<()> {
        unix::linkat(
            &self.witness,
            p.run_id.as_str(),
            &self.stage,
            p.target.as_str(),
            AtFlags::empty(),
        )
        .map_err(io_error)?;
        Ok(())
    }

    pub(crate) fn sync_stage(&self) -> io::Result<()> {
        self.stage.sync_all()
    }

    /// Two names for a *single* inode establish a link, NOT a backup. The approved
    /// bytes are committed separately in SQLite; never infer authorship by content alone.
    pub(crate) fn observe(&self, p: &Proposal) -> std::result::Result<Observation, Reason> {
        self.check_instance(&p.instance)
            .map_err(|_| Reason::Namespace)?;
        let read = |dir: &File, name: &str| {
            open(dir, name, OFlags::RDONLY).map_err(|err| {
                if err.kind() == io::ErrorKind::NotFound {
                    Reason::Missing
                } else {
                    Reason::Inaccessible
                }
            })
        };
        let witness = read(&self.witness, &p.run_id)?;
        let file = read(&self.stage, &p.target)?;
        let meta = file.metadata().map_err(|_| Reason::Inaccessible)?;
        let pin = witness.metadata().map_err(|_| Reason::Inaccessible)?;
        if !same(&pin, &meta) {
            return Err(Reason::Namespace);
        }
        if !private(&meta, false) || meta.nlink() != 2 {
            return Err(Reason::Metadata);
        }
        let mut bytes = Vec::new();
        (&file)
            .take(MAX_TEXT_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Reason::Inaccessible)?;
        let after = file.metadata().map_err(|_| Reason::Inaccessible)?;
        if meta.len() != after.len()
            || after.len() != bytes.len() as u64
            || p.verify_content(&bytes).is_err()
        {
            return Err(Reason::Digest);
        }
        let observed = Observation {
            device: after.dev(),
            inode: after.ino(),
            uid: after.uid(),
            links: after.nlink(),
            mode: after.mode() & 0o7777,
            bytes: bytes.len() as u64,
            sha256: sha256(&bytes),
        };
        if !observed.matches(p) {
            return Err(Reason::Metadata);
        }
        Ok(observed)
    }
}
