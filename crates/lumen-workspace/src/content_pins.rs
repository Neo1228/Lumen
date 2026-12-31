//! Approved contents of skills, commands and project instruction files.
//!
//! These files become instructions for the model, and a `git pull`, a plugin update or another
//! program can rewrite them after the user got used to them. Lumen keeps the SHA-256 of each one
//! (and the commit it came from, when there is one) in `<data dir>/content-pins.json`. The first
//! sight of an item approves it. A later sight with other contents holds it back until the user
//! has read the difference and approved it. A store that cannot be read holds everything back.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use lumen_common::hash::{hex_encode, sha256_hex};

/// File in the data directory holding the approved contents.
const STORE_FILE: &str = "content-pins.json";
const MAX_STORE_BYTES: u64 = 64 * 1024 * 1024;
const LOCK_WAIT: Duration = Duration::from_secs(3);
/// Largest file whose text is kept for the difference view and the static checks.
const TEXT_CAP: u64 = 64 * 1024;
/// Text kept for one item over all its files.
const TEXT_TOTAL_CAP: usize = 256 * 1024;
/// Files hashed in one skill folder; more than a skill may be installed with.
const MAX_FILES: usize = 512;
/// Directory entries looked at in one skill folder, folders included.
const MAX_ENTRIES: usize = 2048;
const MAX_DEPTH: usize = 12;
/// Bytes hashed for one item. A larger one cannot be checked and is held back.
const ITEM_BYTE_CAP: u64 = 32 * 1024 * 1024;
/// Bytes a caller on the UI thread hashes in one look; what does not fit is left to the turn's
/// own thread.
pub const UI_LOOK_BYTES: u64 = 8 * 1024 * 1024;
/// Earlier approved versions remembered, so going back to one (a branch switch) asks nothing.
const PREVIOUS_CAP: usize = 8;

/// One file of an item as it is now, or as it was approved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSnap {
    /// Path inside the skill folder, or the file name.
    pub name: String,
    pub hash: String,
    /// Kept for text files of a modest size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// The contents of one item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// Sorted by name.
    pub files: Vec<FileSnap>,
    /// Past a cap: nothing was read, so it matches no approval and cannot get one.
    oversized: bool,
}

/// A skill folder before its contents are read: what reading them would cost.
#[derive(Debug)]
pub struct Listing {
    paths: Vec<(String, PathBuf)>,
    bytes: u64,
    complete: bool,
}

impl Listing {
    /// `None` when `dir` is not a folder.
    pub fn of(dir: &Path) -> Option<Self> {
        if !fs::symlink_metadata(dir).ok()?.file_type().is_dir() {
            return None;
        }
        let mut listing = Self {
            paths: Vec::new(),
            bytes: 0,
            complete: true,
        };
        let mut entries = 0;
        listing.walk(dir, "", 0, &mut entries);
        listing.paths.sort();
        Some(listing)
    }

    /// Bytes [`Self::snapshot`] reads.
    pub fn cost(&self) -> u64 {
        if self.oversized() { 0 } else { self.bytes }
    }

    fn oversized(&self) -> bool {
        !self.complete || self.bytes > ITEM_BYTE_CAP
    }

    pub fn snapshot(self) -> Snapshot {
        if self.oversized() {
            return Snapshot::too_large();
        }
        let paths = self.paths;
        let mut budget = TEXT_TOTAL_CAP;
        // The skill file first, so its text is kept however large the rest is.
        let mut order: Vec<usize> = (0..paths.len()).collect();
        order.sort_by_key(|index| paths.get(*index).is_none_or(|(name, _)| name != "SKILL.md"));
        let mut files: Vec<(usize, FileSnap)> = order
            .into_iter()
            .filter_map(|index| {
                let (name, path) = paths.get(index)?;
                Some((index, file_snap(name.clone(), path, &mut budget)))
            })
            .collect();
        files.sort_by_key(|(index, _)| *index);
        Snapshot {
            files: files.into_iter().map(|(_, file)| file).collect(),
            oversized: false,
        }
    }

