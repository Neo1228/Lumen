use super::*;

/// The reverts that leave only the hunks in `ids` applied. A file with every hunk selected needs
/// none. An error means the selection cannot be honoured, so the whole change must be declined.
pub(super) fn partial_reverts(
    plans: &[FilePlan],
    preview: Option<&ApprovalPreview>,
    ids: &[String],
) -> Result<Vec<Revert>, String> {
    let preview = preview.ok_or("the change has no preview")?;
    // A cut preview hides hunks the user never saw.
    if preview.truncated || preview.files.len() != plans.len() {
        return Err("the preview was cut short".to_string());
    }
    let mut out = Vec::new();
    for (plan, file) in plans.iter().zip(&preview.files) {
        if file.hunks.is_empty() || file.hunks.iter().all(|h| ids.contains(&h.id)) {
            continue;
        }
        if file.unseen.is_some() {
            return Err("part of a file that is not shown cannot be taken back".to_string());
        }
        let selected: Vec<String> = file
            .hunks
            .iter()
            .filter(|h| ids.contains(&h.id))
            .map(|h| h.id.clone())
            .collect();
        let wanted = if selected.is_empty() {
            plan.before.clone()
        } else {
            let single = ApprovalPreview {
                files: vec![file.clone()],
                truncated: preview.truncated,
                full: Default::default(),
            };
            Some(crate::native::apply_selected_hunks(
                plan.before.as_deref(),
                &single,
                &selected,
                plan.after.as_deref().unwrap_or(""),
            )?)
        };
        out.push(Revert {
            full: plan.full.clone(),
            rel: plan.rel.clone(),
            applied: plan.after.clone(),
            wanted,
            encoding: plan.encoding,
        });
    }
    Ok(out)
}

/// The card of a file change Codex asked about without saying what it is. The approval request
/// carries no changes; they come with the item's own notifications.
pub(super) fn unreported_change() -> ApprovalPreview {
    ApprovalPreview {
        files: vec![PreviewFile {
            path: String::new(),
            kind: ChangeKind::Modified,
            base_hash: None,
            added: 0,
            removed: 0,
            hunks: Vec::new(),
            unseen: Some(Box::new(Unseen {
                why: UnseenWhy::NotSent,
                media: String::new(),
                before: None,
                after: None,
            })),
        }],
        ..ApprovalPreview::default()
    }
}

/// The old and new text a unified diff's hunks describe, for a diff that does not apply.
pub(super) fn diff_fragments(diff: &str) -> (String, String) {
    let (mut old, mut new) = (String::new(), String::new());
    for line in diff.lines() {
        let (kept_old, kept_new, text) = match line.split_at_checked(1) {
            Some(("-", text)) if !line.starts_with("--- ") => (true, false, text),
            Some(("+", text)) if !line.starts_with("+++ ") => (false, true, text),
            Some((" ", text)) => (true, true, text),
            // Headers, and anything that is not a hunk line, stay with the new side.
            _ => (false, true, line),
        };
        for (kept, side) in [(kept_old, &mut old), (kept_new, &mut new)] {
            if kept {
                side.push_str(text);
                side.push('\n');
            }
        }
    }
    (old, new)
}

impl Turn<'_> {
    /// After Codex applied a change the user accepted only in part, restore the files to the
    /// accepted hunks. A file that changed again since (another edit, the user) is left alone.
    pub(super) fn apply_reverts(&mut self, item_id: &str) {
        let Some(reverts) = self.reverts.remove(item_id) else {
            return;
        };
        let mut restored = Vec::new();
        for revert in reverts {
            // The text is compared: Codex may or may not have written the mark back.
            let current = match std::fs::read(&revert.full) {
                Ok(bytes) => text_encoding::decode(&bytes)
                    .ok()
                    .map(|(text, _)| Some(text)),
                Err(_) => Some(None),
            };
            if current.as_ref() != Some(&revert.applied) {
                self.emit(ChatEvent::Status(format!(
                    "{} changed again; the declined hunks were not reverted",
                    revert.rel
                )));
                continue;
            }
            let written = match &revert.wanted {
                Some(text) => gate::write_whole(
                    &revert.full,
                    &text_encoding::encode_over(text, revert.encoding),
                ),
                None => std::fs::remove_file(&revert.full),
            };
            match written {
                Ok(()) => restored.push(revert.rel),
                Err(err) => self.emit(ChatEvent::Status(format!(
                    "Could not revert the declined hunks of {}: {err}",
                    revert.rel
                ))),
            }
        }
        if restored.is_empty() {
            return;
        }
        self.emit(ChatEvent::Status(format!(
            "Reverted the declined hunks in {}",
            restored.join(", ")
        )));
        let note = format!(
            "The user accepted only some of your edits to {}. The hunks they declined were reverted, so re-read the file before editing it again.",
            restored.join(", ")
        );
        self.steer(&note);
    }
}
