//! Keeping this window's sessions in step with what other processes write.

use super::*;

impl State {
    /// Fingerprint of the on-disk store used to notice writes by other processes.
    pub(crate) fn store_stamp(&self) -> StoreStamp {
        fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
            let meta = fs::metadata(path).ok()?;
            Some((meta.modified().ok()?, meta.len()))
        }
        StoreStamp {
            store: stamp(&self.store.path),
            log: stamp(&self.store.log_path),
        }
    }

    /// Fill the session cache and digest from a freshly loaded store so an unchanged save does
    /// no work and the next changed save can append a patch.
    pub(crate) fn seed_store_cache(&mut self) {
        let list = {
            let mut cache = self.store.sessions_cache.borrow_mut();
            cache.seed(&self.chats.sessions);
            cache.list_fingerprint().unwrap_or(0)
        };
        let rest = serde_json::to_string(&self.store_view::<&[Session]>(&[]));
        if let Ok(rest) = rest {
            self.store
                .saved_digest
                .set(journal::snapshot_digest(&rest, list));
        }
        let snapshot_bytes = fs::metadata(&self.store.path).map_or(0, |meta| meta.len());
        self.store.snapshot_bytes.set(snapshot_bytes);
        let ready = snapshot_bytes > 0
            && journal::read_header(&self.store.log_path)
                .is_some_and(|header| header.base == self.store.saved_digest.get());
        self.store.journal_ready.set(ready);
        self.store.log_checkpoint_due.set(!ready);
        self.store.journal_delta_bytes.set(if ready {
            fs::metadata(&self.store.log_path).map_or(0, |meta| meta.len())
        } else {
            0
        });
    }

    /// Record the in-memory sessions as matching the store on disk.
    pub(crate) fn mark_sessions_synced(&mut self, stamp: StoreStamp) {
        let cache = self.store.sessions_cache.borrow();
        let mut synced = HashMap::with_capacity(self.chats.sessions.len());
        for session in &self.chats.sessions {
            // A cold session's messages are not in memory: it counts as synced at the
            // fingerprint it had when it left.
            let fingerprint = cache
                .untouched_spilled_fingerprint(session)
                .or_else(|| cache.fingerprint(&session.id))
                .unwrap_or_else(|| session_fingerprint(session));
            synced.insert(session.id.clone(), fingerprint);
        }
        drop(cache);
        self.store.session_sync.synced = synced;
        self.store.session_sync.stamp = stamp;
    }

    /// Merge sessions written to `sessions.json` by another Lumen process into memory, reading the
    /// store here. Returns true when the in-memory sessions changed. Cheap when nothing was written.
    /// `save` uses this form: it must merge before it overwrites. The desktop poll reads on a worker
    /// instead ([`State::poll_external_sessions`]).
    pub(crate) fn ingest_external_sessions(&mut self) -> bool {
        let stamp = self.store_stamp();
        if stamp == self.store.session_sync.stamp {
            return false;
        }
        // Stamp first, read second: a write landing in between is seen on the next call.
        self.store.session_sync.stamp = stamp;
        let Some(persisted) = read_persisted(&self.store.path) else {
            return false;
        };
        self.merge_external_sessions(persisted)
    }

    pub(crate) fn merge_external_sessions(&mut self, persisted: Persisted) -> bool {
        if persisted.sessions.is_empty() {
            // A store without sessions is a reset or a damaged write, never a deletion of all.
            return false;
        }
        let active_id = self.active_session().map(|session| session.id.clone());
        let disk_fps: HashMap<String, u64> = persisted
            .sessions
            .iter()
            .map(|session| (session.id.clone(), session_fingerprint(session)))
            .collect();
        // The merge compares whole transcripts. Keep an untouched cold transcript out of memory
        // when the disk copy is still the one it left at; only a spilled session the merge has to
        // look at (changed on disk, deleted there, or touched locally) is loaded back.
        let mut removed_cold = false;
        let spilled = self.store.sessions_cache.borrow().spilled_ids();
        for id in spilled {
            let Some(index) = self
                .chats
                .sessions
                .iter()
                .position(|session| session.id == id)
            else {
                self.drop_cold_entry(&id);
                continue;
            };
            let spill_fp = {
                let cache = self.store.sessions_cache.borrow();
                cache.untouched_spilled_fingerprint(&self.chats.sessions[index])
            };
            let synced_fp = self.store.session_sync.synced.get(&id).copied();
            let unchanged = spill_fp
                .filter(|spill_fp| synced_fp == Some(*spill_fp))
                .is_some_and(|spill_fp| disk_fps.get(&id) == Some(&spill_fp));
            if unchanged {
                continue;
            }
            match spill_fp {
                Some(spill_fp) if synced_fp == Some(spill_fp) && !disk_fps.contains_key(&id) => {
                    self.chats.sessions.retain(|session| session.id != id);
                    self.drop_cold_entry(&id);
                    removed_cold = true;
                }
                _ => {
                    self.hydrate_session(&id);
                }
            }
        }
        let shared = self.merge_shared_fields(&persisted);
        let changed = merge_sessions(
            &mut self.chats.sessions,
            persisted.sessions,
            &mut self.store.session_sync.synced,
        ) || removed_cold
            || shared;
        for (id, fingerprint) in disk_fps {
            self.store.session_sync.synced.insert(id, fingerprint);
        }
        self.chats.raise_serial(persisted.counter);
        if !changed {
            return false;
        }
        let left = active_id.clone().unwrap_or_default();
        if let Some(active_id) = active_id
            && let Some(index) = self.chats.sessions.iter().position(|s| s.id == active_id)
        {
            self.chats.active = index;
        }
        self.chats.active = self
            .chats
            .active
            .min(self.chats.sessions.len().saturating_sub(1));
        self.follow_draft(&left);
        self.sync_open_tabs();
        true
    }

    /// Desktop poll for sessions appended by `lumen ask`, `lumen remote` or another window. A
    /// changed store is read and parsed on a worker and merged here when it lands; true when the
    /// merge changed the sessions.
    pub(crate) fn poll_external_sessions(&mut self) -> bool {
        let changed = self.finish_external_read();
        if self
            .store
            .session_sync
            .last_poll
            .is_some_and(|at| self.store.clock.since(at) < EXTERNAL_SESSION_POLL)
        {
            return changed;
        }
        self.store.session_sync.last_poll = Some(self.store.clock.now());
        self.start_external_read();
        changed
    }

    pub(crate) fn start_external_read(&mut self) {
        if self.store.session_sync.read.is_some() {
            return;
        }
        let stamp = self.store_stamp();
        if stamp == self.store.session_sync.stamp {
            return;
        }
        let reader = self.store.session_sync.reader;
        let path = self.store.path.clone();
        self.store.session_sync.read = Some(ExternalRead {
            job: Job::spawn(move || reader(&path)),
            stamp,
            base: self.store.session_sync.stamp,
        });
    }

    pub(crate) fn finish_external_read(&mut self) -> bool {
        let Some(read) = self.store.session_sync.read.as_ref() else {
            return false;
        };
        let persisted = match read.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(persisted) => persisted,
            JobPoll::Lost => None,
        };
        let Some(read) = self.store.session_sync.read.take() else {
            return false;
        };
        if self.store.session_sync.stamp != read.base {
            // A save (or a synchronous ingest) merged this store, or a newer one, while the worker
            // read: this result is stale and the next poll looks again.
            return false;
        }
        self.store.session_sync.stamp = read.stamp;
        persisted.is_some_and(|persisted| self.merge_external_sessions(persisted))
    }
}
