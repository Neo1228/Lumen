//! The checkpoint index and object store on disk.

use super::*;

impl CheckpointState {
    pub(crate) fn dir(&self) -> PathBuf {
        self.data_dir.join(DIR_NAME)
    }

    pub(crate) fn index_path(&self) -> PathBuf {
        self.dir().join(INDEX_FILE)
    }

    pub(crate) fn objects_dir(&self) -> PathBuf {
        self.dir().join(OBJECTS_DIR)
    }

    pub(crate) fn load(&mut self) {
        let path = self.index_path();
        let Ok(meta) = fs::metadata(&path) else {
            return;
        };
        let index = (meta.is_file() && meta.len() <= MAX_INDEX_READ_BYTES)
            .then(|| fs::read(&path).ok())
            .flatten()
            .and_then(|bytes| serde_json::from_slice::<StoredIndex>(&bytes).ok());
        let Some(index) = index else {
            self.keep_objects = true;
            return;
        };
        let mut turns = index.turns;
        if turns.len() > MAX_TURNS {
            let drop = turns.len() - MAX_TURNS;
            turns.drain(0..drop);
        }
        let max_id = turns.iter().map(|turn| turn.id).max().unwrap_or(0);
        self.next_id = index
            .next_id
            .max(max_id.saturating_add(1))
            .max(self.next_id);
        self.turns = turns;
    }

    pub(crate) fn save_index(&mut self) {
        self.unsaved = true;
        if lumen_core::fsutil::ensure_private_dir(&self.dir()).is_err() {
            return;
        }
        let index = StoredIndex {
            version: 1,
            next_id: self.next_id,
            turns: self.turns.clone(),
        };
        if let Ok(json) = serde_json::to_vec(&index) {
            self.unsaved = lumen_core::fsutil::write_private(&self.index_path(), json).is_err();
        }
    }

    /// Write the index only while holding its lock. Without it another window may be writing, so
    /// the turn stays in memory until a later commit can merge it.
    pub(crate) fn save_locked(&mut self, locked: bool) {
        if locked {
            self.save_index();
        } else {
            self.unsaved = true;
        }
    }

    /// Read the index again, keeping turns this window could not write yet.
    pub(crate) fn reload(&mut self) {
        if !self.unsaved {
            self.load();
            return;
        }
        let mine = std::mem::take(&mut self.turns);
        self.load();
        for mut turn in mine {
            if self.turns.contains(&turn) {
                continue;
            }
            // Another window may have taken the id while this turn waited.
            if let Some(at) = self.turns.iter().position(|other| other.id == turn.id) {
                let other = &self.turns[at];
                if other.session_id == turn.session_id
                    && other.message_index == turn.message_index
                    && other.workspace == turn.workspace
                {
                    self.turns[at] = turn;
                    continue;
                }
                turn.id = self.next_id;
                self.next_id = self.next_id.saturating_add(1);
            }
            self.next_id = self.next_id.max(turn.id.saturating_add(1));
            self.turns.push(turn);
        }
        self.turns.sort_by_key(|turn| turn.id);
    }

    pub(crate) fn store_blob(&self, bytes: &[u8]) -> (String, bool) {
        let hash = lumen_common::hash::sha256_hex(bytes);
        if bytes.len() > MAX_OBJECT_BYTES {
            return (hash, false);
        }
        let dir = self.objects_dir();
        if lumen_core::fsutil::ensure_private_dir(&dir).is_err() {
            return (hash, false);
        }
        let path = dir.join(&hash);
        if path.is_file() {
            return (hash, true);
        }
        let stored = lumen_core::fsutil::write_private(&path, bytes).is_ok();
        if stored && let Some(total) = self.object_bytes.get() {
            self.object_bytes
                .set(Some(total.saturating_add(bytes.len() as u64)));
        }
        (hash, stored)
    }

