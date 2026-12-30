//! Watching the git refs of a repository.

use super::*;

/// Largest file whose bytes a ref listing compares: a loose ref is one object id and a newline.
pub(super) const REF_CONTENT_MAX: u64 = 256;

/// A ref folder entry. Windows stamps file times from a clock that moves about every 15 ms, so
/// two same-length refs written inside one tick have equal stamps; their bytes still differ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RefEntry {
    pub(super) stamp: FileStamp,
    pub(super) content: Option<u64>,
}

#[derive(Debug, Default)]
pub(super) struct RefDir {
    pub(super) mtime: Option<SystemTime>,
    /// See [`DirRecord::settled`].
    pub(super) settled: bool,
    pub(super) entries: BTreeMap<OsString, RefEntry>,
}

/// The ref the upstream of `branch` is tracked in, from the text of a repository's config,
/// assuming the default fetch refspec.
pub(super) fn upstream_ref(config: &str, branch: &str) -> Option<String> {
    let header = format!("[branch \"{branch}\"]");
    let (mut inside, mut remote, mut merge) = (false, None, None);
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == header;
        } else if inside && let Some((key, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"');
            match key.trim().to_ascii_lowercase().as_str() {
                "remote" => remote = Some(value),
                "merge" => merge = Some(value),
                _ => {}
            }
        }
    }
    let (remote, merge) = (remote?, merge?);
    if remote == "." {
        return Some(merge.to_owned());
    }
    let name = merge.strip_prefix("refs/heads/")?;
    Some(format!("refs/remotes/{remote}/{name}"))
}

/// Loose refs and their logs. Git replaces a ref by renaming a lock file over it, which
/// touches the folder's mtime, so one stat per folder finds the change.
#[derive(Debug)]
pub(super) struct RefWatch {
    pub(super) git: PathBuf,
    pub(super) shared: PathBuf,
    pub(super) dirs: BTreeMap<PathBuf, RefDir>,
    /// Some folder is left out because of [`MAX_REF_DIRS`].
    pub(super) overflow: bool,
    /// Stamps of `HEAD` and `config` that `named` was worked out from.
    pub(super) named_from: (Option<FileStamp>, Option<FileStamp>),
    /// The current branch's ref and its upstream's, checked by name after an overflow.
    pub(super) named: Vec<(PathBuf, Option<RefEntry>)>,
}

impl RefEntry {
    pub(super) fn read(path: &Path, meta: &fs::Metadata) -> Self {
        let content = (meta.is_file() && meta.len() <= REF_CONTENT_MAX)
            .then(|| fs::read(path).ok())
            .flatten()
            .map(|bytes| {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                bytes.hash(&mut hasher);
                hasher.finish()
            });
        Self {
            stamp: stamp_of(meta),
            content,
        }
    }

    pub(super) fn at(path: &Path) -> Option<Self> {
        fs::metadata(path).ok().map(|meta| Self::read(path, &meta))
    }
}

impl RefDir {
    /// List `dir`, leaving out Git's `*.lock` files. A missing folder lists as empty.
    pub(super) fn read(dir: &Path) -> Self {
        // Before the listing, so an entry added during it changes what is compared later.
        let (mtime, settled) = fs::metadata(dir)
            .ok()
            .map_or((None, false), |meta| dir_clock(&meta));
        let entries = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| {
                Path::new(&entry.file_name())
                    .extension()
                    .is_none_or(|end| end != "lock")
            })
            .take(MAX_ENTRIES_PER_DIR)
            .filter_map(|entry| {
                let path = entry.path();
                let meta = fs::symlink_metadata(&path).ok()?;
                (!meta.is_symlink()).then(|| (entry.file_name(), RefEntry::read(&path, &meta)))
            })
            .collect();
        Self {
            mtime,
            settled,
            entries,
        }
    }

    pub(super) fn folders<'a>(&'a self, dir: &'a Path) -> impl Iterator<Item = PathBuf> + 'a {
        self.entries
            .iter()
            .filter(|(_, entry)| entry.stamp.is_dir)
            .map(move |(name, _)| dir.join(name))
    }
}

impl RefWatch {
    pub(super) fn new(git: PathBuf, shared: PathBuf) -> Self {
        let mut watch = Self {
            git,
            shared,
            dirs: BTreeMap::new(),
            overflow: false,
            named_from: (None, None),
            named: Vec::new(),
        };
        watch.add(watch.shared.join("refs"));
        watch.add(watch.shared.join("logs/refs"));
        watch.scan_named();
        watch
    }

    /// Record `top` and the folders below it, nearest first, up to the cap.
    pub(super) fn add(&mut self, top: PathBuf) {
        let mut queue = VecDeque::from([top]);
        while let Some(dir) = queue.pop_front() {
            if self.dirs.contains_key(&dir) {
                continue;
            }
            if self.dirs.len() >= MAX_REF_DIRS {
                self.overflow = true;
                break;
            }
            let record = RefDir::read(&dir);
            queue.extend(record.folders(&dir));
            self.dirs.insert(dir, record);
        }
    }

    /// A path that shows the refs moved since the last call, if they did.
    pub(super) fn scan(&mut self) -> Option<PathBuf> {
        let mut changed = None;
        let mut found = Vec::new();
        let roots = [self.shared.join("refs"), self.shared.join("logs/refs")];
        self.dirs.retain(|dir, record| {
            let (mtime, gone) = match fs::metadata(dir) {
                Ok(meta) => (meta.modified().ok(), false),
                Err(err) => (None, err.kind() == std::io::ErrorKind::NotFound),
            };
            // A folder that did not answer keeps what is known.
            if mtime.is_none() && !gone {
                return true;
            }
            if mtime == record.mtime && (record.settled || gone) {
                return true;
            }
            let now = RefDir::read(dir);
            if now.mtime != record.mtime || now.entries != record.entries {
                changed = Some(dir.clone());
                found.extend(now.folders(dir));
            }
            *record = now;
            // The two roots stay, so that their creation is seen.
            !gone || roots.contains(dir)
        });
        for dir in found {
            self.add(dir);
        }
        self.scan_named().or(changed)
    }

    pub(super) fn scan_named(&mut self) -> Option<PathBuf> {
        if !self.overflow {
            return None;
        }
        let from = (
            stamp_at(&self.git.join("HEAD")),
            stamp_at(&self.shared.join("config")),
        );
        if from != self.named_from {
            self.named_from = from;
            let head = fs::read_to_string(self.git.join("HEAD")).unwrap_or_default();
            let names = head
                .trim()
                .strip_prefix("ref: ")
                .map_or_else(Vec::new, |current| {
                    let config = fs::read_to_string(self.shared.join("config")).unwrap_or_default();
                    let upstream = current
                        .strip_prefix("refs/heads/")
                        .and_then(|branch| upstream_ref(&config, branch));
                    std::iter::once(current.to_owned())
                        .chain(upstream)
                        .collect()
                });
            let known = std::mem::take(&mut self.named);
            self.named = names
                .into_iter()
                .map(|name| {
                    let path = self.shared.join(name);
                    let stamp = known
                        .iter()
                        .find(|(old, _)| *old == path)
                        .map_or_else(|| RefEntry::at(&path), |(_, stamp)| stamp.clone());
                    (path, stamp)
                })
                .collect();
        }
        let mut changed = None;
        for (path, stamp) in &mut self.named {
            let now = RefEntry::at(path);
            if now != *stamp {
                *stamp = now;
                changed = Some(path.clone());
            }
        }
        changed
    }
}