    fn walk(&mut self, dir: &Path, prefix: &str, depth: usize, entries: &mut usize) {
        let Ok(found) = fs::read_dir(dir) else {
            return;
        };
        let room = MAX_ENTRIES.saturating_sub(*entries);
        let mut children: Vec<PathBuf> = found
            .flatten()
            .take(room + 1)
            .map(|entry| entry.path())
            .collect();
        if children.len() > room {
            self.complete = false;
            return;
        }
        *entries += children.len();
        children.sort();
        for path in children {
            let Some(name) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            // Written by the file manager, git and Python itself, not by the skill's author.
            if matches!(name.as_str(), ".git" | ".DS_Store" | "__pycache__") {
                continue;
            }
            let relative = format!("{prefix}{name}");
            let meta = fs::symlink_metadata(&path);
            if meta.as_ref().is_ok_and(fs::Metadata::is_dir) {
                if depth < MAX_DEPTH {
                    self.walk(&path, &format!("{relative}/"), depth + 1, entries);
                } else {
                    self.complete = false;
                }
            } else if self.paths.len() >= MAX_FILES {
                self.complete = false;
            } else {
                if let Ok(meta) = meta
                    && meta.is_file()
                {
                    self.bytes = self.bytes.saturating_add(meta.len());
                }
                self.paths.push((relative, path));
            }
        }
    }
}

impl Snapshot {
    /// The fingerprint of the whole item.
    pub fn hash(&self) -> String {
        hash_of(
            self.files
                .iter()
                .map(|file| (file.name.as_str(), file.hash.as_str())),
        )
    }

    /// An item that is one piece of text: an instruction file as it was read.
    pub fn of_text(name: &str, text: &str) -> Self {
        Self {
            files: vec![FileSnap {
                name: name.to_owned(),
                hash: sha256_hex(text.as_bytes()),
                text: Some(text.to_owned()),
            }],
            oversized: false,
        }
    }

    fn too_large() -> Self {
        Self {
            files: Vec::new(),
            oversized: true,
        }
    }

    /// An item that is one file (a command, a plugin skill). `None` when it is not a regular file.
    pub fn of_file(path: &Path) -> Option<Self> {
        let meta = fs::symlink_metadata(path).ok()?;
        if !meta.file_type().is_file() {
            return None;
        }
        if meta.len() > ITEM_BYTE_CAP {
            return Some(Self::too_large());
        }
        let name = path.file_name()?.to_string_lossy().into_owned();
        let mut budget = TEXT_TOTAL_CAP;
        Some(Self {
            files: vec![file_snap(name, path, &mut budget)],
            oversized: false,
        })
    }

    /// An item that is a folder (a skill with its scripts). `None` when it is not a folder.
    pub fn of_dir(dir: &Path) -> Option<Self> {
        Listing::of(dir).map(Listing::snapshot)
    }
}

fn hash_of<'a>(files: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let mut all = String::new();
    for (name, hash) in files {
        all.push_str(name);
        all.push('\0');
        all.push_str(hash);
        all.push('\n');
    }
    sha256_hex(all.as_bytes())
}

/// Hash one file (all of it) and keep its text while `budget` lasts. A link is pinned by where
/// it points; anything else that is not a regular file is never opened.
fn file_snap(name: String, path: &Path, budget: &mut usize) -> FileSnap {
    let special = |mark: String| FileSnap {
        name: name.clone(),
        hash: sha256_hex(mark.as_bytes()),
        text: None,
    };
    let Ok(meta) = fs::symlink_metadata(path) else {
        return special("unreadable".to_owned());
    };
    if meta.file_type().is_symlink() {
        let target = fs::read_link(path).unwrap_or_default();
        return special(format!("link:{}", target.display()));
    }
    if !meta.is_file() {
        return special("special".to_owned());
    }
    let Ok(mut file) = fs::File::open(path) else {
        return special("unreadable".to_owned());
    };
    let mut hasher = Sha256::new();
    let mut kept = (meta.len() <= TEXT_CAP && meta.len() as usize <= *budget).then(Vec::new);
    let mut chunk = vec![0u8; 16 * 1024];
    let mut total = 0u64;
    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                // Grown past the cap since it was listed.
                total = total.saturating_add(read as u64);
                if total > ITEM_BYTE_CAP {
                    return special("too large".to_owned());
                }
                let bytes = chunk.get(..read).unwrap_or_default();
                hasher.update(bytes);
                if let Some(kept) = kept.as_mut() {
                    kept.extend_from_slice(bytes);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return special("unreadable".to_owned()),
        }
    }
    let text = kept
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .filter(|text| !text.contains('\0'));
    if let Some(text) = &text {
        *budget = budget.saturating_sub(text.len());
    }
    FileSnap {
        hash: hex_encode(&hasher.finalize()),
        name,
        text,
    }
}

