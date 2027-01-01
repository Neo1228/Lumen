//! The unsent-draft sidecar.

use super::*;

impl State {
    /// The sidecar's content: the composer's draft and the drafts of the other sessions.
    pub(crate) fn draft_record(&self) -> serde_json::Value {
        let mut record = serde_json::json!({
            "draft": self.composer.draft, "cursor": self.composer.cursor, "session": self.draft_key(),
        });
        // Newest first, within half of what is read back.
        let mut budget = MAX_DRAFT_BYTES as usize / 2;
        let parked: Vec<serde_json::Value> = self
            .composer
            .parked_drafts
            .iter()
            .rev()
            .filter(|d| !d.text.is_empty())
            .map_while(|d| {
                budget = budget.checked_sub(d.text.len())?;
                Some(serde_json::json!({
                    "session": d.session, "draft": d.text, "cursor": d.cursor,
                }))
            })
            .collect();
        if !parked.is_empty() {
            record["drafts"] = parked.into();
        }
        record
    }

    /// Persist the unsent draft in its own tiny file so typing never rewrites the transcript.
    pub(crate) fn save_draft(&self) {
        if self.store.unsaved() {
            return;
        }
        // A write the idle autosave started must land first, or it could replace this newer one.
        self.finish_draft_write_blocking();
        let Some(parent) = self.store.path.parent() else {
            return;
        };
        let record = self.draft_record();
        let text = record.to_string();
        let digest = lumen_core::textutil::fnv1a64(text.as_bytes());
        if digest == self.store.saved_draft_digest.get() {
            return;
        }
        if ensure_private_dir(parent).is_err() {
            self.store.save_stats.draft_failed.set(true);
            return;
        }
        let target = parent.join(DRAFT_FILE);
        let written = write_private(&target, &text).is_ok();
        self.store.save_stats.draft_failed.set(!written);
        if written {
            self.store.saved_draft_digest.set(digest);
            self.store
                .save_stats
                .draft_writes
                .set(self.store.save_stats.draft_writes.get() + 1);
        }
    }

    /// The idle autosave: the same write as [`State::save_draft`], on a worker (it ends in an
    /// fsync, which can stall the UI thread for as long as the disk likes). One write at a time;
    /// a draft that changes meanwhile is written by the next autosave. False when it is still
    /// waiting for the write in flight.
    pub(crate) fn save_draft_in_background(&mut self) -> bool {
        self.start_draft_write(None)
    }

    /// [`State::save_draft_in_background`]; `done` closes once the write is on disk (or failed,
    /// or there was nothing to write), which is what a store write queued behind it waits for.
    pub(crate) fn start_draft_write(&mut self, done: Option<std::sync::mpsc::Sender<()>>) -> bool {
        if self.store.unsaved() {
            return true;
        }
        if self.store.draft_write.borrow().is_some() {
            return false;
        }
        let Some(parent) = self.store.path.parent() else {
            return true;
        };
        let text = self.draft_record().to_string();
        let digest = lumen_core::textutil::fnv1a64(text.as_bytes());
        if digest == self.store.saved_draft_digest.get() {
            return true;
        }
        let parent = parent.to_path_buf();
        let job = Job::spawn(move || {
            let written = ensure_private_dir(&parent).is_ok()
                && write_private(&parent.join(DRAFT_FILE), &text).is_ok();
            drop(done);
            written
        });
        *self.store.draft_write.borrow_mut() = Some((job, digest));
        true
    }

    /// Record a finished background draft write.
    pub(crate) fn poll_draft_write(&self) {
        let state = match self.store.draft_write.borrow().as_ref() {
            Some((job, digest)) => match job.poll() {
                JobPoll::Pending => return,
                JobPoll::Done(written) => Some((written, *digest)),
                JobPoll::Lost => None,
            },
            None => return,
        };
        self.store.draft_write.borrow_mut().take();
        self.store
            .save_stats
            .draft_failed
            .set(!matches!(state, Some((true, _))));
        if let Some((true, digest)) = state {
            self.store.saved_draft_digest.set(digest);
            let writes = &self.store.save_stats.draft_writes;
            writes.set(writes.get() + 1);
        }
    }

    /// Wait (bounded) for the background draft write, then record it.
    pub(crate) fn finish_draft_write_blocking(&self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let state = match self.store.draft_write.borrow().as_ref() {
                None => return,
                Some((job, digest)) => match job.poll() {
                    JobPoll::Pending => None,
                    JobPoll::Done(written) => Some((written, *digest)),
                    JobPoll::Lost => Some((false, *digest)),
                },
            };
            match state {
                Some((written, digest)) => {
                    self.store.draft_write.borrow_mut().take();
                    if written {
                        self.store.saved_draft_digest.set(digest);
                        let writes = &self.store.save_stats.draft_writes;
                        writes.set(writes.get() + 1);
                    }
                    return;
                }
                None if Instant::now() >= deadline => {
                    self.store.draft_write.borrow_mut().take();
                    return;
                }
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    }

    pub(crate) fn load_draft_sidecar(&mut self) {
        let Some(parent) = self.store.path.parent() else {
            return;
        };
        let Ok(text) = read_capped_at(&parent.join(DRAFT_FILE), MAX_DRAFT_BYTES) else {
            return;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            return;
        };
        let record = |value: &serde_json::Value| {
            let draft = value.get("draft")?.as_str()?.to_owned();
            let cursor = value
                .get("cursor")
                .and_then(serde_json::Value::as_u64)
                .map_or(0, |cursor| cursor as usize);
            let session = value
                .get("session")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            Some((session, draft, cursor))
        };
        let Some(top) = record(&value) else {
            return;
        };
        // A sidecar written before drafts were per session names none: it is the active one's.
        let active = self.draft_key();
        let others = value
            .get("drafts")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .rev()
            .filter_map(record);
        for (session, draft, cursor) in others.chain([top]) {
            let session = session.unwrap_or_else(|| active.clone());
            if session == active {
                self.composer.cursor = clamp_boundary(&draft, cursor);
                self.composer.draft = draft;
            } else {
                self.park_draft(crate::draft::ParkedDraft {
                    session,
                    text: draft,
                    cursor,
                    images: Vec::new(),
                });
            }
        }
        self.store
            .saved_draft_digest
            .set(lumen_core::textutil::fnv1a64(text.as_bytes()));
    }
}
