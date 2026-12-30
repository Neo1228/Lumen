use super::*;

impl State {
    /// Rows of a long request shown at a time: what a little under half the window holds, and
    /// in a short window what the card's header and answers leave.
    #[must_use]
    pub fn approval_rows_at_once(&self) -> usize {
        let height = self.layout.viewport.1;
        let rows = (height * 0.4).min(height - AROUND_ROWS_H) / 16.0;
        (rows.max(0.0) as usize).clamp(3, 24)
    }

    /// The card says where its part controls lead.
    pub fn report_approval_pager(&self, pager: ApprovalPager) {
        self.chat.approval.ui.readings.pager.set(Some(pager));
    }

    /// The card of request `id` says how tall its preview is and how much of it has room.
    /// Returns how far it is scrolled.
    pub fn report_approval_body(&self, id: u64, content_h: f32, view_h: f32) -> f32 {
        let body = &self.chat.approval.ui.readings.body;
        let kept = body.get();
        let offset = if kept.id == id { kept.offset } else { 0.0 };
        let offset = offset.clamp(0.0, (content_h - view_h).max(0.0));
        body.set(CardBody {
            id,
            content_h,
            view_h,
            offset,
        });
        offset
    }

    /// Scroll the preview of the first waiting card by `by` px. False when it has nowhere to go.
    pub(super) fn move_approval_body(&mut self, by: f32) -> bool {
        let body = self.chat.approval.ui.readings.body.get();
        if self
            .visible_approvals()
            .first()
            .is_none_or(|item| item.id != body.id)
        {
            return false;
        }
        let offset = (body.offset + by).clamp(0.0, (body.content_h - body.view_h).max(0.0));
        if (offset - body.offset).abs() < 0.5 {
            return false;
        }
        self.chat
            .approval
            .ui
            .readings
            .body
            .set(CardBody { offset, ..body });
        true
    }

    /// Wheel over an approval card whose preview overflows. Returns whether it took the wheel.
    pub(crate) fn scroll_approval_card(&mut self, delta: f32) -> bool {
        self.frame
            .hovered
            .as_deref()
            .is_some_and(|key| key.starts_with("approval."))
            && self.move_approval_body(-delta)
    }

    /// PageUp and PageDown while the approval card holds focus (or nothing does): scroll its
    /// preview, else move to the part before or after. False leaves the key to the transcript.
    pub(crate) fn page_approval_card(&mut self, forward: bool) -> bool {
        let holds = self
            .composer
            .fields
            .kb_focus
            .as_deref()
            .is_none_or(|key| key.starts_with("approval."));
        if !holds
            || self.center_tab() != crate::CenterTab::Chat
            || self.page().is_some()
            || self.visible_approvals().is_empty()
        {
            return false;
        }
        let page = self.chat.approval.ui.readings.body.get().view_h;
        if self.move_approval_body(if forward { page } else { -page }) {
            return true;
        }
        let Some(pager) = self.chat.approval.ui.readings.pager.get() else {
            return false;
        };
        if self.approval_part(pager.key).is_none() {
            return false;
        }
        let to = if forward {
            pager.next
        } else {
            pager.previous.map(|at| (at, false))
        };
        if let Some((at, last)) = to {
            self.show_approval_part(pager.key, at, last);
        }
        true
    }

    /// Character offset of the part of request `key` on screen; `None` while it is folded.
    #[must_use]
    pub fn approval_part(&self, key: u64) -> Option<usize> {
        let read = self.chat.approval.ui.readings.open.get(&key)?;
        (!read.folded).then_some(read.at)
    }

    /// Show the short form of request `key` again; what was read stays read.
    pub fn fold_approval(&mut self, key: u64) {
        if let Some(read) = self.chat.approval.ui.readings.open.get_mut(&key) {
            read.folded = true;
        }
    }

    /// Put the part of request `key` that starts at `at` on screen; `last` says it ends the
    /// request, which may then be allowed.
    pub fn show_approval_part(&mut self, key: u64, at: usize, last: bool) {
        let read = self.chat.approval.ui.readings.open.entry(key).or_default();
        read.at = at;
        read.whole |= last;
        read.folded = false;
    }

    /// A card says whether it can draw request `key` whole.
    pub fn note_approval_cut(&self, key: u64, cut: bool) {
        let mut known = self.chat.approval.ui.readings.cut.borrow_mut();
        if cut {
            known.insert(key);
        } else {
            known.remove(&key);
        }
    }

    /// Whether allowing the request `text` would allow something not yet shown.
    #[must_use]
    pub fn approval_text_unread(&self, text: &str) -> bool {
        self.unread(approval_text_key(text), approval_text_is_long(text))
    }