/// The approved version of one item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub hash: String,
    /// Commit of the repository the item was in when approved; empty outside git.
    #[serde(default)]
    pub commit: String,
    #[serde(default)]
    pub approved_unix: u64,
    #[serde(default)]
    previous: Vec<String>,
    pub files: Vec<FileSnap>,
}

impl Pin {
    fn new(snapshot: &Snapshot, at: &Path) -> Self {
        Self {
            hash: snapshot.hash(),
            commit: head_commit(at),
            approved_unix: lumen_core::timeutil::now_secs(),
            previous: Vec::new(),
            files: snapshot.files.clone(),
        }
    }

    /// Approve `snapshot`, remembering the version it replaces.
    fn replace(&mut self, snapshot: &Snapshot, at: &Path) {
        let mut previous = std::mem::take(&mut self.previous);
        previous.retain(|hash| *hash != self.hash);
        previous.push(std::mem::take(&mut self.hash));
        let excess = previous.len().saturating_sub(PREVIOUS_CAP);
        previous.drain(..excess);
        *self = Self::new(snapshot, at);
        self.previous = previous;
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    pins: BTreeMap<String, Pin>,
}

/// What a look at one item says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Seen for the first time, unchanged, or back to a version approved before.
    Approved,
    /// Not the approved contents: hold the item back. Carries the approved version.
    Changed(Box<Pin>),
    /// The approvals cannot be read: hold the item back.
    Unreadable(String),
}

impl Verdict {
    pub fn held(&self) -> bool {
        *self != Self::Approved
    }
}

fn too_large() -> String {
    lumen_i18n::tr("sidebar_home.pins.too_large")
}

/// Identifies a skill folder.
pub fn skill_key(dir: &Path) -> String {
    format!("skill:{}", canonical(dir).display())
}

/// Identifies an instruction or command file.
pub fn file_key(path: &Path) -> String {
    format!("file:{}", canonical(path).display())
}

/// Identifies a plugin's skill across updates that move its folder.
pub fn plugin_key(plugin: &str, name: &str) -> String {
    format!("plugin:{plugin}/{name}")
}