    pub(crate) fn read_blob(&self, hash: &str) -> Result<Vec<u8>, String> {
        if hash.len() != 64 || !hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(lumen_i18n::tr("state.msg.invalid_snapshot_hash").to_string());
        }
        let path = self.objects_dir().join(hash);
        let meta = fs::metadata(&path).map_err(|err| {
            lumen_i18n::tr_args(
                "state.msg.snapshot_object_hash_is_missing_err",
                &[
                    (
                        "hash",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&hash)),
                    ),
                    ("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err))),
                ],
            )
        })?;
        if meta.len() > MAX_OBJECT_BYTES as u64 {
            return Err(lumen_i18n::tr_args(
                "state.msg.snapshot_object_hash_is_too_large",
                &[(
                    "hash",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&hash)),
                )],
            ));
        }
        let bytes = fs::read(&path).map_err(|err| {
            lumen_i18n::tr_args(
                "state.msg.could_not_read_snapshot_object_hash_err",
                &[
                    (
                        "hash",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&hash)),
                    ),
                    ("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err))),
                ],
            )
        })?;
        if lumen_common::hash::sha256_hex(&bytes) != hash {
            return Err(lumen_i18n::tr_args(
                "state.msg.snapshot_object_hash_is_corrupt",
                &[(
                    "hash",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&hash)),
                )],
            ));
        }
        Ok(bytes)
    }

    pub(crate) fn referenced_hashes(&self) -> HashSet<String> {
        let mut hashes = HashSet::new();
        for turn in &self.turns {
            for file in &turn.files {
                if file.before_stored
                    && let Some(hash) = &file.before
                {
                    hashes.insert(hash.clone());
                }
                if file.after_stored
                    && let Some(hash) = &file.after
                {
                    hashes.insert(hash.clone());
                }
            }
        }
        hashes
    }

    /// Drop the oldest turns until the index is small enough to be read back.
    pub(crate) fn fit_index(&mut self) -> bool {
        let sizes: Vec<u64> = self
            .turns
            .iter()
            .map(|turn| serde_json::to_vec(turn).map_or(0, |json| json.len() as u64 + 1))
            .collect();
        let mut total: u64 = sizes.iter().sum::<u64>() + 128;
        let mut drop = 0;
        while total > MAX_INDEX_BYTES && drop + 1 < sizes.len() {
            total -= sizes[drop];
            drop += 1;
        }
        self.turns.drain(0..drop);
        drop > 0
    }

    /// Delete old turns past the limits and, when `collect`, the objects nothing refers to.
    pub(crate) fn prune(&mut self, collect: bool) {
        let mut dropped = self.fit_index();
        if self.turns.len() > MAX_TURNS {
            let drop = self.turns.len() - MAX_TURNS;
            self.turns.drain(0..drop);
            dropped = true;
        }
        if !collect || self.keep_objects {
            return;
        }
        let dir = self.objects_dir();
        // References only vanish when turns are dropped; the first prune after startup also clears
        // blobs a crashed run left behind. Every other commit skips the directory scans.
        let first = self.object_bytes.get().is_none();
        if dropped || first {
            remove_unreferenced(&dir, &self.referenced_hashes());
            self.object_bytes.set(Some(object_dir_bytes(&dir)));
        }
        let mut total = self.object_bytes.get().unwrap_or(0);
        while total > MAX_OBJECT_STORE_BYTES && !self.turns.is_empty() {
            self.turns.remove(0);
            remove_unreferenced(&dir, &self.referenced_hashes());
            total = object_dir_bytes(&dir);
            self.object_bytes.set(Some(total));
        }
    }

    /// A row was added to (`added`) or removed from chat `session_id` at index `at`: keep every
    /// checkpoint on the reply it belongs to. Checkpoints name replies by their row.
    pub(crate) fn move_rows(&mut self, session_id: &str, at: usize, added: bool) {
        let moves = |index: usize| if added { index >= at } else { index > at };
        let step = |index: &mut usize| {
            *index = if added {
                index.saturating_add(1)
            } else {
                index.saturating_sub(1)
            };
        };
        for turn in self.pending.values_mut() {
            if turn.session_id == session_id && moves(turn.message_index) {
                step(&mut turn.message_index);
            }
        }
        let moved =
            |turn: &CheckpointTurn| turn.session_id == session_id && moves(turn.message_index);
        if !self.turns.iter().any(moved) {
            return;
        }
        let lock =
            lumen_core::fsutil::FileLock::acquire(&self.dir().join(INDEX_LOCK), INDEX_LOCK_WAIT);
        if lock.is_some() {
            self.reload();
        }
        for turn in &mut self.turns {
            if turn.session_id == session_id && moves(turn.message_index) {
                step(&mut turn.message_index);
            }
        }
        self.save_locked(lock.is_some());
    }
}