    pub(super) fn unread(&self, key: u64, long: bool) -> bool {
        let readings = &self.chat.approval.ui.readings;
        !readings.open.get(&key).is_some_and(|read| read.whole)
            && (long || readings.cut.borrow().contains(&key))
    }

    /// Make the first waiting card (the `approval` scene's) a write of `path`.
    pub(super) fn replace_waiting_change(&mut self, path: &str, before: Option<&str>, after: &str) {
        let preview = lumen_provider::text_diff_preview(path, before, Some(after));
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock()
            && let Some(pending) = inner.pending.first_mut()
        {
            let pending = Arc::make_mut(pending);
            pending.tool = "write_file".to_owned();
            pending.detail = format!("write_file {path}");
            pending.preview = Some(preview);
        }
    }

    /// Test hook: the files of the first waiting change are called `path`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn rename_waiting_change(&mut self, path: &str) {
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock()
            && let Some(pending) = inner.pending.first_mut()
            && let Some(preview) = Arc::make_mut(pending).preview.as_mut()
        {
            for file in &mut preview.files {
                path.clone_into(&mut file.path);
            }
        }
    }

    /// Test hook: the `approval` scene's card asks to write `path`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_waiting_change(&mut self, path: &str, before: Option<&str>, after: &str) {
        self.replace_waiting_change(path, before, after);
    }

    /// Scene: a write of a file no card can draw waits, a picture or an `oversize` export.
    pub(crate) fn scene_approval_unseen(&mut self, oversize: bool) {
        self.scene_approval();
        let side = |size, digest: &str| UnseenSide {
            size,
            sha256: digest.repeat(8),
        };
        let (path, why, media, before, after) = if oversize {
            (
                "crates/provider/tests/fixtures/transcript_export.jsonl",
                UnseenWhy::TooLarge,
                "text/plain",
                side(9_437_184, "3f9a1c7e"),
                side(12_902_400, "b04d22e8"),
            )
        } else {
            (
                "assets/brand/lumen-mark.png",
                UnseenWhy::Binary,
                "image/png",
                side(18_640, "9c1185a5"),
                side(22_410, "e3b0c442"),
            )
        };
        let file = PreviewFile {
            path: path.to_owned(),
            kind: ChangeKind::Modified,
            base_hash: None,
            added: 0,
            removed: 0,
            hunks: Vec::new(),
            unseen: Some(Box::new(Unseen {
                why,
                media: media.to_owned(),
                before: Some(before),
                after: Some(after),
            })),
        };
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock()
            && let Some(pending) = inner.pending.first_mut()
        {
            let pending = Arc::make_mut(pending);
            pending.tool = "write_file".to_owned();
            pending.detail = format!("write_file {path}");
            pending.preview = Some(ApprovalPreview {
                files: vec![file],
                ..Default::default()
            });
        }
    }

    /// Scene: a write far over the preview's cap waits; `read` shows one of its parts.
    pub(crate) fn scene_approval_large(&mut self, read: bool) {
        self.scene_approval();
        let before: String = (0..600)
            .map(|n| format!("let step_{n} = load({n});\n"))
            .collect();
        let added: String = (0..900)
            .map(|n| {
                format!("let added_{n} = verify(step_{n}, &settings, Duration::from_secs({n}));\n")
            })
            .collect();
        let after = before
            .replace("let step_5 = load(5);\n", "let step_5 = reload(5);\n")
            .replace("let step_500 = load(500);\n", &added);
        self.replace_waiting_change(
            "crates/provider/src/native/workspace_snapshot_restore_helpers.rs",
            Some(&before),
            &after,
        );
        let Some(item) = self.pending_approvals().into_iter().next() else {
            return;
        };
        if let Some(preview) = item.diff().filter(|_| read) {
            let (key, _) = self.approval_diff_key(item.id, preview);
            self.show_approval_part(key, 400, false);
        }
    }

    /// What `approvals.list` sends: every waiting request with all of its words, and the
    /// digest a yes must name. `cut` marks one that cannot be sent whole.
    pub(crate) fn approvals_for_scripts(&self) -> Vec<serde_json::Value> {
        // The reply is one line of at most 4 MiB.
        let mut room = SCRIPT_REPLY_BYTES;
        self.pending_approvals()
            .iter()
            .map(|item| {
                let detail = approval_shown_text(&item.detail);
                let diff = item.preview.as_ref().map(|preview| {
                    preview
                        .complete()
                        .and_then(|whole| diff_text(whole, room))
                        .unwrap_or_else(|| (String::new(), true))
                });
                let cut = self.approval_cut_short(item.id)
                    || diff.as_ref().is_some_and(|(_, cut)| *cut)
                    || detail.len() > room;
                let diff = diff.filter(|_| !cut).map(|(text, _)| text);
                let used = diff.as_ref().map_or(0, String::len) + detail.len();
                room = room.saturating_sub(used);
                serde_json::json!({
                    "id": item.id,
                    "tool": item.tool,
                    "detail": detail,
                    "diff": diff,
                    "cut": cut,
                    "seen": request_digest(item),
                    "unseen": self.approval_unseen(item.id),
                    "subagent": self.approval_subagent(item.id).map(|who| who.label),
                })
            })
            .collect()
    }

    /// Why a script may not allow `item`: it is too long to take on trust and the script did
    /// not name what was printed, or it named something else, or no one can be shown all of it.
    pub(crate) fn script_unread(
        &self,
        item: &PendingApproval,
        seen: Option<&str>,
    ) -> Option<&'static str> {
        if self.approval_cut_short(item.id) {
            return Some("this request cannot be shown in full: deny it");
        }
        let proven = seen.is_some_and(|seen| seen == request_digest(item));
        if !proven && (seen.is_some() || self.approval_folds(item.id)) {
            return Some("read the whole request first: run `lumen approvals`, then approve");
        }
        None
    }

    /// Why a script may not allow `item` when part of it cannot be shown: it did not name what
    /// was listed, or did not say it allows that part unviewed. The reason names the files.
    pub(crate) fn script_unviewed(
        &self,
        item: &PendingApproval,
        seen: Option<&str>,
        without_viewing: bool,
    ) -> Option<String> {
        let files = self.approval_unseen(item.id);
        if files.is_empty() || (without_viewing && seen == Some(&request_digest(item))) {
            return None;
        }
        Some(format!(
            "not shown and not approved: {}. Run `lumen approvals`, then approve with `seen` \
             and --without-viewing (`without_viewing`: true), or deny",
            lumen_core::visible::reveal(&files.join(", "))
        ))
    }

    /// Keep the whole diff of `item`, too large for the snapshot, where the phone server reads it.
    pub(crate) fn keep_whole_diff_for_phones(&self, item: &PendingApproval) {
        use lumen_companion::pwa::{has_approval_content, publish_approval_content};
        if has_approval_content(&self.host.data_dir, item.id) {
            return;
        }
        let whole = item.preview.as_ref().and_then(ApprovalPreview::complete);
        let text =
            whole.and_then(|whole| diff_text(whole, lumen_companion::pwa::MAX_CONTENT_BYTES));
        // Left unwritten, the phone says to approve this one on the computer.
        if let Some((text, false)) = text {
            let _ = publish_approval_content(&self.host.data_dir, item.id, &text);
        }
    }

    /// Drop the kept diffs of this process's requests that no longer wait.
    pub(crate) fn retire_phone_diffs(&self, waiting: &[serde_json::Value]) {
        let ids: Vec<u64> = waiting
            .iter()
            .filter_map(|card| card.get("id")?.as_u64())
            .collect();
        let gate = &self.chat.approval.gate;
        lumen_companion::pwa::retire_approval_content(
            &self.host.data_dir,
            |id| gate.numbered(id),
            &ids,
        );
    }

    /// The key of request `id`'s whole diff text `preview`, and whether a card folds it.
    pub fn approval_diff_key(&self, id: u64, preview: &ApprovalPreview) -> (u64, bool) {
        let mut known = self.chat.approval.ui.readings.diffs.borrow_mut();
        *known.entry(id).or_insert_with(|| {
            (
                approval_text_key(&approval_preview_text(preview)),
                preview.truncated || preview_is_long(preview),
            )
        })
    }

    /// [`approval_diff_parts`] of request `id`, kept until the width or height changes.
    pub fn approval_parts(
        &self,
        id: u64,
        preview: &ApprovalPreview,
        cut_for: (usize, usize),
        cells: &dyn Fn(&PreviewHunk) -> usize,
        path_cells: usize,
    ) -> Arc<[DiffPart]> {
        let cut_for = (id, cut_for.0, cut_for.1);
        let mut kept = self.chat.approval.ui.readings.parts.borrow_mut();
        if let Some(known) = kept.as_ref().filter(|known| known.cut_for == cut_for) {
            return Arc::clone(&known.parts);
        }
        let parts: Arc<[DiffPart]> =
            approval_diff_parts(preview, cells, path_cells, cut_for.2).into();
        *kept = Some(CutParts {
            cut_for,
            parts: Arc::clone(&parts),
        });
        parts
    }

    /// The key of what request `id` asks to have allowed, and whether it is long; `None` when it
    /// allows nothing that can be read (a question, a secret, a step done by hand).
    pub(super) fn approval_key(&self, id: u64) -> Option<(u64, bool)> {
        use lumen_provider::ApprovalKind;
        let words = |text: &str| (approval_text_key(text), approval_text_is_long(text));
        let item = self
            .chat
            .approval
            .gate
            .pending()
            .into_iter()
            .find(|p| p.id == id);
        let Some(item) = item else {
            let other = self.attention().into_iter().find(|item| item.id == id)?;
            return Some(words(&other.detail));
        };
        match self.approval_extra(id).kind {
            ApprovalKind::Tool => Some(match item.diff() {
                Some(preview) => self.approval_diff_key(id, preview),
                None => words(&item.detail),
            }),
            ApprovalKind::PlanReview { markdown } => Some(words(&markdown)),
            _ => None,
        }
    }

    /// Whether allowing request `id` would allow something not yet shown, or something that
    /// cannot be shown and was not acknowledged.
    #[must_use]
    pub fn approval_unread(&self, id: u64) -> bool {
        self.approval_words_unread(id)
            || (!self.chat.approval.ui.readings.acked.contains(&id)
                && !self.approval_unseen(id).is_empty())
    }

    /// Whether part of request `id` that can be shown has not been, or it can only be denied.
    #[must_use]
    pub fn approval_words_unread(&self, id: u64) -> bool {
        self.approval_cut_short(id)
            || self
                .approval_key(id)
                .is_some_and(|(key, long)| self.unread(key, long))
    }

    /// The files of request `id` whose content no card draws.
    #[must_use]
    pub fn approval_unseen(&self, id: u64) -> Vec<String> {
        let pending = self.chat.approval.gate.pending();
        let Some(preview) = pending
            .iter()
            .find(|item| item.id == id)
            .and_then(|item| item.diff())
        else {
            return Vec::new();
        };
        preview
            .files
            .iter()
            .filter(|file| file.unseen.is_some())
            .map(approval_file_name)
            .collect()
    }

    /// What a phone is told of the files of request `id` that no card draws.
    pub(crate) fn unseen_for_phone(&self, id: u64) -> Vec<serde_json::Value> {
        let pending = self.chat.approval.gate.pending();
        let Some(preview) = pending
            .iter()
            .find(|item| item.id == id)
            .and_then(|item| item.diff())
        else {
            return Vec::new();
        };
        let unseen: Vec<&PreviewFile> = preview
            .files
            .iter()
            .filter(|file| file.unseen.is_some())
            .collect();
        let mut cards: Vec<serde_json::Value> = unseen
            .iter()
            .take(PHONE_UNSEEN_FILES)
            .map(|file| {
                serde_json::json!({
                    "path": lumen_core::visible::reveal(&approval_file_name(file)),
                    "rows": approval_unseen_rows(file),
                })
            })
            .collect();
        // The snapshot is bounded: the further files are counted.
        if unseen.len() > PHONE_UNSEEN_FILES {
            let more = unseen.len() - PHONE_UNSEEN_FILES;
            cards.push(serde_json::json!({ "path": format!("+{more}"), "rows": [] }));
        }
        cards
    }

    /// Allow request `id` although some of it cannot be shown: the answer of the control that
    /// names it. Everything that can be shown must have been.
    pub fn approve_without_viewing(&mut self, id: u64) {
        if !self.approval_armed(id) {
            self.ask_to_look_again();
            return;
        }
        if self.approval_words_unread(id) {
            self.ask_to_read_first(Some(id));
            return;
        }
        self.chat.approval.ui.readings.acked.insert(id);
        if self.chat.approval.ui.denied.contains_key(&id) {
            self.approve_selected_approval(id);
        } else {
            self.decide_approval(id, lumen_provider::ApprovalDecision::Approve);
        }
    }

    /// Show in the editor the file of request `id` that cannot be drawn, as it is now.
    pub fn open_unseen_file(&mut self, id: u64, path: &str) {
        let pending = self.chat.approval.gate.pending();
        let Some(item) = pending.iter().find(|item| item.id == id) else {
            return;
        };
        let full = self.approval_cwd(item).join(path);
        self.open_file(&full.to_string_lossy());
    }

    /// The toast stack's front card is `toast`; `approval` is the request its Approve would
    /// answer. False while another one stood there so recently that a click may have been meant
    /// for it: draw Approve off.
    pub fn place_front_toast(&self, toast: u64, approval: Option<u64>) -> bool {
        self.place_answers("toast", approval.unwrap_or(toast))
    }

    /// Why no card can show all of request `id`, as the id of the reason: its diff was cut and
    /// the rest cannot be obtained, or its words are too long. It can then only be denied.
    #[must_use]
    pub fn approval_unshowable(&self, id: u64) -> Option<&'static str> {
        let item = self
            .chat
            .approval
            .gate
            .pending()
            .into_iter()
            .find(|item| item.id == id);
        let Some(item) = item else {
            let other = self.attention().into_iter().find(|item| item.id == id)?;
            return text_unshowable(&other.detail);
        };
        match &item.preview {
            Some(preview) => preview
                .complete()
                .is_none()
                .then_some("surfaces.approval.cut_short"),
            None if matches!(
                self.approval_extra(id).kind,
                lumen_provider::ApprovalKind::Tool
            ) =>
            {
                text_unshowable(&item.detail)
            }
            None => None,
        }
    }

    /// Whether allowing request `id` would allow something no card can show.
    #[must_use]
    pub fn approval_cut_short(&self, id: u64) -> bool {
        self.approval_unshowable(id).is_some()
    }

    /// Whether the card of request `id` folds part of it away, read already or not.
    #[must_use]
    pub fn approval_folds(&self, id: u64) -> bool {
        self.approval_key(id).is_some_and(|(key, long)| {
            long || self.chat.approval.ui.readings.cut.borrow().contains(&key)
        })
    }

    /// A card draws the answers of request `subject` at `place`. False while another request
    /// held that place so recently that a click there may have been meant for it.
    pub fn place_answers(&self, place: &str, subject: u64) -> bool {
        let now = self.store.clock.now();
        let mut places = self.chat.approval.ui.readings.places.borrow_mut();
        let Some(held) = places.get_mut(place) else {
            places.insert(place.to_owned(), (subject, None));
            return true;
        };
        if held.0 != subject {
            *held = (subject, Some(now + ANSWER_SWAP_GUARD));
        }
        held.1.is_none_or(|until| now >= until)
    }

    /// Whether Allow of request `subject` takes a click now.
    #[must_use]
    pub fn approval_armed(&self, subject: u64) -> bool {
        let now = self.store.clock.now();
        self.chat
            .approval
            .ui
            .readings
            .places
            .borrow()
            .values()
            .all(|(held, until)| *held != subject || until.is_none_or(|until| now >= until))
    }

    /// Whether a key may answer `subject`, the request a card at `place` would now show. Not
    /// when that place still shows another one: the person has not seen the new one there.
    pub(crate) fn keys_reach(&self, place: &str, subject: u64) -> bool {
        let shows_another = self
            .chat
            .approval
            .ui
            .readings
            .places
            .borrow()
            .get(place)
            .is_some_and(|(held, _)| *held != subject);
        !shows_another && self.approval_armed(subject)
    }

    /// True once when a swap guard ends, so that Allow is drawn live again.
    pub(crate) fn poll_answer_guard(&mut self) -> bool {
        let now = self.store.clock.now();
        let mut ended = false;
        for (_, until) in self.chat.approval.ui.readings.places.get_mut().values_mut() {
            if until.is_some_and(|until| now >= until) {
                *until = None;
                ended = true;
            }
        }
        ended
    }

    /// Say that an Allow was not taken because the request under it had just changed.
    pub(crate) fn ask_to_look_again(&mut self) {
        self.status = StatusMessage::info(tr("surfaces.approval.swapped"));
    }

    /// Say why an answer was not taken.
    pub(crate) fn ask_to_read_first(&mut self, id: Option<u64>) {
        let why = id
            .and_then(|id| {
                self.approval_unshowable(id).or_else(|| {
                    (!self.approval_words_unread(id) && !self.approval_unseen(id).is_empty())
                        .then_some("surfaces.approval.unseen_first")
                })
            })
            .unwrap_or("surfaces.approval.read_first");
        self.status = StatusMessage::info(tr(why));
    }

    /// Whether a notice, which shows one shortened line, shows all of request `id`. A request
    /// that no longer waits counts as shown: answering it does nothing.
    pub(crate) fn approval_fits_a_notice(&self, id: u64) -> bool {
        self.chat
            .approval
            .gate
            .pending()
            .iter()
            .find(|item| item.id == id)
            .is_none_or(|item| {
                item.preview.is_none()
                    && !item.detail.contains('\n')
                    && item.detail.chars().count() <= NOTICE_CHARS
                    && lumen_core::visible::reveal(&item.detail) == item.detail.as_str()
            })
    }
}