fn canonical(path: &Path) -> PathBuf {
    lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The approvals kept in one data directory.
#[derive(Clone, Debug)]
pub struct ContentPins {
    dir: PathBuf,
}

impl ContentPins {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Look at each `(key, contents, location)`, approving those seen for the first time.
    pub fn check_all(&self, items: &[(String, Snapshot, PathBuf)]) -> Vec<Verdict> {
        if items.is_empty() {
            return Vec::new();
        }
        let look = |store: &mut Store| {
            let mut dirty = false;
            let verdicts: Vec<Verdict> = items
                .iter()
                .map(|(key, snapshot, at)| judge(store, key, snapshot, at, &mut dirty))
                .collect();
            (verdicts, dirty)
        };
        let unreadable = |err: String| vec![Verdict::Unreadable(err); items.len()];
        match self.load() {
            Ok(mut store) => {
                let (verdicts, dirty) = look(&mut store);
                if !dirty {
                    return verdicts;
                }
                // A store that cannot be written leaves first sights approved but unrecorded.
                self.update(look).unwrap_or(verdicts)
            }
            Err(err) => unreadable(err),
        }
    }

    pub fn check(&self, key: String, snapshot: Snapshot, at: &Path) -> Verdict {
        self.check_all(&[(key, snapshot, at.to_path_buf())])
            .pop()
            .unwrap_or(Verdict::Approved)
    }

    /// Approve the contents the user was shown.
    pub fn approve(&self, key: &str, snapshot: &Snapshot, at: &Path) -> Result<(), String> {
        if snapshot.oversized {
            return Err(too_large());
        }
        self.update(|store| {
            match store.pins.get_mut(key) {
                Some(pin) => pin.replace(snapshot, at),
                None => {
                    store.pins.insert(key.to_owned(), Pin::new(snapshot, at));
                }
            }
            ((), true)
        })
    }

    /// Drop the approval of an item that was replaced by an explicit new install.
    pub fn forget(&self, key: &str) -> Result<(), String> {
        self.update(|store| {
            let removed = store.pins.remove(key).is_some();
            ((), removed)
        })
    }

    /// The user saved `file` of an item in the editor, over contents `before`: when those were the
    /// approved ones and nothing else differs, the edit is approved with them.
    pub fn accept_edit(&self, key: &str, now: &Snapshot, file: &str, before: &[u8], at: &Path) {
        let Ok(store) = self.load() else {
            return;
        };
        let Some(pin) = store.pins.get(key) else {
            return;
        };
        let before = sha256_hex(before);
        let as_it_was = hash_of(now.files.iter().map(|snap| {
            let hash = if snap.name == file {
                before.as_str()
            } else {
                snap.hash.as_str()
            };
            (snap.name.as_str(), hash)
        }));
        if as_it_was == pin.hash {
            // Best effort: on failure the item is held and the user is asked.
            let _ = self.approve(key, now, at);
        }
    }

    fn path(&self) -> PathBuf {
        self.dir.join(STORE_FILE)
    }

    fn load(&self) -> Result<Store, String> {
        self.load_seen().map(|(store, _)| store)
    }

    /// The store with the bytes it was made from.
    fn load_seen(&self) -> Result<(Store, Option<Vec<u8>>), String> {
        let path = self.path();
        let file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok((Store::default(), None));
            }
            Err(err) => return Err(format!("{}: {err}", path.display())),
        };
        let mut text = String::new();
        file.take(MAX_STORE_BYTES)
            .read_to_string(&mut text)
            .map_err(|err| format!("{}: {err}", path.display()))?;
        serde_json::from_str(&text)
            .map(|store| (store, Some(text.into_bytes())))
            .map_err(|err| format!("{}: {err}", path.display()))
    }

    /// Read, change and (if something changed) atomically rewrite the store under its lock.
    fn update<T>(&self, change: impl FnOnce(&mut Store) -> (T, bool)) -> Result<T, String> {
        lumen_core::fsutil::ensure_private_dir(&self.dir).map_err(|err| err.to_string())?;
        let _lock =
            lumen_core::fsutil::FileLock::acquire(&self.dir.join("content-pins.lock"), LOCK_WAIT)
                .ok_or_else(|| "content-pins.json is locked by another process".to_owned())?;
        let path = self.path();
        let (mut store, seen) = self.load_seen()?;
        let sound = lumen_common::guarded::agrees(&path, seen.as_deref());
        let (out, dirty) = change(&mut store);
        if dirty {
            let text = serde_json::to_string(&store).map_err(|err| err.to_string())?;
            // Lumen's own write, not one a running tool call made.
            lumen_common::guarded::write(&path, text.as_bytes(), sound, || {
                lumen_core::fsutil::write_private(&path, &text)
            })
            .map_err(|err| err.to_string())?;
        }
        Ok(out)
    }
}

fn judge(
    store: &mut Store,
    key: &str,
    snapshot: &Snapshot,
    at: &Path,
    dirty: &mut bool,
) -> Verdict {
    if snapshot.oversized {
        return Verdict::Unreadable(too_large());
    }
    let hash = snapshot.hash();
    match store.pins.get_mut(key) {
        None => {
            store.pins.insert(key.to_owned(), Pin::new(snapshot, at));
            *dirty = true;
            Verdict::Approved
        }
        Some(pin) if pin.hash == hash => Verdict::Approved,
        Some(pin) if pin.previous.contains(&hash) => {
            pin.replace(snapshot, at);
            *dirty = true;
            Verdict::Approved
        }
        Some(pin) => Verdict::Changed(Box::new(pin.clone())),
    }
}

