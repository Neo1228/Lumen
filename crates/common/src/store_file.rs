//! Reading a file this process will write again. A failed read is never taken for an empty
//! file: the content is copied aside first, and where that fails nothing may replace it.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::de::DeserializeOwned;

use crate::fs_atomic::{hold, release, write_private};

/// Cap for the stores that name none of their own.
const DEFAULT_CAP: u64 = 16 * 1024 * 1024;

/// Path of the newest copy kept for an unreadable store (`automations.json` ->
/// `automations.json.corrupt`). Older copies end in `.corrupt.1` and `.corrupt.2`.
#[must_use]
pub fn corrupt_copy_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".corrupt");
    path.with_file_name(name)
}

/// Copies kept of one store, newest first.
const CORRUPT_COPIES: usize = 3;

/// Unreadable stores not yet told to the person.
static UNREADABLE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// The data folders a state of this process was opened over.
static CLAIMED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Say that a state answers for the stores under `folder`.
pub fn claim_data_folder(folder: &Path) {
    let mut claimed = CLAIMED.lock().unwrap_or_else(PoisonError::into_inner);
    if !claimed.iter().any(|known| known == folder) {
        claimed.push(folder.to_path_buf());
    }
}

/// [`take_unreadable`] for the state over `data_dir`: a store under the data folder of another
/// state stays for that one.
#[must_use]
pub fn take_unreadable_in(data_dir: &Path) -> Vec<PathBuf> {
    let claimed = CLAIMED.lock().unwrap_or_else(PoisonError::into_inner);
    // A claimed folder that holds this state's own data folder says nothing about whose it is.
    let theirs = |path: &Path| {
        !path.starts_with(data_dir)
            && claimed
                .iter()
                .any(|folder| path.starts_with(folder) && !data_dir.starts_with(folder))
    };
    let mut found = UNREADABLE.lock().unwrap_or_else(PoisonError::into_inner);
    let (kept, taken) = std::mem::take(&mut *found)
        .into_iter()
        .partition(|path| theirs(path));
    *found = kept;
    taken
}

/// The unreadable stores found since the last call.
#[must_use]
pub fn take_unreadable() -> Vec<PathBuf> {
    std::mem::take(&mut *UNREADABLE.lock().unwrap_or_else(PoisonError::into_inner))
}

fn tell_unreadable(path: &Path) {
    let mut found = UNREADABLE.lock().unwrap_or_else(PoisonError::into_inner);
    if !found.iter().any(|known| known == path) {
        found.push(path.to_path_buf());
    }
}

/// Keep an unreadable store aside before something else overwrites it. Each different content
/// gets a copy. When none can be made, [`write_atomic`](crate::fs_atomic::write_atomic) and [`write_private`] refuse to replace
/// the file.
pub fn preserve_corrupt(path: &Path) {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return release(path),
        Err(_) => {
            hold(path);
            return tell_unreadable(path);
        }
    };
    let newest = corrupt_copy_path(path);
    let copies: Vec<PathBuf> = (0..CORRUPT_COPIES)
        .map(|age| match age {
            0 => newest.clone(),
            age => {
                let mut name = newest.clone().into_os_string();
                name.push(format!(".{age}"));
                PathBuf::from(name)
            }
        })
        .collect();
    if copies
        .iter()
        .any(|copy| std::fs::read(copy).is_ok_and(|kept| kept == bytes))
    {
        return release(path);
    }
    for pair in copies.windows(2).rev() {
        // A copy that is not there yet has nothing to move.
        let _ = std::fs::rename(&pair[0], &pair[1]);
    }
    if write_private(&newest, bytes).is_ok() {
        release(path);
    } else {
        hold(path);
    }
    tell_unreadable(path);
}

/// What a store file held. A damaged file never reads like a missing one: the next save would
/// overwrite it.
#[derive(Debug, PartialEq, Eq)]
pub enum Loaded<T> {
    Missing,
    Ok(T),
    /// Unreadable, over the size cap or not parsable. A copy was kept beside the file
    /// (see [`corrupt_copy_path`]).
    Corrupt,
}

impl<T: Default> Loaded<T> {
    /// The stored value, or the empty one when there is none to use.
    #[must_use]
    pub fn or_default(self) -> T {
        match self {
            Self::Ok(value) => value,
            Self::Missing | Self::Corrupt => T::default(),
        }
    }
}

/// Read the store at `path`, at most `cap` bytes, through `parse`; a damaged file is preserved.
#[must_use]
pub fn load_store<T>(path: &Path, cap: u64, parse: impl FnOnce(&[u8]) -> Option<T>) -> Loaded<T> {
    use std::io::Read as _;
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            release(path);
            return Loaded::Missing;
        }
        Err(_) => {
            preserve_corrupt(path);
            return Loaded::Corrupt;
        }
    };
    let mut bytes = Vec::new();
    let read = file.take(cap.saturating_add(1)).read_to_end(&mut bytes);
    let value = (read.is_ok() && bytes.len() as u64 <= cap)
        .then(|| parse(&bytes))
        .flatten();
    if let Some(value) = value {
        release(path);
        Loaded::Ok(value)
    } else {
        preserve_corrupt(path);
        Loaded::Corrupt
    }
}

/// The JSON stored at `path`, or the default when there is none to use; a damaged file is
/// preserved by [`load_store`].
#[must_use]
pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    load_json_capped(path, DEFAULT_CAP)
}

/// [`load_json`] reading at most `cap` bytes.
#[must_use]
pub fn load_json_capped<T: DeserializeOwned + Default>(path: &Path, cap: u64) -> T {
    load_store(path, cap, |bytes| serde_json::from_slice(bytes).ok()).or_default()
}

/// [`load_json_capped`] with the bytes it was made from, for a store that asks
/// [`crate::guarded::agrees`] about them before it writes back.
#[must_use]
pub fn load_json_seen<T: DeserializeOwned + Default>(
    path: &Path,
    cap: u64,
) -> (T, Option<Vec<u8>>) {
    let mut seen = None;
    let value = load_store(path, cap, |bytes| {
        seen = Some(bytes.to_vec());
        serde_json::from_slice(bytes).ok()
    })
    .or_default();
    (value, seen)
}

/// The text at `path`, empty when there is none to use; anything else is preserved.
#[must_use]
pub fn read_text(path: &Path) -> String {
    load_store(path, DEFAULT_CAP, |bytes| {
        String::from_utf8(bytes.to_vec()).ok()
    })
    .or_default()
}