/// Names of the files that differ between the approved and the current contents.
pub fn changed_names(approved: &[FileSnap], now: &[FileSnap]) -> Vec<String> {
    let hashes = |files: &[FileSnap]| -> BTreeMap<String, String> {
        files
            .iter()
            .map(|file| (file.name.clone(), file.hash.clone()))
            .collect()
    };
    let (old, new) = (hashes(approved), hashes(now));
    old.keys()
        .chain(new.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|name| old.get(*name) != new.get(*name))
        .cloned()
        .collect()
}

/// The commit checked out in the repository that holds `path`, read without running git. Empty
/// outside a repository or when it cannot be told.
pub fn head_commit(path: &Path) -> String {
    fn read(path: &Path) -> Option<String> {
        let mut text = String::new();
        fs::File::open(path)
            .ok()?
            .take(1024 * 1024)
            .read_to_string(&mut text)
            .ok()?;
        Some(text)
    }
    let Some((root, dot_git)) = path
        .ancestors()
        .map(|dir| (dir, dir.join(".git")))
        .find(|(_, git)| git.exists())
    else {
        return String::new();
    };
    let git = if dot_git.is_file() {
        // A linked worktree or submodule points at its own git directory.
        match read(&dot_git).and_then(|text| {
            text.trim()
                .strip_prefix("gitdir:")
                .map(|target| root.join(target.trim()))
        }) {
            Some(target) => target,
            None => return String::new(),
        }
    } else {
        dot_git
    };
    let Some(head) = read(&git.join("HEAD")) else {
        return String::new();
    };
    let head = head.trim();
    let Some(reference) = head.strip_prefix("ref: ") else {
        return head.to_owned();
    };
    // Branches of a linked worktree live in the main repository.
    let common =
        read(&git.join("commondir")).map_or_else(|| git.clone(), |dir| git.join(dir.trim()));
    read(&git.join(reference))
        .or_else(|| read(&common.join(reference)))
        .map(|text| text.trim().to_owned())
        .or_else(|| {
            read(&common.join("packed-refs"))?.lines().find_map(|line| {
                let (commit, name) = line.split_once(' ')?;
                (name == reference).then(|| commit.to_owned())
            })
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-pins", tag)
    }

    fn skill(dir: &Path, body: &str) -> PathBuf {
        let skill = dir.join("skill");
        fs::create_dir_all(skill.join("scripts")).unwrap();
        fs::write(skill.join("SKILL.md"), "# Skill\n").unwrap();
        fs::write(skill.join("scripts/run.sh"), body).unwrap();
        skill
    }

    fn look(pins: &ContentPins, skill: &Path) -> Verdict {
        pins.check(skill_key(skill), Snapshot::of_dir(skill).unwrap(), skill)
    }

    #[test]
    fn first_sight_approves_and_a_changed_script_is_held_until_approved() {
        let dir = temp("change");
        let pins = ContentPins::new(dir.join("data"));
        let path = skill(&dir, "echo one\n");
        assert_eq!(look(&pins, &path), Verdict::Approved);

        skill(&dir, "echo two\n");
        let Verdict::Changed(approved) = look(&pins, &path) else {
            panic!("the changed script must be held");
        };
        let now = Snapshot::of_dir(&path).unwrap();
        assert_eq!(
            changed_names(&approved.files, &now.files),
            ["scripts/run.sh"]
        );
        // Held again on the next look, until approved.
        assert!(look(&pins, &path).held());
        pins.approve(&skill_key(&path), &now, &path).unwrap();
        assert_eq!(look(&pins, &path), Verdict::Approved);

        // Going back to a version approved before asks nothing.
        skill(&dir, "echo one\n");
        assert_eq!(look(&pins, &path), Verdict::Approved);
    }

    #[test]
    fn a_pin_hides_no_change_of_a_running_call() {
        let dir = temp("hide");
        let pins = ContentPins::new(dir.join("data"));
        let mut count = 0;
        lumen_common::testutil::assert_store_hides_no_change(&pins.path(), || {
            count += 1;
            let path = skill(&dir, &format!("echo {count}\n"));
            let now = Snapshot::of_dir(&path).unwrap();
            pins.approve(&skill_key(&path), &now, &path).unwrap();
        });
    }

    #[test]
    fn an_added_file_changes_the_item_and_bytecode_does_not() {
        let dir = temp("added");
        let pins = ContentPins::new(dir.join("data"));
        let path = skill(&dir, "echo one\n");
        assert_eq!(look(&pins, &path), Verdict::Approved);
        fs::create_dir_all(path.join("scripts/__pycache__")).unwrap();
        fs::write(path.join("scripts/__pycache__/a.pyc"), [0u8, 1, 2]).unwrap();
        fs::write(path.join(".DS_Store"), "x").unwrap();
        assert_eq!(look(&pins, &path), Verdict::Approved);
        fs::write(path.join("scripts/more.sh"), "true\n").unwrap();
        assert!(look(&pins, &path).held());
    }

    #[test]
    fn an_edit_over_the_approved_text_is_approved_and_over_another_is_not() {
        let dir = temp("edit");
        let pins = ContentPins::new(dir.join("data"));
        let path = skill(&dir, "echo one\n");
        assert_eq!(look(&pins, &path), Verdict::Approved);
        let key = skill_key(&path);

        skill(&dir, "echo mine\n");
        let now = Snapshot::of_dir(&path).unwrap();
        pins.accept_edit(&key, &now, "scripts/run.sh", b"echo one\n", &path);
        assert_eq!(look(&pins, &path), Verdict::Approved);

        skill(&dir, "echo theirs\n");
        skill(&dir, "echo theirs and mine\n");
        let now = Snapshot::of_dir(&path).unwrap();
        pins.accept_edit(&key, &now, "scripts/run.sh", b"echo theirs\n", &path);
        assert!(look(&pins, &path).held());
    }

    #[test]
    fn what_is_past_a_cap_is_held_back_and_cannot_be_approved() {
        let dir = temp("cap");
        let pins = ContentPins::new(dir.join("data"));

        let big = skill(&dir.join("big"), "true\n");
        fs::File::create(big.join("blob.bin"))
            .unwrap()
            .set_len(ITEM_BYTE_CAP + 1)
            .unwrap();
        let many = skill(&dir.join("many"), "true\n");
        for index in 0..=MAX_FILES {
            fs::write(many.join(format!("f{index}")), "").unwrap();
        }
        let deep = skill(&dir.join("deep"), "true\n");
        let mut nested = deep.clone();
        for _ in 0..=MAX_DEPTH + 1 {
            nested.push("d");
        }
        fs::create_dir_all(&nested).unwrap();

        for path in [big, many, deep] {
            assert!(
                matches!(look(&pins, &path), Verdict::Unreadable(_)),
                "{}",
                path.display()
            );
            let now = Snapshot::of_dir(&path).unwrap();
            assert!(pins.approve(&skill_key(&path), &now, &path).is_err());
        }
    }

    #[test]
    fn a_broken_store_holds_everything_back() {
        let dir = temp("broken");
        let data = dir.join("data");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join(STORE_FILE), "{ not json").unwrap();
        let path = skill(&dir, "echo one\n");
        assert!(matches!(
            look(&ContentPins::new(data), &path),
            Verdict::Unreadable(_)
        ));
    }

    #[test]
    fn the_commit_is_read_from_loose_and_packed_refs() {
        let dir = temp("commit");
        let git = dir.join("repo/.git");
        fs::create_dir_all(git.join("refs/heads")).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(git.join("packed-refs"), "# pack\nabc123 refs/heads/main\n").unwrap();
        let file = dir.join("repo/AGENTS.md");
        assert_eq!(head_commit(&file), "abc123");
        fs::write(git.join("refs/heads/main"), "def456\n").unwrap();
        assert_eq!(head_commit(&file), "def456");
    }
}
